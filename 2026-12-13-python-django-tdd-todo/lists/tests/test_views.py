import uuid
from unittest import mock

from django.db import IntegrityError
from django.test import TestCase
from django.utils.html import escape

from accounts.models import User
from lists.forms import DUPLICATE_ITEM_ERROR, EMPTY_ITEM_ERROR
from lists.models import Item, List


class HomePageTest(TestCase):
    def test_uses_home_template_with_a_form_posting_to_new_list(self):
        response = self.client.get("/")
        self.assertTemplateUsed(response, "home.html")
        self.assertContains(response, 'action="/lists/new"')
        self.assertContains(response, 'name="text"')

    def test_post_to_home_is_not_allowed(self):
        self.assertEqual(self.client.post("/", {"text": "x"}).status_code, 405)

    def test_form_has_csrf_token(self):
        self.assertContains(self.client.get("/"), "csrfmiddlewaretoken")


class NewListTest(TestCase):
    def test_saves_and_redirects_to_the_new_list(self):
        response = self.client.post("/lists/new", {"text": "A new list item"})
        list_ = List.objects.get()
        self.assertEqual(list_.item_set.get().text, "A new list item")
        self.assertRedirects(response, f"/lists/{list_.id}/")

    def test_get_is_not_allowed(self):
        self.assertEqual(self.client.get("/lists/new").status_code, 405)

    def test_invalid_input_renders_home_with_error_and_saves_nothing(self):
        response = self.client.post("/lists/new", {"text": ""})
        self.assertEqual(response.status_code, 422)
        self.assertTemplateUsed(response, "home.html")
        self.assertContains(response, escape(EMPTY_ITEM_ERROR), status_code=422)
        self.assertContains(response, 'aria-invalid="true"', status_code=422)
        self.assertEqual(List.objects.count(), 0)
        self.assertEqual(Item.objects.count(), 0)

    def test_list_is_unowned_when_logged_out(self):
        self.client.post("/lists/new", {"text": "x"})
        self.assertIsNone(List.objects.get().owner)

    def test_list_owner_is_saved_when_logged_in(self):
        user = User.objects.create(email="a@b.com")
        self.client.force_login(user)
        self.client.post("/lists/new", {"text": "new item"})
        self.assertEqual(List.objects.get().owner, user)

    def test_item_text_is_escaped(self):
        response = self.client.post("/lists/new", {"text": "<script>alert(1)</script>"}, follow=True)
        self.assertNotContains(response, "<script>alert(1)</script>")
        self.assertContains(response, "&lt;script&gt;alert(1)&lt;/script&gt;")


class ListViewTest(TestCase):
    def post_item(self, list_, text):
        return self.client.post(f"/lists/{list_.id}/", {"text": text})

    def test_uses_list_template_and_shows_only_that_lists_items(self):
        correct = List.objects.create()
        Item.objects.create(list=correct, text="itemey 1")
        Item.objects.create(list=correct, text="itemey 2")
        other = List.objects.create()
        Item.objects.create(list=other, text="other list item")

        response = self.client.get(f"/lists/{correct.id}/")
        self.assertTemplateUsed(response, "list.html")
        self.assertContains(response, "1: itemey 1")
        self.assertContains(response, "2: itemey 2")
        self.assertNotContains(response, "other list item")
        self.assertEqual(response.context["list"], correct)

    def test_unknown_list_is_404(self):
        self.assertEqual(self.client.get(f"/lists/{uuid.uuid4()}/").status_code, 404)

    def test_non_uuid_list_id_is_404(self):
        self.assertEqual(self.client.get("/lists/1/").status_code, 404)

    def test_form_posts_to_the_list_url(self):
        list_ = List.objects.create()
        self.assertContains(self.client.get(f"/lists/{list_.id}/"), f'action="/lists/{list_.id}/"')

    def test_post_saves_to_existing_list_and_redirects(self):
        other, correct = List.objects.create(), List.objects.create()
        response = self.post_item(correct, "A new item for an existing list")
        item = Item.objects.get()
        self.assertEqual(item.list, correct)
        self.assertRedirects(response, f"/lists/{correct.id}/")
        self.assertEqual(other.item_set.count(), 0)

    def test_empty_item_shows_error_and_saves_nothing(self):
        list_ = List.objects.create()
        response = self.post_item(list_, "")
        self.assertEqual(response.status_code, 422)
        self.assertTemplateUsed(response, "list.html")
        self.assertContains(response, escape(EMPTY_ITEM_ERROR), status_code=422)
        self.assertEqual(Item.objects.count(), 0)

    def test_duplicate_item_shows_error_on_the_list_page(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="textey")
        response = self.post_item(list_, "textey")
        self.assertContains(response, escape(DUPLICATE_ITEM_ERROR), status_code=422)
        self.assertEqual(Item.objects.count(), 1)

    def test_invalid_input_is_kept_in_the_box(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="textey")
        response = self.post_item(list_, "textey")
        self.assertContains(response, 'value="textey"', status_code=422)

    def test_race_on_duplicate_becomes_a_form_error_not_a_500(self):
        list_ = List.objects.create()
        with mock.patch("lists.forms.ExistingListItemForm.save", side_effect=IntegrityError):
            response = self.post_item(list_, "racey")
        self.assertContains(response, escape(DUPLICATE_ITEM_ERROR), status_code=422)

    def test_anonymous_list_says_it_is_public(self):
        list_ = List.objects.create()
        self.assertContains(self.client.get(f"/lists/{list_.id}/"), "Anyone with this link")


