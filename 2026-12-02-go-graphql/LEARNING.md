# Learning: REST Servers in Go, Part 7: GraphQL (a GraphQL engine from scratch, standard library only)

**Source:** Eli Bendersky, "REST Servers in Go: Part 7 - GraphQL", from the Go section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
Parts 1, 5 and 6 of the series were done earlier in this repo (`2026-08-31-go-rest-api`,
`2026-11-10-go-middleware`, `2026-11-19-go-rest-auth`). eli.thegreenplace.net was blocked from the build
environment (the proxy refused the connection), so this project follows the tutorial's subject, not its text:
put the series' task store behind a GraphQL API instead of REST routes.

The tutorial generates its server with `gqlgen`. This version has **no dependencies**. The GraphQL part
(lexer, parser, validator, executor, introspection and HTTP transport) is written from scratch in
`internal/graphql`, following the GraphQL spec. Building the engine yourself shows what a library like gqlgen
normally does for you.

> Written by the daily-project routine (Claude), not by the repo owner.

## Run it

```
go run ./cmd/server -addr 127.0.0.1:8080

curl -s localhost:8080/graphql -H 'Content-Type: application/json' -d '{"query":
  "mutation { createTask(input: {text: \"learn GraphQL\", tags: [\"go\"], due: \"2026-12-03T09:00:00Z\"}) { id text tags due } }"}'
{"data":{"createTask":{"id":"0","text":"learn GraphQL","tags":["go"],"due":"2026-12-03T09:00:00Z"}}}

curl -s localhost:8080/graphql -H 'Content-Type: application/json' \
  -d '{"query":"{ getTask(id: 0) { text attachments { name } } missing: getTask(id: 9) { text } }"}'
{"errors":[{"message":"task with id=9 not found","locations":[{"line":1,"column":48}],"path":["missing"]}],
 "data":{"getTask":{"text":"learn GraphQL","attachments":[]},"missing":null}}

curl -s localhost:8080/graphql -H 'Content-Type: application/json' -d '{"query":"{ getAllTasks { id tetx } }"}'
{"errors":[{"message":"Cannot query field \"tetx\" on type \"Task\". Did you mean \"text\"?","locations":[{"line":1,"column":20}]}]}
```

These outputs were captured from the real server. GET works for queries
(`/graphql?query={getAllTasks{id}}`). A mutation sent over GET gets `405`.

Test: `go test -race ./...` runs 38 tests in about a second: 31 for the engine, 4 end-to-end tests over real
HTTP for the task API, and 3 for the store. There is also a fuzz target:
`go test ./internal/graphql -run '^$' -fuzz FuzzExecute -fuzztime 30s`.

## The schema

```graphql
scalar Time   # RFC 3339

type Task       { id: ID!  text: String!  tags: [String!]!  due: Time!  attachments: [Attachment!]! }
type Attachment { name: String!  date: Time!  contents: String! }
input NewTask   { text: String!  tags: [String!] = []  due: Time!  attachments: [NewAttachment!] = [] }
input NewAttachment { name: String!  date: Time!  contents: String! }

type Query {
  getAllTasks: [Task!]!
  getTask(id: ID!): Task
  getTasksByTag(tag: String!): [Task!]!
  getTasksByDue(due: Time!): [Task!]!
}
type Mutation {
  createTask(input: NewTask!): Task!
  deleteTask(id: ID!): Boolean!
  deleteAllTasks: Boolean!
}
```

## Layout

| Path | What it does |
| --- | --- |
| `internal/graphql/lexer.go` | Tokens with line/column. Handles string escapes (including surrogate pairs and `\u{...}`), block strings, and the spec's number rules (`01`, `1.`, `0x1F` are errors) |
| `internal/graphql/parser.go` | Recursive descent parser for operations, variables, fragments, directives and literals. Has token and nesting limits |
| `internal/graphql/schema.go` | Type system (`Scalar`, `Enum`, `Object`, `InputObject`, `List`, `NonNull`), the five built-in scalars, and `NewSchema`, which checks the schema at startup |
| `internal/graphql/values.go` | Input coercion for literals and for JSON variables, argument coercion, and printing default values |
| `internal/graphql/validate.go` | Validation rules from section 5 of the spec, plus `MaxDepth` / `MaxFields` limits |
| `internal/graphql/execute.go` | `CollectFields`, field resolution, `CompleteValue` with null propagation, ordered response maps |
| `internal/graphql/introspection.go` | `__schema`, `__type` and `__typename`, written as ordinary GraphQL types |
| `internal/graphql/http.go` | GraphQL over HTTP: POST JSON, GET for queries only, body limit, timeouts |
| `internal/taskstore` | The series' in-memory task store, with attachments added |
| `internal/taskgql` | The task schema: a custom `Time` scalar and the resolvers |
| `cmd/server` | HTTP server with timeouts and graceful shutdown |

## What I learned

- **A GraphQL server runs a request in four stages: parse, validate, coerce variables, execute.** Each stage
  fails in its own way. If parsing, validation or variable coercion fails, the response has **no `data` key at
  all**, because nothing ran. Once execution starts, `data` is always present, even if it ends up `null`. The
  `Response` type tracks this difference explicitly, and the tests check both shapes.
