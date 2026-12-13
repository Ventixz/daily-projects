from playwright.sync_api import expect

from functional_tests.base import FunctionalTest


class ItemValidationTest(FunctionalTest):
    def error(self):
        return self.page.locator(".invalid-feedback")

    def test_cannot_add_empty_list_items(self):
        # Edith hits Enter on an empty input box.
        self.page.goto(self.live_server_url)
        self.item_input().press("Enter")

        # The page tells her items can't be blank, and marks the box invalid.
        expect(self.error()).to_have_text("You can't have an empty list item")
        expect(self.item_input()).to_have_attribute("aria-invalid", "true")

        # She tries again with some text, which works.
        self.add_list_item("Buy milk")

        # Perversely, she now submits a second blank item, and gets the same warning.
        self.item_input().fill("   ")
        self.item_input().press("Enter")
        expect(self.error()).to_have_text("You can't have an empty list item")
        expect(self.page.locator("#id_list_table tr")).to_have_count(1)

        # She can fix it by filling in some text.
        self.add_list_item("Make tea")
        self.expect_row("1: Buy milk")
        self.expect_row("2: Make tea")

    def test_cannot_add_duplicate_items(self):
        self.page.goto(self.live_server_url)
        self.add_list_item("Buy wellies")

        # She accidentally tries to enter a duplicate item.
        self.item_input().fill("Buy wellies")
        self.item_input().press("Enter")

        # She sees a helpful error message, and her text is still in the box.
        expect(self.error()).to_have_text("You've already got this in your list")
        expect(self.item_input()).to_have_value("Buy wellies")
        expect(self.page.locator("#id_list_table tr")).to_have_count(1)

    def test_error_messages_are_cleared_on_input(self):
        # Edith starts a list and causes a validation error.
        self.page.goto(self.live_server_url)
        self.add_list_item("Banter too thick")
        self.item_input().fill("Banter too thick")
        self.item_input().press("Enter")
        expect(self.error()).to_be_visible()

        # She starts typing to clear the error, and it goes away.
        self.item_input().press_sequentially("a")
        expect(self.error()).to_be_hidden()
        expect(self.item_input()).not_to_have_attribute("aria-invalid", "true")
