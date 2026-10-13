from __future__ import annotations

from pathlib import Path
from collections import Counter
import os
import re

import yaml

ROOT = Path(__file__).resolve().parents[2]

# Source-only repo walk. Exclusions are fixed repository-relative paths, never
# global basenames: a future product subtree named `data` or `vendor` must not
# disappear from a repository-wide contract scan.
ARCH_SCAN_EXCLUDED_PATHS = {
    ".git": "Git metadata / Git",
    ".worktrees": "separate task checkouts / task dispatcher",
    ".venv-tests": "installed Python test environment / test tooling",
    ".sol-logs": "task-local Rust build output and verification logs",
    "data": "runtime broker/application state / deployment operator",
    "apps/open-trading-api/backtester/data": "runtime backtest state / backtester owner",
    "apps/open-trading-api/backtester/frontend/.next": "Next build output / Next.js",
    "apps/open-trading-api/backtester/frontend/node_modules": "installed JS dependencies / package manager",
    "apps/open-trading-api/core-engine-rust/target": "Rust build output / Cargo",
    "apps/open-trading-api/strategy_builder/data": "runtime strategy state / deployment operator",
    "apps/open-trading-api/strategy_builder/frontend/.next": "Next build output / Next.js",
    "apps/open-trading-api/strategy_builder/frontend/node_modules": "installed JS dependencies / package manager",
    "tests/e2e/node_modules": "installed e2e dependencies / package manager",
}
ARCH_SCAN_EXTENSIONS = {".rs", ".go", ".py", ".ts", ".tsx", ".js", ".jsx"}
RUST_RAW_STRING_PREFIX = re.compile(r'(?:b)?r(#+)?"')
ARCH_SCAN_EXCLUDED_FILES = {
    # The contract necessarily quotes every allowed source line; including
    # itself would turn the declarative allowlist into a false product write.
    "tests/architecture/watch_bot_wiring.py": "architecture fixture / repository contract owner",
}

def _path_is_arch_scan_excluded(relative: str) -> bool:
    return relative in ARCH_SCAN_EXCLUDED_PATHS

def _rust_code_character_positions(source: str, start: int = 0):
    """Yield Rust code character offsets while skipping comments and literals."""
    index = start
    block_comment_depth = 0
    while index < len(source):
        if block_comment_depth:
            if source.startswith("/*", index):
                block_comment_depth += 1
                index += 2
            elif source.startswith("*/", index):
                block_comment_depth -= 1
                index += 2
            else:
                index += 1
            continue
        if source.startswith("//", index):
            newline = source.find("\n", index + 2)
            index = len(source) if newline < 0 else newline + 1
            continue
        if source.startswith("/*", index):
            block_comment_depth = 1
            index += 2
            continue

        raw = RUST_RAW_STRING_PREFIX.match(source, index)
        if raw:
            hashes = raw.group(1) or ""
            terminator = '"' + hashes
            end = source.find(terminator, raw.end())
            if end < 0:
                raise AssertionError("unterminated Rust raw string")
            index = end + len(terminator)
            continue
        if source[index] in {'"', "'"}:
            quote = source[index]
            # A Rust lifetime (`'a`) is not a character literal. Treat a
            # single quote as a literal only when a closing quote is nearby.
            if quote == "'" and not re.match(
                r"'(?:\\.|[^\\'\n])'", source[index : index + 8]
            ):
                yield index
                index += 1
                continue
            index += 1
            while index < len(source):
                if source[index] == "\\":
                    index += 2
                elif source[index] == quote:
                    index += 1
                    break
                else:
                    index += 1
            continue
        yield index
        index += 1

def _rust_matching_brace(source: str, opening: int) -> int:
    """Return the matching Rust brace while ignoring comments and literals."""
    assert source[opening] == "{"
    depth = 0
    for index in _rust_code_character_positions(source, opening):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return index
    raise AssertionError("unterminated Rust inline module")

def _rust_next_item_terminator(source: str, start: int) -> tuple[int, str]:
    """Find the first code-level Rust block opener or item semicolon."""
    for index in _rust_code_character_positions(source, start):
        if source[index] in {"{", ";"}:
            return index, source[index]
    raise AssertionError("cfg(test) Rust item has no body or semicolon")

def _split_top_level_arguments(value: str) -> list[str]:
    arguments: list[str] = []
    start = 0
    depth = 0
    for index, character in enumerate(value):
        if character == "(":
            depth += 1
        elif character == ")":
            depth -= 1
        elif character == "," and depth == 0:
            arguments.append(value[start:index].strip())
            start = index + 1
    arguments.append(value[start:].strip())
    return [argument for argument in arguments if argument]

def _cfg_predicate_requires_test(predicate: str) -> bool:
    """True only when the cfg predicate cannot be enabled in production."""
    compact = re.sub(r"\s+", "", predicate)
    if compact == "test":
        return True
    call = re.fullmatch(r"(all|any)\((.*)\)", compact)
    if not call:
        return False
    children = _split_top_level_arguments(call.group(2))
    if call.group(1) == "all":
        return any(_cfg_predicate_requires_test(child) for child in children)
    return bool(children) and all(
        _cfg_predicate_requires_test(child) for child in children
    )

