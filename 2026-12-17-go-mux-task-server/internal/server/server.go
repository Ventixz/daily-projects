// Package server is the HTTP layer: a gorilla/mux router over a
// taskstore.Store, plus the pieces mux doesn't give you on its own
// (JSON errors, an Allow header on 405, method-preserving redirects,
// logging that also sees 404s).
package server

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"mime"
	"net/http"
	"net/url"
	"path"
	"strconv"
	"strings"
	"time"

	"github.com/gorilla/mux"

	"taskserver/internal/taskstore"
)

// MaxBodyBytes caps a request body. A bigger body gets 413.
const MaxBodyBytes = 1 << 20

// Limits on what a task may hold.
const (
	MaxTextLen = 1000 // bytes
	MaxTags    = 20
	MaxTagLen  = 64 // bytes
)

type server struct {
	store  *taskstore.Store
	router *mux.Router
	log    *log.Logger
}

// New returns the whole application as one handler.
func New(store *taskstore.Store, logger *log.Logger) http.Handler {
	s := &server{store: store, log: logger}
	r := mux.NewRouter()
	// Match on the escaped path so a tag may contain "/" (sent as %2F).
	r.UseEncodedPath()
	// mux's own path cleaning answers every method with 301, which turns
	// a POST into a GET. canonicalize cleans paths before the router sees
	// them, so this only matters if someone mounts the router without it;
	// it is switched off so there's one cleaning rule, not two.
	r.SkipClean(true)

	read := []string{http.MethodGet, http.MethodHead}
	r.HandleFunc("/task/", s.createTask).Methods(http.MethodPost)
	r.HandleFunc("/task/", s.listTasks).Methods(read...)
	r.HandleFunc("/task/", s.deleteAllTasks).Methods(http.MethodDelete)
	r.HandleFunc("/task/{id:[0-9]+}/", s.getTask).Methods(read...).Name("task")
	r.HandleFunc("/task/{id:[0-9]+}/", s.deleteTask).Methods(http.MethodDelete)
	r.HandleFunc("/tag/{tag}/", s.tagTasks).Methods(read...)
	r.HandleFunc("/due/{year:[0-9]{4}}/{month:[0-9]{1,2}}/{day:[0-9]{1,2}}/", s.dueTasks).Methods(read...)

	r.NotFoundHandler = http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		writeError(w, http.StatusNotFound, "no such resource")
	})
	r.MethodNotAllowedHandler = http.HandlerFunc(s.methodNotAllowed)
	s.router = r

	// Middleware goes around the router, not in r.Use: mux only runs
	// r.Use middleware for a matched route, so 404s, 405s and redirects
	// would never be logged.
	return s.logging(s.recoverer(s.canonicalize(r)))
}

// ---- routing helpers ----

// routeStatus reports how the router would treat method on escapedPath:
// nil (a route matches), mux.ErrMethodMismatch, or mux.ErrNotFound.
func (s *server) routeStatus(method, escapedPath string) error {
	p, err := url.PathUnescape(escapedPath)
	if err != nil {
		return mux.ErrNotFound
	}
	req := &http.Request{Method: method, URL: &url.URL{Path: p, RawPath: escapedPath}, Header: http.Header{}}
	var m mux.RouteMatch
	s.router.Match(req, &m)
	return m.MatchErr
}

// canonicalize redirects "/task//3" and "/task/3" to "/task/3/". GET and
// HEAD get 301; anything else gets 308, which tells the client to repeat
// the same method with the same body. (A 301 or 302 lets clients switch a
// POST to a GET and drop the body, which is what browsers and curl -L do.)
func (s *server) canonicalize(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		escaped := r.URL.EscapedPath()
		target := cleanPath(escaped)
		if !strings.HasSuffix(target, "/") &&
			s.routeStatus(r.Method, target) == mux.ErrNotFound &&
			s.routeStatus(r.Method, target+"/") != mux.ErrNotFound {
			target += "/"
		}
		if target == escaped {
			next.ServeHTTP(w, r)
			return
		}
		if r.URL.RawQuery != "" {
			target += "?" + r.URL.RawQuery
		}
		w.Header().Set("Location", target)
		code := http.StatusPermanentRedirect
		if r.Method == http.MethodGet || r.Method == http.MethodHead {
			code = http.StatusMovedPermanently
		}
		w.WriteHeader(code)
	})
}

