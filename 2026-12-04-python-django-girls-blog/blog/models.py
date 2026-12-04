from django.conf import settings
from django.db import models
from django.urls import reverse
from django.utils import timezone


class PostQuerySet(models.QuerySet):
    def published(self):
        """Posts readers may see: published, and not scheduled for later."""
        return self.filter(published_date__isnull=False, published_date__lte=timezone.now())

    def drafts(self):
        return self.filter(published_date__isnull=True)


class Post(models.Model):
    author = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE, related_name="posts")
    title = models.CharField(max_length=200)
    text = models.TextField()
    created_date = models.DateTimeField(default=timezone.now)
    published_date = models.DateTimeField(blank=True, null=True, db_index=True)

    objects = PostQuerySet.as_manager()

    class Meta:
        ordering = ["-published_date", "-created_date"]

    def __str__(self):
        return self.title

    def get_absolute_url(self):
        return reverse("post_detail", kwargs={"pk": self.pk})

    def publish(self):
        """Publish now. Publishing twice keeps the original date."""
        if self.published_date is None:
            self.published_date = timezone.now()
            self.save(update_fields=["published_date"])

    @property
    def is_published(self):
        return self.published_date is not None and self.published_date <= timezone.now()

    def can_edit(self, user):
        return user.is_authenticated and (user.pk == self.author_id or user.is_superuser)

    def is_visible_to(self, user):
        return self.is_published or self.can_edit(user)


class Comment(models.Model):
    post = models.ForeignKey(Post, on_delete=models.CASCADE, related_name="comments")
    author = models.CharField(max_length=80)
    text = models.TextField(max_length=2000)
    created_date = models.DateTimeField(default=timezone.now)
    approved_comment = models.BooleanField(default=False)

    class Meta:
        ordering = ["created_date"]

    def __str__(self):
        return f"{self.author}: {self.text[:40]}"

    def approve(self):
        self.approved_comment = True
        self.save(update_fields=["approved_comment"])
