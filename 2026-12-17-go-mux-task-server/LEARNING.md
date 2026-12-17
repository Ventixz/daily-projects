# Learning: REST Servers in Go, Part 2 — using a router package (gorilla/mux)

**Source:** "REST Servers in Go: Part 2 - using a router package" by Eli Bendersky
(eli.thegreenplace.net), listed under Go in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial's site couldn't be reached from the build environment (the proxy refused the host), so this
project follows the tutorial's well-known plan rather than its text: the same in-memory **task server**
from Part 1, with the hand-written path parsing replaced by
[gorilla/mux](https://github.com/gorilla/mux) v1.8.1. The code was written from scratch. gorilla/mux is
the only dependency.

> Written by the daily-project routine (Claude), not by the repo owner.

## The API

| Method | Path | Does |
|---|---|---|
| `POST` | `/task/` | create from `{"text", "tags", "due"}` → `201`, `Location: /task/{id}/`, `{"id": n}` |
| `GET` | `/task/` | every task, sorted by id |
| `DELETE` | `/task/` | delete every task → `204` |
| `GET` | `/task/{id}/` | one task |
| `DELETE` | `/task/{id}/` | delete one → `204` |
| `GET` | `/tag/{tag}/` | tasks with that tag (`/tag/q1%2Fq2/` works for a tag containing `/`) |
| `GET` | `/due/{yyyy}/{m}/{d}/` | tasks due on that calendar day |

Every `GET` route also answers `HEAD`. Every error is JSON (`{"error": "..."}`), including 404 and 405.

```sh
make test     # gofmt + go vet + 26 tests (46 with subtests) under -race
make e2e      # builds the binary, drives it with curl (13 checks), checks graceful shutdown
make run      # listens on localhost:8080

curl -s -H 'Content-Type: application/json' \
  -d '{"text":"ship it","tags":["work"],"due":"2026-12-18T09:00:00+01:00"}' localhost:8080/task/
curl -s localhost:8080/due/2026/12/18/
curl -si -X PUT localhost:8080/task/1/          # 405 with Allow: GET, HEAD, DELETE
```

## Layout

```
main.go                          flags, http.Server with timeouts, graceful shutdown on SIGINT/SIGTERM
internal/taskstore/taskstore.go  the store: map + RWMutex, no HTTP in it
internal/server/server.go        mux routes, handlers, redirects, 405/Allow, logging, panic recovery
internal/*/..._test.go           unit + httptest tests, incl. real-HTTP concurrency and redirect tests
tests/e2e.sh                     the real binary under curl
```

## What I learned

### 1. What a router package actually buys you

In Part 1 (the standard library before Go 1.22), each handler split `req.URL.Path` by hand, switched on
`req.Method`, and parsed the id itself. With mux, a route says all of that in one line:

```go
r.HandleFunc("/task/{id:[0-9]+}/", s.getTask).Methods("GET", "HEAD").Name("task")
```

- **Path variables with regexps.** `{id:[0-9]+}` means `/task/abc/` never reaches the handler. It's a
  404 because the URL names nothing. `mux.Vars(r)["id"]` reads the value.
- **Method matching** is separate from path matching. That's what lets mux tell "no such path" (404)
  from "path exists, wrong method" (405).
- **Named routes run backwards.** `router.Get("task").URL("id", "7")` builds `/task/7/`, so the
  `Location` header on create can't drift away from the route pattern.

Go 1.22's `ServeMux` now does method + `{wildcard}` patterns too (the earlier Part 1 project in this repo
uses it). What mux still adds: regexp constraints on variables, named routes with URL building,
subrouters, and matching on host, headers or query.

### 2. A regexp guarantees the shape, not the value

