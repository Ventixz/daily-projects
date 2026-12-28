// Package ot is operational transformation for text with formatting.
//
// An Op is a list of components that walks over a document from start to end:
// keep n characters (perhaps changing their formatting), insert text, delete n
// characters. A document is the special case of an Op that only inserts, so
// applying an edit to a document is the same function as joining two edits.
//
// Every length is in Unicode code points. web/ot.js is the same algorithm in
// JavaScript, and TestJavaScriptAgrees holds the two together.
package ot

import (
	"encoding/json"
	"errors"
	"fmt"
)

// Attrs is formatting. In each field 0 means "says nothing", -1 means "remove"
// (only valid on a retain), and a positive number is the value.
type Attrs struct {
	B int8 `json:"b,omitempty"` // bold
	I int8 `json:"i,omitempty"` // italic
	U int8 `json:"u,omitempty"` // underline
	H int8 `json:"h,omitempty"` // heading level 1–3; lives on the line's '\n'
}

func (a Attrs) fields() [4]int8 { return [4]int8{a.B, a.I, a.U, a.H} }
func attrsOf(f [4]int8) Attrs   { return Attrs{f[0], f[1], f[2], f[3]} }
func (a Attrs) zip(b Attrs, f func(x, y int8) int8) Attrs {
	x, y := a.fields(), b.fields()
	for i := range x {
		x[i] = f(x[i], y[i])
	}
	return attrsOf(x)
}

// then is a followed by b: b wins wherever it says something.
func (a Attrs) then(b Attrs) Attrs {
	return a.zip(b, func(x, y int8) int8 {
		if y != 0 {
			return y
		}
		return x
	})
}

// without drops the fields that b also sets.
func (a Attrs) without(b Attrs) Attrs {
	return a.zip(b, func(x, y int8) int8 {
		if y != 0 {
			return 0
		}
		return x
	})
}

// settled turns "remove" into "absent", for text that is being inserted.
func (a Attrs) settled() Attrs {
	return a.zip(a, func(x, _ int8) int8 { return max(x, 0) })
}

// undoing gives the change that takes text formatted as old, after a was
// applied to it, back to old.
func (a Attrs) undoing(old Attrs) Attrs {
	return a.zip(old, func(x, was int8) int8 {
		switch {
		case x == 0 || max(x, 0) == was:
			return 0
		case was == 0:
			return -1
		}
		return was
	})
}

// Component is one step. Exactly one of Retain, Insert, Delete is set.
type Component struct {
	Retain int
	Insert []rune
	Delete int
	Attrs  Attrs

	own bool // push made Insert's array for this op, so it may grow in place
}

type wire struct {
	R int    `json:"r,omitempty"`
	I string `json:"i,omitempty"`
	D int    `json:"d,omitempty"`
	A *Attrs `json:"a,omitempty"`
}

func (c Component) MarshalJSON() ([]byte, error) {
	w := wire{R: c.Retain, I: string(c.Insert), D: c.Delete}
	if c.Attrs != (Attrs{}) {
		w.A = &c.Attrs
	}
	return json.Marshal(w)
}

func (c *Component) UnmarshalJSON(b []byte) error {
	var w wire
	if err := json.Unmarshal(b, &w); err != nil {
		return err
	}
	*c = Component{Retain: w.R, Insert: []rune(w.I), Delete: w.D}
	if w.A != nil {
		c.Attrs = *w.A
	}
	return nil
}

func (c Component) size() int { return c.Retain + c.Delete + len(c.Insert) }

// take splits off the first n characters.
func (c Component) take(n int) (head, tail Component) {
	head, tail = c, c
	switch {
	case c.Retain > 0:
		head.Retain, tail.Retain = n, c.Retain-n
	case c.Delete > 0:
		head.Delete, tail.Delete = n, c.Delete-n
	default:
		head.Insert, tail.Insert = c.Insert[:n], c.Insert[n:]
	}
	return
}

type Op []Component

