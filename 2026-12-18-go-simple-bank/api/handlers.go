package api

import (
	"context"
	"errors"
	"net/http"
	"net/mail"
	"regexp"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	"simplebank/db"
	"simplebank/token"
	"simplebank/util"
)

// ---- auth

type ctxKey struct{}

// auth requires "Authorization: Bearer <token>" and puts the verified payload
// in the request context.
func (s *Server) auth(next http.HandlerFunc) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		scheme, tok, ok := strings.Cut(r.Header.Get("Authorization"), " ")
		if !ok || !strings.EqualFold(scheme, "bearer") || tok == "" {
			w.Header().Set("WWW-Authenticate", `Bearer realm="simplebank"`)
			writeError(w, http.StatusUnauthorized, "missing or malformed Authorization header")
			return
		}
		p, err := s.tokens.VerifyToken(tok)
		if err != nil {
			w.Header().Set("WWW-Authenticate", `Bearer realm="simplebank", error="invalid_token"`)
			msg := "invalid token"
			if errors.Is(err, token.ErrExpiredToken) {
				msg = "token has expired"
			}
			writeError(w, http.StatusUnauthorized, msg)
			return
		}
		next(w, r.WithContext(context.WithValue(r.Context(), ctxKey{}, p)))
	})
}

func caller(r *http.Request) *token.Payload { return r.Context().Value(ctxKey{}).(*token.Payload) }

// ---- users

var usernameRe = regexp.MustCompile(`^[a-z0-9_]{3,32}$`)

type createUserRequest struct {
	Username string `json:"username"`
	Password string `json:"password"`
	FullName string `json:"full_name"`
	Email    string `json:"email"`
}

func (s *Server) createUser(w http.ResponseWriter, r *http.Request) {
	var req createUserRequest
	if !decodeJSON(w, r, &req) {
		return
	}
	req.FullName = strings.TrimSpace(req.FullName)
	req.Email = strings.TrimSpace(req.Email)
	errs := fieldErrors{}
	errs.check(usernameRe.MatchString(req.Username), "username", "3-32 characters: lowercase letters, digits, underscore")
	errs.check(len(req.Password) >= util.MinPasswordLen, "password", "at least 8 bytes")
	errs.check(len(req.Password) <= util.MaxPasswordLen, "password", "at most 72 bytes")
	errs.check(req.FullName != "" && utf8.RuneCountInString(req.FullName) <= 100, "full_name", "required, at most 100 characters")
	errs.check(validEmail(req.Email), "email", "a plain address like name@example.com")
	if errs.respond(w) {
		return
	}
	hashed, err := util.HashPassword(req.Password)
	if err != nil {
		s.internal(w, r, err)
		return
	}
	user, err := s.store.CreateUser(r.Context(), db.CreateUserParams{
		Username: req.Username, HashedPassword: hashed, FullName: req.FullName, Email: req.Email,
	})
	if err != nil {
		if db.IsViolation(err, db.UniqueViolation, "users_pkey") {
			writeError(w, http.StatusConflict, "username is taken")
			return
		}
		if db.IsViolation(err, db.UniqueViolation, "users_email_key") {
			writeError(w, http.StatusConflict, "email is already registered")
			return
		}
		s.internal(w, r, err)
		return
	}
	writeJSON(w, http.StatusCreated, user) // HashedPassword has json:"-"
}

// validEmail accepts only a bare address: net/mail would also take
// `"Bob" <bob@example.com>`, which isn't something to store as an email.
func validEmail(e string) bool {
	if len(e) > 254 {
		return false
	}
	a, err := mail.ParseAddress(e)
	return err == nil && a.Address == e && a.Name == "" && strings.Contains(e[strings.LastIndex(e, "@"):], ".")
}

type loginRequest struct {
	Username string `json:"username"`
	Password string `json:"password"`
}

