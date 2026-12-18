package db

import (
	"context"
	"errors"
	"fmt"
	"os"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"simplebank/db/dbtest"
)

var (
	testPool  *pgxpool.Pool
	testStore *SQLStore
)

func TestMain(m *testing.M) {
	ctx := context.Background()
	pool, cleanup, skip, err := dbtest.Open(ctx, "test_db_pkg")
	if err != nil {
		fmt.Fprintln(os.Stderr, "test database:", err)
		os.Exit(1)
	}
	if skip != "" {
		fmt.Println("SKIP db tests:", skip)
		os.Exit(0)
	}
	testPool, testStore = pool, NewStore(pool)
	code := m.Run()
	cleanup()
	os.Exit(code)
}

// The tests share one migrated schema; this runs once.
var migrateOnce sync.Once

func setup(t *testing.T) context.Context {
	t.Helper()
	ctx := context.Background()
	migrateOnce.Do(func() {
		if _, err := MigrateUp(ctx, testPool); err != nil {
			t.Fatalf("migrate: %v", err)
		}
	})
	return ctx
}

func newUser(t *testing.T, ctx context.Context) User {
	t.Helper()
	name := dbtest.Name("u_")
	u, err := testStore.CreateUser(ctx, CreateUserParams{
		Username: name, HashedPassword: "x", FullName: "Test " + name, Email: name + "@example.com",
	})
	if err != nil {
		t.Fatal(err)
	}
	return u
}

func newAccount(t *testing.T, ctx context.Context, balance int64, currency string) Account {
	t.Helper()
	a, err := testStore.CreateAccount(ctx, CreateAccountParams{Owner: newUser(t, ctx).Username, Balance: balance, Currency: currency})
	if err != nil {
		t.Fatal(err)
	}
	return a
}

// ---- migrations

func TestMigrationsDownAndUpAgain(t *testing.T) {
	ctx := context.Background()
	pool, cleanup, skip, err := dbtest.Open(ctx, "test_db_migrations")
	if err != nil || skip != "" {
		t.Fatal(err, skip)
	}
	defer cleanup()

	applied, err := MigrateUp(ctx, pool)
	if err != nil || fmt.Sprint(applied) != "[1 2]" {
		t.Fatalf("up: %v %v", applied, err)
	}
	// Idempotent: nothing to do the second time.
	if applied, err = MigrateUp(ctx, pool); err != nil || len(applied) != 0 {
		t.Fatalf("second up: %v %v", applied, err)
	}
	// Down one step: users gone, accounts still there.
	if rev, err := MigrateDown(ctx, pool, 1); err != nil || fmt.Sprint(rev) != "[2]" {
		t.Fatalf("down 1: %v %v", rev, err)
	}
	if v, _ := SchemaVersion(ctx, pool); v != 1 {
		t.Fatalf("version %d", v)
	}
	var n int
	pool.QueryRow(ctx, `SELECT count(*) FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = 'users'`).Scan(&n)
	if n != 0 {
		t.Fatal("users table survived down")
	}
	if rev, err := MigrateDown(ctx, pool, 0); err != nil || fmt.Sprint(rev) != "[1]" {
		t.Fatalf("down all: %v %v", rev, err)
	}
	if applied, err = MigrateUp(ctx, pool); err != nil || fmt.Sprint(applied) != "[1 2]" {
		t.Fatalf("up again: %v %v", applied, err)
	}
	// Refuses to run against a database a newer binary migrated.
	pool.Exec(ctx, `UPDATE schema_migrations SET version = 99`)
	if _, err := MigrateUp(ctx, pool); err == nil {
		t.Fatal("unknown version accepted")
	}
}

