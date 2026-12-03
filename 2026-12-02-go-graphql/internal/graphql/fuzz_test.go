package graphql

import (
	"context"
	"testing"
	"time"
)

// FuzzExecute feeds arbitrary documents through parse, validate and execute.
// Any panic is a bug: hostile input must only ever produce GraphQL errors.
//
//	go test ./internal/graphql -run '^$' -fuzz FuzzExecute -fuzztime 30s
func FuzzExecute(f *testing.F) {
	for _, seed := range []string{
		`{ hello }`, introspectionQuery,
		`query ($f: Filter = {min: 1}) { echo(f: $f) item { ...F child { ...F } } } fragment F on Item { name boom }`,
		`{ item { ...A } } fragment A on Item { ...B } fragment B on Item { ...A }`,
		`mutation { add(n: 1) }`, `"""block"""`, `{ a(x: "\u{1F600}😀") }`,
	} {
		f.Add(seed)
	}
	s, _ := testSchema(&testing.T{})
	f.Fuzz(func(t *testing.T, q string) {
		done := make(chan *Response, 1)
		go func() { done <- s.Execute(context.Background(), Request{Query: q}) }()
		select {
		case resp := <-done:
			if _, err := resp.MarshalJSON(); err != nil {
				t.Fatalf("unencodable response for %q: %v", q, err)
			}
		case <-time.After(2 * time.Second):
			t.Fatalf("took longer than 2s: %q", q)
		}
	})
}
