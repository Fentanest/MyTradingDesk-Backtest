"""브로커 모의계좌 경계를 저장소 전체 실행 코드에 고정한다.

C1 결론: KIS/Kiwoom paper 자격증명·도메인·환경 선택자는 배포 코드에서
제거하고, 레거시 vps/paper 입력은 prod로 변환하지 않고 거부한다. 공식 API
비교용 explorer/legacy 표본은 원문 가치 때문에 정확 경로로만 허용한다.

기각: 현재 glob 결과로 허용목록을 만들면 새 실행 경로가 스스로 승인되므로,
고정 경로+소유 사유만 사용한다. 워치봇 dry-run과 registry ``tr_id_paper``는
브로커 모의계좌가 아니므로 별도 보존 계약으로 검증한다.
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
    "apps/open-trading-api/strategy_builder/frontend/.next": "Next build output / Next.js",
    "apps/open-trading-api/strategy_builder/frontend/node_modules": "installed dependencies / package manager",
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

# Exact source paths only. These are non-deployed official-reference explorers,
# legacy comparison samples, or the explicit fail-closed comment in Config.
ALLOWLIST = {
    (
        "vps_broker_selector",
        "apps/open-trading-api/MCP/KIS Code Assistant MCP/src/prompts/prompt.py",
    ): "official example prompt explorer / KIS code-assistant owner",
    (
        "mock_credential_key",
        "apps/open-trading-api/examples_llm/auth/auth_token/chk_auth_token.py",
    ): "official authentication explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/domestic_stock/inquire_daily_indexchartprice/chk_inquire_daily_indexchartprice.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/domestic_stock/inquire_elw_price/chk_inquire_elw_price.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/dailyprice/chk_dailyprice.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/inquire_ccnl/chk_inquire_ccnl.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/inquire_daily_chartprice/chk_inquire_daily_chartprice.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/inquire_nccs/chk_inquire_nccs.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/inquire_present_balance/chk_inquire_present_balance.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/inquire_psamount/chk_inquire_psamount.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/order/chk_order.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/order_rvsecncl/chk_order_rvsecncl.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "vps_broker_selector",
        "apps/open-trading-api/examples_llm/overseas_stock/price/chk_price.py",
    ): "official API check explorer / upstream-sync owner",
    (
        "mock_credential_key",
        "apps/open-trading-api/examples_llm/kis_auth.py",
    ): "official LLM example helper / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/examples_llm/kis_auth.py",
    ): "official LLM example helper / upstream-sync owner",
    (
        "mock_credential_key",
        "apps/open-trading-api/examples_user/kis_auth.py",
    ): "official user example helper / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/examples_user/kis_auth.py",
    ): "official user example helper / upstream-sync owner",
    (
        "mock_credential_key",
        "apps/open-trading-api/legacy/Sample01/kis_auth.py",
    ): "legacy comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/Sample01/kis_auth.py",
    ): "legacy comparison sample / upstream-sync owner",
    (
        "mock_credential_key",
        "apps/open-trading-api/legacy/rest/kis_auth.py",
    ): "legacy REST comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/rest/kis_auth.py",
    ): "legacy REST comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/multi_processing_sample_ws.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ops_ws_sample.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ws_commodity_future.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ws_domestic+overseas_stock.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ws_domestic_future.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ws_domestic_overseas_all.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ws_domestic_stock.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ws_overseas_future.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
    (
        "mock_broker_host",
        "apps/open-trading-api/legacy/websocket/python/ws_overseas_stock.py",
    ): "legacy WebSocket comparison sample / upstream-sync owner",
}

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
