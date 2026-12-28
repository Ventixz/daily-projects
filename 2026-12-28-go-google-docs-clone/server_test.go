package main

import (
	"bufio"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"docs/store"
)

const (
	alice = "alice-secret-0123456789"
	bob   = "bob-secret-0123456789"
)

type app struct {
	*testing.T
	url, id string
}

func newApp(t *testing.T) app {
	st, err := store.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	srv := httptest.NewServer((&server{store: st, beat: 50 * time.Millisecond}).handler())
	t.Cleanup(srv.Close)
	a := app{t, srv.URL, ""}
	_, body := a.do("POST", "/api/docs", "", "")
	var out struct{ ID string }
	json.Unmarshal([]byte(body), &out)
	if out.ID == "" {
		t.Fatal(body)
	}
	a.id = out.ID
	return a
}

func (a app) request(method, path, client, body string, head ...string) *http.Response {
	a.Helper()
	req, _ := http.NewRequest(method, a.url+path, strings.NewReader(body))
	if client != "" {
		req.Header.Set("X-Client", client)
	}
	for i := 0; i < len(head); i += 2 {
		req.Header.Set(head[i], head[i+1])
	}
	res, err := http.DefaultClient.Do(req)
	if err != nil {
		a.Fatal(err)
	}
	return res
}

func (a app) do(method, path, client, body string, head ...string) (int, string) {
	a.Helper()
	res := a.request(method, path, client, body, head...)
	defer res.Body.Close()
	b, _ := io.ReadAll(res.Body)
	return res.StatusCode, string(b)
}

func (a app) edit(client, body string) {
	a.Helper()
	if code, out := a.do("POST", "/api/docs/"+a.id+"/ops", client, body); code != 200 {
		a.Fatal(code, out)
	}
}

// listen returns a function that gives the next message that isn't a beat.
func (a app) listen(id, client, rev string) func() string {
	a.Helper()
	res := a.request("GET", "/api/docs/"+id+"/stream?rev="+rev, client, "")
	if res.StatusCode != 200 {
		a.Fatal(res.Status)
	}
	a.Cleanup(func() { res.Body.Close() })
	lines := bufio.NewScanner(res.Body)
	return func() string {
		a.Helper()
		for lines.Scan() {
			if !strings.Contains(lines.Text(), `"beat"`) {
				return lines.Text()
			}
		}
		a.Fatal("the stream ended")
		return ""
	}
}

func (a app) expect(got, want string) {
	a.Helper()
	if got != want {
		a.Errorf("\ngot  %s\nwant %s", got, want)
	}
}

func TestStream(t *testing.T) {
	a := newApp(t)
	a.edit(alice, `{"seq":1,"rev":0,"op":[{"i":"secret"},{"r":1}]}`)
	a.edit(alice, `{"seq":2,"rev":1,"op":[{"d":6},{"i":"hi"},{"r":1}]}`)
	al := store.PublicID(alice)

	next := a.listen(a.id, alice, "0")
	a.expect(next(), `{"type":"op","rev":1,"client":"`+al+`","mine":true,"seq":1,"op":[{"i":"secret"},{"r":1}]}`)
	a.expect(next(), `{"type":"op","rev":2,"client":"`+al+`","mine":true,"seq":2,"op":[{"i":"hi"},{"d":6},{"r":1}]}`)
	a.expect(next(), `{"type":"live"}`)

	view := store.ViewID(a.id)
	reader := a.listen(view, bob, "0")
	// Combined, and without the text that was deleted.
	a.expect(reader(), `{"type":"op","rev":2,"op":[{"i":"hi"},{"r":1}]}`)
	a.expect(reader(), `{"type":"live"}`)

	editor := a.listen(a.id, bob, "2")
	a.expect(editor(), `{"type":"live"}`)
	a.do("POST", "/api/docs/"+a.id+"/caret", alice, `{"rev":2,"anchor":0,"head":2,"name":" Al "}`)
	a.expect(editor(), `{"type":"caret","client":"`+al+`","name":"Al","anchor":0,"head":2}`)
	a.edit(alice, `{"seq":3,"rev":2,"op":[{"r":3}]}`)
	a.expect(editor(), `{"type":"op","rev":3,"client":"`+al+`","op":[{"r":3}]}`)
	// Alice doesn't get her own caret back, not even when she reconnects before
	// the server has noticed that the old connection is gone.
	a.expect(a.listen(a.id, alice, "3")(), `{"type":"live"}`)
	a.expect(next(), `{"type":"op","rev":3,"client":"`+al+`","mine":true,"seq":3,"op":[{"r":3}]}`)
}

