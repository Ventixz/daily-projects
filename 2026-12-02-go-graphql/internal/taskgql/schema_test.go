package taskgql

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"gqltasks/internal/graphql"
	"gqltasks/internal/taskstore"
)

// client talks to a real HTTP server running the task API.
type client struct {
	t   *testing.T
	url string
}

func newClient(t *testing.T) *client {
	t.Helper()
	s, err := NewSchema(taskstore.New())
	if err != nil {
		t.Fatal(err)
	}
	srv := httptest.NewServer(&graphql.Handler{Schema: s})
	t.Cleanup(srv.Close)
	return &client{t: t, url: srv.URL}
}

func (c *client) post(query string, vars map[string]any) string {
	c.t.Helper()
	body, _ := json.Marshal(map[string]any{"query": query, "variables": vars})
	resp, err := http.Post(c.url, "application/json", strings.NewReader(string(body)))
	if err != nil {
		c.t.Fatal(err)
	}
	defer resp.Body.Close()
	b, _ := io.ReadAll(resp.Body)
	return string(b)
}

const create = `mutation ($in: NewTask!) { createTask(input: $in) { id text tags due attachments { name date contents } } }`

func TestTaskAPIEndToEnd(t *testing.T) {
	c := newClient(t)
	got := c.post(create, map[string]any{"in": map[string]any{
		"text": "write part 7", "tags": []any{"go", "graphql"}, "due": "2026-12-03T09:00:00Z",
		"attachments": []any{map[string]any{"name": "notes.txt", "date": "2026-12-02T08:00:00+08:00", "contents": "hi"}},
	}})
	want := `{"data":{"createTask":{"id":"0","text":"write part 7","tags":["go","graphql"],"due":"2026-12-03T09:00:00Z","attachments":[{"name":"notes.txt","date":"2026-12-02T08:00:00+08:00","contents":"hi"}]}}}`
	if got != want {
		t.Fatalf("create:\n got %s\nwant %s", got, want)
	}
	// Literal input: tags and attachments fall back to their [] defaults.
	got = c.post(`mutation { createTask(input: {text: "second", due: "2026-12-04T10:00:00Z"}) { id tags attachments { name } } }`, nil)
	if got != `{"data":{"createTask":{"id":"1","tags":[],"attachments":[]}}}` {
		t.Fatalf("create with defaults: %s", got)
	}

	got = c.post(`{ all: getAllTasks { id } go: getTasksByTag(tag: "go") { text }
		due: getTasksByDue(due: "2026-12-04T23:59:59Z") { id } one: getTask(id: 1) { text } }`, nil)
	if got != `{"data":{"all":[{"id":"0"},{"id":"1"}],"go":[{"text":"write part 7"}],"due":[{"id":"1"}],"one":{"text":"second"}}}` {
		t.Fatalf("queries: %s", got)
	}

	// A missing task is a field error: null plus an error with its path; the rest still resolves.
	got = c.post(`{ getTask(id: "42") { id } getAllTasks { id } }`, nil)
	if !strings.Contains(got, `"message":"task with id=42 not found"`) || !strings.Contains(got, `"path":["getTask"]`) ||
		!strings.Contains(got, `"data":{"getTask":null,"getAllTasks":[{"id":"0"},{"id":"1"}]}`) {
		t.Fatalf("missing task: %s", got)
	}

	got = c.post(`mutation { a: deleteTask(id: 0) b: deleteTask(id: 0) }`, nil)
	if !strings.Contains(got, `"path":["b"]`) || !strings.HasSuffix(got, `"data":null}`) {
		t.Fatalf("delete twice (Boolean! error nulls the whole mutation result): %s", got)
	}
	// ...but the first delete did happen: data:null does not mean "nothing changed".
	if got = c.post(`{ getAllTasks { id } }`, nil); got != `{"data":{"getAllTasks":[{"id":"1"}]}}` {
		t.Fatalf("after the half-failed mutation: %s", got)
	}
	got = c.post(`mutation { deleteAllTasks }`, nil)
	if got != `{"data":{"deleteAllTasks":true}}` {
		t.Fatalf("deleteAll: %s", got)
	}
	if got = c.post(`{ getAllTasks { id } }`, nil); got != `{"data":{"getAllTasks":[]}}` {
		t.Fatalf("after deleteAll: %s", got)
	}
}

func TestTaskAPIInputErrors(t *testing.T) {
	c := newClient(t)
	cases := []struct {
		query string
		vars  map[string]any
		want  string
	}{
		{create, map[string]any{"in": map[string]any{"text": "x", "due": "tomorrow"}}, `Time cannot represent \"tomorrow\": expected RFC 3339`},
		{create, map[string]any{"in": map[string]any{"due": "2026-12-03T09:00:00Z"}}, `Field \"text\" of required type \"String!\" was not provided.`},
		{create, map[string]any{"in": map[string]any{"text": "x", "due": "2026-12-03T09:00:00Z", "owner": "bob"}}, `Field \"owner\" is not defined by type \"NewTask\".`},
		{`mutation { createTask(input: {text: "x", due: 5}) { id } }`, nil, `Time must be an RFC 3339 string`},
		{`mutation { createTask(input: {text: "   ", due: "2026-12-03T09:00:00Z"}) { id } }`, nil, `task text must not be empty`},
		{`{ getTask(id: "abc") { id } }`, nil, `invalid task id \"abc\"`},
		{`{ getTask(id: 1.5) { id } }`, nil, `ID cannot represent a non-string and non-integer value: 1.5`},
		{`{ getAllTasks { id attachments { name attachments } } }`, nil, `Cannot query field \"attachments\" on type \"Attachment\".`},
	}
	for _, tc := range cases {
		if got := c.post(tc.query, tc.vars); !strings.Contains(got, tc.want) {
			t.Errorf("%s %v\n got %s\nwant %s", tc.query, tc.vars, got, tc.want)
		}
	}
}

func TestTaskSchemaIntrospection(t *testing.T) {
	c := newClient(t)
	got := c.post(`{ __type(name: "NewTask") { inputFields { name defaultValue } } t: __type(name: "Time") { kind specifiedByURL } }`, nil)
	want := `{"data":{"__type":{"inputFields":[{"name":"text","defaultValue":null},{"name":"tags","defaultValue":"[]"},{"name":"due","defaultValue":null},{"name":"attachments","defaultValue":"[]"}]},"t":{"kind":"SCALAR","specifiedByURL":"https://www.rfc-editor.org/rfc/rfc3339"}}}`
	if got != want {
		t.Fatalf("\n got %s\nwant %s", got, want)
	}
}

func TestDepthLimit(t *testing.T) {
	c := newClient(t)
	deep := `{ __schema { types { fields { type { ofType { ofType { ofType { ofType { ofType { ofType { name } } } } } } } } } } }`
	if got := c.post(deep, nil); !strings.Contains(got, "exceeds the maximum of 10") {
		t.Fatalf("got %s", got)
	}
}
