package graphql

import (
	"encoding/json"
	"fmt"
	"sort"
	"strconv"
	"strings"
)

// typeFromRef resolves a TypeRef written in a query against the schema.
func (s *Schema) typeFromRef(r *TypeRef) Type {
	var t Type
	if r.Elem != nil {
		inner := s.typeFromRef(r.Elem)
		if inner == nil {
			return nil
		}
		t = ListOf(inner)
	} else {
		nt := s.types[r.Name]
		if nt == nil {
			return nil
		}
		t = nt
	}
	if r.NonNull {
		t = NonNullOf(t)
	}
	return t
}

func isMissingVar(v *Value, vars map[string]any) bool {
	if v.Kind != VariableValue {
		return false
	}
	_, ok := vars[v.Raw]
	return !ok
}

// coerceLiteral turns a query literal into the Go value resolvers receive.
// vars holds already-coerced variable values; validation has already checked
// that each variable's type fits where it is used.
func coerceLiteral(t Type, v *Value, vars map[string]any) (any, error) {
	if v.Kind == VariableValue {
		val := vars[v.Raw]
		if _, nn := t.(*NonNull); nn && val == nil {
			return nil, fmt.Errorf("Variable \"$%s\" of non-null type %s must not be null.", v.Raw, t)
		}
		return val, nil
	}
	if nn, ok := t.(*NonNull); ok {
		if v.Kind == NullValue {
			return nil, fmt.Errorf("Expected value of non-null type %s, found null.", t)
		}
		return coerceLiteral(nn.Of, v, vars)
	}
	if v.Kind == NullValue {
		return nil, nil
	}
	switch t := t.(type) {
	case *List:
		if v.Kind != ListValue { // a single value is coerced to a one-element list
			item, err := coerceLiteral(t.Of, v, vars)
			if err != nil {
				return nil, err
			}
			return []any{item}, nil
		}
		out := make([]any, len(v.List))
		for i, item := range v.List {
			c, err := coerceLiteral(t.Of, item, vars)
			if err != nil {
				return nil, fmt.Errorf("In element #%d: %w", i, err)
			}
			out[i] = c
		}
		return out, nil
	case *InputObject:
		if v.Kind != ObjectValue {
			return nil, fmt.Errorf("Expected value of type %s, found %s.", t, printValue(v))
		}
		given := map[string]*Value{}
		for _, f := range v.Fields {
			if t.field(f.Name) == nil {
				return nil, fmt.Errorf("Field \"%s\" is not defined by type %s.", f.Name, t)
			}
			if _, dup := given[f.Name]; dup {
				return nil, fmt.Errorf("There can be only one input field named \"%s\".", f.Name)
			}
			given[f.Name] = f.Value
		}
		out := map[string]any{}
		for _, fd := range t.Fields {
			fv, ok := given[fd.Name]
			if !ok || isMissingVar(fv, vars) {
				if fd.HasDefault {
					out[fd.Name] = fd.Default
				} else if _, nn := fd.Type.(*NonNull); nn {
					return nil, fmt.Errorf("Field %s.%s of required type %s was not provided.", t, fd.Name, fd.Type)
				}
				continue
			}
			c, err := coerceLiteral(fd.Type, fv, vars)
			if err != nil {
				return nil, fmt.Errorf("In field \"%s\": %w", fd.Name, err)
			}
			out[fd.Name] = c
		}
		return out, nil
	case *Enum:
		if v.Kind != EnumValue || !t.has(v.Raw) {
			return nil, fmt.Errorf("Value %s does not exist in \"%s\" enum.", printValue(v), t)
		}
		return v.Raw, nil
	case *Scalar:
		return t.ParseLiteral(v)
	}
	return nil, fmt.Errorf("Type %s is not an input type.", t)
}

