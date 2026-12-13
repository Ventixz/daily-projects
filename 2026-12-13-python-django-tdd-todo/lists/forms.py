from django import forms
from django.core.exceptions import ValidationError
from django.db import transaction

from lists.models import Item, List

EMPTY_ITEM_ERROR = "You can't have an empty list item"
DUPLICATE_ITEM_ERROR = "You've already got this in your list"
TOO_LONG_ERROR = "Keep items under 300 characters"


class ItemForm(forms.ModelForm):
    class Meta:
        model = Item
        fields = ["text"]
        error_messages = {
            "text": {"required": EMPTY_ITEM_ERROR, "max_length": TOO_LONG_ERROR},
        }


class NewListForm(ItemForm):
    def save(self, owner=None):
        with transaction.atomic():
            list_ = List.objects.create(owner=owner if owner and owner.is_authenticated else None)
            Item.objects.create(list=list_, text=self.cleaned_data["text"])
        return list_


class ExistingListItemForm(ItemForm):
    def __init__(self, for_list, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.instance.list = for_list

    def validate_unique(self):
        # ModelForm skips the (list, text) constraint because "list" isn't a
        # form field. Check it ourselves so a duplicate becomes a form error,
        # not an IntegrityError.
        if self.instance.list.item_set.filter(text=self.cleaned_data.get("text")).exists():
            self.add_error("text", ValidationError(DUPLICATE_ITEM_ERROR, code="unique"))


class ShareForm(forms.Form):
    sharee = forms.EmailField(max_length=254)