// push appends c, keeping the op in its one canonical form: no empty
// components, neighbours of the same kind merged, inserts before deletes.
func (o Op) push(c Component) Op {
	if c.size() == 0 {
		return o
	}
	at := len(o)
	if len(c.Insert) > 0 && at > 0 && o[at-1].Delete > 0 {
		at-- // insert goes in front of the delete
	}
	if at > 0 {
		p := &o[at-1]
		switch {
		case c.Delete > 0 && p.Delete > 0:
			p.Delete += c.Delete
			return o
		case c.Retain > 0 && p.Retain > 0 && p.Attrs == c.Attrs:
			p.Retain += c.Retain
			return o
		case len(c.Insert) > 0 && len(p.Insert) > 0 && p.Attrs == c.Attrs:
			// p.Insert may be a window onto some other op's text, so the first
			// merge copies it. Copying every time would let one edit made of
			// 200,000 single letters keep the server busy for minutes.
			if !p.own {
				p.Insert, p.own = append([]rune(nil), p.Insert...), true
			}
			p.Insert = append(p.Insert, c.Insert...)
			return o
		}
	}
	c.own = false
	o = append(o, c)
	if at < len(o)-1 {
		o[at], o[at+1] = o[at+1], o[at]
	}
	return o
}

// New builds an op in canonical form.
func New(cs ...Component) Op {
	var o Op
	for _, c := range cs {
		o = o.push(c)
	}
	return o
}

func Retain(n int, a Attrs) Component    { return Component{Retain: n, Attrs: a} }
func Insert(s string, a Attrs) Component { return Component{Insert: []rune(s), Attrs: a} }
func Delete(n int) Component             { return Component{Delete: n} }

// Empty is the empty document: one line with nothing on it.
func Empty() Op { return New(Insert("\n", Attrs{})) }

// Before and After are the document lengths the op expects and produces.
func (o Op) Before() (n int) {
	for _, c := range o {
		n += c.Retain + c.Delete
	}
	return
}

func (o Op) After() (n int) {
	for _, c := range o {
		n += c.Retain + len(c.Insert)
	}
	return
}

// Text is the plain text of a document.
func (o Op) Text() string {
	var t []rune
	for _, c := range o {
		t = append(t, c.Insert...)
	}
	return string(t)
}

var errShape = errors.New("a component must be exactly one of retain, insert, delete")

// Validate checks an op that came from outside.
//
// The last component must be a retain. That protects the document's final
// '\n', and because Transform and Compose both preserve it, no combination of
// valid edits can remove that newline or put text after it.
func (o Op) Validate(maxLen int) error {
	if len(o) == 0 || o[len(o)-1].Retain <= 0 {
		return errors.New("an edit must end by keeping the document's last newline")
	}
	total := 0
	for _, c := range o {
		kinds := 0
		if c.Retain != 0 {
			kinds++
		}
		if c.Delete != 0 {
			kinds++
		}
		if len(c.Insert) != 0 {
			kinds++
		}
		if kinds != 1 || c.Retain < 0 || c.Delete < 0 {
			return errShape
		}
		// Checked one by one so that huge numbers can't overflow the sum.
		if c.size() > maxLen {
			return errors.New("component too long")
		}
		if total += c.size(); total > 2*maxLen {
			return errors.New("edit too long")
		}
		if c.Delete > 0 && c.Attrs != (Attrs{}) {
			return errors.New("a delete has no formatting")
		}
		for i, v := range c.Attrs.fields() {
			limit := int8(1)
			if i == 3 {
				limit = 3
			}
			if v < -1 || v > limit || (v < 0 && len(c.Insert) > 0) {
				return errors.New("bad formatting value")
			}
		}
		for _, r := range c.Insert {
			if r < ' ' && r != '\n' && r != '\t' {
				return fmt.Errorf("control character %U", r)
			}
			if r != '\n' && c.Attrs.H != 0 {
				return errors.New("a heading level belongs on a newline")
			}
		}
	}
	return nil
}

// HeadingsOnNewlines reports whether every heading level in a document sits on
// a '\n'. An edit can only be checked for this against the text it formats.
func (o Op) HeadingsOnNewlines() bool {
	for _, c := range o {
		if c.Attrs.H == 0 {
			continue
		}
		for _, r := range c.Insert {
			if r != '\n' {
				return false
			}
		}
	}
	return true
}

