// Package token issues and checks the bearer tokens the API hands out at
// login. As in the course there are two makers behind one interface: JWT
// (HS256) and PASETO (v4.local). The server uses PASETO.
package token

import (
	"crypto/rand"
	"encoding/hex"
	"errors"
	"time"
)

var (
	ErrInvalidToken = errors.New("token is invalid")
	ErrExpiredToken = errors.New("token has expired")
)

// Payload is what a token carries. Field names follow the registered claims
// that JWT and PASETO share (jti, sub, iat, nbf, exp).
type Payload struct {
	ID        string    `json:"jti"`
	Username  string    `json:"sub"`
	IssuedAt  time.Time `json:"iat"`
	NotBefore time.Time `json:"nbf"`
	ExpiresAt time.Time `json:"exp"`
}

func NewPayload(username string, now time.Time, d time.Duration) (*Payload, error) {
	var id [16]byte
	if _, err := rand.Read(id[:]); err != nil {
		return nil, err
	}
	now = now.UTC().Truncate(time.Second)
	return &Payload{
		ID:        hex.EncodeToString(id[:]),
		Username:  username,
		IssuedAt:  now,
		NotBefore: now,
		ExpiresAt: now.Add(d),
	}, nil
}

// Valid checks the time claims. A small leeway allows for clocks on
// different machines being a little apart.
func (p *Payload) Valid(now time.Time) error {
	const leeway = 30 * time.Second
	if p.Username == "" || p.ExpiresAt.IsZero() {
		return ErrInvalidToken
	}
	if now.Add(leeway).Before(p.NotBefore) {
		return ErrInvalidToken
	}
	if !now.Add(-leeway).Before(p.ExpiresAt) {
		return ErrExpiredToken
	}
	return nil
}

type Maker interface {
	CreateToken(username string, d time.Duration) (string, *Payload, error)
	VerifyToken(token string) (*Payload, error)
}
