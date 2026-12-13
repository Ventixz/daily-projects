from django.test import TestCase

from accounts.models import User
from lists.forms import (
    DUPLICATE_ITEM_ERROR,
    EMPTY_ITEM_ERROR,
    TOO_LONG_ERROR,
    ExistingListItemForm,
    NewListForm,
)
from lists.models import Item, List


class NewListFormTest(TestCase):
    def test_blank_and_whitespace_items_are_invalid(self):
        for text in ["", "   ", "\t\n"]:
            form = NewListForm(data={"text": text})
            self.assertFalse(form.is_valid())
            self.assertEqual(form.errors["text"], [EMPTY_ITEM_ERROR])

    def test_too_long_item_is_invalid(self):
        form = NewListForm(data={"text": "x" * 301})
        self.assertFalse(form.is_valid())
        self.assertEqual(form.errors["text"], [TOO_LONG_ERROR])

    def test_text_is_stripped(self):
        form = NewListForm(data={"text": "  milk  "})
        self.assertTrue(form.is_valid())
        self.assertEqual(form.save().name, "milk")

    def test_save_creates_list_and_first_item(self):
        form = NewListForm(data={"text": "do me"})
        form.is_valid()
        list_ = form.save()
        self.assertEqual(List.objects.get(), list_)
        self.assertEqual(Item.objects.get().text, "do me")
        self.assertIsNone(list_.owner)

    def test_save_sets_owner_for_a_logged_in_user(self):
        user = User.objects.create(email="a@b.com")
        form = NewListForm(data={"text": "do me"})
        form.is_valid()
        self.assertEqual(form.save(owner=user).owner, user)


class ExistingListItemFormTest(TestCase):
    def test_saves_to_the_given_list(self):
        list_ = List.objects.create()
        form = ExistingListItemForm(for_list=list_, data={"text": "hi"})
        self.assertTrue(form.is_valid())
        item = form.save()
        self.assertEqual(item.list, list_)

    def test_duplicate_item_is_a_form_error(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="no twins!")
        form = ExistingListItemForm(for_list=list_, data={"text": "no twins!"})
        self.assertFalse(form.is_valid())
        self.assertEqual(form.errors["text"], [DUPLICATE_ITEM_ERROR])

    def test_duplicate_check_happens_after_stripping(self):
        list_ = List.objects.create()
        Item.objects.create(list=list_, text="eggs")
        form = ExistingListItemForm(for_list=list_, data={"text": " eggs "})
        self.assertFalse(form.is_valid())

    def test_same_text_in_another_list_is_fine(self):
        Item.objects.create(list=List.objects.create(), text="eggs")
        form = ExistingListItemForm(for_list=List.objects.create(), data={"text": "eggs"})
        self.assertTrue(form.is_valid())
