package util

import (
	"strings"
	"testing"
	"time"
)

func TestPassword(t *testing.T) {
	h, err := HashPassword("correct horse")
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasPrefix(h, "$2a$10$") {
		t.Fatalf("unexpected hash format %q", h)
	}
	if CheckPassword("correct horse", h) != nil || CheckPassword("correct horsE", h) == nil {
		t.Fatal("check wrong")
	}
	h2, _ := HashPassword("correct horse")
	if h == h2 {
		t.Fatal("same hash twice: no salt?")
	}
	if _, err := HashPassword("short"); err == nil {
		t.Fatal("short password hashed")
	}
	if _, err := HashPassword(strings.Repeat("x", 73)); err == nil {
		t.Fatal("73-byte password hashed (bcrypt would ignore the tail)")
	}
}

func TestLoadConfig(t *testing.T) {
	env := map[string]string{
		"DATABASE_URL":  "postgres://x",
		"TOKEN_KEY_HEX": strings.Repeat("ab", 32),
	}
	get := func(k string) string { return env[k] }
	c, err := LoadConfig(get)
	if err != nil || c.HTTPAddr != "127.0.0.1:8080" || len(c.TokenKey) != 32 || c.AccessTokenDuration != 15*time.Minute {
		t.Fatalf("%+v %v", c, err)
	}
	env["ACCESS_TOKEN_DURATION"] = "5m"
	if c, _ := LoadConfig(get); c.AccessTokenDuration != 5*time.Minute {
		t.Fatal(c.AccessTokenDuration)
	}
	for k, bad := range map[string]string{
		"TOKEN_KEY_HEX":         strings.Repeat("ab", 31),
		"ACCESS_TOKEN_DURATION": "-1m",
		"DATABASE_URL":          "",
	} {
		old := env[k]
		env[k] = bad
		if _, err := LoadConfig(get); err == nil {
			t.Fatalf("%s=%q accepted", k, bad)
		}
		env[k] = old
	}
}