func TestMigrationFailureRollsBack(t *testing.T) {
	ctx := context.Background()
	pool, cleanup, skip, err := dbtest.Open(ctx, "test_db_migfail")
	if err != nil || skip != "" {
		t.Fatal(err, skip)
	}
	defer cleanup()
	if _, err := MigrateUp(ctx, pool); err != nil {
		t.Fatal(err)
	}
	MigrateDown(ctx, pool, 1)
	// An account whose owner has no users row: migration 2's foreign key
	// can't be added, so the whole of migration 2 must roll back.
	pool.Exec(ctx, `INSERT INTO accounts (owner, balance, currency) VALUES ('ghost', 0, 'USD')`)
	if _, err := MigrateUp(ctx, pool); err == nil {
		t.Fatal("expected migration 2 to fail")
	}
	if v, _ := SchemaVersion(ctx, pool); v != 1 {
		t.Fatalf("version %d after failed migration", v)
	}
	var n int
	pool.QueryRow(ctx, `SELECT count(*) FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = 'users'`).Scan(&n)
	if n != 0 {
		t.Fatal("half-applied: users table exists after the migration failed")
	}
}

// ---- queries

func TestUsersAndAccounts(t *testing.T) {
	ctx := setup(t)
	u := newUser(t, ctx)
	got, err := testStore.GetUser(ctx, u.Username)
	if err != nil || got.Email != u.Email || !got.PasswordChangedAt.Before(time.Unix(0, 0)) {
		t.Fatalf("%+v %v", got, err)
	}
	if _, err := testStore.GetUser(ctx, "nobody"); !errors.Is(err, ErrNotFound) {
		t.Fatal(err)
	}
	// Duplicate username / email (case-insensitive) → unique violations by name.
	_, err = testStore.CreateUser(ctx, CreateUserParams{Username: u.Username, HashedPassword: "x", FullName: "x", Email: "other@example.com"})
	if !IsViolation(err, UniqueViolation, "users_pkey") {
		t.Fatal(err)
	}
	_, err = testStore.CreateUser(ctx, CreateUserParams{Username: dbtest.Name("u_"), HashedPassword: "x", FullName: "x", Email: upper(u.Email)})
	if !IsViolation(err, UniqueViolation, "users_email_key") {
		t.Fatal(err)
	}

	a, err := testStore.CreateAccount(ctx, CreateAccountParams{Owner: u.Username, Balance: 100, Currency: "USD"})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := testStore.CreateAccount(ctx, CreateAccountParams{Owner: u.Username, Balance: 0, Currency: "USD"}); !IsViolation(err, UniqueViolation, "accounts_owner_currency_key") {
		t.Fatal(err)
	}
	if _, err := testStore.CreateAccount(ctx, CreateAccountParams{Owner: "nobody", Balance: 0, Currency: "USD"}); !IsViolation(err, ForeignKeyViolation, "accounts_owner_fkey") {
		t.Fatal(err)
	}
	if _, err := testStore.CreateAccount(ctx, CreateAccountParams{Owner: u.Username, Balance: -1, Currency: "EUR"}); !IsViolation(err, CheckViolation, "accounts_balance_check") {
		t.Fatal(err)
	}
	g, err := testStore.GetAccount(ctx, a.ID)
	if err != nil || g != a {
		t.Fatalf("%+v %v", g, err)
	}
	if _, err := testStore.GetAccount(ctx, 1<<62); !errors.Is(err, ErrNotFound) {
		t.Fatal(err)
	}
}

func upper(s string) string {
	b := []byte(s)
	for i, c := range b {
		if c >= 'a' && c <= 'z' {
			b[i] = c - 32
		}
	}
	return string(b)
}

func TestListAccountsPagesOneOwner(t *testing.T) {
	ctx := setup(t)
	u := newUser(t, ctx)
	newAccount(t, ctx, 0, "USD") // someone else's
	var ids []int64
	for _, c := range []string{"USD", "EUR", "CAD"} {
		a, err := testStore.CreateAccount(ctx, CreateAccountParams{Owner: u.Username, Currency: c})
		if err != nil {
			t.Fatal(err)
		}
		ids = append(ids, a.ID)
	}
	p1, err := testStore.ListAccounts(ctx, ListAccountsParams{Owner: u.Username, Limit: 2, Offset: 0})
	if err != nil || len(p1) != 2 || p1[0].ID != ids[0] || p1[1].ID != ids[1] {
		t.Fatalf("%+v %v", p1, err)
	}
	p2, _ := testStore.ListAccounts(ctx, ListAccountsParams{Owner: u.Username, Limit: 2, Offset: 2})
	if len(p2) != 1 || p2[0].ID != ids[2] {
		t.Fatalf("%+v", p2)
	}
	p3, _ := testStore.ListAccounts(ctx, ListAccountsParams{Owner: u.Username, Limit: 2, Offset: 4})
	if p3 == nil || len(p3) != 0 {
		t.Fatalf("want empty non-nil slice (JSON []), got %#v", p3)
	}
}

