from django.contrib import auth
from django.test import TestCase

from accounts.models import Token, User, hash_token


class UserModelTest(TestCase):
    def test_user_is_just_an_email(self):
        user = User(email="a@b.com")
        user.full_clean()  # no password or username needed
        self.assertEqual(user.pk, "a@b.com")
        self.assertEqual(str(user), "a@b.com")

    def test_session_hash_changes_when_sessions_are_ended(self):
        user = User.objects.create(email="a@b.com")
        before = user.get_session_auth_hash()
        user.end_all_sessions()
        self.assertEqual(user.session_generation, 1)
        self.assertNotEqual(user.get_session_auth_hash(), before)

    def test_session_hash_differs_per_user(self):
        self.assertNotEqual(
            User(email="a@b.com").get_session_auth_hash(), User(email="b@b.com").get_session_auth_hash()
        )

    def test_is_the_configured_user_model(self):
        self.assertIs(auth.get_user_model(), User)


class TokenModelTest(TestCase):
    def test_create_for_returns_a_secret_and_stores_only_its_hash(self):
        raw = Token.objects.create_for("a@b.com")
        token = Token.objects.get()
        self.assertEqual(token.email, "a@b.com")
        self.assertNotEqual(token.token_hash, raw)
        self.assertEqual(token.token_hash, hash_token(raw))
        self.assertGreaterEqual(len(raw), 40)

    def test_secrets_are_unique(self):
        raws = {Token.objects.create_for("a@b.com") for _ in range(20)}
        self.assertEqual(len(raws), 20)
