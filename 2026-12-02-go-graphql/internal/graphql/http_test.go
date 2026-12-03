package graphql

import (
	"io"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strings"
	"testing"
	"time"
)

func do(t *testing.T, h http.Handler, method, target, ctype, body string) (int, http.Header, string) {
	t.Helper()
	req := httptest.NewRequest(method, target, strings.NewReader(body))
	if ctype != "" {
		req.Header.Set("Content-Type", ctype)
	}
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	b, _ := io.ReadAll(rec.Body)
	return rec.Code, rec.Header(), strings.TrimSpace(string(b))
}

func TestHTTPPostAndGet(t *testing.T) {
	s, _ := testSchema(t)
	h := &Handler{Schema: s, Timeout: time.Second}

	code, hdr, body := do(t, h, "POST", "/graphql", "application/json; charset=utf-8",
		`{"query":"query ($n: String) { hello(name: $n) }","variables":{"n":"http"},"extensions":{}}`)
	if code != 200 || body != `{"data":{"hello":"hello http"}}` || !strings.HasPrefix(hdr.Get("Content-Type"), "application/json") {
		t.Fatalf("POST: %d %s", code, body)
	}

	q := url.Values{"query": {"query Q($n: Int) { echo(n: $n) }"}, "variables": {`{"n": 2147483647}`}, "operationName": {"Q"}}
	code, _, body = do(t, h, "GET", "/graphql?"+q.Encode(), "", "")
	if code != 200 || body != `{"data":{"echo":"{\"n\":2147483647,\"nn\":7}"}}` {
		t.Fatalf("GET: %d %s", code, body)
	}

	// Validation errors are still a well-formed GraphQL response: 200, no data.
	code, _, body = do(t, h, "POST", "/graphql", "application/json", `{"query":"{ nope }"}`)
	if code != 200 || !strings.HasPrefix(body, `{"errors":`) || strings.Contains(body, `"data"`) {
		t.Fatalf("validation: %d %s", code, body)
	}
}

func TestHTTPRejectsBadRequests(t *testing.T) {
	s, added := testSchema(t)
	h := &Handler{Schema: s, MaxBodyBytes: 256}
	mutation := url.Values{"query": {"mutation { add(n: 1) }"}}
	cases := []struct {
		method, target, ctype, body string
		code                        int
		want                        string
	}{
		{"POST", "/graphql", "text/plain", `{"query":"{ hello }"}`, 415, "Content-Type must be application/json"},
		{"POST", "/graphql", "application/json", `{"query":`, 400, "not a valid GraphQL JSON request"},
		{"POST", "/graphql", "application/json", `{"query":"{ hello }"} {"query":"{ hello }"}`, 400, "single JSON object"},
		{"POST", "/graphql", "application/json", `{"variables":{}}`, 400, "Must provide query string"},
		{"POST", "/graphql", "application/json", `{"query":"{ hello }","variables":[1]}`, 400, "not a valid GraphQL JSON request"},
		{"POST", "/graphql", "application/json", `{"query":"` + strings.Repeat(" ", 300) + `{ hello }"}`, 413, "too large"},
		{"GET", "/graphql?query=%7Bhello%7D&variables=nope", "", "", 400, "variables parameter must be a JSON object"},
		{"GET", "/graphql?" + mutation.Encode(), "", "", 405, "Can only perform a mutation operation from a POST request."},
		{"PUT", "/graphql", "application/json", `{"query":"{ hello }"}`, 405, "only supports GET and POST"},
	}
	for _, c := range cases {
		code, hdr, body := do(t, h, c.method, c.target, c.ctype, c.body)
		if code != c.code || !strings.Contains(body, c.want) {
			t.Errorf("%s %s %s: got %d %s, want %d %q", c.method, c.target, c.body, code, body, c.code, c.want)
		}
		if code == 405 && hdr.Get("Allow") == "" {
			t.Errorf("%s %s: 405 without Allow header", c.method, c.target)
		}
	}
	if len(*added) != 0 {
		t.Fatalf("the mutation sent over GET ran: %v", *added)
	}
}
