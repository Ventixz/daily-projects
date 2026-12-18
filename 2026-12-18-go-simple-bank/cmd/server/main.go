// Command server runs the Simple Bank API.
//
//	DATABASE_URL=postgres://... TOKEN_KEY_HEX=$(openssl rand -hex 32) go run ./cmd/server
//	go run ./cmd/server migrate down   # revert every migration
package main

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"simplebank/api"
	"simplebank/db"
	"simplebank/token"
	"simplebank/util"
)

func main() {
	log := slog.New(slog.NewTextHandler(os.Stderr, nil))
	if err := run(log, os.Args[1:]); err != nil {
		log.Error("fatal", "err", err)
		os.Exit(1)
	}
}

func run(log *slog.Logger, args []string) error {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	if len(args) == 2 && args[0] == "migrate" {
		url := os.Getenv("DATABASE_URL")
		if url == "" {
			return errors.New("DATABASE_URL is required")
		}
		pool, err := pgxpool.New(ctx, url)
		if err != nil {
			return err
		}
		defer pool.Close()
		var vs []int64
		switch args[1] {
		case "up":
			vs, err = db.MigrateUp(ctx, pool)
		case "down":
			vs, err = db.MigrateDown(ctx, pool, 0)
		default:
			return fmt.Errorf("usage: server migrate up|down")
		}
		log.Info("migrate "+args[1], "versions", vs)
		return err
	}
	if len(args) != 0 {
		return fmt.Errorf("usage: server [migrate up|down]")
	}

	cfg, err := util.LoadConfig(nil)
	if err != nil {
		return err
	}
	pool, err := pgxpool.New(ctx, cfg.DatabaseURL)
	if err != nil {
		return err
	}
	defer pool.Close()
	if err := pool.Ping(ctx); err != nil {
		return fmt.Errorf("database: %w", err)
	}
	applied, err := db.MigrateUp(ctx, pool)
	if err != nil {
		return err
	}
	if len(applied) > 0 {
		log.Info("applied migrations", "versions", applied)
	}

	maker, err := token.NewPasetoMaker(cfg.TokenKey)
	if err != nil {
		return err
	}
	srv := &http.Server{
		Addr:              cfg.HTTPAddr,
		Handler:           api.NewServer(db.NewStore(pool), maker, cfg.AccessTokenDuration, log),
		ReadHeaderTimeout: 5 * time.Second,
		ReadTimeout:       10 * time.Second,
		WriteTimeout:      15 * time.Second,
		IdleTimeout:       60 * time.Second,
	}
	errc := make(chan error, 1)
	go func() {
		log.Info("listening", "addr", cfg.HTTPAddr)
		errc <- srv.ListenAndServe()
	}()
	select {
	case err := <-errc:
		return err
	case <-ctx.Done():
	}
	// Stop accepting, let in-flight requests (and their transactions) finish.
	log.Info("shutting down")
	shutdownCtx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	return srv.Shutdown(shutdownCtx)
}
