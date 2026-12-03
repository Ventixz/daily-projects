package graphql

import (
	"fmt"
	"sort"
	"strings"
)

// Validate runs the validation rules against a parsed document. Rules
// covered (spec section 5): operation name uniqueness and lone anonymous
// operation; fields on correct type; leaf field selections; known, unique and
// required arguments; values of correct type; known, used, acyclic and
// applicable fragments; known directives in valid locations; unique, defined,
// used and correctly typed variables, including the "variable usage allowed"
// rule; and field merging for same-named response keys. MaxDepth and
// MaxFields on the schema add size limits on top.
func (s *Schema) Validate(doc *Document) Errors {
	v := &validator{schema: s, doc: doc, usages: map[any][]varUsage{}, spreads: map[any][]*FragmentSpread{}}
	v.documentRules()
	for _, f := range doc.Fragments {
		t, ok := s.types[f.TypeCondition].(*Object)
		if !ok {
			if s.types[f.TypeCondition] == nil {
				v.errorf(f.Loc, "Unknown type \"%s\".", f.TypeCondition)
			} else {
				v.errorf(f.Loc, "Fragment \"%s\" cannot condition on non composite type \"%s\".", f.Name, f.TypeCondition)
			}
			continue
		}
		v.owner = f
		v.directives(f.Directives, "FRAGMENT_DEFINITION")
		v.selections(t, f.Selections)
	}
	for _, op := range doc.Operations {
		v.owner = op
		var root *Object
		switch op.Kind {
		case "query":
			root = s.Query
		case "mutation":
			root = s.Mutation
		}
		if root == nil {
			v.errorf(op.Loc, "Schema does not define the %s root type.", op.Kind)
			continue
		}
		v.directives(op.Directives, strings.ToUpper(op.Kind))
		v.variableDefinitions(op)
		v.selections(root, op.Selections)
	}
	v.fragmentRules()
	for _, op := range doc.Operations {
		v.variableRules(op)
		if s.MaxDepth > 0 || s.MaxFields > 0 {
			sz := v.size(op.Selections, map[string]*size{}, map[string]bool{})
			if s.MaxDepth > 0 && sz.depth > s.MaxDepth {
				v.errorf(op.Loc, "Query is nested too deeply: depth %d exceeds the maximum of %d.", sz.depth, s.MaxDepth)
			}
			if s.MaxFields > 0 && sz.fields > s.MaxFields {
				v.errorf(op.Loc, "Query is too large: it selects %d fields once fragments are expanded, more than the maximum of %d.", sz.fields, s.MaxFields)
			}
		}
	}
	return dedupe(v.errs)
}

// dedupe drops repeated errors: a problem inside a fragment is found both
// when the fragment is checked and when an operation spreads it.
func dedupe(errs Errors) Errors {
	seen := map[string]bool{}
	var out Errors
	for _, e := range errs {
		k := fmt.Sprint(e.Message, e.Locations)
		if !seen[k] {
			seen[k] = true
			out = append(out, e)
		}
	}
	return out
}

type varUsage struct {
	name       string
	typ        Type
	hasDefault bool // the location (argument or input field) has a default
	loc        Location
}

type validator struct {
	schema  *Schema
	doc     *Document
	errs    Errors
	owner   any // *Operation or *FragmentDef currently being walked
	usages  map[any][]varUsage
	spreads map[any][]*FragmentSpread
}

func (v *validator) errorf(loc Location, format string, args ...any) {
	v.errs = append(v.errs, errAt(loc, fmt.Sprintf(format, args...)))
}

func (v *validator) documentRules() {
	if len(v.doc.Operations) == 0 {
		v.errs = append(v.errs, &Error{Message: "Document does not contain any operations."})
	}
	names := map[string]bool{}
	for _, op := range v.doc.Operations {
		if op.Name == "" && len(v.doc.Operations) > 1 {
			v.errorf(op.Loc, "This anonymous operation must be the only defined operation.")
		}
		if op.Name != "" {
			if names[op.Name] {
				v.errorf(op.Loc, "There can be only one operation named \"%s\".", op.Name)
			}
			names[op.Name] = true
		}
	}
	frags := map[string]bool{}
	for _, f := range v.doc.Fragments {
		if frags[f.Name] {
			v.errorf(f.Loc, "There can be only one fragment named \"%s\".", f.Name)
		}
		frags[f.Name] = true
	}
}

