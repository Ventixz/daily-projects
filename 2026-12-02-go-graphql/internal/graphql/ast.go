package graphql

// Document is a parsed executable GraphQL document.
type Document struct {
	Operations []*Operation
	Fragments  []*FragmentDef
	byName     map[string]*FragmentDef
}

// Fragment returns the named fragment definition (the first one, if the
// name is duplicated, which validation reports), or nil.
func (d *Document) Fragment(name string) *FragmentDef {
	if d.byName == nil {
		d.byName = make(map[string]*FragmentDef, len(d.Fragments))
		for _, f := range d.Fragments {
			if _, dup := d.byName[f.Name]; !dup {
				d.byName[f.Name] = f
			}
		}
	}
	return d.byName[name]
}

// Operation is a query or mutation definition.
type Operation struct {
	Kind       string // "query", "mutation" or "subscription"
	Name       string
	Vars       []*VarDef
	Directives []*Directive
	Selections []Selection
	Loc        Location
}

// VarDef is "$name: Type = default".
type VarDef struct {
	Name    string
	Type    *TypeRef
	Default *Value
	Loc     Location
}

// TypeRef is a type as written in a query: Name, [Elem] or T!.
type TypeRef struct {
	Name    string   // set for named types
	Elem    *TypeRef // set for list types
	NonNull bool
	Loc     Location
}

func (t *TypeRef) String() string {
	s := t.Name
	if t.Elem != nil {
		s = "[" + t.Elem.String() + "]"
	}
	if t.NonNull {
		s += "!"
	}
	return s
}

// Selection is *Field, *FragmentSpread or *InlineFragment.
type Selection interface{ selection() }

type Field struct {
	Alias      string
	Name       string
	Args       []*Argument
	Directives []*Directive
	Selections []Selection
	Loc        Location
}

// ResponseKey is the alias if present, otherwise the field name.
func (f *Field) ResponseKey() string {
	if f.Alias != "" {
		return f.Alias
	}
	return f.Name
}

type FragmentSpread struct {
	Name       string
	Directives []*Directive
	Loc        Location
}

type InlineFragment struct {
	TypeCondition string // may be empty
	Directives    []*Directive
	Selections    []Selection
	Loc           Location
}

type FragmentDef struct {
	Name          string
	TypeCondition string
	Directives    []*Directive
	Selections    []Selection
	Loc           Location
}

func (*Field) selection()          {}
func (*FragmentSpread) selection() {}
func (*InlineFragment) selection() {}

type Argument struct {
	Name  string
	Value *Value
	Loc   Location
}

type Directive struct {
	Name string
	Args []*Argument
	Loc  Location
}

// ValueKind says which literal a Value is.
type ValueKind int

const (
	VariableValue ValueKind = iota
	IntValue
	FloatValue
	StringValue
	BooleanValue
	NullValue
	EnumValue
	ListValue
	ObjectValue
)

// Value is a literal in a query. Raw holds the variable name, number text,
// decoded string, "true"/"false" or enum name; List and Fields hold the parts
// of composite literals.
type Value struct {
	Kind   ValueKind
	Raw    string
	List   []*Value
	Fields []*ObjectField
	Loc    Location
}

type ObjectField struct {
	Name  string
	Value *Value
	Loc   Location
}

func findArg(args []*Argument, name string) *Argument {
	for _, a := range args {
		if a.Name == name {
			return a
		}
	}
	return nil
}
