import re

from playwright.sync_api import expect

from functional_tests.base import FunctionalTest


class NewVisitorTest(FunctionalTest):
    def test_can_start_a_list_and_retrieve_it_later(self):
        # Edith has heard about a cool new online to-do app. She goes to its home page.
        self.page.goto(self.live_server_url)
        expect(self.page).to_have_title(re.compile("To-Do"))
        expect(self.page.locator("h1")).to_have_text("Start a new To-Do list")

        # She is invited to enter a to-do item straight away, and the box has focus.
        expect(self.item_input()).to_be_focused()

        # She types "Buy peacock feathers" and hits enter: the page lists it.
        self.item_input().fill("Buy peacock feathers")
        self.item_input().press("Enter")
        expect(self.page.locator("#id_list_table")).to_contain_text("1: Buy peacock feathers")

        # She adds another item, "Use peacock feathers to make a fly".
        self.add_list_item("Use peacock feathers to make a fly")
        self.expect_row("1: Buy peacock feathers")
        self.expect_row("2: Use peacock feathers to make a fly")

        # A refresh doesn't add the last item again (Post/Redirect/Get).
        self.page.reload()
        expect(self.page.locator("#id_list_table tr")).to_have_count(2)

    def test_multiple_users_get_lists_at_different_urls(self):
        self.page.goto(self.live_server_url)
        self.add_list_item("Buy peacock feathers")
        edith_url = self.page.url
        self.assertRegex(edith_url, r"/lists/[0-9a-f-]{36}/$")

        # Francis comes along in his own browser: none of Edith's list is visible.
        francis = self.new_browser_page()
        francis.goto(self.live_server_url)
        expect(francis.locator("body")).not_to_contain_text("Buy peacock feathers")

        # He starts his own list and gets his own URL.
        self.add_list_item("Buy milk", page=francis)
        self.assertRegex(francis.url, r"/lists/[0-9a-f-]{36}/$")
        self.assertNotEqual(francis.url, edith_url)
        expect(francis.locator("body")).not_to_contain_text("Buy peacock feathers")
        self.expect_row("1: Buy milk", page=francis)

    def test_layout_centers_the_input_box(self):
        self.page.set_viewport_size({"width": 1024, "height": 768})
        self.page.goto(self.live_server_url)
        box = self.item_input().bounding_box()
        self.assertAlmostEqual(box["x"] + box["width"] / 2, 512, delta=10)

        # Still centred on the list page, and the stylesheet really loaded.
        self.add_list_item("testing")
        box = self.item_input().bounding_box()
        self.assertAlmostEqual(box["x"] + box["width"] / 2, 512, delta=10)

    def test_fits_a_phone_screen_without_sideways_scrolling(self):
        self.page.set_viewport_size({"width": 375, "height": 667})
        self.page.goto(self.live_server_url)
        self.add_list_item("x" * 200)
        overflow = self.page.evaluate("document.documentElement.scrollWidth - window.innerWidth")
        self.assertLessEqual(overflow, 0)
