package graphql

import "fmt"

// Limits keep a hostile document from using unbounded memory or stack.
const (
	maxTokens       = 20000
	maxNestingDepth = 64
)

// Parse parses an executable document (operations and fragments). Type-system
// definitions (schema SDL) are rejected: the schema is built in Go.
func Parse(src string) (*Document, error) {
	p := &parser{lex: newLexer(src)}
	if err := p.advance(); err != nil {
		return nil, err
	}
	doc := &Document{}
	if p.tok.kind == tokEOF {
		return nil, p.unexpected()
	}
	for p.tok.kind != tokEOF {
		switch {
		case p.peek(tokPunct, "{"):
			op, err := p.operation()
			if err != nil {
				return nil, err
			}
			doc.Operations = append(doc.Operations, op)
		case p.tok.kind == tokName && (p.tok.value == "query" || p.tok.value == "mutation" || p.tok.value == "subscription"):
			op, err := p.operation()
			if err != nil {
				return nil, err
			}
			doc.Operations = append(doc.Operations, op)
		case p.peek(tokName, "fragment"):
			f, err := p.fragmentDef()
			if err != nil {
				return nil, err
			}
			doc.Fragments = append(doc.Fragments, f)
		case p.tok.kind == tokName:
			return nil, p.lex.errorf(p.tok.loc, "Unexpected Name %q: the document may only contain operations and fragments.", p.tok.value)
		default:
			return nil, p.unexpected()
		}
	}
	return doc, nil
}

type parser struct {
	lex    *lexer
	tok    token
	tokens int
	depth  int
}

func (p *parser) advance() error {
	p.tokens++
	if p.tokens > maxTokens {
		return p.lex.errorf(p.tok.loc, "Document contains more than %d tokens.", maxTokens)
	}
	t, err := p.lex.next()
	if err != nil {
		return err
	}
	p.tok = t
	return nil
}

func (p *parser) peek(kind tokenKind, value string) bool {
	return p.tok.kind == kind && p.tok.value == value
}

func (p *parser) unexpected() error {
	return p.lex.errorf(p.tok.loc, "Unexpected %s.", p.tok.describe())
}

func (p *parser) expect(kind tokenKind, value string) (token, error) {
	t := p.tok
	if t.kind != kind || (value != "" && t.value != value) {
		want := kind.String()
		if value != "" {
			want = fmt.Sprintf("%q", value)
		}
		return t, p.lex.errorf(t.loc, "Expected %s, found %s.", want, t.describe())
	}
	return t, p.advance()
}

// skip consumes the punctuator if present.
func (p *parser) skip(value string) (bool, error) {
	if p.peek(tokPunct, value) {
		return true, p.advance()
	}
	return false, nil
}

func (p *parser) name() (string, Location, error) {
	t, err := p.expect(tokName, "")
	return t.value, t.loc, err
}

func (p *parser) enter() error {
	p.depth++
	if p.depth > maxNestingDepth {
		return p.lex.errorf(p.tok.loc, "Document is nested more than %d levels deep.", maxNestingDepth)
	}
	return nil
}

func (p *parser) leave() { p.depth-- }

func (p *parser) operation() (*Operation, error) {
	op := &Operation{Kind: "query", Loc: p.tok.loc}
	if p.peek(tokPunct, "{") { // query shorthand
		sel, err := p.selectionSet()
		op.Selections = sel
		return op, err
	}
	op.Kind = p.tok.value
	if err := p.advance(); err != nil {
		return nil, err
	}
	if p.tok.kind == tokName {
		op.Name = p.tok.value
		if err := p.advance(); err != nil {
			return nil, err
		}
	}
	var err error
	if p.peek(tokPunct, "(") {
		if op.Vars, err = p.varDefs(); err != nil {
			return nil, err
		}
	}
	if op.Directives, err = p.directives(false); err != nil {
		return nil, err
	}
	op.Selections, err = p.selectionSet()
	return op, err
}

