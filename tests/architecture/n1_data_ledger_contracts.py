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
