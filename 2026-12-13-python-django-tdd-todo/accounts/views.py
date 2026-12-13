import logging

from django.contrib import auth, messages
from django.core.mail import send_mail
from django.shortcuts import redirect, render
from django.urls import reverse
from django.views.decorators.http import require_http_methods, require_POST

from accounts.forms import EmailForm
from accounts.models import Token

logger = logging.getLogger(__name__)

EMAIL_SUBJECT = "Your login link for Superlists"
EMAIL_BODY = """\
Use this link to log in to Superlists:

{url}

It works once and expires in 15 minutes. If you didn't ask for it, ignore this email.
"""


@require_POST
def send_login_email(request):
    form = EmailForm(request.POST)
    if not form.is_valid():
        messages.error(request, "That doesn't look like an email address.")
        return redirect("home")
    email = form.cleaned_data["email"].lower()
    raw = Token.objects.create_for(email)
    url = request.build_absolute_uri(reverse("login") + "?token=" + raw)
    try:
        send_mail(EMAIL_SUBJECT, EMAIL_BODY.format(url=url), None, [email])
    except OSError:
        logger.exception("could not send login email")
        messages.error(request, "Sorry, we couldn't send the email. Try again in a minute.")
        return redirect("home")
    # Same message whether or not the address has an account, so the form
    # can't be used to find out who uses the site.
    messages.success(request, "Check your email: we've sent you a link you can use to log in.")
    return redirect("home")


@require_http_methods(["GET", "POST"])
def login(request):
    """GET shows a confirm button; only the POST spends the token.

    Mail scanners and link previews often fetch every URL in an email. If GET
    logged you in, they would use up the single-use token before you clicked.
    """
    if request.method == "GET":
        return render(request, "accounts/login.html", {"token": request.GET.get("token", "")})
    user = auth.authenticate(request, uid=request.POST.get("token", ""))
    if user is None:
        messages.error(request, "That login link is invalid or has expired. Ask for a new one.")
        return redirect("home")
    auth.login(request, user)
    return redirect("home")


@require_POST
def logout(request):
    if request.user.is_authenticated and request.POST.get("everywhere"):
        request.user.end_all_sessions()
    auth.logout(request)
    return redirect("home")
