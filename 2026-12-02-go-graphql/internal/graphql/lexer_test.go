package graphql

import (
	"strings"
	"testing"
)

func lexAll(t *testing.T, src string) []token {
	t.Helper()
	l := newLexer(src)
	var out []token
	for {
		tok, err := l.next()
		if err != nil {
			t.Fatalf("lex %q: %v", src, err)
		}
		if tok.kind == tokEOF {
			return out
		}
		out = append(out, tok)
	}
}

func TestLexerTokensAndLocations(t *testing.T) {
	src := "\uFEFFquery Q($id: ID!) {\n  # comment, ignored\n  task(id: $id), ...F @skip(if: false)\n}"
	toks := lexAll(t, src)
	var got []string
	for _, tk := range toks {
		got = append(got, tk.value)
	}
	want := "query Q ( $ id : ID ! ) { task ( id : $ id ) ... F @ skip ( if : false ) }"
	if strings.Join(got, " ") != want {
		t.Fatalf("tokens:\n got %s\nwant %s", strings.Join(got, " "), want)
	}
	// "task" starts on line 3, column 3 (the BOM and comment don't count).
	for _, tk := range toks {
		if tk.value == "task" && (tk.loc != Location{Line: 3, Column: 3}) {
			t.Fatalf("task at %+v", tk.loc)
		}
	}
}

func TestLexerNumbers(t *testing.T) {
	for src, kind := range map[string]tokenKind{"0": tokInt, "-12": tokInt, "1.5": tokFloat, "-0.5e10": tokFloat, "6E-3": tokFloat} {
		toks := lexAll(t, src)
		if len(toks) != 1 || toks[0].kind != kind || toks[0].value != src {
			t.Errorf("%s: got %+v", src, toks)
		}
	}
	for _, bad := range []string{"01", "1.", "1.e3", "1e", "0x1F", "1.2.3", "-", "123abc"} {
		if _, err := newLexer(bad).next(); err == nil {
			t.Errorf("%q: expected a syntax error", bad)
		}
	}
}

func TestLexerStrings(t *testing.T) {
	cases := map[string]string{
		`"plain"`:                          "plain",
		`"esc \" \\ \/ \n \t"`:             "esc \" \\ / \n \t",
		`"é\u{1F600}"`:                     "é😀",
		`"😀"`:                              "😀", // surrogate pair joined
		`"héllo"`:                          "héllo",
		"\"\"\"\n    a\n      b\n  \"\"\"": "a\n  b", // block string: indentation removed
		`"""keep \"""quotes"""`:            `keep """quotes`,
	}
	for src, want := range cases {
		toks := lexAll(t, src)
		if len(toks) != 1 || toks[0].value != want {
			t.Errorf("%s: got %q, want %q", src, toks[0].value, want)
		}
	}
	for _, bad := range []string{`"open`, "\"line\nbreak\"", `"\x"`, `"\uD83D"`, `"\uDE00"`, `"\u{110000}"`, `"\u12"`, `"""never closed`, "\"ctl\x01\""} {
		if _, err := newLexer(bad).next(); err == nil {
			t.Errorf("%q: expected a syntax error", bad)
		}
	}
}

func TestLexerErrorLocation(t *testing.T) {
	_, err := Parse("{\n  a\n  ?\n}")
	gerr, ok := err.(*Error)
	if !ok || gerr.Locations[0] != (Location{Line: 3, Column: 3}) || !strings.Contains(gerr.Message, "Unexpected character") {
		t.Fatalf("got %#v", err)
	}
}
