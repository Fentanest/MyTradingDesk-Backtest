"""BT #72 structural guards for the six repeated ingestion failures.

The production consumers live in Rust; these checks fail when a producer or a
wiring point silently diverges from them. They are static by design: the same
mutation that reintroduces the defect must turn one of them red.
"""

import os
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[2]
CORE = ROOT / "apps/open-trading-api/core-engine-rust/src"
OBSERVABILITY = CORE / "ingestion_observability.rs"
COORDINATES = CORE / "ingestion_coordinates.rs"
CHECKPOINT = CORE / "ingestion_checkpoint.rs"
MAIN = CORE / "main.rs"


def _without_line_comments(source: str) -> str:
    return re.sub(r"//[^\n]*", "", source)


def test_error_class_allowlist_has_single_source():
    observability = OBSERVABILITY.read_text(encoding="utf-8")
    coordinates = COORDINATES.read_text(encoding="utf-8")

    # The one owned allowlist. Coordinates must consume it, not clone it.
    assert re.search(
        r"pub\(crate\) const ERRORS\s*:\s*&\[&str\]\s*=\s*&\[", observability
    ), "ingestion_observability::ERRORS is the single error-class allowlist"
    assert "ingestion_observability::ERRORS" in coordinates

    # A local copy carrying the same classes would silently drift from the
    # owned list, which is exactly the BT #72 producer/consumer split.
    duplicated = [
        match.group(1)
        for match in re.finditer(
            r"const\s+([A-Z0-9_]*ERROR[A-Z0-9_]*)\s*:\s*&\[&str\]\s*=\s*&\[([^\]]*)\]",
            coordinates,
            re.DOTALL,
        )
        if "provider_transient" in match.group(2)
        and "credential_unavailable" in match.group(2)
    ]
    assert duplicated == [], f"duplicated error-class allowlists: {duplicated}"


def test_checkpoint_view_projection_covers_observability_leg_fields():
    observability = OBSERVABILITY.read_text(encoding="utf-8")
    checkpoint = CHECKPOINT.read_text(encoding="utf-8")

    # Derive the required keys from the real consumer, not a second literal.
    consumed = set(re.findall(r'leg\["([A-Za-z0-9_]+)"\]', observability))
    consumed |= set(
        re.findall(r'\["leg"\]\["([A-Za-z0-9_]+)"\]', observability)
    )
    assert consumed, "observability must read leg fields"

    leg_block = checkpoint.split("Self::Leg => matches!(", 1)[1].split("),", 1)[0]
    leg_keys = set(re.findall(r'"([A-Za-z0-9_]+)"', leg_block))
    # `symbol` is projected by a child view, not by `keep`.
    scalar_consumed = consumed - {"symbol"}
    assert scalar_consumed <= leg_keys, {
        "missing": sorted(scalar_consumed - leg_keys),
        "kept": sorted(leg_keys),
    }

    symbol_keep = re.search(r'Self::Symbol\s*=>\s*key\s*==\s*"([A-Za-z0-9_]+)"', checkpoint)
    assert symbol_keep is not None, "View::Symbol must keep its symbol key"
    assert symbol_keep.group(1) == "symbol"


def test_main_rs_wires_all_background_ingestion_and_sync_modules():
    main = _without_line_comments(MAIN.read_text(encoding="utf-8"))
    required = (
        "candle_ingestion::bootstrap(",
        "candle_store::spawn_daily_updater(",
        "us_candle_store::spawn_daily_updater(",
        "investor_flow_store::spawn_daily_updater(",
        "us_ticker_identity::sec_sync::spawn_sec_sync(",
        "data_integrity_ledger::bootstrap(",
        "provider_bad_rows::spawn_startup_warmup(",
    )
    missing = [entry for entry in required if entry not in main]
    assert missing == [], f"background ingestion entry points not wired: {missing}"


def test_scale_gate_reports_missing_test_python_clearly(tmp_path):
    # A Python that exists and is executable but cannot import pytest stands in
    # for a worktree without `.venv-tests`. The gate must name that cause and
    # stop before any Rust build, not fall through to an opaque pytest error.
    fake_python = tmp_path / "python-without-pytest"
    fake_python.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
    fake_python.chmod(0o755)

    completed = subprocess.run(
        ["bash", str(ROOT / "scripts/verify-ingestion-scale-guards.sh"), "--quick"],
        env={**os.environ, "MTD_TEST_PYTHON": str(fake_python)},
        capture_output=True,
        text=True,
        timeout=60,
    )

    output = completed.stdout + completed.stderr
    assert completed.returncode != 0, output
    assert "시험용 Python 없음" in output, output
