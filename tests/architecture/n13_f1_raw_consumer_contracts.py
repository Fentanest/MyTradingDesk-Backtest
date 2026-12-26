"""N13-F1 exact boundary for raw candle-store consumers.

Trading consumers must enter through the historical proof loader.  The only
product exception is strategy preview's display-only seed; store owners and a
frozen performance fixture are not discovered by a directory wildcard.
"""

from pathlib import Path
from functools import lru_cache
import re
import subprocess

import pytest


ROOT = Path(__file__).resolve().parents[2]
EXECUTABLE_EXTENSIONS = {
    ".Dockerfile", ".c", ".cc", ".cjs", ".cpp", ".cs", ".cts", ".dpr", ".go",
    ".h", ".hpp", ".html", ".java", ".js", ".jsx", ".kt", ".kts",
    ".mjs", ".mts", ".pas", ".php", ".pl", ".py", ".rb", ".rs",
    ".sh", ".swift", ".ts", ".tsx",
}
EXECUTABLE_FILENAMES = {"Dockerfile", "Makefile"}

# These Delphi-adjacent suffixes are data/configuration, not executable source.
# They remain explicit because the legacy sample is owned upstream and must not
# silently turn into a scanner gap if executable Delphi code moves into them.
NON_EXECUTABLE_EXTENSION_EXCLUSIONS = {
    ".dfm": {"purpose": "Delphi form resource", "owner": "legacy KIS sample"},
    ".dproj": {"purpose": "Delphi project metadata", "owner": "legacy KIS sample"},
}

# Macro-enabled workbooks can contain VBA, but the repository scanner cannot
# inspect their binary containers.  Keep this path list exact: adding another
# workbook must name its purpose and owner instead of widening an extension
# wildcard.
NON_EXECUTABLE_FILE_EXCLUSIONS = {
}

# The top-level data tree is populated by runtime service volumes, not source
# checkout content.  Some of those service-owned directories are deliberately
# unreadable to the host user, so repo-wide source discovery must not descend
# into them.
RUNTIME_SOURCE_SCAN_EXCLUSIONS = {
    "data/**": {
        "purpose": "runtime service volume data",
        "owner": "deployed service volumes",
    },
}

# Explicit file + function + purpose + owner registry.  It is deliberately not
# derived from the current matches: stale entries and new callers both fail.
ALLOW = {
    ("apps/open-trading-api/core-engine-rust/src/backtester/u28c_tests.rs", "krus2_period_store_adapters_keep_exact_period_and_missing_proof_boundary"): {
        "purpose": "synthetic raw/proven period reader comparison, with no production inputs",
        "owner": "BT-KRUS2-STORE regression test",
        "required": ("Fixture::new()", "loader.domestic(", "loader.us("),
    },
    ("apps/open-trading-api/core-engine-rust/src/ls_overseas_chart.rs", "load_us_store_proven"): {
        "purpose": "desk chart conversion after authority and canonical validation",
        "owner": "US desk chart",
        "required": ("load_required_http(", "read_required_http("),
    },
    ("apps/open-trading-api/core-engine-rust/src/series_fetch.rs", "fetch_us_historical_candles_for_session_proven"): {
        "purpose": "shared trading historical conversion after captured proof",
        "owner": "series fetch",
        "required": ("load_required(", "read_historical_required("),
    },
    # 0abf4d9c / N15-R1-fix5: bounded recovery-signal warm-hit regression.
    # Release only when this cfg(test) fixture stops comparing raw-reader cost.
    ("apps/open-trading-api/core-engine-rust/src/series_fetch.rs", "n15_e_recovery_signal_uses_zero_csv_read_bytes_on_warm_hit"): {
        "purpose": "synthetic full-read cost comparison against the zero-byte warm recovery signal",
        "owner": "N15-R1-fix5 regression test",
        "required": ("u11_take_read_cost()", "read_for_timeframe("),
    },
    ("apps/open-trading-api/core-engine-rust/src/store_routes.rs", "load_domestic_store_proven"): {
        "purpose": "domestic desk conversion after authority and canonical validation",
        "owner": "candle store routes",
        "required": ("load_required_http(", "read_required_http("),
    },
    ("apps/open-trading-api/core-engine-rust/src/store_routes/today_tests.rs", "n13_u11_cost_old130_against_whole_day_cold_and_warm"): {
        "purpose": "frozen raw-reader performance comparison fixture",
        "owner": "N13-U11 regression test",
        "required": ("mode == \"old130\"",),
    },
}

