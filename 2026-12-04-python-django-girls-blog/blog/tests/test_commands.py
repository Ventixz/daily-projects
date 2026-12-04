import os
import subprocess
import sys
from io import StringIO
from pathlib import Path

from django.core.management import CommandError, call_command
from django.test import SimpleTestCase, TestCase

from blog.models import Comment, Post

PROJECT = Path(__file__).resolve().parents[2]


class SeedDemoTests(TestCase):
    def test_seed_creates_posts_and_refuses_twice(self):
        out = StringIO()
        call_command("seed_demo", "--password", "demo-pass-123", stdout=out)
        self.assertEqual(Post.objects.published().count(), 6)
        self.assertEqual(Post.objects.drafts().count(), 1)
        self.assertEqual(Comment.objects.filter(approved_comment=False).count(), 1)
        self.assertTrue(self.client.login(username="ola", password="demo-pass-123"))
        with self.assertRaises(CommandError):
            call_command("seed_demo", "--password", "x", stdout=out)


class SettingsTests(SimpleTestCase):
    def run_manage(self, *args, **env):
        full_env = {k: v for k, v in os.environ.items() if not k.startswith("DJANGO_")}
        full_env.update(env)
        return subprocess.run(
            [sys.executable, "manage.py", *args], cwd=PROJECT, env=full_env, capture_output=True, text=True
        )

    def test_production_requires_secret_key(self):
        r = self.run_manage("check", DJANGO_DEBUG="0")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("DJANGO_SECRET_KEY", r.stderr)

    def test_deploy_check_is_clean_in_production_mode(self):
        r = self.run_manage(
            "check", "--deploy", "--fail-level", "WARNING",
            DJANGO_DEBUG="0", DJANGO_SECURE="1", DJANGO_ALLOWED_HOSTS="blog.example.com",
            DJANGO_SECRET_KEY="k" * 20 + "a-long-random-production-secret-value-1234567890",
        )
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_no_missing_migrations(self):
        r = self.run_manage("makemigrations", "--check", "--dry-run")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
