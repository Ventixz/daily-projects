# Learning: a blog in pure PHP (PDO, SQLite, sessions, CSRF, no framework)

**Source:** "Make Your Own Blog (in Pure PHP)" from ilovephp.jondh.me.uk ("I ♥ PHP"), listed in the PHP section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial site couldn't be reached from the build environment (the proxy refused the host), so this project
follows the tutorial's outline: a blog on PDO and SQLite with posts, comments, a login and an admin area. It
doesn't follow the tutorial's text or code. Everything here was written from scratch on **PHP 8.3 with no
Composer packages and no framework**.

> Written by the daily-project routine (Claude), not by the repo owner.

![A post with an escaped comment, and the comment form refusing a javascript: link](docs/post.png)

## What it does

- **Visitors** see posts on the home page, newest first, five to a page, each with its comment count. They can
  open a post and leave a comment with a name, an optional website and the comment text.
- **The author** logs in to write, edit and delete posts, and to delete comments. An "All posts" table shows
  every post and how many comments it has.
- `bin/install.php` creates the database, the author account and a welcome post.

## Run it

You need PHP 8.1+ with `pdo_sqlite` (it ships with PHP on Windows; turn it on in `php.ini`). Nothing else.

```sh
php bin/install.php admin 'choose-a-long-password'     # or leave out the password to get a random one printed
php -S 127.0.0.1:8000 -t public public/index.php       # http://127.0.0.1:8000, log in at /login
php tests/run.php                                      # 24 tests, 158 checks, ~2.5 s
php tests/run.php comments                             # only the tests whose name contains "comments"
```

`BLOG_DB=/path/blog.sqlite` changes where the database lives (default `data/blog.sqlite`, which git ignores).
`BLOG_TITLE` renames the blog.

## Layout

| File | What it holds |
|---|---|
| `public/index.php` | Front controller. Starts the session with safe cookie flags, builds a `Request`, calls `App`, sends the `Response`. Hands static files back to the built-in server. |
| `src/App.php` | Routes and controllers as one function: `handle(Request, &$session): Response`. Also CSRF checks, the login guard, security headers and error pages. |
| `src/Posts.php`, `src/Comments.php`, `src/Users.php` | Validation and SQL for each table. Every query is a prepared statement. |
| `src/Db.php` | Opens SQLite, turns foreign keys on, creates the schema. |
| `src/View.php`, `templates/` | Plain PHP templates inside a layout. `src/helpers.php` has `e()` (escaping), `paragraphs()`, `excerpt()` and `nice_date()`. |
| `bin/install.php` | One-time setup. Refuses to run over an existing database and makes the file readable only by its owner (mode 0600). |
| `tests/run.php` | Test runner with no framework. Unit tests, request tests through `App::handle`, and one end-to-end test that runs the install script, starts `php -S` and logs in with real cookies over curl. |

## What I learned

**1. Escape when you print, not when you save.** The database stores exactly what was typed. Every value
passes through `e()` (`htmlspecialchars` with `ENT_QUOTES | ENT_SUBSTITUTE`) when a template prints it. If you
escape on input instead, you end up with `&amp;amp;` after the first edit, and the same text can't safely go
into a JSON API or an email later. `paragraphs()` escapes *first* and only then adds `<p>` and `<br>`. If you
do it the other way round, you escape your own markup, or let the visitor's markup through.

**2. Escaping isn't enough for URLs.** A commenter's website ends up in `href="..."`. `e()` stops them breaking
out of the attribute, but `javascript:alert(1)` doesn't need to break out of anything: it becomes a link that
runs code. And `filter_var($url, FILTER_VALIDATE_URL)` accepts it as a valid URL. The fix is an allowlist of
schemes (`http`, `https`). The links also get `rel="nofollow ugc"`, so spam comments don't pass on search ranking.

**3. Prepared statements, and one PDO setting worth knowing.** All SQL uses placeholders, and a test stores
`x'); DROP TABLE posts; --` as a title to show it's just text. Setting `ATTR_EMULATE_PREPARES => false` makes
PDO use real server-side prepares. `LIMIT :lim` also needs `bindValue(..., PDO::PARAM_INT)`, or the number is
quoted as a string.

**4. SQLite ignores foreign keys unless you ask.** `ON DELETE CASCADE` in the schema does nothing until each
connection runs `PRAGMA foreign_keys = ON`. Without it, deleting a post leaves its comments behind as orphans.
I checked the test by deleting that line on purpose: the cascade test fails, and so does the one that refuses a
comment on a post that doesn't exist.

**5. CSRF: why every form has a hidden token.** The browser sends cookies with any POST to your site,
including one made by a form on someone else's page. Every POST here has to include a random token that is
kept in the session, and the check uses `hash_equals` (a comparison that takes the same time whether or not
the strings match). That covers the login form, which stops another site logging you in to *its* account, and
logout too: logout is a POST form rather than a link, so an `<img src="/logout">` can't sign you out.
`SameSite=Lax` cookies are a second layer behind the token, not a replacement for it.

**6. Session hygiene at login.** On a successful login the app asks for `session_regenerate_id(true)`
(session fixation: an attacker who planted a session id before you logged in doesn't get to share your
logged-in session) and rotates the CSRF token. `session.use_strict_mode` makes PHP refuse session ids it didn't
create. The cookie is `HttpOnly`, and `Secure` when served over HTTPS. The end-to-end test reads the cookie jar
to confirm the session id really changes.

**7. Login failures should all look the same, and cost the same.** An unknown user, a wrong password, a disabled
account and a locked account all get the same message and status. If the username doesn't exist, the code still
runs `password_verify` against a dummy hash, so the response doesn't come back faster and give that away. After
5 failures in 15 minutes the username is locked; the clock is passed in, so the test can move time forward
instead of sleeping. Old bcrypt hashes are upgraded with `password_needs_rehash` the next time that user logs in.

**8. Post/Redirect/Get and keeping what the visitor typed.** After a valid comment the app answers
`303 See Other` and points to `/post/N#comment-M`. Refreshing that page doesn't post the comment again. An
invalid comment is *not* redirected. The page is shown again with status 422, the visitor's text still in
the fields and a message next to each bad field.

**9. The open redirect hiding in `?next=`.** "Send me back where I was after login" is a redirect to a URL
the user controls. `//evil.example` and `/\evil.example` both look like local paths, but browsers treat them
as other hosts. `safeNext()` only accepts a single leading `/`, with no backslashes and no control characters.

**10. Writing the app as a function makes it easy to test.** `App::handle(Request, &$session): Response` never
touches `$_POST`, `header()` or `session_*` directly. `public/index.php` does that in about 30 lines. So most
tests are plain function calls with a fake session array: 23 of the 24 tests need no server. To make sure the
tests could actually fail, I removed three of the protections one at a time (the foreign-keys pragma, the URL
scheme allowlist, the `//` check). Each time the matching tests failed.

## Not covered

Markdown in posts, an RSS feed, more than one author with different roles, and image uploads. The tutorial's
later chapters cover some of these. Deploying it means putting the app behind a real web server, such as
nginx with php-fpm, with `public/` as the document root, so `data/` and `src/` can't be fetched over HTTP.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Built after the outline of [Make Your Own Blog (in Pure PHP)](http://ilovephp.jondh.me.uk/en/tutorial/make-your-own-blog) from ilovephp.jondh.me.uk.
