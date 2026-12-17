package server

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	"github.com/gorilla/mux"

	"taskserver/internal/taskstore"
)

type syncBuffer struct {
	mu  sync.Mutex
	buf bytes.Buffer
}

func (b *syncBuffer) Write(p []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.Write(p)
}

func (b *syncBuffer) String() string {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.String()
}

type fixture struct {
	t     *testing.T
	h     http.Handler
	store *taskstore.Store
	logs  *syncBuffer
}

func newFixture(t *testing.T) *fixture {
	logs := &syncBuffer{}
	store := taskstore.New()
	return &fixture{t: t, h: New(store, log.New(logs, "", 0)), store: store, logs: logs}
}

func (f *fixture) do(method, target, contentType, body string) *httptest.ResponseRecorder {
	f.t.Helper()
	req := httptest.NewRequest(method, target, strings.NewReader(body))
	if contentType != "" {
		req.Header.Set("Content-Type", contentType)
	}
	rec := httptest.NewRecorder()
	f.h.ServeHTTP(rec, req)
	return rec
}

func (f *fixture) create(body string) int {
	f.t.Helper()
	rec := f.do("POST", "/task/", "application/json", body)
	if rec.Code != http.StatusCreated {
		f.t.Fatalf("create %s: %d %s", body, rec.Code, rec.Body)
	}
	var out struct{ ID int }
	if err := json.Unmarshal(rec.Body.Bytes(), &out); err != nil {
		f.t.Fatal(err)
	}
	return out.ID
}

func decode[T any](t *testing.T, rec *httptest.ResponseRecorder) T {
	t.Helper()
	var v T
	if ct := rec.Header().Get("Content-Type"); ct != "application/json" {
		t.Fatalf("Content-Type = %q", ct)
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &v); err != nil {
		t.Fatalf("decode %q: %v", rec.Body, err)
	}
	return v
}

func ids(tasks []taskstore.Task) []int {
	out := []int{}
	for _, t := range tasks {
		out = append(out, t.ID)
	}
	return out
}

func wantStatus(t *testing.T, rec *httptest.ResponseRecorder, code int) {
	t.Helper()
	if rec.Code != code {
		t.Fatalf("status %d, want %d; body %s", rec.Code, code, rec.Body)
	}
}

func wantError(t *testing.T, rec *httptest.ResponseRecorder, code int, contains string) {
	t.Helper()
	wantStatus(t, rec, code)
	e := decode[map[string]string](t, rec)
	if !strings.Contains(e["error"], contains) {
		t.Fatalf("error %q does not mention %q", e["error"], contains)
	}
}

// ---- happy paths ----

func TestCreateThenGet(t *testing.T) {
	f := newFixture(t)
	rec := f.do("POST", "/task/", "application/json; charset=utf-8",
		`{"text":"write tests","tags":["go","work"],"due":"2026-12-20T09:30:00+01:00"}`)
	wantStatus(t, rec, http.StatusCreated)
	if loc := rec.Header().Get("Location"); loc != "/task/1/" {
		t.Fatalf("Location = %q", loc)
	}
	if got := decode[map[string]int](t, rec); got["id"] != 1 {
		t.Fatalf("id = %v", got)
	}

	rec = f.do("GET", "/task/1/", "", "")
	wantStatus(t, rec, http.StatusOK)
	task := decode[taskstore.Task](t, rec)
	if task.ID != 1 || task.Text != "write tests" || len(task.Tags) != 2 {
		t.Fatalf("task = %+v", task)
	}
	// The offset survives the round trip.
	if !strings.Contains(rec.Body.String(), `"due":"2026-12-20T09:30:00+01:00"`) {
		t.Fatalf("due lost its offset: %s", rec.Body)
	}
}

func TestListIsSortedAndEmptyListIsArray(t *testing.T) {
	f := newFixture(t)
	rec := f.do("GET", "/task/", "", "")
	wantStatus(t, rec, http.StatusOK)
	if strings.TrimSpace(rec.Body.String()) != "[]" {
		t.Fatalf("empty list = %s, want []", rec.Body)
	}
	for i := 0; i < 12; i++ {
		f.create(`{"text":"t","due":"2026-12-20T00:00:00Z"}`)
	}
	got := ids(decode[[]taskstore.Task](t, f.do("GET", "/task/", "", "")))
	for i, id := range got {
		if id != i+1 {
			t.Fatalf("list order %v", got)
		}
	}
	// A task with no tags lists them as [], not null.
	if strings.Contains(f.do("GET", "/task/1/", "", "").Body.String(), "null") {
		t.Fatal("tags serialised as null")
	}
}

