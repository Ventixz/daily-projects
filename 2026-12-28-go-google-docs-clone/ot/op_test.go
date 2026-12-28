package ot

import (
	"bytes"
	"encoding/json"
	"math/rand/v2"
	"os/exec"
	"reflect"
	"strings"
	"testing"
	"time"
)

var alphabet = []rune("ab é😀\n\n")

func randAttrs(r *rand.Rand, newline, clear bool) (a Attrs) {
	lo := 0
	if clear {
		lo = -1
	}
	pick := func(hi int) int8 {
		if r.IntN(2) == 0 {
			return 0
		}
		return int8(lo + r.IntN(hi-lo+1))
	}
	a = Attrs{B: pick(1), I: pick(1), U: pick(1)}
	if newline {
		a.H = pick(3)
	}
	return
}

func randInsert(r *rand.Rand) (cs []Component) {
	for range 1 + r.IntN(4) {
		c := alphabet[r.IntN(len(alphabet))]
		cs = append(cs, Insert(string(c), randAttrs(r, c == '\n', false)))
	}
	return
}

func randDoc(r *rand.Rand) Op {
	var o Op
	for range r.IntN(5) {
		o = append(o, randInsert(r)...)
	}
	return New(append(o, Insert("\n", randAttrs(r, true, false)))...)
}

func randEdit(r *rand.Rand, doc Op) Op {
	var o Op
	text := []rune(doc.Text())
	for i := 0; i < len(text); {
		if r.IntN(4) == 0 {
			o = append(o, randInsert(r)...)
		}
		n := min(1+r.IntN(3), len(text)-i)
		last := i+n == len(text)
		switch r.IntN(4) {
		case 0:
			if !last {
				o = append(o, Delete(n))
				i += n
				continue
			}
		case 1:
			for _, c := range text[i : i+n] {
				o = append(o, Retain(1, randAttrs(r, c == '\n', true)))
			}
			i += n
			continue
		}
		o = append(o, Retain(n, Attrs{}))
		i += n
	}
	return New(o...)
}

func must(t *testing.T, o Op, err error) Op {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
	return o
}

func same(a, b Op) bool {
	x, _ := json.Marshal(a)
	y, _ := json.Marshal(b)
	return bytes.Equal(x, y)
}

func show(o Op) string { b, _ := json.Marshal(o); return string(b) }

const rounds = 100_000

func TestLaws(t *testing.T) {
	r := rand.New(rand.NewPCG(1, 2))
	for range rounds {
		doc := randDoc(r)
		a, b := randEdit(r, doc), randEdit(r, doc)
		docA := must2(t)(Compose(doc, a))
		docB := must2(t)(Compose(doc, b))
		a2, b2, err := Transform(a, b)
		if err != nil {
			t.Fatal(err)
		}
		// Both orders meet.
		x, y := must2(t)(Compose(docA, b2)), must2(t)(Compose(docB, a2))
		if !same(x, y) {
			t.Fatalf("diverged\ndoc %s\na %s\nb %s\nab %s\nba %s", show(doc), show(a), show(b), show(x), show(y))
		}
		// Joining edits is the same as doing them one by one.
		if both := must2(t)(Compose(a, b2)); !same(must2(t)(Compose(doc, both)), x) {
			t.Fatalf("compose\ndoc %s\na %s\nb' %s", show(doc), show(a), show(b2))
		}
		// Undo undoes.
		if back := must2(t)(Compose(docA, must2(t)(a.Invert(doc)))); !same(back, doc) {
			t.Fatalf("invert\ndoc %s\na %s\nback %s", show(doc), show(a), show(back))
		}
		// Whatever comes out is still a valid edit, in canonical form.
		for _, o := range []Op{a2, b2} {
			if err := o.Validate(1000); err != nil {
				t.Fatal(err, show(o))
			}
			if !same(o, New(o...)) {
				t.Fatal("not canonical", show(o))
			}
		}
		if !strings.HasSuffix(x.Text(), "\n") || !x.HeadingsOnNewlines() {
			t.Fatal("bad document", show(x))
		}
	}
}

func must2(t *testing.T) func(Op, error) Op {
	return func(o Op, err error) Op { t.Helper(); return must(t, o, err) }
}

// Merging text must never write into another op's array.
func TestOpsAreNeverChanged(t *testing.T) {
	r := rand.New(rand.NewPCG(3, 4))
	for range rounds / 10 {
		doc := randDoc(r)
		a := randEdit(r, doc)
		b := randEdit(r, must2(t)(Compose(doc, a)))
		before := show(doc) + show(a) + show(b)
		ab := must2(t)(Compose(a, b))
		kept := show(ab)
		must2(t)(Compose(doc, ab))
		must2(t)(ab.Invert(doc))
		Transform(ab, a)
		Transform(a, ab)
		New(append(append(Op{}, ab...), Insert("zzz", Attrs{}))...)
		if show(doc)+show(a)+show(b) != before || show(ab) != kept {
			t.Fatal("an op was modified")
		}
	}
}