`[0-9]+` accepts `99999999999999999999999`, and `strconv.Atoi` fails on it. That's not bad input
(it's all digits). It's just an id that can't exist, so the handler returns 404 instead of 400 or
crashing. In the same way, `{month:[0-9]{1,2}}` accepts `13` and `{day}` accepts `30` in February.
`time.Date(2026, 2, 30, …)` doesn't fail either. It quietly gives March 2. The handler builds the date
and checks the year, month and day come back unchanged. If they don't, the date isn't real (400).
`2028/2/29` passes and `2027/2/29` doesn't.

### 3. mux's 405 has no `Allow` header, so I build one by asking the router

RFC 9110 says a 405 response **must** include `Allow`. mux's default 405 handler doesn't set it. The fix
uses `router.Match`. For each method, build a request with that method and the same path, and keep the
methods where `MatchErr == nil`. So `PUT /task/1/` answers `Allow: GET, HEAD, DELETE`, and the list
can't go stale when routes change.

`router.Match` has a catch: once `NotFoundHandler` is set, it returns **true** for an unknown path (it
"matched" the not-found handler). You have to look at `match.MatchErr`, not the return value.

### 4. Trailing slashes and redirects: 301 turns a POST into a GET

The tutorial uses `StrictSlash(true)`, so `/task` redirects to `/task/` with **301**. mux's built-in path
cleaning (`/task//1/` → `/task/1/`) also uses 301. For `GET` that's fine. For `POST` it's a trap:
browsers, curl `-L` and Go's own client may resend a 301/302 as a **GET with no body**. A
`POST /task` would quietly turn into "list all tasks" and nothing would be created.

So the router runs with `SkipClean(true)` and no `StrictSlash`. A small `canonicalize` handler in front
does both jobs:

- clean the path (`path.Clean` on the *escaped* path, keeping a trailing slash);
- if the path without a slash matches no route but the path with one does, add the slash;
- redirect `GET`/`HEAD` with **301** and everything else with **308 Permanent Redirect**, which requires
  the client to repeat the same method and body.

`TestPostWithoutSlashSurvivesRealClient` posts to `/task` with Go's `http.Client` and checks that a task
really is created. Cleaning always gives a path with exactly one leading `/`, so `//evil.example/` can't
turn into an off-site `Location`.

### 5. `r.Use` middleware only runs on matched routes

mux's `Router.Use` adds middleware inside `Match`, and only for a route that matched. Requests that end in
a 404, a 405 or a redirect never pass through it. With logging added via `r.Use`, the log would be
missing exactly the requests you'd most want to see. `TestMuxUseSkipsUnmatchedRequests` pins this
behaviour down. The fix is to wrap the whole router instead:
`logging(recoverer(canonicalize(router)))`. `TestLoggingSeesEveryResponse` checks that 200, 301, 404
and 405 all get logged.

### 6. Escaped slashes need `UseEncodedPath`, and then you unescape yourself

By default mux matches on `URL.Path`, which is already decoded. So `/tag/q1%2Fq2/` looks like
`/tag/q1/q2/` and matches nothing. `UseEncodedPath()` makes mux match on the escaped path instead.
The catch is that `mux.Vars` then returns the variable *still escaped*, so the handler calls
`url.PathUnescape` itself. Without that call, `/tag/q1%2Fq2/` would look up the literal tag `q1%2Fq2`
and find nothing. `TestTagRoute` catches that.

### 7. Due dates: whose calendar day?

`"2026-12-18T01:00:00+05:00"` is still the 17th in UTC. The task keeps the offset the client sent (Go's
`time.Time` keeps it through JSON both ways), and `DueOn` compares `t.Due.Date()` in that offset. A
task is due on the day the client wrote, not the day it falls on in UTC. Switching to `t.Due.UTC().Date()`
fails two tests.

### 8. Reading a JSON body strictly

`decodeCreate` checks, in this order: `Content-Type` really is `application/json` (via
`mime.ParseMediaType`, so `; charset=utf-8` is fine) → 415. Then `http.MaxBytesReader` → 413.
`DisallowUnknownFields` means a client can't send `"id": 7` and think it set the id. A second `Decode`
must return `io.EOF`, so `{...}{...}` and `{...} x` are rejected. After that it checks the fields and
reports **every** problem at once (`text is required; due is required`). `due` is a `*time.Time`, so
"missing" and `null` can be told apart from a real date.

### 9. Smaller things

- The store hands out **copies** of `Tags`. Otherwise a caller could change the store's slice without
  taking the lock. A test changes both the input slice and a returned one and checks the store's copy
  is unaffected.
- Lists are sorted by id because Go deliberately randomises map order. An empty list is `[]` and an
  untagged task has `"tags": []`, never `null`.
- IDs are never reused, even after `DELETE /task/`. A stale `/task/1/` link can't silently show a
  different task.
- The recover middleware re-panics `http.ErrAbortHandler`. That's net/http's own way to abort a
  response quietly, so swallowing it would turn an abort into a 500.
- `http.Server` gets `ReadHeaderTimeout` and the other timeouts. Without them a client that sends
  headers one byte at a time can hold a connection open forever.

## How the tests were checked

I made 18 deliberate breakages, one at a time: 301 instead of 308, dropping `UseEncodedPath`, the date
check, the trailing-data check, `DisallowUnknownFields`, `MaxBytesReader`, the `Allow` header, logging
moved into `r.Use`, duplicate-tag check, id overflow handling, `ErrAbortHandler` passthrough, tag
copying, UTC due dates, id reuse, the store lock, sorting, and two path-cleaning changes. The suite
caught 16. Of the other two:

- The missing `"/" +` prefix in `cleanPath` can't happen through HTTP, because request paths always
  start with `/`. I added a direct `TestCleanPath` and now it's caught.
- `SkipClean(true)` is a genuine no-op while `canonicalize` sits in front of the router. It stays as
  a guard in case the router is ever mounted without `canonicalize`, and the code comment says so.

## Known limits

- In memory only: a restart loses every task.
- No update route (`PUT`/`PATCH`). The tutorial's task server doesn't have one either.
- `/due/` days are compared in each task's own offset. A client that always sends UTC gets UTC days.
- No auth, rate limiting or pagination. Those are Parts 5–6 of the series (done separately in this repo).
- gorilla/mux was archived in 2022 and later revived. v1.8.1 is current and stable, but for new code
  the Go 1.22+ `ServeMux` covers most of what this project uses mux for.
