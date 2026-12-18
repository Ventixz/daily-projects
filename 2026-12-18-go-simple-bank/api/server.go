// Package api is the HTTP layer. The course builds it on Gin; this uses the
// standard library's ServeMux, whose Go 1.22 patterns ("POST /accounts",
// "GET /accounts/{id}") cover the routing Gin was doing.
package api

import (
	"encoding/json"
	"errors"
	"io"
	"log/slog"
	"net/http"
	"strings"
	"time"

	"simplebank/db"
	"simplebank/token"
)

type Server struct {
	store         db.Store
	tokens        token.Maker
	tokenDuration time.Duration
	log           *slog.Logger
	mux           *http.ServeMux
}

func NewServer(store db.Store, tokens token.Maker, tokenDuration time.Duration, log *slog.Logger) *Server {
	if log == nil {
		log = slog.New(slog.NewTextHandler(io.Discard, nil))
	}
	s := &Server{store: store, tokens: tokens, tokenDuration: tokenDuration, log: log, mux: http.NewServeMux()}

	s.mux.HandleFunc("POST /users", s.createUser)
	s.mux.HandleFunc("POST /users/login", s.loginUser)

	s.mux.Handle("POST /accounts", s.auth(s.createAccount))
	s.mux.Handle("GET /accounts/{id}", s.auth(s.getAccount))
	s.mux.Handle("GET /accounts", s.auth(s.listAccounts))
	s.mux.Handle("POST /transfers", s.auth(s.createTransfer))

	s.mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) {
		writeJSON(w, http.StatusOK, map[string]string{"status": "ok"})
	})
	return s
}

func (s *Server) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	start := time.Now()
	rec := &statusRecorder{ResponseWriter: w, status: http.StatusOK}
	defer func() {
		if p := recover(); p != nil {
			s.log.Error("panic", "path", r.URL.Path, "panic", p)
			if !rec.wrote {
				writeError(rec, http.StatusInternalServerError, "internal error")
			}
		}
		// The token is never logged; only method, path and outcome.
		s.log.Info("request", "method", r.Method, "path", r.URL.Path, "status", rec.status, "dur", time.Since(start))
	}()
	if h, pattern := s.mux.Handler(r); pattern == "" {
		// No route matched. Let the mux decide between 404 and 405 (it
		// also sets Allow), then answer in JSON like everything else.
		probe := &codeOnly{header: http.Header{}}
		h.ServeHTTP(probe, r)
		if allow := probe.header.Get("Allow"); allow != "" {
			rec.Header().Set("Allow", allow)
		}
		writeError(rec, probe.code, strings.ToLower(http.StatusText(probe.code)))
		return
	}
	s.mux.ServeHTTP(rec, r)
}

// codeOnly records the status and headers a handler sets and drops the body.
type codeOnly struct {
	header http.Header
	code   int
}

func (c *codeOnly) Header() http.Header         { return c.header }
func (c *codeOnly) Write(b []byte) (int, error) { return len(b), nil }
func (c *codeOnly) WriteHeader(code int)        { c.code = code }

type statusRecorder struct {
	http.ResponseWriter
	status int
	wrote  bool
}

func (r *statusRecorder) WriteHeader(code int) {
	r.status, r.wrote = code, true
	r.ResponseWriter.WriteHeader(code)
}

func (r *statusRecorder) Write(b []byte) (int, error) {
	r.wrote = true
	return r.ResponseWriter.Write(b)
}

// ---- JSON helpers

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

type errorBody struct {
	Error  string            `json:"error"`
	Fields map[string]string `json:"fields,omitempty"`
}

func writeError(w http.ResponseWriter, status int, msg string) {
	writeJSON(w, status, errorBody{Error: msg})
}

const maxBody = 1 << 16

// decodeJSON reads exactly one JSON object with no unknown fields. It writes
// the error response itself and returns false on failure.
func decodeJSON(w http.ResponseWriter, r *http.Request, dst any) bool {
	if ct := r.Header.Get("Content-Type"); !strings.HasPrefix(ct, "application/json") {
		writeError(w, http.StatusUnsupportedMediaType, "Content-Type must be application/json")
		return false
	}
	dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, maxBody))
	dec.DisallowUnknownFields()
	if err := dec.Decode(dst); err != nil {
		var tooBig *http.MaxBytesError
		if errors.As(err, &tooBig) {
			writeError(w, http.StatusRequestEntityTooLarge, "body too large")
		} else {
			writeError(w, http.StatusBadRequest, "invalid JSON body: "+cleanJSONError(err))
		}
		return false
	}
	if dec.More() {
		writeError(w, http.StatusBadRequest, "body must hold a single JSON object")
		return false
	}
	return true
}

// cleanJSONError keeps the decoder's message useful without echoing Go type
// names for the common cases.
func cleanJSONError(err error) string {
	var typeErr *json.UnmarshalTypeError
	if errors.As(err, &typeErr) {
		return "field " + typeErr.Field + " has the wrong type"
	}
	if errors.Is(err, io.EOF) {
		return "empty body"
	}
	return err.Error()
}

// ---- validation

type fieldErrors map[string]string

func (f fieldErrors) check(ok bool, field, msg string) {
	if !ok {
		if _, seen := f[field]; !seen {
			f[field] = msg
		}
	}
}

func (f fieldErrors) respond(w http.ResponseWriter) bool {
	if len(f) == 0 {
		return false
	}
	writeJSON(w, http.StatusUnprocessableEntity, errorBody{Error: "validation failed", Fields: f})
	return true
}

// Supported currencies. The course adds a custom Gin validator for this; here
// it's a map lookup.
var currencies = map[string]bool{"USD": true, "EUR": true, "CAD": true}