def _matching_plain_delimiter(source: str, opening: int, left: str, right: str) -> int:
    depth = 0
    for index in range(opening, len(source)):
        if source[index] == left:
            depth += 1
        elif source[index] == right:
            depth -= 1
            if depth == 0:
                return index
    raise AssertionError(f"unterminated Rust delimiter: {left}")

def _test_only_rust_item_spans(source: str) -> list[tuple[int, int]]:
    spans: list[tuple[int, int]] = []
    cfg = re.compile(r"#\s*\[\s*cfg\s*\(")
    for match in cfg.finditer(source):
        opening = source.find("(", match.start(), match.end())
        closing = _matching_plain_delimiter(source, opening, "(", ")")
        bracket = source.find("]", closing + 1)
        if bracket < 0 or not _cfg_predicate_requires_test(source[opening + 1 : closing]):
            continue
        item_start = bracket + 1
        while True:
            whitespace = re.match(r"\s*", source[item_start:])
            item_start += whitespace.end() if whitespace else 0
            if not source.startswith("#", item_start):
                break
            attribute_open = source.find("[", item_start)
            if attribute_open < 0:
                break
            attribute_close = _matching_plain_delimiter(
                source, attribute_open, "[", "]"
            )
            item_start = attribute_close + 1
        terminator, kind = _rust_next_item_terminator(source, item_start)
        if kind == ";":
            item_end = terminator + 1
        else:
            item_end = _rust_matching_brace(source, terminator) + 1
        spans.append((match.start(), item_end))
    return spans

def _without_excluded_test_regions(relative: str, source: str) -> str:
    if not relative.endswith(".rs"):
        return source
    kept = list(source)
    try:
        spans = _test_only_rust_item_spans(source)
    except AssertionError as error:
        raise AssertionError(f"{error}: {relative}") from error
    for start, end in spans:
        for index in range(start, end):
            if kept[index] not in "\r\n":
                kept[index] = " "
    return "".join(kept)

def _normalized_executable_source(relative: str, source: str) -> str:
    production = _without_excluded_test_regions(relative, source)
    return re.sub(r"\s+", " ", production).strip()

def _scan_executable_text(
    relative: str,
    source: str,
    patterns: dict[str, re.Pattern[str]],
) -> list[tuple[str, str]]:
    normalized = _normalized_executable_source(relative, source)
    matches: list[tuple[str, str]] = []
    for kind, pattern in patterns.items():
        matches.extend((relative, kind) for _ in pattern.finditer(normalized))
    if patterns is globals().get("OWNERSHIP_ERASURE_PATTERNS"):
        matches.extend(_scan_sensitive_zeroing_helper_calls(relative, source))
    return matches

def _repo_executable_matches(
    patterns: dict[str, re.Pattern[str]],
) -> list[tuple[str, str]]:
    matches: list[tuple[str, str]] = []
    sources: dict[str, str] = {}
    for root, dirs, files in os.walk(ROOT):
        base = Path(root)
        dirs[:] = [
            name
            for name in dirs
            if not _path_is_arch_scan_excluded(
                (base / name).relative_to(ROOT).as_posix()
            )
        ]
        for name in files:
            path = base / name
            if path.suffix not in ARCH_SCAN_EXTENSIONS:
                continue
            relative = path.relative_to(ROOT).as_posix()
            if relative in ARCH_SCAN_EXCLUDED_FILES:
                continue
            sources[relative] = path.read_text(encoding="utf-8", errors="strict")
    external_test_files = _external_test_only_rust_files(sources)
    for relative, source in sources.items():
        if relative in external_test_files:
            continue
        matches.extend(
            _scan_executable_text(
                relative,
                source,
                patterns,
            )
        )
    if patterns is globals().get("OWNERSHIP_ERASURE_PATTERNS"):
        matches.extend(_scan_cross_module_sensitive_zeroing_helper_calls(
            {
                relative: source
                for relative, source in sources.items()
                if relative not in external_test_files
            }
        ))
    return matches

def _external_test_only_rust_files(sources: dict[str, str]) -> set[str]:
    references: dict[str, list[bool]] = {}
    declaration = re.compile(
        r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_]\w*)\s*;"
    )
    for relative, source in sources.items():
        if not relative.endswith(".rs"):
            continue
        test_spans = _test_only_rust_item_spans(source)
        path = Path(relative)
        module_base = (
            path.parent
            if path.name in {"mod.rs", "lib.rs", "main.rs"}
            else path.parent / path.stem
        )
        for match in declaration.finditer(source):
            candidates = [
                module_base / f"{match.group(1)}.rs",
                module_base / match.group(1) / "mod.rs",
            ]
            target = next(
                (candidate.as_posix() for candidate in candidates if candidate.as_posix() in sources),
                None,
            )
            if target is None:
                continue
            test_only = any(start <= match.start() < end for start, end in test_spans)
            references.setdefault(target, []).append(test_only)
    return {
        relative
        for relative, flags in references.items()
        if flags and all(flags)
    }