RAW_MODULES = {"candle_store", "us_candle_store"}
RAW_READERS = {"read_for_timeframe", "read_for_timeframe_tail"}
from ._helpers import (
    RUST_FUNCTION,
    collect_raw_module_aliases,
    is_raw_module_path,
    raw_reader_references,
    rust_function,
    rust_function_at,
    rust_module_path,
    rust_tokens,
    use_entries,
)

_rust_tokens = rust_tokens
_use_entries = use_entries
_rust_module_path = rust_module_path


def _is_raw_module_path(
    path: tuple[str, ...],
    exported_alias_paths: set[tuple[str, ...]] | frozenset[tuple[str, ...]],
) -> bool:
    return is_raw_module_path(path, exported_alias_paths, RAW_MODULES)


def _is_exported_raw_alias_path(
    path: tuple[str, ...],
    exported_alias_paths: frozenset[tuple[str, ...]],
) -> bool:
    from ._helpers import is_exported_raw_alias_path

    return is_exported_raw_alias_path(path, exported_alias_paths)


def _collect_raw_module_aliases(
    sources: dict[str, str],
) -> tuple[frozenset[tuple[str, ...]], dict[str, frozenset[str]]]:
    return collect_raw_module_aliases(sources, RAW_MODULES)


def _raw_reader_references(
    path: str,
    source: str,
    exported_alias_paths: frozenset[tuple[str, ...]],
    local_aliases: dict[str, frozenset[str]],
) -> tuple[tuple[int, ...], tuple[str, ...]]:
    return raw_reader_references(
        path, source, exported_alias_paths, local_aliases, RAW_MODULES, RAW_READERS
    )


def _function_at(source: str, offset: int) -> tuple[str, str]:
    return rust_function_at(source, offset)


def _function(source: str, name: str) -> str:
    return rust_function(source, name)


def _check_sources(sources: dict[str, str]) -> tuple[set[tuple[str, str]], int]:
    exported_alias_paths, local_aliases = _collect_raw_module_aliases(sources)
    aliases: dict[str, list[str]] = {}
    references: dict[str, list[int]] = {}
    for path, source in sources.items():
        source_references, source_aliases = _raw_reader_references(
            path,
            source,
            exported_alias_paths,
            local_aliases,
        )
        if source_aliases:
            aliases[path] = source_aliases
        if source_references:
            references[path] = source_references
    assert not aliases, {"raw_reader_alias_or_import": aliases}

    matched: set[tuple[str, str]] = set()
    call_count = 0
    bodies: dict[tuple[str, str], str] = {}
    for path, offsets in references.items():
        source = sources[path]
        for offset in offsets:
            function, body = _function_at(source, offset)
            key = (path, function)
            matched.add(key)
            bodies[key] = body
            call_count += 1

    assert matched, "no executable raw store access selected"
    assert matched == set(ALLOW), {
        "unowned": sorted(matched - set(ALLOW)),
        "stale_allowance": sorted(set(ALLOW) - matched),
    }
    for key, contract in ALLOW.items():
        for token in contract["required"]:
            assert token in bodies[key], f"missing boundary {token!r}: {key}"

    # Both market inputs delegate through the shared conversion/proof boundary.
    data_loader = sources["apps/open-trading-api/core-engine-rust/src/backtester/data_loader.rs"]
    conversion = _function(data_loader, "read_historical_series")
    assert "self.load(" in conversion
    assert "convert_verified(" in conversion
    assert "candle_store::read_candles(" not in data_loader
    assert "us_candle_store::read_range(" not in data_loader

    historical = _function(data_loader, "load_historical_series")
    assert "self.read_historical_series(" in historical
    assert "self.period_visibility(" in historical
    prepared = _function(data_loader, "prepared_equity")
    assert "self.read_historical_series(" in prepared
    assert "self.select_rows(" in prepared
    assert "self.period_visibility(" in _function(data_loader, "select_rows")

    loader = _function(data_loader, "load")
    # BADROW passes the same protected loader generation to its physical-gap read.
    assert "load_required_with_generation(" in loader
    assert "read_required_verified(" in loader

    # series_fetch's small canonical validator is part of the same wrapper.
    series_fetch = sources["apps/open-trading-api/core-engine-rust/src/series_fetch.rs"]
    validator = _function(series_fetch, "read_historical_required")
    assert "historical_reader::read_required(" in validator
    return matched, call_count


