#!/usr/bin/env python3
"""D577 RUST-063 semantic strategy parity gate (WTS <-> BT).

Usage: scripts/check-rust-strategy-parity.py <sibling-root> [--ref <git-ref>]

The 13 domain-divergent strategy files are intentionally not forced to byte
0-diff. Instead this gate checks five semantic invariants:
  1. shared indicator id set (resolver + runtime aliases)
  2. per-indicator parameter keys and defaults read by indicator_map.rs
  3. built-in price/session field resolution in graph_runtime
  4. byte-for-byte 0-diff pure math kernels
  5. chart panel classification (WTS indicator_series::placement vs BT
     strategy_preview::is_overlay_series)

A missing sibling root or unresolvable --ref is a graceful skip (exit 0). In
--ref mode sibling files are read with `git ls-tree` + `git show` only.
"""
from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path
from typing import Iterable

CORE = "apps/open-trading-api/core-engine-rust/src"
KERNELS = (
    "indicators_ma.rs",
    "indicators_momentum.rs",
    "indicators_selected.rs",
    "candlestick.rs",
    "candlestick/two_bar.rs",
    "candlestick/three_bar.rs",
    "candlestick/multi_bar.rs",
)
_GIT_REPOSITORY_ENV = (
    "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE", "GIT_PREFIX",
)


def git_env() -> dict[str, str]:
    return {k: v for k, v in os.environ.items() if k not in _GIT_REPOSITORY_ENV}


class ParityError(Exception):
    pass


class Repo:
    def __init__(self, root: Path, ref: str | None) -> None:
        self.root = root
        self.ref = ref

    def _git(self, args: list[str]) -> subprocess.CompletedProcess[bytes]:
        return subprocess.run(
            ["git", "-C", str(self.root), *args],
            capture_output=True,
            check=False,
            env=git_env(),
        )

    def exists(self, rel: str) -> bool:
        if self.ref is not None:
            p = self._git(["ls-tree", self.ref, "--", rel])
            return p.returncode == 0 and bool(p.stdout.strip())
        return (self.root / rel).is_file()

    def read_bytes(self, rel: str) -> bytes:
        if self.ref is not None:
            ls = self._git(["ls-tree", self.ref, "--", rel])
            if ls.returncode != 0 or not ls.stdout.strip():
                raise ParityError(f"missing in sibling@{self.ref}: {rel}")
            p = self._git(["show", f"{self.ref}:{rel}"])
            if p.returncode != 0:
                raise ParityError(f"cannot read sibling@{self.ref}:{rel}")
            return p.stdout
        path = self.root / rel
        if not path.is_file():
            raise ParityError(f"missing file: {path}")
        return path.read_bytes()

    def read_text(self, rel: str) -> str:
        return self.read_bytes(rel).decode("utf-8")


def scan_brace(src: str, start: int) -> int:
    """Return index just past the matching '}' for the '{' at start."""
    depth = 0
    i = start
    n = len(src)
    in_line = False
    in_block = False
    in_str = False
    esc = False
    raw_hashes: int | None = None
    while i < n:
        c = src[i]
        if in_line:
            if c == "\n":
                in_line = False
        elif in_block:
            if src.startswith("*/", i):
                in_block = False
                i += 1
        elif raw_hashes is not None:
            if c == '"':
                k = i + 1
                count = 0
                while k < n and src[k] == "#":
                    count += 1
                    k += 1
                if count == raw_hashes:
                    raw_hashes = None
                    i = k - 1
        elif in_str:
            if esc:
                esc = False
            elif c == "\\":
                esc = True
            elif c == '"':
                in_str = False
        else:
            if src.startswith("//", i):
                in_line = True
                i += 1
            elif src.startswith("/*", i):
                in_block = True
                i += 1
            elif c == "r" and i + 1 < n and src[i + 1] in '#"':
                k = i + 1
                hashes = 0
                while k < n and src[k] == "#":
                    hashes += 1
                    k += 1
                if k < n and src[k] == '"':
                    raw_hashes = hashes
                    i = k
                elif c == '"':
                    in_str = True
            elif c == '"':
                in_str = True
            elif c == "'":
                if i + 2 < n and src[i + 2] == "'":
                    i += 2
                elif i + 3 < n and src[i + 1] == "\\" and src[i + 3] == "'":
                    i += 3
            elif c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    return i + 1
        i += 1
    raise ParityError("unbalanced braces in Rust source")


