from playwright.sync_api import expect

from functional_tests.base import FunctionalTest


class MyListsAndSharingTest(FunctionalTest):
    def test_logged_in_users_lists_are_saved_as_my_lists(self):
        self.log_in("edith@example.com")

        # She starts a list.
        self.add_list_item("Reticulate splines")
        self.add_list_item("Immanentize eschaton")
        first_list_url = self.page.url

        # She notices a "My lists" link and finds her list there, named after its first item.
        self.page.get_by_role("link", name="My lists").click()
        link = self.page.locator("#id_owned_lists").get_by_role("link", name="Reticulate splines")
        expect(link).to_be_visible()
        link.click()
        expect(self.page).to_have_url(first_list_url)

        # She starts another list, which also shows up.
        self.page.goto(self.live_server_url)
        self.add_list_item("Click cows")
        self.page.get_by_role("link", name="My lists").click()
        expect(self.page.locator("#id_owned_lists li")).to_have_count(2)

        # She logs out, and the "My lists" link disappears.
        self.page.get_by_role("button", name="Log out", exact=True).click()
        expect(self.page.get_by_role("link", name="My lists")).to_have_count(0)

        # Her list is private: logged out, its URL shows nothing.
        response = self.page.goto(first_list_url)
        self.assertEqual(response.status, 404)

    def test_sharing_a_list(self):
        # Edith makes a list while logged in.
        self.log_in("edith@example.com")
        self.add_list_item("Get help")
        list_url = self.page.url

        # Oni, in another browser, can't see it yet.
        oni = self.new_browser_page()
        self.log_in("oni@example.com", page=oni)
        self.assertEqual(oni.goto(list_url).status, 404)

        # Edith shares it with Oni.
        self.page.get_by_placeholder("your-friend@example.com").fill("oni@example.com")
        self.page.get_by_role("button", name="Share").click()
        expect(self.page.get_by_text("Shared with oni@example.com")).to_be_visible()
        expect(self.page.locator("#id_sharees")).to_contain_text("oni@example.com")

        # Oni finds it under "Lists shared with me", with Edith named as the owner.
        oni.goto(self.live_server_url)
        oni.get_by_role("link", name="My lists").click()
        oni.locator("#id_shared_lists").get_by_role("link", name="Get help").click()
        expect(oni.locator("#id_list_owner")).to_have_text("edith@example.com")

        # Oni can't reshare it, but can add an item.
        expect(oni.get_by_placeholder("your-friend@example.com")).to_have_count(0)
        self.add_list_item("Hi Edith!", page=oni)

        # Edith sees Oni's item when she reloads.
        self.page.reload()
        self.expect_row("2: Hi Edith!")

    def test_log_out_everywhere(self):
        laptop = self.page
        phone = self.new_browser_page()
        self.log_in("edith@example.com", page=laptop)
        self.log_in("edith@example.com", page=phone)

        laptop.get_by_role("link", name="My lists").click()
        laptop.get_by_role("button", name="Log out on every device").click()
        expect(laptop.locator("#id_logged_in_as")).to_have_count(0)

        phone.reload()
        expect(phone.locator("#id_logged_in_as")).to_have_count(0)