func TestDeleteOneAndAll(t *testing.T) {
	f := newFixture(t)
	a := f.create(`{"text":"a","due":"2026-12-20T00:00:00Z"}`)
	b := f.create(`{"text":"b","due":"2026-12-20T00:00:00Z"}`)

	wantStatus(t, f.do("DELETE", fmt.Sprintf("/task/%d/", a), "", ""), http.StatusNoContent)
	wantError(t, f.do("GET", fmt.Sprintf("/task/%d/", a), "", ""), http.StatusNotFound, "not found")
	wantError(t, f.do("DELETE", fmt.Sprintf("/task/%d/", a), "", ""), http.StatusNotFound, "not found")
	wantStatus(t, f.do("GET", fmt.Sprintf("/task/%d/", b), "", ""), http.StatusOK)

	wantStatus(t, f.do("DELETE", "/task/", "", ""), http.StatusNoContent)
	if got := decode[[]taskstore.Task](t, f.do("GET", "/task/", "", "")); len(got) != 0 {
		t.Fatalf("after DELETE /task/: %v", got)
	}
	if id := f.create(`{"text":"c","due":"2026-12-20T00:00:00Z"}`); id != 3 {
		t.Fatalf("id after delete-all = %d, want 3 (ids are never reused)", id)
	}
}

func TestTagRoute(t *testing.T) {
	f := newFixture(t)
	f.create(`{"text":"a","tags":["home"],"due":"2026-12-20T00:00:00Z"}`)
	f.create(`{"text":"b","tags":["work","home"],"due":"2026-12-20T00:00:00Z"}`)
	f.create(`{"text":"c","tags":["c++","q1/q2","two words"],"due":"2026-12-20T00:00:00Z"}`)

	if got := ids(decode[[]taskstore.Task](t, f.do("GET", "/tag/home/", "", ""))); fmt.Sprint(got) != "[1 2]" {
		t.Fatalf("home: %v", got)
	}
	if got := decode[[]taskstore.Task](t, f.do("GET", "/tag/nobody/", "", "")); len(got) != 0 {
		t.Fatalf("unknown tag: %v", got)
	}
	// Escaped characters, including an escaped slash, reach the store decoded.
	for _, p := range []string{"/tag/c++/", "/tag/q1%2Fq2/", "/tag/two%20words/"} {
		if got := ids(decode[[]taskstore.Task](t, f.do("GET", p, "", ""))); fmt.Sprint(got) != "[3]" {
			t.Fatalf("%s: %v", p, got)
		}
	}
	// An unescaped slash is a different path, not a tag.
	wantStatus(t, f.do("GET", "/tag/q1/q2/", "", ""), http.StatusNotFound)
}

func TestDueRoute(t *testing.T) {
	f := newFixture(t)
	f.create(`{"text":"utc","due":"2026-12-17T12:00:00Z"}`)
	f.create(`{"text":"east","due":"2026-12-18T01:00:00+05:00"}`) // the 17th in UTC
	f.create(`{"text":"leap","due":"2028-02-29T08:00:00Z"}`)

	if got := ids(decode[[]taskstore.Task](t, f.do("GET", "/due/2026/12/17/", "", ""))); fmt.Sprint(got) != "[1]" {
		t.Fatalf("17th: %v", got)
	}
	for _, p := range []string{"/due/2026/12/18/"} {
		if got := ids(decode[[]taskstore.Task](t, f.do("GET", p, "", ""))); fmt.Sprint(got) != "[2]" {
			t.Fatalf("%s: %v", p, got)
		}
	}
	// Single-digit and zero-padded month/day both work.
	for _, p := range []string{"/due/2028/2/29/", "/due/2028/02/29/"} {
		if got := ids(decode[[]taskstore.Task](t, f.do("GET", p, "", ""))); fmt.Sprint(got) != "[3]" {
			t.Fatalf("leap day %s: %v", p, got)
		}
	}
	if got := decode[[]taskstore.Task](t, f.do("GET", "/due/2026/01/01/", "", "")); len(got) != 0 {
		t.Fatalf("empty day: %v", got)
	}

	for _, p := range []string{"/due/2026/02/30/", "/due/2027/02/29/", "/due/2026/13/01/", "/due/2026/00/10/", "/due/2026/12/0/", "/due/2026/04/31/"} {
		wantError(t, f.do("GET", p, "", ""), http.StatusBadRequest, "not a real date")
	}
	// Shapes the route regexps reject are 404s: the URL names nothing.
	for _, p := range []string{"/due/26/12/17/", "/due/2026/123/1/", "/due/2026/dec/17/", "/due/2026/12/"} {
		wantStatus(t, f.do("GET", p, "", ""), http.StatusNotFound)
	}
}

