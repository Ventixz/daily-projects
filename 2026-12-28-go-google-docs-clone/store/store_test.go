package store

import (
	"encoding/json"
	"errors"
	"os"
	"strings"
	"testing"

	"docs/ot"
)

func typed(before int, s string, after int) ot.Op {
	return ot.New(ot.Retain(before, ot.Attrs{}), ot.Insert(s, ot.Attrs{}), ot.Retain(after, ot.Attrs{}))
}

func setup(t *testing.T) (*Store, string, *Doc) {
	t.Helper()
	s, err := Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	id, err := s.Create()
	if err != nil {
		t.Fatal(err)
	}
	d, canEdit, err := s.Get(id)
	if err != nil || !canEdit {
		t.Fatal(canEdit, err)
	}
	return s, id, d
}

func ok(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func text(d *Doc) string { _, c := d.Snapshot(); return c.Text() }

func TestLateEditsAreWorkedIn(t *testing.T) {
	_, _, d := setup(t)
	ok(t, d.Submit("a", 1, 0, typed(0, "world", 1)))
	ok(t, d.Submit("a", 2, 1, typed(5, "!", 1)))
	ok(t, d.Submit("b", 1, 1, typed(0, "hello ", 6))) // knows nothing of "!"
	if got := text(d); got != "hello world!\n" {
		t.Fatalf("%q", got)
	}
}

func TestRepeatedEditIsAppliedOnce(t *testing.T) {
	s, id, d := setup(t)
	op := typed(0, "x", 1)
	ok(t, d.Submit("a", 1, 0, op))
	ok(t, d.Submit("a", 1, 0, op))
	if err := d.Submit("a", 3, 1, typed(0, "y", 2)); !errors.Is(err, ErrSeq) {
		t.Fatal(err)
	}
	if err := d.Submit("a", 0, 1, typed(0, "y", 2)); !errors.Is(err, ErrSeq) {
		t.Fatal(err)
	}
	// The answer may be lost because the server went down, so this has to
	// survive a restart.
	s2, err := Open(s.dir)
	ok(t, err)
	d2, _, err := s2.Get(id)
	ok(t, err)
	ok(t, d2.Submit("a", 1, 0, op))
	if text(d) != "x\n" || text(d2) != "x\n" {
		t.Fatalf("%q %q", text(d), text(d2))
	}
}

func TestBadEditsChangeNothing(t *testing.T) {
	_, _, d := setup(t)
	ok(t, d.Submit("a", 1, 0, typed(0, "abc", 1)))
	h := ot.Attrs{H: 1}
	for _, c := range []struct {
		rev  int
		op   ot.Op
		want error
	}{
		{1, typed(0, "x", 9), ErrInvalid},
		{0, typed(0, "x", 4), ErrInvalid}, // fits now, but not revision 0
		{2, typed(0, "x", 4), ErrRev},
		{-1, typed(0, "x", 4), ErrRev},
		{1, ot.New(ot.Delete(4)), ErrInvalid},
		{1, ot.New(ot.Retain(4, ot.Attrs{}), ot.Insert("x", ot.Attrs{})), ErrInvalid},
		{1, ot.New(ot.Retain(4, h)), ErrInvalid}, // heading level on letters
		{1, typed(0, strings.Repeat("x", MaxLen), 4), ErrTooLong},
	} {
		if err := d.Submit("a", 2, c.rev, c.op); !errors.Is(err, c.want) {
			t.Errorf("%v: got %v, want %v", c.op, err, c.want)
		}
	}
	if rev, _ := d.Snapshot(); rev != 1 || text(d) != "abc\n" {
		t.Fatal(rev, text(d))
	}
}

func TestLogSurvivesCuts(t *testing.T) {
	s, id, d := setup(t)
	want := []string{"\n"}
	for i, w := range []string{"é😀", "b\n", "c"} {
		_, c := d.Snapshot()
		ok(t, d.Submit("a", i+1, i, typed(0, w, c.After())))
		want = append(want, text(d))
	}
	full, err := os.ReadFile(s.path(id))
	ok(t, err)
	for cut := 0; cut <= len(full); cut++ {
		dir := t.TempDir()
		ok(t, os.WriteFile(dir+"/"+id+".log", full[:cut], 0o600))
		s2, err := Open(dir)
		ok(t, err)
		d2, _, err := s2.Get(id)
		ok(t, err)
		n := strings.Count(string(full[:cut]), "\n")
		rev, c := d2.Snapshot()
		if rev != n || c.Text() != want[n] {
			t.Fatalf("cut at %d: revision %d, %q", cut, rev, c.Text())
		}
		// Writing goes on from a clean end of file.
		ok(t, d2.Submit("z", 1, rev, typed(0, "z", c.After())))
		s3, err := Open(dir)
		ok(t, err)
		d3, _, err := s3.Get(id)
		ok(t, err)
		if text(d3) != "z"+want[n] {
			t.Fatalf("cut at %d, after writing: %q", cut, text(d3))
		}
		d2.file.Close()
		d3.file.Close()
	}
}

func TestDamageIsReportedNotGuessedAt(t *testing.T) {
	s, id, d := setup(t)
	ok(t, d.Submit("a", 1, 0, typed(0, "one", 1)))
	ok(t, d.Submit("a", 2, 1, typed(0, "two", 4)))
	b, _ := os.ReadFile(s.path(id))
	b[0] = '#'
	ok(t, os.WriteFile(s.path(id), b, 0o600))
	s2, _ := Open(s.dir)
	if _, _, err := s2.Get(id); err == nil || !strings.Contains(err.Error(), "line 1") {
		t.Fatal(err)
	}
	if now, _ := os.ReadFile(s.path(id)); string(now) != string(b) {
		t.Fatal("the damaged file was changed")
	}
}

func TestFailedWriteIsNotShown(t *testing.T) {
	_, _, d := setup(t)
	ok(t, d.Submit("a", 1, 0, typed(0, "x", 1)))
	l, _, _, err := d.Listen("b", 1)
	ok(t, err)
	d.file.Close()
	if err := d.Submit("a", 2, 1, typed(0, "y", 2)); !errors.Is(err, ErrBroken) {
		t.Fatal(err)
	}
	if rev, _ := d.Snapshot(); rev != 1 || text(d) != "x\n" || len(l.C) != 0 || !d.broken {
		t.Fatal("an edit that isn't on disk was accepted")
	}
}

func TestViewLinks(t *testing.T) {
	s, id, d := setup(t)
	v, canEdit, err := s.Get(ViewID(id))
	if err != nil || canEdit || v != d {
		t.Fatal(canEdit, err)
	}
	for _, bad := range []string{"", "x", "../" + id, id + "0", ViewID(ViewID(id)), id[1:]} {
		if _, _, err := s.Get(bad); err != ErrNotFound {
			t.Error(bad, err)
		}
	}
	s2, _ := Open(s.dir)
	if _, canEdit, err := s2.Get(ViewID(id)); err != nil || canEdit {
		t.Fatal("after a restart:", err)
	}
}

func TestListenMissesNothing(t *testing.T) {
	_, _, d := setup(t)
	const n = 200
	done := make(chan bool)
	go func() {
		for i := range n {
			if err := d.Submit("a", i+1, i, typed(i, "x", 1)); err != nil {
				t.Error(err)
			}
		}
		close(done)
	}()
	for range 50 { // keep joining while edits pour in
		rev, _ := d.Snapshot()
		l, missed, _, err := d.Listen("b", rev/2)
		ok(t, err)
		next := rev/2 + len(missed) + 1
		for len(l.C) > 0 {
			if e := <-l.C; e.Entry != nil {
				if e.Rev != next {
					t.Fatalf("got %d, want %d", e.Rev, next)
				}
				next++
			}
		}
		d.Leave(l)
	}
	<-done
}

func TestSlowListenerIsCutOff(t *testing.T) {
	_, _, d := setup(t)
	slow, _, _, _ := d.Listen("slow", 0)
	ok(t, d.SetCaret("slow", "S", 0, 0, 0))
	for i := range cap(slow.C) + 1 {
		ok(t, d.Submit("a", i+1, i, typed(i, "x", 1)))
	}
	if len(d.listeners) != 0 || len(d.carets) != 0 {
		t.Fatal("still listening")
	}
	d.Leave(slow) // the handler's deferred call must be harmless
}

func TestCarets(t *testing.T) {
	_, _, d := setup(t)
	ok(t, d.Submit("a", 1, 0, typed(0, "abc", 1)))
	ok(t, d.SetCaret("ghost", "G", 1, 0, 0)) // not listening
	a, _, _, _ := d.Listen("a", 1)
	_, _, _, _ = d.Listen("b", 1)
	b2, _, _, _ := d.Listen("b", 1)
	ok(t, d.SetCaret("b", "Bo", 1, 1, 3))
	ok(t, d.Submit("a", 2, 1, typed(1, "XY", 3)))
	ok(t, d.SetCaret("a", "Al", 1, 1, 99)) // sent before its own XY, and off the end
	want := map[string]Caret{
		"b": {Client: "b", Name: "Bo", Anchor: 1, Head: 5},
		"a": {Client: "a", Name: "Al", Anchor: 3, Head: 5},
	}
	_, _, carets, _ := d.Listen("c", 2)
	if len(carets) != 2 {
		t.Fatal(carets)
	}
	for _, c := range carets {
		if c != want[c.Client] {
			t.Errorf("got %+v, want %+v", c, want[c.Client])
		}
	}
	d.Leave(b2) // b has another tab connection open
	if _, there := d.carets["b"]; !there {
		t.Error("caret removed too early")
	}
	for l := range d.listeners {
		if l.client == "b" {
			d.Leave(l)
			break
		}
	}
	var last Event
	for len(a.C) > 0 {
		last = <-a.C
	}
	if last.Caret == nil || !last.Caret.Gone || last.Caret.Client != "b" {
		t.Error("nobody was told that b left")
	}
	if err := d.SetCaret("a", "", 3, 0, 0); !errors.Is(err, ErrRev) {
		t.Error(err)
	}
}

func TestAt(t *testing.T) {
	_, _, d := setup(t)
	ok(t, d.Submit("a", 1, 0, typed(0, "abc", 1)))
	ok(t, d.Submit("a", 2, 1, ot.New(ot.Delete(3), ot.Retain(1, ot.Attrs{}))))
	for rev, want := range []string{"\n", "abc\n", "\n"} {
		c, when, err := d.At(rev)
		if err != nil || c.Text() != want || (when == 0) != (rev == 0) {
			b, _ := json.Marshal(c)
			t.Error(rev, string(b), when, err)
		}
	}
	for _, rev := range []int{-1, 3} {
		if _, _, err := d.At(rev); err != ErrRev {
			t.Error(rev, err)
		}
	}
}
