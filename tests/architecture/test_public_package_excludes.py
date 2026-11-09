"""공개 패키지: 실제 `git archive HEAD` 산출물이 내부 파일을 빼고 제품 필수 파일은 남긴다."""
import io
import os
import re
import subprocess
import tarfile
import tempfile
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
MUST_EXCLUDE = (
    "AGENTS.md", "CLAUDE.md", "GEMINI.md", "PROJECT_RULES.md", "CHANGELOG.md",
    ".codex/config.toml", ".agents/skills/mtd-scoped-verification/SKILL.md",
    "docs/agent-dispatch-runbook.md", "docs/deployment-runbook.md", "docs/review-notes.md", "docs/backlog.md",
    "apps/open-trading-api/CLAUDE.md", "scripts/agent_ops.py", "tests/agent_ops/test_agent_ops.py",
)
MUST_KEEP = (
    "README.md", "NOTICE", "LICENSES/Apache-2.0.txt", "docker-compose.yml", ".env.example",
    "scripts/deploy-compose.sh", "scripts/init-dev-env.sh", "scripts/package-public.sh",
    "docs/public-deploy.md", "docs/project-contracts.md",
)
LINK_DOCS = ("README.md", "docs/public-deploy.md", "docs/open-trading-api/README.md",
             "docs/open-trading-api/system-status-operator-runbook.md",
             "docs/open-trading-api/runtime-architecture-and-storage.md", "PROJECT_STRUCTURE_AND_SERVICES.md")


def _archive() -> tuple[set[str], int]:
    data = subprocess.run(["git", "archive", "--format=tar", "HEAD"], cwd=ROOT, check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        members = tar.getmembers()
    return {m.name for m in members if m.isfile() or m.issym()}, sum(1 for m in members if m.issym())


@pytest.fixture(scope="module")
def public() -> set[str]:
    return _archive()[0]


def test_internal_paths_absent_and_product_files_kept(public):
    assert not [p for p in MUST_EXCLUDE if p in public]
    assert not [p for p in public if p.startswith(("docs/jobs/", ".sol-logs/", ".claude/", ".team/", "docs/agent-"))]
    assert [p for p in MUST_KEEP if p not in public] == []


def test_no_nested_instructions_runbook_or_sol_logs(public):
    assert not [p for p in public if re.search(r"(^|/)(CLAUDE|AGENTS|GEMINI|PROJECT_RULES)\.md$", p)]
    assert not [p for p in public if "deployment-runbook" in p or ".sol-logs" in p]


def test_symlink_count_matches_tracked_non_excluded_links(public):
    _, links = _archive()
    ls = subprocess.run(["git", "ls-files", "-s"], cwd=ROOT, check=True, capture_output=True, text=True).stdout
    tracked = [l.split("\t", 1)[1] for l in ls.splitlines() if l.startswith("120000")]
    assert links == len([p for p in tracked if p in public])


def test_readme_has_no_personal_traces_and_public_links_resolve(public):
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    assert not re.search(r"10\.20\.10\.\d+|/home/[a-z]", readme)
    broken = []
    for doc in LINK_DOCS:
        base = Path(doc).parent
        for target in re.findall(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", (ROOT / doc).read_text(encoding="utf-8")):
            if "://" in target or target.startswith("mailto:"):
                continue
            norm = os.path.normpath(str(base / target))
            if not any(p == norm or p.startswith(norm.rstrip("/") + "/") for p in public):
                broken.append(f"{doc}: {target}")
    assert broken == []


def test_package_script_builds_mirror_with_git_head_and_exclusions(public):
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "mirror"
        res = subprocess.run(["bash", "scripts/package-public.sh", str(out)], cwd=ROOT, capture_output=True, text=True)
        assert res.returncode == 0, res.stderr
        head = subprocess.run(["git", "-C", str(out), "rev-parse", "--verify", "HEAD"], capture_output=True, text=True)
        assert head.returncode == 0 and len(head.stdout.strip()) == 40
        listed = subprocess.run(["git", "-C", str(out), "ls-files", "-z"], capture_output=True).stdout
        assert {p.decode() for p in listed.split(b"\0") if p} == public
        assert not (out / "CLAUDE.md").exists() and not (out / "docs/deployment-runbook.md").exists()
        assert (out / "scripts/deploy-compose.sh").exists()
