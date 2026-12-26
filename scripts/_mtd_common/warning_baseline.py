#!/usr/bin/env python3
"""Compare lint diagnostics with the tracked Phase 1 warning baseline.

The linters remain authoritative: this helper only counts their machine-readable
diagnostics. A new code or a per-code increase fails; a decrease passes so later
cleanup does not require weakening the baseline. Replacing lint logic here was
rejected because ``cargo clippy`` and TradingAgents' configured Ruff F/B rules
already define the repository contracts.

Cargo's exact allowlist (the manifest's dead_code_allowlist key) admits
dead_code and unused_imports by rule, file and symbol. Each entry excludes one
occurrence after cross-target deduplication. Grouped diagnostics must match the
whole symbol list.

``--tool ruff-upi`` (STOP5 ⑤) freezes the Ruff ``--select UP,I`` violations of
one package as an exact set instead of per-code counts: each violation is keyed
by ``relative file | rule code | hash of the offending source lines`` so line
number shifts do not create or hide violations. Only violations missing from
the baseline fail; baseline entries that no longer occur are reported as stale
(cleanup advice, never a failure). ``--write-baseline`` regenerates one
package's entry in place and leaves every other manifest entry untouched.
"""

from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
from typing import Any

from .utils import git_env as _git_env


ALLOWLIST_FIELDS = frozenset(
    {"file", "symbol", "code", "owner", "purpose", "release_condition"}
)
WILDCARD_CHARS = frozenset("*?[")
RUST_EXACT_ALLOWLIST_CODES = ("dead_code", "unused_imports")
RUFF_UPI_TOOL = "ruff-upi"
RUFF_UPI_SELECT = ("UP", "I")
RUFF_UPI_KEY_SEPARATOR = "|"
CONTEXT_HASH_LENGTH = 16


def _read_manifest(path: Path) -> dict[str, Any]:
    payload = json.loads(path.read_text(encoding="utf-8"))
    if payload.get("schema_version") != 1:
        raise ValueError("warning baseline schema_version must be 1")
    if not isinstance(payload.get("baselines"), list):
        raise ValueError("warning baseline baselines must be a list")
    return payload


def _select_baseline(
    payload: dict[str, Any], tool: str, package: str | None = None
) -> dict[str, Any]:
    label = tool if package is None else f"{tool} [{package}]"
    matches = [
        entry
        for entry in payload["baselines"]
        if isinstance(entry, dict)
        and entry.get("tool") == tool
        and (package is None or entry.get("package") == package)
    ]
    if len(matches) != 1:
        raise ValueError(f"expected exactly one baseline for {label}, found {len(matches)}")
    entry = matches[0]
    if not isinstance(entry.get("package"), str) or not entry["package"]:
        raise ValueError(f"missing package for {label}")
    return entry


def _load_manifest(path: Path, tool: str) -> dict[str, Any]:
    entry = _select_baseline(_read_manifest(path), tool)
    counts = entry.get("warning_counts")
    if not isinstance(counts, dict) or any(
        not isinstance(code, str)
        or not isinstance(count, int)
        or isinstance(count, bool)
        or count < 0
        for code, count in counts.items()
    ):
        raise ValueError(f"invalid warning_counts for {tool}")
    return entry


def _load_ruff_upi_baseline(path: Path, package: str) -> dict[str, Any]:
    entry = _select_baseline(_read_manifest(path), RUFF_UPI_TOOL, package)
    label = f"{RUFF_UPI_TOOL} [{package}]"
    if list(entry.get("select") or []) != list(RUFF_UPI_SELECT):
        raise ValueError(f"{label} select must be {list(RUFF_UPI_SELECT)}")
    violations = entry.get("violations")
    if not isinstance(violations, dict) or any(
        not isinstance(key, str)
        or key.count(RUFF_UPI_KEY_SEPARATOR) != 2
        or not isinstance(count, int)
        or isinstance(count, bool)
        or count < 1
        for key, count in violations.items()
    ):
        raise ValueError(f"invalid violations for {label}")
    if entry.get("violation_count") != sum(violations.values()):
        raise ValueError(f"violation_count does not match violations for {label}")
    return entry


