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
RUST_FUNCTION = re.compile(
    r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:async[ \t]+)?"
    r"fn[ \t]+([A-Za-z_][A-Za-z0-9_]*)\b"
)


@lru_cache(maxsize=None)
def _rust_tokens(source: str) -> tuple[tuple[str, int], ...]:
    """Return Rust identifiers and punctuation, excluding comments/literals."""
    tokens: list[tuple[str, int]] = []
    index = 0
    length = len(source)
    while index < length:
        if source[index].isspace():
            index += 1
            continue
        if source.startswith("//", index):
            newline = source.find("\n", index + 2)
            index = length if newline < 0 else newline + 1
            continue
        if source.startswith("/*", index):
            depth = 1
            index += 2
            while index < length and depth:
                if source.startswith("/*", index):
                    depth += 1
                    index += 2
                elif source.startswith("*/", index):
                    depth -= 1
                    index += 2
                else:
                    index += 1
            continue

        raw = re.match(r'(?:br|r)(?P<hashes>#+)?"', source[index:])
        if raw:
            hashes = raw.group("hashes") or ""
            terminator = '"' + hashes
            end = source.find(terminator, index + raw.end())
            index = length if end < 0 else end + len(terminator)
            continue

        literal_prefix = 2 if source.startswith('b"', index) else 1
        quote = source[index + literal_prefix - 1]
        if quote == '"':
            cursor = index + literal_prefix
            while cursor < length:
                if source[cursor] == "\\":
                    cursor += 2
                elif source[cursor] == quote:
                    cursor += 1
                    break
                else:
                    cursor += 1
            index = cursor
            continue

        character = re.match(r"(?:b)?'(?:\\.|[^'\\])'", source[index:])
        if character:
            index += character.end()
            continue

        identifier = re.match(r"(?:r#)?[A-Za-z_][A-Za-z0-9_]*", source[index:])
        if identifier:
            value = identifier.group(0).removeprefix("r#")
            tokens.append((value, index))
            index += identifier.end()
            continue
        if source.startswith("::", index):
            tokens.append(("::", index))
            index += 2
            continue
        tokens.append((source[index], index))
        index += 1
    return tuple(tokens)


@lru_cache(maxsize=None)
def _use_entries(
    source: str,
) -> tuple[tuple[tuple[str, ...], str | None, bool, bool], ...]:
    """Expand Rust use trees into target, binding, explicit-alias and glob entries."""

    def split_top_level(values: tuple[str, ...]) -> list[tuple[str, ...]]:
        parts: list[tuple[str, ...]] = []
        start = 0
        depth = 0
        for index, value in enumerate(values):
            if value == "{":
                depth += 1
            elif value == "}":
                depth -= 1
            elif value == "," and depth == 0:
                parts.append(values[start:index])
                start = index + 1
        parts.append(values[start:])
        return [part for part in parts if part]

    def identifiers(values: tuple[str, ...]) -> tuple[str, ...]:
        return tuple(
            value
            for value in values
            if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", value)
        )

    def expand(
        values: tuple[str, ...],
        prefix: tuple[str, ...] = (),
    ) -> list[tuple[tuple[str, ...], str | None, bool, bool]]:
        depth = 0
        group_start = None
        group_end = None
        for index, value in enumerate(values):
            if value == "{":
                if depth == 0:
                    group_start = index
                depth += 1
            elif value == "}":
                depth -= 1
                if depth == 0:
                    group_end = index
                    break
        if group_start is not None:
            assert group_end is not None, "unterminated Rust use tree"
            branch_prefix = prefix + identifiers(values[:group_start])
            expanded: list[tuple[tuple[str, ...], str | None, bool, bool]] = []
            for branch in split_top_level(values[group_start + 1:group_end]):
                expanded.extend(expand(branch, branch_prefix))
            return expanded

        if values and values[-1] == "*":
            return [(prefix + identifiers(values[:-1]), None, False, True)]

        explicit_alias = "as" in values
        if explicit_alias:
            alias_index = values.index("as")
            target_values = values[:alias_index]
            binding = values[alias_index + 1]
        else:
            target_values = values
            binding = None
        target_suffix = identifiers(target_values)
        if target_suffix == ("self",):
            target = prefix
        else:
            target = prefix + target_suffix
        if binding is None and target:
            binding = target[-1]
        return [(target, binding, explicit_alias, False)]

    tokens = _rust_tokens(source)
    entries: list[tuple[tuple[str, ...], str | None, bool, bool]] = []
    for start, (token, _) in enumerate(tokens):
        if token != "use":
            continue
        end = start + 1
        while end < len(tokens) and tokens[end][0] != ";":
            end += 1
        entries.extend(expand(tuple(value for value, _ in tokens[start + 1:end])))
    return tuple(entries)


def _rust_module_path(path: str) -> tuple[str, ...]:
    parts = list(Path(path).with_suffix("").parts)
    if "src" in parts:
        parts = parts[len(parts) - 1 - parts[::-1].index("src") + 1:]
    if parts and parts[-1] in {"lib", "main", "mod"}:
        parts.pop()
    return tuple(parts)


