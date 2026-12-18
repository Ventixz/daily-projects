package api

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"testing"
	"time"

	"simplebank/db"
	"simplebank/token"
	"simplebank/util"
)

type harness struct {
	t      *testing.T
	store  *fakeStore
	maker  *token.PasetoMaker
	server *Server
}

func newHarness(t *testing.T) *harness {
	maker, err := token.NewPasetoMaker(bytes.Repeat([]byte{9}, 32))
	if err != nil {
		t.Fatal(err)
	}
	store := newFakeStore()
	return &harness{t: t, store: store, maker: maker, server: NewServer(store, maker, time.Minute, nil)}
}

type resp struct {
	code int
	body map[string]any
	list []any
	raw  string
	hdr  http.Header
}

func (h *harness) do(method, path, tok string, body any) resp {
	h.t.Helper()
	var rdr io.Reader
	switch b := body.(type) {
	case nil:
	case string:
		rdr = strings.NewReader(b)
	default:
		j, _ := json.Marshal(b)
		rdr = bytes.NewReader(j)
	}
	req := httptest.NewRequest(method, path, rdr)
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	if tok != "" {
		req.Header.Set("Authorization", "Bearer "+tok)
	}
	rec := httptest.NewRecorder()
	h.server.ServeHTTP(rec, req)
	r := resp{code: rec.Code, raw: rec.Body.String(), hdr: rec.Header()}
	if strings.HasPrefix(r.raw, "[") {
		json.Unmarshal(rec.Body.Bytes(), &r.list)
	} else {
		json.Unmarshal(rec.Body.Bytes(), &r.body)
	}
	return r
}

func (r resp) want(t *testing.T, code int) resp {
	t.Helper()
	if r.code != code {
		t.Fatalf("status %d, want %d: %s", r.code, code, r.raw)
	}
	return r
}

func (r resp) field(name string) string {
	f, _ := r.body["fields"].(map[string]any)
	s, _ := f[name].(string)
	return s
}

// signup creates a user directly in the fake and returns a token for them.
func (h *harness) signup(name string) string {
	h.t.Helper()
	hashed, _ := util.HashPassword("password123")
	h.store.CreateUser(context.Background(), db.CreateUserParams{Username: name, HashedPassword: hashed, FullName: name, Email: name + "@example.com"})
	tok, _, err := h.maker.CreateToken(name, time.Minute)
	if err != nil {
		h.t.Fatal(err)
	}
	return tok
}

func (h *harness) account(owner, currency string, balance int64) db.Account {
	h.t.Helper()
	a, err := h.store.CreateAccount(context.Background(), db.CreateAccountParams{Owner: owner, Currency: currency, Balance: balance})
	if err != nil {
		h.t.Fatal(err)
	}
	return a
}

// ---- users

func TestCreateUser(t *testing.T) {
	h := newHarness(t)
	ok := map[string]any{"username": "alice", "password": "s3cret-pass", "full_name": "Alice A", "email": "alice@example.com"}
	r := h.do("POST", "/users", "", ok).want(t, 201)
	if r.body["username"] != "alice" || r.body["email"] != "alice@example.com" {
		t.Fatal(r.raw)
	}
	if strings.Contains(r.raw, "hashed") || strings.Contains(r.raw, "$2a$") || strings.Contains(r.raw, "s3cret") {
		t.Fatalf("password material in response: %s", r.raw)
	}
	stored := h.store.users["alice"].HashedPassword
	if util.CheckPassword("s3cret-pass", stored) != nil {
		t.Fatal("stored hash doesn't verify")
	}

	h.do("POST", "/users", "", ok).want(t, 409)
	dupEmail := map[string]any{"username": "alice2", "password": "s3cret-pass", "full_name": "A", "email": "ALICE@example.com"}
	if r := h.do("POST", "/users", "", dupEmail).want(t, 409); !strings.Contains(r.raw, "email") {
		t.Fatal(r.raw)
	}
}

