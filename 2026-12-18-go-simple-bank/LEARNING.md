# Learning: a small bank backend in Go and PostgreSQL

**Source:** "REST API masterclass with Go, PostgreSQL and Docker", a video playlist listed under Go in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning)
(marked `in progress` there). It's a video series, so I couldn't follow it from the build environment.
This project follows the course's well-known arc instead: a "simple bank" with accounts, entries and
transfers. You write a schema with migrations, a query layer, and a money-transfer transaction that has
to survive concurrent use without deadlocking. On top of that come a REST API, users with bcrypt
passwords, login tokens (JWT and PASETO), and middleware that lets you touch only your own accounts.
Nothing was copied from the course. Everything here was written from scratch.

> Written by the daily-project routine (Claude), not by the repo owner.

What I did differently from the course, and why:

| Course | Here | Why |
|---|---|---|
| golang-migrate | ~180-line migration runner (`db/migrate.go`), same file layout | to see what a migrator has to get right |
| sqlc generates the query code | hand-written, in the same shape (`db/queries.go`) | sqlc is a separate tool to install. The shape is the point |
| Gin | standard library `http.ServeMux` (Go 1.22 method + `{id}` patterns) | it now does the routing Gin was needed for |
| gomock | a hand-written in-memory fake store | easier to read. It raises the same constraint errors as Postgres |
| PASETO via a library (v2) | PASETO **v4.local** written from the spec on x/crypto, checked against the official test vectors | to understand what makes it safer than JWT |
| Viper + `app.env` | environment variables | one less dependency |
| Docker / docker-compose | not included | no Docker daemon in the build environment, and I wouldn't ship a Dockerfile I hadn't run |

The only dependencies are `pgx/v5` (the Postgres driver) and `golang.org/x/crypto` (bcrypt, BLAKE2b, XChaCha20).

## Run it

```sh
# Postgres 16: a role and two databases (the tests use the second one)
sudo -u postgres psql -c "create role simplebank login password 'simplebank' createdb"
sudo -u postgres createdb -O simplebank simple_bank
sudo -u postgres createdb -O simplebank simple_bank_test

make test        # vet + gofmt check + 33 tests (65 with subtests) against real Postgres
make race        # the same under the race detector

export DATABASE_URL='postgres://simplebank:simplebank@localhost:5432/simple_bank?sslmode=disable'
export TOKEN_KEY_HEX=$(openssl rand -hex 32)
make run         # migrates, then listens on 127.0.0.1:8080
```

```sh
B=http://127.0.0.1:8080; J='Content-Type: application/json'
curl -XPOST $B/users -H "$J" -d '{"username":"alice","password":"correct horse","full_name":"Alice","email":"alice@example.com"}'
TOKEN=$(curl -s -XPOST $B/users/login -H "$J" -d '{"username":"alice","password":"correct horse"}' | jq -r .access_token)
curl -XPOST $B/accounts  -H "$J" -H "Authorization: Bearer $TOKEN" -d '{"currency":"USD"}'
curl "$B/accounts?page_id=1&page_size=5" -H "Authorization: Bearer $TOKEN"
curl -XPOST $B/transfers -H "$J" -H "Authorization: Bearer $TOKEN" \
     -d '{"from_account_id":1,"to_account_id":2,"amount":2500,"currency":"USD"}'
```

Amounts are integers in cents. There's no deposit endpoint, as in the course, so the tests fund accounts
with SQL.

| Endpoint | Auth | Notes |
|---|---|---|
| `POST /users` | — | 201. 409 if the username or email (case-insensitive) is taken. 422 lists every bad field |
| `POST /users/login` | — | 200 with a PASETO token. Unknown user and wrong password get the same 401 |
| `POST /accounts` | bearer | the owner comes from the token. 409 if you already have an account in that currency |
| `GET /accounts/{id}` | bearer | 404 for missing accounts **and** for other people's |
| `GET /accounts?page_id=&page_size=` | bearer | only your accounts. Page size 5–10 |
| `POST /transfers` | bearer | from your own account. Both accounts must hold `currency`. 422 if funds are short |

## Layout

```
db/migrations/        000001 accounts/entries/transfers, 000002 users (+ FK, one account per currency)
db/migrate.go         embedded migrations, advisory lock, one transaction per step, up/down
db/queries.go         one method per SQL statement, run on the pool or on a transaction
db/store.go           Store interface, TransferTx, Postgres error-code helpers
db/dbtest/            gives each test package its own schema in the test database
token/                Maker interface, PASETO v4.local, HS256 JWT, test vectors in testdata/
util/                 bcrypt hashing, config from env
api/                  routes, JSON handling, auth middleware, handlers
cmd/server/           main: config, migrate, serve, graceful shutdown; `migrate up|down`
```

## What I learned

