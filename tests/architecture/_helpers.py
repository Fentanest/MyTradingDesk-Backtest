"""Shared parsers and fixture helpers for WTS/BT architecture contracts (0-diff)."""

from __future__ import annotations

from functools import lru_cache
import json
import os
from pathlib import Path
import re
import subprocess
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]


# ---------------------------------------------------------------------------
# Generic path / module helpers
# ---------------------------------------------------------------------------

def read_text(path: Path | str) -> str:
    return Path(path).read_text(encoding="utf-8")


def load_json(path: Path | str) -> Any:
    return json.loads(Path(path).read_text(encoding="utf-8"))


def load_yaml(path: Path | str) -> Any:
    import yaml

    return yaml.safe_load(Path(path).read_text(encoding="utf-8"))


# ---------------------------------------------------------------------------
# Dockerfile / Rust include parser
# ---------------------------------------------------------------------------

RUST_INCLUDE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"\s*\)', re.S)
_RUST_CFG_TEST_MODULE = re.compile(
    r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+"
)


def rust_test_region_start(text: str) -> int:
    """Offset of the first `#[cfg(test)]` module; later code is test-only."""
    match = _RUST_CFG_TEST_MODULE.search(text)
    return match.start() if match else len(text)


def production_rust_includes(crate_root: Path) -> list[tuple[Path, str, Path]]:
    found: list[tuple[Path, str, Path]] = []
    for source in sorted((crate_root / "src").rglob("*.rs")):
        name = source.name
        if name == "tests.rs" or name.endswith("_tests.rs") or "tests" in source.parts[-2:-1]:
            continue
        text = source.read_text(encoding="utf-8")
        limit = rust_test_region_start(text)
        for match in RUST_INCLUDE.finditer(text):
            if match.start() >= limit:
                continue
            target = (source.parent / match.group(1)).resolve()
            try:
                target.relative_to(crate_root / "src")
                continue  # copied with `COPY core-engine-rust/src ./src`
            except ValueError:
                found.append((source, match.group(1), target))
    return found


def dockerfile_stage_copies(
    dockerfile: Path, builder_stage: int = 0
) -> set[tuple[str, str]]:
    lines = dockerfile.read_text(encoding="utf-8").splitlines()
    stages = [i for i, line in enumerate(lines) if line.startswith("FROM ")]
    start = stages[builder_stage]
    end = stages[builder_stage + 1] if builder_stage + 1 < len(stages) else len(lines)
    copies: set[tuple[str, str]] = set()
    for line in lines[start:end]:
        parts = line.split()
        if len(parts) >= 3 and parts[0] == "COPY" and not parts[1].startswith("--"):
            copies.add((parts[1], parts[-1]))
    return copies


def include_copy_container_path(builder_crate: Path, crate_root: Path, source: Path, literal: str) -> Path:
    container = builder_crate / source.parent.relative_to(crate_root) / literal
    return Path("/" + "/".join(p for p in container.as_posix().split("/") if p)).resolve()


# ---------------------------------------------------------------------------
# JS / CSS token parser
# ---------------------------------------------------------------------------

def is_test_source(path: Path) -> bool:
    name = path.name
    return ".test." in name or ".spec." in name


def frontend_source_files(src_root: Path, suffixes: set[str]) -> list[Path]:
    files = [
        path
        for path in sorted(src_root.rglob("*"))
        if path.is_file()
        and path.suffix in suffixes
        and not is_test_source(path)
    ]
    assert files, "frontend source files must not be empty"
    return files


def strip_css_comments(text: str) -> str:
    return re.sub(r"/\*.*?\*/", "", text, flags=re.S)


