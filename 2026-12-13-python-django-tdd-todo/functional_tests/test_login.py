import re

from django.core import mail
from playwright.sync_api import expect

from functional_tests.base import FunctionalTest


class LoginTest(FunctionalTest):
    def test_login_with_emailed_link_then_logout(self):
        email = "edith@example.com"
        self.log_in(email)

        # She logs out.
        self.page.get_by_role("button", name="Log out", exact=True).click()
        expect(self.page.get_by_placeholder("your@email.com")).to_be_visible()
        expect(self.page.locator("#id_logged_in_as")).to_have_count(0)

    def test_link_works_only_once(self):
        self.log_in("edith@example.com")
        url = re.search(r"http://\S+", mail.outbox[-1].body).group(0)

        # Someone else who gets hold of the used link can't log in with it.
        other = self.new_browser_page()
        other.goto(url)
        other.get_by_role("button", name="Log me in").click()
        expect(other.get_by_text("invalid or has expired")).to_be_visible()
        expect(other.locator("#id_logged_in_as")).to_have_count(0)

    def test_bad_email_shows_an_error(self):
        self.page.goto(self.live_server_url)
        box = self.page.get_by_placeholder("your@email.com")
        # Skip the browser's own check to test the server's.
        box.evaluate("el => el.type = 'text'")
        box.fill("not an email")
        self.page.get_by_role("button", name="Log in").click()
        expect(self.page.get_by_text("doesn't look like an email")).to_be_visible()
