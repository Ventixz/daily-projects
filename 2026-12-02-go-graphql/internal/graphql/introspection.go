package graphql

import (
	"context"
	"sync"
)

// Introspection is implemented as ordinary GraphQL types (__Schema, __Type,
// ...) whose resolvers read the Go schema. The executor and validator treat
// them like any other type; only the two root fields __schema and __type are
// special, because they are available on the query root of every schema.

type directiveDef struct {
	Name        string
	Description string
	Locations   []string
	Args        []*InputValue
}

var builtinDirectives = []*directiveDef{
	{
		Name:        "include",
		Description: "Directs the executor to include this field or fragment only when the `if` argument is true.",
		Locations:   []string{"FIELD", "FRAGMENT_SPREAD", "INLINE_FRAGMENT"},
		Args:        []*InputValue{{Name: "if", Description: "Included when true.", Type: NonNullOf(Boolean)}},
	},
	{
		Name:        "skip",
		Description: "Directs the executor to skip this field or fragment when the `if` argument is true.",
		Locations:   []string{"FIELD", "FRAGMENT_SPREAD", "INLINE_FRAGMENT"},
		Args:        []*InputValue{{Name: "if", Description: "Skipped when true.", Type: NonNullOf(Boolean)}},
	},
	{
		Name:        "deprecated",
		Description: "Marks an element of a GraphQL schema as no longer supported.",
		Locations:   []string{"FIELD_DEFINITION", "ARGUMENT_DEFINITION", "INPUT_FIELD_DEFINITION", "ENUM_VALUE"},
		Args:        []*InputValue{{Name: "reason", Type: String, Default: "No longer supported", HasDefault: true}},
	},
	{
		Name:        "specifiedBy",
		Description: "Exposes a URL that specifies the behavior of this scalar.",
		Locations:   []string{"SCALAR"},
		Args:        []*InputValue{{Name: "url", Type: NonNullOf(String)}},
	},
}

// typeOf wraps a Type so that the __Type resolvers can tell wrappers apart.
type typeOf struct{ t Type }

func wrap(t Type) any {
	if t == nil {
		return nil
	}
	return typeOf{t}
}

var (
	introOnce  sync.Once
	introTypes []NamedType
	schemaType *Object
	typeType   *Object
)

func src[T any](p ResolveParams) T { v, _ := p.Source.(T); return v }

func includeDeprecated(p ResolveParams) bool { b, _ := p.Args["includeDeprecated"].(bool); return b }

