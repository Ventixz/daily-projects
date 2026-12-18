package db

import (
	"context"
	"errors"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
)

// The course generates this layer with sqlc. Here it's written by hand, but
// in the same shape: one method per SQL statement, run against a DBTX that is
// either the pool or an open transaction.

type DBTX interface {
	Exec(ctx context.Context, sql string, args ...any) (pgconn.CommandTag, error)
	Query(ctx context.Context, sql string, args ...any) (pgx.Rows, error)
	QueryRow(ctx context.Context, sql string, args ...any) pgx.Row
}

type Queries struct{ db DBTX }

func New(db DBTX) *Queries { return &Queries{db: db} }

type User struct {
	Username          string    `json:"username"`
	HashedPassword    string    `json:"-"`
	FullName          string    `json:"full_name"`
	Email             string    `json:"email"`
	PasswordChangedAt time.Time `json:"password_changed_at"`
	CreatedAt         time.Time `json:"created_at"`
}

type Account struct {
	ID        int64     `json:"id"`
	Owner     string    `json:"owner"`
	Balance   int64     `json:"balance"`
	Currency  string    `json:"currency"`
	CreatedAt time.Time `json:"created_at"`
}

type Entry struct {
	ID        int64     `json:"id"`
	AccountID int64     `json:"account_id"`
	Amount    int64     `json:"amount"`
	CreatedAt time.Time `json:"created_at"`
}

type Transfer struct {
	ID            int64     `json:"id"`
	FromAccountID int64     `json:"from_account_id"`
	ToAccountID   int64     `json:"to_account_id"`
	Amount        int64     `json:"amount"`
	CreatedAt     time.Time `json:"created_at"`
}

// ErrNotFound is returned when a single-row query finds nothing.
var ErrNotFound = errors.New("not found")

func notFound(err error) error {
	if errors.Is(err, pgx.ErrNoRows) {
		return ErrNotFound
	}
	return err
}

// ---- users

type CreateUserParams struct {
	Username, HashedPassword, FullName, Email string
}

func (q *Queries) CreateUser(ctx context.Context, p CreateUserParams) (User, error) {
	var u User
	err := q.db.QueryRow(ctx, `
		INSERT INTO users (username, hashed_password, full_name, email)
		VALUES ($1, $2, $3, $4)
		RETURNING username, hashed_password, full_name, email, password_changed_at, created_at`,
		p.Username, p.HashedPassword, p.FullName, p.Email,
	).Scan(&u.Username, &u.HashedPassword, &u.FullName, &u.Email, &u.PasswordChangedAt, &u.CreatedAt)
	return u, err
}

func (q *Queries) GetUser(ctx context.Context, username string) (User, error) {
	var u User
	err := q.db.QueryRow(ctx, `
		SELECT username, hashed_password, full_name, email, password_changed_at, created_at
		FROM users WHERE username = $1`, username,
	).Scan(&u.Username, &u.HashedPassword, &u.FullName, &u.Email, &u.PasswordChangedAt, &u.CreatedAt)
	return u, notFound(err)
}

// ---- accounts

const accountCols = `id, owner, balance, currency, created_at`

func scanAccount(row pgx.Row) (Account, error) {
	var a Account
	err := row.Scan(&a.ID, &a.Owner, &a.Balance, &a.Currency, &a.CreatedAt)
	return a, notFound(err)
}

type CreateAccountParams struct {
	Owner    string
	Balance  int64
	Currency string
}

func (q *Queries) CreateAccount(ctx context.Context, p CreateAccountParams) (Account, error) {
	return scanAccount(q.db.QueryRow(ctx, `
		INSERT INTO accounts (owner, balance, currency) VALUES ($1, $2, $3)
		RETURNING `+accountCols, p.Owner, p.Balance, p.Currency))
}

func (q *Queries) GetAccount(ctx context.Context, id int64) (Account, error) {
	return scanAccount(q.db.QueryRow(ctx, `SELECT `+accountCols+` FROM accounts WHERE id = $1`, id))
}

type ListAccountsParams struct {
	Owner         string
	Limit, Offset int32
}

func (q *Queries) ListAccounts(ctx context.Context, p ListAccountsParams) ([]Account, error) {
	rows, err := q.db.Query(ctx, `
		SELECT `+accountCols+` FROM accounts WHERE owner = $1
		ORDER BY id LIMIT $2 OFFSET $3`, p.Owner, p.Limit, p.Offset)
	if err != nil {
		return nil, err
	}
	accounts := []Account{}
	for rows.Next() {
		a, err := scanAccount(rows)
		if err != nil {
			rows.Close()
			return nil, err
		}
		accounts = append(accounts, a)
	}
	return accounts, rows.Err()
}

// AddAccountBalance changes the balance in one statement. The new balance is
// computed by Postgres from the row it has locked, so two concurrent calls
// can't both read the old balance and lose one update. A result below zero
// violates the CHECK constraint and fails the statement.
func (q *Queries) AddAccountBalance(ctx context.Context, id, amount int64) (Account, error) {
	return scanAccount(q.db.QueryRow(ctx, `
		UPDATE accounts SET balance = balance + $2 WHERE id = $1
		RETURNING `+accountCols, id, amount))
}

// ---- entries and transfers

func (q *Queries) CreateEntry(ctx context.Context, accountID, amount int64) (Entry, error) {
	var e Entry
	err := q.db.QueryRow(ctx, `
		INSERT INTO entries (account_id, amount) VALUES ($1, $2)
		RETURNING id, account_id, amount, created_at`, accountID, amount,
	).Scan(&e.ID, &e.AccountID, &e.Amount, &e.CreatedAt)
	return e, err
}

func (q *Queries) GetEntry(ctx context.Context, id int64) (Entry, error) {
	var e Entry
	err := q.db.QueryRow(ctx, `SELECT id, account_id, amount, created_at FROM entries WHERE id = $1`, id).
		Scan(&e.ID, &e.AccountID, &e.Amount, &e.CreatedAt)
	return e, notFound(err)
}

func (q *Queries) SumEntries(ctx context.Context, accountID int64) (int64, error) {
	var s int64
	err := q.db.QueryRow(ctx, `SELECT coalesce(sum(amount), 0)::bigint FROM entries WHERE account_id = $1`, accountID).Scan(&s)
	return s, err
}

func (q *Queries) CreateTransfer(ctx context.Context, from, to, amount int64) (Transfer, error) {
	var t Transfer
	err := q.db.QueryRow(ctx, `
		INSERT INTO transfers (from_account_id, to_account_id, amount) VALUES ($1, $2, $3)
		RETURNING id, from_account_id, to_account_id, amount, created_at`, from, to, amount,
	).Scan(&t.ID, &t.FromAccountID, &t.ToAccountID, &t.Amount, &t.CreatedAt)
	return t, err
}

func (q *Queries) GetTransfer(ctx context.Context, id int64) (Transfer, error) {
	var t Transfer
	err := q.db.QueryRow(ctx, `
		SELECT id, from_account_id, to_account_id, amount, created_at FROM transfers WHERE id = $1`, id,
	).Scan(&t.ID, &t.FromAccountID, &t.ToAccountID, &t.Amount, &t.CreatedAt)
	return t, notFound(err)
}
