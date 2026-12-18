package token

import (
	"bytes"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"strings"
	"testing"
	"time"
)

type vector struct {
	Name       string  `json:"name"`
	ExpectFail bool    `json:"expect-fail"`
	Key        string  `json:"key"`
	Nonce      string  `json:"nonce"`
	Token      string  `json:"token"`
	Payload    *string `json:"payload"`
	Footer     string  `json:"footer"`
	Implicit   string  `json:"implicit-assertion"`
}

func loadVectors(t *testing.T) []vector {
	raw, err := os.ReadFile("testdata/v4_local.json")
	if err != nil {
		t.Fatal(err)
	}
	var f struct{ Tests []vector }
	if err := json.Unmarshal(raw, &f); err != nil {
		t.Fatal(err)
	}
	if len(f.Tests) != 13 {
		t.Fatalf("expected 13 vectors, got %d", len(f.Tests))
	}
	return f.Tests
}

func unhex(t *testing.T, s string) []byte {
	b, err := hex.DecodeString(s)
	if err != nil {
		t.Fatal(err)
	}
	return b
}

// The official vectors pin down every byte: key splitting, XChaCha20, PAE,
// the MAC, base64 and footer handling.
func TestPASETOv4LocalVectors(t *testing.T) {
	for _, v := range loadVectors(t) {
		t.Run(v.Name, func(t *testing.T) {
			key := unhex(t, v.Key)
			msg, footer, err := v4Decrypt(key, v.Token, []byte(v.Implicit))
			if v.ExpectFail {
				if err == nil {
					t.Fatalf("decrypt should fail, got %q", msg)
				}
				return
			}
			if err != nil {
				t.Fatalf("decrypt: %v", err)
			}
			if string(msg) != *v.Payload || string(footer) != v.Footer {
				t.Fatalf("got %q / %q", msg, footer)
			}
			// And encrypting with the vector's nonce reproduces the token exactly.
			tok, err := v4Encrypt(key, []byte(*v.Payload), []byte(v.Footer), []byte(v.Implicit), unhex(t, v.Nonce))
			if err != nil {
				t.Fatal(err)
			}
			if tok != v.Token {
				t.Fatalf("encrypt mismatch\n got %s\nwant %s", tok, v.Token)
			}
		})
	}
}

func TestPAE(t *testing.T) {
	// Examples from the spec's Common.md.
	if got := hex.EncodeToString(pae()); got != "0000000000000000" {
		t.Fatal(got)
	}
	if got := hex.EncodeToString(pae([]byte{})); got != "01000000000000000000000000000000" {
		t.Fatal(got)
	}
	want := "0100000000000000040000000000000074657374"
	if got := hex.EncodeToString(pae([]byte("test"))); got != want {
		t.Fatal(got)
	}
}

func fixedClock(maker any, now time.Time) {
	switch m := maker.(type) {
	case *PasetoMaker:
		m.now = func() time.Time { return now }
	case *JWTMaker:
		m.now = func() time.Time { return now }
	}
}

func makers(t *testing.T) map[string]Maker {
	key := bytes.Repeat([]byte{7}, 32)
	p, err := NewPasetoMaker(key)
	if err != nil {
		t.Fatal(err)
	}
	j, err := NewJWTMaker(key)
	if err != nil {
		t.Fatal(err)
	}
	return map[string]Maker{"paseto": p, "jwt": j}
}

func TestMakersRoundTripAndExpiry(t *testing.T) {
	for name, m := range makers(t) {
		t.Run(name, func(t *testing.T) {
			t0 := time.Date(2026, 12, 18, 9, 0, 0, 0, time.UTC)
			fixedClock(m, t0)
			tok, issued, err := m.CreateToken("alice", 15*time.Minute)
			if err != nil {
				t.Fatal(err)
			}
			got, err := m.VerifyToken(tok)
			if err != nil {
				t.Fatal(err)
			}
			if got.Username != "alice" || got.ID != issued.ID || len(got.ID) != 32 ||
				!got.ExpiresAt.Equal(t0.Add(15*time.Minute)) || !got.IssuedAt.Equal(t0) {
				t.Fatalf("payload %+v", got)
			}

			fixedClock(m, t0.Add(15*time.Minute+29*time.Second)) // inside the leeway
			if _, err := m.VerifyToken(tok); err != nil {
				t.Fatalf("within leeway: %v", err)
			}
			fixedClock(m, t0.Add(15*time.Minute+31*time.Second))
			if _, err := m.VerifyToken(tok); !errors.Is(err, ErrExpiredToken) {
				t.Fatalf("expired: %v", err)
			}
			fixedClock(m, t0.Add(-time.Minute)) // issued in the future
			if _, err := m.VerifyToken(tok); !errors.Is(err, ErrInvalidToken) {
				t.Fatalf("nbf: %v", err)
			}
		})
	}
}

