"""Static ownership and fail-closed contracts for the N1 dual ledgers.

The gateway may collect exact calendar evidence, but only core-engine projects
the canonical calendar and series-date ledgers. Product reads consume that
projection without a broker call. Reconcile caps retain the last good snapshot;
weakening a cap into partial publication is forbidden.
"""

from pathlib import Path

import yaml


ROOT = Path(__file__).resolve().parents[2]
GO_CALENDAR = ROOT / "apps/open-trading-api/api-gateway-go/handlers/market_calendar.go"
RUST_LEDGER = ROOT / "apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs"


def test_market_freshness_reads_the_canonical_ledger_without_toss_or_provider_io():
    calendar = GO_CALENDAR.read_text(encoding="utf-8")

    assert '"market-ledger.json"' in calendar
    assert "readMarketLedger" in calendar
    # P1: the WTS index-freshness reader (market_index_freshness.go) was
    # unreachable and is deleted; no gateway code may hold a Toss client.
    assert not (ROOT / "apps/open-trading-api/api-gateway-go/handlers/market_index_freshness.go").exists()
    assert not (ROOT / "apps/open-trading-api/api-gateway-go/toss").exists()


def test_core_owns_three_state_calendar_and_five_state_series_contracts():
    source = RUST_LEDGER.read_text(encoding="utf-8")

    for state in ("ConfirmedOpen", "ConfirmedClosed", "Unverified"):
        assert state in source
    for state in ("Complete", "NoTrade", "Partial", "Retry", "Terminal"):
        assert state in source
    for field in (
        "attempt_count",
        "next_retry_at",
        "last_error_class",
        "listing_start_proof",
        "listing_end_proof",
        "eligibility_start_proof",
        "eligibility_end_proof",
        "proof_id",
        "request_hash",
    ):
        assert f"pub {field}:" in source
    assert "RECENT_CALENDAR_DAYS: i64 = 30" in source
    assert "no_trade_proved_by_daily" in source
    # N14-A: seed and provider facts enter one accumulator independently. A
    # literal sequential-merge expression no longer proves this ownership rule;
    # the N14-A runtime suite covers conflicts, LS zero, and all permutations.
    for evidence in ("ls_us_spx_dji_intersection", "us_exact_date_provider",
                     "accumulator.extend(entries.into_values())", "accumulator.finalize()"):
        assert evidence in source
    assert "ls_zero" in source


def test_reconcile_caps_and_last_good_retention_are_explicit_in_compose():
    source = RUST_LEDGER.read_text(encoding="utf-8")
    compose = yaml.safe_load((ROOT / "docker-compose.yml").read_text(encoding="utf-8"))
    environment = compose["services"]["core-engine"]["environment"]

    for key in (
        "N1_RECONCILE_MAX_SERIES",
        "N1_RECONCILE_MAX_BYTES",
        "N1_RECONCILE_MAX_ENTRIES",
        "N1_RECONCILE_MAX_WALL_SECONDS",
    ):
        assert key in environment
        assert key in source
    assert "last_good_retained: true" in source
    publication_at = source.index("DurableReplace::new(&series_ledger_path(root))")
    commit_at = source.index("publication.commit()", publication_at)
    entry_cap_at = source.index("reconcile entry cap exceeded", publication_at, commit_at)
    assert publication_at < entry_cap_at < commit_at

