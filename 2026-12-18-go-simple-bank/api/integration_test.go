package api

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
	"time"

	"simplebank/db"
	"simplebank/db/dbtest"
	"simplebank/token"
)

// The whole stack: real HTTP server, real handlers, real Postgres.
func TestEndToEnd(t *testing.T) {
	ctx := context.Background()
	pool, cleanup, skip, err := dbtest.Open(ctx, "test_api_e2e")
	if err != nil {
		t.Fatal(err)
	}
	if skip != "" {
		t.Skip(skip)
	}
	defer cleanup()
	if _, err := db.MigrateUp(ctx, pool); err != nil {
		t.Fatal(err)
	}
	maker, _ := token.NewPasetoMaker(bytes.Repeat([]byte{5}, 32))
	srv := httptest.NewServer(NewServer(db.NewStore(pool), maker, time.Minute, nil))
	defer srv.Close()

	call := func(method, path, tok string, body any, want int) map[string]any {
		t.Helper()
		var buf bytes.Buffer
		if body != nil {
			json.NewEncoder(&buf).Encode(body)
		}
		req, _ := http.NewRequest(method, srv.URL+path, &buf)
		req.Header.Set("Content-Type", "application/json")
		if tok != "" {
			req.Header.Set("Authorization", "Bearer "+tok)
		}
		res, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatal(err)
		}
		defer res.Body.Close()
		var out map[string]any
		json.NewDecoder(res.Body).Decode(&out)
		if res.StatusCode != want {
			t.Fatalf("%s %s: %d, want %d: %v", method, path, res.StatusCode, want, out)
		}
		return out
	}

	login := func(user string) string {
		call("POST", "/users", "", map[string]any{"username": user, "password": "correct horse", "full_name": user, "email": user + "@example.com"}, 201)
		r := call("POST", "/users/login", "", map[string]any{"username": user, "password": "correct horse"}, 200)
		return r["access_token"].(string)
	}
	alice, bob := login("alice"), login("bob")
	call("POST", "/users", "", map[string]any{"username": "alice", "password": "correct horse", "full_name": "x", "email": "x@example.com"}, 409)
	call("POST", "/users/login", "", map[string]any{"username": "alice", "password": "wrong horse"}, 401)

	aID := int64(call("POST", "/accounts", alice, map[string]any{"currency": "USD"}, 201)["id"].(float64))
	bID := int64(call("POST", "/accounts", bob, map[string]any{"currency": "USD"}, 201)["id"].(float64))
	call("POST", "/accounts", alice, map[string]any{"currency": "USD"}, 409)

	// Accounts start at zero and the API has no deposit endpoint (as in the
	// course), so fund them directly.
	pool.Exec(ctx, `UPDATE accounts SET balance = 1000 WHERE id = ANY($1)`, []int64{aID, bID})

	r := call("POST", "/transfers", alice, map[string]any{"from_account_id": aID, "to_account_id": bID, "amount": 250, "currency": "USD"}, 201)
	if r["from_account"].(map[string]any)["balance"].(float64) != 750 {
		t.Fatal(r)
	}
	call("POST", "/transfers", bob, map[string]any{"from_account_id": aID, "to_account_id": bID, "amount": 1, "currency": "USD"}, 404)
	call("POST", "/transfers", alice, map[string]any{"from_account_id": aID, "to_account_id": bID, "amount": 751, "currency": "USD"}, 422)
	call("GET", fmt.Sprintf("/accounts/%d", aID), bob, nil, 404)
	if got := call("GET", fmt.Sprintf("/accounts/%d", bID), bob, nil, 200)["balance"].(float64); got != 1250 {
		t.Fatal(got)
	}

	// 30 transfers each way over HTTP at once.
	var wg sync.WaitGroup
	fail := make(chan string, 60)
	for i := 0; i < 60; i++ {
		tok, from, to := alice, aID, bID
		if i%2 == 1 {
			tok, from, to = bob, bID, aID
		}
		wg.Add(1)
		go func() {
			defer wg.Done()
			j, _ := json.Marshal(map[string]any{"from_account_id": from, "to_account_id": to, "amount": 5, "currency": "USD"})
			req, _ := http.NewRequest("POST", srv.URL+"/transfers", bytes.NewReader(j))
			req.Header.Set("Content-Type", "application/json")
			req.Header.Set("Authorization", "Bearer "+tok)
			res, err := http.DefaultClient.Do(req)
			if err != nil {
				fail <- err.Error()
				return
			}
			res.Body.Close()
			if res.StatusCode != 201 {
				fail <- res.Status
			}
		}()
	}
	wg.Wait()
	close(fail)
	for f := range fail {
		t.Fatal(f)
	}
	var balA, balB, sumA, sumB, total int64
	pool.QueryRow(ctx, `SELECT
		(SELECT balance FROM accounts WHERE id = $1), (SELECT balance FROM accounts WHERE id = $2),
		(SELECT coalesce(sum(amount),0) FROM entries WHERE account_id = $1),
		(SELECT coalesce(sum(amount),0) FROM entries WHERE account_id = $2),
		(SELECT sum(balance) FROM accounts)`, aID, bID).Scan(&balA, &balB, &sumA, &sumB, &total)
	if balA != 750 || balB != 1250 || balA != 1000+sumA || balB != 1000+sumB || total != 2000 {
		t.Fatalf("a=%d b=%d sums=%d,%d total=%d", balA, balB, sumA, sumB, total)
	}
}