def _ruff_upi_context(
    source_file: Path,
    start_row: int,
    end_row: int,
    end_column: int | None,
    cell: Any,
    message: str,
) -> str:
    """Return the offending source lines (row numbers excluded) for hashing."""
    if cell is not None:
        # Notebook cells have no stable line mapping; fall back to the message.
        return f"cell:{cell}\n{message}"
    # Ruff's end location is exclusive: column 1 of a later row means the range
    # ends with the previous line (typical for I001 import blocks).
    if end_row > start_row and end_column == 1:
        end_row -= 1
    lines = source_file.read_text(encoding="utf-8", errors="replace").splitlines()
    if start_row < 1 or end_row < start_row or end_row > len(lines):
        raise ValueError(
            f"Ruff diagnostic rows {start_row}-{end_row} outside {source_file}"
        )
    return "\n".join(line.rstrip() for line in lines[start_row - 1 : end_row])


def _ruff_upi_keys(
    path: Path, source_root: Path
) -> tuple[Counter[str], dict[str, list[str]]]:
    """Map Ruff JSON diagnostics to ``file|code|context-hash`` keys.

    Returns the per-key count and, for reporting, the current ``file:row``
    locations behind every key.
    """
    diagnostics = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(diagnostics, list):
        raise ValueError("Ruff JSON output must be a list")
    root = source_root.resolve()
    counts: Counter[str] = Counter()
    locations: dict[str, list[str]] = {}
    for diagnostic in diagnostics:
        if not isinstance(diagnostic, dict):
            raise ValueError("Ruff diagnostic must be an object")
        code = diagnostic.get("code")
        if not isinstance(code, str) or not code:
            raise ValueError("Ruff diagnostic is missing a warning code")
        filename = diagnostic.get("filename")
        if not isinstance(filename, str) or not filename:
            raise ValueError(f"Ruff diagnostic {code} is missing its filename")
        try:
            relative = Path(filename).resolve().relative_to(root).as_posix()
        except ValueError as exc:
            raise ValueError(
                f"Ruff diagnostic {code} is outside {source_root}: {filename}"
            ) from exc
        if RUFF_UPI_KEY_SEPARATOR in relative:
            raise ValueError(f"unsupported character in path: {relative}")
        location = diagnostic.get("location") or {}
        end_location = diagnostic.get("end_location") or {}
        start_row = location.get("row")
        if not isinstance(start_row, int) or isinstance(start_row, bool):
            raise ValueError(f"Ruff diagnostic {code} in {relative} has no row")
        end_row = end_location.get("row", start_row)
        if not isinstance(end_row, int) or isinstance(end_row, bool):
            end_row = start_row
        end_column = end_location.get("column")
        message = diagnostic.get("message")
        if not isinstance(message, str):
            message = ""
        context = _ruff_upi_context(
            root / relative,
            start_row,
            end_row,
            end_column if isinstance(end_column, int) else None,
            diagnostic.get("cell"),
            message,
        )
        digest = hashlib.sha256(context.encode("utf-8")).hexdigest()[
            :CONTEXT_HASH_LENGTH
        ]
        key = RUFF_UPI_KEY_SEPARATOR.join((relative, code, digest))
        counts[key] += 1
        locations.setdefault(key, []).append(f"{relative}:{start_row} {code} {message}")
    return counts, locations


def _key_code(key: str) -> str:
    return key.split(RUFF_UPI_KEY_SEPARATOR, 2)[1]