def _is_raw_module_path(
    path: tuple[str, ...],
    exported_alias_paths: set[tuple[str, ...]] | frozenset[tuple[str, ...]],
) -> bool:
    if path and path[-1] in RAW_MODULES:
        return True
    variants = {path}
    if path and path[0] == "crate":
        variants.add(path[1:])
    for alias in exported_alias_paths:
        alias_variants = {alias}
        if alias and alias[0] == "crate":
            alias_variants.add(alias[1:])
        if variants & alias_variants:
            return True
    return False


def _is_exported_raw_alias_path(
    path: tuple[str, ...],
    exported_alias_paths: frozenset[tuple[str, ...]],
) -> bool:
    variants = {path}
    if path and path[0] == "crate":
        variants.add(path[1:])
    for alias in exported_alias_paths:
        alias_variants = {alias}
        if alias and alias[0] == "crate":
            alias_variants.add(alias[1:])
        if variants & alias_variants:
            return True
    return False


def _collect_raw_module_aliases(
    sources: dict[str, str],
) -> tuple[frozenset[tuple[str, ...]], dict[str, frozenset[str]]]:
    """Resolve local bindings and file-addressable paths for raw module aliases."""
    entries = {
        path: _use_entries(source) if Path(path).suffix == ".rs" else ()
        for path, source in sources.items()
    }
    exported_alias_paths: set[tuple[str, ...]] = set()
    local_aliases: dict[str, set[str]] = {path: set() for path in sources}

    changed = True
    while changed:
        changed = False
        for path, source_entries in entries.items():
            for target, binding, _, glob in source_entries:
                if glob or binding is None:
                    continue
                if not _is_raw_module_path(target, exported_alias_paths):
                    continue
                if binding not in local_aliases[path]:
                    local_aliases[path].add(binding)
                    changed = True
                exported_path = ("crate", *_rust_module_path(path), binding)
                if exported_path not in exported_alias_paths:
                    exported_alias_paths.add(exported_path)
                    changed = True

    return frozenset(exported_alias_paths), {
        path: frozenset(bindings) for path, bindings in local_aliases.items()
    }


def _raw_reader_references(
    path: str,
    source: str,
    exported_alias_paths: frozenset[tuple[str, ...]],
    local_aliases: dict[str, frozenset[str]],
) -> tuple[tuple[int, ...], tuple[str, ...]]:
    """Find raw reader path values/calls and forbidden import aliases by identifier."""
    if Path(path).suffix != ".rs":
        return (), ()
    tokens = _rust_tokens(source)
    bypasses: list[str] = []
    has_raw_glob_import = False
    has_raw_reader = any(reader in source for reader in RAW_READERS)
    for target, _, explicit_alias, glob in _use_entries(source):
        if target and target[-1] in RAW_READERS and _is_raw_module_path(
            target[:-1], exported_alias_paths
        ):
            bypasses.append("raw function import")
            continue
        if not _is_raw_module_path(target, exported_alias_paths):
            continue
        if has_raw_reader and explicit_alias:
            bypasses.append("raw module path alias")
        if glob:
            has_raw_glob_import = True
            bypasses.append("raw module glob import")

    references: list[int] = []
    for reader_index, (token, offset) in enumerate(tokens):
        if token not in RAW_READERS:
            continue

        is_unprefixed_glob_call = (
            has_raw_glob_import
            and (reader_index == 0 or tokens[reader_index - 1][0] != "::")
            and reader_index + 1 < len(tokens)
            and tokens[reader_index + 1][0] == "("
        )
        if is_unprefixed_glob_call:
            references.append(offset)
            continue

        if reader_index < 2 or tokens[reader_index - 1][0] != "::":
            continue
        path_identifiers: list[str] = []
        cursor = reader_index - 2
        while cursor >= 0:
            value = tokens[cursor][0]
            if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", value):
                break
            path_identifiers.append(value)
            if cursor < 2 or tokens[cursor - 1][0] != "::":
                break
            cursor -= 2
        reader_path = tuple(reversed(path_identifiers))
        uses_exported_alias = _is_exported_raw_alias_path(
            reader_path,
            exported_alias_paths,
        )
        if uses_exported_alias:
            bypasses.append("raw exported path alias")
        if uses_exported_alias or (
            _is_raw_module_path(reader_path, exported_alias_paths)
            or bool(set(reader_path) & set(local_aliases.get(path, ())))
        ):
            references.append(offset)
    return tuple(references), tuple(bypasses)


def _function_at(source: str, offset: int) -> tuple[str, str]:
    markers = list(RUST_FUNCTION.finditer(source, 0, offset + 1))
    assert markers, "raw access is outside a named Rust function"
    marker = markers[-1]
    following = RUST_FUNCTION.search(source, marker.end())
    end = following.start() if following else len(source)
    return marker.group(1), source[marker.start():end]


def _function(source: str, name: str) -> str:
    marker = re.search(
        RUST_FUNCTION.pattern.replace("([A-Za-z_][A-Za-z0-9_]*)", re.escape(name)),
        source,
    )
    assert marker, f"missing function: {name}"
    following = RUST_FUNCTION.search(source, marker.end())
    end = following.start() if following else len(source)
    return source[marker.start():end]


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
