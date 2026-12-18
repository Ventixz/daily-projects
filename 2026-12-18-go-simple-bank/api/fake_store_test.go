package api

import (
	"context"
	"errors"
	"strings"
	"sync"
	"time"

	"github.com/jackc/pgx/v5/pgconn"

	"simplebank/db"
)

// fakeStore is an in-memory db.Store. It mimics the constraint errors the
// real database raises (as *pgconn.PgError with the same constraint names),
// so the handlers' error mapping is exercised without Postgres. The course
// does this with gomock; a hand-written fake reads more plainly.
type fakeStore struct {
	mu        sync.Mutex
	users     map[string]db.User
	accounts  map[int64]db.Account
	nextID    int64
	transfers []db.TransferTxParams
	failWith  error // when set, every call returns it
}

func newFakeStore() *fakeStore {
	return &fakeStore{users: map[string]db.User{}, accounts: map[int64]db.Account{}}
}

func pgErr(code, constraint string) error {
	return &pgconn.PgError{Code: code, ConstraintName: constraint}
}

func (f *fakeStore) CreateUser(_ context.Context, p db.CreateUserParams) (db.User, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.failWith != nil {
		return db.User{}, f.failWith
	}
	if _, ok := f.users[p.Username]; ok {
		return db.User{}, pgErr(db.UniqueViolation, "users_pkey")
	}
	for _, u := range f.users {
		if strings.EqualFold(u.Email, p.Email) {
			return db.User{}, pgErr(db.UniqueViolation, "users_email_key")
		}
	}
	u := db.User{Username: p.Username, HashedPassword: p.HashedPassword, FullName: p.FullName, Email: p.Email, CreatedAt: time.Now()}
	f.users[p.Username] = u
	return u, nil
}

func (f *fakeStore) GetUser(_ context.Context, username string) (db.User, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.failWith != nil {
		return db.User{}, f.failWith
	}
	u, ok := f.users[username]
	if !ok {
		return db.User{}, db.ErrNotFound
	}
	return u, nil
}

func (f *fakeStore) CreateAccount(_ context.Context, p db.CreateAccountParams) (db.Account, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.failWith != nil {
		return db.Account{}, f.failWith
	}
	if _, ok := f.users[p.Owner]; !ok {
		return db.Account{}, pgErr(db.ForeignKeyViolation, "accounts_owner_fkey")
	}
	for _, a := range f.accounts {
		if a.Owner == p.Owner && a.Currency == p.Currency {
			return db.Account{}, pgErr(db.UniqueViolation, "accounts_owner_currency_key")
		}
	}
	f.nextID++
	a := db.Account{ID: f.nextID, Owner: p.Owner, Balance: p.Balance, Currency: p.Currency, CreatedAt: time.Now()}
	f.accounts[a.ID] = a
	return a, nil
}

func (f *fakeStore) GetAccount(_ context.Context, id int64) (db.Account, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.failWith != nil {
		return db.Account{}, f.failWith
	}
	a, ok := f.accounts[id]
	if !ok {
		return db.Account{}, db.ErrNotFound
	}
	return a, nil
}

func (f *fakeStore) ListAccounts(_ context.Context, p db.ListAccountsParams) ([]db.Account, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.failWith != nil {
		return nil, f.failWith
	}
	var mine []db.Account
	for id := int64(1); id <= f.nextID; id++ {
		if a, ok := f.accounts[id]; ok && a.Owner == p.Owner {
			mine = append(mine, a)
		}
	}
	out := []db.Account{}
	for i := int(p.Offset); i < len(mine) && len(out) < int(p.Limit); i++ {
		out = append(out, mine[i])
	}
	return out, nil
}

func (f *fakeStore) TransferTx(_ context.Context, p db.TransferTxParams) (db.TransferTxResult, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.failWith != nil {
		return db.TransferTxResult{}, f.failWith
	}
	from, ok1 := f.accounts[p.FromAccountID]
	to, ok2 := f.accounts[p.ToAccountID]
	if !ok1 || !ok2 {
		return db.TransferTxResult{}, db.ErrNotFound
	}
	if from.Balance < p.Amount {
		return db.TransferTxResult{}, db.ErrInsufficientFunds
	}
	from.Balance -= p.Amount
	to.Balance += p.Amount
	f.accounts[from.ID], f.accounts[to.ID] = from, to
	f.transfers = append(f.transfers, p)
	n := int64(len(f.transfers))
	return db.TransferTxResult{
		Transfer:    db.Transfer{ID: n, FromAccountID: from.ID, ToAccountID: to.ID, Amount: p.Amount},
		FromAccount: from, ToAccount: to,
		FromEntry: db.Entry{ID: 2*n - 1, AccountID: from.ID, Amount: -p.Amount},
		ToEntry:   db.Entry{ID: 2 * n, AccountID: to.ID, Amount: p.Amount},
	}, nil
}

var errDBDown = errors.New("connection refused")
