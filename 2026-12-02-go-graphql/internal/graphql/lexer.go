// Package graphql is a small, dependency-free GraphQL engine: a lexer and
// parser for executable documents, a schema built from Go values, the
// validation rules that matter for that schema, an executor with the spec's
// null-propagation rules, introspection, and an HTTP handler.
package graphql

import (
	"fmt"
	"strings"
	"unicode/utf8"
)

// Location is a 1-based line and column in the query source, as reported in
// the "locations" member of a GraphQL error.
type Location struct {
	Line   int `json:"line"`
	Column int `json:"column"`
}

type tokenKind int

const (
	tokEOF tokenKind = iota
	tokPunct
	tokName
	tokInt
	tokFloat
	tokString
)

func (k tokenKind) String() string {
	return [...]string{"<EOF>", "punctuator", "name", "int", "float", "string"}[k]
}

type token struct {
	kind  tokenKind
	value string // punctuator text, name, number text, or decoded string
	loc   Location
}

func (t token) describe() string {
	switch t.kind {
	case tokEOF:
		return "<EOF>"
	case tokString:
		return fmt.Sprintf("string %q", t.value)
	case tokPunct:
		return fmt.Sprintf("%q", t.value)
	default:
		return fmt.Sprintf("%s %q", t.kind, t.value)
	}
}

// lexer turns query source into tokens. Commas, whitespace, line terminators,
// comments and a leading BOM are "ignored tokens" in GraphQL and are skipped.
type lexer struct {
	src       string
	pos       int
	line      int
	lineStart int
}

func newLexer(src string) *lexer { return &lexer{src: src, line: 1} }

func (l *lexer) loc() Location {
	return Location{Line: l.line, Column: utf8.RuneCountInString(l.src[l.lineStart:l.pos]) + 1}
}

func (l *lexer) errorf(loc Location, format string, args ...any) error {
	return &Error{Message: "Syntax Error: " + fmt.Sprintf(format, args...), Locations: []Location{loc}}
}

func (l *lexer) newline() {
	l.line++
	l.lineStart = l.pos
}

func (l *lexer) skipIgnored() {
	for l.pos < len(l.src) {
		c := l.src[l.pos]
		switch {
		case c == ' ' || c == '\t' || c == ',':
			l.pos++
		case c == '\n':
			l.pos++
			l.newline()
		case c == '\r':
			l.pos++
			if l.pos < len(l.src) && l.src[l.pos] == '\n' {
				l.pos++
			}
			l.newline()
		case strings.HasPrefix(l.src[l.pos:], "\uFEFF"):
			l.pos += len("\uFEFF")
		case c == '#':
			for l.pos < len(l.src) && l.src[l.pos] != '\n' && l.src[l.pos] != '\r' {
				l.pos++
			}
		default:
			return
		}
	}
}

func isNameStart(c byte) bool { return c == '_' || c >= 'A' && c <= 'Z' || c >= 'a' && c <= 'z' }
func isDigit(c byte) bool     { return c >= '0' && c <= '9' }
func isNameCont(c byte) bool  { return isNameStart(c) || isDigit(c) }

func (l *lexer) next() (token, error) {
	l.skipIgnored()
	start := l.loc()
	if l.pos >= len(l.src) {
		return token{kind: tokEOF, loc: start}, nil
	}
	c := l.src[l.pos]
	switch {
	case strings.IndexByte("!$&()[]{}:=@|", c) >= 0:
		l.pos++
		return token{kind: tokPunct, value: string(c), loc: start}, nil
	case c == '.':
		if strings.HasPrefix(l.src[l.pos:], "...") {
			l.pos += 3
			return token{kind: tokPunct, value: "...", loc: start}, nil
		}
		return token{}, l.errorf(start, "Unexpected \".\", did you mean \"...\"?")
	case isNameStart(c):
		begin := l.pos
		for l.pos < len(l.src) && isNameCont(l.src[l.pos]) {
			l.pos++
		}
		return token{kind: tokName, value: l.src[begin:l.pos], loc: start}, nil
	case c == '-' || isDigit(c):
		return l.number(start)
	case c == '"':
		if strings.HasPrefix(l.src[l.pos:], `"""`) {
			return l.blockString(start)
		}
		return l.str(start)
	}
	r, _ := utf8.DecodeRuneInString(l.src[l.pos:])
	return token{}, l.errorf(start, "Unexpected character %q.", r)
}