func TestHeadWorksLikeGetWithoutBody(t *testing.T) {
	f := newFixture(t)
	f.create(`{"text":"a","due":"2026-12-20T00:00:00Z"}`)
	srv := httptest.NewServer(f.h)
	defer srv.Close()
	for _, p := range []string{"/task/", "/task/1/", "/tag/x/", "/due/2026/12/20/"} {
		resp, err := http.Head(srv.URL + p)
		if err != nil {
			t.Fatal(err)
		}
		body, _ := io.ReadAll(resp.Body)
		resp.Body.Close()
		if resp.StatusCode != 200 || len(body) != 0 || resp.Header.Get("Content-Type") != "application/json" {
			t.Fatalf("HEAD %s: %d, %d body bytes, %q", p, resp.StatusCode, len(body), resp.Header.Get("Content-Type"))
		}
	}
}

// ---- ids ----

func TestTaskIDEdgeCases(t *testing.T) {
	f := newFixture(t)
	f.create(`{"text":"a","due":"2026-12-20T00:00:00Z"}`)
	// Too large for an int: no such task, and no panic.
	wantError(t, f.do("GET", "/task/99999999999999999999999/", "", ""), http.StatusNotFound, "not found")
	wantError(t, f.do("DELETE", "/task/99999999999999999999999/", "", ""), http.StatusNotFound, "not found")
	wantError(t, f.do("GET", "/task/0/", "", ""), http.StatusNotFound, "not found")
	// Not digits: the route doesn't match at all.
	for _, p := range []string{"/task/-1/", "/task/abc/", "/task/1e3/", "/task/%31/"} {
		wantError(t, f.do("GET", p, "", ""), http.StatusNotFound, "no such resource")
	}
}

// ---- create validation ----

func TestCreateRejectsBadBodies(t *testing.T) {
	cases := []struct {
		name, ctype, body string
		code              int
		mention           string
	}{
		{"no content type", "", `{"text":"a","due":"2026-12-20T00:00:00Z"}`, 415, "application/json"},
		{"form content type", "application/x-www-form-urlencoded", `text=a`, 415, "application/json"},
		{"broken json", "application/json", `{"text":`, 400, "invalid JSON"},
		{"array", "application/json", `[1,2]`, 400, "invalid JSON"},
		{"two objects", "application/json", `{"text":"a","due":"2026-12-20T00:00:00Z"}{}`, 400, "single JSON object"},
		{"trailing garbage", "application/json", `{"text":"a","due":"2026-12-20T00:00:00Z"} x`, 400, "single JSON object"},
		{"unknown field", "application/json", `{"text":"a","due":"2026-12-20T00:00:00Z","id":7}`, 400, `unknown field "id"`},
		{"missing text", "application/json", `{"due":"2026-12-20T00:00:00Z"}`, 400, "text is required"},
		{"blank text", "application/json", `{"text":"  \t","due":"2026-12-20T00:00:00Z"}`, 400, "text is required"},
		{"missing due", "application/json", `{"text":"a"}`, 400, "due is required"},
		{"null due", "application/json", `{"text":"a","due":null}`, 400, "due is required"},
		{"date-only due", "application/json", `{"text":"a","due":"2026-12-20"}`, 400, "invalid JSON"},
		{"text wrong type", "application/json", `{"text":5,"due":"2026-12-20T00:00:00Z"}`, 400, "invalid JSON"},
		{"blank tag", "application/json", `{"text":"a","tags":[""],"due":"2026-12-20T00:00:00Z"}`, 400, "blank"},
		{"duplicate tag", "application/json", `{"text":"a","tags":["x","x"],"due":"2026-12-20T00:00:00Z"}`, 400, `duplicate tag "x"`},
		{"text too long", "application/json", `{"text":"` + strings.Repeat("a", MaxTextLen+1) + `","due":"2026-12-20T00:00:00Z"}`, 400, "longer than"},
		{"tag too long", "application/json", `{"text":"a","tags":["` + strings.Repeat("t", MaxTagLen+1) + `"],"due":"2026-12-20T00:00:00Z"}`, 400, "tag longer"},
		{"too many tags", "application/json", `{"text":"a","tags":[` + manyTags(MaxTags+1) + `],"due":"2026-12-20T00:00:00Z"}`, 400, "at most"},
		{"everything wrong at once", "application/json", `{"text":"","tags":[""]}`, 400, "text is required; due is required"},
		{"huge body", "application/json", `{"text":"` + strings.Repeat("a", MaxBodyBytes) + `"}`, 413, "larger than"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			f := newFixture(t)
			wantError(t, f.do("POST", "/task/", c.ctype, c.body), c.code, c.mention)
			if n := len(f.store.All()); n != 0 {
				t.Fatalf("rejected body still stored %d task(s)", n)
			}
		})
	}
}

