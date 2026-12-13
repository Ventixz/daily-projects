import uuid

from django.conf import settings
from django.db import models
from django.urls import reverse


class List(models.Model):
    # A random id instead of 1, 2, 3...: a list made without logging in is
    # reachable by anyone who has its URL, so the URL must not be guessable.
    id = models.UUIDField(primary_key=True, default=uuid.uuid4, editable=False)
    owner = models.ForeignKey(
        settings.AUTH_USER_MODEL, null=True, blank=True, on_delete=models.CASCADE, related_name="lists"
    )
    shared_with = models.ManyToManyField(settings.AUTH_USER_MODEL, blank=True, related_name="shared_lists")
    created = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ["created"]

    def get_absolute_url(self):
        return reverse("view_list", args=[self.id])

    @property
    def name(self):
        # all() rather than first(), so a prefetch_related("item_set") is used.
        items = list(self.item_set.all())
        return items[0].text if items else ""

    def can_be_seen_by(self, user):
        if self.owner_id is None:
            return True
        if not user.is_authenticated:
            return False
        return self.owner_id == user.pk or self.shared_with.filter(pk=user.pk).exists()


class Item(models.Model):
    text = models.CharField(max_length=300)
    list = models.ForeignKey(List, on_delete=models.CASCADE)

    class Meta:
        ordering = ["id"]
        constraints = [
            models.UniqueConstraint(fields=["list", "text"], name="unique_item_text_per_list"),
        ]

    def __str__(self):
        return self.text