func TestMakersRejectTampering(t *testing.T) {
	for name, m := range makers(t) {
		t.Run(name, func(t *testing.T) {
			tok, _, err := m.CreateToken("alice", time.Minute)
			if err != nil {
				t.Fatal(err)
			}
			// Flip each character of the token in turn (skipping the
			// prefix): every single change must be refused.
			start := strings.LastIndex(tok[:10], ".") + 1
			if name == "jwt" {
				start = 0
			}
			for i := start; i < len(tok); i++ {
				if tok[i] == '.' {
					continue
				}
				c := byte('A')
				if tok[i] == 'A' {
					c = 'B'
				}
				bad := tok[:i] + string(c) + tok[i+1:]
				if p, err := m.VerifyToken(bad); err == nil {
					t.Fatalf("accepted token changed at %d: %+v", i, p)
				}
			}
			// A token from a maker with another key.
			other := bytes.Repeat([]byte{8}, 32)
			var om Maker
			if name == "jwt" {
				om, _ = NewJWTMaker(other)
			} else {
				om, _ = NewPasetoMaker(other)
			}
			tok2, _, _ := om.CreateToken("alice", time.Minute)
			if _, err := m.VerifyToken(tok2); !errors.Is(err, ErrInvalidToken) {
				t.Fatalf("other key: %v", err)
			}
			for _, junk := range []string{"", ".", "..", "v4.local.", "a.b.c", "v4.local.AAAA.BBBB.CCCC"} {
				if _, err := m.VerifyToken(junk); !errors.Is(err, ErrInvalidToken) {
					t.Fatalf("junk %q: %v", junk, err)
				}
			}
		})
	}
}

func TestPASETOImplicitAssertionAndFooterAreBound(t *testing.T) {
	key := bytes.Repeat([]byte{7}, 32)
	m, _ := NewPasetoMaker(key)
	payload, _ := json.Marshal(Payload{Username: "mallory", ExpiresAt: time.Now().Add(time.Hour)})
	nonce := bytes.Repeat([]byte{1}, 32)

	// Same key, no implicit assertion: a token minted for some other purpose.
	foreign, _ := v4Encrypt(key, payload, nil, nil, nonce)
	if _, err := m.VerifyToken(foreign); !errors.Is(err, ErrInvalidToken) {
		t.Fatalf("token without our implicit assertion accepted: %v", err)
	}
	// Our assertion but with a footer attached: we never issue footers.
	withFooter, _ := v4Encrypt(key, payload, []byte("kid"), accessTokenAssertion, nonce)
	if _, err := m.VerifyToken(withFooter); !errors.Is(err, ErrInvalidToken) {
		t.Fatalf("footer accepted: %v", err)
	}
	// Stripping the footer off a valid footer token breaks the MAC.
	stripped := withFooter[:strings.LastIndex(withFooter, ".")]
	if _, _, err := v4Decrypt(key, stripped, accessTokenAssertion); err == nil {
		t.Fatal("footer stripped, still verified")
	}
	// Control: correct assertion, no footer → accepted.
	good, _ := v4Encrypt(key, payload, nil, accessTokenAssertion, nonce)
	if p, err := m.VerifyToken(good); err != nil || p.Username != "mallory" {
		t.Fatalf("control: %v", err)
	}
}

// RFC 7515 Appendix A.1: an HS256 JWS with its key. Checks the signature code
// against an independent example (header bytes include a CRLF on purpose).
func TestHS256AgainstRFC7515(t *testing.T) {
	key, err := base64.RawURLEncoding.DecodeString("AyM1SysPpbyDfgZld3umj1qzKObwVMkoqQ-EstJQLr_T-1qS0gZH75aKtMN3Yj0iPS4hcgUuTwjAzZr1Z9CAow")
	if err != nil {
		t.Fatal(err)
	}
	tok := "eyJ0eXAiOiJKV1QiLA0KICJhbGciOiJIUzI1NiJ9" +
		".eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ" +
		".dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
	claims, err := verifyHS256(key, tok)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(claims), `"iss":"joe"`) {
		t.Fatalf("claims %q", claims)
	}
	if _, err := verifyHS256(key[1:], tok); err == nil {
		t.Fatal("wrong key accepted")
	}
}

// The classic JWT attacks: alg "none", and an alg other than the one we use.
func TestJWTRefusesOtherAlgorithms(t *testing.T) {
	key := bytes.Repeat([]byte{7}, 32)
	m, _ := NewJWTMaker(key)
	claims := b64.EncodeToString([]byte(`{"sub":"admin","exp":4102444800}`))
	for _, header := range []string{
		`{"alg":"none","typ":"JWT"}`,
		`{"alg":"None"}`,
		`{"alg":"HS512"}`,
		`{"alg":"RS256"}`,
		`{"typ":"JWT"}`,
		`{"alg":"HS256","crit":["exp"]}`,
	} {
		h := b64.EncodeToString([]byte(header))
		for _, sig := range []string{"", b64.EncodeToString(hs256(key, h+"."+claims))} {
			if p, err := m.VerifyToken(h + "." + claims + "." + sig); err == nil {
				t.Fatalf("header %s sig %q accepted: %+v", header, sig, p)
			}
		}
	}
	// Control: same claims with the right header and signature pass.
	h := b64.EncodeToString([]byte(jwtHeader))
	if p, err := m.VerifyToken(h + "." + claims + "." + b64.EncodeToString(hs256(key, h+"."+claims))); err != nil || p.Username != "admin" {
		t.Fatalf("control: %v", err)
	}
}

func TestKeySizes(t *testing.T) {
	if _, err := NewPasetoMaker(make([]byte, 31)); err == nil {
		t.Fatal("31-byte PASETO key accepted")
	}
	if _, err := NewJWTMaker(make([]byte, 31)); err == nil {
		t.Fatal("31-byte JWT secret accepted")
	}
}
