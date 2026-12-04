from datetime import timedelta

from django.test import TestCase, override_settings
from django.urls import reverse
from django.utils import timezone

from blog.models import Comment, Post

from .helpers import make_comment, make_post, make_user


class ReadingTests(TestCase):
    def setUp(self):
        self.ola = make_user("ola")
        self.bob = make_user("bob")

    def test_list_shows_only_published_posts(self):
        make_post(self.ola, title="Visible post")
        make_post(self.ola, title="Secret draft", published=False)
        later = make_post(self.ola, title="Future post")
        later.published_date = timezone.now() + timedelta(hours=1)
        later.save()
        r = self.client.get(reverse("post_list"))
        self.assertContains(r, "Visible post")
        self.assertNotContains(r, "Secret draft")
        self.assertNotContains(r, "Future post")
        self.assertTemplateUsed(r, "blog/base.html")

    def test_empty_list(self):
        self.assertContains(self.client.get("/"), "Nothing published yet.")

    @override_settings(BLOG_POSTS_PER_PAGE=2)
    def test_pagination(self):
        for i in range(5):
            make_post(self.ola, title=f"Post {i}", days_ago=i + 1)
        r = self.client.get("/")
        self.assertContains(r, "Post 0")
        self.assertNotContains(r, "Post 2")
        self.assertContains(r, "Page 1 of 3")
        r = self.client.get("/?page=3")
        self.assertContains(r, "Post 4")
        # Garbage page numbers fall back instead of crashing.
        self.assertEqual(self.client.get("/?page=abc").status_code, 200)
        self.assertEqual(self.client.get("/?page=999").status_code, 200)

    def test_list_query_count_is_constant(self):
        for i in range(5):
            make_comment(make_post(self.ola, title=f"P{i}", days_ago=i + 1), approved=True)
        # session-less anonymous request: count + page query
        with self.assertNumQueries(2):
            self.client.get("/")

    def test_list_counts_only_approved_comments(self):
        post = make_post(self.ola)
        make_comment(post, approved=True)
        make_comment(post, approved=False)
        self.assertContains(self.client.get("/"), "1 comment<")

    def test_detail_published(self):
        post = make_post(self.ola, title="Hi", text="line one\nline two")
        r = self.client.get(post.get_absolute_url())
        self.assertContains(r, "<h2>Hi</h2>", html=True)
        self.assertContains(r, "line one<br>line two")
        self.assertNotContains(r, reverse("post_edit", args=[post.pk]))

    def test_detail_missing_is_404(self):
        self.assertEqual(self.client.get(reverse("post_detail", args=[999])).status_code, 404)

    def test_draft_is_404_for_strangers_but_visible_to_author(self):
        draft = make_post(self.ola, published=False)
        self.assertEqual(self.client.get(draft.get_absolute_url()).status_code, 404)
        self.client.force_login(self.bob)
        self.assertEqual(self.client.get(draft.get_absolute_url()).status_code, 404)
        self.client.force_login(self.ola)
        r = self.client.get(draft.get_absolute_url())
        self.assertContains(r, "Draft")
        self.assertContains(r, reverse("post_publish", args=[draft.pk]))

    def test_post_text_is_escaped(self):
        post = make_post(self.ola, title="<script>alert(1)</script>", text="<img src=x onerror=alert(1)>")
        r = self.client.get(post.get_absolute_url())
        self.assertNotContains(r, "<script>alert(1)</script>")
        self.assertNotContains(r, "<img src=x")
        self.assertContains(r, "&lt;script&gt;")
        self.assertNotContains(self.client.get("/"), "<script>alert(1)</script>")

    def test_security_headers(self):
        r = self.client.get("/")
        self.assertEqual(r["X-Frame-Options"], "DENY")
        self.assertEqual(r["X-Content-Type-Options"], "nosniff")