func manyTags(n int) string {
	tags := make([]string, n)
	for i := range tags {
		tags[i] = fmt.Sprintf(`"t%d"`, i)
	}
	return strings.Join(tags, ",")
}

func TestCreateAcceptsLimits(t *testing.T) {
	f := newFixture(t)
	f.create(`{"text":"` + strings.Repeat("a", MaxTextLen) + `","tags":[` + manyTags(MaxTags) + `],"due":"2026-12-20T00:00:00Z"}`)
}

// ---- routing behaviour around mux ----

func TestMethodNotAllowedHasAllowHeader(t *testing.T) {
	f := newFixture(t)
	cases := map[string]string{
		"/task/":           "GET, HEAD, POST, DELETE",
		"/task/1/":         "GET, HEAD, DELETE",
		"/tag/x/":          "GET, HEAD",
		"/due/2026/12/17/": "GET, HEAD",
	}
	for p, allow := range cases {
		for _, m := range []string{"PUT", "PATCH"} {
			rec := f.do(m, p, "application/json", `{}`)
			wantError(t, rec, http.StatusMethodNotAllowed, "not allowed")
			if got := rec.Header().Get("Allow"); got != allow {
				t.Fatalf("%s %s: Allow = %q, want %q", m, p, got, allow)
			}
		}
	}
	wantStatus(t, f.do("POST", "/tag/x/", "application/json", `{}`), http.StatusMethodNotAllowed)
}

func TestUnknownPathIsJSON404(t *testing.T) {
	f := newFixture(t)
	for _, p := range []string{"/", "/tasks/", "/task/1/extra/", "/nope"} {
		wantError(t, f.do("GET", p, "", ""), http.StatusNotFound, "no such resource")
	}
}

func TestMissingSlashRedirectKeepsMethod(t *testing.T) {
	f := newFixture(t)
	cases := []struct {
		method, target string
		code           int
		loc            string
	}{
		{"GET", "/task", 301, "/task/"},
		{"HEAD", "/task/1", 301, "/task/1/"},
		{"GET", "/task/1?pretty=1", 301, "/task/1/?pretty=1"},
		{"POST", "/task", 308, "/task/"},
		{"DELETE", "/task/1", 308, "/task/1/"},
		{"GET", "/due/2026/12/17", 301, "/due/2026/12/17/"},
		{"GET", "/tag/q1%2Fq2", 301, "/tag/q1%2Fq2/"},
		// Messy paths are cleaned the same way, keeping the escape.
		{"GET", "/task//1/", 301, "/task/1/"},
		{"POST", "/x/../task/", 308, "/task/"},
		{"GET", "/tag/./a%2Fb", 301, "/tag/a%2Fb/"},
		// A cleaned path never starts with "//", so it can't redirect off-site.
		{"GET", "//evil.example/task/", 301, "/evil.example/task/"},
	}
	for _, c := range cases {
		req := httptest.NewRequest(c.method, "http://example.test"+c.target, nil)
		rec := httptest.NewRecorder()
		f.h.ServeHTTP(rec, req)
		if rec.Code != c.code || rec.Header().Get("Location") != c.loc {
			t.Fatalf("%s %s: %d Location %q, want %d %q", c.method, c.target, rec.Code, rec.Header().Get("Location"), c.code, c.loc)
		}
	}
	// No redirect toward a path that doesn't exist either.
	wantStatus(t, f.do("GET", "/nothing", "", ""), http.StatusNotFound)
}

func TestPostWithoutSlashSurvivesRealClient(t *testing.T) {
	// Go's client follows 308 by resending the same method and body;
	// with a 301 it would have switched to GET and listed tasks instead.
	f := newFixture(t)
	srv := httptest.NewServer(f.h)
	defer srv.Close()
	resp, err := http.Post(srv.URL+"/task", "application/json",
		strings.NewReader(`{"text":"via redirect","due":"2026-12-20T00:00:00Z"}`))
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	if resp.StatusCode != http.StatusCreated {
		t.Fatalf("status %d, want 201", resp.StatusCode)
	}
	if got := f.store.All(); len(got) != 1 || got[0].Text != "via redirect" {
		t.Fatalf("store = %+v", got)
	}
}

// ---- middleware ----