func TestSecretsStaySecret(t *testing.T) {
	a := newApp(t)
	next := a.listen(a.id, bob, "0")
	next()
	a.edit(alice, `{"seq":1,"rev":0,"op":[{"r":1}]}`)
	if m := next(); strings.Contains(m, alice) {
		t.Error("a client's secret was sent to another client:", m)
	}
	_, body := a.do("GET", "/api/docs/"+store.ViewID(a.id), "", "")
	if strings.Contains(body, a.id) || strings.Contains(body, "viewId") {
		t.Error("a reader was told about the edit link:", body)
	}
}

func TestStatusCodes(t *testing.T) {
	a := newApp(t)
	edit, view := "/api/docs/"+a.id, "/api/docs/"+store.ViewID(a.id)
	op := `{"seq":1,"rev":0,"op":[{"r":1}]}`
	for _, c := range []struct {
		method, path, client, body string
		want                       int
	}{
		{"GET", "/", "", "", 200},
		{"GET", "/d/anything", "", "", 200},
		{"GET", "/web/app.js", "", "", 200},
		{"GET", "/web/nope.js", "", "", 404},
		{"GET", "/api/docs/nope", "", "", 404},
		{"GET", "/api/docs/..%2fnope", "", "", 404},
		{"GET", view, "", "", 200},
		{"POST", view + "/ops", bob, op, 403},
		{"POST", view + "/caret", bob, `{}`, 403},
		{"GET", view + "/at/0", "", "", 403},
		{"GET", edit + "/at/0", "", "", 200},
		{"GET", edit + "/at/1", "", "", 409},
		{"GET", edit + "/at/x", "", "", 409},
		{"GET", edit + "/stream?rev=1", bob, "", 409},
		{"GET", edit + "/stream", bob, "", 409},
		{"GET", edit + "/stream?rev=0", "", "", 400},
		{"POST", edit + "/ops", "short", op, 400},
		{"POST", edit + "/ops", bob, `{"seq":1,"rev":0,"op":[]}`, 400},
		{"POST", edit + "/ops", bob, `{`, 400},
		{"POST", edit + "/ops", bob, `"` + strings.Repeat("x", maxBody) + `"`, 400},
		{"POST", edit + "/ops", bob, `{"seq":2,"rev":0,"op":[{"r":1}]}`, 409},
		{"POST", edit + "/ops", bob, `{"seq":1,"rev":0,"op":[{"i":"` + strings.Repeat("x", store.MaxLen) + `"},{"r":1}]}`, 413},
		{"POST", edit + "/ops", bob, op, 200},
	} {
		if got, out := a.do(c.method, c.path, c.client, c.body); got != c.want {
			t.Errorf("%s %s: got %d, want %d (%.200s)", c.method, c.path, got, c.want, out)
		}
	}
}

func TestOtherSitesCannotPost(t *testing.T) {
	a := newApp(t)
	for _, head := range [][]string{{"Sec-Fetch-Site", "cross-site"}, {"Origin", "https://evil.example"}} {
		if code, _ := a.do("POST", "/api/docs", "", "", head...); code != 403 {
			t.Error(head, code)
		}
	}
	if code, _ := a.do("POST", "/api/docs", "", "", "Sec-Fetch-Site", "same-origin"); code != 200 {
		t.Error(code)
	}
}
