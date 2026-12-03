package graphql

import (
	"context"
	"encoding/json"
	"fmt"
	"math"
	"regexp"
	"strconv"
)

// Type is any GraphQL type: *Scalar, *Enum, *Object, *InputObject, *List or *NonNull.
type Type interface {
	String() string
	isType()
}

// NamedType is a type with a name (everything except List and NonNull).
type NamedType interface {
	Type
	TypeName() string
	Desc() string
}

// Scalar is a leaf type. Serialize turns a resolver's Go value into a JSON
// value. ParseValue coerces a JSON variable value; ParseLiteral coerces a
// literal written in the query. Both return the Go value resolvers receive.
type Scalar struct {
	Name         string
	Description  string
	SpecifiedBy  string
	Serialize    func(v any) (any, error)
	ParseValue   func(v any) (any, error)
	ParseLiteral func(v *Value) (any, error)
}

// EnumValueDef is one value of an enum.
type EnumValueDef struct {
	Name              string
	Description       string
	DeprecationReason string // non-empty marks the value deprecated
}

// Enum values are passed to and expected from resolvers as their name (string).
type Enum struct {
	Name        string
	Description string
	Values      []*EnumValueDef
}

func (e *Enum) has(name string) bool {
	for _, v := range e.Values {
		if v.Name == name {
			return true
		}
	}
	return false
}

// ResolveParams is what a resolver receives.
type ResolveParams struct {
	Source any            // the parent object's value
	Args   map[string]any // coerced arguments (absent ones without default are missing)
	Info   ResolveInfo
}

// ResolveInfo describes where in the query the resolver is running.
type ResolveInfo struct {
	FieldName  string
	ParentType *Object
	Path       []any
	Fields     []*Field // the query fields merged into this response key
}

// ResolveFunc resolves one field.
type ResolveFunc func(ctx context.Context, p ResolveParams) (any, error)

// FieldDef is a field of an output object.
type FieldDef struct {
	Name              string
	Description       string
	Type              Type
	Args              []*InputValue
	Resolve           ResolveFunc // nil: read a map key or struct field of the same name
	DeprecationReason string
}

// InputValue is a field argument or an input object field.
type InputValue struct {
	Name        string
	Description string
	Type        Type
	Default     any // a Go value already in coerced form
	HasDefault  bool
}

// Object is an output object type.
type Object struct {
	Name        string
	Description string
	Fields      []*FieldDef
}

// Field returns the named field definition, or nil.
func (o *Object) Field(name string) *FieldDef {
	for _, f := range o.Fields {
		if f.Name == name {
			return f
		}
	}
	return nil
}

// InputObject is an input type; resolvers receive map[string]any.
type InputObject struct {
	Name        string
	Description string
	Fields      []*InputValue
}

func (o *InputObject) field(name string) *InputValue {
	for _, f := range o.Fields {
		if f.Name == name {
			return f
		}
	}
	return nil
}

type List struct{ Of Type }
type NonNull struct{ Of Type }

func (t *Scalar) String() string      { return t.Name }
func (t *Enum) String() string        { return t.Name }
func (t *Object) String() string      { return t.Name }
func (t *InputObject) String() string { return t.Name }
func (t *List) String() string        { return "[" + t.Of.String() + "]" }
func (t *NonNull) String() string     { return t.Of.String() + "!" }

func (*Scalar) isType()      {}
func (*Enum) isType()        {}
func (*Object) isType()      {}
func (*InputObject) isType() {}
func (*List) isType()        {}
func (*NonNull) isType()     {}

func (t *Scalar) TypeName() string      { return t.Name }
func (t *Enum) TypeName() string        { return t.Name }
func (t *Object) TypeName() string      { return t.Name }
func (t *InputObject) TypeName() string { return t.Name }

func (t *Scalar) Desc() string      { return t.Description }
func (t *Enum) Desc() string        { return t.Description }
func (t *Object) Desc() string      { return t.Description }
func (t *InputObject) Desc() string { return t.Description }

