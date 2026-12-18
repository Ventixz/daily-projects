package db

import (
	"context"
	"errors"
	"fmt"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
	"github.com/jackc/pgx/v5/pgxpool"
)

// Store is what the HTTP layer depends on. The API tests swap in an
// in-memory fake; the real one is SQLStore.
type Store interface {
	CreateUser(ctx context.Context, p CreateUserParams) (User, error)
	GetUser(ctx context.Context, username string) (User, error)
	CreateAccount(ctx context.Context, p CreateAccountParams) (Account, error)
	GetAccount(ctx context.Context, id int64) (Account, error)
	ListAccounts(ctx context.Context, p ListAccountsParams) ([]Account, error)
	TransferTx(ctx context.Context, p TransferTxParams) (TransferTxResult, error)
}

type SQLStore struct {
	*Queries
	pool *pgxpool.Pool
}

func NewStore(pool *pgxpool.Pool) *SQLStore {
	return &SQLStore{Queries: New(pool), pool: pool}
}

// execTx runs fn inside one transaction; any error rolls everything back.
func (s *SQLStore) execTx(ctx context.Context, fn func(*Queries) error) error {
	return pgx.BeginFunc(ctx, s.pool, func(tx pgx.Tx) error {
		return fn(New(tx))
	})
}

type TransferTxParams struct {
	FromAccountID int64 `json:"from_account_id"`
	ToAccountID   int64 `json:"to_account_id"`
	Amount        int64 `json:"amount"`
}

type TransferTxResult struct {
	Transfer    Transfer `json:"transfer"`
	FromAccount Account  `json:"from_account"`
	ToAccount   Account  `json:"to_account"`
	FromEntry   Entry    `json:"from_entry"`
	ToEntry     Entry    `json:"to_entry"`
}

// ErrInsufficientFunds is returned when a transfer would take the source
// account below zero. The whole transaction has been rolled back.
var ErrInsufficientFunds = errors.New("insufficient funds")

// TransferTx moves money between two accounts: one transfer record, two
// entries, two balance updates, all or nothing.
//
// Two transfers running at once in opposite directions (A→B and B→A) would
// deadlock if each locked its own source row first and then waited for the
// other's. So the balance updates always happen in account-id order,
// whichever way the money flows. Every transaction then takes the row locks
// in the same order and none can hold one the other is waiting for.
func (s *SQLStore) TransferTx(ctx context.Context, p TransferTxParams) (TransferTxResult, error) {
	var r TransferTxResult
	err := s.execTx(ctx, func(q *Queries) error {
		var err error
		if r.Transfer, err = q.CreateTransfer(ctx, p.FromAccountID, p.ToAccountID, p.Amount); err != nil {
			return err
		}
		if r.FromEntry, err = q.CreateEntry(ctx, p.FromAccountID, -p.Amount); err != nil {
			return err
		}
		if r.ToEntry, err = q.CreateEntry(ctx, p.ToAccountID, p.Amount); err != nil {
			return err
		}
		if p.FromAccountID < p.ToAccountID {
			r.FromAccount, r.ToAccount, err = addMoney(ctx, q, p.FromAccountID, -p.Amount, p.ToAccountID, p.Amount)
		} else {
			r.ToAccount, r.FromAccount, err = addMoney(ctx, q, p.ToAccountID, p.Amount, p.FromAccountID, -p.Amount)
		}
		return err
	})
	if err != nil {
		if IsViolation(err, CheckViolation, "accounts_balance_check") {
			return TransferTxResult{}, ErrInsufficientFunds
		}
		if IsViolation(err, ForeignKeyViolation, "") {
			return TransferTxResult{}, fmt.Errorf("%w: account", ErrNotFound)
		}
		return TransferTxResult{}, err
	}
	return r, nil
}

func addMoney(ctx context.Context, q *Queries, id1, amount1, id2, amount2 int64) (a1, a2 Account, err error) {
	if a1, err = q.AddAccountBalance(ctx, id1, amount1); err != nil {
		return
	}
	a2, err = q.AddAccountBalance(ctx, id2, amount2)
	return
}

// Postgres error codes the API turns into specific responses.
const (
	UniqueViolation     = "23505"
	ForeignKeyViolation = "23503"
	CheckViolation      = "23514"
)

// IsViolation reports whether err is a Postgres error with the given code
// and, if constraint is non-empty, on that named constraint.
func IsViolation(err error, code, constraint string) bool {
	var pgErr *pgconn.PgError
	if !errors.As(err, &pgErr) || pgErr.Code != code {
		return false
	}
	return constraint == "" || pgErr.ConstraintName == constraint
}
