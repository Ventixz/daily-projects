from datetime import timedelta

from django.contrib.auth import get_user_model
from django.utils import timezone

from blog.models import Comment, Post


def make_user(username="ola", superuser=False):
    User = get_user_model()
    if superuser:
        return User.objects.create_superuser(username, f"{username}@example.com", "pw-for-tests-123")
    return User.objects.create_user(username, password="pw-for-tests-123")


def make_post(author, title="Hello", text="Body", published=True, days_ago=1):
    post = Post.objects.create(author=author, title=title, text=text)
    if published:
        post.published_date = timezone.now() - timedelta(days=days_ago)
        post.save()
    return post


def make_comment(post, approved=False, author="Ana", text="Nice"):
    return Comment.objects.create(post=post, author=author, text=text, approved_comment=approved)
