"""공개 패키지: .gitattributes export-ignore 목록이 내부 파일을 빼고 제품 필수 파일은 남긴다."""
import io
import subprocess
import tarfile
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
MUST_EXCLUDE = ["AGENTS.md", "CLAUDE.md", "GEMINI.md", "PROJECT_RULES.md",
                ".codex/config.toml", ".agents", ".claude", "docs/jobs",
                "docs/agent-dispatch-runbook.md", "scripts/agent_ops.py", "tests/agent_ops"]
MUST_KEEP = ["README.md", "NOTICE", "docker-compose.yml", ".env.example",
             "scripts/deploy-compose.sh", "scripts/init-dev-env.sh", "docs/deployment-runbook.md"]


@pytest.fixture(scope="module")
def names():
    # --worktree-attributes: 커밋 전 .gitattributes 변경도 점검한다.
    data = subprocess.run(["git", "archive", "--worktree-attributes", "--format=tar", "HEAD"],
                          cwd=ROOT, check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        return tar.getnames()


@pytest.mark.parametrize("path", MUST_EXCLUDE)
def test_internal_paths_absent(names, path):
    assert not any(n == path or n.startswith(path + "/") for n in names), path


@pytest.mark.parametrize("path", MUST_KEEP)
def test_product_files_present(names, path):
    assert path in names, path