def find_fn_body(src: str, name: str) -> str:
    m = re.search(
        r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:async[ \t]+)?fn[ \t]+"
        + re.escape(name)
        + r"\b",
        src,
    )
    if not m:
        raise ParityError(f"missing fn {name}")
    brace = src.find("{", m.end())
    if brace < 0:
        raise ParityError(f"missing body for fn {name}")
    end = scan_brace(src, brace)
    return src[brace + 1 : end - 1]


def split_match_arms(block: str) -> list[tuple[str, str]]:
    n = len(block)
    arms: list[tuple[str, str]] = []

    def skip_ws(i: int) -> int:
        while i < n:
            if block.startswith("//", i):
                j = block.find("\n", i)
                i = n if j < 0 else j + 1
            elif block.startswith("/*", i):
                j = block.find("*/", i)
                i = n if j < 0 else j + 2
            elif block[i].isspace():
                i += 1
            else:
                break
        return i

    def scan_rhs_end(i: int) -> int:
        # A match arm whose RHS is a block ends at its matching '}' even when
        # the optional trailing comma is omitted (WTS style).
        if i < n and block[i] == "{":
            return scan_brace(block, i)
        depth = 0
        in_line = in_block = in_str = False
        esc = False
        raw: int | None = None
        while i < n:
            c = block[i]
            if in_line:
                if c == "\n":
                    in_line = False
            elif in_block:
                if block.startswith("*/", i):
                    in_block = False
                    i += 1
            elif raw is not None:
                if c == '"':
                    k = i + 1
                    cnt = 0
                    while k < n and block[k] == "#":
                        cnt += 1
                        k += 1
                    if cnt == raw:
                        raw = None
                        i = k - 1
            elif in_str:
                if esc:
                    esc = False
                elif c == "\\":
                    esc = True
                elif c == '"':
                    in_str = False
            else:
                if block.startswith("//", i):
                    in_line = True
                    i += 1
                elif block.startswith("/*", i):
                    in_block = True
                    i += 1
                elif c == '"':
                    in_str = True
                elif c == "r" and i + 1 < n and block[i + 1] in '#"':
                    k = i + 1
                    h = 0
                    while k < n and block[k] == "#":
                        h += 1
                        k += 1
                    if k < n and block[k] == '"':
                        raw = h
                        i = k
                elif c in "([{":
                    depth += 1
                elif c in ")]}":
                    if depth == 0:
                        return i
                    depth -= 1
                elif depth == 0 and c == ",":
                    return i
            i += 1
        return n

    i = 0
    while i < n:
        i = skip_ws(i)
        if i >= n:
            break
        j = i
        depth = 0
        in_line = in_block = in_str = False
        esc = False
        arrow = -1
        while j < n:
            c = block[j]
            if in_line:
                if c == "\n":
                    in_line = False
            elif in_block:
                if block.startswith("*/", j):
                    in_block = False
                    j += 1
            elif in_str:
                if esc:
                    esc = False
                elif c == "\\":
                    esc = True
                elif c == '"':
                    in_str = False
            else:
                if block.startswith("//", j):
                    in_line = True
                    j += 1
                elif block.startswith("/*", j):
                    in_block = True
                    j += 1
                elif c == '"':
                    in_str = True
                elif c in "([{":
                    depth += 1
                elif c in ")]}":
                    depth -= 1
                elif depth == 0 and block.startswith("=>", j):
                    arrow = j
                    break
            j += 1
        if arrow < 0:
            break
        pat = block[i:arrow].strip()
        rhs_start = skip_ws(arrow + 2)
        arm_end = scan_rhs_end(rhs_start)
        rhs = block[rhs_start:arm_end].strip()
        arms.append((pat, rhs))
        i = arm_end
        i = skip_ws(i)
        if i < n and block[i] == ",":
            i += 1
    return arms

def match_block_after(src: str, pattern: str) -> str:
    m = re.search(pattern, src)
    if not m:
        raise ParityError(f"missing match pattern: {pattern}")
    brace = src.find("{", m.end() - 1)
    if brace < 0:
        raise ParityError(f"missing match brace: {pattern}")
    end = scan_brace(src, brace)
    return src[brace + 1 : end - 1]


