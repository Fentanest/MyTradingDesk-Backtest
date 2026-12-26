"""Shared public-package / public-push contract test helpers (WTS <-> BT 0-diff)."""

from __future__ import annotations

import io
import os
import re
import subprocess
import tarfile
import tempfile
from pathlib import Path

CLEAN_GIT_ENV_NAMES = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
)

# Same judgment as scripts/check-public-push.sh home_path_re / home_allow_re.
HOME_RE = re.compile(
    r"(^|[^A-Za-z0-9._-])(((\\)?/home(\\)?/|(\\)?/Users(\\)?/|/mnt/[A-Za-z]/[Uu]sers/|-home-)[A-Za-z0-9._-]+"
    r"|[A-Za-z]:[\\/]+[Uu]sers[\\/]+[A-Za-z0-9._-]+)"
)
HOME_ALLOW_RE = re.compile(
    r"^((\\)?/home(\\)?/(appuser|node|runner|ubuntu|vscode|linuxbrew|user|username|yourname|your_user|example)"
    r"|(\\)?/Users(\\)?/(Shared|you|user|username|yourname|your_user|example)"
    r"|/mnt/[A-Za-z]/[Uu]sers/(user|username|yourname|your_user|example)"
    r"|-home-(appuser|node|runner|ubuntu|vscode|linuxbrew|user|username|yourname|your_user|example)"
    r"|[A-Za-z]:[\\/]+[Uu]sers[\\/]+(user|username|yourname|your_user|example))$"
)
PRIVATE_IP_RE = re.compile(r"10\.20\.10\.\d+")
SYSTEMD_UNIT_RE = re.compile(r"mytradingdesk-[a-z0-9_-]+@[A-Za-z0-9._-]+\.(?:service|timer)")
GENERIC_HOST_USERS = frozenset(
    {
        "root",
        "appuser",
        "node",
        "runner",
        "ubuntu",
        "vscode",
        "linuxbrew",
        "user",
        "username",
        "yourname",
        "your_user",
        "example",
        "shared",
        "admin",
        "guest",
        "nobody",
        "default",
    }
)


def clean_git_env() -> dict[str, str]:
    return {k: v for k, v in os.environ.items() if k not in CLEAN_GIT_ENV_NAMES}


def public_archive(root: Path) -> tuple[set[str], int]:
    """Return tracked archive member paths and symlink count from `git archive HEAD`."""
    data = subprocess.run(
        ["git", "archive", "--format=tar", "HEAD"],
        cwd=root,
        check=True,
        capture_output=True,
    ).stdout
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        members = tar.getmembers()
    return (
        {m.name for m in members if m.isfile() or m.issym()},
        sum(1 for m in members if m.issym()),
    )


def assert_package_script_builds_mirror(
    root: Path,
    public: set[str],
    *,
    extra_absent_paths: tuple[str, ...] = (),
    extra_absent_prefixes: tuple[str, ...] = (),
) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "mirror"
        res = subprocess.run(
            ["bash", "scripts/package-public.sh", str(out)],
            cwd=root,
            capture_output=True,
            text=True,
        )
        assert res.returncode == 0, res.stderr
        head = subprocess.run(
            ["git", "-C", str(out), "rev-parse", "--verify", "HEAD"],
            capture_output=True,
            text=True,
        )
        assert head.returncode == 0 and len(head.stdout.strip()) == 40
        listed = subprocess.run(
            ["git", "-C", str(out), "ls-files", "-z"], capture_output=True
        ).stdout
        tracked = {p.decode() for p in listed.split(b"\0") if p}
        assert tracked == public
        assert not (out / "CLAUDE.md").exists()
        assert not (out / "docs/deployment-runbook.md").exists()
        for rel in extra_absent_paths:
            assert not (out / rel).exists(), rel
        for prefix in extra_absent_prefixes:
            assert not [
                item for item in listed.split(b"\0") if item.startswith(prefix.encode())
            ], prefix
        assert (out / "scripts/deploy-compose.sh").exists()