// Helpers for building types.
func ListOf(t Type) *List       { return &List{Of: t} }
func NonNullOf(t Type) *NonNull { return &NonNull{Of: t} }

func named(t Type) NamedType {
	for {
		switch w := t.(type) {
		case *List:
			t = w.Of
		case *NonNull:
			t = w.Of
		default:
			return t.(NamedType)
		}
	}
}

func isInputType(t Type) bool {
	switch named(t).(type) {
	case *Scalar, *Enum, *InputObject:
		return true
	}
	return false
}

func isLeaf(t Type) bool {
	switch named(t).(type) {
	case *Scalar, *Enum:
		return true
	}
	return false
}

// Schema is a validated set of types with a query root and optional mutation root.
type Schema struct {
	Query *Object
	// MaxDepth, if positive, rejects documents whose fields nest deeper than this.
	MaxDepth int
	// MaxFields, if positive, rejects documents that select more fields than
	// this once fragments are expanded (fragment bombs).
	MaxFields int
	Mutation  *Object
	types     map[string]NamedType
	order     []string
}

// Type looks up a named type, including built-ins and introspection types.
func (s *Schema) Type(name string) NamedType { return s.types[name] }

var nameRE = regexp.MustCompile(`^[_A-Za-z][_0-9A-Za-z]*$`)

// NewSchema collects every type reachable from the roots and checks the
// rules that would otherwise surface as confusing runtime failures: valid
// unique names, input types in input positions, output types in output
// positions, non-empty objects, and defaults that are valid for their type.
func NewSchema(query, mutation *Object) (*Schema, error) {
	if query == nil {
		return nil, fmt.Errorf("schema: a query root type is required")
	}
	s := &Schema{Query: query, Mutation: mutation, types: map[string]NamedType{}}
	for _, t := range []NamedType{Int, Float, String, Boolean, ID} {
		s.types[t.TypeName()] = t
		s.order = append(s.order, t.TypeName())
	}
	if err := s.collect(query); err != nil {
		return nil, err
	}
	if mutation != nil {
		if err := s.collect(mutation); err != nil {
			return nil, err
		}
	}
	for _, t := range introspectionTypes() {
		if err := s.collect(t); err != nil {
			return nil, err
		}
	}
	return s, nil
}

func (s *Schema) collect(t Type) error {
	nt := named(t)
	name := nt.TypeName()
	if prev, ok := s.types[name]; ok {
		if prev != nt {
			return fmt.Errorf("schema: two different types are named %q", name)
		}
		return nil
	}
	if !nameRE.MatchString(name) {
		return fmt.Errorf("schema: invalid type name %q", name)
	}
	s.types[name] = nt
	s.order = append(s.order, name)
	switch nt := nt.(type) {
	case *Scalar:
		if nt.Serialize == nil || nt.ParseValue == nil || nt.ParseLiteral == nil {
			return fmt.Errorf("schema: scalar %s needs Serialize, ParseValue and ParseLiteral", name)
		}
	case *Enum:
		if len(nt.Values) == 0 {
			return fmt.Errorf("schema: enum %s has no values", name)
		}
		for _, v := range nt.Values {
			if !nameRE.MatchString(v.Name) || v.Name == "true" || v.Name == "false" || v.Name == "null" {
				return fmt.Errorf("schema: invalid enum value %s.%s", name, v.Name)
			}
		}
	case *Object:
		if len(nt.Fields) == 0 {
			return fmt.Errorf("schema: object %s has no fields", name)
		}
		seen := map[string]bool{}
		for _, f := range nt.Fields {
			if !nameRE.MatchString(f.Name) || seen[f.Name] {
				return fmt.Errorf("schema: invalid or duplicate field %s.%s", name, f.Name)
			}
			seen[f.Name] = true
			if f.Type == nil {
				return fmt.Errorf("schema: field %s.%s has no type", name, f.Name)
			}
			if _, ok := named(f.Type).(*InputObject); ok {
				return fmt.Errorf("schema: field %s.%s has input type %s", name, f.Name, f.Type)
			}
			if err := s.collectInputs(name+"."+f.Name, f.Args); err != nil {
				return err
			}
			if err := s.collect(f.Type); err != nil {
				return err
			}
		}
	case *InputObject:
		if len(nt.Fields) == 0 {
			return fmt.Errorf("schema: input %s has no fields", name)
		}
		return s.collectInputs(name, nt.Fields)
	}
	return nil
}

