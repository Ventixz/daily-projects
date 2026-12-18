package db

import (
	"context"
	"embed"
	"fmt"
	"io/fs"
	"regexp"
	"sort"
	"strconv"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
)

// The course uses golang-migrate. This is a small stand-in that reads the
// same file layout (NNNNNN_name.up.sql / .down.sql) from the binary itself.

//go:embed migrations/*.sql
var migrationFiles embed.FS

var migrationName = regexp.MustCompile(`^(\d+)_(\w+)\.(up|down)\.sql$`)

type migration struct {
	version  int64
	name     string
	up, down string
}

func loadMigrations() ([]migration, error) {
	entries, err := fs.ReadDir(migrationFiles, "migrations")
	if err != nil {
		return nil, err
	}
	byVersion := map[int64]*migration{}
	for _, e := range entries {
		m := migrationName.FindStringSubmatch(e.Name())
		if m == nil {
			return nil, fmt.Errorf("migration file %q does not match NNNNNN_name.(up|down).sql", e.Name())
		}
		v, _ := strconv.ParseInt(m[1], 10, 64)
		body, err := migrationFiles.ReadFile("migrations/" + e.Name())
		if err != nil {
			return nil, err
		}
		mg := byVersion[v]
		if mg == nil {
			mg = &migration{version: v, name: m[2]}
			byVersion[v] = mg
		} else if mg.name != m[2] {
			return nil, fmt.Errorf("migration %d has two names: %q and %q", v, mg.name, m[2])
		}
		if m[3] == "up" {
			mg.up = string(body)
		} else {
			mg.down = string(body)
		}
	}
	var out []migration
	for _, mg := range byVersion {
		if mg.up == "" || mg.down == "" {
			return nil, fmt.Errorf("migration %d_%s needs both an up and a down file", mg.version, mg.name)
		}
		out = append(out, *mg)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].version < out[j].version })
	return out, nil
}

// An arbitrary constant: every process that migrates this database takes the
// same advisory lock, so two servers starting at once don't both run 000001.
const migrationLockKey = 0x51_4d_50_4c_42_41_4e_4b

// MigrateUp applies every migration newer than the current version. Each one
// runs in its own transaction together with the version bump, so a failing
// migration leaves the schema at the previous version, not half-applied.
func MigrateUp(ctx context.Context, pool *pgxpool.Pool) (applied []int64, err error) {
	return migrate(ctx, pool, func(ms []migration, current int64) []step {
		var steps []step
		for _, m := range ms {
			if m.version > current {
				steps = append(steps, step{m.version, m.up, m.version})
			}
		}
		return steps
	})
}

// MigrateDown reverts the newest n applied migrations (all of them if n <= 0).
func MigrateDown(ctx context.Context, pool *pgxpool.Pool, n int) (reverted []int64, err error) {
	return migrate(ctx, pool, func(ms []migration, current int64) []step {
		var steps []step
		for i := len(ms) - 1; i >= 0; i-- {
			if ms[i].version > current {
				continue
			}
			if n > 0 && len(steps) == n {
				break
			}
			prev := int64(0)
			if i > 0 {
				prev = ms[i-1].version
			}
			steps = append(steps, step{ms[i].version, ms[i].down, prev})
		}
		return steps
	})
}

// SchemaVersion returns the version of the newest applied migration (0 if none).
func SchemaVersion(ctx context.Context, pool *pgxpool.Pool) (int64, error) {
	if _, err := pool.Exec(ctx, createVersionTable); err != nil {
		return 0, err
	}
	var v int64
	err := pool.QueryRow(ctx, `SELECT version FROM schema_migrations`).Scan(&v)
	return v, err
}

type step struct {
	version   int64
	sql       string
	versionTo int64
}

const createVersionTable = `
CREATE TABLE IF NOT EXISTS schema_migrations (
  version bigint NOT NULL,
  single  boolean PRIMARY KEY DEFAULT true CHECK (single)
);
INSERT INTO schema_migrations (version) VALUES (0) ON CONFLICT DO NOTHING;`

func migrate(ctx context.Context, pool *pgxpool.Pool, plan func([]migration, int64) []step) ([]int64, error) {
	ms, err := loadMigrations()
	if err != nil {
		return nil, err
	}
	// The advisory lock belongs to a session, so hold one connection for the
	// whole run.
	conn, err := pool.Acquire(ctx)
	if err != nil {
		return nil, err
	}
	defer conn.Release()
	if _, err := conn.Exec(ctx, `SELECT pg_advisory_lock($1)`, int64(migrationLockKey)); err != nil {
		return nil, err
	}
	defer conn.Exec(context.Background(), `SELECT pg_advisory_unlock($1)`, int64(migrationLockKey))

	if _, err := conn.Exec(ctx, createVersionTable); err != nil {
		return nil, err
	}
	var current int64
	if err := conn.QueryRow(ctx, `SELECT version FROM schema_migrations`).Scan(&current); err != nil {
		return nil, err
	}
	known := current == 0
	for _, m := range ms {
		known = known || m.version == current
	}
	if !known {
		return nil, fmt.Errorf("database is at version %d, which this binary doesn't know (newer binary ran here?)", current)
	}

	var done []int64
	for _, s := range plan(ms, current) {
		err := pgx.BeginFunc(ctx, conn, func(tx pgx.Tx) error {
			if _, err := tx.Exec(ctx, s.sql); err != nil {
				return err
			}
			_, err := tx.Exec(ctx, `UPDATE schema_migrations SET version = $1`, s.versionTo)
			return err
		})
		if err != nil {
			return done, fmt.Errorf("migration %d: %w", s.version, err)
		}
		done = append(done, s.version)
	}
	return done, nil
}
