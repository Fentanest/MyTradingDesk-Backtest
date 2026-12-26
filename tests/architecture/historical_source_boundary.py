"""Track E5 repo-wide historical-source boundary.

Conclusion: every non-pruned UTF-8 text file, regardless of extension (including
files with no extension), is walked recursively. Historical broker transports
are legal only in the exact ingestion/backfill, repair, today-only live-leg,
and operator-protected fixed read-only validation paths below; registries are a separate exact list. Docs, fixtures, checked-in
generated code, broker examples, and disabled explorers are scanned and
classified. Large generated/vendor/runtime-data and repository-metadata trees
are pruned only through an explicit owner/reason policy.

Rejected: directory-scoped runtime exemptions, wildcard/glob allowlists, deriving
expected paths from current matches, and treating an unreachable-but-importable
price adapter as harmless. A store miss must remain an E1 request, never a broker
fallback.
M1-B classifies one archive-only allocator fixture explicitly; hiding its TR
literal from the detector or exempting the whole benchmark directory was rejected.
C0 classifies its exact cfg(test) regression module as an offline fixture: its
history TR is synthetic response metadata and runners use the mock executor.
Sibling files and same-named modules remain subject to the normal detector.
M2's exact cfg(test) reader module and N17's exact synthetic HTTP JSON are
offline inputs too; admitting their directories or hiding TR literals is rejected.
"""

from __future__ import annotations

import os
import re
from dataclasses import dataclass
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]

# Documentation is an explicit non-runtime class, not a runtime allowlist. Other
# extensions are deliberately not enumerated: configs, templates, notebooks, and
# extensionless launchers must be unable to hide a transport string.
DOCUMENT_SUFFIXES = {".adoc", ".md", ".markdown", ".rst"}

LS_HISTORY_CODES = (
    "t8451|t8452|t8409|t8429|t3518|g3203|g3204|"
    "t2216|t8461|t8464|t8465|t8466|o3103|o3108|o3117|o3139"
)
KIS_HISTORY_CODES = "FHKBJ773701C0"
BOUNDARY_MARKERS = {
    "ls_chart_helper": re.compile(
        r"\b(?:fetch_(?:daily_chart|minute_chart|index_chart|index_minute_chart|"
        r"overseas_index_chart|overseas_daily_chart|overseas_minute_chart)|"
        r"post_overseas_chart|call_ingestion_page)\s*\("
    ),
    "ls_repair_transport": re.compile(
        r"\b(?:(?:self\.)?coordinator\.execute|minute_day)\s*\("
    ),
    # Any exact history TR literal is visible. Requiring a following `:` would
    # miss a raw `send_coordinated(..., "t8429", ...)` bypass.
    "ls_history_identifier": re.compile(
        rf"[\"'](?:{LS_HISTORY_CODES})[\"']|"
        rf"(?:(?::=|=|:|,|\()\s*)`(?:{LS_HISTORY_CODES})`"
    ),
    "ls_history_proxy": re.compile(
        r"[\"']/api/ls/(?:index-minute|index-chart|overseas-index|overseas/candles)|"
        r"(?:(?::=|=|:|,|\()\s*)`/api/ls/"
        r"(?:index-minute|index-chart|overseas-index|overseas/candles)"
    ),
    "kis_history": re.compile(
        rf"\b(?:{KIS_HISTORY_CODES})\b|"
        r"[\"']/uapi/(?:domestic-stock|overseas-price|domestic-bond)/[^\"']*"
        r"(?:chartprice|candles)|"
        r"(?:(?::=|=|:|,|\()\s*)`/uapi/"
        r"(?:domestic-stock|overseas-price|domestic-bond)/[^`]*(?:chartprice|candles)"
    ),
    "toss_history": re.compile(
        r"(?:MarketIndicatorCandles\s*\(|/api/v1/market-indicators/"
        r"[\s\S]{0,240}?/candles)"
    ),
    "retired_context_cache": re.compile(
        r"[\"']/api/cache/candles|(?:(?::=|=|:|,|\()\s*)`/api/cache/candles"
    ),
    "yfinance_price": re.compile(
        r"\b(?:yf|yfinance)\.download\s*\(|"
        r"\bfrom\s+yfinance\s+import\s+[^\n]*\bdownload\b|"
        r"\.history\s*\("
    ),
    "alpha_price": re.compile(
        r"TIME_SERIES_(?:DAILY|INTRADAY|WEEKLY|MONTHLY)|"
        r"_make_api_request\(\s*[\"'](?:SMA|EMA|MACD|RSI|BBANDS|ATR)[\"']"
    ),
}

@dataclass(frozen=True)
class Allowance:
    owner: str
    reason: str