class WritingTests(TestCase):
    def setUp(self):
        self.ola = make_user("ola")
        self.bob = make_user("bob")

    def test_anonymous_is_redirected_to_login(self):
        post = make_post(self.ola)
        urls = [
            reverse("post_new"),
            reverse("post_edit", args=[post.pk]),
            reverse("post_draft_list"),
            reverse("post_remove", args=[post.pk]),
        ]
        for url in urls:
            for method in (self.client.get, self.client.post):
                r = method(url)
                self.assertEqual(r.status_code, 302, url)
                self.assertTrue(r["Location"].startswith(reverse("login")), url)

    def test_anonymous_post_to_new_does_not_crash_or_create(self):
        # The tutorial only hides the link; here the view itself refuses.
        self.client.post(reverse("post_new"), {"title": "x", "text": "y"})
        self.assertEqual(Post.objects.count(), 0)

    def test_create_post_as_draft(self):
        self.client.force_login(self.ola)
        r = self.client.post(reverse("post_new"), {"title": "  New one  ", "text": "Words"})
        post = Post.objects.get()
        self.assertRedirects(r, post.get_absolute_url())
        self.assertEqual(post.author, self.ola)
        self.assertEqual(post.title, "New one")
        self.assertIsNone(post.published_date)

    def test_author_field_cannot_be_forged(self):
        self.client.force_login(self.bob)
        self.client.post(reverse("post_new"), {"title": "t", "text": "x", "author": self.ola.pk})
        self.assertEqual(Post.objects.get().author, self.bob)

    def test_invalid_form_rerenders_with_errors(self):
        self.client.force_login(self.ola)
        r = self.client.post(reverse("post_new"), {"title": "   ", "text": ""})
        self.assertEqual(r.status_code, 200)
        self.assertContains(r, "This field is required.")
        self.assertEqual(Post.objects.count(), 0)
        r = self.client.post(reverse("post_new"), {"title": "x" * 201, "text": "t"})
        self.assertContains(r, "at most 200 characters")

    def test_edit_keeps_published_date(self):
        post = make_post(self.ola, days_ago=30)
        original = post.published_date
        self.client.force_login(self.ola)
        r = self.client.post(reverse("post_edit", args=[post.pk]), {"title": "Fixed typo", "text": "Body"})
        self.assertRedirects(r, post.get_absolute_url())
        post.refresh_from_db()
        self.assertEqual(post.title, "Fixed typo")
        self.assertEqual(post.published_date, original)

    def test_edit_form_is_prefilled(self):
        post = make_post(self.ola, title="Prefilled title")
        self.client.force_login(self.ola)
        self.assertContains(self.client.get(reverse("post_edit", args=[post.pk])), 'value="Prefilled title"')

    def test_other_user_cannot_edit_publish_or_delete(self):
        post = make_post(self.ola, title="Ola's")
        self.client.force_login(self.bob)
        self.assertEqual(self.client.post(reverse("post_edit", args=[post.pk]), {"title": "pwned", "text": "x"}).status_code, 403)
        self.assertEqual(self.client.post(reverse("post_remove", args=[post.pk])).status_code, 403)
        post.refresh_from_db()
        self.assertEqual(post.title, "Ola's")

    def test_other_user_gets_404_on_someone_elses_draft_actions(self):
        draft = make_post(self.ola, published=False)
        self.client.force_login(self.bob)
        self.assertEqual(self.client.get(reverse("post_edit", args=[draft.pk])).status_code, 404)
        self.assertEqual(self.client.post(reverse("post_publish", args=[draft.pk])).status_code, 404)
        draft.refresh_from_db()
        self.assertIsNone(draft.published_date)

    def test_superuser_can_edit_anyones_post(self):
        post = make_post(self.ola)
        self.client.force_login(make_user("root", superuser=True))
        self.client.post(reverse("post_edit", args=[post.pk]), {"title": "Moderated", "text": "x"})
        post.refresh_from_db()
        self.assertEqual(post.title, "Moderated")

    def test_publish_requires_post(self):
        draft = make_post(self.ola, published=False)
        self.client.force_login(self.ola)
        self.assertEqual(self.client.get(reverse("post_publish", args=[draft.pk])).status_code, 405)
        r = self.client.post(reverse("post_publish", args=[draft.pk]))
        self.assertRedirects(r, draft.get_absolute_url())
        draft.refresh_from_db()
        self.assertTrue(draft.is_published)

    def test_draft_list_shows_own_drafts_only(self):
        make_post(self.ola, title="Ola draft", published=False)
        make_post(self.bob, title="Bob draft", published=False)
        make_post(self.ola, title="Ola live")
        self.client.force_login(self.ola)
        r = self.client.get(reverse("post_draft_list"))
        self.assertContains(r, "Ola draft")
        self.assertNotContains(r, "Bob draft")
        self.assertNotContains(r, "Ola live")

    def test_delete_confirms_on_get_and_deletes_on_post(self):
        post = make_post(self.ola, title="Doomed")
        self.client.force_login(self.ola)
        r = self.client.get(reverse("post_remove", args=[post.pk]))
        self.assertContains(r, "Delete “Doomed”?")
        self.assertTrue(Post.objects.filter(pk=post.pk).exists())
        r = self.client.post(reverse("post_remove", args=[post.pk]))
        self.assertRedirects(r, reverse("post_list"))
        self.assertFalse(Post.objects.filter(pk=post.pk).exists())

    def test_csrf_is_enforced(self):
        from django.test import Client

        client = Client(enforce_csrf_checks=True)
        client.force_login(self.ola)
        r = client.post(reverse("post_new"), {"title": "t", "text": "x"})
        self.assertEqual(r.status_code, 403)
        self.assertEqual(Post.objects.count(), 0)


