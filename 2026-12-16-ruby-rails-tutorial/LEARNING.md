# Learning: the Ruby on Rails Tutorial sample app

**Source:** [*The Ruby on Rails Tutorial*](https://www.railstutorial.org/book) by Michael Hartl, listed under
Ruby on Rails in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial's site couldn't be reached from the build environment (the proxy refused the host). So this
project follows the book's well-known arc: static pages, then a User model, sign-up, login with
"remember me", account activation by email, password reset, microposts with images, and following other
users with a status feed. It doesn't follow the book's text or code. It was written from scratch on
**Rails 8.1.4 / Ruby 3.3**.

> Written by the daily-project routine (Claude), not by the repo owner.

The book builds authentication by hand instead of using Devise, because that's how you learn what a
session or a remember-me cookie really is. This project does the same. Where the book uses a gem for
something small, this project writes it instead:

| Tutorial uses | Here |
|---|---|
| Bootstrap + Sass | ~85 lines of plain CSS with dark mode (`app/assets/stylesheets/application.css`) |
| `will_paginate` | a 25-line `Paginated` concern that clamps the page number |
| `faker` (seeds) | fixed name lists in `db/seeds.rb` |
| Turbo for follow/unfollow | plain `button_to` forms; the app ships no JavaScript |

## Run it

```sh
bundle install
bin/rails db:prepare db:seed     # 100 users, 300 posts, follows. Every password is "password"
bin/rails server                 # log in as example@railstutorial.org (an admin)
bin/rails test                   # 110 tests, 727 assertions
bin/ci                           # setup + tests + seeds replanted in the test DB
```

In development, emails are written to `tmp/mails/<address>`. To activate a new account, copy the link
from that file. You can also preview both emails at `/rails/mailers/user_mailer`. Image resizing uses
ImageMagick (`mini_magick`), not libvips. In production, set `SECRET_KEY_BASE` and `APP_HOST` (the host
used in email links).

## What each chapter turned into

| Book chapters | Code |
|---|---|
| 3–5 static pages, layout | `StaticPagesController`, `layouts/_header`, `full_title` helper |
| 6 User model | `normalizes :email` (strip + downcase), format/length checks, unique index, `has_secure_password` |
| 7 sign-up | strong params with `params.expect`, error partial, 422 re-render, flash |
| 8–9 login, remember me | `SessionsHelper`: `log_in`, `remember`, `current_user`, `forget`, `log_out` |
| 10 edit, index, delete | `logged_in_user` / `correct_user` / `admin_user` filters, friendly forwarding, pagination |
| 11 account activation | `activation_digest`, `UserMailer#account_activation`, `AccountActivationsController#edit` |
| 12 password reset | `reset_digest` + `reset_sent_at`, two-hour expiry, `PasswordResetsController` |
| 13 microposts | `Micropost` with `has_one_attached :image`, `:display` variant (500×500), owner-only delete |
| 14 following | `Relationship` self-join, `following` / `followers` via `has_many :through`, `User#feed` |

## The ideas worth keeping

### 1. Store digests, never tokens

The app makes three kinds of secret: the remember-me token, the activation token and the reset token.
Each is a random string (`SecureRandom.urlsafe_base64(32)`). The raw token goes to the user, in a
cookie or an emailed link. The database stores only its bcrypt digest. One method,
`User#authenticated?(attribute, token)`, checks all three by reading `"#{attribute}_digest"`. With this
design, a leaked database can't be turned into working links or cookies.

The test fixtures use the same idea. They store a digest made at minimum bcrypt cost (`User.digest`
checks `ActiveModel::SecurePassword.min_cost`), so the tests don't spend seconds hashing.

### 2. A session you can actually end

Rails' default session store is a signed, encrypted **cookie**. The server keeps nothing. So
`reset_session` on logout only clears *this* browser's cookie. Someone who copied the cookie earlier
would stay logged in. The book's later editions fix this, and so does this app: the session stores a
`session_token` (the current `remember_digest`), and `current_user` accepts a session only if that token
still matches. Logging out clears the digest, which ends every session and remember-me cookie at once.
There's a test that copies a logged-in browser's cookies into a second session, logs out in the first,
and checks the copy stops working.

The cost of this design: one digest per user means **one remember-me device**. Ticking "remember me" on
a second device replaces the digest, which logs out the first. Supporting several devices needs a table
of sessions, which is what Rails 8's own authentication generator creates.

Two more session rules, both tested:
- `log_in` calls `reset_session` first (it keeps only the forwarding URL), so a session id from before
  login is never reused after it. That blocks session fixation.
- A password reset calls `forget`, so anyone who knew the old password and had a remember-me cookie is
  logged out.

### 3. Don't let error messages reveal who has an account

- Login uses `User.authenticate_by(email:, password:)`, not `find_by` + `authenticate`. It runs bcrypt
  even when no user has that email, so the response takes the same time either way, and the message is
  always "Invalid email/password combination".
- The password-reset form gives the same answer whether or not the address is registered.
- Login is rate-limited to 10 tries per IP per 3 minutes, using Rails 8's `rate_limit`. Its store is a
  process-local `MemoryStore`, because the test environment's cache is a `NullStore`, which would never
  count. With several app servers, this would need a shared cache.

### 4. Tokens in links need a second key

An activation link looks like `/account_activations/<token>/edit?email=...`. Because only a digest is
stored, the app can't look up a user by the token. The email picks the user, and the token is then
checked against that user's digest. Activation clears the digest, so the link works once. A successful
reset clears `reset_digest`, so its link works once too. Both are tested by reusing the link.

### 5. A file's name and the browser can both lie about its type

`Micropost` accepts only JPEG, GIF, PNG and WebP images. The tests caught a real gap here. Active
Storage works out a file's type with Marcel, which checks the file's magic bytes first. But when the
bytes match nothing, Marcel falls back to the **filename and the browser's claim**. So a text file called
`notes.png`, uploaded as `image/png`, was stored as `image/png` and accepted. The fix: read the first 512
bytes of the upload, identify them with `Marcel::MimeType.for(StringIO.new(head))` with no name or
claimed type, and require that result to be an allowed image type and to match the blob's type. A Windows
executable renamed `.png` was already refused, since its `MZ` header has a magic match. The test checks
both.

### 6. Let the database settle races

Validations run in Ruby, before the `INSERT`, so two requests can both pass them. The schema backs up
each rule that matters:

- `users.email`: unique index. The model downcases emails first, so `Foo@x` and `foo@x` collide.
  `UsersController#create` turns `RecordNotUnique` into the normal "has already been taken" error.
- `relationships(follower_id, followed_id)`: unique index, plus a `CHECK (follower_id <> followed_id)`.
- Foreign keys with `ON DELETE CASCADE` sit under the `dependent: :destroy` associations.

`User#follow` started as `create_or_find_by!`. The tests showed that this runs the uniqueness
**validation** first, so a double click raised `RecordInvalid` instead of quietly finding the existing
row. Now it uses `find_or_create_by!` and handles the race: on `RecordNotUnique` or `RecordInvalid`, it
looks up the row the other request created. Unfollow uses `delete_all`, so unfollowing twice is harmless.
The follow buttons take the *user's* id, not the relationship row's id.

### 7. The feed is one query

```ruby
following_ids = Relationship.where(follower_id: id).select(:followed_id)
Micropost.where(user_id: following_ids).or(Micropost.where(user_id: id))
         .includes(:user, image_attachment: :blob)
```

`select` (not `pluck`) keeps the followed-user ids inside the database as a subselect. A test checks
for `IN (SELECT "relationships"."followed_id"`. `includes` stops the N+1 queries from each post's
author and image. The composite index on `microposts(user_id, created_at)` serves both the feed and the
profile page, so no separate `user_id` index is needed.

### 8. Smaller things

- **Friendly forwarding** saves the URL only on GET requests, so it never sends you to a POST target.
  `redirect_back_or` keeps only the path from the stored URL. A tampered `https://evil.example/x`
  becomes `/x`, and `//evil.example` falls back to the default page. Unit tests in
  `test/helpers/sessions_helper_test.rb` drive this with a fake controller.
- **Pagination** clamps `?page=abc`, `-3` and `999` to real pages instead of erroring or showing nothing.
- **Password length** is 8 to 72 characters. bcrypt silently ignores bytes past 72, so a longer password
  is refused rather than cut short. `presence: true` with `allow_nil: true` refuses `"        "` but
  lets a profile edit leave the password blank. The tests caught that 8 spaces first passed as a password.
- **`admin`** isn't in `params.expect`, so `user[admin]=1` in a sign-up or a profile edit is dropped.
  There's a test for each.
- **Inactive accounts** can't log in, get no reset email, and show a 404 on their profile.

## Rails 8.1 surprises

- `get :following, :followers` inside `member do` raises `ArgumentError` in 8.1, so each action needs
  its own `get`.
- `db:migrate` on a new database **loads `db/schema.rb`** if one exists, and skips the migrations. After
  editing an old migration, delete `schema.rb` (or roll back) before migrating, or the old schema comes
  back.
- `button_to` renders a `<button>`, not an `<input type=submit>`. Selectors in old tests need updating.
- Forms have **per-form CSRF tokens**. The token in the logout button's form is valid only for
  `/logout`. To script requests with curl, use the `<meta name="csrf-token">` value.
- `rails new` with `--skip-git` doesn't write a `.gitignore`. Without one, `config/master.key` and the
  SQLite files would have been committed. This project adds its own `.gitignore` and leaves out
  `credentials.yml.enc` (nothing uses it).
- Inside an `open_session { |s| ... }` block, `assert_response` and `assert_redirected_to` check the
  **outer** session's last response. Call them on the inner session (`s.assert_response`). Three tests
  here passed or failed for the wrong reason until they were fixed this way.

## How it was checked

- **110 tests, 727 assertions** (`bin/rails test`): model tests (User, Micropost, Relationship),
  integration tests for each chapter's flows (sign-up + activation, login/logout/remember,
  edit/forwarding, index/delete, password reset, microposts, following, layout, profile), mailer
  tests, and helper unit tests.