@lru_cache(maxsize=1)
def _repo_sources() -> dict[str, str]:
    git_paths = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        cwd=ROOT,
    ).decode().split("\0")
    rg_paths = subprocess.check_output(
        [
            "rg",
            "--files",
            "--hidden",
            "-0",
            *(
                option
                for path in RUNTIME_SOURCE_SCAN_EXCLUSIONS
                for option in ("--glob", f"!{path}")
            ),
        ],
        cwd=ROOT,
    ).decode().split("\0")
    paths = set(git_paths) | set(rg_paths)
    return {
        path: (ROOT / path).read_text(errors="replace")
        for path in paths
        if path
        and (
            Path(path).suffix in EXECUTABLE_EXTENSIONS
            or Path(path).name in EXECUTABLE_FILENAMES
        )
        and (ROOT / path).is_file()
        and ".git" not in Path(path).parts
    }


def test_n13_f1_repo_wide_raw_consumers_have_exact_owners_and_boundaries():
    matched, call_count = _check_sources(_repo_sources())
    print(f"selected raw owners={len(matched)} references={call_count}")
    assert len(matched) == 6
    assert call_count == 10


def test_n13_f1_scanner_rejects_zero_selection_and_new_raw_consumer():
    with pytest.raises(AssertionError, match="no executable raw store access selected"):
        _check_sources({})

    sources = dict(_repo_sources())
    sources["unexpected/trading_consumer.rs"] = (
        "fn trade() { let _ = crate::candle_store::"
        "read_for_timeframe(root, venue, symbol, timeframe); }"
    )
    with pytest.raises(AssertionError, match="unexpected/trading_consumer.rs"):
        _check_sources(sources)


def test_n13_f1_scanner_rejects_raw_reader_alias_bypass():
    sources = dict(_repo_sources())
    sources["unexpected/aliased_consumer.rs"] = (
        "use crate::candle_store "
        "as raw; fn trade() { let _ = raw::read_for_timeframe(root, venue, symbol, timeframe); }"
    )
    with pytest.raises(AssertionError, match="raw_reader_alias_or_import"):
        _check_sources(sources)


def test_n13_f1_scanner_rejects_astra_nested_module_alias_counterexample():
    sources = dict(_repo_sources())
    sources["unexpected/nested_module_alias.rs"] = (
        "use crate::{candle_store as raw}; "
        "fn trade() { let _ = raw::read_for_timeframe(root, venue, symbol, timeframe); }"
    )
    with pytest.raises(AssertionError, match="raw_reader_alias_or_import"):
        _check_sources(sources)


def test_n13_f1_scanner_rejects_astra_nested_function_import_counterexample():
    sources = dict(_repo_sources())
    sources["unexpected/nested_function_import.rs"] = (
        "use crate::{candle_store::{read_for_timeframe as raw_read}}; "
        "fn trade() { let _ = raw_read(root, venue, symbol, timeframe); }"
    )
    with pytest.raises(AssertionError, match="raw_reader_alias_or_import"):
        _check_sources(sources)


