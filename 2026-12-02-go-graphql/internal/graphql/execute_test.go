package graphql

import (
	"context"
	"strings"
	"testing"
)

func expectJSON(t *testing.T, got, want string) {
	t.Helper()
	if got != want {
		t.Errorf("\n got: %s\nwant: %s", got, want)
	}
}

func TestExecuteBasicsAndFieldOrder(t *testing.T) {
	s, _ := testSchema(t)
	// Response keys follow the query's order, aliases rename, fragments merge.
	got := run(t, s, `{ z: hello(name: "z") item { color ...F } hello __typename } fragment F on Item { name color }`, nil)
	expectJSON(t, got, `{"data":{"z":"hello z","item":{"color":"GREEN","name":"a"},"hello":"hello world","__typename":"Query"}}`)
}

func TestNullableFieldErrorBecomesNull(t *testing.T) {
	s, _ := testSchema(t)
	got := run(t, s, `{ item { name boom } }`, nil)
	expectJSON(t, got, `{"errors":[{"message":"boom failed","locations":[{"line":1,"column":15}],"path":["item","boom"]}],"data":{"item":{"name":"a","boom":null}}}`)
}

func TestNonNullErrorPropagatesToNearestNullableParent(t *testing.T) {
	s, _ := testSchema(t)
	// boomNN is String!: its error nulls "child" (nullable), not just the field.
	got := run(t, s, `{ item { name child { name boomNN } } }`, nil)
	expectJSON(t, got, `{"errors":[{"message":"boomNN failed","locations":[{"line":1,"column":28}],"path":["item","child","boomNN"]}],"data":{"item":{"name":"a","child":null}}}`)

	// Through childNN (Item!) the null keeps going up to "item".
	got = run(t, s, `{ item { childNN { boomNN } } hello }`, nil)
	expectJSON(t, got, `{"errors":[{"message":"boomNN failed","locations":[{"line":1,"column":20}],"path":["item","childNN","boomNN"]}],"data":{"item":null,"hello":"hello world"}}`)

	// A resolver returning nil for a non-null field is an error too.
	got = run(t, s, `{ item { nullNN } }`, nil)
	expectJSON(t, got, `{"errors":[{"message":"Cannot return null for non-nullable field item.nullNN (String!).","locations":[{"line":1,"column":10}],"path":["item","nullNN"]}],"data":{"item":null}}`)
}

func TestNullPropagationThroughListToRoot(t *testing.T) {
	s, _ := testSchema(t)
	// items is [Item!]!, and it's a root field: the whole data becomes null.
	got := run(t, s, `{ hello items { boomNN } }`, nil)
	if !strings.HasSuffix(got, `"data":null}`) || !strings.Contains(got, `"path":["items",0,"boomNN"]`) {
		t.Fatalf("got %s", got)
	}
}

func TestListPathsAndCompletionErrors(t *testing.T) {
	s, _ := testSchema(t)
	got := run(t, s, `{ items { name boom } }`, nil)
	for _, want := range []string{`"path":["items",0,"boom"]`, `"path":["items",1,"boom"]`, `{"name":"y","boom":null}`} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %s in %s", want, got)
		}
	}
	got = run(t, s, `{ badColor bigInt notList hello }`, nil)
	for _, want := range []string{
		`Enum \"Color\" cannot represent value: \"PURPLE\"`,
		`Int cannot represent non 32-bit signed integer value: 1099511627776`,
		`Expected a list for field of type [String], got string.`,
		`"data":{"badColor":null,"bigInt":null,"notList":null,"hello":"hello world"}`,
	} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %s in %s", want, got)
		}
	}
}

func TestResolverPanicIsAFieldError(t *testing.T) {
	s, _ := testSchema(t)
	got := run(t, s, `{ panic hello }`, nil)
	expectJSON(t, got, `{"errors":[{"message":"Internal error while resolving Query.panic.","locations":[{"line":1,"column":3}],"path":["panic"]}],"data":{"panic":null,"hello":"hello world"}}`)
}

func TestArgumentAndInputCoercion(t *testing.T) {
	s, _ := testSchema(t)
	got := run(t, s, `{ echo(f: {min: 2, names: "solo"}, ids: [1, "b"], fl: 3, b: false) }`, nil)
	// Defaults fill in (color, nn); a single value becomes a list; Int 3 is accepted as Float.
	expectJSON(t, got, `{"data":{"echo":"{\"b\":false,\"f\":{\"color\":\"RED\",\"min\":2,\"names\":[\"solo\"]},\"fl\":3,\"ids\":[\"1\",\"b\"],\"nn\":7}"}}`)
	// An explicit null is different from leaving the argument out.
	got = run(t, s, `{ a: hello(name: null) b: hello }`, nil)
	expectJSON(t, got, `{"data":{"a":"hello null","b":"hello world"}}`)
}