// ---- transfers

func checkLedger(t *testing.T, ctx context.Context, start int64, accounts ...Account) {
	t.Helper()
	for _, a := range accounts {
		cur, err := testStore.GetAccount(ctx, a.ID)
		if err != nil {
			t.Fatal(err)
		}
		sum, _ := testStore.SumEntries(ctx, a.ID)
		if cur.Balance != start+sum {
			t.Fatalf("account %d: balance %d but start %d + entries %d", a.ID, cur.Balance, start, sum)
		}
	}
}

func TestTransferTx(t *testing.T) {
	ctx := setup(t)
	a := newAccount(t, ctx, 1000, "USD")
	b := newAccount(t, ctx, 1000, "USD")

	r, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: b.ID, Amount: 300})
	if err != nil {
		t.Fatal(err)
	}
	if r.Transfer.FromAccountID != a.ID || r.Transfer.ToAccountID != b.ID || r.Transfer.Amount != 300 {
		t.Fatalf("transfer %+v", r.Transfer)
	}
	if r.FromEntry.AccountID != a.ID || r.FromEntry.Amount != -300 || r.ToEntry.AccountID != b.ID || r.ToEntry.Amount != 300 {
		t.Fatalf("entries %+v %+v", r.FromEntry, r.ToEntry)
	}
	if r.FromAccount.ID != a.ID || r.FromAccount.Balance != 700 || r.ToAccount.ID != b.ID || r.ToAccount.Balance != 1300 {
		t.Fatalf("accounts %+v %+v", r.FromAccount, r.ToAccount)
	}
	// Direction with the higher id paying: result fields still line up.
	r, err = testStore.TransferTx(ctx, TransferTxParams{FromAccountID: b.ID, ToAccountID: a.ID, Amount: 50})
	if err != nil || r.FromAccount.ID != b.ID || r.FromAccount.Balance != 1250 || r.ToAccount.ID != a.ID || r.ToAccount.Balance != 750 {
		t.Fatalf("%+v %v", r, err)
	}
	for _, id := range []int64{r.Transfer.ID} {
		if _, err := testStore.GetTransfer(ctx, id); err != nil {
			t.Fatal(err)
		}
	}
	checkLedger(t, ctx, 1000, a, b)
}

func TestTransferTxInsufficientFundsRollsBackEverything(t *testing.T) {
	ctx := setup(t)
	a := newAccount(t, ctx, 100, "USD")
	b := newAccount(t, ctx, 0, "USD")
	var before [2]int
	testPool.QueryRow(ctx, `SELECT (SELECT count(*) FROM transfers), (SELECT count(*) FROM entries)`).Scan(&before[0], &before[1])

	_, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: b.ID, Amount: 101})
	if !errors.Is(err, ErrInsufficientFunds) {
		t.Fatalf("got %v", err)
	}
	var after [2]int
	testPool.QueryRow(ctx, `SELECT (SELECT count(*) FROM transfers), (SELECT count(*) FROM entries)`).Scan(&after[0], &after[1])
	if after != before {
		t.Fatalf("rows left behind: %v -> %v", before, after)
	}
	checkLedger(t, ctx, 100, a)
	checkLedger(t, ctx, 0, b)
	// Exactly the whole balance is fine.
	if _, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: b.ID, Amount: 100}); err != nil {
		t.Fatal(err)
	}
}