- **Errors in GraphQL are partial results.** A failing resolver doesn't fail the request. The field becomes
  `null`, and an error is added with a `path` (`["missing"]`, `["items",0,"boom"]`) and a source location. In
  the `curl` example above, the existing task still comes back next to the missing one. A REST endpoint would
  have to pick one status code for the whole response.
- **Non-null types decide where a failure stops.** If a `String!` field fails, its parent can't hold a `null`
  there, so the parent becomes `null` too. This continues upwards until it reaches a nullable field. If no
  nullable field is found, `data` itself becomes `null`. I implemented this as an `ok` flag returned from
  `complete`: a non-null wrapper passes a failure up, and a nullable one absorbs it. The rule changes how the
  schema should be designed. In this API, `deleteTask` returns `Boolean!`, so
  `mutation { a: deleteTask(id: 0) b: deleteTask(id: 0) }` returns `data: null`. The first delete still
  happened, though. The test documents that consequence.
- **"Not provided" and `null` are different inputs.** `hello(name: null)` passes an explicit null. `hello` with
  no argument uses the default. A variable that is declared but not sent counts as "not provided", so the
  argument's default applies. Input object fields work the same way. Coercion follows the spec's
  `CoerceArgumentValues` exactly, and tests cover each case.
- **Variable types follow their own compatibility rule.** A `$n: Int` variable can't be used for an `Int!`
  argument, unless the variable or the argument has a default (`IsVariableUsageAllowed`). Both lists and
  non-null wrappers have to match. Validation catches this before anything runs, so resolvers can rely on
  their arguments: `p.Args["input"].(map[string]any)` is safe because the type system has already been checked.
- **Integers need care when they arrive as JSON.** `encoding/json` decodes numbers into `float64` by default.
  That would turn `4294967296` into a valid-looking float and lose precision above 2^53. The HTTP handler
  uses `Decoder.UseNumber()`, and the `Int` scalar checks the 32-bit range that the spec requires. Values that
  are too large become an error, not a silently wrapped number.
- **Introspection is just more schema.** `__Type`, `__Field` and the other introspection types are normal
  `Object`s whose resolvers read the Go schema. The executor treats them like any other type. Only `__schema`
  and `__type` are special-cased, because they exist on every query root. The full GraphiQL introspection
  query runs without errors. `defaultValue` has to be printed as GraphQL syntax (`"[]"`, `"\"world\""`), not
  as JSON.
- **Response field order is part of the spec.** Go maps are unordered, so the executor builds an
  `OrderedMap` with its own `MarshalJSON`. Keys appear in the order of the query after fragments are merged.
  Mutation fields run strictly in order. This executor also runs query fields serially, which is allowed.
- **Fragments let a small query expand to an enormous one.** Fragment `F0` can spread `F1` twice, `F1`
  spreads `F2` twice, and so on. Sixty fragments then expand to 2^60 fields. My first depth check walked each
  spread separately, so measuring such a query took exponential time. I found this while investigating a
  stalled fuzz run. The validator now measures each fragment once and caches the result, so the size check is
  linear. `MaxFields` (2000 here) rejects the bomb, and a test checks that a 60-level bomb is rejected in well
  under a second. Fragment cycles (`F` spreads `G`, `G` spreads `F`) are rejected by validation, and execution
  also tracks visited fragments as a second guard.
- **Untrusted input needs hard limits at every stage.** The parser stops after 20,000 tokens or 64 levels of
  nesting, so it can't run out of stack. The validator applies the depth and field limits. The handler caps
  the body at 1 MiB (`413` above that) and applies a request timeout, and resolvers see the cancelled
  context. A panicking resolver becomes a field error, not a crashed server. The fuzz target checks that no
  input panics or takes longer than 2 seconds. On the fuzz run that stalled, I never found which input caused
  it: the exponential path above is a likely suspect, but after the fix, about 150 seconds of fuzzing with
  the watchdog found no hang.
- **GET has to be safe.** GraphQL allows queries over GET, but a mutation in a link or an `<img src>` must not
  run. The handler parses the document, finds which operation would run, and answers `405` with
  `Allow: POST` before executing anything. A test checks that the mutation never runs.

## Not implemented

- Interfaces, unions and subscriptions. The task schema doesn't need them. Validation would need the
  "possible types" logic for interfaces and unions, and subscriptions need a streaming transport.
- The full `OverlappingFieldsCanBeMerged` rule. The simpler version here catches different fields or
  different arguments under one response key, and recursive conflicts in merged sub-selections. It doesn't
  compare return-type shapes, because a schema with only object types can't produce those conflicts.
- Parsing schema SDL. The schema is built in Go (the package comment in `internal/taskgql` shows it as SDL).

## Things I'd do next

- A DataLoader-style batching layer. Resolvers for nested fields would cause N+1 lookups against a real
  database.
- Persisted queries (clients send a hash instead of the query text), which also makes allow-listing queries
  possible.
- Run query fields in parallel with a bounded worker pool, while keeping mutations serial.
- Cost analysis that multiplies by list sizes (`first: 100`), not just counting fields.
