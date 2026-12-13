# Learning: a to-do list app in Django, built test-first

**Source:** "Build a Todo List with Django and Test-Driven Development", the book *Test-Driven Development with
Python* by Harry Percival (free online at obeythetestinggoat.com). It's listed in the Python section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The book's site couldn't be reached from the build environment (the proxy refused the host). So this project
follows the book's well-known arc: a to-do list with a unique URL per list, validation, duplicate checks, a
little JavaScript, login by emailed link, and "My lists". It doesn't follow the book's text or code.
Everything here was written from scratch on **Python 3.13 and Django 6.1**.

> Written by the daily-project routine (Claude), not by the repo owner.

![A list seen by its owner: a duplicate item refused, the share form, and who it's shared with](docs/list.png)

## What it does

- **Anyone** can start a list from the home page without an account. Each list gets its own URL, and anyone
  with that URL can see and add to it. The page says so.
- **Items** are numbered. An empty item ("You can't have an empty list item") or a repeat of an item already
  on the list ("You've already got this in your list") is refused. The text stays in the box, and the error
  goes away as soon as you start typing.
- **Log in** by typing your email. You get a link that works once, for 15 minutes. There are no passwords.
- **Lists started while logged in** belong to you. They're private: anyone else gets a 404. They show up under
  "My lists", named after their first item.
- **Sharing:** the owner can share a list with any email address. That person sees it under "Lists shared with
  me" and can add items, but can't share it further.
- **Log out on every device** ends all your sessions at once.

## Run it

You need Python 3.12+.

```sh
python -m venv .venv && . .venv/bin/activate     # Windows: .venv\Scripts\activate
pip install -r requirements.txt
python manage.py migrate
python manage.py runserver                        # http://127.0.0.1:8000
```

Login emails are printed in the terminal that runs `runserver`. Copy the link from there. Set
`DJANGO_EMAIL_HOST` (plus `DJANGO_EMAIL_USER` and `DJANGO_EMAIL_PASSWORD`) to send real email through SMTP. For a
real server, set `DJANGO_DEBUG=0`, `DJANGO_SECRET_KEY` and `DJANGO_ALLOWED_HOSTS`. `superlists/settings.py` lists
every variable.

```sh
python manage.py test lists accounts              # 94 unit tests, ~0.4 s
playwright install chromium                       # once, for the browser tests
python manage.py test                             # + 13 browser tests in real Chromium, ~12 s
```

## Layout

| Path | What it holds |
|---|---|
| `superlists/` | Settings and the root URL list. All secrets and host names come from environment variables. |
| `lists/models.py` | `List` (UUID id, optional owner, `shared_with`) and `Item` (text, unique per list). `List.can_be_seen_by(user)` is the one access rule. |
| `lists/forms.py` | `ItemForm`, plus `NewListForm` (creates list and first item in one transaction) and `ExistingListItemForm` (adds the duplicate check). |
| `lists/views.py` | Home page, new list, view/add to a list, share, my lists. |
| `lists/templates/`, `lists/static/` | One base layout, three pages, hand-written CSS with a dark mode, and 10 lines of JavaScript. |
| `accounts/models.py` | `User` (just an email) and `Token` (stores only a hash of the login secret). |
| `accounts/authentication.py` | The auth backend: turns a login secret into a user, once. |
| `accounts/views.py` | Send the login email, confirm and log in, log out. |
| `*/tests/` | Unit tests: models, forms, views, the auth backend. They go through Django's test client and don't need a browser. |
| `functional_tests/` | Browser tests. Each one is a user story ("Edith starts a list...") run in Chromium against a live server. |

## What I learned

**1. The functional test comes first, and it's written as a story.** The book's loop has two layers. First,
write a browser test that describes what a user does ("Edith types 'Buy peacock feathers' and hits Enter; the
page lists it"). Watch it fail. Then write unit tests and code, in small steps, until it passes. The browser
test says *what* the app should do. The unit tests pin down *how* each piece does it. The browser tests here
still read as stories: `test_sharing_a_list` has Edith share a list and Oni find it, in two separate browser
contexts, so they really are two people with two sets of cookies.

**2. Playwright made the book's `wait_for` helper unnecessary.** After a click, the browser test runs on while
the page is still loading. The book handles this with a hand-written retry loop around Selenium. Playwright's
`expect(...)` assertions already retry until they pass or time out, and `click()` waits for the element to be
there. The browser tests have no `sleep` and no retry helper. I didn't choose Playwright for that, though. The
installed ChromeDriver was version 147 and the browser was 158, and Selenium couldn't download a matching
driver. Two more surprises: the pip `playwright` package has to match the browser build that's installed. And
Playwright's sync API runs an event loop, so Django refuses ORM calls from that thread unless
`DJANGO_ALLOW_ASYNC_UNSAFE` is set (`functional_tests/base.py` explains why that's safe in a test).

**3. Unit tests for views should test behaviour, not lines.** `test_post_saves_to_existing_list_and_redirects`
creates *two* lists and posts to the second. With one list, code that ignored the URL and used "the first list"
would pass. Likewise, `test_uses_list_template_and_shows_only_that_lists_items` puts an item in another list and
checks it *doesn't* appear.

**4. A ModelForm skips a uniqueness check when the form doesn't include all of its fields.** `Item` has a
database rule: the same text can't appear twice in one list. `ExistingListItemForm` only has a `text` field, so
Django's own unique check leaves the `(list, text)` pair out, and a duplicate would crash with an
`IntegrityError`. The form overrides `validate_unique()` to look for the duplicate itself. Two identical
submissions can still both pass that check before either one saves. So the view also catches `IntegrityError`
and shows the same message. A unit test fakes that race with `mock.patch`.

**5. Post/Redirect/Get, and 422 for bad input.** A successful POST redirects, so reloading the page doesn't add
the item again (there's a browser test for that). A failed POST re-renders the page with the error and status
422 instead of redirecting. That way the typed text and the error are still there.

**6. Sequential ids make "anyone with the link" mean "anyone".** The book's lists are `/lists/1/`, `/lists/2/`,
... Lists made without logging in are readable by anyone with the URL, so anyone could read *all* of them by
counting. Here lists have random UUIDs (122 random bits), so a URL can't be guessed. Lists made while logged in
are private: anyone other than the owner and the people it's shared with gets a 404. It's a 404, not a 403, so
a stranger can't even confirm the list exists.

**7. A login link in an email is a password that you send in plain text.** So it should be:
- **Single-use.** The backend deletes the token row and checks that exactly one row was deleted. If two
  requests race with the same link, only one wins.
- **Short-lived.** 15 minutes (`LOGIN_TOKEN_MAX_AGE_SECONDS`). An expired token is used up too, not left
  lying around.
- **Stored as a hash.** The email holds a 43-character random secret. The database holds only its SHA-256.
  Someone who reads a database backup can't log in. A plain hash (no slow password hash) is fine here, because
  the secret is random and long, not something a person chose.
- **Spent by POST, not GET.** Mail scanners and link previews often fetch every URL in an email. If opening
  the link logged you in, a scanner would use up your single-use token first. So the link opens a page with a
  "Log me in" button, and only the POST (with Django's CSRF check) spends the token.
- **The same reply for everyone.** "Check your email" appears whether or not that address has been seen
  before, so the form can't be used to check who uses the site. A user row is only created when a link is
  actually used.
- **Built from a trusted host.** The link uses `request.build_absolute_uri()`, which trusts the `Host` header.
  That's safe only because `ALLOWED_HOSTS` is set, so Django rejects a forged host instead of emailing a link
  to an attacker's site.

**8. A custom user model needs less than you'd think, and one thing more.** `User` is an email primary key plus
the attributes Django's auth code reads (`USERNAME_FIELD`, `is_authenticated`, `is_active`, ...). Django 6
added one more: `login()` calls `user.get_session_auth_hash()`, and the first version crashed with an
`AttributeError`. Normally that hash comes from the password, so changing your password logs out your other
sessions. With no password, it's an HMAC of the email and a `session_generation` counter. Bumping the counter
is "log out on every device", and a test logs in two clients and checks that the second one gets logged out.

**9. Count queries, but don't pin the number.** "My lists" shows each list's name, which is its first item.
Without `prefetch_related("item_set")`, that's one extra query per list. Pinning the total with
`assertNumQueries(6)` failed straight away: the prefetch for shared lists only runs when there are some. The test
now counts queries with 1 list and with 6, and checks the number doesn't change. That's what matters.
`List.name` uses `item_set.all()` instead of `.first()`, because `.first()` adds an `ORDER BY` and skips the
prefetch cache.

**10. I broke things on purpose to see if the tests noticed.** Each of these changes made at least one test
fail: dropping the prefetch, letting a token work twice, skipping the expiry check, making every list public,
letting anyone share a list, removing the line of JavaScript that hides the error, logging in on GET, removing
the duplicate check, ignoring `session_generation`, and printing item text with `|safe`. The browser tests also
found a real bug in the "My lists" template during development: a text replacement had pasted the "log out on
every device" form in three times. Playwright refused the click because three buttons matched.

## Not covered

- **Deployment.** The book's later chapters deploy with Docker, a real web server and a CI pipeline. This
  project stops at environment-driven settings (`DJANGO_DEBUG=0` turns on secure cookies, HTTPS redirect and
  HSTS).
- **Rate limiting the login form.** Anyone can make the site send many emails to any address. A real site
  would limit requests per address and per IP.
- **Mocking outside-in.** The book has a chapter on designing views from the outside in, with mocks. These
  tests mostly use Django's real database (fast with SQLite) and `mock.patch` only to fake failures: an SMTP
  error, and the duplicate race.
- **Removing items, renaming lists, un-sharing.** None of these exist yet.
- **JavaScript unit tests.** The book tests its JavaScript with Jasmine. Here the 10 lines are tested through
  the browser test instead.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Built after the idea of [Test-Driven Development with Python](https://www.obeythetestinggoat.com/) by Harry
Percival.
