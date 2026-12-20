# Learning: a scratch map of the world, in Clojure and ClojureScript

**Source:** "From an Idea to a working Prototype using Clojure and Clojurescript" by aliaksandr-s
([aliaksandr-s/prototyping-with-clojure](https://github.com/aliaksandr-s/prototyping-with-clojure)),
listed under Clojure in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
Seven chapters: the app idea, choosing the stack, setup, data modelling, registration and authentication,
the UI, going live.

> Written by the daily-project routine (Claude), not by the repo owner.

The app is **Visitera**, a digital scratch map. You register, see a world map, and click countries to
mark them *want to visit* → *visited* → *not visited*. Your map is saved. This follows chapters 1–6. Chapter 7
(Docker and Heroku) is deployment and was skipped, but `lein uberjar` builds a jar that runs on its own.

The tutorial text was reachable and was followed chapter by chapter. Its stack mostly wasn't: Luminus,
Reitit, Buddy, Reagent, re-frame and amCharts all come from **Clojars**, which this build environment
can't reach. Datomic Free has been retired. Maven Central *was* reachable, and has Clojure, ClojureScript,
`data.json` and **Datomic Local**. So the app keeps the tutorial's design (Datomic and Datalog, session
login, EDN over the wire, a re-frame-style client) and builds the missing pieces by hand. Each piece is
small, and seeing how it works is the main thing this project teaches.

| Tutorial | Here | Why |
|---|---|---|
| Luminus template, Ring + Jetty, Reitit | `http.clj`: a Ring-style adapter over the JDK's `HttpServer` (virtual threads, body limits). `app.clj`: a route table of data | Clojars. Handlers are still functions from maps to maps, so they're tested without a socket |
| Datomic Free, peer API, separate transactor | **Datomic Local** (Client API) in-process. Data goes in a directory, or memory for tests | Datomic Free is gone, and Local is on Maven Central. The Datalog is the same, `pull` replaces `d/entity`/`d/touch` |
| `conformity` for migrations | `ensure-conforms` in `db.clj`, about 10 lines | the same idea: record each norm in the same transaction that applies it |
| Buddy `bcrypt+sha512` | PBKDF2-HMAC-SHA256 from the JDK, 600k iterations, salt and cost stored in the hash | Clojars, and the JDK already has it |
| Selmer templates, `struct` validation | functions that build HTML strings, with one `esc` for every user value. Hand-written checks | |
| Reagent + re-frame | `rf.cljs`: re-frame's core (one app-db atom, queued events, effect handlers, subscriptions) in ~100 lines. The view builds the SVG once and repaints only the countries that changed | Clojars. Writing the core shows what re-frame actually is |
| amCharts world map (after trying datamaps) | `topojson.clj` decodes world-atlas TopoJSON into SVG paths at build time (`lein build-data`) | amCharts is a large licensed JS library. Decoding TopoJSON is a good exercise |
| lukes' ISO-3166 JSON, converted with a website | `i18n-iso-countries` codes and English names (MIT), converted by `build_data.clj` | the converter is reproducible and its output is checked by a test |

## Run it

Needs a JDK (21+) and Leiningen. All dependencies come from Maven Central (`project.clj` replaces the
default repositories and drops Leiningen's nREPL, which lives on Clojars).

```sh
lein test            # 40 tests, 221 assertions, ~12 s
lein build-cljs      # compile the ClojureScript client to resources/public/js/app.js (advanced mode)
lein run             # http://localhost:3000/   data in ./var

# optional
lein build-data      # regenerate the map and the country list from data/
lein uberjar && java -jar target/visitera-0.1.0-standalone.jar
BASE=http://localhost:3000 node e2e/browser-check.cjs   # drives the running app in Chromium (Playwright)
```

Settings come from the environment: `PORT`, `HOST` (default `127.0.0.1`), `VISITERA_DATA` (database directory),
`VISITERA_SECURE_COOKIE=true` behind HTTPS.

## Layout

```
data/                     vendored inputs: world-atlas countries-50m (ISC), ISO codes and names (MIT), licences
resources/migrations/     schema.edn (chapter 4), countries.edn (generated: 250 countries)
resources/public/         world.json (generated: 235 shapes, 123 KiB), css/app.css
src/clj/visitera/
  topojson.clj            arcs → rings → projected, simplified, antimeridian-safe SVG paths
  build_data.clj          the data script (chapter 6's transform-data, made repeatable)
  db.clj                  Datomic: connect, migrations, users, the two country lists
  password.clj            PBKDF2 hashing, constant-time check, dummy check for unknown users
  session.clj             in-memory sessions with expiry; random ids and CSRF tokens
  http.clj                the JDK HTTP server as a Ring-style adapter
  views.clj               login, register, and the map page shell
  app.clj                 routes, CSRF, session handling, the EDN API, static files
  core.clj                -main
src/cljc/visitera/logic.cljc   click cycle and optimistic updates, shared so the JVM tests cover them
src/cljs/visitera/rf.cljs      the re-frame core
src/cljs/visitera/app.cljs     events, effects, subscriptions, the map view
test/                     unit, handler, database, real-socket and whole-app tests
e2e/browser-check.cjs     Chromium check against a running server
```

## What this taught

### Datomic: facts, not rows

A user's "visited" list is a cardinality-many ref attribute. In Datomic that's a set of facts
`[user :user/countries-visited country]`, not a column or a join table. Adding a country *asserts* a fact
and removing it *retracts* one. Two properties of this model show up throughout `db.clj`:

- **Retracting a fact that isn't there, or asserting one that already is, does nothing.** So changing a
  country's status needs no read first. One transaction says "retract from the other list, assert into
  this one".
- **Lookup refs** (`[:user/email "a@b.c"]`, `[:country/alpha-2 "FR"]`) name an entity by a unique
  attribute, so the transaction never needs entity ids.

### Two bugs in the tutorial's data layer

1. **Registration could overwrite a password.** The tutorial makes `:user/email` `:db.unique/identity`
   and creates users with `{:user/email e :user/password p}`. With identity uniqueness, that map is an
   *upsert*: if the email already exists, it merges into that user. The "is this email taken?" check
   happens before the transaction, so two registrations racing past it both succeed, and the second one
   replaces the first user's password. Changing the schema to **`:db.unique/value`** makes the second
   transaction fail instead. `racing-registrations-cannot-overwrite-a-password` runs 16 at once: exactly
   one wins, and its hash is the one stored. Switching back to `identity` fails that test.
2. **A country could end up in both lists.** Chapter 6's `update-countries` removes the country from
   both lists in one transaction and adds it in a second. Another click can run between them.
   `racing-clicks-leave-a-country-in-one-list` sends 24 concurrent status changes five times. With the
   two-transaction version it fails every time; with `status-tx` (one transaction) it passes.

A third consequence of the same model: retracting *and* asserting the same fact in one transaction is a
conflict, not a no-op. So `status-tx` retracts only from the *other* list.

### re-frame is a small idea

`rf.cljs` is the whole pattern:

- **One atom** holds all state.
- **Events are data** (`[:set-status "FR" :visited]`), queued and handled one at a time.
- **Handlers are pure.** A `reg-event-db` handler returns a new db. A `reg-event-fx` handler returns
  *descriptions* of effects (`{:db ... :http {...} :dispatch [...]}`), and registered effect handlers do the
  side effects.
- **Views read through subscriptions** and re-run when the db changes.

Since handlers only return data, the interesting logic (`next-status`, `with-status`) sits in a `.cljc`
file that the JVM tests check directly.

### The optimistic update needs ordering

The tutorial colours the country at once and sends the PUT. Then it applies whatever the server returns.
Click a country twice quickly and two PUTs are in flight, and the server can commit them in either order.
The map can then show *visited* while the database holds *want to visit*. Three changes fix it:

- **All requests go through one promise chain,** so the server sees them in click order.
- **A server answer replaces local state only when no request is pending,** so an older answer can't
  undo newer clicks.
- **A failed PUT re-fetches the real lists.** The tutorial leaves the unsaved colour on the map.

The browser check clicks Canada five times without waiting, then checks that the map, the reload and
the API all say *visited*.

### Drawing a map from TopoJSON

TopoJSON stores each border once, as an **arc**, and a country is a list of arc indexes (`~i` means arc
`i` reversed). Arcs are quantized and delta-encoded. Decoding means summing deltas, then scaling and
translating. Then join the arcs into rings, dropping each joined arc's first point because it duplicates
the previous arc's last point. Then project. Four things came up:

- **Size.** The 1:50m data drawn as-is was over 1 MB of path data. Douglas–Peucker simplification at
  0.35 px, plus relative path commands on a 0.1 px grid, gets it to 123 KiB. The simplification runs on
  **arcs, before joining them into rings**. A shared border is simplified once, so neighbours still meet
  exactly. Simplifying each country's ring separately would leave slivers between them.
- **The antimeridian.** The first screenshot had two lines straight across the Arctic. world-atlas v2 is
  *not* cut at ±180° (d3 cuts it when drawing), so Russia's and Fiji's rings step from x = 1000 to x = 0.
  The fix: unwrap rings so x is continuous, and draw a ring that pokes past an edge a second time,
  shifted by one map width. The SVG clips both copies.
- **Small countries.** Andorra, Monaco and 58 more are under 4 px wide or simplify away completely. They
  get a dot marker. Anything with no shape at all (Antarctica is left off the map, as in chapter 6) can
  be picked from a country list under the map.
- **Data quirks.** Australia is two features with the same id, so they're merged. Kosovo has no id, so
  it's linked by name to the user-assigned code XK. Somaliland, N. Cyprus and two more have no ISO code,
  so they're drawn but can't be clicked.

### Web security the tutorial's stack gave for free

Luminus brings anti-forgery, secure session defaults and escaping. Without Luminus, each one had to be
written by hand, and each is tested:

- **CSRF:** a per-session token, in forms as a hidden field and for the API as an `X-CSRF-Token` header.
  Login and register need a token before anyone has logged in, so they get a short-lived (30 min)
  anonymous session. Logout is a POST.
- **Session fixation:** login always creates a new session id, and a planted id stays anonymous.
- **Logout ends the session on the server.** A copied cookie stops working.
- **Login doesn't reveal which emails exist:** same message, same page, and the same PBKDF2 cost for
  unknown users (checked against a dummy hash).
- **EDN input is read with `clojure.edn`, never `read-string`.** `read-string` would run a `#=(...)` form
  sent by a client. The input must be exactly one map with exactly `:id` and `:status`. A body nested
  60,000 deep overflows the reader's stack; that is caught and returns 400.
- **Static files are served only from `public/`.** The class loader resolves `public/../secret.json` to
  the root of the classpath, so a path pattern rejects `..`, `.` and hidden names. A test fixture outside
  `public/` proves it.
- **Responses** get a strict CSP and `nosniff`. The cookie is `HttpOnly; SameSite=Lax`, plus `Secure`
  when configured.

## Tests

`lein test`: 40 tests, 221 assertions.

- **topojson** (9): decoding, joining arcs, reversed arcs, projection, simplification (including a
  100,000-point line), unwrapping, path output that can't drift. It also checks that the committed
  `world.json` and `countries.edn` match a fresh build, so code and data can't diverge.
- **db** (6): migrations run once, seeding, duplicate and racing registrations, every status change,
  bad input, racing clicks.
- **app** (11): login and logout through a fake browser with a cookie jar, identical failure pages,
  validation and escaping, CSRF on every write, session rotation, the EDN API with 13 kinds of bad body,
  static-file escapes, headers, cookie flags, anonymous session expiry.
- **http** (3): the adapter over a raw socket (cookies, repeated headers, HEAD, 413 by `Content-Length`
  *and* by counting chunked bodies, a 500 for a crashing handler). Then the whole app over real HTTP.
- **logic, password, session**: the click cycle and optimistic updates; hashing, malformed hashes, the
  dummy check; expiry, sweeping, token uniqueness.

**Deliberate breakages:** 21 single changes, each run against the tests. Among them: going back to the
tutorial's `identity` email, two-transaction status changes, no CSRF check, keeping the planted session
id, logout that only clears the cookie, no dummy hash, accepting trailing EDN, removing the
stack-overflow catch, extra keys in the PUT, no static path check, 3-day anonymous sessions, ignoring
`Secure`, a 4× body limit, an unsalted hash, no antimeridian unwrap, and an optimistic update that leaves
a country in both lists. **All 21 fail the suite.** At first, removing the static path check passed every
test: the escape test asked for files that didn't exist, so it proved nothing. Adding a fixture outside
`public/` fixed that.

**In a browser** (`e2e/browser-check.cjs`, Chromium): register, mouse and keyboard clicks, five quick
clicks, Andorra through the finder, the legend counts, the lists, a reload, the API, logout. No console
errors. It was also checked at phone width in dark mode (no horizontal scroll), and the uberjar serves
every static file from inside the jar.

## What's left

- **Logins aren't rate-limited.** 600k PBKDF2 iterations make guessing slow, but they also make each
  attempt cost CPU.
- **Sessions are in memory** (as in the tutorial), so a restart logs everyone out.
- **The map** has no zoom (amCharts gave the tutorial one) and uses an equirectangular projection,
  where the tutorial used Miller.