// cursor hands out an op's components in pieces.
type cursor struct {
	rest Op
	cur  Component
}

func (c *cursor) peek() *Component {
	if c.cur.size() == 0 && len(c.rest) > 0 {
		c.cur, c.rest = c.rest[0], c.rest[1:]
	}
	return &c.cur
}

func (c *cursor) take(n int) (head Component) {
	head, c.cur = c.peek().take(n)
	return
}

var ErrLength = errors.New("the edit does not fit the document it is for")

// Compose gives the single op that does a and then b. With a document as a,
// the result is the edited document.
func Compose(a, b Op) (Op, error) {
	if a.After() != b.Before() {
		return nil, ErrLength
	}
	var out Op
	x, y := cursor{rest: a}, cursor{rest: b}
	for {
		p, q := x.peek(), y.peek()
		switch {
		case p.Delete > 0:
			out = out.push(x.take(p.Delete))
			continue
		case len(q.Insert) > 0:
			out = out.push(y.take(len(q.Insert)))
			continue
		case p.size() == 0:
			return out, nil
		}
		n := min(p.size(), q.size())
		c, d := x.take(n), y.take(n)
		switch {
		case d.Retain > 0:
			c.Attrs = c.Attrs.then(d.Attrs)
			if len(c.Insert) > 0 {
				c.Attrs = c.Attrs.settled()
			}
			out = out.push(c)
		case c.Retain > 0:
			out = out.push(d)
		} // else: b deletes what a inserted, and nothing is left of it
	}
}

// Transform takes two edits of the same document and returns versions that can
// follow each other: first·second' and second·first' give the same document.
//
// first is the one the server put first. Its insert ends up on the left when
// both insert at one spot, and its formatting loses when both set the same
// thing, because the other one came later.
func Transform(first, second Op) (first2, second2 Op, err error) {
	if first.Before() != second.Before() {
		return nil, nil, ErrLength
	}
	x, y := cursor{rest: first}, cursor{rest: second}
	for {
		p, q := x.peek(), y.peek()
		switch {
		case len(p.Insert) > 0:
			n := len(p.Insert)
			first2 = first2.push(x.take(n))
			second2 = second2.push(Component{Retain: n})
			continue
		case len(q.Insert) > 0:
			n := len(q.Insert)
			first2 = first2.push(Component{Retain: n})
			second2 = second2.push(y.take(n))
			continue
		case p.size() == 0:
			return
		}
		n := min(p.size(), q.size())
		c, d := x.take(n), y.take(n)
		switch {
		case c.Delete > 0 && d.Delete > 0: // gone either way
		case c.Delete > 0:
			first2 = first2.push(c)
		case d.Delete > 0:
			second2 = second2.push(d)
		default:
			c.Attrs = c.Attrs.without(d.Attrs)
			first2 = first2.push(c)
			second2 = second2.push(d)
		}
	}
}

// Invert gives the op that undoes o, where doc is the document before o.
func (o Op) Invert(doc Op) (Op, error) {
	if o.Before() != doc.After() {
		return nil, ErrLength
	}
	var out Op
	d := cursor{rest: doc}
	for _, c := range o {
		if len(c.Insert) > 0 {
			out = out.push(Component{Delete: len(c.Insert)})
			continue
		}
		for left := c.size(); left > 0; {
			old := d.take(min(left, d.peek().size()))
			n := len(old.Insert)
			left -= n
			if c.Delete > 0 {
				out = out.push(old)
			} else {
				out = out.push(Component{Retain: n, Attrs: c.Attrs.undoing(old.Attrs)})
			}
		}
	}
	return out, nil
}

// Move says where a caret at pos ends up after o. Text inserted exactly at the
// caret pushes it along only if the caret belongs to whoever typed the text.
func (o Op) Move(pos int, own bool) int {
	at, out := 0, pos // at: position in the old document
	for _, c := range o {
		if at > pos {
			break
		}
		switch {
		case len(c.Insert) > 0:
			if at < pos || own {
				out += len(c.Insert)
			}
		case c.Delete > 0:
			out -= min(c.Delete, pos-at)
			at += c.Delete
		default:
			at += c.Retain
		}
	}
	return out
}
