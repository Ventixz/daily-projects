package util

import (
	"encoding/hex"
	"fmt"
	"os"
	"time"
)

// Config comes from the environment. (The course loads an app.env file with
// Viper; plain env vars cover the same need without a dependency.)
type Config struct {
	DatabaseURL         string
	HTTPAddr            string
	TokenKey            []byte // 32 bytes, given as 64 hex characters
	AccessTokenDuration time.Duration
}

func LoadConfig(getenv func(string) string) (Config, error) {
	if getenv == nil {
		getenv = os.Getenv
	}
	c := Config{
		DatabaseURL:         getenv("DATABASE_URL"),
		HTTPAddr:            getenv("HTTP_ADDR"),
		AccessTokenDuration: 15 * time.Minute,
	}
	if c.DatabaseURL == "" {
		return c, fmt.Errorf("DATABASE_URL is required")
	}
	if c.HTTPAddr == "" {
		c.HTTPAddr = "127.0.0.1:8080"
	}
	key, err := hex.DecodeString(getenv("TOKEN_KEY_HEX"))
	if err != nil || len(key) != 32 {
		return c, fmt.Errorf("TOKEN_KEY_HEX must be 64 hex characters (32 bytes); try: openssl rand -hex 32")
	}
	c.TokenKey = key
	if d := getenv("ACCESS_TOKEN_DURATION"); d != "" {
		if c.AccessTokenDuration, err = time.ParseDuration(d); err != nil || c.AccessTokenDuration <= 0 {
			return c, fmt.Errorf("ACCESS_TOKEN_DURATION: want a positive Go duration like 15m")
		}
	}
	return c, nil
}