def _ruff_version() -> str:
    result = subprocess.run(
        [sys.executable, "-m", "ruff", "--version"],
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0 or not result.stdout.strip():
        raise ValueError("cannot determine ruff version; pass --tool-version")
    return result.stdout.strip()


def _git_head(source_root: Path) -> str:
    result = subprocess.run(
        ["git", "-C", str(source_root), "rev-parse", "HEAD"],
        text=True,
        capture_output=True,
        check=False,
        env=_git_env(),
    )
    if result.returncode != 0 or not result.stdout.strip():
        raise ValueError("cannot determine git HEAD; pass --captured-at-head")
    return result.stdout.strip()


def _write_ruff_upi_baseline(
    manifest_path: Path,
    package: str,
    counts: Counter[str],
    version: str,
    captured_at_head: str,
) -> dict[str, Any]:
    payload = _read_manifest(manifest_path)
    entry = {
        "tool": RUFF_UPI_TOOL,
        "version": version,
        "package": package,
        "select": list(RUFF_UPI_SELECT),
        "captured_at_head": captured_at_head,
        "violation_count": sum(counts.values()),
        "violations": {key: counts[key] for key in sorted(counts)},
    }
    baselines: list[dict[str, Any]] = payload["baselines"]
    existing = [
        index
        for index, candidate in enumerate(baselines)
        if isinstance(candidate, dict)
        and candidate.get("tool") == RUFF_UPI_TOOL
        and candidate.get("package") == package
    ]
    if len(existing) > 1:
        raise ValueError(f"duplicate {RUFF_UPI_TOOL} baseline for {package}")
    if existing:
        baselines[existing[0]] = entry
    else:
        baselines.append(entry)
    manifest_path.write_text(
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    return entry


def _run_ruff_upi(args: argparse.Namespace) -> int:
    source_root = args.source_root
    if source_root is None:
        source_root = args.manifest.resolve().parent.parent / args.package
    try:
        actual, locations = _ruff_upi_keys(args.input, source_root)
        if args.write_baseline:
            version = args.tool_version or _ruff_version()
            head = args.captured_at_head or _git_head(source_root)
            entry = _write_ruff_upi_baseline(
                args.manifest, args.package, actual, version, head
            )
            print(
                f"{RUFF_UPI_TOOL} [{args.package}]: baseline written, "
                f"violations={entry['violation_count']}, keys={len(entry['violations'])}, "
                f"version={version}, captured_at_head={head}"
            )
            return 0
        baseline = _load_ruff_upi_baseline(args.manifest, args.package)
    except (OSError, ValueError, json.JSONDecodeError) as exc:
        print(f"warning baseline input error: {exc}")
        return 2

    allowed = Counter(baseline["violations"])
    new = {
        key: count - allowed.get(key, 0)
        for key, count in sorted(actual.items())
        if count > allowed.get(key, 0)
    }
    stale = {
        key: allowed[key] - actual.get(key, 0)
        for key in sorted(allowed)
        if allowed[key] > actual.get(key, 0)
    }
    new_total = sum(new.values())
    stale_total = sum(stale.values())
    actual_codes: Counter[str] = Counter()
    for key, count in actual.items():
        actual_codes[_key_code(key)] += count
    allowed_codes: Counter[str] = Counter()
    for key, count in allowed.items():
        allowed_codes[_key_code(key)] += count
    print(
        f"{RUFF_UPI_TOOL} [{baseline['package']}] select={','.join(RUFF_UPI_SELECT)}: "
        f"actual={sum(actual.values())}, allowed={sum(allowed.values())}, "
        f"new={new_total}, stale={stale_total}"
    )
    for code in sorted(set(actual_codes) | set(allowed_codes)):
        print(f"  {code}: {actual_codes.get(code, 0)}/{allowed_codes.get(code, 0)}")
    if stale:
        print(f"  stale baseline entries (정리 권고, 실패 아님): {stale_total}")
        for key in stale:
            print(f"    {key} (baseline {allowed[key]}, actual {actual.get(key, 0)})")
    if new:
        print(f"  신규 위반 {new_total} (baseline 에 없음):")
        for key, count in new.items():
            for where in locations[key][-count:]:
                print(f"    {where}")
        return 1
    print("  신규 위반 0")
    return 0


def _cargo_warnings(path: Path) -> list[dict[str, Any]]:
    warnings: list[dict[str, Any]] = []
    seen: set[tuple[Any, ...]] = set()
    text = path.read_text(encoding="utf-8")
    for line_number, raw_line in enumerate(text.splitlines(), start=1):
        if not raw_line.strip():
            continue
        try:
            message = json.loads(raw_line)
        except json.JSONDecodeError as exc:
            raise ValueError(f"invalid cargo JSON at line {line_number}: {exc}") from exc
        diagnostic = message.get("message", {})
        if message.get("reason") != "compiler-message" or diagnostic.get("level") != "warning":
            continue
        code = diagnostic.get("code") or {}
        warning_code = code.get("code") or "uncoded"
        primary_spans = [
            span for span in diagnostic.get("spans", []) if span.get("is_primary")
        ]
        identity = (
            warning_code,
            diagnostic.get("message"),
            tuple(
                (
                    span.get("file_name"),
                    span.get("line_start"),
                    span.get("line_end"),
                    span.get("column_start"),
                    span.get("column_end"),
                )
                for span in primary_spans
            ),
        )
        if identity in seen:
            continue
        seen.add(identity)
        warnings.append(diagnostic)
    return warnings


def _exact_rust_warning_key(diagnostic: dict[str, Any]) -> tuple[str, str, str | None]:
    code = (diagnostic.get("code") or {}).get("code")
    if code not in RUST_EXACT_ALLOWLIST_CODES:
        raise ValueError(f"exact Rust warning allowlist cannot match {code!r}")
    primary_files = {
        span.get("file_name")
        for span in diagnostic.get("spans", [])
        if span.get("is_primary") and isinstance(span.get("file_name"), str)
    }
    if len(primary_files) != 1:
        raise ValueError(
            f"{code} diagnostic must have exactly one primary file, "
            f"found {sorted(primary_files)}"
        )
    message = diagnostic.get("message")
    if not isinstance(message, str):
        raise ValueError(f"{code} diagnostic is missing its message")
    symbols = re.findall(r"`([^`]+)`", message)
    # Grouped Cargo warnings can have no quoted symbol; no allowlist entry
    # (whose symbol must be nonempty) can exclude them.
    return code, next(iter(primary_files)), ", ".join(symbols) if symbols else None


def _rust_warning_entries(entries: Any) -> Counter[tuple[str, str, str]]:
    if not isinstance(entries, list):
        raise ValueError("exact Rust warning allowlist entries must be a list")
    allowlist: Counter[tuple[str, str, str]] = Counter()
    for index, entry in enumerate(entries):
        if not isinstance(entry, dict) or set(entry) != ALLOWLIST_FIELDS:
            raise ValueError(
                f"exact Rust warning allowlist entry {index} must contain exactly "
                f"{sorted(ALLOWLIST_FIELDS)}"
            )
        if any(
            not isinstance(entry[field], str) or not entry[field] for field in entry
        ):
            raise ValueError(f"exact Rust warning allowlist entry {index} has an empty field")
        if entry["code"] not in RUST_EXACT_ALLOWLIST_CODES:
            raise ValueError(
                f"exact Rust warning allowlist entry {index} has invalid code {entry['code']!r}"
            )
        for field in ("file", "symbol"):
            if any(char in entry[field] for char in WILDCARD_CHARS):
                raise ValueError(
                    f"exact Rust warning allowlist entry {index} uses a wildcard in {field}"
                )
        key = entry["code"], entry["file"], entry["symbol"]
        allowlist[key] += 1
    return allowlist


def _load_exact_rust_warning_allowlist(
    path: Path,
) -> Counter[tuple[str, str, str]]:
    payload = json.loads(path.read_text(encoding="utf-8"))
    if payload.get("schema_version") != 1:
        raise ValueError("exact Rust warning allowlist schema_version must be 1")
    return _rust_warning_entries(payload.get("entries"))


def _dead_code_symbols(diagnostic: dict[str, Any]) -> list[str]:
    """Resolve unnamed grouped methods from rustc's exact primary highlights."""
    symbols = re.findall(r"`([^`]+)`", diagnostic["message"])
    if symbols:
        return symbols
    if diagnostic["message"] != "multiple methods are never used":
        return []
    for span in diagnostic.get("spans", []):
        if not span.get("is_primary"):
            continue
        lines = span.get("text", [])
        if len(lines) != 1:
            return []
        line = lines[0]
        start, end = line.get("highlight_start"), line.get("highlight_end")
        if not isinstance(start, int) or not isinstance(end, int):
            return []
        symbol = line.get("text", "")[start - 1 : end - 1]
        if not re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*", symbol):
            return []
        symbols.append(symbol)
    return symbols


def _cargo_counts(
    path: Path, allowlist_path: Path | None, exact_entries: Any = ()
) -> tuple[Counter[str], set[tuple[str, str, str]], set[tuple[str, str, str]]]:
    warnings = _cargo_warnings(path)
    allowlist = (
        _load_exact_rust_warning_allowlist(allowlist_path)
        if allowlist_path is not None
        else Counter()
    )
    remaining = allowlist.copy()
    exact = _rust_warning_entries(exact_entries)
    matched = set()
    counts: Counter[str] = Counter()
    for diagnostic in warnings:
        code = (diagnostic.get("code") or {}).get("code") or "uncoded"
        if code in RUST_EXACT_ALLOWLIST_CODES and (remaining or exact):
            key = _exact_rust_warning_key(diagnostic)
            if remaining[key] > 0:
                remaining[key] -= 1
                matched.add(key)
                continue
            symbols = _dead_code_symbols(diagnostic)
            needed = Counter((code, key[1], symbol) for symbol in symbols)
            if needed and all(exact[item] >= count for item, count in needed.items()):
                exact.subtract(needed)
                matched.update(needed)
                continue
        counts[code] += 1
    stale = {key for key, count in remaining.items() if count > 0}
    stale.update(key for key, count in exact.items() if count > 0)
    return counts, matched, stale


def _ruff_counts(path: Path) -> Counter[str]:
    diagnostics = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(diagnostics, list):
        raise ValueError("Ruff JSON output must be a list")
    counts: Counter[str] = Counter()
    for diagnostic in diagnostics:
        code = diagnostic.get("code")
        if not isinstance(code, str) or not code:
            raise ValueError("Ruff diagnostic is missing a warning code")
        counts[code] += 1
    return counts


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument(
        "--tool", choices=("cargo-clippy", "ruff", RUFF_UPI_TOOL), required=True
    )
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument(
        "--package",
        help=f"manifest package of the {RUFF_UPI_TOOL} entry (required for {RUFF_UPI_TOOL})",
    )
    parser.add_argument(
        "--source-root",
        type=Path,
        help=f"directory ruff ran in ({RUFF_UPI_TOOL}); default <repo>/<package>",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="compare with the baseline (default)")
    mode.add_argument(
        "--write-baseline",
        action="store_true",
        help=f"regenerate the {RUFF_UPI_TOOL} entry for --package from --input",
    )
    parser.add_argument("--tool-version", help="version string to record with --write-baseline")
    parser.add_argument(
        "--captured-at-head", help="commit to record with --write-baseline (default: git HEAD)"
    )
    args = parser.parse_args()

    if args.tool == RUFF_UPI_TOOL:
        if not args.package:
            parser.error(f"--package is required for --tool {RUFF_UPI_TOOL}")
        return _run_ruff_upi(args)
    if args.write_baseline or args.package or args.source_root:
        parser.error(
            f"--write-baseline/--package/--source-root apply only to --tool {RUFF_UPI_TOOL}"
        )

    try:
        baseline = _load_manifest(args.manifest, args.tool)
        if args.tool == "cargo-clippy":
            allowlist_name = baseline.get("dead_code_allowlist")
            if allowlist_name is not None and (
                not isinstance(allowlist_name, str) or not allowlist_name
            ):
                raise ValueError("invalid dead_code_allowlist path for cargo-clippy")
            allowlist_path = (
                args.manifest.parent / allowlist_name
                if allowlist_name is not None
                else None
            )
            actual, matched, stale = _cargo_counts(
                args.input, allowlist_path, baseline.get("dead_code_exact", [])
            )
        else:
            actual = _ruff_counts(args.input)
            matched = set()
            stale = set()
    except (OSError, ValueError, json.JSONDecodeError) as exc:
        print(f"warning baseline input error: {exc}")
        return 2

    allowed = Counter(baseline["warning_counts"])
    increased = {
        code: (count, allowed.get(code, 0))
        for code, count in sorted(actual.items())
        if count > allowed.get(code, 0)
    }
    print(
        f"{args.tool} [{baseline['package']}]: "
        f"actual={sum(actual.values())}, allowed={sum(allowed.values())}"
    )
    if args.tool == "cargo-clippy":
        for code in RUST_EXACT_ALLOWLIST_CODES:
            matches = sum(key[0] == code for key in matched)
            print(f"  {code} allowlist exact matches: {matches}")
    for code in sorted(set(actual) | set(allowed)):
        print(f"  {code}: {actual.get(code, 0)}/{allowed.get(code, 0)}")
    for code in RUST_EXACT_ALLOWLIST_CODES:
        entries = sorted(key for key in stale if key[0] == code)
        if entries:
            print(f"  stale {code} allowlist entries:")
            for _, file_name, symbol in entries:
                print(f"    {code} {file_name}::{symbol}")
    if increased:
        for code, (count, limit) in increased.items():
            print(f"  증가: {code} actual={count} allowed={limit}")
    if stale or increased:
        return 1
    print("  신규·증가 경고 0")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