def strip_js_comments(text: str) -> str:
    """Remove // and /* */ comments while preserving string/template bodies."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch in "\"'`":
            quote = ch
            out.append(ch)
            i += 1
            while i < n:
                c = text[i]
                out.append(c)
                if c == "\\" and i + 1 < n:
                    out.append(text[i + 1])
                    i += 2
                    continue
                i += 1
                if c == quote:
                    break
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            i += 2
            while i < n and text[i] not in "\r\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            i += 2
            while i + 1 < n and not (text[i] == "*" and text[i + 1] == "/"):
                if text[i] == "\n":
                    out.append("\n")
                i += 1
            i += 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def clean_source(path: Path) -> str:
    text = read_text(path)
    if path.suffix == ".css":
        return strip_css_comments(text)
    return strip_js_comments(text)


def find_matching_brace(text: str, open_index: int) -> int:
    """Return index of the matching ``}`` for the brace at ``open_index``."""
    assert text[open_index] == "{"
    depth = 0
    i = open_index
    n = len(text)
    while i < n:
        ch = text[i]
        if ch in "\"'`":
            quote = ch
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == quote:
                    i += 1
                    break
                i += 1
            continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise AssertionError("unbalanced brace")


def css_definitions(text: str) -> set[str]:
    return set(re.findall(r"(--[A-Za-z0-9_-]+)\s*:", strip_css_comments(text)))


def css_references(text: str) -> set[str]:
    return set(re.findall(r"var\(\s*(--[A-Za-z0-9_-]+)", text))


def hex_luminance(value: str) -> float:
    raw = value.strip().strip(";").split()[0]
    assert re.fullmatch(r"#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?", raw), f"expected hex color, got {value!r}"
    digits = raw[1:]
    if len(digits) == 3:
        digits = "".join(ch * 2 for ch in digits)
    channels = [int(digits[i : i + 2], 16) / 255 for i in (0, 2, 4)]

    def linear(channel: float) -> float:
        return channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4

    r, g, b = (linear(channel) for channel in channels)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


# ---------------------------------------------------------------------------
# Rust tokenizer / `use` parser / raw-store consumer scanner
# ---------------------------------------------------------------------------

RUST_FUNCTION = re.compile(
    r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:async[ \t]+)?"
    r"fn[ \t]+([A-Za-z_][A-Za-z0-9_]*)\b"
)


@lru_cache(maxsize=None)
def rust_tokens(source: str) -> tuple[tuple[str, int], ...]:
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
def use_entries(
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

    tokens = rust_tokens(source)
    entries: list[tuple[tuple[str, ...], str | None, bool, bool]] = []
    for start, (token, _) in enumerate(tokens):
        if token != "use":
            continue
        end = start + 1
        while end < len(tokens) and tokens[end][0] != ";":
            end += 1
        entries.extend(expand(tuple(value for value, _ in tokens[start + 1:end])))
    return tuple(entries)


def rust_module_path(path: str) -> tuple[str, ...]:
    parts = list(Path(path).with_suffix("").parts)
    if "src" in parts:
        parts = parts[len(parts) - 1 - parts[::-1].index("src") + 1:]
    if parts and parts[-1] in {"lib", "main", "mod"}:
        parts.pop()
    return tuple(parts)


def is_exported_raw_alias_path(
    path: tuple[str, ...],
    exported_alias_paths: frozenset[tuple[str, ...]] | set[tuple[str, ...]],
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


def is_raw_module_path(
    path: tuple[str, ...],
    exported_alias_paths: frozenset[tuple[str, ...]] | set[tuple[str, ...]],
    raw_modules: set[str],
) -> bool:
    if path and path[-1] in raw_modules:
        return True
    return is_exported_raw_alias_path(path, exported_alias_paths)


def collect_raw_module_aliases(
    sources: dict[str, str], raw_modules: set[str]
) -> tuple[frozenset[tuple[str, ...]], dict[str, frozenset[str]]]:
    """Resolve local bindings and file-addressable paths for raw module aliases."""
    entries = {
        path: use_entries(source) if Path(path).suffix == ".rs" else ()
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
                if not is_raw_module_path(target, exported_alias_paths, raw_modules):
                    continue
                if binding not in local_aliases[path]:
                    local_aliases[path].add(binding)
                    changed = True
                exported_path = ("crate", *rust_module_path(path), binding)
                if exported_path not in exported_alias_paths:
                    exported_alias_paths.add(exported_path)
                    changed = True

    return frozenset(exported_alias_paths), {
        path: frozenset(bindings) for path, bindings in local_aliases.items()
    }


def raw_reader_references(
    path: str,
    source: str,
    exported_alias_paths: frozenset[tuple[str, ...]],
    local_aliases: dict[str, frozenset[str]],
    raw_modules: set[str],
    raw_readers: set[str],
) -> tuple[tuple[int, ...], tuple[str, ...]]:
    """Find raw reader path values/calls and forbidden import aliases by identifier."""
    if Path(path).suffix != ".rs":
        return (), ()
    tokens = rust_tokens(source)
    bypasses: list[str] = []
    has_raw_glob_import = False
    has_raw_reader = any(reader in source for reader in raw_readers)
    for target, _, explicit_alias, glob in use_entries(source):
        if target and target[-1] in raw_readers and is_raw_module_path(
            target[:-1], exported_alias_paths, raw_modules
        ):
            bypasses.append("raw function import")
            continue
        if not is_raw_module_path(target, exported_alias_paths, raw_modules):
            continue
        if has_raw_reader and explicit_alias:
            bypasses.append("raw module path alias")
        if glob:
            has_raw_glob_import = True
            bypasses.append("raw module glob import")

    references: list[int] = []
    for reader_index, (token, offset) in enumerate(tokens):
        if token not in raw_readers:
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
        uses_exported_alias = is_exported_raw_alias_path(
            reader_path,
            exported_alias_paths,
        )
        if uses_exported_alias:
            bypasses.append("raw exported path alias")
        if uses_exported_alias or (
            is_raw_module_path(reader_path, exported_alias_paths, raw_modules)
            or bool(set(reader_path) & set(local_aliases.get(path, ())))
        ):
            references.append(offset)
    return tuple(references), tuple(bypasses)


def rust_function_at(source: str, offset: int) -> tuple[str, str]:
    markers = list(RUST_FUNCTION.finditer(source, 0, offset + 1))
    assert markers, "raw access is outside a named Rust function"
    marker = markers[-1]
    following = RUST_FUNCTION.search(source, marker.end())
    end = following.start() if following else len(source)
    return marker.group(1), source[marker.start():end]


def rust_function(source: str, name: str) -> str:
    marker = re.search(
        RUST_FUNCTION.pattern.replace("([A-Za-z_][A-Za-z0-9_]*)", re.escape(name)),
        source,
    )
    assert marker, f"missing function: {name}"
    following = RUST_FUNCTION.search(source, marker.end())
    end = following.start() if following else len(source)
    return source[marker.start():end]


# ---------------------------------------------------------------------------
# Repository pattern scanners
# ---------------------------------------------------------------------------

def is_excluded_tree(relative: str, excluded_trees: dict[str, str]) -> bool:
    return relative in excluded_trees


def scan_mock_account_matches(
    root: Path,
    self_relative: str,
    executable_extensions: set[str],
    excluded_trees: dict[str, str],
    patterns: dict[str, re.Pattern[str]],
) -> set[tuple[str, str]]:
    found: set[tuple[str, str]] = set()
    for base, dirs, files in os.walk(root):
        base_path = Path(base)
        dirs[:] = [
            name
            for name in dirs
            if not is_excluded_tree((base_path / name).relative_to(root).as_posix(), excluded_trees)
        ]
        for name in files:
            path = base_path / name
            if path.suffix not in executable_extensions:
                continue
            relative = path.relative_to(root).as_posix()
            if relative == self_relative:
                continue
            source = path.read_text(encoding="utf-8", errors="strict")
            for kind, pattern in patterns.items():
                if pattern.search(source):
                    found.add((kind, relative))
    return found


def scan_code_patterns(
    root: Path,
    skip_relative: Path,
    suffixes: set[str],
    skip_parts: set[str],
    patterns: dict[str, re.Pattern[str]],
) -> dict[str, set[str]]:
    found = {name: set() for name in patterns}
    for path in root.rglob("*"):
        relative_path = path.relative_to(root)
        if (
            not path.is_file()
            or relative_path == skip_relative
            or path.suffix not in suffixes
            or skip_parts.intersection(relative_path.parts)
        ):
            continue
        relative = relative_path.as_posix()
        text = path.read_text(encoding="utf-8", errors="ignore")
        for name, pattern in patterns.items():
            if pattern.search(text):
                found[name].add(relative)
    return found


# ---------------------------------------------------------------------------
# Validation warning-baseline checker fixtures
# ---------------------------------------------------------------------------

def dead_code_warning(symbol: str, line: int) -> dict[str, object]:
    return {
        "reason": "compiler-message",
        "message": {
            "level": "warning",
            "message": f"function `{symbol}` is never used",
            "code": {"code": "dead_code"},
            "spans": [
                {
                    "file_name": "src/fixture.rs",
                    "line_start": line,
                    "line_end": line,
                    "column_start": 1,
                    "column_end": len(symbol) + 1,
                    "is_primary": True,
                }
            ],
        },
    }


def write_dead_code_fixture(
    tmp_path: Path,
    diagnostics: list[dict[str, object]],
    allow_symbols: list[str],
    code: str = "dead_code",
) -> tuple[Path, Path]:
    allowlist_path = tmp_path / "allowlist.json"
    allowlist_path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "entries": [
                    {
                        "file": "src/fixture.rs",
                        "symbol": symbol,
                        "code": code,
                        "owner": "fixture-owner",
                        "purpose": "fixture purpose",
                        "release_condition": "fixture release condition",
                    }
                    for symbol in allow_symbols
                ],
            }
        ),
        encoding="utf-8",
    )
    manifest_path = tmp_path / "baseline.json"
    manifest_path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "baselines": [
                    {
                        "tool": "cargo-clippy",
                        "version": "fixture",
                        "package": "fixture-package",
                        "dead_code_allowlist": allowlist_path.name,
                        "warning_counts": {},
                    }
                ],
            }
        ),
        encoding="utf-8",
    )
    diagnostics_path = tmp_path / "cargo.jsonl"
    diagnostics_path.write_text(
        "\n".join(json.dumps(diagnostic) for diagnostic in diagnostics),
        encoding="utf-8",
    )
    return manifest_path, diagnostics_path


def run_warning_checker(
    manifest_path: Path, diagnostics_path: Path
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            os.fspath(REPO_ROOT / "scripts/check-validation-warning-baseline.py"),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "cargo-clippy",
            "--input",
            os.fspath(diagnostics_path),
        ],
        text=True,
        capture_output=True,
        check=False,
    )


def run_ruff_upi_checker(
    manifest_path: Path,
    diagnostics_path: Path,
    source_root: Path,
    *extra: str,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            os.fspath(REPO_ROOT / "scripts/check-validation-warning-baseline.py"),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "ruff-upi",
            "--package",
            "fixture-package",
            "--source-root",
            os.fspath(source_root),
            "--input",
            os.fspath(diagnostics_path),
            *extra,
        ],
        text=True,
        capture_output=True,
        check=False,
    )


def ruff_upi_diagnostic(
    source_root: Path, relative: str, code: str, row: int, end_row: int | None = None
) -> dict[str, object]:
    return {
        "cell": None,
        "code": code,
        "filename": os.fspath(source_root / relative),
        "location": {"row": row, "column": 1},
        "end_location": {"row": end_row or row, "column": 20},
        "message": f"fixture {code}",
    }


def write_ruff_upi_fixture(
    tmp_path: Path,
    violations: dict[str, int] | None,
    diagnostics: list[dict[str, object]],
) -> tuple[Path, Path]:
    manifest: dict[str, Any] = {
        "schema_version": 1,
        "baselines": [
            {
                "tool": "ruff",
                "version": "fixture",
                "package": "other-package",
                "warning_counts": {},
            }
        ],
    }
    if violations is not None:
        manifest["baselines"].append(
            {
                "tool": "ruff-upi",
                "version": "fixture",
                "package": "fixture-package",
                "select": ["UP", "I"],
                "captured_at_head": "fixture",
                "violation_count": sum(violations.values()),
                "violations": violations,
            }
        )
    manifest_path = tmp_path / "baseline.json"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    diagnostics_path = tmp_path / "ruff-upi.json"
    diagnostics_path.write_text(json.dumps(diagnostics), encoding="utf-8")
    return manifest_path, diagnostics_path


def ruff_upi_source(tmp_path: Path, relative: str, text: str) -> Path:
    source_root = tmp_path / "src"
    target = source_root / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text, encoding="utf-8")
    return source_root


FIXTURE_SOURCE = "from typing import Optional\n\nx: Optional[int] = None\n"


# ---------------------------------------------------------------------------
# Strategy contract manifest verification
# ---------------------------------------------------------------------------

def assert_strategy_manifest_matches(contract_root: Path) -> None:
    import hashlib

    manifest = json.loads((contract_root / "manifest.json").read_text(encoding="utf-8"))
    actual = {
        p.relative_to(contract_root).as_posix()
        for p in contract_root.rglob("*")
        if p.is_file() and p.name != "manifest.json"
    }
    assert set(manifest["files"]) == actual
    for relative, expected in manifest["files"].items():
        path = contract_root / relative
        assert path.is_file(), relative
        assert hashlib.sha256(path.read_bytes()).hexdigest() == expected, relative
    for fixture in manifest["fixtures"]:
        if fixture["path"] is not None:
            assert (contract_root / fixture["path"]).is_file(), fixture["id"]
    for target in ("backtest", "wts"):
        for fixture in ("F06", "F12"):
            path = manifest["execution_target_fixtures"][target][fixture]
            assert path in manifest["files"]
            assert f".{target}." in path
