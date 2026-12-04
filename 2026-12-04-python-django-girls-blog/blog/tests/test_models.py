from datetime import timedelta

from django.contrib.auth.models import AnonymousUser
from django.test import TestCase
from django.utils import timezone

from blog.models import Post

from .helpers import make_comment, make_post, make_user


class PostModelTests(TestCase):
    def setUp(self):
        self.ola = make_user("ola")
        self.bob = make_user("bob")

    def test_new_post_is_a_draft(self):
        post = make_post(self.ola, published=False)
        self.assertIsNone(post.published_date)
        self.assertFalse(post.is_published)
        self.assertEqual(str(post), "Hello")

    def test_publish_sets_date_once(self):
        post = make_post(self.ola, published=False)
        post.publish()
        first = Post.objects.get(pk=post.pk).published_date
        self.assertIsNotNone(first)
        post.publish()
        self.assertEqual(Post.objects.get(pk=post.pk).published_date, first)

    def test_published_queryset_excludes_drafts_and_scheduled(self):
        live = make_post(self.ola, title="live")
        make_post(self.ola, title="draft", published=False)
        scheduled = make_post(self.ola, title="later")
        scheduled.published_date = timezone.now() + timedelta(days=1)
        scheduled.save()
        self.assertEqual(list(Post.objects.published()), [live])
        self.assertFalse(scheduled.is_published)

    def test_drafts_queryset(self):
        make_post(self.ola)
        draft = make_post(self.ola, published=False)
        self.assertEqual(list(Post.objects.drafts()), [draft])

    def test_default_ordering_is_newest_first(self):
        old = make_post(self.ola, title="old", days_ago=5)
        new = make_post(self.ola, title="new", days_ago=1)
        self.assertEqual(list(Post.objects.published()), [new, old])

    def test_can_edit_only_author_or_superuser(self):
        post = make_post(self.ola)
        root = make_user("root", superuser=True)
        self.assertTrue(post.can_edit(self.ola))
        self.assertTrue(post.can_edit(root))
        self.assertFalse(post.can_edit(self.bob))
        self.assertFalse(post.can_edit(AnonymousUser()))

    def test_draft_visible_only_to_editors(self):
        draft = make_post(self.ola, published=False)
        self.assertTrue(draft.is_visible_to(self.ola))
        self.assertFalse(draft.is_visible_to(self.bob))
        self.assertFalse(draft.is_visible_to(AnonymousUser()))

    def test_deleting_post_deletes_comments(self):
        post = make_post(self.ola)
        make_comment(post)
        post.delete()
        from blog.models import Comment
        self.assertEqual(Comment.objects.count(), 0)

    def test_comment_approve(self):
        comment = make_comment(make_post(self.ola))
        self.assertFalse(comment.approved_comment)
        comment.approve()
        comment.refresh_from_db()
        self.assertTrue(comment.approved_comment)