func TestCreateUserValidation(t *testing.T) {
	h := newHarness(t)
	cases := []struct {
		name  string
		body  map[string]any
		field string
	}{
		{"short username", map[string]any{"username": "al", "password": "password1", "full_name": "A", "email": "a@example.com"}, "username"},
		{"uppercase username", map[string]any{"username": "Alice", "password": "password1", "full_name": "A", "email": "a@example.com"}, "username"},
		{"short password", map[string]any{"username": "alice", "password": "pass", "full_name": "A", "email": "a@example.com"}, "password"},
		{"73-byte password", map[string]any{"username": "alice", "password": strings.Repeat("p", 73), "full_name": "A", "email": "a@example.com"}, "password"},
		{"blank name", map[string]any{"username": "alice", "password": "password1", "full_name": "   ", "email": "a@example.com"}, "full_name"},
		{"display-name email", map[string]any{"username": "alice", "password": "password1", "full_name": "A", "email": "Bob <a@example.com>"}, "email"},
		{"no-dot domain", map[string]any{"username": "alice", "password": "password1", "full_name": "A", "email": "a@localhost"}, "email"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			r := h.do("POST", "/users", "", c.body).want(t, 422)
			if r.field(c.field) == "" {
				t.Fatalf("no error for %s: %s", c.field, r.raw)
			}
		})
	}
	// Every bad field is reported at once.
	r := h.do("POST", "/users", "", map[string]any{"username": "", "password": "", "full_name": "", "email": ""}).want(t, 422)
	if len(r.body["fields"].(map[string]any)) != 4 {
		t.Fatal(r.raw)
	}
	if len(h.store.users) != 0 {
		t.Fatal("a user was created")
	}
}

func TestBodyHandling(t *testing.T) {
	h := newHarness(t)
	h.do("POST", "/users", "", `{"username":"alice"`).want(t, 400)
	h.do("POST", "/users", "", ``).want(t, 400)
	h.do("POST", "/users", "", `{"username":"alice","is_admin":true}`).want(t, 400) // unknown field
	h.do("POST", "/users", "", `{"username":1}`).want(t, 400)
	h.do("POST", "/users", "", `{} {}`).want(t, 400)
	h.do("POST", "/users", "", `{"username":"`+strings.Repeat("a", 70000)+`"}`).want(t, 413)

	req := httptest.NewRequest("POST", "/users", strings.NewReader(`{}`))
	req.Header.Set("Content-Type", "text/plain")
	rec := httptest.NewRecorder()
	h.server.ServeHTTP(rec, req)
	if rec.Code != 415 {
		t.Fatal(rec.Code)
	}
	h.do("GET", "/nope", "", nil).want(t, 404)
	if r := h.do("DELETE", "/users", "", nil).want(t, 405); r.hdr.Get("Allow") != "POST" || r.body["error"] == nil {
		t.Fatalf("%v %s", r.hdr, r.raw)
	}
}

func TestLogin(t *testing.T) {
	h := newHarness(t)
	h.signup("alice")
	r := h.do("POST", "/users/login", "", map[string]any{"username": "alice", "password": "password123"}).want(t, 200)
	tok, _ := r.body["access_token"].(string)
	p, err := h.maker.VerifyToken(tok)
	if err != nil || p.Username != "alice" {
		t.Fatalf("token: %v %+v", err, p)
	}
	if r.body["user"].(map[string]any)["username"] != "alice" || strings.Contains(r.raw, "$2a$") {
		t.Fatal(r.raw)
	}
	exp, _ := time.Parse(time.RFC3339, r.body["access_token_expires_at"].(string))
	if d := time.Until(exp); d < 50*time.Second || d > 61*time.Second {
		t.Fatalf("expiry %v", d)
	}

	// Wrong password and unknown user get the identical answer.
	a := h.do("POST", "/users/login", "", map[string]any{"username": "alice", "password": "wrong-password"}).want(t, 401)
	b := h.do("POST", "/users/login", "", map[string]any{"username": "nobody", "password": "wrong-password"}).want(t, 401)
	if a.raw != b.raw {
		t.Fatalf("responses differ:\n%s\n%s", a.raw, b.raw)
	}
	h.do("POST", "/users/login", "", map[string]any{"username": "alice", "password": ""}).want(t, 401)
}