type loginResponse struct {
	AccessToken          string    `json:"access_token"`
	AccessTokenExpiresAt time.Time `json:"access_token_expires_at"`
	User                 db.User   `json:"user"`
}

func (s *Server) loginUser(w http.ResponseWriter, r *http.Request) {
	var req loginRequest
	if !decodeJSON(w, r, &req) {
		return
	}
	if req.Username == "" || req.Password == "" || len(req.Password) > util.MaxPasswordLen {
		writeError(w, http.StatusUnauthorized, "wrong username or password")
		return
	}
	user, err := s.store.GetUser(r.Context(), req.Username)
	if errors.Is(err, db.ErrNotFound) {
		// The course returns 404 here, which tells anyone which usernames
		// exist. Same reply as a wrong password, and the same bcrypt cost.
		util.BurnPasswordCheck(req.Password)
		writeError(w, http.StatusUnauthorized, "wrong username or password")
		return
	}
	if err != nil {
		s.internal(w, r, err)
		return
	}
	if util.CheckPassword(req.Password, user.HashedPassword) != nil {
		writeError(w, http.StatusUnauthorized, "wrong username or password")
		return
	}
	tok, payload, err := s.tokens.CreateToken(user.Username, s.tokenDuration)
	if err != nil {
		s.internal(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, loginResponse{AccessToken: tok, AccessTokenExpiresAt: payload.ExpiresAt, User: user})
}

// ---- accounts

type createAccountRequest struct {
	Currency string `json:"currency"`
}

func (s *Server) createAccount(w http.ResponseWriter, r *http.Request) {
	var req createAccountRequest
	if !decodeJSON(w, r, &req) {
		return
	}
	errs := fieldErrors{}
	errs.check(currencies[req.Currency], "currency", "one of USD, EUR, CAD")
	if errs.respond(w) {
		return
	}
	// The owner comes from the token, never from the body.
	acc, err := s.store.CreateAccount(r.Context(), db.CreateAccountParams{
		Owner: caller(r).Username, Balance: 0, Currency: req.Currency,
	})
	if err != nil {
		if db.IsViolation(err, db.UniqueViolation, "accounts_owner_currency_key") {
			writeError(w, http.StatusConflict, "you already have a "+req.Currency+" account")
			return
		}
		if db.IsViolation(err, db.ForeignKeyViolation, "accounts_owner_fkey") {
			// A valid token for a user that no longer exists.
			writeError(w, http.StatusForbidden, "user does not exist")
			return
		}
		s.internal(w, r, err)
		return
	}
	writeJSON(w, http.StatusCreated, acc)
}

func pathID(r *http.Request) (int64, bool) {
	id, err := strconv.ParseInt(r.PathValue("id"), 10, 64)
	return id, err == nil && id > 0
}

func (s *Server) getAccount(w http.ResponseWriter, r *http.Request) {
	id, ok := pathID(r)
	if !ok {
		writeError(w, http.StatusBadRequest, "account id must be a positive integer")
		return
	}
	acc, err := s.store.GetAccount(r.Context(), id)
	// Someone else's account gets the same 404 as a missing one, so ids
	// can't be probed to learn which accounts exist. (The course answers 401.)
	if errors.Is(err, db.ErrNotFound) || (err == nil && acc.Owner != caller(r).Username) {
		writeError(w, http.StatusNotFound, "account not found")
		return
	}
	if err != nil {
		s.internal(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, acc)
}

func (s *Server) listAccounts(w http.ResponseWriter, r *http.Request) {
	q := r.URL.Query()
	page, err1 := strconv.Atoi(q.Get("page_id"))
	size, err2 := strconv.Atoi(q.Get("page_size"))
	errs := fieldErrors{}
	errs.check(err1 == nil && page >= 1 && page <= 1_000_000, "page_id", "integer, at least 1")
	errs.check(err2 == nil && size >= 5 && size <= 10, "page_size", "integer from 5 to 10")
	if errs.respond(w) {
		return
	}
	accounts, err := s.store.ListAccounts(r.Context(), db.ListAccountsParams{
		Owner: caller(r).Username, Limit: int32(size), Offset: int32((page - 1) * size),
	})
	if err != nil {
		s.internal(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, accounts)
}

// ---- transfers

type transferRequest struct {
	FromAccountID int64  `json:"from_account_id"`
	ToAccountID   int64  `json:"to_account_id"`
	Amount        int64  `json:"amount"`
	Currency      string `json:"currency"`
}

// The largest single transfer: 1 billion in minor units. Mostly here so an
// amount can never get near int64 overflow in balance arithmetic.
const maxTransfer = 100_000_000_000

func (s *Server) createTransfer(w http.ResponseWriter, r *http.Request) {
	var req transferRequest
	if !decodeJSON(w, r, &req) {
		return
	}
	errs := fieldErrors{}
	errs.check(req.FromAccountID > 0, "from_account_id", "required")
	errs.check(req.ToAccountID > 0, "to_account_id", "required")
	errs.check(req.FromAccountID != req.ToAccountID, "to_account_id", "must differ from from_account_id")
	errs.check(req.Amount > 0 && req.Amount <= maxTransfer, "amount", "positive integer in minor units (cents)")
	errs.check(currencies[req.Currency], "currency", "one of USD, EUR, CAD")
	if errs.respond(w) {
		return
	}

	// Ownership is checked before anything else about the source account, so
	// someone else's account answers exactly like a missing one.
	from, err := s.store.GetAccount(r.Context(), req.FromAccountID)
	if errors.Is(err, db.ErrNotFound) || (err == nil && from.Owner != caller(r).Username) {
		writeError(w, http.StatusNotFound, "from account not found")
		return
	}
	if err != nil {
		s.internal(w, r, err)
		return
	}
	if from.Currency != req.Currency {
		currencyMismatch(w, "from_account_id", "your account is in "+from.Currency)
		return
	}
	// The payee is somebody else's account: say whether it can take this
	// currency, but not what currency it does hold.
	to, err := s.store.GetAccount(r.Context(), req.ToAccountID)
	if errors.Is(err, db.ErrNotFound) {
		writeError(w, http.StatusNotFound, "to account not found")
		return
	}
	if err != nil {
		s.internal(w, r, err)
		return
	}
	if to.Currency != req.Currency {
		currencyMismatch(w, "to_account_id", "account does not hold "+req.Currency)
		return
	}

	res, err := s.store.TransferTx(r.Context(), db.TransferTxParams{
		FromAccountID: req.FromAccountID, ToAccountID: req.ToAccountID, Amount: req.Amount,
	})
	switch {
	case errors.Is(err, db.ErrInsufficientFunds):
		writeError(w, http.StatusUnprocessableEntity, "insufficient funds")
	case errors.Is(err, db.ErrNotFound):
		writeError(w, http.StatusNotFound, "account not found")
	case err != nil:
		s.internal(w, r, err)
	default:
		// The payee's new balance is not the payer's business, so only the
		// payer's side goes back.
		writeJSON(w, http.StatusCreated, transferResponse{
			Transfer: res.Transfer, FromAccount: res.FromAccount, FromEntry: res.FromEntry,
		})
	}
}

type transferResponse struct {
	Transfer    db.Transfer `json:"transfer"`
	FromAccount db.Account  `json:"from_account"`
	FromEntry   db.Entry    `json:"from_entry"`
}

func currencyMismatch(w http.ResponseWriter, field, msg string) {
	writeJSON(w, http.StatusUnprocessableEntity, errorBody{Error: "currency mismatch", Fields: map[string]string{field: msg}})
}

func (s *Server) internal(w http.ResponseWriter, r *http.Request, err error) {
	s.log.Error("internal error", "path", r.URL.Path, "err", err)
	writeError(w, http.StatusInternalServerError, "internal error")
}
