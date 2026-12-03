package graphql

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"reflect"
	"strings"
)

// Request is one GraphQL request.
type Request struct {
	Query         string         `json:"query"`
	OperationName string         `json:"operationName,omitempty"`
	Variables     map[string]any `json:"variables,omitempty"`
}

// Response is the result of a request. When the request fails before
// execution starts (syntax, validation or variable errors) there is no
// "data" key at all; when execution starts, "data" is present, possibly null.
type Response struct {
	Data   any
	Errors Errors
	noData bool
}

// HasData reports whether execution started, i.e. whether "data" is present.
func (r *Response) HasData() bool { return !r.noData }

func (r *Response) MarshalJSON() ([]byte, error) {
	var buf bytes.Buffer
	buf.WriteByte('{')
	if len(r.Errors) > 0 {
		b, err := json.Marshal([]*Error(r.Errors))
		if err != nil {
			return nil, err
		}
		buf.WriteString(`"errors":`)
		buf.Write(b)
	}
	if !r.noData {
		if len(r.Errors) > 0 {
			buf.WriteByte(',')
		}
		b, err := json.Marshal(r.Data)
		if err != nil {
			return nil, err
		}
		buf.WriteString(`"data":`)
		buf.Write(b)
	}
	buf.WriteByte('}')
	return buf.Bytes(), nil
}

func requestError(errs ...*Error) *Response { return &Response{Errors: errs, noData: true} }

// OrderedMap is a JSON object that keeps fields in query order, as the spec
// requires for response objects.
type OrderedMap struct {
	keys   []string
	values map[string]any
}

func newOrderedMap(n int) *OrderedMap {
	return &OrderedMap{keys: make([]string, 0, n), values: make(map[string]any, n)}
}

func (m *OrderedMap) set(k string, v any) {
	if _, ok := m.values[k]; !ok {
		m.keys = append(m.keys, k)
	}
	m.values[k] = v
}

// Keys returns the keys in order.
func (m *OrderedMap) Keys() []string { return m.keys }

// Get returns the value for k.
func (m *OrderedMap) Get(k string) (any, bool) { v, ok := m.values[k]; return v, ok }

func (m *OrderedMap) MarshalJSON() ([]byte, error) {
	var buf bytes.Buffer
	buf.WriteByte('{')
	for i, k := range m.keys {
		if i > 0 {
			buf.WriteByte(',')
		}
		kb, _ := json.Marshal(k)
		buf.Write(kb)
		buf.WriteByte(':')
		vb, err := json.Marshal(m.values[k])
		if err != nil {
			return nil, err
		}
		buf.Write(vb)
	}
	buf.WriteByte('}')
	return buf.Bytes(), nil
}

// Execute parses, validates and executes a request.
func (s *Schema) Execute(ctx context.Context, req Request) *Response {
	doc, err := Parse(req.Query)
	if err != nil {
		if gerr, ok := err.(*Error); ok {
			return requestError(gerr)
		}
		return requestError(&Error{Message: err.Error()})
	}
	if errs := s.Validate(doc); len(errs) > 0 {
		return requestError(errs...)
	}
	op, gerr := selectOperation(doc, req.OperationName)
	if gerr != nil {
		return requestError(gerr)
	}
	return s.ExecuteOperation(ctx, doc, op, req.Variables)
}

// ExecuteOperation runs one operation of an already validated document.
func (s *Schema) ExecuteOperation(ctx context.Context, doc *Document, op *Operation, rawVars map[string]any) *Response {
	vars, errs := s.coerceVariables(op, rawVars)
	if len(errs) > 0 {
		return requestError(errs...)
	}
	var root *Object
	switch op.Kind {
	case "query":
		root = s.Query
	case "mutation":
		root = s.Mutation
		if root == nil {
			return requestError(errAt(op.Loc, "Schema is not configured to execute mutation operation."))
		}
	default:
		return requestError(errAt(op.Loc, fmt.Sprintf("Schema is not configured to execute %s operation.", op.Kind)))
	}
	e := &executor{schema: s, doc: doc, vars: vars}
	// Query fields could run in parallel; mutation fields must run in order.
	// This executor runs both serially, which satisfies both rules.
	data, ok := e.selectionSet(ctx, root, nil, op.Selections, nil)
	resp := &Response{Errors: e.errors}
	if ok {
		resp.Data = data
	}
	return resp
}

// OperationKind returns the kind of the operation that a request would run,
// so the HTTP layer can refuse mutations over GET before executing anything.
func OperationKind(doc *Document, name string) (string, error) {
	op, err := selectOperation(doc, name)
	if err != nil {
		return "", err
	}
	return op.Kind, nil
}

