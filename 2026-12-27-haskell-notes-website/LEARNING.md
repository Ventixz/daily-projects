# Learning: a notes website in Haskell

**Source:** "Making a Website with Haskell" by Aditya Bhargava
(<http://adit.io/posts/2013-04-15-making-a-website-with-haskell.html>), listed under Haskell in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning),
which marks it as outdated. I couldn't reach the page from the build machine. I used the libraries I remember
it being built on (Scotty for requests, Blaze for HTML, Persistent for the database) and wrote my own code. It
also used Clay for CSS, which wasn't available here, so there's a small typed CSS module instead.

> Written by the daily-project routine (Claude), not by the repo owner.

![A note, seen by its owner](example/note.png)

<img src="example/phone-dark.png" width="260" alt="The list of notes on a phone in dark mode">

## What it is

A small website for one person's notes. Anyone can read what's published. The owner logs in to write, tag,
edit and delete, and drafts stay hidden from everyone else. Notes are written in a small Markdown. There's no
JavaScript.

## Run it

On Ubuntu 24.04 the libraries come from `apt`:

```sh
sudo apt install ghc libghc-scotty-dev libghc-blaze-html-dev libghc-persistent-sqlite-dev \
  libghc-persistent-template-dev libghc-wai-extra-dev libghc-cryptonite-dev libghc-cookie-dev \
  libghc-hspec-dev libghc-quickcheck2-dev
make build
./bin/notes set-password
./bin/notes serve              # http://localhost:3000
make test                      # 52 tests, about a second once compiled
```

`NOTES_NAME` sets the site's name and `NOTES_DB` the database file. Behind an HTTPS proxy, add `--https`.
There's also a `notes-website.cabal` for other systems. I built and tested it with GHC 9.4 against the Ubuntu
packages, not with packages downloaded from Hackage.

## Where to start reading

| File | What it does |
|---|---|
| `src/Types.hs` | values that can only be made through a check |
| `src/Route.hs` | every address on the site, as one type |
| `src/Markdown.hs` | text to tree, tree to HTML |
| `src/Css.hs`, `src/Style.hs` | typed CSS, and the stylesheet |
| `src/Model.hs` | tables and queries |
| `src/Auth.hs` | passwords, sessions, forged forms |
| `src/Views.hs` | the pages |
| `src/App.hs` | requests to responses |

## What this project teaches

The theme is moving mistakes from run time to compile time.

### 1. Addresses as a type

Most sites build links by gluing strings together. Here every address is a value:

```haskell
data Route = Index PageNo | ShowNote Slug | EditNote Slug | Login (Maybe Route) | ...
```

`renderRoute` writes the address and `parseRoute` reads it. This pays off in three ways:

- A link to a page that doesn't exist doesn't compile.
- Adding a route makes the compiler warn at every `case` that doesn't handle it yet.
- One test with random routes checks that reading undoes writing.

There's a bonus. After login you're sent on to `?next=...`, a classic hole: a crafted link can send people to a
fake site. Here `next` is parsed into a `Route`, and no `Route` means "another website".

### 2. Check once, then carry the proof

`Slug`, `Tag`, `PageNo` and `SafeUrl` don't export their constructors. The only way to get one is a function
such as `mkSlug :: Text -> Maybe Slug`. Code that receives a `Slug` never has to check it again. This is often
called "parse, don't validate".

`SafeUrl` lists what's allowed (`https:`, `http:`, `mailto:`, our own paths) instead of what's forbidden.

### 3. Safe HTML by having no way to say unsafe HTML

The Markdown parser builds a tree, and the tree has no node for raw HTML. `<script>` in a note can only end up
as text. A property test feeds it 3,000 random mixes of awkward pieces and checks that only known tags come
out, correctly nested.

### 4. Parsing without getting slow

The simple way to handle `*` or `[` is to search ahead for its partner. With 100,000 brackets and no partner,
that means billions of steps. This parser goes through the text once and keeps a stack of open marks, never more
than three. A test gives it 16 kinds of hostile text, 100,000 characters each.

### 5. Say who's asking in every query

Hiding drafts page by page works until someone adds a page and forgets. The functions that read notes all
take a `Viewer`, so forgetting is a type error. Visitors get exactly the same "Not found" for a draft as for
a note that never existed.

### 6. Two tabs, one note

If you edit a note in two tabs, the second save would silently wipe out the first. Each form remembers the
version it started from, and the update only applies if that's still the version:

```sql
UPDATE note SET ... WHERE id = ? AND version = ?
```

If no row changed, you get your text back with an explanation. The same happens if the note was deleted.

### 7. Forged forms

Another website can contain a form that posts to yours, and the browser may attach your login cookie.
Browsers now say where a form came from in the `Sec-Fetch-Site` header, and page scripts can't fake it. Checking
that replaces hidden tokens in every form.

The cookie's `SameSite` setting isn't enough alone: a page on the same host but another port counts as the
"same site", so it does get the cookie. I tried this in Chromium, and the header check refused the form.

### 8. Colours with jobs

The stylesheet never names a colour, only a job such as `Muted` or `Danger`. Dark mode is then just a second
column in one table. Since colours are values, a test can work out the contrast of every text and background
pair and fail if one is hard to read. Class names are a type too, so a typo in one doesn't compile.

## Mistakes along the way

- **A test that couldn't fail.** One test checks that a copied cookie stops working after logout. It passed even
  with that code removed, because the test browser's own emptied cookie was replacing the copied one.
- **`<textarea>` eats a newline.** HTML drops the first line break inside it, so a note starting with a blank line
  would lose one on every edit. The page now adds an extra one.
- **An empty path.** `GET http://host` is legal, has no `/` at all, and gave "Not found" instead of the home
  page. The test tools happened to send exactly that.
- **Logged out while writing.** Redirecting a save to the login page would throw the text away. It now stops and
  explains how to keep it.

## Deliberate breakages

I broke the code in 46 ways, one at a time, and ran the tests on each. The first run missed 7. Two of those
were code that did nothing, which I deleted. The other 5 needed new or better tests, and all 44 that still apply
are now caught.

## Limits

- One owner, and no image uploads or search.
- After 10 wrong passwords in 15 minutes, login is blocked for everyone, the owner included.
- One database connection, so requests queue. That's plenty for a personal site, not for a busy one.
- A request with neither `Sec-Fetch-Site` nor `Origin` is let through, so very old browsers aren't protected
  from forged forms.
- The Markdown is a small subset: no images, tables or nested lists.
- Tested on Linux with Chromium only.

## Things I'd do next

- An Atom feed, with its address as one more `Route`.
- Links between notes, with a list of what links here.
- Search, using SQLite's full-text index.