// The unknown-user path must still pay for a bcrypt comparison, or response
// time tells usernames apart.
func TestLoginTimingUnknownUserPaysBcrypt(t *testing.T) {
	h := newHarness(t)
	h.signup("alice")
	timeIt := func(user string) time.Duration {
		start := time.Now()
		for i := 0; i < 3; i++ {
			h.do("POST", "/users/login", "", map[string]any{"username": user, "password": "wrong-password"})
		}
		return time.Since(start)
	}
	known, unknown := timeIt("alice"), timeIt("nobody")
	if unknown < known/3 {
		t.Fatalf("unknown user %v vs known %v: unknown path skips bcrypt", unknown, known)
	}
}

// ---- auth middleware

func TestAuthMiddleware(t *testing.T) {
	h := newHarness(t)
	good := h.signup("alice")
	expiredMaker, _ := token.NewPasetoMaker(bytes.Repeat([]byte{9}, 32))
	expired, _, _ := expiredMaker.CreateToken("alice", -time.Hour)
	otherKey, _ := token.NewPasetoMaker(bytes.Repeat([]byte{1}, 32))
	forged, _, _ := otherKey.CreateToken("alice", time.Hour)
	jwtMaker, _ := token.NewJWTMaker(bytes.Repeat([]byte{9}, 32))
	sameKeyJWT, _, _ := jwtMaker.CreateToken("alice", time.Hour)

	for name, hdr := range map[string]string{
		"none":         "",
		"no scheme":    good,
		"basic":        "Basic " + good,
		"empty bearer": "Bearer ",
		"garbage":      "Bearer abc",
		"expired":      "Bearer " + expired,
		"other key":    "Bearer " + forged,
		"a JWT":        "Bearer " + sameKeyJWT,
	} {
		t.Run(name, func(t *testing.T) {
			req := httptest.NewRequest("GET", "/accounts?page_id=1&page_size=5", nil)
			if hdr != "" {
				req.Header.Set("Authorization", hdr)
			}
			rec := httptest.NewRecorder()
			h.server.ServeHTTP(rec, req)
			if rec.Code != 401 || !strings.HasPrefix(rec.Header().Get("WWW-Authenticate"), "Bearer") {
				t.Fatalf("%d %q %s", rec.Code, rec.Header().Get("WWW-Authenticate"), rec.Body)
			}
			if name == "expired" && !strings.Contains(rec.Body.String(), "expired") {
				t.Fatal(rec.Body)
			}
		})
	}
	// Scheme is case-insensitive (RFC 7235).
	req := httptest.NewRequest("GET", "/accounts?page_id=1&page_size=5", nil)
	req.Header.Set("Authorization", "bearer "+good)
	rec := httptest.NewRecorder()
	h.server.ServeHTTP(rec, req)
	if rec.Code != 200 {
		t.Fatal(rec.Code, rec.Body)
	}
}

// ---- accounts

func TestCreateAccount(t *testing.T) {
	h := newHarness(t)
	tok := h.signup("alice")
	r := h.do("POST", "/accounts", tok, map[string]any{"currency": "USD"}).want(t, 201)
	if r.body["owner"] != "alice" || r.body["balance"].(float64) != 0 || r.body["currency"] != "USD" {
		t.Fatal(r.raw)
	}
	h.do("POST", "/accounts", tok, map[string]any{"currency": "USD"}).want(t, 409)
	h.do("POST", "/accounts", tok, map[string]any{"currency": "GBP"}).want(t, 422)
	h.do("POST", "/accounts", tok, map[string]any{"currency": "usd"}).want(t, 422)
	// Owner and balance can't be chosen by the client.
	h.do("POST", "/accounts", tok, map[string]any{"currency": "EUR", "owner": "bob"}).want(t, 400)
	h.do("POST", "/accounts", tok, map[string]any{"currency": "EUR", "balance": 1000000}).want(t, 400)
	h.do("POST", "/accounts", "", map[string]any{"currency": "EUR"}).want(t, 401)

	// A valid token for a user that's gone.
	ghost, _, _ := h.maker.CreateToken("ghost", time.Minute)
	h.do("POST", "/accounts", ghost, map[string]any{"currency": "EUR"}).want(t, 403)
}