class CommentTests(TestCase):
    def setUp(self):
        self.ola = make_user("ola")
        self.bob = make_user("bob")
        self.post = make_post(self.ola)

    def test_anyone_can_comment_and_it_waits_for_approval(self):
        r = self.client.post(reverse("add_comment_to_post", args=[self.post.pk]), {"author": "Ana", "text": "Hi!"}, follow=True)
        self.assertContains(r, "will appear once the author approves it")
        comment = Comment.objects.get()
        self.assertFalse(comment.approved_comment)
        self.assertNotContains(self.client.get(self.post.get_absolute_url()), "Hi!")

    def test_comment_validation(self):
        r = self.client.post(reverse("add_comment_to_post", args=[self.post.pk]), {"author": "", "text": ""})
        self.assertEqual(r.status_code, 200)
        self.assertContains(r, "This field is required.")
        self.assertEqual(Comment.objects.count(), 0)

    def test_cannot_comment_on_draft(self):
        draft = make_post(self.ola, published=False)
        r = self.client.post(reverse("add_comment_to_post", args=[draft.pk]), {"author": "a", "text": "b"})
        self.assertEqual(r.status_code, 404)
        self.client.force_login(self.ola)  # not even the author
        r = self.client.post(reverse("add_comment_to_post", args=[draft.pk]), {"author": "a", "text": "b"})
        self.assertEqual(r.status_code, 404)
        self.assertEqual(Comment.objects.count(), 0)

    def test_author_sees_pending_and_can_approve(self):
        comment = make_comment(self.post, text="Pending words")
        self.client.force_login(self.ola)
        r = self.client.get(self.post.get_absolute_url())
        self.assertContains(r, "Pending words")
        self.assertContains(r, "awaiting approval")
        self.assertEqual(self.client.get(reverse("comment_approve", args=[comment.pk])).status_code, 405)
        self.client.post(reverse("comment_approve", args=[comment.pk]))
        comment.refresh_from_db()
        self.assertTrue(comment.approved_comment)
        self.client.logout()
        self.assertContains(self.client.get(self.post.get_absolute_url()), "Pending words")

    def test_author_can_remove_comment(self):
        comment = make_comment(self.post)
        self.client.force_login(self.ola)
        r = self.client.post(reverse("comment_remove", args=[comment.pk]))
        self.assertRedirects(r, self.post.get_absolute_url())
        self.assertEqual(Comment.objects.count(), 0)

    def test_others_cannot_moderate(self):
        comment = make_comment(self.post)
        self.assertEqual(self.client.post(reverse("comment_approve", args=[comment.pk])).status_code, 302)  # to login
        self.client.force_login(self.bob)
        self.assertEqual(self.client.post(reverse("comment_approve", args=[comment.pk])).status_code, 403)
        self.assertEqual(self.client.post(reverse("comment_remove", args=[comment.pk])).status_code, 403)
        comment.refresh_from_db()
        self.assertFalse(comment.approved_comment)

    def test_comment_text_is_escaped(self):
        make_comment(self.post, approved=True, author="<b>x</b>", text="<script>evil()</script>")
        r = self.client.get(self.post.get_absolute_url())
        self.assertNotContains(r, "<script>evil()</script>")
        self.assertNotContains(r, "<b>x</b>")


class AuthTests(TestCase):
    def setUp(self):
        self.ola = make_user("ola")

    def test_login_then_redirect_to_next(self):
        r = self.client.post(reverse("login"), {"username": "ola", "password": "pw-for-tests-123", "next": reverse("post_new")})
        self.assertRedirects(r, reverse("post_new"))

    def test_login_refuses_offsite_next(self):
        r = self.client.post(reverse("login"), {"username": "ola", "password": "pw-for-tests-123", "next": "https://evil.example/"})
        self.assertRedirects(r, reverse("post_list"))

    def test_bad_password(self):
        r = self.client.post(reverse("login"), {"username": "ola", "password": "nope"})
        self.assertContains(r, "didn't match")

    def test_logout_is_post_only(self):
        self.client.force_login(self.ola)
        self.assertEqual(self.client.get(reverse("logout")).status_code, 405)
        r = self.client.post(reverse("logout"))
        self.assertRedirects(r, reverse("post_list"))
        self.assertNotIn("_auth_user_id", self.client.session)

    def test_header_changes_with_login(self):
        self.assertContains(self.client.get("/"), "Log in")
        self.client.force_login(self.ola)
        r = self.client.get("/")
        self.assertContains(r, "New post")
        self.assertContains(r, "Log out ola")


class AdminTests(TestCase):
    def test_admin_lists_posts_and_approves_comments(self):
        root = make_user("root", superuser=True)
        post = make_post(root, title="Admin-visible")
        comment = make_comment(post)
        self.client.force_login(root)
        self.assertContains(self.client.get(reverse("admin:blog_post_changelist")), "Admin-visible")
        self.client.post(
            reverse("admin:blog_comment_changelist"),
            {"action": "approve", "_selected_action": [comment.pk]},
        )
        comment.refresh_from_db()
        self.assertTrue(comment.approved_comment)
