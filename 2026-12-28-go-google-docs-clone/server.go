package main

import (
	"embed"
	"encoding/json"
	"errors"
	"io/fs"
	"log"
	"net/http"
	"strconv"
	"strings"
	"time"

	"docs/ot"
	"docs/store"
)

//go:embed web/*.js web/*.css web/*.html
var webFiles embed.FS

const maxBody = 8 << 20

type server struct {
	store *store.Store
	beat  time.Duration // how often a quiet stream says it's alive
}

func (s *server) handler() http.Handler {
	web, err := fs.Sub(webFiles, "web")
	if err != nil {
		panic(err)
	}
	mux := http.NewServeMux()
	page := func(name string) http.HandlerFunc {
		return func(w http.ResponseWriter, r *http.Request) { http.ServeFileFS(w, r, web, name) }
	}
	mux.HandleFunc("GET /{$}", page("home.html"))
	mux.HandleFunc("GET /d/{id}", page("doc.html"))
	mux.Handle("GET /web/", http.StripPrefix("/web/", http.FileServerFS(web)))
	mux.HandleFunc("POST /api/docs", s.create)
	mux.HandleFunc("GET /api/docs/{id}", s.snapshot)
	mux.HandleFunc("GET /api/docs/{id}/at/{rev}", s.at)
	mux.HandleFunc("GET /api/docs/{id}/stream", s.stream)
	mux.HandleFunc("POST /api/docs/{id}/ops", s.submit)
	mux.HandleFunc("POST /api/docs/{id}/caret", s.caret)

	// Refuses POSTs that a browser sends on behalf of another site.
	guarded := http.NewCrossOriginProtection().Handler(mux)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		h := w.Header()
		h.Set("Content-Security-Policy",
			"default-src 'self'; img-src data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'")
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("Referrer-Policy", "no-referrer") // the address is the key to the document
		h.Set("Cache-Control", "no-cache")
		guarded.ServeHTTP(w, r)
	})
}

func reply(w http.ResponseWriter, v any) {
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(v)
}

func fail(w http.ResponseWriter, err error) {
	code := http.StatusInternalServerError
	switch {
	case errors.Is(err, store.ErrNotFound):
		code = http.StatusNotFound
	case errors.Is(err, store.ErrRev), errors.Is(err, store.ErrSeq):
		code = http.StatusConflict
	case errors.Is(err, store.ErrInvalid):
		code = http.StatusBadRequest
	case errors.Is(err, store.ErrTooLong):
		code = http.StatusRequestEntityTooLarge
	}
	msg := err.Error()
	if code == http.StatusInternalServerError {
		log.Print(err)
		msg = "the server couldn't do that"
	}
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(code)
	json.NewEncoder(w).Encode(map[string]string{"error": msg})
}

func readBody(w http.ResponseWriter, r *http.Request, v any) bool {
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, maxBody)).Decode(v); err != nil {
		http.Error(w, `{"error":"couldn't read the request"}`, http.StatusBadRequest)
		return false
	}
	return true
}

// doc looks the document up and answers the request itself if there's a
// problem, including a view link being used for something only editors may do.
func (s *server) doc(w http.ResponseWriter, r *http.Request, needEdit bool) (*store.Doc, bool, bool) {
	d, canEdit, err := s.store.Get(r.PathValue("id"))
	if err != nil {
		fail(w, err)
		return nil, false, false
	}
	if needEdit && !canEdit {
		w.WriteHeader(http.StatusForbidden)
		reply(w, map[string]string{"error": "this link can only be used for reading"})
		return nil, false, false
	}
	return d, canEdit, true
}

func (s *server) create(w http.ResponseWriter, r *http.Request) {
	id, err := s.store.Create()
	if err != nil {
		fail(w, err)
		return
	}
	reply(w, map[string]string{"id": id})
}

func (s *server) snapshot(w http.ResponseWriter, r *http.Request) {
	d, canEdit, ok := s.doc(w, r, false)
	if !ok {
		return
	}
	rev, content := d.Snapshot()
	out := map[string]any{"rev": rev, "content": content, "canEdit": canEdit, "maxLen": store.MaxLen}
	if canEdit {
		out["viewId"] = store.ViewID(r.PathValue("id"))
	}
	reply(w, out)
}

// at serves old revisions. Editors only: a view link shares the document, not
// everything that was ever deleted from it.
func (s *server) at(w http.ResponseWriter, r *http.Request) {
	d, _, ok := s.doc(w, r, true)
	if !ok {
		return
	}
	rev, err := strconv.Atoi(r.PathValue("rev"))
	if err != nil {
		fail(w, store.ErrRev)
		return
	}
	content, when, err := d.At(rev)
	if err != nil {
		fail(w, err)
		return
	}
	reply(w, map[string]any{"rev": rev, "content": content, "time": when})
}