def match_arms_for_scrutinee(body: str, scrutinee: str) -> list[tuple[str, str]]:
    arms: list[tuple[str, str]] = []
    pat = re.compile(r"match\s+" + re.escape(scrutinee) + r"\s*\{")
    for m in pat.finditer(body):
        brace = body.find("{", m.start())
        end = scan_brace(body, brace)
        arms.extend(split_match_arms(body[brace + 1 : end - 1]))
    return arms


def string_literals(text: str) -> list[str]:
    return re.findall(r'"([^"]*)"', text)


def normalize_number(text: str) -> str:
    raw = text.strip().replace("_", "")
    try:
        val = float(raw)
    except ValueError:
        return re.sub(r"\s+", "", text)
    if val.is_integer():
        return str(int(val))
    return format(val, ".12g")


def normalize_param_default(text: str) -> str:
    raw = text.strip()
    if len(raw) >= 2 and raw[0] == '"' and raw[-1] == '"':
        return "str:" + raw[1:-1]
    return "num:" + normalize_number(raw)


def parse_indicator_param_calls(rhs: str) -> frozenset[tuple[str, str, str]]:
    out: set[tuple[str, str, str]] = set()
    pat = re.compile(r'\b(param|string_param)\(\s*params\s*,\s*"([^"]+)"\s*,\s*([^)]+)\)')
    for m in pat.finditer(rhs):
        kind, key, default = m.group(1), m.group(2), m.group(3).strip()
        if kind == "string_param":
            if len(default) >= 2 and default[0] == '"' and default[-1] == '"':
                norm = "str:" + default[1:-1]
            else:
                norm = "str_expr:" + re.sub(r"\s+", "", default)
        else:
            norm = normalize_param_default(default)
        out.add((kind, key, norm))
    return frozenset(out)


def parse_array_const_literals(src: str, name: str) -> set[str]:
    mm = re.search(re.escape(name) + r"[^=]*=\s*&?\[(.*?)\];", src, re.S)
    if not mm:
        return set()
    return set(string_literals(mm.group(1)))


def parse_param_specs(src: str) -> dict[str, frozenset[str]]:
    """Parse WTS PARAM_SPECS constants into canonical id -> allowed key names."""
    marker = "const PARAM_SPECS"
    if marker not in src:
        return {}
    consts = {
        m.group(1): m.group(2)
        for m in re.finditer(
            r"const\s+(\w+)\s*:\s*\(&str,\s*ParamKind\)\s*=\s*\(\"([^\"]+)\"",
            src,
        )
    }
    eq = src.index("=", src.index(marker))
    arr = src.index("[", eq)
    # Split the outer &[ ... ] array at top-level commas.
    entries: list[str] = []
    depth = 0
    in_str = False
    esc = False
    start = arr + 1
    i = arr + 1
    while i < len(src):
        c = src[i]
        if in_str:
            if esc:
                esc = False
            elif c == "\\":
                esc = True
            elif c == '"':
                in_str = False
        else:
            if c == '"':
                in_str = True
            elif c in "([{":
                depth += 1
            elif c in ")]}":
                if c == "]" and depth == 0:
                    entries.append(src[start:i])
                    break
                depth -= 1
            elif c == "," and depth == 0:
                entries.append(src[start:i])
                start = i + 1
        i += 1
    out: dict[str, frozenset[str]] = {}
    for entry in entries:
        m = re.match(r'\s*\(\s*"([^"]+)"\s*,\s*&\[(.*)\]\s*\)\s*$', entry, re.S)
        if not m:
            continue
        indicator_id = m.group(1)
        spec = m.group(2)
        keys: set[str] = set()
        # Remove all string-literal-bearing tuple entries and Choice option arrays.
        for km in re.finditer(r'\(\s*"([^"]+)"\s*,\s*(?:Num|Text|Flag|Choice)', spec):
            keys.add(km.group(1))
        for token in re.findall(r"\b([A-Z][A-Z0-9_]*)\b", spec):
            if token in consts:
                keys.add(consts[token])
        out[indicator_id] = frozenset(keys)
    return out


