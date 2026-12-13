import re
from unittest import mock

from django.contrib.messages import get_messages
from django.core import mail
from django.test import TestCase

from accounts.models import Token, User


def messages_of(response):
    return [str(m) for m in get_messages(response.wsgi_request)]


class SendLoginEmailTest(TestCase):
    def post(self, email):
        return self.client.post("/accounts/send_login_email", {"email": email})

    def test_redirects_home(self):
        self.assertRedirects(self.post("edith@example.com"), "/")

    def test_sends_one_email_to_the_address_with_a_working_link(self):
        self.post("edith@example.com")
        self.assertEqual(len(mail.outbox), 1)
        email = mail.outbox[0]
        self.assertEqual(email.to, ["edith@example.com"])
        self.assertEqual(email.subject, "Your login link for Superlists")
        url = re.search(r"http://testserver/accounts/login\?token=(\S+)", email.body)
        self.assertIsNotNone(url, email.body)

    def test_link_contains_the_raw_secret_not_the_stored_hash(self):
        self.post("edith@example.com")
        raw = re.search(r"token=(\S+)", mail.outbox[0].body).group(1)
        self.assertNotIn(Token.objects.get().token_hash, mail.outbox[0].body)
        self.assertEqual(User.objects.count(), 0)  # no user until the link is used
        self.client.post("/accounts/login", {"token": raw})
        self.assertEqual(User.objects.get().email, "edith@example.com")

    def test_email_is_lowercased(self):
        self.post("Edith@Example.COM")
        self.assertEqual(Token.objects.get().email, "edith@example.com")

    def test_shows_success_message(self):
        response = self.client.post("/accounts/send_login_email", {"email": "a@b.com"}, follow=True)
        self.assertEqual(messages_of(response), ["Check your email: we've sent you a link you can use to log in."])
        self.assertContains(response, "Check your email")

    def test_invalid_email_sends_nothing(self):
        for bad in ["", "not-an-email", "a@b.com\nBcc: victim@example.com"]:
            response = self.post(bad)
            self.assertRedirects(response, "/")
        self.assertEqual(len(mail.outbox), 0)
        self.assertEqual(Token.objects.count(), 0)

    def test_mail_failure_is_reported_not_a_500(self):
        with (
            mock.patch("accounts.views.send_mail", side_effect=ConnectionRefusedError),
            self.assertLogs("accounts.views", "ERROR"),
        ):
            response = self.client.post("/accounts/send_login_email", {"email": "a@b.com"}, follow=True)
        self.assertEqual(response.status_code, 200)
        self.assertIn("couldn't send the email", messages_of(response)[0])

    def test_get_not_allowed(self):
        self.assertEqual(self.client.get("/accounts/send_login_email").status_code, 405)


class LoginViewTest(TestCase):
    def test_get_shows_confirm_button_and_does_not_log_in(self):
        raw = Token.objects.create_for("a@b.com")
        response = self.client.get(f"/accounts/login?token={raw}")
        self.assertTemplateUsed(response, "accounts/login.html")
        self.assertContains(response, f'value="{raw}"')
        self.assertNotIn("_auth_user_id", self.client.session)
        self.assertEqual(Token.objects.count(), 1)  # a link preview didn't use it up

    def test_get_without_token_explains(self):
        self.assertContains(self.client.get("/accounts/login"), "missing its token")

    def test_get_escapes_token(self):
        response = self.client.get('/accounts/login?token="><script>x</script>')
        self.assertNotContains(response, "<script>x</script>")

    def test_post_with_valid_token_logs_in(self):
        raw = Token.objects.create_for("a@b.com")
        response = self.client.post("/accounts/login", {"token": raw})
        self.assertRedirects(response, "/")
        self.assertEqual(self.client.session["_auth_user_id"], "a@b.com")

    def test_post_with_bad_token_does_not_log_in(self):
        response = self.client.post("/accounts/login", {"token": "garbage"}, follow=True)
        self.assertNotIn("_auth_user_id", self.client.session)
        self.assertIn("invalid or has expired", messages_of(response)[0])

    def test_login_rotates_the_session_key(self):
        self.client.get("/")
        self.client.session.save()
        before = self.client.session.session_key
        self.client.post("/accounts/login", {"token": Token.objects.create_for("a@b.com")})
        self.assertNotEqual(self.client.session.session_key, before)

    def test_post_needs_csrf_token(self):
        from django.test import Client

        client = Client(enforce_csrf_checks=True)
        raw = Token.objects.create_for("a@b.com")
        self.assertEqual(client.post("/accounts/login", {"token": raw}).status_code, 403)
        self.assertEqual(Token.objects.count(), 1)

    def test_navbar_shows_email_after_login(self):
        self.client.post("/accounts/login", {"token": Token.objects.create_for("a@b.com")})
        response = self.client.get("/")
        self.assertContains(response, 'id="id_logged_in_as">a@b.com<')
        self.assertContains(response, 'id="id_logout"')
        self.assertNotContains(response, 'id="id_email_login"')


class LogoutViewTest(TestCase):
    def test_post_logs_out(self):
        self.client.force_login(User.objects.create(email="a@b.com"))
        response = self.client.post("/accounts/logout")
        self.assertRedirects(response, "/")
        self.assertNotIn("_auth_user_id", self.client.session)

    def test_get_does_not_log_out(self):
        self.client.force_login(User.objects.create(email="a@b.com"))
        self.assertEqual(self.client.get("/accounts/logout").status_code, 405)
        self.assertIn("_auth_user_id", self.client.session)

    def test_logout_everywhere_ends_other_sessions(self):
        from django.test import Client

        user = User.objects.create(email="a@b.com")
        laptop, phone = Client(), Client()
        laptop.force_login(user)
        phone.force_login(user)
        self.assertContains(phone.get("/"), "a@b.com")
        laptop.post("/accounts/logout", {"everywhere": "1"})
        self.assertNotContains(phone.get("/"), 'id="id_logged_in_as"')

    def test_plain_logout_keeps_other_sessions(self):
        from django.test import Client

        user = User.objects.create(email="a@b.com")
        laptop, phone = Client(), Client()
        laptop.force_login(user)
        phone.force_login(user)
        laptop.post("/accounts/logout")
        self.assertContains(phone.get("/"), 'id="id_logged_in_as"')