// number lexes IntValue and FloatValue. GraphQL forbids leading zeros and
// requires that a number is not immediately followed by a name start or '.',
// so "0x1F" and "1.2.3" are errors rather than two tokens.
func (l *lexer) number(start Location) (token, error) {
	begin := l.pos
	kind := tokInt
	if l.src[l.pos] == '-' {
		l.pos++
	}
	digits := func() int {
		n := 0
		for l.pos < len(l.src) && isDigit(l.src[l.pos]) {
			l.pos++
			n++
		}
		return n
	}
	intStart := l.pos
	if digits() == 0 {
		return token{}, l.errorf(start, "Invalid number, expected digit after %q.", l.src[begin:l.pos])
	}
	if l.src[intStart] == '0' && l.pos-intStart > 1 {
		return token{}, l.errorf(start, "Invalid number, unexpected digit after 0: %q.", l.src[begin:l.pos])
	}
	if l.pos < len(l.src) && l.src[l.pos] == '.' {
		kind = tokFloat
		l.pos++
		if digits() == 0 {
			return token{}, l.errorf(start, "Invalid number, expected digit after \".\".")
		}
	}
	if l.pos < len(l.src) && (l.src[l.pos] == 'e' || l.src[l.pos] == 'E') {
		kind = tokFloat
		l.pos++
		if l.pos < len(l.src) && (l.src[l.pos] == '+' || l.src[l.pos] == '-') {
			l.pos++
		}
		if digits() == 0 {
			return token{}, l.errorf(start, "Invalid number, expected digit in exponent.")
		}
	}
	if l.pos < len(l.src) && (l.src[l.pos] == '.' || isNameStart(l.src[l.pos])) {
		return token{}, l.errorf(start, "Invalid number, unexpected %q after %q.", l.src[l.pos], l.src[begin:l.pos])
	}
	return token{kind: kind, value: l.src[begin:l.pos], loc: start}, nil
}

func (l *lexer) str(start Location) (token, error) {
	l.pos++ // opening quote
	var b strings.Builder
	for {
		if l.pos >= len(l.src) || l.src[l.pos] == '\n' || l.src[l.pos] == '\r' {
			return token{}, l.errorf(start, "Unterminated string.")
		}
		c := l.src[l.pos]
		switch {
		case c == '"':
			l.pos++
			return token{kind: tokString, value: b.String(), loc: start}, nil
		case c == '\\':
			if l.pos+1 >= len(l.src) {
				return token{}, l.errorf(start, "Unterminated string.")
			}
			esc := l.src[l.pos+1]
			l.pos += 2
			switch esc {
			case '"', '\\', '/':
				b.WriteByte(esc)
			case 'b':
				b.WriteByte('\b')
			case 'f':
				b.WriteByte('\f')
			case 'n':
				b.WriteByte('\n')
			case 'r':
				b.WriteByte('\r')
			case 't':
				b.WriteByte('\t')
			case 'u':
				r, err := l.unicodeEscape(start)
				if err != nil {
					return token{}, err
				}
				b.WriteRune(r)
			default:
				return token{}, l.errorf(l.loc(), "Invalid character escape sequence: \"\\%c\".", esc)
			}
		case c < 0x20 && c != '\t':
			return token{}, l.errorf(l.loc(), "Invalid character within String: %q.", c)
		default:
			r, size := utf8.DecodeRuneInString(l.src[l.pos:])
			if r == utf8.RuneError && size == 1 {
				return token{}, l.errorf(l.loc(), "Invalid UTF-8 in string.")
			}
			b.WriteString(l.src[l.pos : l.pos+size])
			l.pos += size
		}
	}
}