// cleanPath removes "//", "." and ".." segments, keeps a trailing slash,
// and always starts with exactly one "/" (so the result can never be a
// scheme-relative "//host" URL in a Location header).
func cleanPath(p string) string {
	if p == "" {
		return "/"
	}
	c := path.Clean("/" + p)
	if strings.HasSuffix(p, "/") && c != "/" {
		c += "/"
	}
	return c
}

// methodNotAllowed answers 405 with the Allow header RFC 9110 requires,
// built by asking the router which methods would have matched.
func (s *server) methodNotAllowed(w http.ResponseWriter, r *http.Request) {
	var allowed []string
	for _, m := range []string{
		http.MethodGet, http.MethodHead, http.MethodPost, http.MethodPut,
		http.MethodPatch, http.MethodDelete,
	} {
		if s.routeStatus(m, r.URL.EscapedPath()) == nil {
			allowed = append(allowed, m)
		}
	}
	w.Header().Set("Allow", strings.Join(allowed, ", "))
	writeError(w, http.StatusMethodNotAllowed, "method "+r.Method+" not allowed here")
}

// ---- middleware ----

type statusRecorder struct {
	http.ResponseWriter
	status int
	bytes  int
}

func (sr *statusRecorder) WriteHeader(code int) {
	if sr.status == 0 {
		sr.status = code
	}
	sr.ResponseWriter.WriteHeader(code)
}

func (sr *statusRecorder) Write(b []byte) (int, error) {
	if sr.status == 0 {
		sr.status = http.StatusOK
	}
	n, err := sr.ResponseWriter.Write(b)
	sr.bytes += n
	return n, err
}

func (s *server) logging(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		start := time.Now()
		rec := &statusRecorder{ResponseWriter: w}
		next.ServeHTTP(rec, r)
		if rec.status == 0 {
			rec.status = http.StatusOK
		}
		// net/http already rejects raw control characters in the request
		// line and RequestURI is escaped; %q is a second guard against a
		// newline forging a log line.
		s.log.Printf("%s %q %d %dB %s", r.Method, r.URL.RequestURI(), rec.status, rec.bytes, time.Since(start).Round(time.Microsecond))
	})
}

func (s *server) recoverer(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		defer func() {
			v := recover()
			if v == nil {
				return
			}
			if v == http.ErrAbortHandler {
				panic(v) // net/http's own "abort quietly" signal
			}
			s.log.Printf("panic serving %s %q: %v", r.Method, r.URL.RequestURI(), v)
			writeError(w, http.StatusInternalServerError, "internal error")
		}()
		next.ServeHTTP(w, r)
	})
}

// ---- responses ----

func writeJSON(w http.ResponseWriter, status int, v any) {
	body, err := json.Marshal(v)
	if err != nil {
		writeError(w, http.StatusInternalServerError, "internal error")
		return
	}
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.WriteHeader(status)
	w.Write(append(body, '\n'))
}

func writeError(w http.ResponseWriter, status int, msg string) {
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.WriteHeader(status)
	body, _ := json.Marshal(map[string]string{"error": msg})
	w.Write(append(body, '\n'))
}

// ---- handlers ----

type createRequest struct {
	Text string     `json:"text"`
	Tags []string   `json:"tags"`
	Due  *time.Time `json:"due"`
}

