package graphql

import (
	"fmt"
	"strings"
	"testing"
	"time"
)

func TestValidationRules(t *testing.T) {
	s, _ := testSchema(t)
	s.MaxDepth = 6
	cases := []struct{ query, want string }{
		{`{ nope }`, `Cannot query field "nope" on type "Query".`},
		{`{ item { nmae } }`, `Did you mean "name"?`},
		{`{ item }`, `must have a selection of subfields`},
		{`{ hello { x } }`, `must not have a selection since type "String!" has no subfields`},
		{`{ __typename { x } }`, `must not have a selection`},
		{`{ hello(nme: "x") }`, `Unknown argument "nme" on field "Query.hello".`},
		{`{ hello(name: "a", name: "b") }`, `There can be only one argument named "name".`},
		{`mutation { add }`, `Argument "n" of type "Int!" is required`},
		{`mutation { add(n: null) }`, `Expected value of type "Int!", found null.`},
		{`{ echo(n: "1") }`, `Int cannot represent non-integer value: "1"`},
		{`{ echo(n: 3000000000) }`, `non 32-bit signed integer`},
		{`{ echo(f: {min: 1, color: PURPLE}) }`, `Value PURPLE does not exist in "Color" enum.`},
		{`{ echo(f: {color: RED}) }`, `Field "Filter.min" of required type "Int!" was not provided.`},
		{`{ echo(f: {min: 1, extra: 2}) }`, `Field "extra" is not defined by type "Filter".`},
		{`{ echo(f: {min: 1, min: 2}) }`, `There can be only one input field named "min".`},
		{`{ echo(f: {min: 1, names: [1]}) }`, `String cannot represent a non string value: 1`},
		{`{ a: hello b: hello } { hello }`, `This anonymous operation must be the only defined operation.`},
		{`query A { hello } query A { hello }`, `There can be only one operation named "A".`},
		{`{ ...Missing }`, `Unknown fragment "Missing".`},
		{`{ hello } fragment F on Query { hello }`, `Fragment "F" is never used.`},
		{`{ item { ...F } } fragment F on Item { child { ...G } } fragment G on Item { ...F }`, `Cannot spread fragment "F" within itself via "G".`},
		{`{ ...F } fragment F on Item { name }`, `Fragment "F" cannot be spread here as objects of type "Query" can never be of type "Item".`},
		{`{ ... on Nope { hello } }`, `Unknown type "Nope".`},
		{`{ item { ... on Color { name } } }`, `non composite type "Color"`},
		{`{ hello } fragment F on Color { x }`, `cannot condition on non composite type "Color"`},
		{`{ hello @deprecated }`, `Unknown directive "@deprecated".`},
		{`query @skip(if: true) { hello }`, `may not be used on QUERY`},
		{`{ hello @skip }`, `Argument "if" of type "Boolean!" is required`},
		{`{ hello @skip(if: true) @skip(if: false) }`, `can only be used once`},
		{`query ($a: Int, $a: Int) { echo(n: $a) }`, `There can be only one variable named "$a".`},
		{`query ($a: Nope) { hello }`, `Unknown type "Nope".`},
		{`query ($a: Item) { hello }`, `cannot be non-input type "Item"`},
		{`query ($a: Int = "x") { echo(n: $a) }`, `Int cannot represent non-integer value: "x"`},
		{`{ echo(n: $x) }`, `Variable "$x" is not defined.`},
		{`query Q { echo(n: $x) }`, `Variable "$x" is not defined by operation "Q".`},
		{`query ($u: Int) { hello }`, `Variable "$u" is never used.`},
		{`query ($s: String) { echo(n: $s) }`, `Variable "$s" of type "String" used in position expecting type "Int".`},
		{`query ($n: Int) { add2: hello(name: "x") item { name } } mutation M($n: Int) { add(n: $n) }`, `This anonymous operation`},
		{`mutation ($n: Int) { add(n: $n) }`, `Variable "$n" of type "Int" used in position expecting type "Int!".`},
		{`query ($l: [Int]) { echo(n: $l) }`, `of type "[Int]" used in position expecting type "Int"`},
		{`{ x: hello x: item { name } }`, `Fields "x" conflict because "hello" and "item" are different fields.`},
		{`{ hello(name: "a") hello(name: "b") }`, `Fields "hello" conflict because they have differing arguments.`},
		{`{ item { n: name } item { n: color } }`, `Fields "n" conflict because "name" and "color" are different fields.`},
		{`{ item { child { child { child { child { child { child { name } } } } } } } }`, `depth 8 exceeds the maximum of 6`},
		{`fragment F on Query { hello }`, `Document does not contain any operations.`},
		{`subscription { hello }`, `Schema does not define the subscription root type.`},
	}
	for _, c := range cases {
		doc, err := Parse(c.query)
		if err != nil {
			t.Errorf("%s: parse error %v", c.query, err)
			continue
		}
		errs := s.Validate(doc)
		if !strings.Contains(errs.Error(), c.want) {
			t.Errorf("%s\n  got:  %v\n  want: %s", c.query, errs, c.want)
		}
		for _, e := range errs {
			if len(e.Locations) == 0 && !strings.Contains(e.Message, "any operations") {
				t.Errorf("%s: error without location: %s", c.query, e.Message)
			}
		}
	}
}