# Repo-wide executable ownership, independent of the current caller directory.
# M1's two matching files below are frozen historical measurement code, not
# production consumers. Other M1 files are not exempted by a directory wildcard.
M2_RAW_ACCESS_OWNERS = {
    "apps/open-trading-api/core-engine-rust/src/candle_audit/release_tests.rs": "BT-AUDIT-R cfg(test) isolated recover_startup post-release consumer fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_audit/tests.rs": "BT-BOOT-AUDIT-B cfg(test) durable marker/restart consumer fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_store/period_reset_tests.rs": "U28-D isolated reset/WAL restart fixtures (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/cal0h_periods.rs": "U28-D first KIS page WAL commit and full-floor restart fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/ingestion_coordinates_u28a_tests.rs": "U28-A cfg(test) isolated holiday-label legacy/v2 WAL replay and coverage fixture (Codx); retire with fixture",
    "apps/open-trading-api/core-engine-rust/src/us_ticker_identity/migration/tests.rs": "TR-1 cfg(test) synthetic legacy/v2 direct-commit refusal and WAL filtering regression (Codx); retire with fixture",
    "apps/open-trading-api/core-engine-rust/src/us_candle_store/cal0i_tests.rs": "CAL-0i cfg(test) synthetic eligibility/WAL regression fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/mk2.rs": "MK-2 cfg(test) synthetic WAL/checkpoint crash regression owner (Codx); retire with fixture",
    "apps/open-trading-api/core-engine-rust/src/ingestion_coordinates_wf2_tests.rs": "WF-2 synthetic APPLIED/receipt coverage regression only",
    "tests/architecture/n1_data_ledger_contracts.py": "scanner negative control contains a literal unowned reader",
    "apps/open-trading-api/core-engine-rust/src/candle_due.rs": "old eligibility-only cfg(test) fixture",
    "apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs": "old N1 writer and explicit test permit",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/paths.rs": "single physical namespace owner",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/tests.rs": "synthetic actual caller regressions",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/inc_wal_tests.rs": "INC-WAL-1 synthetic receipt/redo actual caller regressions",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/boot_fast_tests.rs": "BT-BOOT-FAST: synthetic proof/redo/performance fixtures only",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/boot_fast_startup_tests.rs": "BT-BOOT-FAST: synthetic startup/runtime separation fixtures only",
    "apps/open-trading-api/core-engine-rust/src/state.rs": "owner precedes startup recovery",
    "apps/open-trading-api/core-engine-rust/src/us_candle_update/c0_tests.rs": "C0 denominator fixture",
    "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs": "admitted US writer",
    "apps/open-trading-api/core-engine-rust/src/candle_wal.rs": "WAL authority and cfg(test) projection checks",
    "apps/open-trading-api/core-engine-rust/src/candle_store.rs": "admitted KR writer",
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport.rs": "P5F2 admitted KR reimport Replace writer",
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport/operator.rs": "P5F3 maintenance admission and post-WAL state settlement",
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport/tests.rs": "P5F2 synthetic replacement projection/recovery fixtures",
    "apps/open-trading-api/core-engine-rust/src/candle_provenance.rs": "cfg(test) fsync proof fixture",
    "apps/open-trading-api/core-engine-rust/src/candle_ingestion.rs": "admitted non-equity/staging writer",
    # 851b9589 / N15-R2: release when the synthetic display-only storage
    # refusal regression no longer calls the WAL commit/merge entry points.
    "apps/open-trading-api/core-engine-rust/src/n15_display_storage_tests.rs": "N15-R2 storage defense owner: isolated display-only WAL refusal regression",
    "scripts/m1-ledger-bench/m1_bench.rs": "frozen M1 historical benchmark",
    "scripts/m1-ledger-bench/m1b_probe.rs": "frozen M1 historical probe",
    "scripts/test-m2-ledger-gates.py": "owner M2: isolated gate harness copy/export destination; no product ledger access",
}


def _m2_check_repo_sources(sources):
    import re
    pattern = re.compile(r"series-date-ledger\.json|candle_wal::(?:merge(?:_runtime)?|commit|recover_coordinate|recover_coordinates|recover_all|recover_startup)\(")
    matched = {path for path, source in sources.items() if pattern.search(source)}
    assert matched, "no executable ownership selected"
    assert matched == set(M2_RAW_ACCESS_OWNERS), {
        "unowned": sorted(matched - set(M2_RAW_ACCESS_OWNERS)),
        "stale_allowance": sorted(set(M2_RAW_ACCESS_OWNERS) - matched),
    }
    return matched


def _m2_repo_sources():
    import subprocess
    paths = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        cwd=ROOT,
    ).decode().split("\0")
    extensions = {".rs", ".py", ".go", ".ts", ".tsx", ".js", ".mjs", ".sh"}
    return {path: (ROOT / path).read_text(errors="replace")
            for path in set(paths) if Path(path).suffix in extensions and (ROOT / path).is_file()}


def test_m2_repo_wide_raw_access_has_exact_owners():
    # Exact synthetic owners include INC-WAL-1 and MK-2; no directory exemption.
    assert len(_m2_check_repo_sources(_m2_repo_sources())) == 31


def test_m2_repo_scanner_rejects_zero_and_new_unowned_consumer():
    import pytest
    with pytest.raises(AssertionError, match="no executable ownership selected"):
        _m2_check_repo_sources({})
    sources = _m2_repo_sources()
    sources["unexpected/new-reader.py"] = 'open("candle-ingestion/series-date-ledger.json")'
    with pytest.raises(AssertionError, match="unexpected/new-reader.py"):
        _m2_check_repo_sources(sources)