func buildIntrospection() {
	typeKind := &Enum{Name: "__TypeKind", Description: "An enum describing what kind of type a given `__Type` is.", Values: []*EnumValueDef{
		{Name: "SCALAR"}, {Name: "OBJECT"}, {Name: "INTERFACE"}, {Name: "UNION"},
		{Name: "ENUM"}, {Name: "INPUT_OBJECT"}, {Name: "LIST"}, {Name: "NON_NULL"},
	}}
	var locs []*EnumValueDef
	for _, l := range []string{"QUERY", "MUTATION", "SUBSCRIPTION", "FIELD", "FRAGMENT_DEFINITION",
		"FRAGMENT_SPREAD", "INLINE_FRAGMENT", "VARIABLE_DEFINITION", "SCHEMA", "SCALAR", "OBJECT",
		"FIELD_DEFINITION", "ARGUMENT_DEFINITION", "INTERFACE", "UNION", "ENUM", "ENUM_VALUE",
		"INPUT_OBJECT", "INPUT_FIELD_DEFINITION"} {
		locs = append(locs, &EnumValueDef{Name: l})
	}
	dirLoc := &Enum{Name: "__DirectiveLocation", Description: "A Directive can be adjacent to many parts of the GraphQL language.", Values: locs}

	typ := &Object{Name: "__Type", Description: "The fundamental unit of any GraphQL Schema is the type."}
	field := &Object{Name: "__Field", Description: "Object and Interface types are described by a list of Fields."}
	inputValue := &Object{Name: "__InputValue", Description: "Arguments provided to Fields or Directives and the input fields of an InputObject."}
	enumValue := &Object{Name: "__EnumValue", Description: "One possible value for a given Enum."}
	directive := &Object{Name: "__Directive", Description: "A Directive provides a way to describe alternate runtime execution and type validation behavior."}
	schema := &Object{Name: "__Schema", Description: "A GraphQL Schema defines the capabilities of a GraphQL server."}

	typeList := NonNullOf(ListOf(NonNullOf(typ)))
	deprecatedArg := []*InputValue{{Name: "includeDeprecated", Type: Boolean, Default: false, HasDefault: true}}
	desc := func(p ResolveParams) any {
		if nt, ok := src[typeOf](p).t.(NamedType); ok && nt.Desc() != "" {
			return nt.Desc()
		}
		return nil
	}

	schema.Fields = []*FieldDef{
		{Name: "description", Type: String},
		{Name: "types", Type: typeList, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			s := src[*Schema](p)
			out := make([]any, len(s.order))
			for i, n := range s.order {
				out[i] = wrap(s.types[n])
			}
			return out, nil
		}},
		{Name: "queryType", Type: NonNullOf(typ), Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return wrap(src[*Schema](p).Query), nil
		}},
		{Name: "mutationType", Type: typ, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			if m := src[*Schema](p).Mutation; m != nil {
				return wrap(m), nil
			}
			return nil, nil
		}},
		{Name: "subscriptionType", Type: typ, Resolve: func(context.Context, ResolveParams) (any, error) { return nil, nil }},
		{Name: "directives", Type: NonNullOf(ListOf(NonNullOf(directive))), Resolve: func(context.Context, ResolveParams) (any, error) {
			return builtinDirectives, nil
		}},
	}

	typ.Fields = []*FieldDef{
		{Name: "kind", Type: NonNullOf(typeKind), Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			switch src[typeOf](p).t.(type) {
			case *Scalar:
				return "SCALAR", nil
			case *Object:
				return "OBJECT", nil
			case *Enum:
				return "ENUM", nil
			case *InputObject:
				return "INPUT_OBJECT", nil
			case *List:
				return "LIST", nil
			default:
				return "NON_NULL", nil
			}
		}},
		{Name: "name", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			if nt, ok := src[typeOf](p).t.(NamedType); ok {
				return nt.TypeName(), nil
			}
			return nil, nil
		}},
		{Name: "description", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) { return desc(p), nil }},
		{Name: "specifiedByURL", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			if s, ok := src[typeOf](p).t.(*Scalar); ok && s.SpecifiedBy != "" {
				return s.SpecifiedBy, nil
			}
			return nil, nil
		}},
		{Name: "fields", Type: ListOf(NonNullOf(field)), Args: deprecatedArg, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			o, ok := src[typeOf](p).t.(*Object)
			if !ok {
				return nil, nil
			}
			out := []*FieldDef{}
			for _, f := range o.Fields {
				if f.DeprecationReason == "" || includeDeprecated(p) {
					out = append(out, f)
				}
			}
			return out, nil
		}},
		{Name: "interfaces", Type: ListOf(NonNullOf(typ)), Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			if _, ok := src[typeOf](p).t.(*Object); ok {
				return []any{}, nil
			}
			return nil, nil
		}},
		{Name: "possibleTypes", Type: ListOf(NonNullOf(typ)), Resolve: func(context.Context, ResolveParams) (any, error) { return nil, nil }},
		{Name: "enumValues", Type: ListOf(NonNullOf(enumValue)), Args: deprecatedArg, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			e, ok := src[typeOf](p).t.(*Enum)
			if !ok {
				return nil, nil
			}
			out := []*EnumValueDef{}
			for _, v := range e.Values {
				if v.DeprecationReason == "" || includeDeprecated(p) {
					out = append(out, v)
				}
			}
			return out, nil
		}},
		{Name: "inputFields", Type: ListOf(NonNullOf(inputValue)), Args: deprecatedArg, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			if io, ok := src[typeOf](p).t.(*InputObject); ok {
				return io.Fields, nil
			}
			return nil, nil
		}},
		{Name: "ofType", Type: typ, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			switch t := src[typeOf](p).t.(type) {
			case *List:
				return wrap(t.Of), nil
			case *NonNull:
				return wrap(t.Of), nil
			}
			return nil, nil
		}},
	}

	optDesc := func(s string) any {
		if s == "" {
			return nil
		}
		return s
	}
	field.Fields = []*FieldDef{
		{Name: "name", Type: NonNullOf(String)},
		{Name: "description", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return optDesc(src[*FieldDef](p).Description), nil
		}},
		{Name: "args", Type: NonNullOf(ListOf(NonNullOf(inputValue))), Args: deprecatedArg, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			if a := src[*FieldDef](p).Args; a != nil {
				return a, nil
			}
			return []any{}, nil
		}},
		{Name: "type", Type: NonNullOf(typ), Resolve: func(_ context.Context, p ResolveParams) (any, error) { return wrap(src[*FieldDef](p).Type), nil }},
		{Name: "isDeprecated", Type: NonNullOf(Boolean), Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return src[*FieldDef](p).DeprecationReason != "", nil
		}},
		{Name: "deprecationReason", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return optDesc(src[*FieldDef](p).DeprecationReason), nil
		}},
	}

	inputValue.Fields = []*FieldDef{
		{Name: "name", Type: NonNullOf(String)},
		{Name: "description", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return optDesc(src[*InputValue](p).Description), nil
		}},
		{Name: "type", Type: NonNullOf(typ), Resolve: func(_ context.Context, p ResolveParams) (any, error) { return wrap(src[*InputValue](p).Type), nil }},
		{Name: "defaultValue", Type: String, Description: "A GraphQL-formatted string representing the default value for this input value.",
			Resolve: func(_ context.Context, p ResolveParams) (any, error) {
				iv := src[*InputValue](p)
				if !iv.HasDefault {
					return nil, nil
				}
				return printGoValue(iv.Type, iv.Default), nil
			}},
		{Name: "isDeprecated", Type: NonNullOf(Boolean), Resolve: func(context.Context, ResolveParams) (any, error) { return false, nil }},
		{Name: "deprecationReason", Type: String, Resolve: func(context.Context, ResolveParams) (any, error) { return nil, nil }},
	}

	enumValue.Fields = []*FieldDef{
		{Name: "name", Type: NonNullOf(String)},
		{Name: "description", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return optDesc(src[*EnumValueDef](p).Description), nil
		}},
		{Name: "isDeprecated", Type: NonNullOf(Boolean), Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return src[*EnumValueDef](p).DeprecationReason != "", nil
		}},
		{Name: "deprecationReason", Type: String, Resolve: func(_ context.Context, p ResolveParams) (any, error) {
			return optDesc(src[*EnumValueDef](p).DeprecationReason), nil
		}},
	}

	directive.Fields = []*FieldDef{
		{Name: "name", Type: NonNullOf(String)},
		{Name: "description", Type: String},
		{Name: "isRepeatable", Type: NonNullOf(Boolean), Resolve: func(context.Context, ResolveParams) (any, error) { return false, nil }},
		{Name: "locations", Type: NonNullOf(ListOf(NonNullOf(dirLoc)))},
		{Name: "args", Type: NonNullOf(ListOf(NonNullOf(inputValue))), Args: deprecatedArg},
	}

	schemaType, typeType = schema, typ
	introTypes = []NamedType{schema, typ, typeKind, field, inputValue, enumValue, directive, dirLoc}
}

func introspectionTypes() []NamedType {
	introOnce.Do(buildIntrospection)
	return introTypes
}

// introspectionRootField returns the __schema / __type meta-fields that are
// implicitly available on the query root.
func introspectionRootField(s *Schema, name string) *FieldDef {
	introOnce.Do(buildIntrospection)
	switch name {
	case "__schema":
		return &FieldDef{Name: "__schema", Type: NonNullOf(schemaType),
			Resolve: func(context.Context, ResolveParams) (any, error) { return s, nil }}
	case "__type":
		return &FieldDef{Name: "__type", Type: typeType,
			Args: []*InputValue{{Name: "name", Type: NonNullOf(String)}},
			Resolve: func(_ context.Context, p ResolveParams) (any, error) {
				if t := s.types[p.Args["name"].(string)]; t != nil {
					return wrap(t), nil
				}
				return nil, nil
			}}
	}
	return nil
}
