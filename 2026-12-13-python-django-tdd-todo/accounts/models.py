import hashlib
import secrets

from django.conf import settings
from django.db import models
from django.db.models import F
from django.utils.crypto import salted_hmac


class User(models.Model):
    """A user is just an email address. There is no password to store.

    Django's auth framework needs a handful of attributes on the user model;
    this class supplies exactly those and nothing more.
    """

    email = models.EmailField(primary_key=True)
    last_login = models.DateTimeField(null=True, blank=True)
    # Django checks every request's session against get_session_auth_hash().
    # With passwords, changing your password changes the hash and ends your
    # other sessions. There's no password here, so this counter plays that
    # role: bumping it logs the user out everywhere.
    session_generation = models.PositiveIntegerField(default=0)

    REQUIRED_FIELDS = []
    USERNAME_FIELD = "email"
    is_anonymous = False
    is_authenticated = True
    is_active = True

    def __str__(self):
        return self.email

    def get_session_auth_hash(self):
        return self._session_auth_hash()

    def get_session_auth_fallback_hash(self):
        for secret in settings.SECRET_KEY_FALLBACKS:
            yield self._session_auth_hash(secret=secret)

    def _session_auth_hash(self, secret=None):
        return salted_hmac(
            "accounts.User.session_auth_hash",
            f"{self.email}:{self.session_generation}",
            secret=secret,
            algorithm="sha256",
        ).hexdigest()

    def end_all_sessions(self):
        User.objects.filter(pk=self.pk).update(session_generation=F("session_generation") + 1)
        self.refresh_from_db(fields=["session_generation"])


def hash_token(raw):
    return hashlib.sha256(raw.encode()).hexdigest()


class TokenManager(models.Manager):
    def create_for(self, email):
        """Create a login token and return the raw secret to put in the link.

        Only the SHA-256 of the secret is stored, so someone who reads the
        database (or a backup of it) can't log in as anyone.
        """
        raw = secrets.token_urlsafe(32)
        self.create(email=email, token_hash=hash_token(raw))
        return raw


class Token(models.Model):
    email = models.EmailField()
    token_hash = models.CharField(max_length=64, unique=True)
    created = models.DateTimeField(auto_now_add=True)

    objects = TokenManager()
