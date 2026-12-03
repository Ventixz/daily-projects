package graphql

import (
	"strings"
	"testing"
)

func TestParseFullDocument(t *testing.T) {
	doc, err := Parse(`
		query Get($id: ID! = "1", $tags: [String!]) @dir {
			alias: task(id: $id, filter: {tags: $tags, n: [1, 2.5, null, ENUM, true]}) {
				...F
				... on Task @include(if: true) { text }
				... { id }
			}
		}
		mutation { m }
		fragment F on Task { id }
	`)
	if err != nil {
		t.Fatal(err)
	}
	if len(doc.Operations) != 2 || len(doc.Fragments) != 1 {
		t.Fatalf("got %d ops, %d fragments", len(doc.Operations), len(doc.Fragments))
	}
	op := doc.Operations[0]
	if op.Kind != "query" || op.Name != "Get" || len(op.Vars) != 2 || op.Vars[0].Type.String() != "ID!" ||
		op.Vars[1].Type.String() != "[String!]" || op.Vars[0].Default.Raw != "1" {
		t.Fatalf("operation header parsed wrong: %+v", op)
	}
	f := op.Selections[0].(*Field)
	if f.Alias != "alias" || f.Name != "task" || f.ResponseKey() != "alias" || len(f.Args) != 2 {
		t.Fatalf("field parsed wrong: %+v", f)
	}
	filter := f.Args[1].Value
	if filter.Kind != ObjectValue || printValue(filter) != "{tags: $tags, n: [1, 2.5, null, ENUM, true]}" {
		t.Fatalf("object literal: %s", printValue(filter))
	}
	if _, ok := f.Selections[0].(*FragmentSpread); !ok {
		t.Fatal("expected a fragment spread")
	}
	if in := f.Selections[1].(*InlineFragment); in.TypeCondition != "Task" || in.Directives[0].Name != "include" {
		t.Fatalf("inline fragment: %+v", in)
	}
	if in := f.Selections[2].(*InlineFragment); in.TypeCondition != "" {
		t.Fatalf("inline fragment without type condition: %+v", in)
	}
	if doc.Operations[1].Kind != "mutation" || doc.Operations[1].Name != "" {
		t.Fatalf("anonymous mutation: %+v", doc.Operations[1])
	}
}

func TestParseErrors(t *testing.T) {
	cases := map[string]string{
		"":                           "Unexpected <EOF>",
		"{":                          "Expected name",
		"{ a ":                       "Expected name, found <EOF>",
		"{ a(x: ) }":                 "Unexpected \")\"",
		"query ($a: Int = $b) { a }": "Unexpected variable in a constant value",
		"type Query { a: Int }":      "may only contain operations and fragments",
		"fragment on on T { a }":     "cannot be named \"on\"",
		"{ a } .":                    "did you mean \"...\"",
		"query Q($a Int) { a }":      "Expected \":\"",
		"{ a(x: [1, 2) }":            "Unexpected \")\"",
	}
	for src, want := range cases {
		_, err := Parse(src)
		if err == nil || !strings.Contains(err.Error(), want) {
			t.Errorf("%q: got %v, want error containing %q", src, err, want)
		}
	}
}

func TestParseLimits(t *testing.T) {
	deep := strings.Repeat("{ a ", 100) + strings.Repeat("}", 100)
	if _, err := Parse(deep); err == nil || !strings.Contains(err.Error(), "nested more than") {
		t.Fatalf("deep nesting: %v", err)
	}
	deepList := "{ a(x: " + strings.Repeat("[", 100) + strings.Repeat("]", 100) + ") }"
	if _, err := Parse(deepList); err == nil || !strings.Contains(err.Error(), "nested more than") {
		t.Fatalf("deep list literal: %v", err)
	}
	wide := "{ " + strings.Repeat("a ", maxTokens) + "}"
	if _, err := Parse(wide); err == nil || !strings.Contains(err.Error(), "more than") {
		t.Fatalf("token limit: %v", err)
	}
}
