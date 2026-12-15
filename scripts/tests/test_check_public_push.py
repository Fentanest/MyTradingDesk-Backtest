"""Temp-repository tests for scripts/check-public-push.sh (D547 email guard + mutation)."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT_PATH = REPO_ROOT / "scripts" / "check-public-push.sh"

FAKE_SECRET_EMAIL = "fake-owner@priv-check.invalid"
FAKE_PUBLIC_DEFAULT_EMAIL = "public-default@example.invalid"
FAKE_APP_SECRET = "super-secret-value-987654"


def _clean_git_env(extra: dict[str, str] | None = None) -> dict[str, str]:
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith("GIT_") and k != "PUBLIC_PUSH_SECRET_FILES"
    }
    env["GIT_AUTHOR_NAME"] = "Test User"
    env["GIT_AUTHOR_EMAIL"] = "ci@test.invalid"
    env["GIT_COMMITTER_NAME"] = "Test User"
    env["GIT_COMMITTER_EMAIL"] = "ci@test.invalid"
    if extra:
        env.update(extra)
    return env


def _git(repo: Path, *args: str) -> str:
    res = subprocess.run(
        ["git", "-C", str(repo), *args],
        env=_clean_git_env(),
        capture_output=True,
        text=True,
        check=True,
    )
    return res.stdout.strip()


def _init_temp_repo(tmp: Path, script_src: Path = SCRIPT_PATH) -> Path:
    repo = tmp / "repo"
    repo.mkdir()
    _git(repo, "init", "-b", "main")
    (repo / "scripts").mkdir()
    dst_script = repo / "scripts" / "check-public-push.sh"
    shutil.copy2(script_src, dst_script)
    dst_script.chmod(0o755)
    (repo / ".gitignore").write_text(".env\n.env.local\n", encoding="utf-8")
    (repo / ".env.example").write_text(
        f"PUBLIC_NOTIFY_CONTACT={FAKE_PUBLIC_DEFAULT_EMAIL}\n"
        "SEC_API_USER_AGENT=\n"
        "APP_SECRET=\n",
        encoding="utf-8",
    )
    (repo / "CHANGELOG.md").write_text(
        f"- legacy line mentioning {FAKE_SECRET_EMAIL}\n",
        encoding="utf-8",
    )
    _git(repo, "add", ".gitignore", ".env.example", "CHANGELOG.md", "scripts/check-public-push.sh")
    _git(repo, "commit", "-m", "initial base")
    _git(repo, "update-ref", "refs/remotes/origin/main", "HEAD")
    (repo / ".env").write_text(
        f"APP_SECRET={FAKE_APP_SECRET}\n"
        f'SEC_API_USER_AGENT="MyTradingDesk {FAKE_SECRET_EMAIL}"\n'
        f"PUBLIC_NOTIFY_CONTACT={FAKE_PUBLIC_DEFAULT_EMAIL}\n",
        encoding="utf-8",
    )
    return repo


def _run_check(repo: Path, extra_env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", str(repo / "scripts" / "check-public-push.sh"), "origin/main", "HEAD"],
        cwd=str(repo),
        env=_clean_git_env(extra_env),
        capture_output=True,
        text=True,
    )


class CheckPublicPushEmailGuardTests(unittest.TestCase):
    def test_1_added_line_with_secret_email_fails_without_printing_value(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            repo = _init_temp_repo(Path(td))
            (repo / "notes.md").write_text(
                f"contact: {FAKE_SECRET_EMAIL}\n", encoding="utf-8"
            )
            _git(repo, "add", "notes.md")
            _git(repo, "commit", "-m", "add notes")

            res = _run_check(repo)
            combined = res.stdout + res.stderr
            self.assertEqual(res.returncode, 1, combined)
            self.assertIn("SEC_API_USER_AGENT", combined)
            self.assertIn("notes.md", combined)
            self.assertNotIn(FAKE_SECRET_EMAIL, combined)

    def test_2_removed_line_only_redaction_passes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            repo = _init_temp_repo(Path(td))
            (repo / "CHANGELOG.md").write_text(
                "- legacy line mentioning <연락처 비공개>\n", encoding="utf-8"
            )
            _git(repo, "add", "CHANGELOG.md")
            _git(repo, "commit", "-m", "redact contact email from changelog")

            res = _run_check(repo)
            combined = res.stdout + res.stderr
            self.assertEqual(res.returncode, 0, combined)
            self.assertNotIn(FAKE_SECRET_EMAIL, combined)

    def test_3_commit_message_with_secret_email_fails_without_printing_value(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            repo = _init_temp_repo(Path(td))
            (repo / "README.md").write_text("clean content\n", encoding="utf-8")
            _git(repo, "add", "README.md")
            _git(repo, "commit", "-m", f"update docs for {FAKE_SECRET_EMAIL}")

            res = _run_check(repo)
            combined = res.stdout + res.stderr
            self.assertEqual(res.returncode, 1, combined)
            self.assertIn("SEC_API_USER_AGENT", combined)
            self.assertIn("메시지", combined)
            self.assertNotIn(FAKE_SECRET_EMAIL, combined)

    def test_4_env_example_public_default_email_is_excluded(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            repo = _init_temp_repo(Path(td))
            (repo / "docs.md").write_text(
                f"example contact {FAKE_PUBLIC_DEFAULT_EMAIL}\n", encoding="utf-8"
            )
            _git(repo, "add", "docs.md")
            _git(repo, "commit", "-m", f"document {FAKE_PUBLIC_DEFAULT_EMAIL}")

            res = _run_check(repo)
            combined = res.stdout + res.stderr
            self.assertEqual(res.returncode, 0, combined)

    def test_5_existing_secret_dash_s_behavior_unchanged(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            repo = _init_temp_repo(Path(td))
            (repo / "leak.txt").write_text(f"token={FAKE_APP_SECRET}\n", encoding="utf-8")
            _git(repo, "add", "leak.txt")
            _git(repo, "commit", "-m", "accidental token")

            res = _run_check(repo)
            combined = res.stdout + res.stderr
            self.assertEqual(res.returncode, 1, combined)
            self.assertIn("APP_SECRET", combined)
            self.assertNotIn(FAKE_APP_SECRET, combined)

    def test_6_mutation_removing_added_line_email_check_fails_to_catch_leak(self) -> None:
        original = SCRIPT_PATH.read_text(encoding="utf-8")
        mutated, count = re.subn(
            r"# EMAIL_ADDED_LINE_CHECK_BEGIN.*?# EMAIL_ADDED_LINE_CHECK_END",
            "# mutated: added-line email check removed",
            original,
            flags=re.S,
        )
        self.assertEqual(count, 1, "expected EMAIL_ADDED_LINE_CHECK block in script")

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mutated_script = tmp / "check-public-push-mutated.sh"
            mutated_script.write_text(mutated, encoding="utf-8")
            mutated_script.chmod(0o755)

            repo = _init_temp_repo(tmp, script_src=mutated_script)
            (repo / "notes.md").write_text(
                f"contact: {FAKE_SECRET_EMAIL}\n", encoding="utf-8"
            )
            _git(repo, "add", "notes.md")
            _git(repo, "commit", "-m", "add notes with leaked email")

            res = _run_check(repo)
            self.assertEqual(
                res.returncode,
                0,
                "mutated script without added-line check must miss the leak (proving test effectiveness)",
            )


if __name__ == "__main__":
    unittest.main()