// decodeCreate reads exactly one JSON object with only known fields.
// It returns the status code to use when the body is unacceptable.
func decodeCreate(w http.ResponseWriter, r *http.Request) (createRequest, int, error) {
	var req createRequest
	mt, _, err := mime.ParseMediaType(r.Header.Get("Content-Type"))
	if err != nil || mt != "application/json" {
		return req, http.StatusUnsupportedMediaType, errors.New("Content-Type must be application/json")
	}
	dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, MaxBodyBytes))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&req); err != nil {
		var tooBig *http.MaxBytesError
		if errors.As(err, &tooBig) {
			return req, http.StatusRequestEntityTooLarge, fmt.Errorf("body is larger than %d bytes", MaxBodyBytes)
		}
		return req, http.StatusBadRequest, fmt.Errorf("invalid JSON: %v", err)
	}
	if err := dec.Decode(&struct{}{}); err != io.EOF {
		return req, http.StatusBadRequest, errors.New("body must hold a single JSON object")
	}

	var problems []string
	if strings.TrimSpace(req.Text) == "" {
		problems = append(problems, "text is required")
	} else if len(req.Text) > MaxTextLen {
		problems = append(problems, fmt.Sprintf("text is longer than %d bytes", MaxTextLen))
	}
	if req.Due == nil {
		problems = append(problems, "due is required (RFC 3339, e.g. 2026-12-24T18:00:00Z)")
	}
	if len(req.Tags) > MaxTags {
		problems = append(problems, fmt.Sprintf("at most %d tags", MaxTags))
	}
	seen := map[string]bool{}
	for _, t := range req.Tags {
		switch {
		case strings.TrimSpace(t) == "":
			problems = append(problems, "tags must not be blank")
		case len(t) > MaxTagLen:
			problems = append(problems, fmt.Sprintf("tag longer than %d bytes", MaxTagLen))
		case seen[t]:
			problems = append(problems, fmt.Sprintf("duplicate tag %q", t))
		}
		seen[t] = true
	}
	if len(problems) > 0 {
		return req, http.StatusBadRequest, errors.New(strings.Join(problems, "; "))
	}
	return req, 0, nil
}

func (s *server) createTask(w http.ResponseWriter, r *http.Request) {
	req, status, err := decodeCreate(w, r)
	if err != nil {
		writeError(w, status, err.Error())
		return
	}
	id := s.store.Create(req.Text, req.Tags, *req.Due)
	// Build the Location from the named route rather than by hand, so
	// changing the route pattern can't leave it pointing somewhere stale.
	loc, err := s.router.Get("task").URL("id", strconv.Itoa(id))
	if err != nil {
		panic(err) // a route/variable mismatch is a programming error
	}
	w.Header().Set("Location", loc.String())
	writeJSON(w, http.StatusCreated, map[string]int{"id": id})
}

func (s *server) listTasks(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, s.store.All())
}

func (s *server) deleteAllTasks(w http.ResponseWriter, _ *http.Request) {
	s.store.DeleteAll()
	w.WriteHeader(http.StatusNoContent)
}

// taskID reads {id}. The route's regexp already guarantees digits, but a
// number too big for an int can't be a task we handed out, so it's a 404,
// not a 400 or a crash.
func taskID(r *http.Request) (int, bool) {
	id, err := strconv.Atoi(mux.Vars(r)["id"])
	return id, err == nil
}

func (s *server) getTask(w http.ResponseWriter, r *http.Request) {
	id, ok := taskID(r)
	if !ok {
		writeError(w, http.StatusNotFound, "task not found")
		return
	}
	t, err := s.store.Get(id)
	if err != nil {
		writeError(w, http.StatusNotFound, "task not found")
		return
	}
	writeJSON(w, http.StatusOK, t)
}

func (s *server) deleteTask(w http.ResponseWriter, r *http.Request) {
	id, ok := taskID(r)
	if !ok || s.store.Delete(id) != nil {
		writeError(w, http.StatusNotFound, "task not found")
		return
	}
	w.WriteHeader(http.StatusNoContent)
}

func (s *server) tagTasks(w http.ResponseWriter, r *http.Request) {
	// With UseEncodedPath, mux hands back the variable still escaped.
	tag, err := url.PathUnescape(mux.Vars(r)["tag"])
	if err != nil {
		writeError(w, http.StatusBadRequest, "bad escape in tag")
		return
	}
	writeJSON(w, http.StatusOK, s.store.ByTag(tag))
}

func (s *server) dueTasks(w http.ResponseWriter, r *http.Request) {
	v := mux.Vars(r)
	// The regexps guarantee 1-4 digits, so Atoi can't fail here.
	year, _ := strconv.Atoi(v["year"])
	month, _ := strconv.Atoi(v["month"])
	day, _ := strconv.Atoi(v["day"])
	// time.Date quietly normalises Feb 30 to Mar 2; if the date changed,
	// it didn't exist.
	d := time.Date(year, time.Month(month), day, 0, 0, 0, 0, time.UTC)
	if d.Year() != year || int(d.Month()) != month || d.Day() != day {
		writeError(w, http.StatusBadRequest, fmt.Sprintf("%04d-%02d-%02d is not a real date", year, month, day))
		return
	}
	writeJSON(w, http.StatusOK, s.store.DueOn(year, time.Month(month), day))
}
