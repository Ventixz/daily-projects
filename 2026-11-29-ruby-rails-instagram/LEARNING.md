# Learning: Build Instagram From Scratch with Ruby on Rails

**Source:** "Let's Build Instagram with Ruby on Rails" (free edition), listed as
*Build Instagram From Scratch with Ruby on Rails* in the Ruby on Rails section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The book is a PDF hosted on Dropbox, and Dropbox could not be reached from the build
environment. So this project follows the **idea** of the book (a photo-sharing app with
uploads, captions, profiles, likes and comments) but **not** its text or code. The book
used Devise and Paperclip, which are both now retired or replaced. This version uses
what Rails 8.1 ships with instead: the built-in authentication generator and Active Storage.

> Written by the daily-project routine (Claude), not by the repo owner.

## What it is

**Photogram** is a small Instagram-style app:

- **Accounts.** Sign up, sign in and sign out, plus password reset, all from
  `bin/rails generate authentication`. Usernames are case-insensitive and appear in URLs
  (`/u/ada`).
- **Photo posts.** You upload a JPEG/PNG/GIF/WebP with a caption. Active Storage stores
  it, and libvips produces a square **320×320 thumbnail** for profile grids and a
  **≤1080px feed image**. It never upscales.
- **Feed.** All posts, newest first, 12 per page, with an "Older posts →" cursor.
- **Likes.** A heart toggle. Liking twice still counts once, even if two requests
  arrive at the same moment.
- **Comments.** The comment's author can delete it, and so can the photo's owner.
- **Hashtags and @mentions.** A `#tag` in a caption becomes a link to `/tags/tag`, and
  an `@name` becomes a link to that profile.
- **Profiles.** Avatar, bio and a 3-column grid of the user's posts. You can edit your own.

Plain server-rendered HTML with one hand-written CSS file (light and dark mode, works at
phone width). There's no JavaScript build and no CSS framework.

## Run it

Linux/macOS:

```bash
cd 2026-11-29-ruby-rails-instagram
bundle install
bin/rails db:setup        # creates the DB, runs migrations, loads demo data
bin/rails server          # http://localhost:3000, sign in as ada@example.com / password123
bin/rails test            # 49 tests
```

Windows 11 / PowerShell:

```powershell
winget install RubyInstallerTeam.RubyWithDevKit.3.3
# libvips is needed for thumbnails: download the "vips-dev-w64-all" zip from
# https://github.com/libvips/build-win64-mxe/releases, extract it, and add its bin\ to PATH.
cd 2026-11-29-ruby-rails-instagram
bundle install
ruby bin\rails db:setup
ruby bin\rails server
ruby bin\rails test
```

The app needs **libvips** (`apt install libvips42`, `brew install vips`) for the image
variants. Uploads and validation work without it, but thumbnails won't render.

## The concepts this project teaches

### 1. Never trust the uploaded file's name or Content-Type

`app/validators/image_validator.rb` checks `blob.content_type`. That is **not** the type
the browser sent. When Active Storage builds a blob, it sniffs the real type from the
file's bytes (using the Marcel gem). So an HTML file renamed to `cat.jpg` and uploaded
with `Content-Type: image/jpeg` is still detected as HTML and rejected. The test
`rejects a non-image even when it is named .jpg` proves this.

The validation runs **before** anything is written to storage. Rails 6+ uploads the
file only after the record saves. So a rejected upload leaves no stray files behind
(see the integration test `an invalid upload is rejected and nothing is stored`).

### 2. Image variants: process once, on demand

```ruby
has_one_attached :image do |a|
  a.variant :thumb, resize_to_fill:  [320, 320]   # crop to fill a square
  a.variant :feed,  resize_to_limit: [1080, 1080] # shrink to fit, never enlarge
end
```

`resize_to_fill` crops the image, so every cell in the profile grid is the same square.
`resize_to_limit` keeps the aspect ratio and won't blow up a small image (the 64×48
test fixture stays 64×48). Variants are made the first time they're requested, then
stored and reused.

### 3. Counter caches instead of COUNT(*) on every card

Each card shows "N likes · M comments". With `belongs_to :post, counter_cache: true`,
Rails keeps `posts.likes_count` and `posts.comments_count` up to date on every
create and destroy. The feed reads two integer columns, not 2 × 12 `COUNT(*)` queries.

### 4. Avoiding N+1 queries in a feed

- `Post.includes(:user, image_attachment: :blob)` loads authors and attachment rows in
  bulk.
- "Did *I* like this post?" is answered for the whole page in **one** query
  (`ApplicationController#liked_post_ids_for`). It returns a `Set` of post IDs, and each
  card checks `liked_ids.include?(post.id)`. The naive `current_user.liked?(post)` runs
  one query per card.