func (p *parser) varDefs() ([]*VarDef, error) {
	if _, err := p.expect(tokPunct, "("); err != nil {
		return nil, err
	}
	var defs []*VarDef
	for {
		d := &VarDef{Loc: p.tok.loc}
		if _, err := p.expect(tokPunct, "$"); err != nil {
			return nil, err
		}
		var err error
		if d.Name, _, err = p.name(); err != nil {
			return nil, err
		}
		if _, err := p.expect(tokPunct, ":"); err != nil {
			return nil, err
		}
		if d.Type, err = p.typeRef(); err != nil {
			return nil, err
		}
		if ok, err := p.skip("="); err != nil {
			return nil, err
		} else if ok {
			if d.Default, err = p.value(true); err != nil {
				return nil, err
			}
		}
		if _, err := p.directives(true); err != nil { // variable directives: parsed, ignored
			return nil, err
		}
		defs = append(defs, d)
		if ok, err := p.skip(")"); err != nil || ok {
			return defs, err
		}
	}
}

func (p *parser) typeRef() (*TypeRef, error) {
	if err := p.enter(); err != nil {
		return nil, err
	}
	defer p.leave()
	t := &TypeRef{Loc: p.tok.loc}
	if ok, err := p.skip("["); err != nil {
		return nil, err
	} else if ok {
		if t.Elem, err = p.typeRef(); err != nil {
			return nil, err
		}
		if _, err := p.expect(tokPunct, "]"); err != nil {
			return nil, err
		}
	} else {
		var err error
		if t.Name, _, err = p.name(); err != nil {
			return nil, err
		}
	}
	nn, err := p.skip("!")
	t.NonNull = nn
	return t, err
}

func (p *parser) directives(isConst bool) ([]*Directive, error) {
	var ds []*Directive
	for p.peek(tokPunct, "@") {
		d := &Directive{Loc: p.tok.loc}
		if err := p.advance(); err != nil {
			return nil, err
		}
		var err error
		if d.Name, _, err = p.name(); err != nil {
			return nil, err
		}
		if d.Args, err = p.arguments(isConst); err != nil {
			return nil, err
		}
		ds = append(ds, d)
	}
	return ds, nil
}

func (p *parser) arguments(isConst bool) ([]*Argument, error) {
	if ok, err := p.skip("("); err != nil || !ok {
		return nil, err
	}
	var args []*Argument
	for {
		a := &Argument{Loc: p.tok.loc}
		var err error
		if a.Name, _, err = p.name(); err != nil {
			return nil, err
		}
		if _, err := p.expect(tokPunct, ":"); err != nil {
			return nil, err
		}
		if a.Value, err = p.value(isConst); err != nil {
			return nil, err
		}
		args = append(args, a)
		if ok, err := p.skip(")"); err != nil || ok {
			return args, err
		}
	}
}

func (p *parser) selectionSet() ([]Selection, error) {
	if err := p.enter(); err != nil {
		return nil, err
	}
	defer p.leave()
	if _, err := p.expect(tokPunct, "{"); err != nil {
		return nil, err
	}
	var sels []Selection
	for {
		s, err := p.selection()
		if err != nil {
			return nil, err
		}
		sels = append(sels, s)
		if ok, err := p.skip("}"); err != nil || ok {
			return sels, err
		}
	}
}

