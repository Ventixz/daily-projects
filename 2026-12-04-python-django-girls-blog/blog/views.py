from django.conf import settings
from django.contrib import messages
from django.contrib.auth.decorators import login_required
from django.core.exceptions import PermissionDenied
from django.core.paginator import Paginator
from django.db.models import Count, Q
from django.http import Http404
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.http import require_POST

from .forms import CommentForm, PostForm
from .models import Comment, Post


def _visible_post_or_404(pk, user):
    """Fetch a post the user may see. A draft someone else wrote is a 404,
    not a 403, so its existence doesn't leak."""
    post = get_object_or_404(Post.objects.select_related("author"), pk=pk)
    if not post.is_visible_to(user):
        raise Http404("No Post matches the given query.")
    return post


def _editable_post_or_error(pk, user):
    post = _visible_post_or_404(pk, user)
    if not post.can_edit(user):
        raise PermissionDenied("Only the author can change this post.")
    return post


def post_list(request):
    posts = (
        Post.objects.published()
        .select_related("author")
        .annotate(approved_count=Count("comments", filter=Q(comments__approved_comment=True)))
        .order_by("-published_date")
    )
    page = Paginator(posts, settings.BLOG_POSTS_PER_PAGE).get_page(request.GET.get("page"))
    return render(request, "blog/post_list.html", {"page": page, "posts": page.object_list})


def post_detail(request, pk):
    post = _visible_post_or_404(pk, request.user)
    comments = post.comments.all()
    if not post.can_edit(request.user):
        comments = comments.filter(approved_comment=True)
    return render(
        request,
        "blog/post_detail.html",
        {
            "post": post,
            "comments": comments,
            "can_edit": post.can_edit(request.user),
            "comment_form": CommentForm() if post.is_published else None,
        },
    )


@login_required
def post_new(request):
    form = PostForm(request.POST or None)
    if request.method == "POST" and form.is_valid():
        post = form.save(commit=False)
        post.author = request.user
        post.save()
        messages.success(request, "Draft saved. Publish it when you're ready.")
        return redirect(post)
    return render(request, "blog/post_edit.html", {"form": form, "is_new": True})


@login_required
def post_edit(request, pk):
    post = _editable_post_or_error(pk, request.user)
    form = PostForm(request.POST or None, instance=post)
    if request.method == "POST" and form.is_valid():
        # Editing never touches published_date: fixing a typo must not bump
        # an old post back to the top of the front page.
        form.save()
        messages.success(request, "Post updated.")
        return redirect(post)
    return render(request, "blog/post_edit.html", {"form": form, "post": post, "is_new": False})


@login_required
def post_draft_list(request):
    drafts = Post.objects.drafts().select_related("author").order_by("-created_date")
    if not request.user.is_superuser:
        drafts = drafts.filter(author=request.user)
    return render(request, "blog/post_draft_list.html", {"posts": drafts})


@login_required
@require_POST
def post_publish(request, pk):
    post = _editable_post_or_error(pk, request.user)
    post.publish()
    messages.success(request, "Published.")
    return redirect(post)


@login_required
def post_remove(request, pk):
    post = _editable_post_or_error(pk, request.user)
    if request.method == "POST":
        post.delete()
        messages.success(request, f"Deleted “{post.title}”.")
        return redirect("post_list")
    return render(request, "blog/post_confirm_delete.html", {"post": post})


def add_comment_to_post(request, pk):
    post = _visible_post_or_404(pk, request.user)
    if not post.is_published:
        raise Http404("Comments open once the post is published.")
    form = CommentForm(request.POST or None)
    if request.method == "POST" and form.is_valid():
        comment = form.save(commit=False)
        comment.post = post
        comment.save()
        messages.info(request, "Thanks! Your comment will appear once the author approves it.")
        return redirect(post)
    return render(request, "blog/add_comment_to_post.html", {"form": form, "post": post})


def _moderatable_comment(pk, user):
    comment = get_object_or_404(Comment.objects.select_related("post"), pk=pk)
    _editable_post_or_error(comment.post_id, user)
    return comment


@login_required
@require_POST
def comment_approve(request, pk):
    comment = _moderatable_comment(pk, request.user)
    comment.approve()
    return redirect(comment.post)


@login_required
@require_POST
def comment_remove(request, pk):
    comment = _moderatable_comment(pk, request.user)
    post = comment.post
    comment.delete()
    return redirect(post)
