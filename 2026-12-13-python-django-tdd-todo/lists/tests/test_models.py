from django.core.exceptions import ValidationError
from django.db import IntegrityError
from django.test import TestCase

from accounts.models import User
from lists.models import Item, List


class ItemModelTest(TestCase):
    def test_items_belong_to_a_list_and_keep_insertion_order(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="first")
        Item.objects.create(list=list_, text="second")
        self.assertEqual([i.text for i in list_.item_set.all()], ["first", "second"])

    def test_empty_item_fails_full_clean(self):
        item = Item(list=List.objects.create(), text="")
        with self.assertRaises(ValidationError):
            item.full_clean()

    def test_duplicate_text_in_one_list_is_rejected_by_the_database(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="bla")
        with self.assertRaises(IntegrityError):
            Item.objects.create(list=list_, text="bla")

    def test_same_text_is_fine_in_different_lists(self):
        Item.objects.create(list=List.objects.create(), text="bla")
        Item(list=List.objects.create(), text="bla").full_clean()  # no error

    def test_str_is_the_text(self):
        self.assertEqual(str(Item(text="some text")), "some text")


class ListModelTest(TestCase):
    def test_absolute_url_uses_the_uuid(self):
        list_ = List.objects.create()
        self.assertEqual(list_.get_absolute_url(), f"/lists/{list_.id}/")
        self.assertEqual(len(str(list_.id)), 36)

    def test_ids_are_not_sequential(self):
        a, b = List.objects.create(), List.objects.create()
        self.assertNotEqual(a.id.int + 1, b.id.int)

    def test_name_is_first_item_text(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="first item")
        Item.objects.create(list=list_, text="second item")
        self.assertEqual(list_.name, "first item")

    def test_name_of_empty_list_is_blank(self):
        self.assertEqual(List.objects.create().name, "")

    def test_owner_is_optional(self):
        List.objects.create().full_clean()

    def test_deleting_a_list_deletes_its_items(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="x")
        list_.delete()
        self.assertEqual(Item.objects.count(), 0)


class ListVisibilityTest(TestCase):
    def setUp(self):
        self.owner = User.objects.create(email="owner@example.com")
        self.friend = User.objects.create(email="friend@example.com")
        self.stranger = User.objects.create(email="stranger@example.com")

    def test_unowned_list_is_visible_to_everyone(self):
        from django.contrib.auth.models import AnonymousUser

        list_ = List.objects.create()
        self.assertTrue(list_.can_be_seen_by(AnonymousUser()))
        self.assertTrue(list_.can_be_seen_by(self.stranger))

    def test_owned_list_is_visible_to_owner_and_sharees_only(self):
        from django.contrib.auth.models import AnonymousUser

        list_ = List.objects.create(owner=self.owner)
        list_.shared_with.add(self.friend)
        self.assertTrue(list_.can_be_seen_by(self.owner))
        self.assertTrue(list_.can_be_seen_by(self.friend))
        self.assertFalse(list_.can_be_seen_by(self.stranger))
        self.assertFalse(list_.can_be_seen_by(AnonymousUser()))
