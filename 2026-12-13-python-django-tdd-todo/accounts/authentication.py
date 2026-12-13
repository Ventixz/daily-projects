from datetime import timedelta

from django.conf import settings
from django.db import transaction
from django.utils import timezone

from accounts.models import Token, User, hash_token


class PasswordlessAuthenticationBackend:
    """Turns a raw login token into a user, at most once per token."""

    def authenticate(self, request, uid=None):
        if not uid:
            return None
        with transaction.atomic():
            # Deleting and checking the row count in one statement makes the
            # token single-use even if two requests race with the same link.
            token = Token.objects.filter(token_hash=hash_token(uid)).first()
            if token is None:
                return None
            if Token.objects.filter(pk=token.pk).delete()[0] != 1:
                return None
        max_age = timedelta(seconds=settings.LOGIN_TOKEN_MAX_AGE_SECONDS)
        if timezone.now() - token.created > max_age:
            return None
        user, _ = User.objects.get_or_create(email=token.email.lower())
        return user

    def get_user(self, user_id):
        return User.objects.filter(pk=user_id).first()