class ListAccessTest(TestCase):
    def setUp(self):
        self.owner = User.objects.create(email="owner@example.com")
        self.friend = User.objects.create(email="friend@example.com")
        self.stranger = User.objects.create(email="stranger@example.com")
        self.list = List.objects.create(owner=self.owner)
        Item.objects.create(list=self.list, text="secret plans")
        self.list.shared_with.add(self.friend)
        self.url = f"/lists/{self.list.id}/"

    def test_owner_and_sharee_can_view(self):
        for user in [self.owner, self.friend]:
            self.client.force_login(user)
            self.assertContains(self.client.get(self.url), "secret plans")

    def test_sharee_can_add_items(self):
        self.client.force_login(self.friend)
        self.client.post(self.url, {"text": "from a friend"})
        self.assertEqual(self.list.item_set.count(), 2)

    def test_stranger_and_anonymous_get_404_for_get_and_post(self):
        for user in [self.stranger, None]:
            self.client.logout()
            if user:
                self.client.force_login(user)
            self.assertEqual(self.client.get(self.url).status_code, 404)
            self.assertEqual(self.client.post(self.url, {"text": "sneaky"}).status_code, 404)
        self.assertEqual(self.list.item_set.count(), 1)

    def test_share_form_shown_to_owner_only(self):
        self.client.force_login(self.owner)
        self.assertContains(self.client.get(self.url), 'id="id_sharee"')
        self.client.force_login(self.friend)
        self.assertNotContains(self.client.get(self.url), 'id="id_sharee"')


class ShareListTest(TestCase):
    def setUp(self):
        self.owner = User.objects.create(email="owner@example.com")
        self.list = List.objects.create(owner=self.owner)
        self.url = f"/lists/{self.list.id}/share"

    def test_owner_can_share_with_a_new_email(self):
        self.client.force_login(self.owner)
        response = self.client.post(self.url, {"sharee": "Friend@Example.com"})
        self.assertRedirects(response, self.list.get_absolute_url())
        self.assertEqual([u.email for u in self.list.shared_with.all()], ["friend@example.com"])

    def test_sharing_twice_is_harmless(self):
        self.client.force_login(self.owner)
        self.client.post(self.url, {"sharee": "f@example.com"})
        self.client.post(self.url, {"sharee": "f@example.com"})
        self.assertEqual(self.list.shared_with.count(), 1)

    def test_cannot_share_with_yourself(self):
        self.client.force_login(self.owner)
        self.client.post(self.url, {"sharee": "owner@example.com"})
        self.assertEqual(self.list.shared_with.count(), 0)

    def test_invalid_email_is_rejected(self):
        self.client.force_login(self.owner)
        self.client.post(self.url, {"sharee": "not-an-email"})
        self.assertEqual(self.list.shared_with.count(), 0)

    def test_sharee_cannot_reshare(self):
        friend = User.objects.create(email="friend@example.com")
        self.list.shared_with.add(friend)
        self.client.force_login(friend)
        self.assertEqual(self.client.post(self.url, {"sharee": "x@example.com"}).status_code, 404)

    def test_stranger_gets_404(self):
        self.client.force_login(User.objects.create(email="s@example.com"))
        self.assertEqual(self.client.post(self.url, {"sharee": "x@example.com"}).status_code, 404)

    def test_anonymous_is_sent_home(self):
        response = self.client.post(self.url, {"sharee": "x@example.com"})
        self.assertEqual(response.status_code, 302)
        self.assertEqual(self.list.shared_with.count(), 0)

    def test_unowned_list_cannot_be_shared(self):
        list_ = List.objects.create()
        self.client.force_login(self.owner)
        response = self.client.post(f"/lists/{list_.id}/share", {"sharee": "x@example.com"})
        self.assertEqual(response.status_code, 404)

    def test_get_is_not_allowed(self):
        self.client.force_login(self.owner)
        self.assertEqual(self.client.get(self.url).status_code, 405)


class MyListsTest(TestCase):
    def test_requires_login(self):
        response = self.client.get("/lists/mine/")
        self.assertEqual(response.status_code, 302)

    def test_shows_owned_and_shared_lists_but_not_others(self):
        me = User.objects.create(email="me@example.com")
        them = User.objects.create(email="them@example.com")
        mine = List.objects.create(owner=me)
        Item.objects.create(list=mine, text="my list")
        shared = List.objects.create(owner=them)
        Item.objects.create(list=shared, text="their shared list")
        shared.shared_with.add(me)
        private = List.objects.create(owner=them)
        Item.objects.create(list=private, text="their private list")

        self.client.force_login(me)
        response = self.client.get("/lists/mine/")
        self.assertContains(response, "my list")
        self.assertContains(response, mine.get_absolute_url())
        self.assertContains(response, "their shared list")
        self.assertNotContains(response, "their private list")

    def test_query_count_does_not_grow_with_number_of_lists(self):
        from django.db import connection
        from django.test.utils import CaptureQueriesContext

        me = User.objects.create(email="me@example.com")
        them = User.objects.create(email="them@example.com")
        self.client.force_login(me)

        def add_lists(n):
            for _ in range(n):
                mine, shared = List.objects.create(owner=me), List.objects.create(owner=them)
                Item.objects.create(list=mine, text="mine")
                Item.objects.create(list=shared, text="shared")
                shared.shared_with.add(me)

        def count_queries():
            with CaptureQueriesContext(connection) as ctx:
                self.client.get("/lists/mine/")
            return len(ctx)

        add_lists(1)
        one = count_queries()
        add_lists(5)
        self.assertEqual(count_queries(), one)