func TestTransferTxRejectsBadInputAtTheDatabase(t *testing.T) {
	ctx := setup(t)
	a := newAccount(t, ctx, 100, "USD")
	if _, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: a.ID, Amount: 1}); !IsViolation(err, CheckViolation, "transfers_check") {
		t.Fatalf("self transfer: %v", err)
	}
	if _, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: 1 << 62, Amount: 1}); !errors.Is(err, ErrNotFound) {
		t.Fatalf("missing account: %v", err)
	}
	b := newAccount(t, ctx, 100, "USD")
	if _, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: b.ID, Amount: 0}); !IsViolation(err, CheckViolation, "transfers_amount_check") {
		t.Fatalf("zero: %v", err)
	}
	checkLedger(t, ctx, 100, a, b)
}

// n transfers a→b at once: the balance updates must not lose any.
func TestTransferTxConcurrentSameDirection(t *testing.T) {
	ctx := setup(t)
	a := newAccount(t, ctx, 10_000, "USD")
	b := newAccount(t, ctx, 0, "USD")
	const n, amount = 20, 10
	var wg sync.WaitGroup
	errs := make(chan error, n)
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			_, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: b.ID, Amount: amount})
			errs <- err
		}()
	}
	wg.Wait()
	close(errs)
	for err := range errs {
		if err != nil {
			t.Fatal(err)
		}
	}
	ga, _ := testStore.GetAccount(ctx, a.ID)
	gb, _ := testStore.GetAccount(ctx, b.ID)
	if ga.Balance != 10_000-n*amount || gb.Balance != n*amount {
		t.Fatalf("balances %d %d", ga.Balance, gb.Balance)
	}
	checkLedger(t, ctx, 10_000, a)
	checkLedger(t, ctx, 0, b)
}

// Half the transfers go a→b and half b→a, all at once. Without the
// lock-ordering in TransferTx, Postgres finds a deadlock here and aborts one
// of the transactions (SQLSTATE 40P01).
func TestTransferTxConcurrentOppositeDirectionsDoNotDeadlock(t *testing.T) {
	ctx := setup(t)
	a := newAccount(t, ctx, 1000, "USD")
	b := newAccount(t, ctx, 1000, "USD")
	const n = 40
	var wg sync.WaitGroup
	errs := make(chan error, n)
	start := make(chan struct{})
	for i := 0; i < n; i++ {
		from, to := a.ID, b.ID
		if i%2 == 1 {
			from, to = b.ID, a.ID
		}
		wg.Add(1)
		go func() {
			defer wg.Done()
			<-start
			_, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: from, ToAccountID: to, Amount: 10})
			errs <- err
		}()
	}
	close(start)
	wg.Wait()
	close(errs)
	for err := range errs {
		if err != nil {
			t.Fatal(err)
		}
	}
	ga, _ := testStore.GetAccount(ctx, a.ID)
	gb, _ := testStore.GetAccount(ctx, b.ID)
	if ga.Balance != 1000 || gb.Balance != 1000 {
		t.Fatalf("balances %d %d, want 1000 1000", ga.Balance, gb.Balance)
	}
	checkLedger(t, ctx, 1000, a, b)
}

// Ten transfers of 30 race for a balance of 100: exactly three can succeed,
// and the balance never goes negative.
func TestTransferTxConcurrentOverdraftRace(t *testing.T) {
	ctx := setup(t)
	a := newAccount(t, ctx, 100, "USD")
	b := newAccount(t, ctx, 0, "USD")
	const n = 10
	var wg sync.WaitGroup
	var mu sync.Mutex
	ok, insufficient := 0, 0
	start := make(chan struct{})
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			<-start
			_, err := testStore.TransferTx(ctx, TransferTxParams{FromAccountID: a.ID, ToAccountID: b.ID, Amount: 30})
			mu.Lock()
			defer mu.Unlock()
			switch {
			case err == nil:
				ok++
			case errors.Is(err, ErrInsufficientFunds):
				insufficient++
			default:
				t.Error(err)
			}
		}()
	}
	close(start)
	wg.Wait()
	if ok != 3 || insufficient != 7 {
		t.Fatalf("ok=%d insufficient=%d", ok, insufficient)
	}
	ga, _ := testStore.GetAccount(ctx, a.ID)
	if ga.Balance != 10 {
		t.Fatalf("balance %d", ga.Balance)
	}
	checkLedger(t, ctx, 100, a)
	checkLedger(t, ctx, 0, b)
}