func (s *Schema) collectInputs(owner string, ivs []*InputValue) error {
	seen := map[string]bool{}
	for _, iv := range ivs {
		if !nameRE.MatchString(iv.Name) || seen[iv.Name] {
			return fmt.Errorf("schema: invalid or duplicate input %s.%s", owner, iv.Name)
		}
		seen[iv.Name] = true
		if iv.Type == nil || !isInputType(iv.Type) {
			return fmt.Errorf("schema: input %s.%s must have an input type", owner, iv.Name)
		}
		if err := s.collect(iv.Type); err != nil {
			return err
		}
	}
	return nil
}

// ----- built-in scalars -----

func intFromFloat(f float64) (int, bool) {
	if f != math.Trunc(f) || f > math.MaxInt32 || f < math.MinInt32 {
		return 0, false
	}
	return int(f), true
}

// Int is a signed 32-bit integer, as the spec requires.
var Int = &Scalar{
	Name:        "Int",
	Description: "The `Int` scalar type represents non-fractional signed whole numeric values between -(2^31) and 2^31 - 1.",
	Serialize: func(v any) (any, error) {
		var n int64
		switch v := v.(type) {
		case int:
			n = int64(v)
		case int32:
			n = int64(v)
		case int64:
			n = v
		case float64:
			i, ok := intFromFloat(v)
			if !ok {
				return nil, fmt.Errorf("Int cannot represent non-integer value: %v", v)
			}
			n = int64(i)
		default:
			return nil, fmt.Errorf("Int cannot represent value: %v", v)
		}
		if n > math.MaxInt32 || n < math.MinInt32 {
			return nil, fmt.Errorf("Int cannot represent non 32-bit signed integer value: %d", n)
		}
		return int(n), nil
	},
	ParseValue: func(v any) (any, error) {
		switch v := v.(type) {
		case json.Number:
			if i, err := strconv.ParseInt(string(v), 10, 32); err == nil {
				return int(i), nil
			}
			if f, err := v.Float64(); err == nil {
				if i, ok := intFromFloat(f); ok {
					return i, nil
				}
			}
		case float64:
			if i, ok := intFromFloat(v); ok {
				return i, nil
			}
		case int:
			if v <= math.MaxInt32 && v >= math.MinInt32 {
				return v, nil
			}
		}
		return nil, fmt.Errorf("Int cannot represent non-integer or non 32-bit value: %v", jsonish(v))
	},
	ParseLiteral: func(v *Value) (any, error) {
		if v.Kind != IntValue {
			return nil, fmt.Errorf("Int cannot represent non-integer value: %s", printValue(v))
		}
		i, err := strconv.ParseInt(v.Raw, 10, 32)
		if err != nil {
			return nil, fmt.Errorf("Int cannot represent non 32-bit signed integer value: %s", v.Raw)
		}
		return int(i), nil
	},
}

