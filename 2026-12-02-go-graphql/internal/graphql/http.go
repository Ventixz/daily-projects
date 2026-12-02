package graphql

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"mime"
	"net/http"
	"time"
)

// Handler serves GraphQL over HTTP: POST with a JSON body, or GET with
// query/operationName/variables URL parameters (queries only).
type Handler struct {
	Schema       *Schema
	Timeout      time.Duration // per-request execution deadline; 0 means none
	MaxBodyBytes int64         // 0 means 1 MiB
}

func (h *Handler) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	var req Request
	switch r.Method {
	case http.MethodPost:
		ct, _, _ := mime.ParseMediaType(r.Header.Get("Content-Type"))
		if ct != "application/json" {
			httpError(w, http.StatusUnsupportedMediaType, "Content-Type must be application/json.")
			return
		}
		limit := h.MaxBodyBytes
		if limit <= 0 {
			limit = 1 << 20
		}
		dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, limit))
		dec.UseNumber() // keep integers exact until the Int/ID scalars see them
		if err := dec.Decode(&req); err != nil {
			var tooBig *http.MaxBytesError
			if errors.As(err, &tooBig) {
				httpError(w, http.StatusRequestEntityTooLarge, "Request body is too large.")
				return
			}
			httpError(w, http.StatusBadRequest, "Request body is not a valid GraphQL JSON request: "+err.Error())
			return
		}
		if dec.More() {
			httpError(w, http.StatusBadRequest, "Request body must contain a single JSON object.")
			return
		}
	case http.MethodGet:
		q := r.URL.Query()
		req.Query = q.Get("query")
		req.OperationName = q.Get("operationName")
		if vs := q.Get("variables"); vs != "" {
			dec := json.NewDecoder(bytes.NewReader([]byte(vs)))
			dec.UseNumber()
			if err := dec.Decode(&req.Variables); err != nil {
				httpError(w, http.StatusBadRequest, "The variables parameter must be a JSON object.")
				return
			}
		}
	default:
		w.Header().Set("Allow", "GET, POST")
		httpError(w, http.StatusMethodNotAllowed, "GraphQL only supports GET and POST requests.")
		return
	}
	if req.Query == "" {
		httpError(w, http.StatusBadRequest, "Must provide query string.")
		return
	}
	// GET must be safe: a mutation in a link or <img src> must not run.
	if r.Method == http.MethodGet {
		if doc, err := Parse(req.Query); err == nil {
			if kind, err := OperationKind(doc, req.OperationName); err == nil && kind != "query" {
				w.Header().Set("Allow", "POST")
				httpError(w, http.StatusMethodNotAllowed, "Can only perform a "+kind+" operation from a POST request.")
				return
			}
		}
	}
	ctx := r.Context()
	if h.Timeout > 0 {
		var cancel context.CancelFunc
		ctx, cancel = context.WithTimeout(ctx, h.Timeout)
		defer cancel()
	}
	resp := h.Schema.Execute(ctx, req)
	body, err := json.Marshal(resp)
	if err != nil {
		httpError(w, http.StatusInternalServerError, "Could not encode response.")
		return
	}
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.Header().Set("Cache-Control", "no-store")
	w.Write(body)
}

func httpError(w http.ResponseWriter, status int, msg string) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(status)
	json.NewEncoder(w).Encode(&Response{Errors: Errors{{Message: msg}}, noData: true})
}