// unicodeEscape reads the part after "\u": either 4 hex digits (with
// surrogate pairs joined into one code point) or the newer "{1F600}" form.
func (l *lexer) unicodeEscape(start Location) (rune, error) {
	hex := func(s string) (rune, bool) {
		var r rune
		if s == "" || len(s) > 6 {
			return 0, false
		}
		for i := 0; i < len(s); i++ {
			c := s[i]
			var d byte
			switch {
			case isDigit(c):
				d = c - '0'
			case c >= 'a' && c <= 'f':
				d = c - 'a' + 10
			case c >= 'A' && c <= 'F':
				d = c - 'A' + 10
			default:
				return 0, false
			}
			r = r*16 + rune(d)
		}
		return r, true
	}
	if l.pos < len(l.src) && l.src[l.pos] == '{' {
		end := strings.IndexByte(l.src[l.pos:], '}')
		if end < 0 {
			return 0, l.errorf(start, "Invalid Unicode escape sequence.")
		}
		r, ok := hex(l.src[l.pos+1 : l.pos+end])
		l.pos += end + 1
		if !ok || r > 0x10FFFF || r >= 0xD800 && r <= 0xDFFF {
			return 0, l.errorf(start, "Invalid Unicode escape sequence.")
		}
		return r, nil
	}
	if l.pos+4 > len(l.src) {
		return 0, l.errorf(start, "Invalid Unicode escape sequence.")
	}
	r, ok := hex(l.src[l.pos : l.pos+4])
	l.pos += 4
	if !ok {
		return 0, l.errorf(start, "Invalid Unicode escape sequence.")
	}
	if r >= 0xD800 && r <= 0xDBFF { // leading surrogate: must be followed by \uDC00-\uDFFF
		if strings.HasPrefix(l.src[l.pos:], `\u`) && l.pos+6 <= len(l.src) {
			lo, ok := hex(l.src[l.pos+2 : l.pos+6])
			if ok && lo >= 0xDC00 && lo <= 0xDFFF {
				l.pos += 6
				return (r-0xD800)<<10 + (lo - 0xDC00) + 0x10000, nil
			}
		}
		return 0, l.errorf(start, "Invalid Unicode escape sequence: unpaired surrogate.")
	}
	if r >= 0xDC00 && r <= 0xDFFF {
		return 0, l.errorf(start, "Invalid Unicode escape sequence: unpaired surrogate.")
	}
	return r, nil
}

// blockString lexes """...""" and applies the spec's BlockStringValue
// algorithm: common indentation is removed and blank first/last lines dropped.
func (l *lexer) blockString(start Location) (token, error) {
	l.pos += 3
	var raw strings.Builder
	for {
		if l.pos >= len(l.src) {
			return token{}, l.errorf(start, "Unterminated string.")
		}
		switch {
		case strings.HasPrefix(l.src[l.pos:], `"""`):
			l.pos += 3
			return token{kind: tokString, value: blockStringValue(raw.String()), loc: start}, nil
		case strings.HasPrefix(l.src[l.pos:], `\"""`):
			raw.WriteString(`"""`)
			l.pos += 4
		case l.src[l.pos] == '\n':
			raw.WriteByte('\n')
			l.pos++
			l.newline()
		case l.src[l.pos] == '\r':
			raw.WriteByte('\n')
			l.pos++
			if l.pos < len(l.src) && l.src[l.pos] == '\n' {
				l.pos++
			}
			l.newline()
		default:
			raw.WriteByte(l.src[l.pos])
			l.pos++
		}
	}
}

func blockStringValue(raw string) string {
	lines := strings.Split(raw, "\n")
	indent := -1
	for i, line := range lines {
		if i == 0 {
			continue
		}
		trimmed := strings.TrimLeft(line, " \t")
		if trimmed == "" {
			continue
		}
		if n := len(line) - len(trimmed); indent < 0 || n < indent {
			indent = n
		}
	}
	if indent > 0 {
		for i := 1; i < len(lines); i++ {
			if len(lines[i]) >= indent {
				lines[i] = lines[i][indent:]
			} else {
				lines[i] = ""
			}
		}
	}
	blank := func(s string) bool { return strings.TrimLeft(s, " \t") == "" }
	for len(lines) > 0 && blank(lines[0]) {
		lines = lines[1:]
	}
	for len(lines) > 0 && blank(lines[len(lines)-1]) {
		lines = lines[:len(lines)-1]
	}
	return strings.Join(lines, "\n")
}