func (p *parser) selection() (Selection, error) {
	if p.peek(tokPunct, "...") {
		loc := p.tok.loc
		if err := p.advance(); err != nil {
			return nil, err
		}
		if p.tok.kind == tokName && p.tok.value != "on" {
			fs := &FragmentSpread{Name: p.tok.value, Loc: loc}
			if err := p.advance(); err != nil {
				return nil, err
			}
			var err error
			fs.Directives, err = p.directives(false)
			return fs, err
		}
		in := &InlineFragment{Loc: loc}
		if p.peek(tokName, "on") {
			if err := p.advance(); err != nil {
				return nil, err
			}
			var err error
			if in.TypeCondition, _, err = p.name(); err != nil {
				return nil, err
			}
		}
		var err error
		if in.Directives, err = p.directives(false); err != nil {
			return nil, err
		}
		in.Selections, err = p.selectionSet()
		return in, err
	}
	f := &Field{Loc: p.tok.loc}
	var err error
	if f.Name, _, err = p.name(); err != nil {
		return nil, err
	}
	if ok, err := p.skip(":"); err != nil {
		return nil, err
	} else if ok {
		f.Alias = f.Name
		if f.Name, _, err = p.name(); err != nil {
			return nil, err
		}
	}
	if f.Args, err = p.arguments(false); err != nil {
		return nil, err
	}
	if f.Directives, err = p.directives(false); err != nil {
		return nil, err
	}
	if p.peek(tokPunct, "{") {
		f.Selections, err = p.selectionSet()
	}
	return f, err
}

func (p *parser) fragmentDef() (*FragmentDef, error) {
	f := &FragmentDef{Loc: p.tok.loc}
	if err := p.advance(); err != nil { // "fragment"
		return nil, err
	}
	var err error
	if f.Name, _, err = p.name(); err != nil {
		return nil, err
	}
	if f.Name == "on" {
		return nil, p.lex.errorf(f.Loc, "A fragment cannot be named \"on\".")
	}
	if _, err := p.expect(tokName, "on"); err != nil {
		return nil, err
	}
	if f.TypeCondition, _, err = p.name(); err != nil {
		return nil, err
	}
	if f.Directives, err = p.directives(false); err != nil {
		return nil, err
	}
	f.Selections, err = p.selectionSet()
	return f, err
}

// value parses a literal. In const contexts (variable defaults) "$x" is not allowed.
func (p *parser) value(isConst bool) (*Value, error) {
	if err := p.enter(); err != nil {
		return nil, err
	}
	defer p.leave()
	t := p.tok
	v := &Value{Loc: t.loc, Raw: t.value}
	switch t.kind {
	case tokInt:
		v.Kind = IntValue
	case tokFloat:
		v.Kind = FloatValue
	case tokString:
		v.Kind = StringValue
	case tokName:
		switch t.value {
		case "true", "false":
			v.Kind = BooleanValue
		case "null":
			v.Kind = NullValue
		default:
			v.Kind = EnumValue
		}
	case tokPunct:
		switch t.value {
		case "$":
			if isConst {
				return nil, p.lex.errorf(t.loc, "Unexpected variable in a constant value.")
			}
			if err := p.advance(); err != nil {
				return nil, err
			}
			name, _, err := p.name()
			return &Value{Kind: VariableValue, Raw: name, Loc: t.loc}, err
		case "[":
			v.Kind, v.Raw = ListValue, ""
			if err := p.advance(); err != nil {
				return nil, err
			}
			for {
				if ok, err := p.skip("]"); err != nil || ok {
					return v, err
				}
				item, err := p.value(isConst)
				if err != nil {
					return nil, err
				}
				v.List = append(v.List, item)
			}
		case "{":
			v.Kind, v.Raw = ObjectValue, ""
			if err := p.advance(); err != nil {
				return nil, err
			}
			for {
				if ok, err := p.skip("}"); err != nil || ok {
					return v, err
				}
				of := &ObjectField{Loc: p.tok.loc}
				var err error
				if of.Name, _, err = p.name(); err != nil {
					return nil, err
				}
				if _, err := p.expect(tokPunct, ":"); err != nil {
					return nil, err
				}
				if of.Value, err = p.value(isConst); err != nil {
					return nil, err
				}
				v.Fields = append(v.Fields, of)
			}
		default:
			return nil, p.unexpected()
		}
	default:
		return nil, p.unexpected()
	}
	return v, p.advance()
}
