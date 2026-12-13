from django.contrib import messages
from django.contrib.auth.decorators import login_required
from django.db import IntegrityError
from django.http import Http404
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.http import require_GET, require_http_methods, require_POST

from accounts.models import User
from lists.forms import DUPLICATE_ITEM_ERROR, ExistingListItemForm, ItemForm, NewListForm, ShareForm
from lists.models import List


def _get_visible_list(request, list_id):
    # 404 rather than 403 for someone else's list: it doesn't confirm the
    # list exists.
    list_ = get_object_or_404(List, id=list_id)
    if not list_.can_be_seen_by(request.user):
        raise Http404("No such list")
    return list_


@require_GET
def home_page(request):
    return render(request, "home.html", {"form": ItemForm()})


@require_POST
def new_list(request):
    form = NewListForm(data=request.POST)
    if not form.is_valid():
        return render(request, "home.html", {"form": form}, status=422)
    list_ = form.save(owner=request.user)
    return redirect(list_)


@require_http_methods(["GET", "POST"])
def view_list(request, list_id):
    list_ = _get_visible_list(request, list_id)
    form = ExistingListItemForm(for_list=list_)
    status = 200
    if request.method == "POST":
        form = ExistingListItemForm(for_list=list_, data=request.POST)
        if form.is_valid():
            try:
                form.save()
                return redirect(list_)  # Post/Redirect/Get: a refresh won't resubmit.
            except IntegrityError:
                # Two identical submissions raced past validate_unique.
                form.add_error("text", DUPLICATE_ITEM_ERROR)
        status = 422
    context = {
        "list": list_,
        "form": form,
        "is_owner": request.user.is_authenticated and list_.owner_id == request.user.pk,
    }
    if context["is_owner"]:
        context["share_form"] = ShareForm()
    return render(request, "list.html", context, status=status)


@require_POST
@login_required(login_url="home")
def share_list(request, list_id):
    list_ = _get_visible_list(request, list_id)
    if list_.owner_id != request.user.pk:
        raise Http404("No such list")
    form = ShareForm(data=request.POST)
    if not form.is_valid():
        messages.error(request, "That doesn't look like an email address.")
        return redirect(list_)
    email = form.cleaned_data["sharee"].lower()
    if email == request.user.email:
        messages.error(request, "That's you: you already have this list.")
        return redirect(list_)
    sharee, _ = User.objects.get_or_create(email=email)
    list_.shared_with.add(sharee)
    messages.success(request, f"Shared with {email}.")
    return redirect(list_)


@require_GET
@login_required(login_url="home")
def my_lists(request):
    return render(
        request,
        "my_lists.html",
        {
            "owned": request.user.lists.prefetch_related("item_set"),
            "shared": request.user.shared_lists.select_related("owner").prefetch_related("item_set"),
        },
    )
