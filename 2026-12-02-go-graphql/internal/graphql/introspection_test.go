package graphql

import (
	"encoding/json"
	"strings"
	"testing"
)

// The query GraphiQL and most client tooling send on startup.
const introspectionQuery = `
query IntrospectionQuery {
  __schema {
    queryType { name } mutationType { name } subscriptionType { name }
    types { ...FullType }
    directives { name description locations args { ...InputValue } }
  }
}
fragment FullType on __Type {
  kind name description specifiedByURL
  fields(includeDeprecated: true) { name description args { ...InputValue } type { ...TypeRef } isDeprecated deprecationReason }
  inputFields { ...InputValue }
  interfaces { ...TypeRef }
  enumValues(includeDeprecated: true) { name description isDeprecated deprecationReason }
  possibleTypes { ...TypeRef }
}
fragment InputValue on __InputValue { name description type { ...TypeRef } defaultValue }
fragment TypeRef on __Type { kind name ofType { kind name ofType { kind name ofType { kind name } } } }
`

func TestFullIntrospectionQuery(t *testing.T) {
	s, _ := testSchema(t)
	got := run(t, s, introspectionQuery, nil)
	if strings.Contains(got, `"errors"`) {
		t.Fatalf("introspection failed: %s", got)
	}
	var resp struct {
		Data struct {
			Schema struct {
				QueryType    struct{ Name string }
				MutationType struct{ Name string }
				Types        []struct {
					Kind, Name string
					Fields     []struct {
						Name         string
						IsDeprecated bool
					}
				}
				Directives []struct{ Name string }
			} `json:"__schema"`
		}
	}
	if err := json.Unmarshal([]byte(got), &resp); err != nil {
		t.Fatal(err)
	}
	sc := resp.Data.Schema
	if sc.QueryType.Name != "Query" || sc.MutationType.Name != "Mutation" || len(sc.Directives) != 4 {
		t.Fatalf("schema roots: %+v", sc)
	}
	kinds := map[string]string{}
	for _, ty := range sc.Types {
		kinds[ty.Name] = ty.Kind
	}
	for name, kind := range map[string]string{"Item": "OBJECT", "Filter": "INPUT_OBJECT", "Color": "ENUM", "Int": "SCALAR", "__Type": "OBJECT"} {
		if kinds[name] != kind {
			t.Errorf("%s: kind %q, want %q", name, kinds[name], kind)
		}
	}
}

func TestIntrospectTypeDetails(t *testing.T) {
	s, _ := testSchema(t)
	got := run(t, s, `{
		item: __type(name: "Item") { kind description fields { name type { kind ofType { name } } } }
		withOld: __type(name: "Item") { fields(includeDeprecated: true) { name isDeprecated deprecationReason } }
		color: __type(name: "Color") { enumValues { name } all: enumValues(includeDeprecated: true) { name isDeprecated } }
		filter: __type(name: "Filter") { inputFields { name defaultValue type { kind name } } }
		echo: __type(name: "Query") { fields { name args { name defaultValue } } }
		missing: __type(name: "Nope") { name }
	}`, nil)
	for _, want := range []string{
		`"item":{"kind":"OBJECT","description":"A thing.","fields":[{"name":"name","type":{"kind":"NON_NULL","ofType":{"name":"String"}}}`,
		`{"name":"old","isDeprecated":true,"deprecationReason":"use name"}`,
		`"color":{"enumValues":[{"name":"RED"},{"name":"GREEN"}],"all":[{"name":"RED","isDeprecated":false},{"name":"GREEN","isDeprecated":false},{"name":"BLUE","isDeprecated":true}]}`,
		`{"name":"color","defaultValue":"RED","type":{"kind":"ENUM","name":"Color"}}`,
		`{"name":"min","defaultValue":null,"type":{"kind":"NON_NULL","name":null}}`,
		`{"name":"hello","args":[{"name":"name","defaultValue":"\"world\""}]}`,
		`{"name":"nn","defaultValue":"7"}`,
		`"missing":null`,
	} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %s\nin %s", want, got)
		}
	}
	if strings.Contains(got, `{"name":"old"`) && !strings.Contains(got, `"withOld"`) {
		t.Fatal("deprecated field listed without includeDeprecated")
	}
	item := got[strings.Index(got, `"item"`):strings.Index(got, `"withOld"`)]
	if strings.Contains(item, `"old"`) {
		t.Errorf("deprecated field shown by default: %s", item)
	}
}

func TestIntrospectionOnlyOnQueryRoot(t *testing.T) {
	s, _ := testSchema(t)
	if got := run(t, s, `{ item { __schema { queryType { name } } } }`, nil); !strings.Contains(got, `Cannot query field \"__schema\" on type \"Item\".`) {
		t.Fatalf("got %s", got)
	}
}