def assert_package_script_ignores_inherited_repository_variables(
    root: Path, public: set[str]
) -> None:
    names = CLEAN_GIT_ENV_NAMES
    clean = clean_git_env()

    def git(repo: Path, *args: str) -> str:
        return subprocess.run(
            [
                "git",
                "-C",
                str(repo),
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                *args,
            ],
            env=clean,
            check=True,
            capture_output=True,
            text=True,
        ).stdout

    with tempfile.TemporaryDirectory() as tmp:
        other, out = Path(tmp) / "other", Path(tmp) / "mirror"
        other.mkdir()
        git(other, "init", "-q")
        git(other, "commit", "-q", "--allow-empty", "-m", "base")
        (other / "pending.txt").write_text("x", encoding="utf-8")
        before = (
            git(other, "rev-parse", "HEAD"),
            git(other, "status", "--porcelain"),
            (other / ".git/config").read_text(encoding="utf-8"),
        )
        env = dict(
            clean,
            GIT_DIR=str(other / ".git"),
            GIT_WORK_TREE=str(other),
            GIT_INDEX_FILE=str(other / ".git/index"),
        )
        res = subprocess.run(
            ["bash", "scripts/package-public.sh", str(out)],
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
        )
        assert res.returncode == 0, res.stderr
        assert (out / ".git").is_dir()
        assert (
            git(other, "rev-parse", "HEAD"),
            git(other, "status", "--porcelain"),
            (other / ".git/config").read_text(encoding="utf-8"),
        ) == before
        tracked = {p for p in git(out, "ls-files", "-z").split("\0") if p}
        assert tracked == public


