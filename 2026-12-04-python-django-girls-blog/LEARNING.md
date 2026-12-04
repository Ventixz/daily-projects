# Learning: a blog with Django (the Django Girls tutorial)

**Source:** [Django Girls Tutorial](https://tutorial.djangogirls.org/en/) — "Create a Blog Web App
In Django", listed in the Python → Web Applications section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
tutorial.djangogirls.org couldn't be reached from the build environment (the proxy refused it), so
I read the chapters from the tutorial's source on GitHub
([DjangoGirls/tutorial](https://github.com/DjangoGirls/tutorial), CC BY-SA 4.0). The code here is
written from scratch against **Django 6.1**. It follows the tutorial's design: a `Post` model,
the admin, list and detail pages, template inheritance, and a form for writing posts. It also adds
the tutorial's follow-up homework: drafts, publish, delete and moderated comments.

> Written by the daily-project routine (Claude), not by the repo owner.

![The front page with seeded posts](docs/front-page.png)

## What it is

- A front page of published posts, newest first, paginated, with an approved-comment count for each.
- Logged-in authors can write a post. It is saved as a **draft** and goes live when they press
  **Publish**. They can also edit and delete it (deleting asks for confirmation first).
- Visitors can comment without an account. Comments stay hidden until the post's author **approves**
  them on the post page, or in bulk from the admin.
- `/admin/` manages posts (with comments inline) and approves comments in bulk.
- `python manage.py seed_demo --password …` fills an empty blog with an author, six posts, a draft
  and two comments: one approved, one waiting.

![Author's view of a post: pending comments with Approve / Remove](docs/moderation.png)

## Run it

You need Python 3.12+. Django is the only dependency.

```
python -m venv .venv && . .venv/bin/activate      # Windows: .venv\Scripts\Activate.ps1
pip install -r requirements.txt
python manage.py migrate
python manage.py createsuperuser                   # or: python manage.py seed_demo --password 'long-pass'
python manage.py runserver                         # http://127.0.0.1:8000
python manage.py test                              # 50 tests, ~20 s
```

**Windows 11 (PowerShell):** `winget install Python.Python.3.13`, then use the commands above with
`py -m venv .venv` and `.venv\Scripts\Activate.ps1`. I only ran it on Linux.

For production, settings come from environment variables: `DJANGO_DEBUG=0`,
`DJANGO_SECRET_KEY`, `DJANGO_ALLOWED_HOSTS`, `DJANGO_DB_PATH`, and `DJANGO_SECURE=1` behind HTTPS.
With `DEBUG` off and no secret key set, the app refuses to start. A test checks that
`manage.py check --deploy` finds nothing in that mode.

## Layout

```
mysite/settings.py   env-driven settings, security headers, HTTPS hardening behind a flag
mysite/urls.py       admin, login/logout, blog
blog/models.py       Post (+ PostQuerySet.published()/drafts()), Comment
blog/views.py        function views, the same style the tutorial uses
blog/forms.py        PostForm (title + text only), CommentForm
blog/templates/      base.html; every page {% extends %} it
blog/static/css/     one stylesheet, light + dark, no CDN
blog/management/commands/seed_demo.py
blog/tests/          models, views, comments, auth, admin, settings, seed command
```

## What I learned

**Hiding a link doesn't secure anything.** The tutorial's "Security" step wraps the *New post*
and *Edit* links in `{% if user.is_authenticated %}`. The views themselves stay open. An anonymous
`POST /post/new/` then crashes, because an `AnonymousUser` can't be a post's author. Worse, any
logged-in user can edit anyone else's post just by typing in its URL. Here every write view
has `@login_required` and checks ownership (`Post.can_edit`) itself. A stranger trying to change a
published post gets a **403**. A stranger asking for someone else's *draft* gets a **404**, so
they can't even tell the draft exists. Tests cover both cases, plus a forged `author` field in the
POST body, which is ignored because `PostForm` only exposes `title` and `text`.

**`form.save(commit=False)` is how you add data the user doesn't provide.** The form only
validates the title and text. The view then sets `post.author = request.user` before the real
save. Whatever the browser sends can't choose the author.

**Editing must not republish.** The tutorial's edit view sets `published_date = timezone.now()`
on every save. Fix a typo in a month-old post and it jumps back to the top of the front page.
Here editing leaves `published_date` alone. `publish()` only sets the date if there isn't one
yet, so pressing Publish twice changes nothing.

**Put "published" in a QuerySet, not in every view.** `Post.objects.published()` means
"`published_date` is set **and** is not in the future". The front page and the comment rules both
use it, so a post with a future date counts as *scheduled* and stays hidden until that time
arrives. Making it a custom QuerySet (not a manager-only method) means it chains:
`Post.objects.published().select_related("author").annotate(...)`.

**Watch the query count on list pages.** Showing `post.author` and a comment count for each post
in a loop is a classic N+1: one query for the list, then extra queries for every post.
`select_related("author")` plus `annotate(Count("comments", filter=Q(approved_comment=True)))`
cuts the page to two queries (one to count for the paginator, one for the page itself), however
many posts it shows. `assertNumQueries(2)` keeps it that way.

**Django 5 made logout POST-only.** Older tutorials link to `/accounts/logout/` with a plain
`<a>`. Since Django 5.0 that GET returns **405**, because a GET that changes state can be triggered
by any `<img src>` on another site. The header uses a tiny form with `{% csrf_token %}`. Publish,
approve and remove are POST-only (`@require_POST`) for the same reason. Delete shows a
confirmation page on GET and only deletes on POST.

**Templates escape for you, so let them.** Titles, post bodies and comments go through
`linebreaks` / `linebreaksbr`. Those filters escape HTML first and then add `<p>`/`<br>`, so a
comment containing `<script>` shows up as text. Tests post script and `onerror` payloads and check
they never come back raw. Nothing uses `|safe`.

**`LoginView` already refuses open redirects.** A `next=https://evil.example/` is ignored, and the
user lands on the front page. That's tested too, because it's easy to break if you ever write
your own login view.

## Verified

- `python manage.py test`: **50 tests pass** (models, views, permissions, CSRF, XSS, pagination
  edge cases, query count, auth flow, admin bulk-approve, seed command, production settings,
  no missing migrations).
- Ran the dev server with seeded data and drove it in headless Chromium: an anonymous comment
  showed the moderation message, logging in redirected back to the post, the author saw both
  pending comments, a new post came out as a draft, publishing put it at the top of the front page,
  and logout worked. There were no console errors and no horizontal scroll at 375 px width.

## Not done

- No Markdown in posts. Line breaks only, which keeps escaping simple.
- No rate limiting or CAPTCHA on comments. Moderation is the only spam defence.
- The tutorial's PythonAnywhere deployment chapter isn't followed. The settings are
  deploy-ready, but nothing was deployed.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Follows the [Django Girls Tutorial](https://tutorial.djangogirls.org/) by Django Girls and
contributors (CC BY-SA 4.0); no tutorial text or code is copied here.