func TestGetAccountOnlyYourOwn(t *testing.T) {
	h := newHarness(t)
	alice := h.signup("alice")
	h.signup("bob")
	mine := h.account("alice", "USD", 500)
	bobs := h.account("bob", "USD", 900)

	r := h.do("GET", "/accounts/"+itoa(mine.ID), alice, nil).want(t, 200)
	if r.body["balance"].(float64) != 500 {
		t.Fatal(r.raw)
	}
	notMine := h.do("GET", "/accounts/"+itoa(bobs.ID), alice, nil).want(t, 404)
	missing := h.do("GET", "/accounts/99999", alice, nil).want(t, 404)
	if notMine.raw != missing.raw {
		t.Fatalf("someone else's account is distinguishable from a missing one:\n%s\n%s", notMine.raw, missing.raw)
	}
	for _, bad := range []string{"0", "-1", "abc", "1.5", "99999999999999999999"} {
		h.do("GET", "/accounts/"+bad, alice, nil).want(t, 400)
	}
}

func TestListAccounts(t *testing.T) {
	h := newHarness(t)
	alice := h.signup("alice")
	h.signup("bob")
	h.account("bob", "USD", 0)
	for _, c := range []string{"USD", "EUR", "CAD"} {
		h.account("alice", c, 0)
	}
	r := h.do("GET", "/accounts?page_id=1&page_size=5", alice, nil).want(t, 200)
	if len(r.list) != 3 {
		t.Fatal(r.raw)
	}
	for _, a := range r.list {
		if a.(map[string]any)["owner"] != "alice" {
			t.Fatal(r.raw)
		}
	}
	r = h.do("GET", "/accounts?page_id=2&page_size=5", alice, nil).want(t, 200)
	if r.raw != "[]\n" {
		t.Fatalf("empty page should be [], got %q", r.raw)
	}
	for _, q := range []string{"", "?page_id=0&page_size=5", "?page_id=1&page_size=4", "?page_id=1&page_size=11", "?page_id=x&page_size=5", "?page_id=1000001&page_size=5"} {
		h.do("GET", "/accounts"+q, alice, nil).want(t, 422)
	}
}

// ---- transfers