def test_n13_f1_scanner_rejects_astra_function_pointer_counterexample():
    sources = dict(_repo_sources())
    sources["unexpected/function_pointer.rs"] = (
        "fn trade() { let reader = crate::candle_store::read_for_timeframe; "
        "let _ = reader(root, venue, symbol, timeframe); }"
    )
    with pytest.raises(AssertionError, match="unexpected/function_pointer.rs"):
        _check_sources(sources)


def test_n13_f1_scanner_rejects_astra_glob_import_counterexample():
    counterexample = (
        "use crate::candle_store::*; "
        "fn trade() { let _ = read_for_timeframe(root, venue, symbol, timeframe); }"
    )
    path = "unexpected/glob_consumer.rs"
    exported_alias_paths, local_aliases = _collect_raw_module_aliases(
        {path: counterexample}
    )
    references, bypasses = _raw_reader_references(
        path,
        counterexample,
        exported_alias_paths,
        local_aliases,
    )
    assert len(references) == 1
    assert bypasses == ("raw module glob import",)

    sources = dict(_repo_sources())
    main_path = "apps/open-trading-api/core-engine-rust/src/series_fetch.rs"
    assert "crate::candle_store::read_for_timeframe(" in sources[main_path]
    sources[main_path] = (
        "use crate::candle_store::*;\n"
        + sources[main_path].replace(
            "crate::candle_store::read_for_timeframe(",
            "read_for_timeframe(",
            1,
        )
    )
    with pytest.raises(AssertionError, match="raw module glob import"):
        _check_sources(sources)


def test_n13_f1_scanner_rejects_astra_cross_file_reexport_counterexample():
    sources = dict(_repo_sources())
    sources["unexpected/raw_exports.rs"] = (
        "pub(crate) use crate::candle_store::{self as cs};"
    )
    consumer_path = "unexpected/trading_consumer.rs"
    sources[consumer_path] = (
        "fn trade() { let _ = crate::unexpected::raw_exports::cs::"
        "read_for_timeframe(root, venue, symbol, timeframe); }"
    )

    exported_alias_paths, local_aliases = _collect_raw_module_aliases(sources)
    assert ("crate", "unexpected", "raw_exports", "cs") in exported_alias_paths
    references, bypasses = _raw_reader_references(
        consumer_path,
        sources[consumer_path],
        exported_alias_paths,
        local_aliases,
    )
    assert len(references) == 1
    assert bypasses == ("raw exported path alias",)
    with pytest.raises(AssertionError, match="raw_reader_alias_or_import"):
        _check_sources(sources)

    replacement_sources = dict(_repo_sources())
    replacement_sources["unexpected/raw_exports.rs"] = sources[
        "unexpected/raw_exports.rs"
    ]
    main_path = "apps/open-trading-api/core-engine-rust/src/series_fetch.rs"
    direct_reader = "crate::candle_store::read_for_timeframe("
    assert direct_reader in replacement_sources[main_path]
    replacement_sources[main_path] = replacement_sources[main_path].replace(
        direct_reader,
        "crate::unexpected::raw_exports::cs::read_for_timeframe(",
        1,
    )
    with pytest.raises(AssertionError, match="raw exported path alias"):
        _check_sources(replacement_sources)


def test_n13_f1_non_executable_xlsm_exclusions_are_exact_and_owned():
    tracked_xlsm = set(
        subprocess.check_output(
            ["git", "ls-files", "-z", "--", "*.xlsm"],
            cwd=ROOT,
        ).decode().split("\0")
    ) - {""}
    assert tracked_xlsm == set(NON_EXECUTABLE_FILE_EXCLUSIONS)
    assert all(
        contract["purpose"] and contract["owner"]
        for contract in NON_EXECUTABLE_FILE_EXCLUSIONS.values()
    )