SCOPE_WRITE_PATTERNS = {
    "execution_provider_write": re.compile(
        r"\bconfig\s*\.\s*execution_provider\s*=(?!=)"
    ),
    "execution_profile_write": re.compile(
        r"\bconfig\s*\.\s*execution_profile\s*=(?!=)"
    ),
}

OWNERSHIP_SCOPE_DIAGNOSTIC_WRITE_PATTERNS = {
    f"scope_{field}_write": re.compile(
        rf"\b[A-Za-z_]\w*(?:\s*\.\s*[A-Za-z_]\w*)*\s*\.\s*"
        rf"scope_{field}\s*=(?!=)"
    )
    for field in (
        "status",
        "kind",
        "severity",
        "message",
        "revision",
        "updated_at",
    )
}

OWNERSHIP_ERASURE_PATTERNS = {
    **{
        f"positions_{operation}": re.compile(
            rf"\bownership\s*\.\s*positions\s*\.\s*{operation}\s*\("
        )
        for operation in ("insert", "remove", "clear", "retain", "drain", "swap_remove")
    },
    "ownership_replace": re.compile(r"\.\s*ownership\s*=(?!=)"),
    "positions_replace": re.compile(r"\bownership\s*\.\s*positions\s*=(?!=)"),
    "accounting_replace": re.compile(r"\.\s*accounting\s*=(?!=)"),
    "runtime_replace": re.compile(r"\.\s*runtime\s*=(?!=)"),
    "stocks_replace": re.compile(r"\bconfig\s*\.\s*stocks\s*="),
    "jobs_replace": re.compile(r"\.\s*jobs\s*=(?!=)"),
    **{
        f"stocks_{operation}": re.compile(
            rf"\bconfig\s*\.\s*stocks\s*\.\s*{operation}\s*\("
        )
        for operation in ("retain", "truncate", "drain", "remove", "clear", "swap_remove")
    },
    **{
        f"jobs_{operation}": re.compile(rf"\.\s*jobs\s*\.\s*{operation}\s*\(")
        for operation in ("retain", "truncate", "drain", "remove", "clear", "swap_remove")
    },
    "jobs_index_replace": re.compile(r"\bjobs\s*\[[^]]+\]\s*="),
    "workspace_job_upsert": re.compile(r"\bupsert_workspace_job\s*\("),
    "workspace_job_cas": re.compile(
        r"\breplace_workspace_job_if_revision_matches\s*\("
    ),
    "workspace_map_insert": re.compile(r"\.\s*workspaces\s*\.\s*insert\s*\("),
    "workspace_map_entry": re.compile(r"\.\s*workspaces\s*\.\s*entry\s*\("),
    **{
        f"{owner}_mem_{operation}": re.compile(
            rf"\b(?:std\s*::\s*)?mem\s*::\s*{operation}\s*\(\s*&\s*mut\s+"
            rf"[^,)]*{receiver}"
        )
        for owner, receiver in (
            ("positions", r"\bownership\s*\.\s*positions\b"),
            ("stocks", r"\bconfig\s*\.\s*stocks\b"),
            ("jobs", r"\.\s*jobs\b"),
            ("accounting", r"\.\s*accounting\b"),
            ("runtime", r"\.\s*runtime\b"),
        )
        for operation in ("take", "replace")
    },
    **{
        f"{owner}_{field}_zero": re.compile(
            rf"\b[A-Za-z_]\w*(?:\s*\.\s*[A-Za-z_]\w*|\s*\[[^]]+\])*"
            rf"\s*\.\s*{owner}\s*\.\s*strategy_{field}\s*=\s*"
            rf"(?:Some\s*\(\s*0\s*\)|None|Default\s*::\s*default\s*\(\s*\))"
        )
        for owner in ("accounting", "runtime")
        for field in ("qty", "cost_amount", "market_value", "unrealized_pnl")
    },
}

def _sensitive_zeroing_helper_names(source: str) -> set[str]:
    helpers: set[str] = set()
    function = re.compile(
        r"\bfn\s+([A-Za-z_]\w*)\s*\([^;{]*\)\s*(?:->[^\{]+)?\{"
    )
    for match in function.finditer(source):
        opening = source.find("{", match.start(), match.end())
        try:
            closing = _rust_matching_brace(source, opening)
        except AssertionError:
            continue
        body = re.sub(r"\s+", " ", source[opening + 1 : closing])
        erasure = re.compile(
            r"\b[A-Za-z_]\w*\s*\.\s*(?:(?:accounting|runtime)\s*\.\s*)?"
            r"strategy_(?:qty|cost_amount|market_value|unrealized_pnl)\s*=\s*"
            r"(?:Some\s*\(\s*0\s*\)|None|Default\s*::\s*default\s*\(\s*\))"
            r"|\.\s*(?:accounting|runtime)\s*=\s*"
            r"(?:None|Default\s*::\s*default\s*\(\s*\))"
            r"|(?:std\s*::\s*)?mem\s*::\s*(?:take|replace)\s*\(\s*&\s*mut\s+"
            r"[^,)]*\.\s*(?:accounting|runtime)\b"
        )
        if erasure.search(body):
            helpers.add(match.group(1))
    return helpers