# Exact handwritten runtime callers. These are the only executable paths that
# may reach a historical price transport (or the approved today-only LS leg).
TRANSPORT_ALLOWLIST = {
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport/ls_pages.rs": Allowance(
        "BT-DEGATE W2 shared reimport adapter owner (Codx)",
        "existing bounded LS reimport pages call ls_rest::single_send_scope/call_ingestion_page through ls-coordinator; no direct broker egress",
    ),
    "apps/open-trading-api/core-engine-rust/src/provider_bad_rows/ingestion.rs": Allowance(
        "BADROW Unit 2 classification owner (Codx)",
        "classifies retained KIS/LS raw pages and persists metadata/proofs; no provider transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport.rs": Allowance(
        "SPLIT-P5F1/F2 inspection and apply owner (Codx)",
        "bounded inspection transport writes staging only; maintenance apply uses fixed proofs and WAL without transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_chart_observation.rs": Allowance(
        "UC-2 observation contract owner (Codx)",
        "pure provider-page completion and dated policy classification; no storage or broker I/O",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_chart_reconcile.rs": Allowance(
        "UC-3 reconciliation/recollection owner (Claude)",
        "reuses the chart's already-fetched response for comparison; bounded trading-day "
        "g3203/g3204 recollection on the background-repair lane through merge_write only",
    ),
    "scripts/repair-f4-nxt-minute-gaps.py": Allowance(
        "Track E-DQ repair owner",
        "bounded operator repair via coordinator; default mode is no-network dry-run",
    ),
    "scripts/repair-w2-minute-gaps.py": Allowance(
        "Track E-DQ repair owner",
        "bounded operator repair via coordinator; exact code-day worklist only",
    ),
    "apps/open-trading-api/ls-coordinator/egress.go": Allowance(
        "LS central egress owner",
        "single upstream dispatch plus exact caller/TR/path admission",
    ),
    "apps/open-trading-api/ls-coordinator/key_pool.go": Allowance(
        "MK-1 LS credential-pool and send-boundary owner (Codx)",
        "closed 17-chart-TR PoolRead key eligibility and checked physical-send wrapper; egress owns TR/path admission",
    ),
    "apps/open-trading-api/api-gateway-go/kis/collection_pool.go": Allowance(
        "MK-4 KIS collection tuple/budget owner (Codx)",
        "D7 exact domestic/US stock supplement tuples only; key selection does not widen caller admission",
    ),
    "apps/open-trading-api/api-gateway-go/kis/client.go": Allowance(
        "Gateway KIS transport owner",
        "exact ingestion origin admits the daily bond chart tuple only",
    ),
    "apps/open-trading-api/api-gateway-go/handlers/candle_ingestion.go": Allowance(
        "Track E ingestion adapter owner",
        "private KIS candle writer adapter; no browser route",
    ),
    "apps/open-trading-api/api-gateway-go/handlers/market_calendar.go": Allowance(
        "N1 calendar evidence owner",
        "one daily CTCA0903R plus exact-date KIS DJI and LS SPY evidence; immutable cache only",
    ),
    "apps/open-trading-api/api-gateway-go/cmd/us-calendar-recovery/main.go": Allowance(
        "P8-US-BOUNDED-RECOVERY maintenance owner (Codx)",
        "reviewed seven-date CLI: Root-approved packet permits one additional logical 07 per date; "
        "default no-send, native calendar producer through signed LS coordinator only; automatic six-attempt policy unchanged",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_ingestion.rs": Allowance(
        "Track E durable writer owner",
        "single queue writer for equity seed/backfill and audited DQ requery",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_ingestion_fetch.rs": Allowance(
        "Track E multi-asset writer owner",
        "paged index, derivative, and KIS bond ingestion adapters",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_candle_update.rs": Allowance(
        "N7-B US incremental writer owner",
        "LS-only serial isolated retry; test-only historical KIS fixtures preserve stored-row compatibility",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs": Allowance(
        "US equity candle-store owner",
        "scheduled US seed/backfill/update writer",
    ),
    "apps/open-trading-api/core-engine-rust/src/ls_overseas_chart/native.rs": Allowance(
        "Desk US live-leg owner",
        "store-first reader; broker requests are bounded to the current trading day",
    ),
    "apps/open-trading-api/core-engine-rust/src/ls_rest.rs": Allowance(
        "Core LS typed transport owner",
        "typed chart transport used only by listed writers, repairs, and live legs",
    ),
    "apps/open-trading-api/core-engine-rust/src/ls_coordinator.rs": Allowance(
        "Core signed coordinator client owner",
        "internal coordinator transport binds confirmed period TRs to the negotiated signed execution window",
    ),
}

# Registries contain the same identifiers but cannot initiate a request alone.
REGISTRY_ALLOWLIST = {
    "apps/open-trading-api/core-engine-rust/src/backtest_api.rs": Allowance(
        "BT-DEGATE W3 offline backtest fixture owner (Codx)",
        "history TR literals occur only in cfg(test) synthetic retained provider proofs; production backtests read the canonical store",
    ),
    "apps/open-trading-api/core-engine-rust/src/ingestion_observability.rs": Allowance(
        "OBS-S1 held-coordinate diagnostics owner (Codx)",
        "exact LS TR names classify persisted error messages into public issue codes; no historical candle or broker transport access",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_audit/release_tests.rs": Allowance(
        "BT-AUDIT-R cfg(test) offline release regression owner (Codx)",
        "synthetic ls/t3518 provider proof and raw fixture only; no real broker transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport/tests.rs": Allowance(
        "SPLIT-P5F1 inspection regression owner (Codx)",
        "cfg(test) synthetic KIS envelope on loopback only; no real broker transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_candle_store/update_metrics.rs": Allowance(
        "CAL-0d US update diagnostics owner (Codx)",
        "TR-labelled numeric counters only; executable client fixture is cfg(test) and loopback-only",
    ),
    # ff051bec / N15-R1 policy: release only with the exact sampled-window artifact.
    "apps/open-trading-api/contracts/us-minute-supply-policy-v1.json": Allowance(
        "N15-R1 sampled US minute supply-policy owner (Codx)",
        "static NFLX g3203 one-minute dated-window policy; no executable transport",
    ),
    "apps/open-trading-api/contracts/us-minute-chronological-parity-v1.json": Allowance(
        "B26 S2 US minute chronological parity fixture owner (Codx)",
        "static cross-engine minute-input parity fixture; no executable transport",
    ),
    # ff051bec / N16-D1 within N15-R1: release with the provider-only cache.
    "apps/open-trading-api/core-engine-rust/src/provider_minute_cache.rs": Allowance(
        "N16-D1 provider minute-cache owner (Codx)",
        "embedded supply-policy TR selects bounded in-memory cache admission; this module sends no request",
    ),
    "apps/open-trading-api/contracts/fixtures/ls-execute-physical-cap.json": Allowance(
        "N14-D physical-attempt fixture owner (Codx)",
        "static signed-window request fixture; contains no executable transport",
    ),
    "apps/open-trading-api/contracts/n10p_native60_mapping_revision_v1.json": Allowance(
        "N10P native-60 mapping owner (Codx)",
        "preparation-only provider mapping and fixed evidence revision; not production wired",
    ),
    "apps/open-trading-api/core-engine-rust/src/coordinate_retry.rs": Allowance(
        "N7S9 coordinate-retry regression owner (Codx)",
        "inline cfg(test) provider response proves persisted retry recovery through a local mock coordinator",
    ),
    "apps/open-trading-api/core-engine-rust/src/ingestion_coordinates.rs": Allowance(
        "N7S9 coordinate-evidence regression owner (Codx)",
        "inline cfg(test) attributed rows identify local provider proof; production code adds no transport",
    ),
    "apps/open-trading-api/tools/n10p_native60_resolver/src/lib.rs": Allowance(
        "N10P preparation resolver owner (Codx)",
        "offline fixed-fixture resolver validates one provider mapping and cannot dispatch a request",
    ),
    "apps/open-trading-api/contracts/fixtures/market-calendar/reader-parity.json": Allowance(
        "N14-A cross-language calendar acceptance fixture owner (Codx)",
        "synthetic saved ledgers and local raw manifests contain exact provider identifiers; no executable transport",
    ),
    "apps/open-trading-api/contracts/fixtures/market-calendar/cal0e-requery-rounds.json": Allowance(
        "CAL-0e US calendar re-query fixture owner (Claude/Opus)",
        "synthetic saved provider-cache rounds contain exact provider identifiers and local raw references; no executable transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/data_integrity_ledger/calendar_resolver.rs": Allowance(
        "N14-A calendar evidence replay owner (Codx)",
        "replays ledger-bound local KIS/LS raw schemas and terminal proofs; no broker client or transport is created",
    ),
    "apps/open-trading-api/api-gateway-go/handlers/market_calendar_resolver.go": Allowance(
        "N14-A gateway calendar evidence replay owner (Codx)",
        "revalidates only immutable raw references from the published ledger; TR names select parsers and cannot send requests",
    ),
    "apps/open-trading-api/contracts/ls-coordinator-shared-contract.json": Allowance(
        "CM-17 / C3 shared ls-coordinator contract owner (Neon)",
        "static canonical WTS/BT shared ls-coordinator contract (rates, paths, wire schema, read classification); contains no executable transport",
    ),
    "apps/open-trading-api/contracts/us-daily-settlement-contract.json": Allowance(
        "L9 US daily settlement contract owner (Codx)",
        "static shared WTS/BT settlement contract names the exact g3204 TR; contains no executable transport",
    ),
    "scripts/check-generated-drift.py": Allowance(
        "L9 generated-drift validation owner (Codx)",
        "compares the checked-in settlement contract's g3204 label with its schema; performs no provider request",
    ),
    "apps/open-trading-api/contracts/candle-slot-fixtures.json": Allowance(
        "N2 expectation-contract owner",
        "retained provider observations and slot policy metadata; contains no transport implementation",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_provenance.rs": Allowance(
        "N7-D immutable evidence owner (Codx)",
        "TR identifiers classify already received responses and price basis; no transport client or request is created",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_wal.rs": Allowance(
        "N7-D coordinate WAL owner (Codx)",
        "provider identifiers occur in local crash fixtures; production recovery performs filesystem and N1 queue operations only",
    ),
    "apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs": Allowance(
        "N1 series-date projection owner",
        "offline attributed-row fixture identifies g3204; reconciliation and WAL redo have no provider transport",
    ),
    "scripts/build-n1-recollection-plan.py": Allowance(
        "N1 B recollection-plan owner",
        "static provider ownership projection; non-LS rows are marked nondispatchable and this file has no transport",
    ),
    "apps/open-trading-api/contracts/candle-ingestion-seed-manifest.json": Allowance(
        "Track E seed-contract owner",
        "static bond ingestion registry; the KIS transport is not implemented here",
    ),
    "apps/open-trading-api/ls-coordinator/coordinator.go": Allowance(
        "LS coordinator owner",
        "official rate table for the exact ingestion TR set",
    ),
    "apps/open-trading-api/core-engine-rust/src/main.rs": Allowance(
        "Core route registry owner",
        "registers the approved store-first/current-day US chart route",
    ),
}

EXACT_NON_RUNTIME_EXCLUSIONS = {
    "apps/open-trading-api/core-engine-rust/src/provider_bad_rows/tests.rs": (
        "test_fixture",
        "BADROW Unit 2 offline row fixtures owner (Codx)",
        "synthetic KIS/LS raw-row classification evidence; cfg(test) module without broker sends",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_ticker_identity/registry.json": (
        "documentation",
        "US ticker identity evidence owner (Codx)",
        "immutable evidence_urls cite SEC filings; us_ticker_identity.rs validates and serializes them without transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/graph_runtime/u9_tests.rs": (
        "test_fixture",
        "SPLIT-P6-U9 synthetic monthly proof fixture owner (Codx)",
        "cfg(test)-only local monthly proof inputs; no production transport; retire with this regression",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/common.rs": (
        "test_fixture",
        "BT update checkpoint test fixture owner (Neon)",
        "cfg(test)-only shared synthetic candle/checkpoint helpers under update_checkpoint_tests; no production transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/cal0h_periods.rs": (
        "test_fixture",
        "P5-i F1 / CAL-0h regression owner (Codx)",
        "cfg(test)-only LS observation proofs and loopback period fixtures; no production transport; retire with these regressions",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/bt68_throughput.rs": (
        "test_fixture",
        "BT #68 KR throughput regression owner (Codx)",
        "cfg(test)-only loopback KIS gateway mock and synthetic campaign fixtures; retire with these regressions",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/halt1.rs": (
        "test_fixture",
        "HALT-1 repair regression owner (Codx)",
        "cfg(test)-only loopback health/status and synthetic candle fixtures; retire with these regressions",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/bt147_b.rs": (
        "test_fixture",
        "BT #147 B update cursor and leg timing regression owner (Codx)",
        "cfg(test)-only synthetic LS period proofs and loopback KIS gateway fixtures; no production transport; retire with these regressions",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/mk2/fix1.rs": (
        "test_fixture",
        "MK-2 repair regression owner (Codx)",
        "cfg(test)-only capabilities, admission and checkpoint fixtures; loopback only; retire with these regressions",
    ),
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/mk2.rs": (
        "test_fixture",
        "MK-2 campaign crash and concurrency regression owner (Codx)",
        "cfg(test)-only loopback HTTP and synthetic WAL fixtures; retire with these regressions",
    ),
    "apps/open-trading-api/core-engine-rust/src/data_integrity_ledger/cal0_weekend_tests.rs": (
        "test_fixture",
        "CAL-0a calendar replay regression owner (Codx)",
        "cfg(test)-only synthetic provider records; no broker transport",
    ),
    "apps/open-trading-api/contracts/fixtures/market-calendar/weekend-rule-parity.json": (
        "test_fixture",
        "CAL-0a Rust/Go reader parity owner (Codx)",
        "retained synthetic raw/manifest inputs and exact expected ledger proofs, no executable transport",
    ),
    # ff051bec / N15-R1 evidence: release only if the dated sample is retired.
    "apps/open-trading-api/contracts/fixtures/n15-supply-nflx-20260806-07.json": (
        "test_fixture",
        "N15-R1 sampled supply-evidence owner (Codx)",
        "preserved, non-executable NFLX g3203 observations for two dated windows",
    ),
    # ff051bec / N15-R1 t8452 evidence: release only with the metrics fixture.
    "apps/open-trading-api/contracts/fixtures/n15-t8452-wait-ledger.jsonl": (
        "test_fixture",
        "N15-R1 wait-metrics fixture owner (Codx)",
        "synthetic coordinator terminal events; no broker request can be dispatched",
    ),
    # 851b9589 / N15-R2: release with the isolated storage-refusal regression.
    "apps/open-trading-api/core-engine-rust/src/n15_display_storage_tests.rs": (
        "test_fixture",
        "N15-R2 display-storage regression owner (Codx)",
        "cfg(test)-only synthetic display bars prove store and WAL refusal without broker transport",
    ),
    # ff051bec / N15-R1 t8452 metric: release with the read-only analyzer.
    "scripts/n15-r1-t8452-wait-metrics.py": (
        "test_fixture",
        "N15-R1 wait-metrics analyzer owner (Codx)",
        "offline fixture/replay aggregation reads terminal events and creates no broker transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/tests.rs": (
        "test_fixture",
        "M2 reader-first regression owner (Codx)",
        "cfg(test)-only synthetic WAL/proof/reader cases; history TR names describe local evidence",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_chart_reconcile/tests.rs": (
        "test_fixture",
        "UC-3 reconciliation regression owner (Claude)",
        "cfg(test)-only synthetic store rows and localhost mock coordinator; no broker transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_candle_store/cal0i_tests.rs": (
        "test_fixture",
        "CAL-0i regression owner (Codx)",
        "cfg(test)-only synthetic provider proof and closed-period storage; no broker transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_candle_store/resume_scheduler_tests.rs": (
        "test_fixture",
        "BT #15 resume scheduler regression owner (Neon)",
        "cfg(test)-only loopback mock coordinator fixture (g3203/g3204 envelope); no real broker transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_candle_store/bt159_busy_tests.rs": (
        "test_fixture",
        "BT #159 US GenerationBusy deferral regression owner (Neon)",
        "cfg(test)-only synthetic LS g3204 payload fixtures; no real broker transport",
    ),
    "apps/open-trading-api/core-engine-rust/src/us_candle_update/c0_tests.rs": (
        "test_fixture",
        "N16-C0 US update regression owner (Codx)",
        "cfg(test)-only synthetic history response and mock executor; no broker transport is executed",
    ),
    "scripts/m1-ledger-bench/m1b_probe.rs": (
        "test_fixture",
        "M1-B memory measurement owner (Codx)",
        "archive-only synthetic proof/WAL workload in a network-isolated child; no broker transport",
    ),
}

# N2 immutable probe evidence. Exact files only: new fixtures must be reviewed,
# not admitted by a directory wildcard or by discovering the current matches.
N2_SLOT_EVIDENCE_FILES = (
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-1m-request.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-1m-response.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-1m-ledger.jsonl",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-3m-request.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-3m-response.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-3m-ledger.jsonl",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-5m-request.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-5m-response.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-5m-ledger.jsonl",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-15m-request.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-15m-response.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-15m-ledger.jsonl",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-30m-request.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-30m-response.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-30m-ledger.jsonl",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-60m-request.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-60m-response.json",
    "apps/open-trading-api/contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-60m-ledger.jsonl",
)
EXACT_NON_RUNTIME_EXCLUSIONS.update({
    path: ("test_fixture", "N2 expectation-contract owner", "retained read-only LS request/response/ledger evidence")
    for path in N2_SLOT_EVIDENCE_FILES
})

EXCLUSION_POLICIES = {
    "documentation": Allowance("documentation owners", "non-runtime design and API evidence"),
    "test_fixture": Allowance("language test owners", "offline regression and fixture text"),
    "generated": Allowance("codegen owners", "generated adapters or build outputs; edit inputs only"),
    "vendor": Allowance("third-party package owners", "installed dependency source"),
    "broker_example": Allowance("upstream broker example owners", "non-runtime sample/explorer code"),
    "broker_explorer": Allowance("compatibility surface owners", "explicit non-canonical explorer"),
    "runtime_data": Allowance("runtime data owners", "mounted state, archives, and credentials"),
    "repository_metadata": Allowance("Git owner", "object database and worktree metadata"),
    "parallel_worktree": Allowance(
        "task dispatcher", "separate checkout; not part of the current candidate tree"
    ),
}

PRUNED_DIRECTORY_NAMES = {
    ".git": "repository_metadata",
    ".worktrees": "parallel_worktree",
    ".next": "generated",
    ".pytest_cache": "generated",
    ".sol-logs": "generated",
    ".venv-tests": "vendor",
    "__pycache__": "generated",
    "node_modules": "vendor",
    "target": "generated",
}

def _file_classification(relative: Path) -> str | None:
    posix = relative.as_posix()
    if posix in EXACT_NON_RUNTIME_EXCLUSIONS:
        return EXACT_NON_RUNTIME_EXCLUSIONS[posix][0]
    parts = relative.parts
    if (parts and parts[0] == "docs") or relative.suffix.lower() in DOCUMENT_SUFFIXES:
        return "documentation"
    if "vendor" in parts:
        return "vendor"
    if "legacy" in parts or "examples_user" in parts:
        return "broker_example"
    if (
        "generated" in parts
        or "codegen" in parts
        or relative.name.startswith("generated_")
    ):
        return "generated"
    if (
        "tests" in parts
        or relative.name.endswith("_test.go")
        or ".test." in relative.name
        or ".spec." in relative.name
    ):
        return "test_fixture"
    return None

def _markers(source: str, patterns: dict[str, re.Pattern] = BOUNDARY_MARKERS) -> set[str]:
    # Full-line comments are evidence, not execution. Keep inline literals and
    # all multiline strings visible, while avoiding Rust/Go module commentary
    # such as ``//! writer uses `t8429` `` becoming a runtime allowance.
    executable = re.sub(r"(?m)^\s*(?://[/!]?|#(?!\[))[^\n]*$", "", source)
    return {
        name for name, pattern in patterns.items() if pattern.search(executable)
    }

def _repo_matches(
    patterns: dict[str, re.Pattern] = BOUNDARY_MARKERS,
) -> tuple[dict[str, set[str]], dict[str, list[str]]]:
    runtime: dict[str, set[str]] = {}
    excluded: dict[str, list[str]] = {name: [] for name in EXCLUSION_POLICIES}
    for base, directories, files in os.walk(ROOT, topdown=True, followlinks=False):
        base_path = Path(base)
        kept: list[str] = []
        for directory in directories:
            relative = (base_path / directory).relative_to(ROOT)
            category = PRUNED_DIRECTORY_NAMES.get(directory)
            if relative == Path("data"):
                category = "runtime_data"
            if category is None:
                kept.append(directory)
            else:
                excluded[category].append(relative.as_posix() + "/")
        directories[:] = kept

        for filename in files:
            path = base_path / filename
            relative = path.relative_to(ROOT)
            try:
                source = path.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError):
                continue
            hits = _markers(source, patterns)
            if not hits:
                continue
            classification = _file_classification(relative)
            posix = relative.as_posix()
            if classification is None:
                runtime[posix] = hits
            else:
                excluded[classification].append(posix)
    return runtime, excluded

def test_e5_historical_sources_have_repo_wide_exact_allowlists() -> None:
    runtime, _ = _repo_matches()
    allowed = TRANSPORT_ALLOWLIST.keys() | REGISTRY_ALLOWLIST.keys()
    assert not (TRANSPORT_ALLOWLIST.keys() & REGISTRY_ALLOWLIST.keys())
    assert runtime.keys() == allowed, {
        "unallowlisted": sorted(runtime.keys() - allowed),
        "stale_allowlist": sorted(allowed - runtime.keys()),
        "markers": {path: sorted(hits) for path, hits in sorted(runtime.items())},
    }

def test_allowlists_are_static_exact_and_owned() -> None:
    all_entries = TRANSPORT_ALLOWLIST | REGISTRY_ALLOWLIST
    for path, allowance in all_entries.items():
        assert not any(character in path for character in "*?[]{}")
        assert (ROOT / path).is_file()
        assert allowance.owner.strip() and allowance.reason.strip()
    for category, allowance in EXCLUSION_POLICIES.items():
        assert category.strip() and allowance.owner.strip() and allowance.reason.strip()
    for path, (category, owner, reason) in EXACT_NON_RUNTIME_EXCLUSIONS.items():
        assert not any(character in path for character in "*?[]{}")
        assert (ROOT / path).is_file()
        assert category in EXCLUSION_POLICIES and owner.strip() and reason.strip()
    for directory, category in PRUNED_DIRECTORY_NAMES.items():
        assert directory.strip() and category in EXCLUSION_POLICIES

    source = Path(__file__).read_text(encoding="utf-8")
    assert "TRANSPORT_ALLOWLIST = {" in source
    assert "REGISTRY_ALLOWLIST = {" in source
    assert "TRANSPORT_ALLOWLIST = " + "runtime" not in source
    assert "REGISTRY_ALLOWLIST = " + "runtime" not in source

def test_detectors_cover_direct_bypasses_across_languages() -> None:
    fixtures = {
        "rust_helper": 'ls.fetch_index_chart("001", "D", start, end).await',
        "rust_raw_tr": 'send_coordinated(&body, "t8429", lane, cursor, unit, cont).await',
        "go_raw_tr": "tr := `t8429`",
        "go_proxy": 'fetchCoreLSPayload(d, c, "/api/ls/index-chart/001")',
        "ts_proxy": "apiGet(`/api/ls/overseas-index/${code}`)",
        "python_kis": 'ka._url_fetch("/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice", tr, "", params)',
        "kis_bond_tr": 'trID := "FHKBJ773701C0"',
        "go_toss": 'path := "/api/v1/market-indicators/" + symbol + "/candles"',
        "python_yfinance": 'frame = yf.download(symbol, period="1y")',
        "python_yfinance_ticker": 'ticker = yfinance.Ticker(symbol)\nframe = ticker.history(period="1y")',
        "python_yfinance_import": 'from yfinance import download',
        "python_alpha": 'response = _make_api_request("TIME_SERIES_DAILY_ADJUSTED", params)',
        "retired_cache": 'client.get("/api/cache/candles")',
    }
    for label, source in fixtures.items():
        assert _markers(source), f"detector missed {label}"
    assert _file_classification(Path("CHANGELOG.md")) == "documentation"
    assert _file_classification(Path("tests/fixture.json")) == "test_fixture"
    assert _file_classification(Path("runtime/generated_adapter.go")) == "generated"
    assert _file_classification(Path("third_party/vendor/client.py")) == "vendor"
    assert _file_classification(Path("runtime/config.yaml")) is None
    assert _file_classification(Path("bin/extensionless-launcher")) is None

def test_c0_fixture_exception_keeps_literal_visible_and_test_only() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/us_candle_update/c0_tests.rs")
    source = (ROOT / relative).read_text(encoding="utf-8")
    owner = (ROOT / relative.parent.with_suffix(".rs")).read_text(encoding="utf-8")
    assert 'ls_history_identifier' in _markers(source)
    assert _file_classification(relative) == "test_fixture"
    assert '#[cfg(test)]\n#[path = "us_candle_update/c0_tests.rs"]\nmod c0_tests;' in owner
    assert "impl Executor for Mock" in source
    assert _file_classification(relative.with_name("other_c0_tests.rs")) is None

def test_m2_fixture_exception_remains_exact_and_test_owned() -> None:
    module = Path("apps/open-trading-api/core-engine-rust/src/series_ledger_store/tests.rs")
    owner = (ROOT / module.parent.with_suffix(".rs")).read_text(encoding="utf-8")
    assert '#[cfg(test)]\n#[path = "series_ledger_store/tests.rs"]\nmod tests;' in owner
    # BT-P2: the N17 expired-overseas fixture was deleted (its Go and TS
    # consumers were removed in P1/P3), with its allowlist entry and checks.
    assert "ls_history_identifier" in _markers((ROOT / module).read_text(encoding="utf-8"))
    assert _file_classification(module) == "test_fixture"
    assert _file_classification(module.with_name("other" + module.suffix)) is None

def test_repo_scanner_rejects_empty_and_unallowlisted_synthetic_sources(tmp_path, monkeypatch) -> None:
    # Run the actual repository walk and exact-set assertion on an isolated
    # tree. A zero-hit scan must fail through stale_allowlist, not pass vacuously.
    monkeypatch.setitem(globals(), "ROOT", tmp_path)
    monkeypatch.setitem(globals(), "TRANSPORT_ALLOWLIST", {
        "runtime/allowed.rs": Allowance("synthetic owner", "scanner boundary fixture"),
    })
    monkeypatch.setitem(globals(), "REGISTRY_ALLOWLIST", {})
    allowed = tmp_path / "runtime/allowed.rs"
    allowed.parent.mkdir(parents=True)
    allowed.write_text('let tr = "g3204";', encoding="utf-8")
    test_e5_historical_sources_have_repo_wide_exact_allowlists()
    allowed.write_text("let unrelated = 1;", encoding="utf-8")
    with pytest.raises(AssertionError, match="stale_allowlist"):
        test_e5_historical_sources_have_repo_wide_exact_allowlists()
    assert _repo_matches()[0] == {}
    allowed.write_text('let tr = "g3204";', encoding="utf-8")
    for relative in (
        "runtime/nested/c0_tests.rs",
        "apps/open-trading-api/core-engine-rust/src/us_candle_update/other_c0_tests.rs",
        "apps/open-trading-api/core-engine-rust/src/series_ledger_store/other.rs",
        "runtime/nested/tests.rs",
        "apps/open-trading-api/api-gateway-go/handlers/testdata/other.json",
        "apps/open-trading-api/api-gateway-go/cmd/us-calendar-recovery/other.go",
        "bin/extensionless-history",
    ):
        rogue = tmp_path / relative
        rogue.parent.mkdir(parents=True, exist_ok=True)
        rogue.write_text('let tr = "g3204";', encoding="utf-8")
        with pytest.raises(AssertionError, match="unallowlisted"):
            test_e5_historical_sources_have_repo_wide_exact_allowlists()
        runtime, _ = _repo_matches()
        assert runtime.keys() - TRANSPORT_ALLOWLIST.keys() == {relative}
        assert runtime[relative] == {"ls_history_identifier"}
        rogue.unlink()

def test_e3_consumer_bypasses_and_dead_price_adapters_stay_removed() -> None:
    core_routes = (ROOT / "apps/open-trading-api/core-engine-rust/src/main.rs").read_text()
    assert not (ROOT / "apps/open-trading-api/core-engine-rust/src/ls_api.rs").exists()
    for route in ("/api/ls/index-minute/", "/api/ls/index-chart/", "/api/ls/overseas-index/"):
        assert route not in core_routes
    for removed in ("alpha_vantage_stock.py", "alpha_vantage_indicator.py"):
        assert not (
            ROOT / "apps/tradingagents/tradingagents/dataflows" / removed
        ).exists()

def test_n7d_evidence_and_recovery_cannot_open_provider_transports() -> None:
    for name in ("candle_provenance.rs", "candle_wal.rs", "data_integrity_ledger.rs"):
        source = (ROOT / "apps/open-trading-api/core-engine-rust/src" / name).read_text()
        assert "reqwest::Client" not in source
        assert not re.search(r"\.(?:send|execute|call_ingestion_page)\s*\(", source)

def test_cal0a_fixture_exceptions_remain_exact_and_test_owned() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/data_integrity_ledger/cal0_weekend_tests.rs")
    owner = (ROOT / relative.parent.parent / "data_integrity_ledger.rs").read_text()
    assert "#[cfg(test)]\npub(crate) mod cal0_weekend_tests;" in owner
    assert _file_classification(relative) == "test_fixture"
    assert _file_classification(relative.with_name("other_weekend_tests.rs")) is None
    fixture = Path("apps/open-trading-api/contracts/fixtures/market-calendar/weekend-rule-parity.json")
    assert _file_classification(fixture) == "test_fixture"
    assert _file_classification(fixture.with_name("other-weekend-rule-parity.json")) is None

def test_cal0i_fixture_exception_is_exact_and_test_only() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/us_candle_store/cal0i_tests.rs")
    owner = (ROOT / relative.parent / "period_completion.rs").read_text(encoding="utf-8")
    assert _file_classification(relative) == "test_fixture"
    assert '#[cfg(test)]\n#[path = "cal0i_tests.rs"]\nmod tests;' in owner
    assert _file_classification(relative.with_name("other_cal0i_tests.rs")) is None

def test_halt1_fixture_exception_is_exact_and_test_only() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/halt1.rs")
    owner = (ROOT / "apps/open-trading-api/core-engine-rust/src/candle_store.rs").read_text()
    assert "#[cfg(test)]\nmod update_checkpoint_tests {" in owner
    assert "    mod halt1;" in owner
    assert _file_classification(relative) == "test_fixture"
    assert _file_classification(relative.with_name("other_halt1.rs")) is None

def test_bt147_b_fixture_exception_is_exact_and_test_only() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/bt147_b.rs")
    owner = (ROOT / "apps/open-trading-api/core-engine-rust/src/candle_store.rs").read_text()
    assert "#[cfg(test)]\nmod update_checkpoint_tests {" in owner
    assert "    mod bt147_b;" in owner
    assert _file_classification(relative) == "test_fixture"
    assert _file_classification(relative.with_name("other_bt147_b.rs")) is None

def test_update_checkpoint_common_fixture_exception_is_exact_and_test_only() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/common.rs")
    owner = (ROOT / "apps/open-trading-api/core-engine-rust/src/candle_store.rs").read_text()
    assert "#[cfg(test)]\nmod update_checkpoint_tests {" in owner
    assert "    mod common;" in owner
    assert _file_classification(relative) == "test_fixture"
    assert _file_classification(relative.with_name("other_common.rs")) is None

def test_bt15_resume_scheduler_fixture_exception_is_exact_and_test_only() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/us_candle_store/resume_scheduler_tests.rs")
    owner = (ROOT / "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs").read_text(encoding="utf-8")
    assert '#[cfg(test)]\n#[path = "us_candle_store/resume_scheduler_tests.rs"]\nmod resume_scheduler_tests;' in owner
    assert _file_classification(relative) == "test_fixture"
    assert _file_classification(relative.with_name("other_resume_scheduler_tests.rs")) is None

def test_bt159_busy_fixture_exception_is_exact_and_test_only() -> None:
    relative = Path("apps/open-trading-api/core-engine-rust/src/us_candle_store/bt159_busy_tests.rs")
    owner = (ROOT / "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs").read_text(encoding="utf-8")
    assert '#[cfg(test)]\n#[path = "us_candle_store/bt159_busy_tests.rs"]\nmod bt159_busy_tests;' in owner
    assert _file_classification(relative) == "test_fixture"
    assert _file_classification(relative.with_name("other_bt159_busy_tests.rs")) is None

def test_ax_display_producer_has_no_persistable_conversion_or_writer():
    """Keep AX's source-to-display exception out of historical storage."""
    base = ROOT / "apps/open-trading-api/core-engine-rust/src"
    display = (base / "session_display_candle.rs").read_text(encoding="utf-8")
    assert "AfterExtendedRegular" in display
    assert "impl From<" not in display and "impl Into<" not in display

# B#33(b): only the SEC identity-listings gate may open SEC transport.
# The old SEC/Alpha price transport paths remain retired.
SEC_LISTINGS_GATE = "apps/open-trading-api/core-engine-rust/src/us_ticker_identity/sec_sync.rs"
RETIRED_EXTERNAL_TRANSPORT_MARKERS = {
    "sec_direct_transport": re.compile(r"sec\.gov", re.I),
    "alpha_direct_transport": re.compile(r"alphavantage\.co/query", re.I),
    "alpha_price": BOUNDARY_MARKERS["alpha_price"],
}

def test_only_identity_gate_can_open_sec_transport_and_alpha_stays_absent() -> None:
    runtime, _ = _repo_matches(RETIRED_EXTERNAL_TRANSPORT_MARKERS)
    allowed = {SEC_LISTINGS_GATE: {"sec_direct_transport"}} if (ROOT / SEC_LISTINGS_GATE).is_file() else {}
    assert runtime == allowed, {path: sorted(hits) for path, hits in runtime.items()}

def test_retired_transport_boundary_detects_reintroduction_and_empty_tree(tmp_path, monkeypatch) -> None:
    monkeypatch.setitem(globals(), "ROOT", tmp_path)
    test_only_identity_gate_can_open_sec_transport_and_alpha_stays_absent()
    runtime = tmp_path / "runtime/config.yaml"
    runtime.parent.mkdir()
    for source in ("https://www.sec.gov/Archives", "https://www.alphavantage.co/query", "TIME_SERIES_DAILY"):
        runtime.write_text(source, encoding="utf-8")
        with pytest.raises(AssertionError):
            test_only_identity_gate_can_open_sec_transport_and_alpha_stays_absent()
    runtime.unlink()
    test_only_identity_gate_can_open_sec_transport_and_alpha_stays_absent()