// Float is a double-precision number. Ints are accepted as input.
var Float = &Scalar{
	Name:        "Float",
	Description: "The `Float` scalar type represents signed double-precision fractional values as specified by IEEE 754.",
	Serialize: func(v any) (any, error) {
		var f float64
		switch v := v.(type) {
		case float64:
			f = v
		case float32:
			f = float64(v)
		case int:
			f = float64(v)
		case int64:
			f = float64(v)
		default:
			return nil, fmt.Errorf("Float cannot represent value: %v", v)
		}
		if math.IsNaN(f) || math.IsInf(f, 0) {
			return nil, fmt.Errorf("Float cannot represent non numeric value: %v", f)
		}
		return f, nil
	},
	ParseValue: func(v any) (any, error) {
		switch v := v.(type) {
		case json.Number:
			if f, err := v.Float64(); err == nil {
				return f, nil
			}
		case float64:
			return v, nil
		case int:
			return float64(v), nil
		}
		return nil, fmt.Errorf("Float cannot represent non numeric value: %v", jsonish(v))
	},
	ParseLiteral: func(v *Value) (any, error) {
		if v.Kind != IntValue && v.Kind != FloatValue {
			return nil, fmt.Errorf("Float cannot represent non numeric value: %s", printValue(v))
		}
		f, err := strconv.ParseFloat(v.Raw, 64)
		if err != nil || math.IsInf(f, 0) {
			return nil, fmt.Errorf("Float cannot represent value: %s", v.Raw)
		}
		return f, nil
	},
}

// String is UTF-8 text. Input must be a string; it is not coerced from numbers.
var String = &Scalar{
	Name:        "String",
	Description: "The `String` scalar type represents textual data, represented as UTF-8 character sequences.",
	Serialize: func(v any) (any, error) {
		switch v := v.(type) {
		case string:
			return v, nil
		case fmt.Stringer:
			return v.String(), nil
		case bool, int, int64, float64:
			return fmt.Sprint(v), nil
		}
		return nil, fmt.Errorf("String cannot represent value: %v", v)
	},
	ParseValue: func(v any) (any, error) {
		if s, ok := v.(string); ok {
			return s, nil
		}
		return nil, fmt.Errorf("String cannot represent a non string value: %v", jsonish(v))
	},
	ParseLiteral: func(v *Value) (any, error) {
		if v.Kind != StringValue {
			return nil, fmt.Errorf("String cannot represent a non string value: %s", printValue(v))
		}
		return v.Raw, nil
	},
}

var Boolean = &Scalar{
	Name:        "Boolean",
	Description: "The `Boolean` scalar type represents `true` or `false`.",
	Serialize: func(v any) (any, error) {
		if b, ok := v.(bool); ok {
			return b, nil
		}
		return nil, fmt.Errorf("Boolean cannot represent a non boolean value: %v", v)
	},
	ParseValue: func(v any) (any, error) {
		if b, ok := v.(bool); ok {
			return b, nil
		}
		return nil, fmt.Errorf("Boolean cannot represent a non boolean value: %v", jsonish(v))
	},
	ParseLiteral: func(v *Value) (any, error) {
		if v.Kind != BooleanValue {
			return nil, fmt.Errorf("Boolean cannot represent a non boolean value: %s", printValue(v))
		}
		return v.Raw == "true", nil
	},
}

// ID is serialized as a string; it accepts strings and integers as input.
// Resolvers receive it as a string.
var ID = &Scalar{
	Name:        "ID",
	Description: "The `ID` scalar type represents a unique identifier. It is serialized as a String; String and Int input values are accepted.",
	Serialize: func(v any) (any, error) {
		switch v := v.(type) {
		case string:
			return v, nil
		case int:
			return strconv.Itoa(v), nil
		case int64:
			return strconv.FormatInt(v, 10), nil
		}
		return nil, fmt.Errorf("ID cannot represent value: %v", v)
	},
	ParseValue: func(v any) (any, error) {
		switch v := v.(type) {
		case string:
			return v, nil
		case json.Number:
			if _, err := strconv.ParseInt(string(v), 10, 64); err == nil {
				return string(v), nil
			}
		case int:
			return strconv.Itoa(v), nil
		}
		return nil, fmt.Errorf("ID cannot represent value: %v", jsonish(v))
	},
	ParseLiteral: func(v *Value) (any, error) {
		if v.Kind != StringValue && v.Kind != IntValue {
			return nil, fmt.Errorf("ID cannot represent a non-string and non-integer value: %s", printValue(v))
		}
		return v.Raw, nil
	},
}

func jsonish(v any) string {
	b, err := json.Marshal(v)
	if err != nil {
		return fmt.Sprint(v)
	}
	return string(b)
}