func selectOperation(doc *Document, name string) (*Operation, *Error) {
	if name == "" {
		if len(doc.Operations) != 1 {
			return nil, &Error{Message: "Must provide operation name if query contains multiple operations."}
		}
		return doc.Operations[0], nil
	}
	for _, op := range doc.Operations {
		if op.Name == name {
			return op, nil
		}
	}
	return nil, &Error{Message: fmt.Sprintf("Unknown operation named \"%s\".", name)}
}

type executor struct {
	schema *Schema
	doc    *Document
	vars   map[string]any
	errors Errors
}

func (e *executor) addError(msg string, fields []*Field, path []any) {
	locs := make([]Location, 0, 1)
	if len(fields) > 0 {
		locs = append(locs, fields[0].Loc)
	}
	e.errors = append(e.errors, &Error{Message: msg, Locations: locs, Path: append([]any(nil), path...)})
}

type fieldGroup struct {
	key    string
	fields []*Field
}

// collectFields implements CollectFields: it flattens fragments, applies
// @skip/@include and groups fields by response key, keeping first-seen order.
func (e *executor) collectFields(t *Object, sels []Selection, groups []fieldGroup, visited map[string]bool) []fieldGroup {
	for _, sel := range sels {
		switch sel := sel.(type) {
		case *Field:
			if !e.included(sel.Directives) {
				continue
			}
			key := sel.ResponseKey()
			found := false
			for i := range groups {
				if groups[i].key == key {
					groups[i].fields = append(groups[i].fields, sel)
					found = true
					break
				}
			}
			if !found {
				groups = append(groups, fieldGroup{key: key, fields: []*Field{sel}})
			}
		case *InlineFragment:
			if !e.included(sel.Directives) || (sel.TypeCondition != "" && sel.TypeCondition != t.Name) {
				continue
			}
			groups = e.collectFields(t, sel.Selections, groups, visited)
		case *FragmentSpread:
			if visited[sel.Name] || !e.included(sel.Directives) {
				continue
			}
			visited[sel.Name] = true
			frag := e.doc.Fragment(sel.Name)
			if frag == nil || frag.TypeCondition != t.Name {
				continue
			}
			groups = e.collectFields(t, frag.Selections, groups, visited)
		}
	}
	return groups
}

func (e *executor) included(ds []*Directive) bool {
	for _, d := range ds {
		if d.Name != "skip" && d.Name != "include" {
			continue
		}
		a := findArg(d.Args, "if")
		if a == nil {
			continue
		}
		v, err := coerceLiteral(NonNullOf(Boolean), a.Value, e.vars)
		if err != nil {
			continue // validation guarantees this does not happen
		}
		if b, _ := v.(bool); (d.Name == "skip") == b {
			return false
		}
	}
	return true
}

// selectionSet executes the fields of one object. ok=false means a non-null
// field below produced null, so this whole object must become null.
func (e *executor) selectionSet(ctx context.Context, t *Object, src any, sels []Selection, path []any) (*OrderedMap, bool) {
	groups := e.collectFields(t, sels, nil, map[string]bool{})
	out := newOrderedMap(len(groups))
	for _, g := range groups {
		v, ok := e.field(ctx, t, src, g, append(path, g.key))
		if !ok {
			return nil, false
		}
		out.set(g.key, v)
	}
	return out, true
}

func (e *executor) field(ctx context.Context, t *Object, src any, g fieldGroup, path []any) (any, bool) {
	f := g.fields[0]
	if f.Name == "__typename" {
		return t.Name, true
	}
	def := t.Field(f.Name)
	if def == nil {
		if t == e.schema.Query {
			def = introspectionRootField(e.schema, f.Name)
		}
		if def == nil {
			return nil, true // validation prevents this
		}
	}
	fail := func(msg string) (any, bool) {
		e.addError(msg, g.fields, path)
		_, nn := def.Type.(*NonNull)
		return nil, !nn
	}
	args, err := coerceArgs(def.Args, f.Args, e.vars)
	if err != nil {
		return fail(err.Error())
	}
	if err := ctx.Err(); err != nil {
		return fail("Request canceled: " + err.Error())
	}
	val, err := e.resolve(ctx, def, ResolveParams{
		Source: src,
		Args:   args,
		Info:   ResolveInfo{FieldName: f.Name, ParentType: t, Path: append([]any(nil), path...), Fields: g.fields},
	})
	if err != nil {
		return fail(err.Error())
	}
	return e.complete(ctx, def.Type, g.fields, path, val)
}

