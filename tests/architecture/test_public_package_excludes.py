"""공개 패키지: 실제 `git archive HEAD` 산출물이 내부 파일을 빼고 제품 필수 파일은 남긴다."""
import io
import os
import re
import subprocess
import tarfile
from pathlib import Path

import pytest

from architecture._public_package_helpers import (
    GENERIC_HOST_USERS,
    HOME_ALLOW_RE,
    HOME_RE,
    PRIVATE_IP_RE,
    SYSTEMD_UNIT_RE,
    assert_check_public_push_blocks_host_home_paths_and_allows_safe_patterns,
    assert_docs_jobs_archive_not_tracked_and_codex_config_valid_toml,
    assert_package_script_builds_mirror,
    public_archive,
)

ROOT = Path(__file__).resolve().parents[2]
MUST_EXCLUDE = (
    "AGENTS.md", "CLAUDE.md", "GEMINI.md", "PROJECT_RULES.md", "CHANGELOG.md",
    ".codex/config.toml", ".agents/skills/mtd-scoped-verification/SKILL.md",
    "docs/agent-dispatch-runbook.md", "docs/deployment-runbook.md", "docs/review-notes.md", "docs/backlog.md",
    "docs/data-volume-cutover-matrix-20260901.md", "docs/tradingagents/README.md",
    "docs/tradingagents/ops-ta-f7-live-verdict-20260829.json",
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
TRACE_SCAN_SELF = frozenset({"scripts/check-public-push.sh", "tests/architecture/test_public_package_excludes.py"})


def _archive() -> tuple[set[str], int]:
    return public_archive(ROOT)


@pytest.fixture(scope="module")
def public() -> set[str]:
    return _archive()[0]


def test_internal_paths_absent_and_product_files_kept(public):
    assert not [p for p in MUST_EXCLUDE if p in public]
    assert not [p for p in public if p.startswith(("docs/jobs/", ".sol-logs/", ".claude/", ".team/", "docs/agent-",
                                                   "docs/tradingagents/", "docs/data-volume-cutover-matrix-"))]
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


def test_public_archive_has_no_personal_traces_across_all_files():
    data = subprocess.run(["git", "archive", "--format=tar", "HEAD"], cwd=ROOT, check=True, capture_output=True).stdout
    host_user = Path.home().name
    host_re = re.compile(rf"(?<![A-Za-z0-9._-]){re.escape(host_user)}(?![A-Za-z0-9._-])") if len(host_user) >= 4 and host_user.lower() not in GENERIC_HOST_USERS else None
    scanned, hits = 0, []
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        for m in tar.getmembers():
            if not m.isfile() or m.name in TRACE_SCAN_SELF:
                continue
            raw = tar.extractfile(m).read()
            try:
                text = raw.decode("utf-8")
            except UnicodeDecodeError:
                continue
            scanned += 1
            if PRIVATE_IP_RE.search(text):
                hits.append(f"{m.name}: 사설 개발망 주소")
            if SYSTEMD_UNIT_RE.search(text):
                hits.append(f"{m.name}: systemd 사용자 단위")
            if any(not HOME_ALLOW_RE.match(g.group(2)) for g in HOME_RE.finditer(text)):
                hits.append(f"{m.name}: 호스트 홈 경로")
            if host_re and host_re.search(text):
                hits.append(f"{m.name}: 호스트 사용자명")
    assert scanned > 100
    assert hits == []


def test_package_script_builds_mirror_with_git_head_and_exclusions(public):
    assert_package_script_builds_mirror(
        ROOT,
        public,
        extra_absent_paths=("docs/data-volume-cutover-matrix-20260901.md", "docs/tradingagents"),
        extra_absent_prefixes=("docs/tradingagents",),
    )


def test_docs_jobs_archive_not_tracked_and_codex_config_valid_toml():
    assert_docs_jobs_archive_not_tracked_and_codex_config_valid_toml(ROOT)


def test_check_public_push_blocks_host_home_paths_and_allows_safe_patterns():
    """scripts/check-public-push.sh 가 호스트 홈 경로 추가를 차단하고 컨테이너·자리표시·URL·삭제 줄은 허용한다."""
    assert_check_public_push_blocks_host_home_paths_and_allows_safe_patterns(ROOT)
