"""Shared setup for the browser tests.

The book drives Firefox through Selenium and writes its own wait_for() retry
loop. These tests use Playwright, whose expect() assertions already retry
until they pass or time out, so there is no need for that helper.
"""

import os
import re

from django.contrib.staticfiles.testing import StaticLiveServerTestCase
from django.core import mail
from playwright.sync_api import expect, sync_playwright

# Playwright's sync API runs an event loop in this thread. Django sees the
# running loop and refuses ORM calls from it, to protect real async code. The
# test thread only uses the ORM between browser steps, so this is safe here.
os.environ.setdefault("DJANGO_ALLOW_ASYNC_UNSAFE", "true")

expect.set_options(timeout=5000)


class FunctionalTest(StaticLiveServerTestCase):
    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.playwright = sync_playwright().start()
        cls.browser = cls.playwright.chromium.launch()

    @classmethod
    def tearDownClass(cls):
        cls.browser.close()
        cls.playwright.stop()
        super().tearDownClass()

    def setUp(self):
        self.context = self.browser.new_context()
        self.page = self.context.new_page()
        self.js_errors = []
        self.page.on("pageerror", lambda err: self.js_errors.append(err))

    def tearDown(self):
        self.context.close()
        self.assertEqual(self.js_errors, [])

    # helpers -------------------------------------------------------------

    def new_browser_page(self):
        """A second, separate browser session: a different person or device."""
        context = self.browser.new_context()
        self.addCleanup(context.close)
        return context.new_page()

    def item_input(self, page=None):
        return (page or self.page).get_by_placeholder("Enter a to-do item")

    def add_list_item(self, text, page=None):
        page = page or self.page
        rows = page.locator("#id_list_table tr")
        count = rows.count()
        self.item_input(page).fill(text)
        self.item_input(page).press("Enter")
        expect(page.locator("#id_list_table tr")).to_have_count(count + 1)

    def expect_row(self, text, page=None):
        expect((page or self.page).locator("#id_list_table tr").filter(has_text=text)).to_have_count(1)

    def log_in(self, email, page=None):
        """Log in the way a user does: request an email, open its link, confirm."""
        page = page or self.page
        sent_before = len(mail.outbox)
        page.goto(self.live_server_url)
        page.get_by_placeholder("your@email.com").fill(email)
        page.get_by_role("button", name="Log in").click()
        expect(page.get_by_text("Check your email")).to_be_visible()
        self.assertEqual(len(mail.outbox), sent_before + 1)
        message = mail.outbox[-1]
        self.assertEqual(message.to, [email])
        url = re.search(r"http://\S+", message.body).group(0)
        page.goto(url)
        page.get_by_role("button", name="Log me in").click()
        expect(page.locator("#id_logged_in_as")).to_have_text(email)
