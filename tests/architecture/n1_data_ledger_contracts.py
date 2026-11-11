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
    # P1: the WTS index-freshness reader (market_index_freshness.go) was
    # unreachable and is deleted; no gateway code may hold a Toss client.
    assert not (ROOT / "apps/open-trading-api/api-gateway-go/handlers/market_index_freshness.go").exists()
    assert not (ROOT / "apps/open-trading-api/api-gateway-go/toss").exists()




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