### 5. Keyset (cursor) pagination, not OFFSET

`Post.page_before(cursor)` asks for "the 12 newest posts with `id < cursor`" and fetches
13 rows, so it knows whether another page exists. With `OFFSET 12`, a new post shared
while you scroll pushes everything down by one, and page 2 repeats the last post of
page 1. The test `keyset pagination walks every post once…` adds a post between page
fetches and checks that every post is seen exactly once.

### 6. Let the database enforce uniqueness, and know when a validation gets in the way

- **Likes.** There's a model validation (`uniqueness: { scope: :post_id }`) and also a
  unique index on `[user_id, post_id]`. The validation alone has a race: two requests
  can both run its `SELECT`, both see nothing, and both `INSERT`. Only the index stops
  the second one. `LikesController#create` rescues `RecordNotUnique`, because liking
  is idempotent.
- **Tags.** `Tag.create_or_find_by!(name:)` tries the `INSERT` first and, if the unique
  index rejects it, reads the existing row. That is race-safe. **Gotcha found while
  building this:** with `validates :name, uniqueness: true` on `Tag`, the validation
  runs first and raises `RecordInvalid` before the `INSERT` ever happens. The second
  post using `#cats` crashed. The fix was to drop the uniqueness validation and let the
  index do the job (see the comment in `app/models/tag.rb`).

### 7. Linking hashtags without opening an XSS hole

`ApplicationHelper#format_caption` scans the caption with the same regexes the model
uses, so a link appears only where a tag was actually saved. It builds a list of plain
strings and `link_to` results and joins them with `safe_join`, which escapes every
plain string. It never builds an HTML string and calls `.html_safe` on it. A caption of
`<script>alert(1)</script> #safe` renders as visible text with a working `#safe` link
(tested). Line breaks are kept with CSS `white-space: pre-line` rather than by
inserting `<br>` tags.

The hashtag regex uses a lookbehind, `(?<![[:alnum:]_#&])#(…)`. Without it, `c#sharp`,
`##double` and the HTML entity `&#39;` would all wrongly count as tags.

### 8. Authorization by scoping, not by `if` checks

`current_user.posts.find(params[:id])` turns "delete someone else's post" into a
**404**. The lookup simply doesn't find it, so there's no ownership check to forget.
Comment deletion has two allowed people (the author and the post owner), so it uses an
explicit `Comment#removable_by?` and returns **403** for anyone else.

## Things the generator got wrong that I fixed

- `PasswordsController#update` always said "Passwords did not match.", even when the
  real problem was the new 8-character minimum. It now shows the model's actual error
  messages, with a test for the too-short case.
- `rails new --skip-asset-pipeline` still generates `stylesheet_link_tag "application"`.
  With no pipeline, that tag looks for `public/stylesheets/application.css`, so that's
  where the CSS lives.

## Tests (49 runs, 222 assertions)

| File | What it covers |
| --- | --- |
| `test/models/user_test.rb` | normalization, case-insensitive unique usernames, format/reserved names, cascade deletes |
| `test/models/post_test.rb` | image required, real-type sniffing, size limit, hashtag parsing edge cases, tag sync on edit, shared tag rows, keyset pagination under inserts, variant dimensions |
| `test/models/like_test.rb` | counter cache, validation, the unique index catching what validation misses |
| `test/models/comment_test.rb` | body rules, counter cache, who may delete |
| `test/integration/photogram_flow_test.rb` | sign up → post → feed/profile; guest restrictions; bad upload stores nothing; idempotent like/unlike; per-user liked state; comment escaping and moderation; owner-only post delete; caption XSS; tag pages; feed cursor; usernames with dots; profile edit with avatar |
| `test/controllers/*` | generated session/password tests, adjusted |

I also ran it in a real browser (Playwright/Chromium at phone width): sign in, like,
view a profile, browse a tag page, upload a photo through the form, then comment.

## Where to take it next

- **Follow graph and a "following" feed.** The 2026-09-27 Rails project already covers
  `has_many :through` self-joins, so I left it out here.
- **Turbo** so the like button doesn't reload the page. Turbo Frames around
  `_like_button` would be about a 10-line change.
- **Notifications** ("grace liked your photo"), using a polymorphic `Notification`
  model.
- **Strip EXIF/GPS metadata** from uploads. Phone photos carry the location where they
  were taken. A libvips `strip: true` saver option on an "original" variant would do it.
- **Production:** set `SECRET_KEY_BASE` (credentials are git-ignored here), and use S3 or
  similar for Active Storage instead of local disk.