def _directly_targets_durable_ownership(value: str) -> bool:
    for argument in _split_top_level_arguments(value):
        diagnostic_only = re.search(r"\.\s*diagnostic\b", argument) and not re.search(
            r"\.\s*(?:accounting|runtime)\b", argument
        )
        if diagnostic_only:
            continue
        if re.search(
            r"&\s*mut\s+[^,)]*\bownership\s*\.\s*positions\b",
            argument,
        ) or re.search(
            r"&\s*mut\s+[^,)]*\.\s*(?:accounting|runtime)\b",
            argument,
        ):
            return True
    return False

def _rust_function_body_spans(source: str) -> list[tuple[int, int]]:
    """Parse Rust function bodies once for scoped alias lookup."""
    spans: list[tuple[int, int]] = []
    function = re.compile(
        r"\bfn\s+[A-Za-z_]\w*\s*\([^;{]*\)\s*(?:->[^\{]+)?\{"
    )
    for match in function.finditer(source):
        opening = source.find("{", match.start(), match.end())
        if opening < 0:
            continue
        try:
            spans.append((opening + 1, _rust_matching_brace(source, opening)))
        except AssertionError:
            continue
    return spans

def _rust_function_body_start(
    function_spans: list[tuple[int, int]], offset: int
) -> int:
    containing = [start for start, end in function_spans if start <= offset <= end]
    if containing:
        return max(containing)
    return 0

def _durable_ownership_aliases_before_call(
    source: str, offset: int, function_spans: list[tuple[int, int]]
) -> set[str]:
    """Follow one local `let` binding within the call's Rust function."""
    body = source[_rust_function_body_start(function_spans, offset) : offset]
    aliases: dict[str, bool] = {}
    binding = re.compile(
        r"\blet\s+(?:mut\s+)?(?P<name>[A-Za-z_]\w*)"
        r"(?:\s*:[^=;]+)?\s*=\s*(?P<value>[^;]+);"
    )
    for found in binding.finditer(body):
        aliases[found.group("name")] = _directly_targets_durable_ownership(
            found.group("value")
        )
    return {name for name, durable in aliases.items() if durable}

def _arguments_target_durable_ownership(
    arguments: str, aliases: set[str] | None = None
) -> bool:
    if _directly_targets_durable_ownership(arguments):
        return True
    return any(
        re.search(rf"(?<![A-Za-z0-9_]){re.escape(alias)}(?![A-Za-z0-9_])", arguments)
        for alias in aliases or ()
    )

def _scan_sensitive_zeroing_helper_calls(
    relative: str, source: str
) -> list[tuple[str, str]]:
    production = _without_excluded_test_regions(relative, source)
    matches: list[tuple[str, str]] = []
    helpers = _sensitive_zeroing_helper_names(production)
    function_spans = _rust_function_body_spans(production) if helpers else []
    for helper in helpers:
        call = re.compile(rf"\b{re.escape(helper)}\s*\(([^;{{}}]*)\)")
        for found in call.finditer(production):
            aliases = _durable_ownership_aliases_before_call(
                production, found.start(), function_spans
            )
            if _arguments_target_durable_ownership(found.group(1), aliases):
                matches.append((relative, "durable_zero_helper_call"))
    return matches

def _rust_crate_and_module(relative: str) -> tuple[str, tuple[str, ...]]:
    path = Path(relative)
    parts = path.parts
    if "src" in parts:
        src_index = len(parts) - 1 - tuple(reversed(parts)).index("src")
        crate = Path(*parts[:src_index]).as_posix()
        module_parts = list(parts[src_index + 1 : -1])
    else:
        crate = path.parent.as_posix()
        module_parts = []
    if path.name not in {"mod.rs", "lib.rs", "main.rs"}:
        module_parts.append(path.stem)
    return crate, tuple(module_parts)

def _resolve_rust_module_path(
    caller: tuple[str, ...], path_tokens: list[str]
) -> tuple[str, ...] | None:
    if not path_tokens:
        return None
    if path_tokens[0] == "crate":
        return tuple(path_tokens[1:])
    if path_tokens[0] == "self":
        return caller + tuple(path_tokens[1:])
    if path_tokens[0] == "super":
        super_count = 0
        while super_count < len(path_tokens) and path_tokens[super_count] == "super":
            super_count += 1
        if super_count > len(caller):
            return None
        return caller[: len(caller) - super_count] + tuple(path_tokens[super_count:])
    return caller[:-1] + tuple(path_tokens)