def assert_docs_jobs_archive_not_tracked_and_codex_config_valid_toml(root: Path) -> None:
    import tomllib

    tracked_archive = subprocess.run(
        ["git", "ls-files", "docs/jobs/archive"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()
    assert tracked_archive == ""

    codex_cfg = (root / ".codex/config.toml").read_text(encoding="utf-8")
    parsed = tomllib.loads(codex_cfg)
    assert parsed.get("sandbox_workspace_write", {}).get("network_access") is True
    assert not re.search(r"/(?:home|Users)/[A-Za-z0-9._-]+", codex_cfg)


def assert_check_public_push_blocks_host_home_paths_and_allows_safe_patterns(
    root: Path,
) -> None:
    """scripts/check-public-push.sh blocks host home paths and allows container/placeholder/URL/removed lines."""
    clean = clean_git_env()
    script_src = (root / "scripts/check-public-push.sh").read_text(encoding="utf-8")
    linux_home = "/ho" + "me/alice/projects/repo"
    macos_home = "/Us" + "ers/alice/projects/repo"
    win_home = "C:\\Us" + "ers\\alice\\repo"
    file_url_home = "file:///ho" + "me/alice/repo"

    def git(repo: Path, *args: str) -> str:
        return subprocess.run(
            [
                "git",
                "-C",
                str(repo),
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                *args,
            ],
            env=clean,
            check=True,
            capture_output=True,
            text=True,
        ).stdout

    def run_check(repo: Path, env_extra: dict[str, str] | None = None):
        env = dict(clean, **(env_extra or {}))
        return subprocess.run(
            ["bash", str(repo / "scripts/check-public-push.sh"), "base", "HEAD"],
            cwd=repo,
            env=env,
            capture_output=True,
            text=True,
        )

    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp) / "repo"
        (repo / "scripts").mkdir(parents=True)
        (repo / "scripts/check-public-push.sh").write_text(script_src, encoding="utf-8")
        (repo / ".env").write_text("DUMMY_API_KEY=not_a_real_secret_123456\n", encoding="utf-8")
        (repo / "notes.md").write_text(f"legacy: {linux_home}\n", encoding="utf-8")
        git(repo, "init", "-q")
        git(repo, "add", "scripts/check-public-push.sh", "notes.md")
        git(repo, "commit", "-q", "-m", "base")
        git(repo, "branch", "base")

        # 1) Allowed: remove existing home path + add container/CI/placeholder/URL/slug.
        safe_text = "\n".join(
            [
                "container: /ho" + "me/appuser/.cache",
                "node: /ho" + "me/node/app",
                "ci: /ho" + "me/runner/work",
                "doc: /Us" + "ers/username/.local/bin/uv",
                "shared: /Us" + "ers/Shared/cache",
                "slug: my-home-page",
                "url: https://www1.example.com/e/m/home/event/123",
                "rel: data/tradingagents/home/reports/000660.KS",
            ]
        ) + "\n"
        (repo / "notes.md").write_text(safe_text, encoding="utf-8")
        git(repo, "add", "notes.md")
        git(repo, "commit", "-q", "-m", "sanitize old host paths")
        res = run_check(repo, {"HOME": "/ho" + "me/alice"})
        assert res.returncode == 0, res.stdout + res.stderr

        # 2) Blocked: Linux / macOS / Windows / file:// / JSON escape / WSL / Claude tmp /
        # allowlist prefix / HOME override / commit message.
        json_escaped = r"\/ho" + r"me\/alice\/repo"
        wsl_home = "/mnt/c/Us" + "ers/alice/repo"
        claude_tmp = "/tmp/claude-1000/-ho" + "me-alice-projects-repo"
        prefix_bypass = "/ho" + "me/user2/repo"
        custom_home = "/opt/al" + "ice"
        for label, content, msg, home_env in (
            ("linux", f"path = {linux_home}\n", "add linux path", "/ho" + "me/otheruser"),
            ("macos", f"path = {macos_home}\n", "add macos path", "/ho" + "me/otheruser"),
            ("windows", f"path = {win_home}\n", "add windows path", "/ho" + "me/otheruser"),
            ("file-url", f"link = {file_url_home}\n", "add file url", "/ho" + "me/otheruser"),
            ("json-escaped", f'{{"p":"{json_escaped}"}}\n', "add json path", "/ho" + "me/otheruser"),
            ("wsl", f"path = {wsl_home}\n", "add wsl path", "/ho" + "me/otheruser"),
            ("claude-tmp", f"tmp = {claude_tmp}\n", "add claude tmp", "/ho" + "me/otheruser"),
            ("prefix-bypass", f"path = {prefix_bypass}\n", "add user2 path", "/ho" + "me/otheruser"),
            ("custom-home-env", f"path = {custom_home}/work\n", "add custom home", custom_home),
            ("commit-msg", "clean line\n", f"ref {linux_home}", "/ho" + "me/otheruser"),
        ):
            git(repo, "checkout", "-q", "-B", f"case-{label}", "base")
            (repo / "case.md").write_text(content, encoding="utf-8")
            git(repo, "add", "case.md")
            git(repo, "commit", "-q", "-m", msg)
            res = run_check(repo, {"HOME": home_env})
            assert res.returncode == 1, f"{label} should fail: {res.stdout}\n{res.stderr}"
            assert "호스트 홈 경로" in res.stdout, f"{label}: {res.stdout}"
            assert "alice" not in res.stdout and "alice" not in res.stderr


__all__ = [
    "CLEAN_GIT_ENV_NAMES",
    "GENERIC_HOST_USERS",
    "HOME_ALLOW_RE",
    "HOME_RE",
    "PRIVATE_IP_RE",
    "SYSTEMD_UNIT_RE",
    "assert_check_public_push_blocks_host_home_paths_and_allows_safe_patterns",
    "assert_docs_jobs_archive_not_tracked_and_codex_config_valid_toml",
    "assert_package_script_builds_mirror",
    "assert_package_script_ignores_inherited_repository_variables",
    "clean_git_env",
    "public_archive",
]