### 1. `UPDATE ... SET balance = balance + $2` is the whole concurrency story for one row

The naive way to update a balance is to read it, add in Go, then write it back. That loses updates:
two transfers both read 1000 and both write 1000 − 10. Doing the arithmetic inside the `UPDATE` fixes it.
Postgres locks the row, and if another transaction changed the row in the meantime, it re-reads the
current version before applying `balance + $2`.

I checked this with a deliberate breakage. It's subtler than read-then-write in Go:

```sql
UPDATE accounts SET balance = (SELECT balance FROM accounts WHERE id = $1) + $2 WHERE id = $1
```

It looks atomic, because it's one statement. But the subquery reads from the statement's snapshot. Under
READ COMMITTED, Postgres re-checks only the *target row* after waiting for the lock. It doesn't re-run
the subquery. So 20 concurrent transfers lost updates, and three tests failed. The rule is to refer to
the column itself, not to a fresh read of it.

### 2. Deadlocks come from lock *order*, and the fix is a total order

A transfer updates two rows. If A→B locks A then B, while B→A locks B then A, each can end up holding the
row the other wants. Postgres detects the cycle after `deadlock_timeout` (1 s) and kills one of the two
transactions with `40P01 deadlock detected`.

`TransferTx` always updates the lower account id first, whichever way the money moves. That one `if`
decides which of the two return values is "from" and which is "to". With every transaction taking locks
in the same global order, a cycle can't form.

I wanted proof that the test really exercises this, so I replaced the `if` with `if true` (always update
the source first). `TestTransferTxConcurrentOppositeDirectionsDoNotDeadlock` failed with
`ERROR: deadlock detected (SQLSTATE 40P01)` on 3 runs out of 3, each taking 20–34 s while Postgres resolved
deadlock after deadlock. With the ordering back in, the same 40 opposing transfers finish in milliseconds.

The course spends a while on a second deadlock that this design never hits. With `SELECT ... FOR UPDATE`
to read balances, the foreign-key checks from inserting `transfers`/`entries` take `FOR KEY SHARE` locks
on the account rows, and those conflict with `FOR UPDATE`. A plain `UPDATE` of a non-key column takes
`FOR NO KEY UPDATE`, which *doesn't* conflict with `KEY SHARE`, so the inserts and the updates don't
fight.

### 3. Let the database enforce "no overdraft", then map the error

`balance bigint NOT NULL CHECK (balance >= 0)` turns an overdraft into a failed statement. The
transaction rolls back, so the transfer row and both entries disappear too. `TransferTx` recognises
SQLSTATE `23514` on the constraint `accounts_balance_check` and returns `ErrInsufficientFunds`, and the
API turns that into 422.

A check in Go ("read the balance, refuse if too low") would race. The test fires 10 concurrent transfers
of 30 at an account holding 100. Exactly 3 succeed, 7 get `ErrInsufficientFunds`, and the balance ends
at 10, never below zero. After every transfer test, `checkLedger` also asserts the bookkeeping invariant
*balance = opening balance + sum(entries)*.

The same idea covers the other rules. Uniqueness is a unique index (`users_pkey`, `users_email_key` on
`lower(email)`, `accounts_owner_currency_key`), so two concurrent sign-ups can't both win, and the API
reads the constraint name to say which field clashed. `CHECK (from_account_id <> to_account_id)` and
`CHECK (amount > 0)` back up the handler's validation.

### 4. A migration runner is three guarantees