def parse_indicators(src: str) -> dict[str, object]:
    resolve = find_fn_body(src, "resolve_indicator")
    ids: set[str] = set()
    for pat, _ in match_arms_for_scrutinee(resolve, "indicator_id"):
        ids.update(string_literals(pat))
    if "fn builder_alias" in src:
        alias_body = find_fn_body(src, "builder_alias")
        for pat, _ in match_arms_for_scrutinee(alias_body, "indicator_id"):
            ids.update(string_literals(pat))
    # Main resolution match carries parameter defaults.
    m = re.search(r"let\s+resolved\s*=\s*match\s+indicator_id\s*\{", resolve)
    if not m:
        raise ParityError("missing resolved indicator match")
    brace = resolve.find("{", m.start())
    end = scan_brace(resolve, brace)
    main_arms = split_match_arms(resolve[brace + 1 : end - 1])
    params: dict[str, set[tuple[str, str, str]]] = {}
    for pat, rhs in main_arms:
        arm_ids = string_literals(pat)
        calls = parse_indicator_param_calls(rhs)
        for indicator_id in arm_ids:
            params.setdefault(indicator_id, set()).update(calls)
    source_capable = parse_array_const_literals(src, "SOURCE_CAPABLE_INDICATORS")
    specs = parse_param_specs(src)
    if specs:
        allowed = {k: v for k, v in specs.items() if k != "__candle_native"}
    else:
        allowed = {}
        for indicator_id, calls in params.items():
            keys = {key for _, key, _ in calls}
            if indicator_id in source_capable:
                keys.add("source")
            allowed[indicator_id] = frozenset(keys)
    return {
        "ids": ids,
        "params": {k: frozenset(v) for k, v in params.items()},
        "allowed_keys": allowed,
        "source_capable": source_capable,
        "builtin_sources": parse_array_const_literals(src, "BUILTIN_SOURCES"),
    }

def parse_price_field(src: str) -> set[str]:
    body = find_fn_body(src, "is_price_field")
    return set(string_literals(body))


def parse_field_match_arms(src: str, fn_name: str) -> dict[tuple[str, ...], str]:
    body = find_fn_body(src, fn_name)
    arms = match_arms_for_scrutinee(body, "field")
    if not arms:
        raise ParityError(f"missing match field in {fn_name}")
    out: dict[tuple[str, ...], str] = {}
    for pat, rhs in arms:
        names = tuple(sorted(string_literals(pat)))
        if not names:
            continue
        out[names] = re.sub(r"\s+", "", rhs)
    return out


def parse_price_at(src: str) -> dict[tuple[str, ...], str]:
    return parse_field_match_arms(src, "price_at")


def parse_session_fields(src: str) -> dict[tuple[str, ...], str]:
    return parse_field_match_arms(src, "session_field_value_with_state")


def _matches_block_literals(text: str) -> set[str]:
    return set(string_literals(text))


def parse_panel_classifier(src: str, fn_name: str) -> tuple[set[str], dict[str, frozenset[str]], bool]:
    body = find_fn_body(src, fn_name)
    # Unconditional ids: first matches!(id.as_str(), ...) block.
    m = re.search(r"matches!\(\s*id\.as_str\(\)\s*,", body)
    if not m:
        raise ParityError(f"missing unconditional matches! in {fn_name}")
    pos = body.find("(", m.start())
    depth = 0
    end = -1
    i = pos
    while i < len(body):
        if body[i] == "(":
            depth += 1
        elif body[i] == ")":
            depth -= 1
            if depth == 0:
                end = i
                break
        i += 1
    if end < 0:
        raise ParityError(f"unbalanced matches! in {fn_name}")
    unconditional = _matches_block_literals(body[pos + 1 : end])

    # Conditional match id.as_str() arms -> overlay output literals.
    arms = match_arms_for_scrutinee(body, "id.as_str()")
    if not arms:
        raise ParityError(f"missing conditional match in {fn_name}")
    conditional: dict[str, set[str]] = {}
    default_overlay = False
    for pat, rhs in arms:
        ids = string_literals(pat)
        if not ids:
            if pat.strip() == "_":
                default_overlay = '"overlay"' in rhs or rhs.strip() == "true"
            continue
        overlay_lits: set[str] = set()
        negated = False
        for mm in re.finditer(r"matches!\(\s*out\s*,", rhs):
            p = rhs.find("(", mm.start())
            depth = 0
            j = p
            while j < len(rhs):
                if rhs[j] == "(":
                    depth += 1
                elif rhs[j] == ")":
                    depth -= 1
                    if depth == 0:
                        break
                j += 1
            overlay_lits.update(string_literals(rhs[p + 1 : j]))
        for mm in re.finditer(r'out\s*(==|!=)\s*"([^"]+)"', rhs):
            if mm.group(1) == "==":
                overlay_lits.add(mm.group(2))
            else:
                negated = True
                overlay_lits.add("!" + mm.group(2))
        for indicator_id in ids:
            if indicator_id in conditional and conditional[indicator_id] != overlay_lits:
                raise ParityError(f"conflicting conditional rules for {indicator_id} in {fn_name}")
            conditional[indicator_id] = set(overlay_lits)
    return unconditional, {k: frozenset(v) for k, v in conditional.items()}, default_overlay


