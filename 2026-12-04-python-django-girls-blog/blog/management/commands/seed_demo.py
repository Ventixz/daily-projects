"""Fill an empty database with a demo author, posts and comments.

    python manage.py seed_demo --password 'something-long'
"""

from datetime import timedelta

from django.contrib.auth import get_user_model
from django.core.management.base import BaseCommand, CommandError
from django.utils import timezone

from blog.models import Comment, Post

POSTS = [
    ("My first post", "Hello! This blog runs on Django.\n\nIt has drafts, comments and an admin."),
    ("Why models come first", "A model is the shape of your data.\nDjango turns it into a table, a form and an admin page."),
    ("Templates that extend", "Every page here extends base.html, so the header lives in one place."),
    ("QuerySets are lazy", "Post.objects.published() builds SQL but runs nothing until you loop over it."),
    ("Forms and commit=False", "Save the form without committing, set the author, then save for real."),
    ("Comments need approval", "New comments wait until the author approves them. Spam never reaches the page."),
]


class Command(BaseCommand):
    help = "Create a demo author with sample posts and comments (only on an empty blog)."

    def add_arguments(self, parser):
        parser.add_argument("--username", default="ola")
        parser.add_argument("--password", required=True)

    def handle(self, *args, username, password, **options):
        if Post.objects.exists():
            raise CommandError("The blog already has posts; refusing to add demo data.")
        User = get_user_model()
        author, created = User.objects.get_or_create(username=username, defaults={"is_staff": True})
        if created:
            author.set_password(password)
            author.save()
        now = timezone.now()
        for i, (title, text) in enumerate(POSTS):
            post = Post.objects.create(author=author, title=title, text=text, created_date=now - timedelta(days=10 - i))
            post.published_date = now - timedelta(days=len(POSTS) - i)
            post.save()
        latest = Post.objects.published().first()
        Comment.objects.create(post=latest, author="Ana", text="Great explanation, thanks!", approved_comment=True)
        Comment.objects.create(post=latest, author="Spammy", text="Buy cheap watches!!!")
        Post.objects.create(author=author, title="Unfinished thoughts", text="Not ready yet.")
        self.stdout.write(self.style.SUCCESS(f"Seeded {len(POSTS)} published posts and 1 draft for {username}."))