func (v *validator) selections(parent *Object, sels []Selection) {
	for _, sel := range sels {
		switch sel := sel.(type) {
		case *Field:
			v.field(parent, sel)
		case *InlineFragment:
			v.directives(sel.Directives, "INLINE_FRAGMENT")
			t := parent
			if sel.TypeCondition != "" {
				nt := v.schema.types[sel.TypeCondition]
				obj, ok := nt.(*Object)
				switch {
				case nt == nil:
					v.errorf(sel.Loc, "Unknown type \"%s\".", sel.TypeCondition)
					continue
				case !ok:
					v.errorf(sel.Loc, "Fragment cannot condition on non composite type \"%s\".", sel.TypeCondition)
					continue
				case obj != parent:
					v.errorf(sel.Loc, "Fragment cannot be spread here as objects of type \"%s\" can never be of type \"%s\".", parent.Name, obj.Name)
					continue
				}
				t = obj
			}
			v.selections(t, sel.Selections)
		case *FragmentSpread:
			v.directives(sel.Directives, "FRAGMENT_SPREAD")
			v.spreads[v.owner] = append(v.spreads[v.owner], sel)
			f := v.doc.Fragment(sel.Name)
			if f == nil {
				v.errorf(sel.Loc, "Unknown fragment \"%s\".", sel.Name)
				continue
			}
			if obj, ok := v.schema.types[f.TypeCondition].(*Object); ok && obj != parent {
				v.errorf(sel.Loc, "Fragment \"%s\" cannot be spread here as objects of type \"%s\" can never be of type \"%s\".", sel.Name, parent.Name, obj.Name)
			}
		}
	}
	v.conflicts(parent, sels)
}

func (v *validator) fieldDef(parent *Object, name string) *FieldDef {
	if d := parent.Field(name); d != nil {
		return d
	}
	if parent == v.schema.Query {
		return introspectionRootField(v.schema, name)
	}
	return nil
}

func (v *validator) field(parent *Object, f *Field) {
	v.directives(f.Directives, "FIELD")
	if f.Name == "__typename" {
		for _, a := range f.Args {
			v.errorf(a.Loc, "Unknown argument \"%s\" on field \"%s.__typename\".", a.Name, parent.Name)
		}
		if len(f.Selections) > 0 {
			v.errorf(f.Loc, "Field \"__typename\" must not have a selection since type \"String!\" has no subfields.")
		}
		return
	}
	def := v.fieldDef(parent, f.Name)
	if def == nil {
		msg := fmt.Sprintf("Cannot query field \"%s\" on type \"%s\".", f.Name, parent.Name)
		names := make([]string, len(parent.Fields))
		for i, fd := range parent.Fields {
			names[i] = fd.Name
		}
		if s := suggest(f.Name, names); s != "" {
			msg += " Did you mean \"" + s + "\"?"
		}
		v.errorf(f.Loc, "%s", msg)
		return
	}
	v.arguments(f.Args, def.Args, f.Loc, fmt.Sprintf("field \"%s.%s\"", parent.Name, f.Name))
	t := named(def.Type)
	if obj, ok := t.(*Object); ok {
		if len(f.Selections) == 0 {
			v.errorf(f.Loc, "Field \"%s\" of type \"%s\" must have a selection of subfields. Did you mean \"%s { ... }\"?", f.Name, def.Type, f.Name)
			return
		}
		v.selections(obj, f.Selections)
	} else if len(f.Selections) > 0 {
		v.errorf(f.Loc, "Field \"%s\" must not have a selection since type \"%s\" has no subfields.", f.Name, def.Type)
	}
}

func (v *validator) arguments(args []*Argument, defs []*InputValue, loc Location, owner string) {
	seen := map[string]bool{}
	for _, a := range args {
		if seen[a.Name] {
			v.errorf(a.Loc, "There can be only one argument named \"%s\".", a.Name)
			continue
		}
		seen[a.Name] = true
		var def *InputValue
		for _, d := range defs {
			if d.Name == a.Name {
				def = d
			}
		}
		if def == nil {
			v.errorf(a.Loc, "Unknown argument \"%s\" on %s.", a.Name, owner)
			continue
		}
		v.literal(def.Type, a.Value, def.HasDefault)
	}
	for _, d := range defs {
		if _, nn := d.Type.(*NonNull); nn && !d.HasDefault && !seen[d.Name] {
			v.errorf(loc, "Argument \"%s\" of type \"%s\" is required, but it was not provided.", d.Name, d.Type)
		}
	}
}