// coerceInput coerces a JSON-decoded variable value (numbers as json.Number).
func coerceInput(t Type, v any, path string) (any, error) {
	at := func(err error) error {
		if path == "" {
			return err
		}
		return fmt.Errorf("at \"%s\": %w", path, err)
	}
	if nn, ok := t.(*NonNull); ok {
		if v == nil {
			return nil, at(fmt.Errorf("Expected non-nullable type \"%s\" not to be null.", t))
		}
		return coerceInput(nn.Of, v, path)
	}
	if v == nil {
		return nil, nil
	}
	switch t := t.(type) {
	case *List:
		items, ok := v.([]any)
		if !ok {
			c, err := coerceInput(t.Of, v, path)
			if err != nil {
				return nil, err
			}
			return []any{c}, nil
		}
		out := make([]any, len(items))
		for i, item := range items {
			c, err := coerceInput(t.Of, item, path+"["+strconv.Itoa(i)+"]")
			if err != nil {
				return nil, err
			}
			out[i] = c
		}
		return out, nil
	case *InputObject:
		obj, ok := v.(map[string]any)
		if !ok {
			return nil, at(fmt.Errorf("Expected type \"%s\" to be an object.", t))
		}
		keys := make([]string, 0, len(obj))
		for k := range obj {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		for _, k := range keys {
			if t.field(k) == nil {
				return nil, at(fmt.Errorf("Field \"%s\" is not defined by type \"%s\".", k, t))
			}
		}
		out := map[string]any{}
		for _, fd := range t.Fields {
			fv, ok := obj[fd.Name]
			if !ok {
				if fd.HasDefault {
					out[fd.Name] = fd.Default
				} else if _, nn := fd.Type.(*NonNull); nn {
					return nil, at(fmt.Errorf("Field \"%s\" of required type \"%s\" was not provided.", fd.Name, fd.Type))
				}
				continue
			}
			sub := fd.Name
			if path != "" {
				sub = path + "." + fd.Name
			}
			c, err := coerceInput(fd.Type, fv, sub)
			if err != nil {
				return nil, err
			}
			out[fd.Name] = c
		}
		return out, nil
	case *Enum:
		s, ok := v.(string)
		if !ok || !t.has(s) {
			return nil, at(fmt.Errorf("Value %s does not exist in \"%s\" enum.", jsonish(v), t))
		}
		return s, nil
	case *Scalar:
		c, err := t.ParseValue(v)
		if err != nil {
			return nil, at(err)
		}
		return c, nil
	}
	return nil, at(fmt.Errorf("Type %s is not an input type.", t))
}

// coerceVariables implements CoerceVariableValues from the spec.
func (s *Schema) coerceVariables(op *Operation, raw map[string]any) (map[string]any, Errors) {
	out := map[string]any{}
	var errs Errors
	for _, d := range op.Vars {
		t := s.typeFromRef(d.Type)
		if t == nil || !isInputType(t) {
			continue // reported by validation
		}
		v, present := raw[d.Name]
		if !present {
			if d.Default != nil {
				c, err := coerceLiteral(t, d.Default, nil)
				if err != nil {
					errs = append(errs, errAt(d.Loc, fmt.Sprintf("Variable \"$%s\" has an invalid default value: %v", d.Name, err)))
					continue
				}
				out[d.Name] = c
			} else if _, nn := t.(*NonNull); nn {
				errs = append(errs, errAt(d.Loc, fmt.Sprintf("Variable \"$%s\" of required type \"%s\" was not provided.", d.Name, t)))
			}
			continue
		}
		c, err := coerceInput(t, v, "")
		if err != nil {
			errs = append(errs, errAt(d.Loc, fmt.Sprintf("Variable \"$%s\" got invalid value %s; %v", d.Name, truncate(jsonish(v), 80), err)))
			continue
		}
		out[d.Name] = c
	}
	return out, errs
}

// coerceArgs implements CoerceArgumentValues from the spec.
func coerceArgs(defs []*InputValue, args []*Argument, vars map[string]any) (map[string]any, error) {
	out := map[string]any{}
	for _, d := range defs {
		a := findArg(args, d.Name)
		if a == nil || isMissingVar(a.Value, vars) {
			if d.HasDefault {
				out[d.Name] = d.Default
			} else if _, nn := d.Type.(*NonNull); nn {
				return nil, fmt.Errorf("Argument \"%s\" of required type \"%s\" was not provided.", d.Name, d.Type)
			}
			continue
		}
		c, err := coerceLiteral(d.Type, a.Value, vars)
		if err != nil {
			return nil, fmt.Errorf("Argument \"%s\" has invalid value %s: %v", d.Name, printValue(a.Value), err)
		}
		out[d.Name] = c
	}
	return out, nil
}

// printValue renders a literal back as GraphQL source, for error messages.
func printValue(v *Value) string {
	switch v.Kind {
	case VariableValue:
		return "$" + v.Raw
	case StringValue:
		b, _ := json.Marshal(v.Raw)
		return string(b)
	case ListValue:
		parts := make([]string, len(v.List))
		for i, item := range v.List {
			parts[i] = printValue(item)
		}
		return "[" + strings.Join(parts, ", ") + "]"
	case ObjectValue:
		parts := make([]string, len(v.Fields))
		for i, f := range v.Fields {
			parts[i] = f.Name + ": " + printValue(f.Value)
		}
		return "{" + strings.Join(parts, ", ") + "}"
	case NullValue:
		return "null"
	}
	return v.Raw
}

// printGoValue renders a coerced Go value as a GraphQL literal of type t.
// Introspection uses it for "defaultValue".
func printGoValue(t Type, v any) string {
	if nn, ok := t.(*NonNull); ok {
		t = nn.Of
	}
	if v == nil {
		return "null"
	}
	switch t := t.(type) {
	case *List:
		items, ok := v.([]any)
		if !ok {
			return printGoValue(t.Of, v)
		}
		parts := make([]string, len(items))
		for i, item := range items {
			parts[i] = printGoValue(t.Of, item)
		}
		return "[" + strings.Join(parts, ", ") + "]"
	case *InputObject:
		m, _ := v.(map[string]any)
		var parts []string
		for _, f := range t.Fields {
			if fv, ok := m[f.Name]; ok {
				parts = append(parts, f.Name+": "+printGoValue(f.Type, fv))
			}
		}
		return "{" + strings.Join(parts, ", ") + "}"
	case *Enum:
		return fmt.Sprint(v)
	case *Scalar:
		s, err := t.Serialize(v)
		if err != nil {
			return "null"
		}
		if str, ok := s.(string); ok {
			b, _ := json.Marshal(str)
			return string(b)
		}
		return jsonish(s)
	}
	return jsonish(v)
}

func truncate(s string, n int) string {
	if len(s) <= n {
		return s
	}
	return s[:n] + "..."
}