def _scan_cross_module_sensitive_zeroing_helper_calls(
    sources: dict[str, str]
) -> list[tuple[str, str]]:
    definitions: set[tuple[str, tuple[str, ...], str, str]] = set()
    for relative, source in sources.items():
        if not relative.endswith(".rs"):
            continue
        production = _without_excluded_test_regions(relative, source)
        crate, module = _rust_crate_and_module(relative)
        for helper in _sensitive_zeroing_helper_names(production):
            definitions.add((crate, module, helper, relative))

    matches: list[tuple[str, str]] = []
    for relative, source in sources.items():
        if not relative.endswith(".rs"):
            continue
        production = _without_excluded_test_regions(relative, source)
        function_spans = _rust_function_body_spans(production)
        caller_crate, caller_module = _rust_crate_and_module(relative)
        qualified = re.compile(
            r"(?<![A-Za-z0-9_])"
            r"(?P<path>(?:[A-Za-z_]\w*\s*::\s*)+)"
            r"(?P<helper>[A-Za-z_]\w*)\s*\((?P<arguments>[^;{}]*)\)"
        )
        for found in qualified.finditer(production):
            path_tokens = re.findall(r"[A-Za-z_]\w*", found.group("path"))
            resolved = _resolve_rust_module_path(caller_module, path_tokens)
            aliases = _durable_ownership_aliases_before_call(
                production, found.start(), function_spans
            )
            if resolved is None or not _arguments_target_durable_ownership(
                found.group("arguments"), aliases
            ):
                continue
            if any(
                crate == caller_crate
                and module == resolved
                and helper == found.group("helper")
                and definition_relative != relative
                for crate, module, helper, definition_relative in definitions
            ):
                matches.append((relative, "durable_zero_helper_call"))

        imported_helpers: dict[str, tuple[str, ...]] = {}
        imported = re.compile(
            r"\buse\s+(?P<path>(?:[A-Za-z_]\w*\s*::\s*)+)"
            r"(?P<helper>[A-Za-z_]\w*)"
            r"(?:\s+as\s+(?P<alias>[A-Za-z_]\w*))?\s*;"
        )
        for found in imported.finditer(production):
            path_tokens = re.findall(r"[A-Za-z_]\w*", found.group("path"))
            resolved = _resolve_rust_module_path(caller_module, path_tokens)
            if resolved is not None and any(
                crate == caller_crate
                and module == resolved
                and helper == found.group("helper")
                and definition_relative != relative
                for crate, module, helper, definition_relative in definitions
            ):
                imported_helpers[found.group("alias") or found.group("helper")] = resolved
        for local_name in imported_helpers:
            unqualified = re.compile(
                rf"(?<![:A-Za-z0-9_]){re.escape(local_name)}\s*\(([^;{{}}]*)\)"
            )
            for found in unqualified.finditer(production):
                aliases = _durable_ownership_aliases_before_call(
                    production, found.start(), function_spans
                )
                if _arguments_target_durable_ownership(found.group(1), aliases):
                    matches.append((relative, "durable_zero_helper_call"))
    return matches

CONFIG_INFERRED_REFERENCE_PATTERNS = {
    "config_inferred_symbol": re.compile(r"\bPROVENANCE_CONFIG_INFERRED\b"),
    "config_inferred_literal": re.compile(r'"config_inferred"'),
}
CONFIG_INFERRED_PRODUCER_PATTERNS = {
    "config_inferred_producer": re.compile(
        r"\bprovenance_source\s*(?:=|:)\s*"
        r'(?:PROVENANCE_CONFIG_INFERRED\b|"config_inferred")'
    ),
}

def test_watch_bot_execution_scope_writes_use_the_common_validator():
    assignments = Counter(_repo_executable_matches(SCOPE_WRITE_PATTERNS))
    assert assignments == Counter()

def test_watch_bot_position_scope_axis_has_one_production_writer():
    writes = Counter(
        _repo_executable_matches(OWNERSHIP_SCOPE_DIAGNOSTIC_WRITE_PATTERNS)
    )
    assert writes == Counter()

def test_watch_bot_durable_ownership_erasure_and_orphaning_writes_are_allowlisted():
    writes = Counter(_repo_executable_matches(OWNERSHIP_ERASURE_PATTERNS))
    assert writes == Counter({("apps/open-trading-api/backtester/lean_backend/service.py", "jobs_replace"): 1})