1. **One runner at a time.** `pg_advisory_lock` on a fixed key, held on one dedicated connection (the lock
   belongs to the session, so a pooled connection that moves between calls wouldn't hold it).
2. **All or nothing per step.** Each step runs in a transaction together with the `schema_migrations`
   version bump. `TestMigrationFailureRollsBack` inserts an account owned by `'ghost'`, so migration 2's
   foreign key can't be added. The version stays at 1 and no `users` table is left behind.
3. **Refuse unknown versions.** If the database is at a version this binary has never heard of, a newer
   release ran there, and it's safer to stop than to guess.

One deliberate breakage *survived* here, and it taught me something. I removed the explicit transaction,
and the failed-migration test still passed. pgx sends an `Exec` with no arguments over the simple query
protocol, and **Postgres runs a multi-statement simple query as one implicit transaction**. So the
migration file was atomic on its own. What the explicit transaction adds is tying the version bump to the
schema change. Without it, a crash between the two leaves the schema migrated but the version not bumped.
A test can't easily show that without injecting a crash, so the survivor stays and this note explains it.

### 5. PASETO v4.local from the spec, and what it removes compared with JWT

Writing v4.local by hand made the design visible:

- From the 32-byte key and a random 32-byte nonce, BLAKE2b derives three things: an encryption key and
  a 24-byte XChaCha20 nonce (one 56-byte BLAKE2b output, split), and a separate MAC key. No two tokens
  share a (key, nonce) pair.
- The MAC is keyed BLAKE2b over **PAE**, the pre-authentication encoding of (header, nonce, ciphertext,
  footer, implicit assertion). Each piece is length-prefixed, so different splits of the same bytes
  can't collide.
- The MAC is checked (in constant time) before anything is decrypted.
- The **implicit assertion** is authenticated but not stored in the token. This server binds its tokens
  to `{"purpose":"simplebank-access"}`, so a v4.local token minted by another service that shares the key
  is refused. There's a test for that.

All 9 official v4.local vectors decrypt, and encrypting with each vector's nonce reproduces the token
byte for byte. The 4 must-fail vectors (a v4.public token, a v3 token, a tampered MAC, a tampered footer)
are refused. One mutation survived, and it's an equivalent one: PAE clears the top bit of each 64-bit
length, which only changes anything for lengths ≥ 2⁶³.

The JWT maker is kept beside it to show the contrast. A JWT names its own algorithm in a header the
attacker writes. The verifier here ignores what the header asks for. It accepts `HS256` only, and the
test throws `alg: none`, `None`, `HS512`, `RS256`, a missing alg and an unknown `crit` at it, both
unsigned and correctly HMAC'd. The signing code is also checked against RFC 7515's Appendix A.1 example,
whose header deliberately contains a CRLF. That's a good reminder that you sign the bytes as sent, never a
re-encoding of them.

### 6. Authorization: answer the same way for "doesn't exist" and "not yours"

The course replies 401 when you ask for someone else's account. That confirms the account exists. Here
`GET /accounts/{id}` gives the byte-identical 404 for both cases, and the test compares the two response
bodies.

Transfers are subtler. The source account's ownership is checked *before* its currency, so someone else's
EUR account doesn't leak "currency is EUR". For the payee, the reply says only "account does not hold
USD", not what it does hold. The payee's new balance is also left out of the transfer response.

Login works the same way. An unknown username gets the same 401 as a wrong password, and still pays for a
bcrypt comparison against a dummy hash. Otherwise response time would tell usernames apart. A test times
both paths, and it fails when the dummy compare is removed.

Other details:

- The owner is never read from the request body. `DisallowUnknownFields` means a body with `"owner"` or
  `"balance"` is rejected outright, not silently ignored.
- Passwords over 72 bytes are refused, because bcrypt would ignore everything after byte 72.

### 7. Smaller things

- **The standard mux decides 404 vs 405.** A catch-all `"/"` route for JSON 404s quietly turned every 405
  into a 404, because `/` matches every method. The fix asks `mux.Handler(r)` whether any pattern matched.
  If none did, it lets the mux's own handler pick 404 or 405 (and set `Allow`), then writes that status as
  JSON.
- **Separate schemas let test packages run in parallel.** `go test ./...` runs packages concurrently.
  Each package gets its own schema through the `search_path` runtime parameter, so the db and api tests
  never reset each other's tables.
- **Money is `bigint` cents.** No floats anywhere. A JSON `1.5` amount is a 400.
- **Graceful shutdown:** on SIGTERM, `http.Server.Shutdown` stops accepting connections and waits up to
  10 s for in-flight requests, and so for their transactions.

## Deliberate breakages

I changed one thing at a time and ran the full suite:

| Breakage | Caught by |
|---|---|
| `TransferTx` always updates the source first | deadlock test (40P01), 3/3 runs |
| balance via subquery read (`SET balance = (SELECT ...) + $2`) | 3 concurrency tests |
| no `CHECK (balance >= 0)` | insufficient-funds, constraints, end-to-end |
| `GET /accounts/{id}` skips the owner check | handler test + end-to-end |
| transfer skips the payer ownership check | handler test + end-to-end |
| transfer skips the payee currency check | handler test |
| unknown login skips the dummy bcrypt | timing test |
| `DisallowUnknownFields` removed | body-handling + create-account tests |
| payee balance returned in the transfer response | transfer test |
| PASETO MAC ignores the implicit assertion | test vectors, login, middleware |
| JWT accepts any `alg` the header names | alg-confusion test |
| token clock leeway removed | expiry test |
| migration step without an explicit transaction | **survived**: see §4 |
| PAE keeps the top bit of lengths | **survived**: equivalent unless length ≥ 2⁶³ |

## Things I'd do next

- The rest of the course: refresh tokens with a `sessions` table (so logout and revocation work), a
  `password_changed_at` check that invalidates older tokens, then gRPC and async workers.
- A Dockerfile and compose file, once there's a Docker daemon to test them on.
- Idempotency keys on `POST /transfers`, so a client retrying after a timeout can't pay twice.
- Crash injection for the migrator, to give the surviving mutant in §4 a test that kills it.