// literal checks a literal against its expected type (ValuesOfCorrectType)
// and records variable usages with the type expected where they appear.
func (v *validator) literal(t Type, val *Value, hasDefault bool) {
	if val.Kind == VariableValue {
		v.usages[v.owner] = append(v.usages[v.owner], varUsage{name: val.Raw, typ: t, hasDefault: hasDefault, loc: val.Loc})
		return
	}
	if nn, ok := t.(*NonNull); ok {
		if val.Kind == NullValue {
			v.errorf(val.Loc, "Expected value of type \"%s\", found null.", t)
			return
		}
		t = nn.Of
	}
	if val.Kind == NullValue {
		return
	}
	switch t := t.(type) {
	case *List:
		if val.Kind == ListValue {
			for _, item := range val.List {
				v.literal(t.Of, item, false)
			}
		} else {
			v.literal(t.Of, val, false)
		}
	case *InputObject:
		if val.Kind != ObjectValue {
			v.errorf(val.Loc, "Expected value of type \"%s\", found %s.", t, printValue(val))
			return
		}
		seen := map[string]bool{}
		for _, of := range val.Fields {
			fd := t.field(of.Name)
			switch {
			case seen[of.Name]:
				v.errorf(of.Loc, "There can be only one input field named \"%s\".", of.Name)
			case fd == nil:
				v.errorf(of.Loc, "Field \"%s\" is not defined by type \"%s\".", of.Name, t)
			default:
				v.literal(fd.Type, of.Value, fd.HasDefault)
			}
			seen[of.Name] = true
		}
		for _, fd := range t.Fields {
			if _, nn := fd.Type.(*NonNull); nn && !fd.HasDefault && !seen[fd.Name] {
				v.errorf(val.Loc, "Field \"%s.%s\" of required type \"%s\" was not provided.", t, fd.Name, fd.Type)
			}
		}
	case *Enum, *Scalar:
		if _, err := coerceLiteral(t, val, nil); err != nil {
			v.errorf(val.Loc, "%s", err.Error())
		}
	}
}

var directiveLocations = map[string]bool{"FIELD": true, "FRAGMENT_SPREAD": true, "INLINE_FRAGMENT": true}

func (v *validator) directives(ds []*Directive, location string) {
	seen := map[string]bool{}
	for _, d := range ds {
		if d.Name != "skip" && d.Name != "include" {
			v.errorf(d.Loc, "Unknown directive \"@%s\".", d.Name)
			continue
		}
		if !directiveLocations[location] {
			v.errorf(d.Loc, "Directive \"@%s\" may not be used on %s.", d.Name, location)
			continue
		}
		if seen[d.Name] {
			v.errorf(d.Loc, "The directive \"@%s\" can only be used once at this location.", d.Name)
		}
		seen[d.Name] = true
		v.arguments(d.Args, []*InputValue{{Name: "if", Type: NonNullOf(Boolean)}}, d.Loc, "directive \"@"+d.Name+"\"")
	}
}

func (v *validator) variableDefinitions(op *Operation) {
	seen := map[string]bool{}
	for _, d := range op.Vars {
		if seen[d.Name] {
			v.errorf(d.Loc, "There can be only one variable named \"$%s\".", d.Name)
		}
		seen[d.Name] = true
		t := v.schema.typeFromRef(d.Type)
		if t == nil {
			v.errorf(d.Type.Loc, "Unknown type \"%s\".", baseName(d.Type))
			continue
		}
		if !isInputType(t) {
			v.errorf(d.Type.Loc, "Variable \"$%s\" cannot be non-input type \"%s\".", d.Name, d.Type)
			continue
		}
		if d.Default != nil {
			v.literal(t, d.Default, false)
		}
	}
}

func baseName(r *TypeRef) string {
	for r.Elem != nil {
		r = r.Elem
	}
	return r.Name
}

// fragmentRules: NoUnusedFragments and NoFragmentCycles.
func (v *validator) fragmentRules() {
	used := map[string]bool{}
	for _, op := range v.doc.Operations {
		v.reachable(op, used)
	}
	for _, f := range v.doc.Fragments {
		if !used[f.Name] {
			v.errorf(f.Loc, "Fragment \"%s\" is never used.", f.Name)
		}
	}
	state := map[string]int{} // 0 unvisited, 1 on stack, 2 done
	var visit func(f *FragmentDef, stack []string)
	visit = func(f *FragmentDef, stack []string) {
		state[f.Name] = 1
		for _, sp := range v.spreads[f] {
			next := v.doc.Fragment(sp.Name)
			if next == nil {
				continue
			}
			switch state[next.Name] {
			case 1:
				cycle := append(append([]string{}, stack...), next.Name)
				i := indexOf(cycle, next.Name)
				via := ""
				if len(cycle[i+1:len(cycle)-1]) > 0 {
					via = " via " + strings.Join(quoteAll(cycle[i+1:len(cycle)-1]), ", ")
				}
				v.errorf(sp.Loc, "Cannot spread fragment \"%s\" within itself%s.", next.Name, via)
			case 0:
				visit(next, append(stack, next.Name))
			}
		}
		state[f.Name] = 2
	}
	for _, f := range v.doc.Fragments {
		if state[f.Name] == 0 {
			visit(f, []string{f.Name})
		}
	}
}

