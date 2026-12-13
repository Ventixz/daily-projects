from datetime import timedelta

from django.contrib import auth
from django.test import RequestFactory, TestCase, override_settings
from django.utils import timezone

from accounts.authentication import PasswordlessAuthenticationBackend
from accounts.models import Token, User


class AuthenticateTest(TestCase):
    def setUp(self):
        self.backend = PasswordlessAuthenticationBackend()
        self.request = RequestFactory().get("/")

    def test_unknown_token_returns_none(self):
        self.assertIsNone(self.backend.authenticate(self.request, uid="no-such-token"))

    def test_missing_token_returns_none(self):
        self.assertIsNone(self.backend.authenticate(self.request))
        self.assertIsNone(self.backend.authenticate(self.request, uid=""))

    def test_valid_token_creates_new_user(self):
        raw = Token.objects.create_for("new@example.com")
        user = self.backend.authenticate(self.request, uid=raw)
        self.assertEqual(user, User.objects.get(email="new@example.com"))

    def test_valid_token_returns_existing_user(self):
        existing = User.objects.create(email="old@example.com")
        raw = Token.objects.create_for("old@example.com")
        self.assertEqual(self.backend.authenticate(self.request, uid=raw), existing)
        self.assertEqual(User.objects.count(), 1)

    def test_token_works_only_once(self):
        raw = Token.objects.create_for("a@b.com")
        self.assertIsNotNone(self.backend.authenticate(self.request, uid=raw))
        self.assertIsNone(self.backend.authenticate(self.request, uid=raw))
        self.assertEqual(Token.objects.count(), 0)

    def test_the_stored_hash_is_not_a_valid_token(self):
        Token.objects.create_for("a@b.com")
        stolen_hash = Token.objects.get().token_hash
        self.assertIsNone(self.backend.authenticate(self.request, uid=stolen_hash))

    @override_settings(LOGIN_TOKEN_MAX_AGE_SECONDS=60)
    def test_expired_token_is_rejected_and_used_up(self):
        raw = Token.objects.create_for("a@b.com")
        Token.objects.update(created=timezone.now() - timedelta(seconds=61))
        self.assertIsNone(self.backend.authenticate(self.request, uid=raw))
        self.assertEqual(Token.objects.count(), 0)
        self.assertEqual(User.objects.count(), 0)

    @override_settings(LOGIN_TOKEN_MAX_AGE_SECONDS=60)
    def test_token_just_inside_max_age_works(self):
        raw = Token.objects.create_for("a@b.com")
        Token.objects.update(created=timezone.now() - timedelta(seconds=50))
        self.assertIsNotNone(self.backend.authenticate(self.request, uid=raw))

    def test_goes_through_django_auth(self):
        raw = Token.objects.create_for("a@b.com")
        self.assertEqual(auth.authenticate(self.request, uid=raw).email, "a@b.com")


class GetUserTest(TestCase):
    def test_gets_user_by_email(self):
        User.objects.create(email="other@example.com")
        wanted = User.objects.create(email="a@b.com")
        self.assertEqual(PasswordlessAuthenticationBackend().get_user("a@b.com"), wanted)

    def test_returns_none_for_unknown_email(self):
        self.assertIsNone(PasswordlessAuthenticationBackend().get_user("a@b.com"))