func TestMeaning(t *testing.T) {
	doc := New(Insert("one two\n", Attrs{}))
	apply := func(ops ...Op) string {
		d := doc
		for _, o := range ops {
			d = must2(t)(Compose(d, o))
		}
		return show(d)
	}
	ins := func(s string) Op { return New(Retain(3, Attrs{}), Insert(s, Attrs{}), Retain(5, Attrs{})) }
	_, second, _ := Transform(ins("A"), ins("B"))
	if got := apply(ins("A"), second); got != `[{"i":"oneAB two\n"}]` {
		t.Error("the server's earlier insert goes on the left:", got)
	}
	bold := func(v int8) Op { return New(Retain(3, Attrs{B: v}), Retain(5, Attrs{})) }
	doc = New(Insert("one", Attrs{I: 1}), Insert(" two\n", Attrs{}))
	_, second, _ = Transform(bold(1), bold(-1))
	if got := apply(bold(1), second); got != `[{"i":"one","a":{"i":1}},{"i":" two\n"}]` {
		t.Error("the later formatting wins:", got)
	}
}

func TestMove(t *testing.T) {
	// abcdef → aXYdef
	op := New(Retain(1, Attrs{}), Insert("XY", Attrs{}), Delete(2), Retain(3, Attrs{}))
	for pos, want := range []int{0, 1, 3, 3, 4} {
		if got := op.Move(pos, false); got != want {
			t.Errorf("Move(%d) = %d, want %d", pos, got, want)
		}
	}
	if got := op.Move(1, true); got != 3 {
		t.Errorf("own caret: %d, want 3", got)
	}
}

func TestValidate(t *testing.T) {
	for _, bad := range []string{
		`[]`, `null`, `[{"d":1}]`, `[{"r":1},{"i":"x"}]`, `[{"r":-1}]`, `[{"d":-5},{"r":6}]`,
		`[{"r":1,"d":1}]`, `[{}, {"r":1}]`, `[{"r":101}]`,
		`[{"r":9223372036854775807},{"r":9223372036854775807},{"r":3}]`,
		`[{"i":"x","a":{"b":-1}},{"r":1}]`, `[{"i":"x","a":{"h":1}},{"r":1}]`,
		`[{"r":1,"a":{"b":2}}]`, `[{"r":1,"a":{"h":4}}]`, `[{"r":1,"a":{"u":-2}}]`,
		`[{"i":"\u0000"},{"r":1}]`, `[{"i":"\r\n"},{"r":1}]`, `[{"d":1,"a":{"b":1}},{"r":1}]`,
	} {
		var o Op
		if err := json.Unmarshal([]byte(bad), &o); err != nil {
			t.Fatal(bad, err)
		}
		if o.Validate(100) == nil {
			t.Error("accepted", bad)
		}
	}
	var o Op
	json.Unmarshal([]byte(`[{"i":"a\tb\n"},{"d":3},{"r":100,"a":{"b":-1,"h":3}}]`), &o)
	if err := o.Validate(100); err != nil {
		t.Error(err)
	}
}

func TestLengthsMustFit(t *testing.T) {
	a, b := Empty(), New(Retain(2, Attrs{}))
	if _, err := Compose(a, b); err != ErrLength {
		t.Error(err)
	}
	if _, _, err := Transform(New(Retain(1, Attrs{})), b); err != ErrLength {
		t.Error(err)
	}
	if _, err := b.Invert(a); err != ErrLength {
		t.Error(err)
	}
}

// 200,000 one-letter inserts are a valid request. Copying on each merge would
// make this take minutes.
func TestManyTinyInsertsAreFast(t *testing.T) {
	var o Op
	for range 200_000 {
		o = append(o, Insert("x", Attrs{}))
	}
	o = append(o, Retain(1, Attrs{}))
	start := time.Now()
	d := must2(t)(Compose(Empty(), o))
	if d.After() != 200_001 || len(d) != 1 {
		t.Fatal(d.After(), len(d))
	}
	if took := time.Since(start); took > 2*time.Second {
		t.Fatal("took", took)
	}
}

// The browser and the server must agree on every op, not just on the text.
func TestJavaScriptAgrees(t *testing.T) {
	node, err := exec.LookPath("node")
	if err != nil {
		t.Skip("node is not installed")
	}
	type testCase struct {
		Doc, A, B     Op
		AB, A2, B2, U Op
		Pos, Move     int
		Own           bool
	}
	r := rand.New(rand.NewPCG(5, 6))
	var in bytes.Buffer
	enc := json.NewEncoder(&in)
	const n = 20_000
	for range n {
		c := testCase{Doc: randDoc(r)}
		c.A, c.B = randEdit(r, c.Doc), randEdit(r, c.Doc)
		c.A2, c.B2, _ = Transform(c.A, c.B)
		c.AB = must2(t)(Compose(c.A, c.B2))
		c.U = must2(t)(c.A.Invert(c.Doc))
		c.Pos, c.Own = r.IntN(c.Doc.After()), r.IntN(2) == 0
		c.Move = c.A.Move(c.Pos, c.Own)
		enc.Encode(c)
	}
	cmd := exec.Command(node, "../test/agree.mjs")
	cmd.Stdin = &in
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("%v\n%s", err, out)
	}
	if got := strings.TrimSpace(string(out)); got != "20000 agree" {
		t.Fatal(got)
	}
}

func TestJSONRoundTrip(t *testing.T) {
	o := New(Insert("é😀\n", Attrs{B: 1}), Delete(2), Retain(4, Attrs{H: -1}), Retain(1, Attrs{}))
	var back Op
	json.Unmarshal([]byte(show(o)), &back)
	for i := range back {
		back[i].own = o[i].own
		if len(back[i].Insert) == 0 {
			back[i].Insert = o[i].Insert
		}
	}
	if !reflect.DeepEqual(o, back) {
		t.Fatal(show(o), show(back))
	}
}
