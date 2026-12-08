# Learning: a blog in pure PHP (posts, comments, login, admin area)

**Source:** "Make Your Own Blog (in Pure PHP)" from I ❤ PHP
([ilovephp.jondh.me.uk](http://ilovephp.jondh.me.uk/en/tutorial/make-your-own-blog)), listed in the PHP section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial site couldn't be reached from the build environment (its DNS name didn't resolve and the proxy
refused HTTPS). So this follows the tutorial's well-known outline: SQLite with PDO, a post list, single posts
with comments, login, then post editing and an admin list. It does not follow the tutorial's text or code.
The app has **no framework and no Composer dependencies**. Composer is only used to install PHPUnit for the tests.

> Written by the daily-project routine (Claude), not by the repo owner.

![A post page: escaped comment HTML, and a javascript: website rejected with the form refilled](docs/post.png)

## What it does

| Page | Who | What |
|------|-----|------|
| `/` | everyone | Newest posts first, with excerpts and comment counts |
| `/view-post.php?post_id=N` | everyone | The post, its comments, and a comment form (name, optional website, text) |
| `/login.php`, `/logout.php` | admin | Session login; logout is a POST |
| `/edit-post.php[?post_id=N]` | admin | Write a new post or edit one |
| `/list-posts.php` | admin | Table of all posts with Edit / Delete |
| `/delete-post.php`, `/delete-comment.php` | admin | POST-only deletes |

## Run it

You need PHP 8.2+ with `pdo_sqlite` (it's on by default in most builds).

```sh
php bin/install.php              # creates data/blog.sqlite and prints a one-time admin password
php -S 127.0.0.1:8000 -t public  # open http://127.0.0.1:8000
```

Options: `BLOG_DB=/path/to/blog.sqlite` puts the database somewhere else. `BLOG_ADMIN_USER` and
`BLOG_ADMIN_PASSWORD` set the login instead of the generated one (passwords need 10+ characters).

Tests:

```sh
composer install
vendor/bin/phpunit               # 53 tests, ~2 s
```

**Windows 11 (PowerShell):** `winget install PHP.PHP.8.3` (or `scoop install php`), then make sure
`extension=pdo_sqlite` is uncommented in `php.ini`. Then run `php bin\install.php` and
`php -S 127.0.0.1:8000 -t public`. To set a variable, use `$env:BLOG_DB="C:\blog\blog.sqlite"`.
I only tested this on Linux.

## Layout

```
bin/install.php        schema + admin user + two sample posts (CLI only)
public/*.php           one file per page, like the tutorial (php -S serves this folder)
public/style.css
src/                   Blog\ classes, loaded by a 10-line autoloader (src/bootstrap.php)
  Database.php         PDO connection, pragmas, schema
  PostRepository.php   CommentRepository.php   UserRepository.php
  Validator.php        Html.php (escaping, paragraphs, excerpts)
  Session.php          login state, CSRF token, flash messages
  App.php              shared page glue: headers, render, redirect, guards
templates/*.php        plain PHP templates inside one layout
tests/Unit             repositories, validation, HTML helpers (in-memory SQLite)
tests/Http             starts a real `php -S` on a free port and drives it with curl
```

## What I learned building it

**1. SQLite ignores foreign keys unless you ask, on every connection.** The schema says
`comment.post_id REFERENCES post(id) ON DELETE CASCADE`. But SQLite turns `PRAGMA foreign_keys` off for
each new connection, so without that one line, deleting a post silently left its comments behind as
orphans. `Database::connect()` turns it on, and a test deletes a post and counts the comments. Switching the
pragma off makes 3 tests fail.

**2. Escaping is per context, and an `href` needs more than escaping.** Everything printed goes through
`Html::e()` (`htmlspecialchars` with `ENT_QUOTES | ENT_SUBSTITUTE`, so single quotes and broken UTF-8
are handled too). But a commenter's website ends up in `<a href="...">`, and `javascript:alert(1)` has
nothing in it to escape. So the validator only accepts `http`/`https` URLs that have a host. The test cases
include `javascript://example.com/%0Aalert(1)`, which passes PHP's `FILTER_VALIDATE_URL` and is only caught
by the scheme check.

**3. Turning text into HTML: escape first, add markup after.** `Html::paragraphs()` escapes the whole text,
then splits it on blank lines into `<p>` and turns single newlines into `<br>`. In that order, user text can
never add a tag. Doing it the other way round, or forgetting the escape, is exactly what one of the
deliberate-breakage checks below catches.

**4. Every form that changes something needs a CSRF token, logout included.** A session cookie goes along
with any request to the site, even one triggered by another site. So every POST carries a 64-hex-character
token stored in the session and compared with `hash_equals`. Deletes and logout only accept POST
(a GET gets `405`), so an `<img src="/logout.php">` on someone else's page does nothing. The cookie is also
`HttpOnly` and `SameSite=Lax`.

**5. Login details that are easy to skip.**
- `session_regenerate_id(true)` on login, so a session id planted before login (session fixation) is useless.
  The HTTP test reads the cookie before and after logging in and checks that it changed.
- One error message for "no such user" and "wrong password". An unknown username still runs one
  `password_verify` against a dummy hash, so timing doesn't reveal which usernames exist either.
- `password_needs_rehash` on a successful login quietly upgrades old hashes (tested with a cost-4 bcrypt hash).

**6. Post/Redirect/Get.** After a successful form POST, the page answers `303 See Other`. Refreshing then
doesn't submit the comment twice, and a flash message in the session says it worked. When validation fails,
the page re-renders with `422` and the form keeps what was typed.

**7. Testing a "page per file" PHP app over real HTTP.** The pages call `header()` and `exit`, which are
awkward to unit-test. So `tests/Http/Server.php` installs a throwaway database, starts `php -S` on a free port
with `BLOG_DB` in its environment, and a small curl client with a cookie jar acts as the browser. Those 16
tests cover the whole flow: comment, bad comment, missing CSRF token, login, create/edit/delete,
deleting a comment through the wrong post id, logout, and an uninstalled blog (`503`).

### Making sure the tests can fail

I broke the code on purpose four ways and re-ran the suite. All four went red:

| Sabotage | Result |
|---|---|
| `PRAGMA foreign_keys = OFF` | 3 failures |
| remove `session_regenerate_id` on login | 1 failure |
| allow the `javascript:` scheme in websites | 1 failure |
| stop escaping inside `Html::paragraphs()` | 3 failures |

I also clicked through it in headless Chromium: the screenshot above, plus a 390 px phone width with no
sideways scrolling (`docs/home-mobile.png`).

## Where it differs from the tutorial

- **Install from the command line, not a web page.** A web installer stays reachable until someone deletes
  it. `bin/install.php` refuses to run twice and prints the generated password once.
- **Repository classes and templates** instead of SQL and HTML mixed in each page. Each page in `public/` is
  10–50 lines of request handling.
- **CSRF tokens, security headers (a CSP of `default-src 'self'`, `X-Frame-Options`, `nosniff`), and
  website-scheme validation.** The original covers these lightly, if at all.

## Try next

- Markdown in posts, using a sanitiser, not a bare `str_replace`.
- Comment moderation: new comments hidden until approved, plus a honeypot field against spam bots.
- Pagination on the home page (`LIMIT`/`OFFSET`, or better, keyset on `created_at, id`).
- A login rate limit (failed attempts per IP and username, in a table).