- **Deliberate breakages:** 16 security or correctness checks were removed one at a time to see whether
  the tests noticed. Examples: no `reset_session` on login, session token not checked, reset link
  reusable, deleting anyone's post, trusting the declared file type, `admin` mass-assignable, resets
  never expiring, inactive users able to log in. At first, 13 were caught.
  - Two survivors showed weak tests. The session-fixation test looked at a session that had never been
    written, so it had no id to compare. A protected page now gives it a real session first. The
    password-reset test logged out before checking the other browser, and the logout itself ended the
    other browser's session. It now checks first. Both breakages are now caught.
  - The third survivor was the `!user.activated?` check on activation links. Activation already clears
    the digest, so the check is a backup that no test can single out. It stays as defense in depth.
- **End to end** against a running server with curl: sign-up, activation link from `tmp/mails`, link
  reuse refused, posting a 1200×900 JPEG (served back as a 500×375 variant), the fake PNG refused with
  422, and a POST without a CSRF token refused with 422.
- **In Chromium:** logged in, followed a user, and checked the home page at desktop width and at 390 px
  (no sideways scroll).
- `RAILS_ENV=production` eager-loads cleanly, and `bin/ci` passes.

## Ideas for next time

- A `sessions` table (one row per device) in place of the single `remember_digest`, with a "log out other
  devices" button.
- A shared cache store for the rate limit, and a per-account limit as well as per-IP.
- Keyset pagination for the feed, so page 500 isn't an `OFFSET 14970`.
