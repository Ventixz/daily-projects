# Learning: a TV shows API in Node, built test-first on Postgres and Knex

**Source:** "Test-Driven Development with Node, Postgres and Knex" by Michael Herman, listed under
JavaScript → Node in [practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial's site couldn't be reached from the build environment (the proxy refused the host). So this project
follows the tutorial's well-known arc: a `shows` table built with Knex migrations and seeds, a CRUD JSON API in
Express, and Mocha/Chai tests that reset the database before every test. It doesn't follow the tutorial's text
or code. Everything here was written from scratch on **Node 22, Express 5, Knex 3, pg 8 and PostgreSQL 16**.

> Written by the daily-project routine (Claude), not by the repo owner.

## What it does

A REST API for a list of TV shows. Each show has a `name` (unique), `channel`, `genre`, `rating` (1–5) and
`explicit` (true/false).

| Request | Result |
|---|---|
| `GET /api/v1/shows` | All shows in id order. `?genre=Drama` filters, `?limit=&offset=` pages (limit 1–100, default 50). The `X-Total-Count` header gives the total that matched. |
| `GET /api/v1/shows/:id` | One show, or 404. |
| `POST /api/v1/shows` | Creates a show. 201 with a `Location` header. 400 lists *every* bad field; 409 if the name is taken. |
| `PATCH /api/v1/shows/:id` | Changes only the fields sent. |
| `PUT /api/v1/shows/:id` | Replaces the show; every field is required. |
| `DELETE /api/v1/shows/:id` | Deletes it and returns what was deleted. |

Errors are always JSON (`{"error": ..., "details": {...}}`): 400 for a bad id, bad field or malformed JSON, 404,
405 with an `Allow` header, 409, 413 for a body over 10 kB, 415 for a body that isn't JSON, and a bare 500 that
never leaks the database error.

## Run it

You need Node 20+ and PostgreSQL.

```sh
# once: a role and two databases (the tests wipe theirs, so it must be separate)
sudo -u postgres psql -c "create role shows login password 'shows' createdb"
sudo -u postgres createdb -O shows tv_shows
sudo -u postgres createdb -O shows tv_shows_test

npm install
npm run migrate && npm run seed      # build the table, load four shows
npm start                            # http://localhost:3000/api/v1/shows
npm test                             # 53 tests, ~0.5 s
```

`DATABASE_URL` and `TEST_DATABASE_URL` override the default connection strings in `knexfile.js`; `PORT` changes
the port.

```sh
curl -i localhost:3000/api/v1/shows -H 'content-type: application/json' \
     -d '{"name":"Fargo","channel":"FX","genre":"Crime","rating":5,"explicit":true}'
```

## Layout

| Path | What it holds |
|---|---|
| `knexfile.js` | Connection and folders for `development`, `test` and `production`. |
| `db/migrations/` | The `shows` table, with its rules repeated as database constraints. |
| `db/seeds/01_shows.js` | Truncates and loads the four shows the tutorial uses. |
| `db/knex.js` | The one knex instance, picked by `NODE_ENV`. |
| `src/validate.js` | Checks a show body, an id from the URL, and `limit`/`offset`. Pure functions, no I/O. |
| `src/queries.js` | Every SQL statement. Routes never call knex directly. |
| `src/shows.js` | The routes: turn HTTP into calls to `queries`, and failures into `HttpError`s. |
| `src/app.js` | JSON body parsing, the router, the 404 and the one error handler. |
| `test/setup.cjs` | Root hooks: rebuild the schema once per run, reseed before every test. |
| `test/*.test.mjs` | Unit tests for validation, HTTP tests through supertest, and tests of the table's own constraints. |

## What I learned

**1. The test database is reset before every single test, and that's what makes the tests honest.** The
tutorial rolls back, migrates and seeds in `beforeEach`. Here `test/setup.cjs` uses Mocha *root hooks*: once per
run it rolls back every migration and runs them again, then before each test it re-runs the seed, which
truncates the table with `restart identity`. So every test starts with ids 1–4 and can say "POST makes id 5"
without depending on test order. The hook refuses to run unless `NODE_ENV=test`, because the seed truncates the
table, and pointing the tests at the dev database by mistake would wipe it.

**2. Write the test, watch it fail, then write the code.** All 52 tests in the first batch were written before
`src/` existed, and the first run failed on `Cannot find module '../src/app.js'`. Writing tests first forced
the decisions that a "just build it" version leaves vague: what status a duplicate name gets (409), whether PATCH
with `{}` is fine (no, 400), what happens when the client sends an `id` (400, not silently ignored — the tutorial
has a test for exactly this).

**3. Passing tests aren't proof the tests are good. Break the code and see what fails.** After everything
passed, I made eleven small deliberate mistakes in the code, one at a time, and ran the suite after each. Eight
were caught. Three survived, and two of those showed real gaps:
- *Removing `ORDER BY id`* didn't fail anything, because Postgres happened to return rows in insert order. A new
  test updates row 1 first. An `UPDATE` in Postgres writes a new copy of the row at the end of the table, so
  without `ORDER BY` row 1 comes back last and the test fails.
- *Removing the `rating` CHECK constraint from the migration* didn't fail anything, because the test database
  still had the table from an earlier run and `migrate.latest()` saw nothing new to do. The fix is the rollback
  at the start of every run (point 1), so the tests always see the schema the migration files would build today.
- *Allowing 12-digit ids in the regex* survived because the separate `<= 2147483647` check still rejects them.
  That mistake changes nothing, so no test can catch it.

**4. Let the unique index settle races, not a `SELECT` before the `INSERT`.** "Check if the name exists, then
insert" has a gap where two requests can both see "not taken". Instead the insert just runs, and Postgres's
`unique_violation` (error code `23505`, on constraint `shows_name_unique`) becomes a 409. A test fires five
identical POSTs at once and checks that exactly one got 201 and the table has exactly one Fargo. The same
idea is behind `UPDATE ... RETURNING` and `DELETE ... RETURNING`: one statement both does the work and says
whether the row existed, so there's no read-then-write gap and "no row came back" simply means 404.

**5. Put the rules in the database too.** The migration has `NOT NULL`, `varchar(100)`, `UNIQUE`,
`CHECK (rating between 1 and 5)` and `CHECK (btrim(name) <> '')`. `test/schema.test.mjs` inserts bad rows with
knex directly, skipping the API, and checks Postgres refuses each one with the right error code. The API's
validation is for helpful messages; the constraints are what actually guarantee the data.

**6. Be strict about JSON types.** `"rating": "4"` and `"explicit": "false"` are refused rather than converted.
`"false"` is a non-empty string, so a careless `Boolean(...)` would turn it into `true`. Unknown fields are
refused too, so a typo like `ratting` is reported instead of silently dropped. And ids in the URL must match
`^[1-9]\d{0,9}$` and fit a Postgres `integer`: `Number("1e3")` is 1000 and `Number(" 1")` is 1, and a value
over 2³¹−1 would make Postgres throw, which would otherwise come out as a 500.

**7. Express 5 handles async errors for you.** In Express 4, an `async` route that threw left the request
hanging unless every handler was wrapped. Express 5 passes the rejected promise to the error handler. So each
route just `throw`s an `HttpError(404, ...)`, and one error handler at the end of `app.js` turns those, plus
body-parser's `entity.parse.failed` and `entity.too.large`, into JSON. Anything else becomes a bare 500, and
there's a test that renames the table mid-test to make sure the real database error isn't sent to the client.

**8. Mixing CommonJS and ES modules.** Knex's CLI reads a CommonJS `knexfile.js`, so the app is CommonJS. Chai 5
only ships as an ES module, so the tests are `.mjs` files that load the app with `createRequire`. The Mocha
root-hook file stays `.cjs` so it shares the *same* knex instance (and connection pool) as the app.

## Not covered

- **Authentication.** Anyone can add or delete shows.
- **The tutorial's chai-http.** Its newer versions changed how it's set up, so the HTTP tests use supertest,
  which does the same job.
- **Running tests in parallel.** All tests share one database and reseed it, so they must run one at a time
  (Mocha's default). Parallel runs would need a database or schema per worker.
- **Search, sorting options and full-text matching.** Only an exact `genre` filter.
- **Two dev-only audit warnings.** `npm audit --omit=dev` is clean. Mocha 12 (upgraded from 11 to clear the
  rest) still depends on versions of `glob` and `minimatch` with moderate advisories, and npm's only offered
  "fix" is a downgrade. They run only while testing, on this project's own test files.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Built after the idea of "Test-Driven Development with Node, Postgres and Knex" by Michael Herman.
