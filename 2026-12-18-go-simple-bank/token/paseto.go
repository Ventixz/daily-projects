package token

import (
	"bytes"
	"crypto/rand"
	"crypto/subtle"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"time"

	"golang.org/x/crypto/blake2b"
	"golang.org/x/crypto/chacha20"
)

// PASETO v4.local, written from the spec
// (github.com/paseto-standard/paseto-spec, docs/01-Protocol-Versions/Version4.md)
// with x/crypto's BLAKE2b and XChaCha20. The course uses a library and v2;
// v4 is the current local version.
//
// Why PASETO over JWT, in short: a v4.local token has exactly one algorithm.
// There is no header that names one, so there's nothing for an attacker to
// switch to "none" or to an asymmetric algorithm keyed with a public key.

const (
	v4LocalHeader = "v4.local."
	nonceSize     = 32
	macSize       = 32
	KeySize       = 32
)

var b64 = base64.RawURLEncoding.Strict()

// pae is the spec's Pre-Authentication Encoding. Each piece is prefixed by
// its length, so ("ab","c") and ("a","bc") can't produce the same MAC input.
func pae(pieces ...[]byte) []byte {
	var buf bytes.Buffer
	le64 := func(n uint64) {
		var b [8]byte
		binary.LittleEndian.PutUint64(b[:], n&^(1<<63)) // top bit cleared, per spec
		buf.Write(b[:])
	}
	le64(uint64(len(pieces)))
	for _, p := range pieces {
		le64(uint64(len(p)))
		buf.Write(p)
	}
	return buf.Bytes()
}

// splitKeys derives the encryption key, XChaCha20 nonce and MAC key from the
// shared key and this token's random nonce, so no two tokens are encrypted
// under the same (key, nonce) pair.
func splitKeys(key, nonce []byte) (ek, n2, ak []byte) {
	h, _ := blake2b.New(56, key)
	h.Write([]byte("paseto-encryption-key"))
	h.Write(nonce)
	tmp := h.Sum(nil)
	ek, n2 = tmp[:32], tmp[32:]

	h, _ = blake2b.New(32, key)
	h.Write([]byte("paseto-auth-key-for-aead"))
	h.Write(nonce)
	ak = h.Sum(nil)
	return
}

func mac(ak []byte, msg []byte) []byte {
	h, _ := blake2b.New(macSize, ak)
	h.Write(msg)
	return h.Sum(nil)
}

// v4Encrypt builds a token. nonce must be 32 random bytes; it's a parameter
// only so the spec's test vectors can be reproduced.
func v4Encrypt(key, message, footer, implicit, nonce []byte) (string, error) {
	if len(key) != KeySize {
		return "", fmt.Errorf("key must be %d bytes", KeySize)
	}
	if len(nonce) != nonceSize {
		return "", fmt.Errorf("nonce must be %d bytes", nonceSize)
	}
	ek, n2, ak := splitKeys(key, nonce)
	c, err := chacha20.NewUnauthenticatedCipher(ek, n2) // 24-byte nonce selects XChaCha20
	if err != nil {
		return "", err
	}
	ct := make([]byte, len(message))
	c.XORKeyStream(ct, message)

	t := mac(ak, pae([]byte(v4LocalHeader), nonce, ct, footer, implicit))

	body := make([]byte, 0, nonceSize+len(ct)+macSize)
	body = append(append(append(body, nonce...), ct...), t...)
	tok := v4LocalHeader + b64.EncodeToString(body)
	if len(footer) > 0 {
		tok += "." + b64.EncodeToString(footer)
	}
	return tok, nil
}

// v4Decrypt checks the MAC before decrypting anything. On success it returns
// the plaintext and the footer.
func v4Decrypt(key []byte, token string, implicit []byte) (message, footer []byte, err error) {
	if len(key) != KeySize {
		return nil, nil, fmt.Errorf("key must be %d bytes", KeySize)
	}
	if !strings.HasPrefix(token, v4LocalHeader) {
		return nil, nil, errors.New("not a v4.local token")
	}
	parts := strings.Split(token[len(v4LocalHeader):], ".")
	if len(parts) > 2 {
		return nil, nil, errors.New("too many dots")
	}
	body, err := b64.DecodeString(parts[0])
	if err != nil {
		return nil, nil, errors.New("bad base64 in body")
	}
	if len(parts) == 2 {
		if footer, err = b64.DecodeString(parts[1]); err != nil {
			return nil, nil, errors.New("bad base64 in footer")
		}
	}
	if len(body) < nonceSize+macSize {
		return nil, nil, errors.New("token too short")
	}
	nonce := body[:nonceSize]
	ct := body[nonceSize : len(body)-macSize]
	t := body[len(body)-macSize:]

	ek, n2, ak := splitKeys(key, nonce)
	want := mac(ak, pae([]byte(v4LocalHeader), nonce, ct, footer, implicit))
	if subtle.ConstantTimeCompare(t, want) != 1 {
		return nil, nil, errors.New("bad MAC")
	}
	c, err := chacha20.NewUnauthenticatedCipher(ek, n2)
	if err != nil {
		return nil, nil, err
	}
	message = make([]byte, len(ct))
	c.XORKeyStream(message, ct)
	return message, footer, nil
}

// The implicit assertion is authenticated but not stored in the token. Binding
// tokens to this string means a v4.local token minted by some other service
// that happens to share the key won't be accepted here.
var accessTokenAssertion = []byte(`{"purpose":"simplebank-access"}`)

type PasetoMaker struct {
	key []byte
	now func() time.Time
}

func NewPasetoMaker(key []byte) (*PasetoMaker, error) {
	if len(key) != KeySize {
		return nil, fmt.Errorf("PASETO key must be exactly %d bytes, got %d", KeySize, len(key))
	}
	return &PasetoMaker{key: bytes.Clone(key), now: time.Now}, nil
}

func (m *PasetoMaker) CreateToken(username string, d time.Duration) (string, *Payload, error) {
	p, err := NewPayload(username, m.now(), d)
	if err != nil {
		return "", nil, err
	}
	msg, err := json.Marshal(p)
	if err != nil {
		return "", nil, err
	}
	nonce := make([]byte, nonceSize)
	if _, err := rand.Read(nonce); err != nil {
		return "", nil, err
	}
	tok, err := v4Encrypt(m.key, msg, nil, accessTokenAssertion, nonce)
	return tok, p, err
}

func (m *PasetoMaker) VerifyToken(tok string) (*Payload, error) {
	msg, footer, err := v4Decrypt(m.key, tok, accessTokenAssertion)
	if err != nil || len(footer) != 0 {
		return nil, ErrInvalidToken
	}
	var p Payload
	if err := json.Unmarshal(msg, &p); err != nil {
		return nil, ErrInvalidToken
	}
	if err := p.Valid(m.now()); err != nil {
		return nil, err
	}
	return &p, nil
}