func indexOf(xs []string, s string) int {
	for i, x := range xs {
		if x == s {
			return i
		}
	}
	return -1
}

func quoteAll(xs []string) []string {
	out := make([]string, len(xs))
	for i, x := range xs {
		out[i] = `"` + x + `"`
	}
	return out
}

// reachable marks every fragment transitively spread from owner.
func (v *validator) reachable(owner any, seen map[string]bool) {
	for _, sp := range v.spreads[owner] {
		if seen[sp.Name] {
			continue
		}
		seen[sp.Name] = true
		if f := v.doc.Fragment(sp.Name); f != nil {
			v.reachable(f, seen)
		}
	}
}

// variableRules: NoUndefinedVariables, NoUnusedVariables and
// VariablesInAllowedPosition, across the fragments an operation uses.
func (v *validator) variableRules(op *Operation) {
	usages := append([]varUsage{}, v.usages[op]...)
	frags := map[string]bool{}
	v.reachable(op, frags)
	names := make([]string, 0, len(frags))
	for n := range frags {
		names = append(names, n)
	}
	sort.Strings(names)
	for _, n := range names {
		if f := v.doc.Fragment(n); f != nil {
			usages = append(usages, v.usages[f]...)
		}
	}
	defs := map[string]*VarDef{}
	for _, d := range op.Vars {
		defs[d.Name] = d
	}
	used := map[string]bool{}
	for _, u := range usages {
		used[u.name] = true
		d := defs[u.name]
		if d == nil {
			if op.Name != "" {
				v.errorf(u.loc, "Variable \"$%s\" is not defined by operation \"%s\".", u.name, op.Name)
			} else {
				v.errorf(u.loc, "Variable \"$%s\" is not defined.", u.name)
			}
			continue
		}
		vt := v.schema.typeFromRef(d.Type)
		if vt == nil || !isInputType(vt) {
			continue
		}
		if !usageAllowed(vt, d.Default, u.typ, u.hasDefault) {
			v.errorf(u.loc, "Variable \"$%s\" of type \"%s\" used in position expecting type \"%s\".", u.name, vt, u.typ)
		}
	}
	for _, d := range op.Vars {
		if !used[d.Name] {
			if op.Name != "" {
				v.errorf(d.Loc, "Variable \"$%s\" is never used in operation \"%s\".", d.Name, op.Name)
			} else {
				v.errorf(d.Loc, "Variable \"$%s\" is never used.", d.Name)
			}
		}
	}
}

// usageAllowed is IsVariableUsageAllowed: a nullable variable may flow into a
// non-null position only if the variable or the position has a default.
func usageAllowed(varType Type, varDefault *Value, locType Type, locHasDefault bool) bool {
	if nn, ok := locType.(*NonNull); ok {
		if _, varNN := varType.(*NonNull); !varNN {
			hasNonNullDefault := varDefault != nil && varDefault.Kind != NullValue
			if !hasNonNullDefault && !locHasDefault {
				return false
			}
			return typesCompatible(varType, nn.Of)
		}
	}
	return typesCompatible(varType, locType)
}

func typesCompatible(varType, locType Type) bool {
	if lnn, ok := locType.(*NonNull); ok {
		vnn, ok := varType.(*NonNull)
		if !ok {
			return false
		}
		return typesCompatible(vnn.Of, lnn.Of)
	}
	if vnn, ok := varType.(*NonNull); ok {
		return typesCompatible(vnn.Of, locType)
	}
	if ll, ok := locType.(*List); ok {
		vl, ok := varType.(*List)
		return ok && typesCompatible(vl.Of, ll.Of)
	}
	if _, ok := varType.(*List); ok {
		return false
	}
	return named(varType) == named(locType)
}