func TestTransfer(t *testing.T) {
	h := newHarness(t)
	alice := h.signup("alice")
	bob := h.signup("bob")
	a := h.account("alice", "USD", 1000)
	b := h.account("bob", "USD", 50)
	aEUR := h.account("alice", "EUR", 1000)
	bEUR := h.account("bob", "EUR", 0)

	body := func(from, to, amount int64, cur string) map[string]any {
		return map[string]any{"from_account_id": from, "to_account_id": to, "amount": amount, "currency": cur}
	}
	r := h.do("POST", "/transfers", alice, body(a.ID, b.ID, 300, "USD")).want(t, 201)
	if r.body["from_account"].(map[string]any)["balance"].(float64) != 700 {
		t.Fatal(r.raw)
	}
	if _, leaked := r.body["to_account"]; leaked {
		t.Fatalf("payee balance in response: %s", r.raw)
	}
	if h.store.accounts[b.ID].Balance != 350 {
		t.Fatal("payee not credited")
	}

	// Insufficient funds.
	h.do("POST", "/transfers", alice, body(a.ID, b.ID, 701, "USD")).want(t, 422)
	// Paying from someone else's account: same as a missing one.
	x := h.do("POST", "/transfers", alice, body(b.ID, a.ID, 1, "USD")).want(t, 404)
	y := h.do("POST", "/transfers", alice, body(99999, a.ID, 1, "USD")).want(t, 404)
	if x.raw != y.raw {
		t.Fatalf("\n%s\n%s", x.raw, y.raw)
	}
	// ... and the currency of someone else's account isn't revealed either.
	if r := h.do("POST", "/transfers", alice, body(bEUR.ID, a.ID, 1, "USD")).want(t, 404); strings.Contains(r.raw, "EUR") {
		t.Fatal(r.raw)
	}
	// Currency mismatches.
	if r := h.do("POST", "/transfers", alice, body(a.ID, b.ID, 1, "EUR")).want(t, 422); r.field("from_account_id") == "" {
		t.Fatal(r.raw)
	}
	if r := h.do("POST", "/transfers", alice, body(aEUR.ID, b.ID, 1, "EUR")).want(t, 422); r.field("to_account_id") == "" || strings.Contains(r.raw, "USD") {
		t.Fatal(r.raw)
	}
	h.do("POST", "/transfers", alice, body(a.ID, 99999, 1, "USD")).want(t, 404)
	// Validation.
	for _, bad := range []map[string]any{
		body(a.ID, a.ID, 1, "USD"),
		body(a.ID, b.ID, 0, "USD"),
		body(a.ID, b.ID, -5, "USD"),
		body(a.ID, b.ID, maxTransfer+1, "USD"),
		body(a.ID, b.ID, 1, "GBP"),
		body(0, b.ID, 1, "USD"),
	} {
		h.do("POST", "/transfers", alice, bad).want(t, 422)
	}
	h.do("POST", "/transfers", alice, `{"from_account_id":1,"to_account_id":2,"amount":1.5,"currency":"USD"}`).want(t, 400)
	h.do("POST", "/transfers", "", body(a.ID, b.ID, 1, "USD")).want(t, 401)
	// Bob can pay back.
	h.do("POST", "/transfers", bob, body(b.ID, a.ID, 350, "USD")).want(t, 201)
	if len(h.store.transfers) != 2 {
		t.Fatalf("%d transfers recorded", len(h.store.transfers))
	}
}

// ---- failures

func TestDatabaseErrorsBecome500WithoutDetails(t *testing.T) {
	h := newHarness(t)
	tok := h.signup("alice")
	h.account("alice", "USD", 100)
	h.store.failWith = errDBDown
	for _, c := range []struct {
		method, path string
		body         any
	}{
		{"POST", "/users", map[string]any{"username": "bob", "password": "password1", "full_name": "B", "email": "b@example.com"}},
		{"POST", "/users/login", map[string]any{"username": "alice", "password": "password123"}},
		{"POST", "/accounts", map[string]any{"currency": "EUR"}},
		{"GET", "/accounts/1", nil},
		{"GET", "/accounts?page_id=1&page_size=5", nil},
		{"POST", "/transfers", map[string]any{"from_account_id": 1, "to_account_id": 2, "amount": 1, "currency": "USD"}},
	} {
		r := h.do(c.method, c.path, tok, c.body).want(t, 500)
		if strings.Contains(r.raw, "refused") {
			t.Fatalf("%s %s leaked the error: %s", c.method, c.path, r.raw)
		}
	}
}

func TestPanicBecomes500(t *testing.T) {
	maker, _ := token.NewPasetoMaker(bytes.Repeat([]byte{9}, 32))
	s := NewServer(&panicking{newFakeStore()}, maker, time.Minute, nil)
	tok, _, _ := maker.CreateToken("alice", time.Minute)
	req := httptest.NewRequest("GET", "/accounts/1", nil)
	req.Header.Set("Authorization", "Bearer "+tok)
	rec := httptest.NewRecorder()
	s.ServeHTTP(rec, req)
	if rec.Code != 500 || !strings.Contains(rec.Body.String(), "internal error") {
		t.Fatal(rec.Code, rec.Body)
	}
}

type panicking struct{ *fakeStore }

func (p *panicking) GetAccount(context.Context, int64) (db.Account, error) { panic("boom") }

func itoa(n int64) string { return strconv.FormatInt(n, 10) }