func TestVariables(t *testing.T) {
	s, _ := testSchema(t)
	q := `query ($f: Filter, $n: Int, $ids: [ID], $skip: Boolean = false) { echo(f: $f, n: $n, ids: $ids) hello @skip(if: $skip) }`
	got := run(t, s, q, jsonVars(t, `{"f": {"min": 5, "names": ["a"]}, "n": 42, "ids": 7}`))
	expectJSON(t, got, `{"data":{"echo":"{\"f\":{\"color\":\"RED\",\"min\":5,\"names\":[\"a\"]},\"ids\":[\"7\"],\"n\":42,\"nn\":7}","hello":"hello world"}}`)

	got = run(t, s, q, jsonVars(t, `{"skip": true}`))
	expectJSON(t, got, `{"data":{"echo":"{\"nn\":7}"}}`)

	// A missing nullable variable means "argument not given", so the default applies.
	got = run(t, s, `query ($nm: String) { hello(name: $nm) }`, nil)
	expectJSON(t, got, `{"data":{"hello":"hello world"}}`)
	got = run(t, s, `query ($nm: String) { hello(name: $nm) }`, map[string]any{"nm": nil})
	expectJSON(t, got, `{"data":{"hello":"hello null"}}`)
}

func TestVariableErrorsAreRequestErrors(t *testing.T) {
	s, _ := testSchema(t)
	cases := []struct{ query, vars, want string }{
		{`mutation ($n: Int!) { add(n: $n) }`, `{}`, `Variable \"$n\" of required type \"Int!\" was not provided.`},
		{`mutation ($n: Int!) { add(n: $n) }`, `{"n": null}`, `Expected non-nullable type \"Int!\" not to be null.`},
		{`mutation ($n: Int!) { add(n: $n) }`, `{"n": 1.5}`, `Int cannot represent non-integer or non 32-bit value: 1.5`},
		{`mutation ($n: Int!) { add(n: $n) }`, `{"n": 4294967296}`, `non 32-bit value: 4294967296`},
		{`mutation ($n: Int!) { add(n: $n) }`, `{"n": "3"}`, `Int cannot represent`},
		{`query ($f: Filter) { echo(f: $f) }`, `{"f": {"min": 1, "bogus": 1}}`, `Field \"bogus\" is not defined by type \"Filter\".`},
		{`query ($f: Filter) { echo(f: $f) }`, `{"f": {"names": ["a"]}}`, `Field \"min\" of required type \"Int!\" was not provided.`},
		{`query ($f: Filter) { echo(f: $f) }`, `{"f": {"min": 1, "names": ["a", 2]}}`, `at \"names[1]\": String cannot represent a non string value: 2`},
		{`query ($f: Filter) { echo(f: $f) }`, `{"f": {"min": 1, "color": "PINK"}}`, `at \"color\": Value \"PINK\" does not exist in \"Color\" enum.`},
		{`query ($f: Filter) { echo(f: $f) }`, `{"f": [1]}`, `Expected type \"Filter\" to be an object.`},
	}
	for _, c := range cases {
		got := run(t, s, c.query, jsonVars(t, c.vars))
		if !strings.Contains(got, c.want) || strings.Contains(got, `"data"`) {
			t.Errorf("%s %s\n got: %s\nwant: %s and no data", c.query, c.vars, got, c.want)
		}
	}
}

func TestMutationsRunSeriallyInOrder(t *testing.T) {
	s, added := testSchema(t)
	got := run(t, s, `mutation { a: add(n: 10) b: add(n: 20) c: add(n: 30) }`, nil)
	expectJSON(t, got, `{"data":{"a":1,"b":2,"c":3}}`)
	if len(*added) != 3 || (*added)[0] != 10 || (*added)[2] != 30 {
		t.Fatalf("order: %v", *added)
	}
}

