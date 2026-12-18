package token

import (
	"bytes"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"time"
)

// A hand-written HS256 JWT maker (RFC 7519 / RFC 7515), kept to show why the
// course prefers PASETO: a JWT names its own algorithm in a header the
// attacker controls. The verifier below ignores what the header would like
// and accepts exactly one algorithm.

const MinJWTSecretSize = 32

type JWTMaker struct {
	secret []byte
	now    func() time.Time
}

func NewJWTMaker(secret []byte) (*JWTMaker, error) {
	if len(secret) < MinJWTSecretSize {
		return nil, fmt.Errorf("JWT secret must be at least %d bytes", MinJWTSecretSize)
	}
	return &JWTMaker{secret: bytes.Clone(secret), now: time.Now}, nil
}

// jwtClaims uses NumericDate (seconds since the epoch) as RFC 7519 requires.
type jwtClaims struct {
	ID        string `json:"jti"`
	Subject   string `json:"sub"`
	IssuedAt  int64  `json:"iat"`
	NotBefore int64  `json:"nbf"`
	ExpiresAt int64  `json:"exp"`
}

const jwtHeader = `{"alg":"HS256","typ":"JWT"}`

func (m *JWTMaker) CreateToken(username string, d time.Duration) (string, *Payload, error) {
	p, err := NewPayload(username, m.now(), d)
	if err != nil {
		return "", nil, err
	}
	claims, err := json.Marshal(jwtClaims{p.ID, p.Username, p.IssuedAt.Unix(), p.NotBefore.Unix(), p.ExpiresAt.Unix()})
	if err != nil {
		return "", nil, err
	}
	signingInput := b64.EncodeToString([]byte(jwtHeader)) + "." + b64.EncodeToString(claims)
	return signingInput + "." + b64.EncodeToString(hs256(m.secret, signingInput)), p, nil
}

func hs256(key []byte, signingInput string) []byte {
	h := hmac.New(sha256.New, key)
	h.Write([]byte(signingInput))
	return h.Sum(nil)
}

// verifyHS256 checks the signature and the header's alg, returning the
// decoded claims bytes.
func verifyHS256(key []byte, tok string) ([]byte, error) {
	parts := strings.Split(tok, ".")
	if len(parts) != 3 {
		return nil, errors.New("want three parts")
	}
	headerJSON, err := b64.DecodeString(parts[0])
	if err != nil {
		return nil, errors.New("bad header encoding")
	}
	var header struct {
		Alg  string `json:"alg"`
		Crit any    `json:"crit"`
	}
	if err := json.Unmarshal(headerJSON, &header); err != nil {
		return nil, errors.New("bad header JSON")
	}
	// Refuse everything but HS256: "none", RS256 (whose "public key" an
	// attacker could feed us as an HMAC secret) and anything else.
	if header.Alg != "HS256" {
		return nil, fmt.Errorf("algorithm %q not accepted", header.Alg)
	}
	if header.Crit != nil {
		return nil, errors.New("crit header not supported") // RFC 7515 §4.1.11
	}
	sig, err := b64.DecodeString(parts[2])
	if err != nil {
		return nil, errors.New("bad signature encoding")
	}
	if !hmac.Equal(sig, hs256(key, parts[0]+"."+parts[1])) {
		return nil, errors.New("bad signature")
	}
	return b64.DecodeString(parts[1])
}

func (m *JWTMaker) VerifyToken(tok string) (*Payload, error) {
	claimsJSON, err := verifyHS256(m.secret, tok)
	if err != nil {
		return nil, ErrInvalidToken
	}
	var c jwtClaims
	if err := json.Unmarshal(claimsJSON, &c); err != nil {
		return nil, ErrInvalidToken
	}
	p := &Payload{
		ID:        c.ID,
		Username:  c.Subject,
		IssuedAt:  time.Unix(c.IssuedAt, 0).UTC(),
		NotBefore: time.Unix(c.NotBefore, 0).UTC(),
		ExpiresAt: time.Unix(c.ExpiresAt, 0).UTC(),
	}
	if c.ExpiresAt == 0 {
		return nil, ErrInvalidToken
	}
	if err := p.Valid(m.now()); err != nil {
		return nil, err
	}
	return p, nil
}