def format_set_diff(left: set[str], right: set[str]) -> str:
    missing = sorted(left - right)
    extra = sorted(right - left)
    return f"only-left={missing} only-right={extra}"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("sibling_root")
    parser.add_argument("--ref", default=None)
    args = parser.parse_args()

    sibling = Path(args.sibling_root)
    if not sibling.is_dir():
        print(f"skip: sibling repository root not found: {sibling}", file=sys.stderr)
        return 0
    if args.ref is not None:
        probe = subprocess.run(
            ["git", "-C", str(sibling), "rev-parse", "--verify", "--quiet", f"{args.ref}^{{commit}}"],
            capture_output=True,
            check=False,
            env=git_env(),
        )
        if probe.returncode != 0:
            print(
                f"skip: --ref '{args.ref}' cannot be resolved in sibling repository: {sibling}",
                file=sys.stderr,
            )
            return 0

    local_root = Path(__file__).resolve().parent.parent
    local_repo = Repo(local_root, None)
    sibling_repo = Repo(sibling, args.ref)

    def is_wts(repo: Repo) -> bool:
        return repo.exists(f"{CORE}/watch_bot/indicator_series.rs")

    if is_wts(local_repo):
        wts, bt = local_repo, sibling_repo
    elif is_wts(sibling_repo):
        wts, bt = sibling_repo, local_repo
    else:
        print("error: cannot identify WTS/BT sides from indicator_series.rs", file=sys.stderr)
        return 1

    errors: list[str] = []
    checks = 0

    def check(name: str, condition: bool, detail: str = "") -> None:
        nonlocal checks
        checks += 1
        if not condition:
            errors.append(f"{name}: {detail}")

    try:
        wts_im = parse_indicators(wts.read_text(f"{CORE}/indicator_map.rs"))
        bt_im = parse_indicators(bt.read_text(f"{CORE}/indicator_map.rs"))

        # 1. Shared indicator id set.
        wts_ids = wts_im["ids"]
        bt_ids = bt_im["ids"]
        assert isinstance(wts_ids, set) and isinstance(bt_ids, set)
        check(
            "indicator_id_set",
            wts_ids == bt_ids,
            f"WTS/BT indicator ids differ ({format_set_diff(wts_ids, bt_ids)})",
        )

        # 2. Parameter keys/defaults + allowed-key parameter specs.
        wts_params = wts_im["params"]
        bt_params = bt_im["params"]
        assert isinstance(wts_params, dict) and isinstance(bt_params, dict)
        all_ids = sorted(set(wts_params) | set(bt_params))
        for indicator_id in all_ids:
            wp = wts_params.get(indicator_id, frozenset())
            bp = bt_params.get(indicator_id, frozenset())
            if wp != bp:
                only_w = sorted(wp - bp)
                only_b = sorted(bp - wp)
                errors.append(
                    f"indicator_param_spec[{indicator_id}]: WTS={only_w} BT={only_b}"
                )
            checks += 1
        wts_allowed = wts_im["allowed_keys"]
        bt_allowed = bt_im["allowed_keys"]
        assert isinstance(wts_allowed, dict) and isinstance(bt_allowed, dict)
        for indicator_id in sorted(set(wts_allowed) | set(bt_allowed)):
            wk = set(wts_allowed.get(indicator_id, frozenset()))
            bk = set(bt_allowed.get(indicator_id, frozenset()))
            check(
                f"allowed_param_keys[{indicator_id}]",
                wk == bk,
                f"WTS={sorted(wk)} BT={sorted(bk)}",
            )
        wts_sc = wts_im["source_capable"]
        bt_sc = bt_im["source_capable"]
        if wts_sc:
            canonical = set(wts_allowed)
            check(
                "source_capable_indicators",
                wts_sc == {x for x in bt_sc if x in canonical},
                f"WTS={sorted(wts_sc)} BT={sorted(bt_sc)}",
            )
        wts_bs = wts_im["builtin_sources"]
        bt_bs = bt_im["builtin_sources"]
        if wts_bs and bt_bs:
            check(
                "builtin_sources",
                wts_bs == bt_bs,
                f"WTS/BT builtin sources differ ({format_set_diff(wts_bs, bt_bs)})",
            )

        # 3. Built-in price and session fields.
        wts_price = parse_price_field(wts.read_text(f"{CORE}/graph_runtime/mod.rs"))
        bt_price = parse_price_field(bt.read_text(f"{CORE}/graph_runtime/mod.rs"))
        check(
            "is_price_field",
            wts_price == bt_price,
            f"WTS/BT price fields differ ({format_set_diff(wts_price, bt_price)})",
        )

        wts_expr = wts.read_text(f"{CORE}/graph_runtime/expression.rs")
        bt_expr = bt.read_text(f"{CORE}/graph_runtime/expression.rs")
        wts_price_at = parse_price_at(wts_expr)
        bt_price_at = parse_price_at(bt_expr)
        check(
            "price_at_fields",
            set(wts_price_at) == set(bt_price_at),
            "WTS/BT price_at field sets differ",
        )
        for patterns in sorted(set(wts_price_at) & set(bt_price_at)):
            check(
                f"price_at[{'+'.join(patterns)}]",
                wts_price_at[patterns] == bt_price_at[patterns],
                f"WTS={wts_price_at[patterns]} BT={bt_price_at[patterns]}",
            )
        wts_session = parse_session_fields(wts_expr)
        bt_session = parse_session_fields(bt_expr)
        check(
            "session_field_set",
            set(wts_session) == set(bt_session),
            "WTS/BT session field sets differ",
        )
        for patterns in sorted(set(wts_session) & set(bt_session)):
            check(
                f"session_field[{'+'.join(patterns)}]",
                wts_session[patterns] == bt_session[patterns],
                f"WTS={wts_session[patterns]} BT={bt_session[patterns]}",
            )

        # 4. Pure math kernels 0-diff.
        for rel in KERNELS:
            full = f"{CORE}/{rel}"
            try:
                left = wts.read_bytes(full)
                right = bt.read_bytes(full)
            except ParityError as exc:
                errors.append(f"kernel_0diff[{rel}]: {exc}")
                continue
            check(f"kernel_0diff[{rel}]", left == right, "bytes differ between WTS and BT")

        # 5. Chart panel classification equivalence.
        wts_panel = parse_panel_classifier(
            wts.read_text(f"{CORE}/watch_bot/indicator_series.rs"), "placement"
        )
        bt_panel = parse_panel_classifier(
            bt.read_text(f"{CORE}/strategy_preview.rs"), "is_overlay_series"
        )
        check(
            "panel_unconditional_overlay_ids",
            wts_panel[0] == bt_panel[0],
            f"WTS/BT unconditional overlay ids differ ({format_set_diff(wts_panel[0], bt_panel[0])})",
        )
        check(
            "panel_default_fallback",
            wts_panel[2] == bt_panel[2],
            f"WTS/BT default panel fallback differs (WTS={wts_panel[2]} BT={bt_panel[2]})",
        )
        wts_cond, bt_cond = wts_panel[1], bt_panel[1]
        check(
            "panel_conditional_ids",
            set(wts_cond) == set(bt_cond),
            f"WTS/BT conditional overlay ids differ ({format_set_diff(set(wts_cond), set(bt_cond))})",
        )
        for indicator_id in sorted(set(wts_cond) | set(bt_cond)):
            left = wts_cond.get(indicator_id)
            right = bt_cond.get(indicator_id)
            if left != right:
                errors.append(
                    f"panel_conditional[{indicator_id}]: WTS={sorted(left or [])} "
                    f"BT={sorted(right or [])}"
                )
            checks += 1
    except ParityError as exc:
        errors.append(str(exc))

    if errors:
        for error in errors:
            print(f"ERROR: {error}", file=sys.stderr)
        print(f"rust strategy parity failed: {len(errors)} issue(s)", file=sys.stderr)
        return 1
    suffix = f"sibling {sibling}@{args.ref}" if args.ref else f"sibling {sibling}"
    print(
        f"rust strategy parity OK: {checks} checks "
        f"(indicators={len(wts_params)}, panel ids={len(wts_panel[0]) + len(wts_cond)}; {suffix})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