func TestOperationSelection(t *testing.T) {
	s, _ := testSchema(t)
	doc := `query A { hello } query B { item { name } }`
	resp := s.Execute(context.Background(), Request{Query: doc, OperationName: "B"})
	if resp.Errors != nil || resp.Data.(*OrderedMap).Keys()[0] != "item" {
		t.Fatalf("got %+v", resp)
	}
	for name, want := range map[string]string{"": "Must provide operation name", "C": `Unknown operation named "C".`} {
		resp := s.Execute(context.Background(), Request{Query: doc, OperationName: name})
		if resp.HasData() || !strings.Contains(resp.Errors.Error(), want) {
			t.Errorf("%q: got %v", name, resp.Errors)
		}
	}
}

func TestRequestErrorsHaveNoDataKey(t *testing.T) {
	s, _ := testSchema(t)
	if got := run(t, s, `{ hello`, nil); !strings.HasPrefix(got, `{"errors":[{"message":"Syntax Error: Expected name, found `) ||
		!strings.HasSuffix(got, `"locations":[{"line":1,"column":8}]}]}`) {
		t.Errorf("got %s", got)
	}
	expectJSON(t, run(t, s, `{ nope }`, nil), `{"errors":[{"message":"Cannot query field \"nope\" on type \"Query\".","locations":[{"line":1,"column":3}]}]}`)
}

func TestCanceledContextStopsResolvers(t *testing.T) {
	s, _ := testSchema(t)
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	resp := s.Execute(ctx, Request{Query: `{ item { name } }`})
	if !strings.Contains(resp.Errors.Error(), "Request canceled") {
		t.Fatalf("got %v", resp.Errors)
	}
}

func TestDefaultResolverReadsMapsAndTags(t *testing.T) {
	type tagged struct {
		Hidden string `graphql:"shown"`
		Other  string `json:"jsonName,omitempty"`
		Plain  string
	}
	obj := &Object{Name: "T", Fields: []*FieldDef{
		{Name: "shown", Type: String}, {Name: "jsonName", Type: String}, {Name: "plain", Type: String}, {Name: "Hidden", Type: String},
	}}
	q := &Object{Name: "Query", Fields: []*FieldDef{
		{Name: "s", Type: obj, Resolve: func(context.Context, ResolveParams) (any, error) {
			return &tagged{Hidden: "h", Other: "o", Plain: "p"}, nil
		}},
		{Name: "m", Type: obj, Resolve: func(context.Context, ResolveParams) (any, error) {
			return map[string]any{"shown": "from map"}, nil
		}},
	}}
	s, err := NewSchema(q, nil)
	if err != nil {
		t.Fatal(err)
	}
	// A field with a graphql tag answers only to that tag, not its Go name.
	expectJSON(t, run(t, s, `{ s { shown jsonName plain Hidden } m { shown plain } }`, nil),
		`{"data":{"s":{"shown":"h","jsonName":"o","plain":"p","Hidden":null},"m":{"shown":"from map","plain":null}}}`)
	if resp := s.Execute(context.Background(), Request{Query: `mutation { x }`}); !strings.Contains(resp.Errors.Error(), "does not define the mutation root") {
		t.Fatalf("got %v", resp.Errors)
	}
}

func TestNewSchemaRejectsBadSchemas(t *testing.T) {
	str := func(name string) *FieldDef { return &FieldDef{Name: name, Type: String} }
	in := &InputObject{Name: "In", Fields: []*InputValue{{Name: "a", Type: String}}}
	cases := map[string]*Object{
		"no fields":           {Name: "Query"},
		"duplicate field":     {Name: "Query", Fields: []*FieldDef{str("a"), str("a")}},
		"bad name":            {Name: "Query", Fields: []*FieldDef{str("a-b")}},
		"input as output":     {Name: "Query", Fields: []*FieldDef{{Name: "a", Type: in}}},
		"output as input":     {Name: "Query", Fields: []*FieldDef{{Name: "a", Type: String, Args: []*InputValue{{Name: "x", Type: &Object{Name: "O", Fields: []*FieldDef{str("a")}}}}}}},
		"name clash":          {Name: "Query", Fields: []*FieldDef{{Name: "a", Type: &Object{Name: "String", Fields: []*FieldDef{str("a")}}}}},
		"incomplete scalar":   {Name: "Query", Fields: []*FieldDef{{Name: "a", Type: &Scalar{Name: "Half"}}}},
		"reserved enum value": {Name: "Query", Fields: []*FieldDef{{Name: "a", Type: &Enum{Name: "E", Values: []*EnumValueDef{{Name: "null"}}}}}},
	}
	for name, q := range cases {
		if _, err := NewSchema(q, nil); err == nil {
			t.Errorf("%s: expected NewSchema to fail", name)
		}
	}
}