// conflicts is a simplified OverlappingFieldsCanBeMerged: two fields with the
// same response key in one selection set (fragments expanded) must select
// the same field with the same arguments, and their sub-selections must
// merge too.
func (v *validator) conflicts(parent *Object, sels []Selection) {
	groups := map[string][]*Field{}
	var order []string
	var collect func(sels []Selection, seen map[string]bool)
	collect = func(sels []Selection, seen map[string]bool) {
		for _, sel := range sels {
			switch sel := sel.(type) {
			case *Field:
				k := sel.ResponseKey()
				if _, ok := groups[k]; !ok {
					order = append(order, k)
				}
				groups[k] = append(groups[k], sel)
			case *InlineFragment:
				if sel.TypeCondition == "" || sel.TypeCondition == parent.Name {
					collect(sel.Selections, seen)
				}
			case *FragmentSpread:
				f := v.doc.Fragment(sel.Name)
				if f != nil && !seen[f.Name] && f.TypeCondition == parent.Name {
					seen[f.Name] = true
					collect(f.Selections, seen)
				}
			}
		}
	}
	collect(sels, map[string]bool{})
	for _, k := range order {
		fs := groups[k]
		if len(fs) < 2 {
			continue
		}
		first := fs[0]
		ok := true
		for _, f := range fs[1:] {
			if f.Name != first.Name {
				v.errorf(f.Loc, "Fields \"%s\" conflict because \"%s\" and \"%s\" are different fields. Use different aliases on the fields to fetch both if this was intentional.", k, first.Name, f.Name)
				ok = false
				break
			}
			if argsKey(f.Args) != argsKey(first.Args) {
				v.errorf(f.Loc, "Fields \"%s\" conflict because they have differing arguments. Use different aliases on the fields to fetch both if this was intentional.", k)
				ok = false
				break
			}
		}
		if !ok {
			continue
		}
		def := v.fieldDef(parent, first.Name)
		if def == nil {
			continue
		}
		if obj, isObj := named(def.Type).(*Object); isObj {
			var merged []Selection
			for _, f := range fs {
				merged = append(merged, f.Selections...)
			}
			v.conflicts(obj, merged)
		}
	}
}

func argsKey(args []*Argument) string {
	parts := make([]string, len(args))
	for i, a := range args {
		parts[i] = a.Name + ":" + printValue(a.Value)
	}
	sort.Strings(parts)
	return strings.Join(parts, ",")
}

// size measures a selection set with fragments expanded: the deepest field
// nesting and the total number of fields. Each fragment is measured once and
// memoized, so a "fragment bomb" (each fragment spreading the next one twice)
// is measured in linear time even though it expands exponentially. Counts
// saturate instead of overflowing.
type size struct{ depth, fields int }

const sizeCap = 1 << 40

func (v *validator) size(sels []Selection, memo map[string]*size, stack map[string]bool) size {
	var out size
	for _, sel := range sels {
		var s size
		switch sel := sel.(type) {
		case *Field:
			sub := v.size(sel.Selections, memo, stack)
			s = size{depth: sub.depth + 1, fields: min(sub.fields+1, sizeCap)}
		case *InlineFragment:
			s = v.size(sel.Selections, memo, stack)
		case *FragmentSpread:
			f := v.doc.Fragment(sel.Name)
			if f == nil || stack[f.Name] { // unknown or cyclic: reported elsewhere
				continue
			}
			if m, ok := memo[f.Name]; ok {
				s = *m
				break
			}
			stack[f.Name] = true
			s = v.size(f.Selections, memo, stack)
			delete(stack, f.Name)
			memo[f.Name] = &s
		}
		out.depth = max(out.depth, s.depth)
		out.fields = min(out.fields+s.fields, sizeCap)
	}
	return out
}

// suggest returns the closest candidate within a small edit distance.
func suggest(input string, candidates []string) string {
	best, bestD := "", len(input)/2+1
	for _, c := range candidates {
		if d := editDistance(strings.ToLower(input), strings.ToLower(c)); d < bestD {
			best, bestD = c, d
		}
	}
	return best
}

func editDistance(a, b string) int {
	prev := make([]int, len(b)+1)
	cur := make([]int, len(b)+1)
	for j := range prev {
		prev[j] = j
	}
	for i := 1; i <= len(a); i++ {
		cur[0] = i
		for j := 1; j <= len(b); j++ {
			cost := 1
			if a[i-1] == b[j-1] {
				cost = 0
			}
			cur[j] = min(prev[j]+1, cur[j-1]+1, prev[j-1]+cost)
		}
		prev, cur = cur, prev
	}
	return prev[len(b)]
}