def test_watch_bot_architecture_scanner_detects_synthetic_multiline_bypasses():
    cases: dict[str, str] = {}
    for operation in ("insert", "remove", "clear", "retain", "drain", "swap_remove"):
        cases[f"positions_{operation}"] = (
            f"job.ownership.positions.{operation}(synthetic_argument);"
        )
    cases.update({
        "ownership_replace": "job.ownership = Default::default();",
        "positions_replace": "job.ownership.positions = Default::default();",
        "accounting_replace": "position.accounting = Default::default();",
        "runtime_replace": "position.runtime = Default::default();",
        "stocks_replace": "job.config.stocks = vec![];",
        "jobs_replace": "workspace.jobs = vec![];",
        "jobs_index_replace": "workspace.jobs[index] = updated;",
        "workspace_job_upsert": "upsert_workspace_job(workspace, updated);",
        "workspace_job_cas": (
            "replace_workspace_job_if_revision_matches(workspace, revision, updated);"
        ),
        "workspace_map_insert": "state.workspaces.insert(key, workspace);",
        "workspace_map_entry": "state.workspaces.entry(key).or_default();",
    })
    for operation in ("retain", "truncate", "drain", "remove", "clear", "swap_remove"):
        cases[f"stocks_{operation}"] = f"job.config.stocks.{operation}(synthetic_argument);"
        cases[f"jobs_{operation}"] = f"workspace.jobs.{operation}(synthetic_argument);"
    for owner, receiver in (
        ("positions", "job.ownership.positions"),
        ("stocks", "job.config.stocks"),
        ("jobs", "workspace.jobs"),
        ("accounting", "job.ownership.positions[\"005930\"].accounting"),
        ("runtime", "job.ownership.positions[\"005930\"].runtime"),
    ):
        cases[f"{owner}_mem_take"] = f"std::mem::take(&mut {receiver});"
        cases[f"{owner}_mem_replace"] = (
            f"std::mem::replace(&mut {receiver}, Default::default());"
        )
    for owner in ("accounting", "runtime"):
        for field in ("qty", "cost_amount", "market_value", "unrealized_pnl"):
            cases[f"{owner}_{field}_zero"] = (
                f"job.ownership.positions[code].{owner}.strategy_{field} = "
                f"{'None' if field == 'qty' else 'Default::default()'};"
            )

    assert set(cases) == set(OWNERSHIP_ERASURE_PATTERNS)
    for kind, source in cases.items():
        writes = Counter(
            _scan_executable_text(
                "synthetic/product.rs", source, OWNERSHIP_ERASURE_PATTERNS
            )
        )
        assert writes[("synthetic/product.rs", kind)] >= 1, kind

    scope = Counter(
        _scan_executable_text(
            "synthetic/product.rs",
            'job.config.execution_profile = "live".to_string();',
            SCOPE_WRITE_PATTERNS,
        )
    )
    assert scope[("synthetic/product.rs", "execution_profile_write")] == 1

    for kind, pattern in OWNERSHIP_SCOPE_DIAGNOSTIC_WRITE_PATTERNS.items():
        field = kind.removeprefix("scope_").removesuffix("_write")
        alias = Counter(
            _scan_executable_text(
                "synthetic/product.rs",
                f"let target = &mut position.diagnostic; target.scope_{field} = value;",
                OWNERSHIP_SCOPE_DIAGNOSTIC_WRITE_PATTERNS,
            )
        )
        assert alias[("synthetic/product.rs", kind)] == 1

    equality_only = """
job.ownership == expected_ownership;
job.ownership.positions == expected_positions;
position.accounting == expected_accounting;
position.runtime == expected_runtime;
position.diagnostic.scope_status == expected_scope;
"""
    assert _scan_executable_text(
        "synthetic/product.rs", equality_only, OWNERSHIP_ERASURE_PATTERNS
    ) == []
    assert _scan_executable_text(
        "synthetic/product.rs",
        equality_only,
        OWNERSHIP_SCOPE_DIAGNOSTIC_WRITE_PATTERNS,
    ) == []

def test_watch_bot_architecture_scanner_detects_durable_helper_zeroing_only():
    source = """
fn reset_accounting_fields(reason: &str, row: &mut WatchBotStockRuntime) {
    row.strategy_qty = Some(0);
    row.strategy_cost_amount = Default::default();
}
fn product(job: &mut WatchBotPersistedJob, row: &mut WatchBotStockRuntime) {
    reset_accounting_fields("derived", row);
    reset_accounting_fields(
        "durable",
        &mut job.ownership.positions["005930"].accounting,
    );
}
"""
    matches = _scan_executable_text(
        "synthetic/product.rs", source, OWNERSHIP_ERASURE_PATTERNS
    )
    assert matches.count(("synthetic/product.rs", "durable_zero_helper_call")) == 1

def test_watch_bot_architecture_scanner_connects_cross_module_zeroing_helpers():
    sources = {
        "synthetic/helper.rs": """
pub(super) fn reset_runtime(row: &mut WatchBotStockRuntime) {
    row.strategy_qty = None;
}
""",
        "synthetic/product.rs": """
fn mutate(job: &mut WatchBotPersistedJob) {
    super::helper::reset_runtime(
        &mut job.ownership.positions["005930"].runtime,
    );
}
""",
    }
    assert _scan_cross_module_sensitive_zeroing_helper_calls(sources) == [
        ("synthetic/product.rs", "durable_zero_helper_call")
    ]