func clientOf(r *http.Request) (string, bool) {
	secret := r.Header.Get("X-Client")
	return store.PublicID(secret), len(secret) >= 16 && len(secret) <= 64
}

func (s *server) submit(w http.ResponseWriter, r *http.Request) {
	d, _, ok := s.doc(w, r, true)
	if !ok {
		return
	}
	var in struct {
		Seq int   `json:"seq"`
		Rev int   `json:"rev"`
		Op  ot.Op `json:"op"`
	}
	client, ok := clientOf(r)
	if !ok {
		fail(w, store.ErrInvalid)
		return
	}
	if !readBody(w, r, &in) {
		return
	}
	if err := d.Submit(client, in.Seq, in.Rev, in.Op); err != nil {
		fail(w, err)
		return
	}
	reply(w, map[string]bool{"ok": true})
}

func (s *server) caret(w http.ResponseWriter, r *http.Request) {
	d, _, ok := s.doc(w, r, true)
	if !ok {
		return
	}
	var in struct {
		Name              string
		Rev, Anchor, Head int
	}
	client, ok := clientOf(r)
	if !ok {
		fail(w, store.ErrInvalid)
		return
	}
	if !readBody(w, r, &in) {
		return
	}
	name := []rune(strings.TrimSpace(in.Name))
	if err := d.SetCaret(client, string(name[:min(len(name), 30)]), in.Rev, in.Anchor, in.Head); err != nil {
		fail(w, err)
		return
	}
	reply(w, map[string]bool{"ok": true})
}

type opMessage struct {
	Type   string `json:"type"` // "op"
	Rev    int    `json:"rev"`  // the revision this op leads to
	Client string `json:"client,omitempty"`
	Mine   bool   `json:"mine,omitempty"` // the receiver sent this; seq says which
	Seq    int    `json:"seq,omitempty"`
	Op     ot.Op  `json:"op"`
}

type caretMessage struct {
	Type string `json:"type"` // "caret"
	*store.Caret
}

// stream sends one JSON message per line for as long as the client listens,
// starting with whatever happened after ?rev=.
func (s *server) stream(w http.ResponseWriter, r *http.Request) {
	d, canEdit, ok := s.doc(w, r, false)
	if !ok {
		return
	}
	me, ok := clientOf(r)
	if !ok {
		fail(w, store.ErrInvalid)
		return
	}
	rev, err := strconv.Atoi(r.URL.Query().Get("rev"))
	if err != nil {
		fail(w, store.ErrRev)
		return
	}
	l, missed, carets, err := d.Listen(me, rev)
	if err != nil {
		fail(w, err)
		return
	}
	defer d.Leave(l)

	w.Header().Set("Content-Type", "application/x-ndjson")
	w.Header().Set("X-Accel-Buffering", "no")
	rc := http.NewResponseController(w)
	enc := json.NewEncoder(w)
	send := func(v any) bool {
		// Without a deadline, a client that stops reading would hold this
		// goroutine for good once the socket's buffer is full.
		rc.SetWriteDeadline(time.Now().Add(20 * time.Second))
		return enc.Encode(v) == nil
	}
	op := func(rev int, e *store.Entry) opMessage {
		m := opMessage{Type: "op", Rev: rev, Client: e.Client, Op: e.Op}
		if e.Client == me {
			m.Mine, m.Seq = true, e.Seq
		}
		return m
	}

	if canEdit {
		for i := range missed {
			if !send(op(rev+i+1, &missed[i])) {
				return
			}
		}
	} else if len(missed) > 0 {
		// A reader asking for "everything since revision 0" must not get the
		// history that way. One combined edit holds only what's still there.
		sum := missed[0].Op
		for _, e := range missed[1:] {
			if sum, err = ot.Compose(sum, e.Op); err != nil {
				log.Print(err)
				return
			}
		}
		if !send(opMessage{Type: "op", Rev: rev + len(missed), Op: sum}) {
			return
		}
	}
	for i := range carets {
		if carets[i].Client != me && !send(caretMessage{"caret", &carets[i]}) {
			return
		}
	}
	if !send(map[string]string{"type": "live"}) {
		return
	}

	beat := time.NewTicker(s.beat)
	defer beat.Stop()
	for {
		if len(l.C) == 0 && rc.Flush() != nil {
			return
		}
		select {
		case <-r.Context().Done():
			return
		case <-beat.C:
			if !send(map[string]string{"type": "beat"}) {
				return
			}
		case e, open := <-l.C:
			switch {
			case !open:
				return
			case e.Entry != nil:
				ok = send(op(e.Rev, e.Entry))
			case e.Caret.Client != me:
				ok = send(caretMessage{"caret", e.Caret})
			}
			if !ok {
				return
			}
		}
	}
}
