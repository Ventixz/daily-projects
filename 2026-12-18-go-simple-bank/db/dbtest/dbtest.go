// Package dbtest gives each test package its own Postgres schema, so the db
// and api test packages can run at the same time against one database.
package dbtest

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"os"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
)

const DefaultURL = "postgres://simplebank:simplebank@localhost:5432/simple_bank_test?sslmode=disable"

// Open connects with search_path set to a freshly created schema. It returns
// (nil, nil, reason) when no database is reachable and REQUIRE_DB is unset,
// so `go test ./...` on a laptop without Postgres skips instead of failing.
func Open(ctx context.Context, schema string) (pool *pgxpool.Pool, cleanup func(), skip string, err error) {
	url := os.Getenv("TEST_DATABASE_URL")
	if url == "" {
		url = DefaultURL
	}
	admin, err := pgx.Connect(ctx, url)
	if err != nil {
		if os.Getenv("REQUIRE_DB") == "" {
			return nil, nil, fmt.Sprintf("no test database (%v); set TEST_DATABASE_URL", err), nil
		}
		return nil, nil, "", err
	}
	defer admin.Close(ctx)
	ident := pgx.Identifier{schema}.Sanitize()
	if _, err := admin.Exec(ctx, "DROP SCHEMA IF EXISTS "+ident+" CASCADE; CREATE SCHEMA "+ident); err != nil {
		return nil, nil, "", err
	}
	cfg, err := pgxpool.ParseConfig(url)
	if err != nil {
		return nil, nil, "", err
	}
	cfg.ConnConfig.RuntimeParams["search_path"] = schema
	cfg.MaxConns = 20
	pool, err = pgxpool.NewWithConfig(ctx, cfg)
	if err != nil {
		return nil, nil, "", err
	}
	return pool, pool.Close, "", nil
}

// Name returns a random lowercase name with the given prefix.
func Name(prefix string) string {
	var b [6]byte
	rand.Read(b[:])
	return prefix + hex.EncodeToString(b[:])
}
