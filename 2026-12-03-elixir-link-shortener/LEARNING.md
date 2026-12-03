# Learning: a fast link shortener with Elixir and Mnesia

**Source:** "How to write a super fast link shortener with Elixir, Phoenix, and Mnesia" (freeCodeCamp,
on Medium), listed in the Elixir section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
Neither medium.com nor freecodecamp.org could be reached from the build environment (the proxy
refused both), and neither could hex.pm, so **Phoenix could not be installed**. This project keeps
the tutorial's idea: short codes stored in Mnesia and redirects served straight from memory. It
does not follow the tutorial's text or code. It is written from scratch on plain Elixir/OTP with
**zero dependencies**, and a small HTTP server takes Phoenix's place.

> Written by the daily-project routine (Claude), not by the repo owner.

![The shortener's form after creating a link with a custom alias](docs/form.png)

## What it is

- `POST /api/links` with `{"url": "...", "alias": "optional"}` returns a 7-character code,
  `GET /:code` replies with a `302` to the long URL and counts the visit, and
  `GET /api/links/:code` returns the stats.
- An HTML form at `/` does the same for people. It uses no JavaScript and sends a strict
  Content-Security-Policy.
- Links live in **Mnesia** `disc_copies` tables, so they survive restarts and VM crashes.
- A second node can **join** the first and hold a full replica. It keeps serving after the first
  node dies.
- `mix shortener.bench` load-tests the redirect path over real keep-alive TCP connections.

## Run it

You need Erlang/OTP 25+ and Elixir 1.14+. Nothing else: there are no deps to fetch.

```
mix test                          # 38 tests, ~2 s (spawns extra BEAM nodes for 3 of them)
mix run --no-halt                 # http://localhost:4000, data in priv/mnesia/
PORT=8080 MNESIA_DIR=/var/lib/shortener BASE_URL=https://sho.rt mix run --no-halt
mix shortener.bench               # 50 connections × 2000 redirects
```

A two-node cluster on one machine:

```
PORT=4001 MNESIA_DIR=/tmp/a elixir --sname a --cookie demo -S mix run --no-halt
PORT=4002 MNESIA_DIR=/tmp/b JOIN=a@$(hostname -s) elixir --sname b --cookie demo -S mix run --no-halt
```

Create a link on `:4001` and it redirects on `:4002` too. Kill `a` and `b` keeps working. (I ran
exactly this. `cluster_test.exs` automates it.)

**Windows 11 (PowerShell):** `scoop install erlang elixir` (or the installers from erlang.org and
elixir-lang.org), then `mix test` and `mix run --no-halt`. For environment variables use
`$env:PORT=8080; mix run --no-halt`. I only tested on Linux.

### API

```
$ curl -s -XPOST localhost:4000/api/links -H 'content-type: application/json' \
       -d '{"url":"https://hexdocs.pm/mnesia/Mnesia.html","alias":"mnesia"}'
{"created":true,"id":"mnesia","short_url":"http://localhost:4000/mnesia","url":"https://hexdocs.pm/mnesia/Mnesia.html"}

$ curl -si localhost:4000/mnesia | head -2
HTTP/1.1 302 Found
location: https://hexdocs.pm/mnesia/Mnesia.html
```

| Status | When |
|---|---|
| 201 / 200 | created / that URL already had a code (same code returned) |
| 409 | alias taken |
| 422 | invalid URL or alias; the body has `error` and a human `message` |
| 400 / 415 | body isn't a JSON object / wrong content type |

## Layout

```
lib/link_shortener/
  store.ex         Mnesia: schema, tables, transactions, dirty reads, counters, cluster join
  id.ex            7-char base62 codes from crypto randomness (unbiased), alias rules
  url.ex           what counts as an acceptable long URL
  router.ex        routes, JSON + HTML responses
  json.ex          JSON encode/decode (Elixir 1.14 has no JSON module)
  http/server.ex   listening socket + acceptor pool
  http/conn.ex     one connection: parse, keep-alive, limits, responses
lib/mix/tasks/shortener.bench.ex
test/              unit, router, raw-TCP, persistence (peer nodes), cluster (named peer nodes)
```

## What I learned

### 1. Mnesia is a database inside the VM

Mnesia ships with Erlang. A table is ETS (in-memory hash tables) plus, for `disc_copies`, a
transaction log and periodic dumps on disk. That leads to two very different access styles, and the
shortener uses both on purpose:

- **Writes** use `:mnesia.transaction/1`: locks, automatic retry on conflict, all-or-nothing. A new
  link must not overwrite another link's code, and the same URL should not get two codes.
- **Redirects** use `:mnesia.dirty_read/2`: no transaction and no lock, just a lookup in the local
  ETS replica. That makes the hot path roughly as cheap as a map lookup. It is safe here because a
  link never changes after it is created.
- **Hit counts** use `:mnesia.dirty_update_counter/3`. It is an atomic increment, so 2000 concurrent
  hits make exactly 2000 (there is a test for that), and it costs no transaction. Counts live in a
  separate `link_hits` table, so counting never touches the link row.

### 2. Secondary indexes, and the locks they take

`index: [:url]` lets `:mnesia.index_read/3` find an existing code for a URL. The surprise is how
this stays race-free without any extra locking. `index_read` takes a read lock on the **whole
table**. When two transactions create the same new URL at once, both hold that read lock and then
both need a write lock. Mnesia's deadlock prevention restarts one of them, and on the retry it finds
the other's row. The test sends 50 parallel creates of one URL and gets exactly one row and one
`:created`.

### 3. "Committed" is not "on disk" (a bug the tests caught)

I wrote a test that creates a link and then kills the VM with `:erlang.halt/1`, which skips all
cleanup. On restart the link was **gone in 3 out of 3 runs**, even though the client had already
been told 201. Mnesia appends commits to its log through `disk_log` asynchronously: the transaction
returns before the bytes reach the file.

The fix is `:mnesia.sync_log/0` after each *new* link, which waits for the write and the fsync.
With it the test passed 5 out of 5. The cost is one fsync per created link. The redirect path never
pays it. Hit counters are not synced, so a hard crash can lose the last few visits, which is an
acceptable trade-off for counts.

### 4. Disc schemas, and why Mnesia isn't auto-started

A `disc_copies` table needs a disc *schema*, and `create_schema/1` only works while Mnesia is
**stopped**. The Mnesia directory is also read only once, at startup. If `:mnesia` sat in
`extra_applications`, OTP would start it before my code could set the directory. So it is listed in
`included_applications` (loaded, not started), and `Store.start/1` does things in order: set the
dir, create the schema, start Mnesia, create the tables, `wait_for_tables`.

### 5. Replication in a few calls

Joining a cluster takes three steps:

1. `change_config(:extra_db_nodes, [other])` connects to the other node and copies the cluster schema.
2. `change_table_copy_type(:schema, node(), :disc_copies)` makes this node's schema copy durable.
3. `add_table_copy(table, node(), :disc_copies)` adds a full local replica of each table.

After that, every commit is applied on both nodes, and `table_info(:link, :where_to_read)` reports
the local node, so dirty reads stay local. A joining node must be *fresh*: two nodes that each
created their own disc schema cannot be merged.

### 6. HTTP on `:gen_tcp`, with the VM's parser

`packet: :http_bin` makes the VM split the request line and the headers for you
(`{:http_request, ...}`, `{:http_header, ...}`, `:http_eoh`). For the body you switch the socket to
`packet: :raw`, `recv` exactly Content-Length bytes, then switch back. Bytes already buffered are
re-read in the new mode, so pipelined requests still work (there is a test that sends five requests
in one write).

The server's structure copies Ranch's: one listening socket, 16 acceptor processes blocked in
`accept/1`, and one process per connection.

The surprise here: when a line exceeds `packet_size`, the VM returns `:emsgsize` and **closes the
socket**, so you cannot send a 414. The parser cap is therefore 64 KiB, and the server enforces its
own 8 KiB limits below that, where it can still answer 414 or 431.

The server also rejects:

- requests with no `Host` header;
- two different `Content-Length` values (a request-smuggling vector);
- chunked request bodies (411);
- bodies over 16 KiB (413).

### 7. Small details that matter in a shortener

- **302, not 301.** Browsers cache a 301 forever, so repeat visits would never be counted.
- **HEAD requests redirect but aren't counted.** Link-preview bots often use them.
- **No user-info in URLs.** `https://paypal.com@evil.example/` reads like paypal.com but goes to
  evil.example.
- **No links back to the shortener itself**, since they can loop.
- **Only `http`/`https`**, so no `javascript:` links.
- **Non-ASCII characters are percent-encoded.** The `Location` header is then always plain ASCII,
  and because control characters are rejected first, header injection is impossible.
- **Unbiased codes.** Codes come from `strong_rand_bytes` with rejection sampling: `rem(byte, 62)`
  over all 256 byte values would make `0`–`7` about 3% more likely.

## How fast?

`mix shortener.bench` on the 4-vCPU build container, with client and server in the same VM:

```
50 connections × 2000 requests over 1000 links
requests:    100000 (all 302: true)
throughput:  68573 req/s
latency p50: 691 µs
latency p99: 1352 µs
```

That figure is an upper bound for this one machine, not a production number. It does show that
the redirect path (parse the request, dirty read, increment a counter, write the response) has no
bottleneck you'd notice.

## What's verified

- 38 ExUnit tests:
  - JSON, including surrogate pairs and malformed input;
  - code generation (uniqueness, no modulo bias);
  - URL rules;
  - store races (dedup, aliases, counters);
  - router responses, including HTML escaping;
  - raw-TCP tests for keep-alive, pipelining, split bodies, HEAD, HTTP/1.0, every 4xx limit,
    abrupt disconnects and 200 concurrent clients;
  - persistence across a clean restart and across a killed VM;
  - a two-node cluster.
- Stable over repeated runs. `mix compile --warnings-as-errors` and `mix format --check-formatted`
  are clean.
- Run by hand: the form in Chromium (screenshot above) and the two-node setup with curl.

## Limits and next steps

- **No auth and no rate limiting.** Anyone can create links. A token-bucket per IP would be the
  next step (`Request.peer` is already there).
- **No way to edit or delete links over HTTP.** `Store.delete/1` exists but has no route, since
  nothing authenticates the caller.
- **No netsplit handling.** If two replicated nodes lose contact and both take writes, Mnesia
  reports `inconsistent_database` and someone must pick a side. Real deployments need a policy
  for that.
- **No TLS.** Put it behind a reverse proxy.
