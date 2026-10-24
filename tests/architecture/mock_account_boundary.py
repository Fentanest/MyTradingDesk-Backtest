"""브로커 모의계좌 경계를 저장소 전체 실행 코드에 고정한다.

C1 결론: KIS/Kiwoom paper 자격증명·도메인·환경 선택자는 배포 코드에서
제거하고, 레거시 vps/paper 입력은 prod로 변환하지 않고 거부한다. 공식 API
비교용 표본이 은퇴한 뒤에도 새 모의계좌 실행 경로를 거부한다.

기각: 현재 glob 결과로 허용목록을 만들면 새 실행 경로가 스스로 승인되므로,
고정 경로+소유 사유만 사용한다. 현재 공식 예제 예외는 모두 은퇴했다.
"""

from __future__ import annotations

import os
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXECUTABLE_EXTENSIONS = {".go", ".rs", ".py", ".ts", ".tsx", ".js", ".jsx", ".sh"}
EXCLUDED_TREES = {
    ".git": "Git metadata / Git",
    ".worktrees": "separate task checkouts / task dispatcher",
    ".venv-tests": "installed test environment / tooling",
    "data": "runtime state / deployment operator",
    "apps/open-trading-api/backtester/frontend/.next": "Next build output / Next.js",
    "apps/open-trading-api/backtester/frontend/node_modules": "installed dependencies / package manager",
    "apps/open-trading-api/core-engine-rust/target": "Rust build output / Cargo",
    "tests/e2e/node_modules": "installed dependencies / package manager",
}
SELF = "tests/architecture/mock_account_boundary.py"

PATTERNS = {
    "mock_credential_key": re.compile(
        r"\b(?:KIS_PAPER_(?:ACCOUNT|APP|SEC|FUTURE_ACCOUNT|URL|WS_URL)|"
        r"KIWOOM_PAPER_(?:ACCOUNT|APP_KEY|SECRET_KEY|URL|WS_URL)|KIS_TRADE_MODE)\b"
    ),
    "mock_broker_host": re.compile(
        r"(?:openapivts\.koreainvestment\.com|mockapi\.kiwoom\.com)"
    ),
    "vps_broker_selector": re.compile(
        r"(?:ka\.auth(?:_ws)?\([^\n)]{0,80}(?:svr\s*=\s*)?[\"']vps[\"']|"
        r"[\"']vps[\"']\s+if\s+[^\n]{0,80}is_paper|"
        r"mode\s*===\s*[\"']vps[\"']\s*\?\s*[\"']prod[\"'])"
    ),
}

# BT-P2-F4: official sample explorers were retired; runtime protection stays.
ALLOWLIST: dict[tuple[str, str], str] = {}

def _excluded(relative: str) -> bool:
    return relative in EXCLUDED_TREES

def _matches() -> set[tuple[str, str]]:
    found: set[tuple[str, str]] = set()
    for base, dirs, files in os.walk(ROOT):
        base_path = Path(base)
        dirs[:] = [
            name
            for name in dirs
            if not _excluded((base_path / name).relative_to(ROOT).as_posix())
        ]
        for name in files:
            path = base_path / name
            if path.suffix not in EXECUTABLE_EXTENSIONS:
                continue
            relative = path.relative_to(ROOT).as_posix()
            if relative == SELF:
                continue
            source = path.read_text(encoding="utf-8", errors="strict")
            for kind, pattern in PATTERNS.items():
                if pattern.search(source):
                    found.add((kind, relative))
    return found

def test_mock_account_runtime_boundary_has_only_exact_explorer_exceptions() -> None:
    found = _matches()
    allowed = set(ALLOWLIST)
    assert found - allowed == set(), (
        f"unexpected mock-account runtime paths: {sorted(found - allowed)}"
    )
    assert allowed - found == set(), (
        f"stale mock-account allowlist: {sorted(allowed - found)}"
    )
    assert _excluded(".worktrees")