func TestLoggingSeesEveryResponse(t *testing.T) {
	f := newFixture(t)
	f.do("GET", "/task/", "", "")
	f.do("GET", "/missing/", "", "")
	f.do("PUT", "/task/", "", "")
	f.do("GET", "/task", "", "")
	f.do("GET", "/task/%0A200-forged/", "", "")
	logs := f.logs.String()
	for _, want := range []string{
		`GET "/task/" 200`,
		`GET "/missing/" 404`,
		`PUT "/task/" 405`,
		`GET "/task" 301`,
	} {
		if !strings.Contains(logs, want) {
			t.Fatalf("log missing %q:\n%s", want, logs)
		}
	}
	if n := strings.Count(logs, "\n"); n != 5 {
		t.Fatalf("%d log lines for 5 requests (a newline in the path must not split a line):\n%s", n, logs)
	}
}

// This test pins down the mux behaviour that New works around: middleware
// added with r.Use only runs when a route matched.
func TestMuxUseSkipsUnmatchedRequests(t *testing.T) {
	var seen []string
	r := mux.NewRouter()
	r.Use(func(next http.Handler) http.Handler {
		return http.HandlerFunc(func(w http.ResponseWriter, req *http.Request) {
			seen = append(seen, req.Method+" "+req.URL.Path)
			next.ServeHTTP(w, req)
		})
	})
	r.HandleFunc("/a/", func(http.ResponseWriter, *http.Request) {}).Methods("GET")
	for _, req := range []*http.Request{
		httptest.NewRequest("GET", "/a/", nil),
		httptest.NewRequest("GET", "/b/", nil),
		httptest.NewRequest("POST", "/a/", nil),
	} {
		r.ServeHTTP(httptest.NewRecorder(), req)
	}
	if fmt.Sprint(seen) != "[GET /a/]" {
		t.Fatalf("r.Use middleware saw %v", seen)
	}
}

func TestRecovererTurnsPanicInto500(t *testing.T) {
	logs := &syncBuffer{}
	s := &server{log: log.New(logs, "", 0)}
	h := s.logging(s.recoverer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		panic("boom")
	})))
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest("GET", "/x", nil))
	wantError(t, rec, http.StatusInternalServerError, "internal error")
	if strings.Contains(rec.Body.String(), "boom") {
		t.Fatal("panic value leaked to the client")
	}
	if !strings.Contains(logs.String(), "panic serving GET \"/x\": boom") || !strings.Contains(logs.String(), `GET "/x" 500`) {
		t.Fatalf("logs:\n%s", logs)
	}
}

func TestRecovererLetsErrAbortHandlerThrough(t *testing.T) {
	s := &server{log: log.New(io.Discard, "", 0)}
	h := s.recoverer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		panic(http.ErrAbortHandler)
	}))
	defer func() {
		if recover() != http.ErrAbortHandler {
			t.Fatal("ErrAbortHandler was swallowed")
		}
	}()
	h.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest("GET", "/", nil))
}

// ---- concurrency over real HTTP ----

func TestConcurrentCreatesOverHTTP(t *testing.T) {
	f := newFixture(t)
	srv := httptest.NewServer(f.h)
	defer srv.Close()
	const n = 200
	var wg sync.WaitGroup
	locs := make(chan string, n)
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			body := fmt.Sprintf(`{"text":"t%d","tags":["bulk"],"due":"2026-12-20T00:00:00Z"}`, i)
			resp, err := http.Post(srv.URL+"/task/", "application/json", strings.NewReader(body))
			if err != nil {
				t.Error(err)
				return
			}
			resp.Body.Close()
			if resp.StatusCode != 201 {
				t.Errorf("status %d", resp.StatusCode)
			}
			locs <- resp.Header.Get("Location")
		}(i)
	}
	wg.Wait()
	close(locs)
	seen := map[string]bool{}
	for l := range locs {
		if seen[l] {
			t.Fatalf("Location %s returned twice", l)
		}
		seen[l] = true
	}
	resp, err := http.Get(srv.URL + "/tag/bulk/")
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	var tasks []taskstore.Task
	json.NewDecoder(resp.Body).Decode(&tasks)
	if len(tasks) != n {
		t.Fatalf("%d tasks, want %d", len(tasks), n)
	}
}

func TestCleanPath(t *testing.T) {
	cases := map[string]string{
		"":             "/",
		"/":            "/",
		"a/b":          "/a/b",
		"//a//b//":     "/a/b/",
		"/a/./b/../c":  "/a/c",
		"/../../etc":   "/etc",
		"/task/%2F/":   "/task/%2F/",
		"//evil.test/": "/evil.test/",
	}
	for in, want := range cases {
		if got := cleanPath(in); got != want {
			t.Errorf("cleanPath(%q) = %q, want %q", in, got, want)
		}
	}
}