func (e *executor) resolve(ctx context.Context, def *FieldDef, p ResolveParams) (val any, err error) {
	defer func() {
		if r := recover(); r != nil {
			val, err = nil, fmt.Errorf("Internal error while resolving %s.%s.", p.Info.ParentType.Name, def.Name)
		}
	}()
	if def.Resolve != nil {
		return def.Resolve(ctx, p)
	}
	return defaultResolve(p.Source, def.Name), nil
}

// complete implements CompleteValue. Errors become null at the nearest
// nullable position: a nullable type absorbs a failure below it, a non-null
// type passes it up (ok=false) to its parent.
func (e *executor) complete(ctx context.Context, t Type, fields []*Field, path []any, val any) (any, bool) {
	if nn, ok := t.(*NonNull); ok {
		v, ok := e.completeNullable(ctx, nn.Of, fields, path, val)
		if !ok {
			return nil, false
		}
		if v == nil {
			e.addError(fmt.Sprintf("Cannot return null for non-nullable field %s.", fieldDesc(path, t)), fields, path)
			return nil, false
		}
		return v, true
	}
	v, ok := e.completeNullable(ctx, t, fields, path, val)
	if !ok {
		return nil, true
	}
	return v, true
}

func fieldDesc(path []any, t Type) string {
	parts := make([]string, len(path))
	for i, p := range path {
		parts[i] = fmt.Sprint(p)
	}
	return strings.Join(parts, ".") + " (" + t.String() + ")"
}

func (e *executor) completeNullable(ctx context.Context, t Type, fields []*Field, path []any, val any) (any, bool) {
	if isNil(val) {
		return nil, true
	}
	switch t := t.(type) {
	case *List:
		rv := reflect.ValueOf(val)
		if rv.Kind() != reflect.Slice && rv.Kind() != reflect.Array {
			e.addError(fmt.Sprintf("Expected a list for field of type %s, got %T.", t, val), fields, path)
			return nil, false
		}
		out := make([]any, rv.Len())
		for i := range out {
			item, ok := e.complete(ctx, t.Of, fields, append(path, i), rv.Index(i).Interface())
			if !ok {
				return nil, false
			}
			out[i] = item
		}
		return out, true
	case *Scalar:
		v, err := t.Serialize(deref(val))
		if err != nil {
			e.addError(err.Error(), fields, path)
			return nil, false
		}
		return v, true
	case *Enum:
		name := fmt.Sprint(deref(val))
		if !t.has(name) {
			e.addError(fmt.Sprintf("Enum \"%s\" cannot represent value: %q", t.Name, name), fields, path)
			return nil, false
		}
		return name, true
	case *Object:
		var sels []Selection
		for _, f := range fields {
			sels = append(sels, f.Selections...)
		}
		m, ok := e.selectionSet(ctx, t, val, sels, path)
		if !ok {
			return nil, false
		}
		return m, true
	}
	e.addError(fmt.Sprintf("Cannot complete value of type %s.", t), fields, path)
	return nil, false
}

func isNil(v any) bool {
	if v == nil {
		return true
	}
	rv := reflect.ValueOf(v)
	switch rv.Kind() {
	case reflect.Ptr, reflect.Map, reflect.Slice, reflect.Interface, reflect.Func, reflect.Chan:
		return rv.IsNil()
	}
	return false
}

func deref(v any) any {
	rv := reflect.ValueOf(v)
	for rv.Kind() == reflect.Ptr && !rv.IsNil() {
		rv = rv.Elem()
	}
	return rv.Interface()
}

// defaultResolve reads a map key, or an exported struct field whose
// `graphql` tag, `json` tag or (case-insensitive) name matches.
func defaultResolve(src any, name string) any {
	if src == nil {
		return nil
	}
	if m, ok := src.(map[string]any); ok {
		return m[name]
	}
	rv := reflect.ValueOf(src)
	for rv.Kind() == reflect.Ptr {
		if rv.IsNil() {
			return nil
		}
		rv = rv.Elem()
	}
	if rv.Kind() != reflect.Struct {
		return nil
	}
	rt := rv.Type()
	var fallback = -1
	for i := 0; i < rt.NumField(); i++ {
		sf := rt.Field(i)
		if !sf.IsExported() {
			continue
		}
		if tag := sf.Tag.Get("graphql"); tag != "" {
			if tag == name {
				return rv.Field(i).Interface()
			}
			continue
		}
		if tag, _, _ := strings.Cut(sf.Tag.Get("json"), ","); tag == name {
			return rv.Field(i).Interface()
		}
		if fallback < 0 && strings.EqualFold(sf.Name, name) {
			fallback = i
		}
	}
	if fallback >= 0 {
		return rv.Field(fallback).Interface()
	}
	return nil
}