def test_watch_bot_architecture_scanner_follows_one_local_durable_alias():
    sources = {
        "synthetic/helper.rs": """
pub(super) fn reset_runtime(row: &mut WatchBotStockRuntime) {
    row.strategy_qty = None;
}
""",
        "synthetic/product.rs": """
fn mutate(job: &mut WatchBotPersistedJob) {
    let runtime = &mut job.ownership.positions["005930"].runtime;
    super::helper::reset_runtime(runtime);
}
""",
    }
    assert _scan_cross_module_sensitive_zeroing_helper_calls(sources) == [
        ("synthetic/product.rs", "durable_zero_helper_call")
    ]

def test_watch_bot_architecture_scanner_excludes_diagnostic_only_alias():
    sources = {
        "synthetic/helper.rs": """
pub(super) fn reset_runtime(row: &mut WatchBotStockRuntime) {
    row.strategy_qty = None;
}
""",
        "synthetic/product.rs": """
fn diagnose(job: &mut WatchBotPersistedJob) {
    let diagnostic = &mut job.ownership.positions["005930"].diagnostic;
    super::helper::reset_runtime(diagnostic);
}
""",
    }
    assert _scan_cross_module_sensitive_zeroing_helper_calls(sources) == []

def test_watch_bot_architecture_scanner_does_not_treat_diagnostic_get_mut_as_erasure():
    source = """
if let Some(position) = job.ownership.positions.get_mut(code) {
    position.diagnostic.kind = "scope_unknown".to_string();
    position.diagnostic.revision += 1;
}
"""
    assert _scan_executable_text(
        "synthetic/product.rs", source, OWNERSHIP_ERASURE_PATTERNS
    ) == []

def test_watch_bot_architecture_scanner_excludes_only_the_inline_test_module():
    source = """
mod outer {
    fn before(mut first: Job) { first.config.execution_profile = "live".into(); }
    #[cfg(test)]
    mod tests {
        fn fixture(mut ignored: Job) {
            let literal = "a brace } inside a string";
            ignored.config.execution_profile = "paper".into();
        }
    }
    fn after(mut second: Job) { second.config.execution_profile = "live".into(); }
}
"""
    matches = _scan_executable_text(
        "apps/open-trading-api/core-engine-rust/src/watch_bot/ownership.rs",
        source,
        SCOPE_WRITE_PATTERNS,
    )
    assert matches == [
        (
            "apps/open-trading-api/core-engine-rust/src/watch_bot/ownership.rs",
            "execution_profile_write",
        ),
        (
            "apps/open-trading-api/core-engine-rust/src/watch_bot/ownership.rs",
            "execution_profile_write",
        ),
    ]

def test_watch_bot_architecture_scanner_ignores_literal_brace_before_cfg_body():
    source = r'''
#[cfg(test)]
const HIDE: &str = "{";
#[cfg(test)]
mod tests {
    fn fixture(mut ignored: Job) {
        ignored.config.execution_profile = "paper".into();
    }
}
fn product(mut kept: Job) {
    kept.config.execution_profile = "live".into();
}
'''
    matches = _scan_executable_text(
        "synthetic/product.rs", source, SCOPE_WRITE_PATTERNS
    )
    assert matches == [("synthetic/product.rs", "execution_profile_write")]

def test_watch_bot_architecture_scanner_understands_cfg_test_item_variants():
    source = """
#[ cfg ( all(unix, test) ) ]
fn test_only_function(mut ignored: Job) {
    ignored.config.execution_profile = "paper".into();
}
#[cfg(any(test, feature = "fixture-tools"))]
fn feature_product(mut retained: Job) {
    retained.config.execution_profile = "live".into();
}
#[cfg(any(all(test, unix), all(test, windows)))]
const TEST_ONLY_VALUE: Profile = {
    let mut ignored = Profile::default();
    ignored.config.execution_profile = "paper".into();
    ignored
};
"""
    matches = _scan_executable_text(
        "synthetic/product.rs", source, SCOPE_WRITE_PATTERNS
    )
    assert matches == [("synthetic/product.rs", "execution_profile_write")]

def test_watch_bot_architecture_scanner_excludes_external_test_modules_only():
    sources = {
        "synthetic/lib.rs": """
#[cfg(test)]
mod test_support;
mod product;
""",
        "synthetic/test_support.rs": "ignored.config.execution_profile = value;",
        "synthetic/product.rs": "kept.config.execution_profile = value;",
    }
    excluded = _external_test_only_rust_files(sources)
    assert excluded == {"synthetic/test_support.rs"}
    retained = [
        relative
        for relative in sources
        if relative.endswith(".rs") and relative not in excluded
    ]
    matches = [
        match
        for relative in retained
        for match in _scan_executable_text(
            relative, sources[relative], SCOPE_WRITE_PATTERNS
        )
    ]
    assert matches == [("synthetic/product.rs", "execution_profile_write")]

