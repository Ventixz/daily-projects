package graphql

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"testing"
)

// A small schema that exercises every type kind and the null rules:
//
//	enum Color { RED GREEN BLUE }
//	input Filter { color: Color = RED, min: Int!, names: [String!] }
//	type Item { name: String!, color: Color, boom: String, boomNN: String!, child: Item, childNN: Item!, items: [Item!] }
//	type Query { hello(name: String = "world"): String!, item: Item, echo(f: Filter, n: Int, ids: [ID], fl: Float, b: Boolean): String,
//	             items: [Item!]!, panic: String, wait: String, slow: String }
//	type Mutation { add(n: Int!): Int! }
type itemT struct {
	Name  string
	Color string
}

var color = &Enum{Name: "Color", Values: []*EnumValueDef{{Name: "RED"}, {Name: "GREEN"}, {Name: "BLUE", DeprecationReason: "too cold"}}}

func testSchema(t *testing.T) (*Schema, *[]int) {
	t.Helper()
	item := &Object{Name: "Item", Description: "A thing."}
	item.Fields = []*FieldDef{
		{Name: "name", Type: NonNullOf(String)},
		{Name: "color", Type: color},
		{Name: "boom", Type: String, Resolve: func(context.Context, ResolveParams) (any, error) { return nil, errors.New("boom failed") }},
		{Name: "boomNN", Type: NonNullOf(String), Resolve: func(context.Context, ResolveParams) (any, error) { return nil, errors.New("boomNN failed") }},
		{Name: "nullNN", Type: NonNullOf(String), Resolve: func(context.Context, ResolveParams) (any, error) { return nil, nil }},
		{Name: "child", Type: item, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return &itemT{Name: p.Source.(*itemT).Name + "/child"}, nil
		}},
		{Name: "childNN", Type: NonNullOf(item), Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return &itemT{Name: p.Source.(*itemT).Name + "/childNN"}, nil
		}},
		{Name: "old", Type: String, DeprecationReason: "use name"},
	}
	filter := &InputObject{Name: "Filter", Fields: []*InputValue{
		{Name: "color", Type: color, Default: "RED", HasDefault: true},
		{Name: "min", Type: NonNullOf(Int)},
		{Name: "names", Type: ListOf(NonNullOf(String))},
	}}
	var added []int
	query := &Object{Name: "Query", Fields: []*FieldDef{
		{Name: "hello", Type: NonNullOf(String), Args: []*InputValue{{Name: "name", Type: String, Default: "world", HasDefault: true}},
			Resolve: func(_ context.Context, p ResolveParams) (any, error) {
				if p.Args["name"] == nil {
					return "hello null", nil
				}
				return fmt.Sprintf("hello %v", p.Args["name"]), nil
			}},
		{Name: "item", Type: item, Resolve: func(context.Context, ResolveParams) (any, error) { return &itemT{Name: "a", Color: "GREEN"}, nil }},
		{Name: "items", Type: NonNullOf(ListOf(NonNullOf(item))), Resolve: func(context.Context, ResolveParams) (any, error) {
			return []*itemT{{Name: "x"}, {Name: "y"}}, nil
		}},
		{Name: "echo", Type: String, Args: []*InputValue{
			{Name: "f", Type: filter}, {Name: "n", Type: Int}, {Name: "ids", Type: ListOf(ID)},
			{Name: "fl", Type: Float}, {Name: "b", Type: Boolean}, {Name: "nn", Type: NonNullOf(Int), Default: 7, HasDefault: true},
		}, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			b, _ := json.Marshal(p.Args)
			return string(b), nil
		}},
		{Name: "panic", Type: String, Resolve: func(context.Context, ResolveParams) (any, error) { panic("kaboom") }},
		{Name: "badColor", Type: color, Resolve: func(context.Context, ResolveParams) (any, error) { return "PURPLE", nil }},
		{Name: "bigInt", Type: Int, Resolve: func(context.Context, ResolveParams) (any, error) { return int64(1) << 40, nil }},
		{Name: "notList", Type: ListOf(String), Resolve: func(context.Context, ResolveParams) (any, error) { return "nope", nil }},
	}}
	mutation := &Object{Name: "Mutation", Fields: []*FieldDef{
		{Name: "add", Type: NonNullOf(Int), Args: []*InputValue{{Name: "n", Type: NonNullOf(Int)}},
			Resolve: func(_ context.Context, p ResolveParams) (any, error) {
				added = append(added, p.Args["n"].(int))
				return len(added), nil
			}},
	}}
	s, err := NewSchema(query, mutation)
	if err != nil {
		t.Fatal(err)
	}
	return s, &added
}

// run executes a request and returns the response re-encoded as JSON.
func run(t *testing.T, s *Schema, query string, vars map[string]any) string {
	t.Helper()
	resp := s.Execute(context.Background(), Request{Query: query, Variables: vars})
	b, err := json.Marshal(resp)
	if err != nil {
		t.Fatal(err)
	}
	return string(b)
}

// jsonVars decodes variables the way the HTTP handler does (UseNumber).
func jsonVars(t *testing.T, s string) map[string]any {
	t.Helper()
	var m map[string]any
	dec := json.NewDecoder(stringsReader(s))
	dec.UseNumber()
	if err := dec.Decode(&m); err != nil {
		t.Fatal(err)
	}
	return m
}