func TestValidQueriesPass(t *testing.T) {
	s, _ := testSchema(t)
	valid := []string{
		`{ hello }`,
		`query ($n: Int = 3) { echo(nn: $n) }`, // nullable var with default into Int! (with arg default)
		`query ($n: Int) { echo(nn: $n) }`,     // allowed: the argument has a default
		`query ($n: Int!) { echo(n: $n) }`,     // non-null var into nullable position
		`query ($c: Color, $m: Int!) { echo(f: {min: $m, color: $c}) }`,
		`query ($ids: [ID]) { echo(ids: $ids) }`,
		`query ($id: ID) { echo(ids: [$id, "2", 3]) }`, // ID accepts strings and ints
		`{ item { ...F ... on Item { name } } } fragment F on Item { name color }`,
		`{ item { name } item { color } }`, // same key merges
		`query A { hello } query B { item { name } }`,
		`{ __typename item { __typename } }`,
		`query ($skip: Boolean!) { hello @skip(if: $skip) item @include(if: true) { name } }`,
		`{ echo(f: {min: 1, names: "single"}) }`, // a single value coerces to a list
	}
	for _, q := range valid {
		doc, err := Parse(q)
		if err != nil {
			t.Fatalf("%s: %v", q, err)
		}
		if errs := s.Validate(doc); len(errs) > 0 {
			t.Errorf("%s: unexpected errors: %v", q, errs)
		}
	}
}

func TestFragmentErrorsAreNotDuplicated(t *testing.T) {
	s, _ := testSchema(t)
	doc, _ := Parse(`{ item { ...F } } fragment F on Item { x: name x: color }`)
	if errs := s.Validate(doc); len(errs) != 1 {
		t.Fatalf("want exactly one error, got %v", errs)
	}
}

// fragmentBomb builds n fragments where each spreads the next one twice, so
// the expanded query has about 2^n fields.
func fragmentBomb(n int) string {
	var b strings.Builder
	b.WriteString("{ item { ...F0 } }\n")
	for i := 0; i < n; i++ {
		fmt.Fprintf(&b, "fragment F%d on Item { a: child { ...F%d } b: childNN { ...F%d } }\n", i, i+1, i+1)
	}
	fmt.Fprintf(&b, "fragment F%d on Item { name }\n", n)
	return b.String()
}

func TestSizeLimitsStopFragmentBombsQuickly(t *testing.T) {
	s, _ := testSchema(t)
	s.MaxDepth, s.MaxFields = 100, 10000
	doc, err := Parse(fragmentBomb(60)) // 2^60 fields if expanded
	if err != nil {
		t.Fatal(err)
	}
	start := time.Now()
	errs := s.Validate(doc)
	if !strings.Contains(errs.Error(), "Query is too large") {
		t.Fatalf("got %v", errs)
	}
	if d := time.Since(start); d > time.Second {
		t.Fatalf("validation took %v: size measurement is not memoized", d)
	}
	// A small one is fine and executes.
	if got := run(t, s, fragmentBomb(3), nil); strings.Contains(got, "errors") {
		t.Fatalf("small fragment tree: %s", got)
	}
}