def test_watch_bot_architecture_scanner_uses_root_relative_exclusions():
    assert _path_is_arch_scan_excluded(".worktrees")
    assert not _path_is_arch_scan_excluded("apps/new-product/data")
    assert not _path_is_arch_scan_excluded("services/vendor")

def test_watch_bot_config_inferred_is_anchored_but_has_no_producer():
    references = Counter(
        _repo_executable_matches(CONFIG_INFERRED_REFERENCE_PATTERNS)
    )
    assert references == Counter()
    assert _repo_executable_matches(CONFIG_INFERRED_PRODUCER_PATTERNS) == []

    synthetic = """
position.provenance_source = PROVENANCE_CONFIG_INFERRED.to_string();
let position = WatchBotOwnedPosition {
    provenance_source: "config_inferred".to_string(),
    ..Default::default()
};
"""
    assert len(
        _scan_executable_text(
            "synthetic/product.rs",
            synthetic,
            CONFIG_INFERRED_PRODUCER_PATTERNS,
        )
    ) == 2

def test_watch_bot_runtime_is_unregistered_but_module_and_doc_contracts_remain():
    rust_main = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "core-engine-rust"
        / "src"
        / "main.rs"
    ).read_text(encoding="utf-8")
    board_shell = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "strategy_builder"
        / "frontend"
        / "src"
        / "components"
        / "board"
        / "BoardShell.tsx"
    ).read_text(encoding="utf-8")

    assert 'route("/api/auto-trading/dashboard"' not in rust_main
    assert '"/api/auto-trading/jobs"' not in rust_main
    assert '"/api/auto-trading/kill-switch"' not in rust_main
    assert '"/api/auto-trading/settings"' not in rust_main
    # 핸들러 계층이 main.rs에서 watch_bot_api.rs/watch_bot/api.rs로 리팩토링되어
    # workspace_kind 처리는 watch-bot 모듈 묶음에서 확인한다.
    # 주문내역 조회는 AccountBroker 통일 때 broker_kis.go로 이동 — History가
    # 체결구분 전체("00")로 KIS daily-ccld를 호출하는 계약을 확인한다.
    assert "MobileWorkspaceNav" not in board_shell
    assert "BOARD_MENU_GROUPS" not in board_shell

    # 구 워치봇의 새 서킷 트립 브라우저 알림과 항상 보이는 작업별 headroom을
    # 신 ds 표현 경로로 옮긴다. 대시보드 외 추가 API 호출은 만들지 않는다.
    # 종목 상세는 계좌 타일을 복제하지 않고 종목 스코프 히어로와 3개 상태 그룹을 쓴다.
    # 잡 상세는 5개 딥링크 탭과 폴링 중 편집값 보호 배너를 함께 보존한다.
    # S1-5: 작성·검토·상태 화면은 첫 entry_trigger만 축약하지 않고, 사용자가
    # 고른 세션과 실제 시세/체결 소스를 그대로 보여 주고 실행 가능성을 닫는다.

def test_watch_bot_scope_scanner_does_not_classify_equality_as_assignment():
    source = 'if job.config.execution_provider == "ls" && job.config.execution_profile == "prod" { return; }'
    assert _scan_executable_text("synthetic/compare.rs", source, SCOPE_WRITE_PATTERNS) == []

def test_watch_bot_historical_document_contracts_remain():
    watch_bot_doc = (
        ROOT
        / "docs"
        / "open-trading-api"
        / "auto-trading-watch-bot-behavior.md"
    ).read_text(encoding="utf-8")
    assert "data/core-engine/auto-trading/watch-jobs-dry-run" in watch_bot_doc
    assert "data/core-engine/auto-trading/watch-jobs-live-order" in watch_bot_doc
    assert "`/trading/watch-bot`" in watch_bot_doc
    assert "`/watch-live/watch-bot`" in watch_bot_doc
    assert "종목 한도금액" in watch_bot_doc
    assert "종목 한도 비중" in watch_bot_doc
    assert "paper_starting_cash" in watch_bot_doc
    assert "수수료" in watch_bot_doc
    assert "거래세" in watch_bot_doc
    assert "슬리피지" in watch_bot_doc
    assert "플로팅 버튼" in watch_bot_doc
    assert "실시간 시그널 프리뷰" in watch_bot_doc
    assert "drawdown" in watch_bot_doc
    assert "last_checkpoint_phase" in watch_bot_doc
    assert "bootstrap_recovery" in watch_bot_doc
    assert "일봉" in watch_bot_doc
    assert "현재 거래일의 최근 완료 분봉" in watch_bot_doc
    assert "H0STCNI0/H0GSCNI0" in watch_bot_doc
    assert "SC1/AS1" in watch_bot_doc
    assert "OPEN+CLOSED" in watch_bot_doc
    assert "실제 체결" in watch_bot_doc
    assert "자산곡선" in watch_bot_doc
    assert "실현손익" in watch_bot_doc
    assert "시장·VI 안전 게이트" in watch_bot_doc
    assert "fail-closed" in watch_bot_doc
