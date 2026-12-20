"""Backtester frontend CSS token and style-static architecture contracts.

These checks are intentionally source-only (no browser).  They keep the
backtester's shared ``ds-*`` token vocabulary closed: every ``var(--token)``
referenced from frontend source must resolve to a token defined by the
checked-in stylesheets (or injected by the root layout / element style
runtime), dark mode must define the core surface/ink ramp, React inline
styles must not mix the ``border`` shorthand with side borders, and buttons
must never be rendered with a bare ``ds-btn`` class without a variant.
"""

from __future__ import annotations

import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
BACKTESTER = ROOT / "apps" / "open-trading-api" / "backtester" / "frontend"
SRC = BACKTESTER / "src"
# Every checked-in stylesheet under src owns tokens for this app (globals,
# generated shared primitives/tokens, and Wave redesign stylesheets).
STYLESHEETS = tuple(sorted(SRC.rglob("*.css")))
REQUIRED_STYLESHEETS = (
    SRC / "app" / "globals.css",
    SRC / "generated" / "frontend-shared" / "design" / "tokens.css",
    SRC / "generated" / "frontend-shared" / "design" / "primitives.css",
)
SOURCE_SUFFIXES = {".ts", ".tsx", ".css"}
RUNTIME_STYLE_PROPS = frozenset(
    {"border", "borderLeft", "borderRight", "borderTop", "borderBottom"}
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _is_test_source(path: Path) -> bool:
    name = path.name
    return ".test." in name or ".spec." in name


def _source_files() -> list[Path]:
    files = [
        path
        for path in sorted(SRC.rglob("*"))
        if path.is_file()
        and path.suffix in SOURCE_SUFFIXES
        and not _is_test_source(path)
    ]
    assert files, "frontend source files must not be empty"
    return files


def _strip_css_comments(text: str) -> str:
    return re.sub(r"/\*.*?\*/", "", text, flags=re.S)


def _strip_js_comments(text: str) -> str:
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


def _clean_source(path: Path) -> str:
    text = _read(path)
    if path.suffix == ".css":
        return _strip_css_comments(text)
    return _strip_js_comments(text)


def _find_matching_brace(text: str, open_index: int) -> int:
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


def _css_definitions(text: str) -> set[str]:
    return set(re.findall(r"(--[A-Za-z0-9_-]+)\s*:", _strip_css_comments(text)))


def _css_references(text: str) -> set[str]:
    return set(re.findall(r"var\(\s*(--[A-Za-z0-9_-]+)", text))


def _runtime_definitions() -> set[str]:
    defined: set[str] = set()
    layout = _clean_source(SRC / "app" / "layout.tsx")
    match = re.search(r"const\s+fallbackFontVars\s*=\s*\{(.*?)\}\s*as\s+CSSProperties", layout, flags=re.S)
    assert match, "layout.tsx must keep the inline fallbackFontVars contract"
    defined.update(re.findall(r"""["'](--[A-Za-z0-9_-]+)["']\s*:""", match.group(1)))
    for path in _source_files():
        if path.suffix not in {".ts", ".tsx"}:
            continue
        cleaned = _clean_source(path)
        defined.update(
            re.findall(
                r"""setProperty\(\s*["'](--[A-Za-z0-9_-]+)["']""",
                cleaned,
            )
        )
    return defined


def test_all_referenced_css_custom_properties_are_defined():
    for required in REQUIRED_STYLESHEETS:
        assert required.is_file(), f"missing stylesheet: {required.relative_to(ROOT)}"
    assert STYLESHEETS, "expected at least one stylesheet under frontend src"
    defined: set[str] = set()
    for stylesheet in STYLESHEETS:
        defined.update(_css_definitions(_read(stylesheet)))
    defined.update(_runtime_definitions())

    references: dict[str, set[str]] = {}
    for path in _source_files():
        cleaned = _clean_source(path)
        for token in _css_references(cleaned):
            references.setdefault(token, set()).add(str(path.relative_to(BACKTESTER)))

    assert references, "expected at least one CSS var reference"
    missing = {token: sorted(files) for token, files in references.items() if token not in defined}
    assert not missing, (
        "undefined CSS custom properties referenced by backtester frontend: "
        + ", ".join(f"{token} ({', '.join(files)})" for token, files in sorted(missing.items()))
    )


def _hex_luminance(value: str) -> float:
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


def test_dark_mode_defines_core_surface_and_ink_tokens():
    tokens_css = _strip_css_comments(_read(SRC / "generated" / "frontend-shared" / "design" / "tokens.css"))
    block_match = re.search(r"""(?m)^\s*\[data-theme="dark"\]\s*\{""", tokens_css)
    assert block_match, 'tokens.css must define a [data-theme="dark"] token block'
    open_index = block_match.end() - 1
    close_index = _find_matching_brace(tokens_css, open_index)
    dark_block = tokens_css[open_index + 1 : close_index]
    dark_tokens: dict[str, str] = {}
    for name, value in re.findall(r"(--[A-Za-z0-9_-]+)\s*:\s*([^;]+);", dark_block):
        dark_tokens[name] = value.strip()

    core_tokens = (
        "--ds-canvas",
        "--ds-surface",
        "--ds-surface-sunken",
        "--ds-hairline",
        "--ds-ink",
        "--ds-ink-secondary",
        "--ds-ink-muted",
        "--ds-primary",
    )
    missing = [token for token in core_tokens if not dark_tokens.get(token)]
    assert not missing, f"dark mode missing core tokens: {missing}"
    assert _hex_luminance(dark_tokens["--ds-canvas"]) < 0.08, "--ds-canvas dark value must stay dark"
    assert _hex_luminance(dark_tokens["--ds-surface"]) < 0.12, "--ds-surface dark value must stay dark"
    assert _hex_luminance(dark_tokens["--ds-ink"]) > 0.6, "--ds-ink dark value must stay readable"

    globals_css = _strip_css_comments(_read(SRC / "app" / "globals.css"))
    media = re.search(r"@media\s*\(\s*prefers-color-scheme:\s*dark\s*\)\s*\{", globals_css)
    assert media, "globals.css must keep its prefers-color-scheme dark bridge"
    media_close = _find_matching_brace(globals_css, media.end() - 1)
    dark_media = globals_css[media.end() : media_close]
    assert re.search(r"--background\s*:\s*var\(--ds-canvas\)", dark_media)
    assert re.search(r"--foreground\s*:\s*var\(--ds-ink\)", dark_media)


def _mask_style_strings(expr: str) -> str:
    """Blank string literal bodies except quoted property keys."""
    out: list[str] = []
    i = 0
    n = len(expr)
    while i < n:
        ch = expr[i]
        if ch in "\"'":
            quote = ch
            j = i + 1
            while j < n:
                if expr[j] == "\\":
                    j += 2
                    continue
                if expr[j] == quote:
                    break
                j += 1
            content = expr[i + 1 : j]
            k = j + 1
            while k < n and expr[k] in " \t\r\n":
                k += 1
            if k < n and expr[k] == ":" and content in RUNTIME_STYLE_PROPS:
                out.append(content)
            else:
                out.append('""')
            i = j + 1
            continue
        if ch == "`":
            j = i + 1
            while j < n:
                if expr[j] == "\\":
                    j += 2
                    continue
                if expr[j] == "`":
                    break
                j += 1
            out.append('""')
            i = j + 1
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def test_inline_styles_do_not_mix_border_shorthand_with_side_borders():
    conflicts: list[str] = []
    for path in _source_files():
        if path.suffix != ".tsx":
            continue
        text = _clean_source(path)
        for match in re.finditer(r"style\s*=\s*\{\s*\{", text):
            outer_open = text.find("{", match.start(), match.end())
            outer_close = _find_matching_brace(text, outer_open)
            style_expr = text[outer_open + 1 : outer_close]
            masked = _mask_style_strings(style_expr)
            keys = set(
                re.findall(
                    r"(?<![A-Za-z0-9_$])(border(?:Left|Right|Top|Bottom)?)\s*:",
                    masked,
                )
            )
            if "border" in keys and keys & (RUNTIME_STYLE_PROPS - {"border"}):
                line = text[:outer_open].count("\n") + 1
                conflicts.append(
                    f"{path.relative_to(BACKTESTER)}:{line} mixes border with {sorted(keys - {'border'})}"
                )
    assert not conflicts, "React inline style border shorthand/side conflict: " + "; ".join(conflicts)


VISUAL_BTN_VARIANTS = frozenset(
    {
        "ds-btn--primary",
        "ds-btn--secondary",
        "ds-btn--utility",
        "ds-btn--ghost",
        "ds-btn--danger",
    }
)


def _tokenize_class_expr(expr: str) -> list[dict]:
    """Tokenize a className expression, keeping string/template literals structured."""
    tokens: list[dict] = []
    i = 0
    n = len(expr)
    multi_ops = ("===", "!==", "==", "!=", ">=", "<=", "&&", "||", "??", "?.", "=>")
    while i < n:
        ch = expr[i]
        if ch.isspace():
            i += 1
            continue
        if ch in "\"'":
            quote = ch
            j = i + 1
            buf: list[str] = []
            while j < n:
                if expr[j] == "\\" and j + 1 < n:
                    buf.append(expr[j + 1])
                    j += 2
                    continue
                if expr[j] == quote:
                    break
                buf.append(expr[j])
                j += 1
            tokens.append({"kind": "string", "value": "".join(buf)})
            i = j + 1
            continue
        if ch == "`":
            parts: list[tuple[str, object]] = []
            buf = []
            j = i + 1
            while j < n:
                c = expr[j]
                if c == "\\" and j + 1 < n:
                    buf.append(expr[j + 1])
                    j += 2
                    continue
                if c == "`":
                    j += 1
                    break
                if c == "$" and j + 1 < n and expr[j + 1] == "{":
                    parts.append(("text", "".join(buf)))
                    buf = []
                    depth = 1
                    k = j + 2
                    while k < n and depth > 0:
                        ck = expr[k]
                        if ck in "\"'":
                            quote = ck
                            k += 1
                            while k < n:
                                if expr[k] == "\\":
                                    k += 2
                                    continue
                                if expr[k] == quote:
                                    k += 1
                                    break
                                k += 1
                            continue
                        if ck == "`":
                            k += 1
                            while k < n:
                                if expr[k] == "\\":
                                    k += 2
                                    continue
                                if expr[k] == "`":
                                    k += 1
                                    break
                                k += 1
                            continue
                        if ck == "{":
                            depth += 1
                        elif ck == "}":
                            depth -= 1
                            if depth == 0:
                                break
                        k += 1
                    parts.append(("expr", _tokenize_class_expr(expr[j + 2 : k])))
                    j = k + 1
                    continue
                buf.append(c)
                j += 1
            parts.append(("text", "".join(buf)))
            tokens.append({"kind": "template", "parts": parts})
            i = j
            continue
        if ch.isalpha() or ch in "_$":
            j = i + 1
            while j < n and (expr[j].isalnum() or expr[j] in "_$"):
                j += 1
            tokens.append({"kind": "ident", "value": expr[i:j]})
            i = j
            continue
        if ch.isdigit():
            j = i + 1
            while j < n and (expr[j].isdigit() or expr[j] in "._"):
                j += 1
            tokens.append({"kind": "ident", "value": expr[i:j]})
            i = j
            continue
        matched = False
        for op in multi_ops:
            if expr.startswith(op, i):
                tokens.append({"kind": "op", "value": op})
                i += len(op)
                matched = True
                break
        if matched:
            continue
        tokens.append({"kind": "op", "value": ch})
        i += 1
    return tokens


def _is_op(token: dict, value: str) -> bool:
    return token.get("kind") == "op" and token.get("value") == value


def _matching_token(tokens: list[dict], start: int, open_value: str, close_value: str) -> int | None:
    depth = 0
    for index in range(start, len(tokens)):
        token = tokens[index]
        if _is_op(token, open_value):
            depth += 1
        elif _is_op(token, close_value):
            depth -= 1
            if depth == 0:
                return index
    return None


def _find_top_level_op(tokens: list[dict], value: str) -> int | None:
    paren = bracket = brace = 0
    for index, token in enumerate(tokens):
        if token.get("kind") == "op":
            op = token.get("value")
            if op == "(":
                paren += 1
            elif op == ")":
                paren -= 1
            elif op == "[":
                bracket += 1
            elif op == "]":
                bracket -= 1
            elif op == "{":
                brace += 1
            elif op == "}":
                brace -= 1
            elif op == value and paren == 0 and bracket == 0 and brace == 0:
                return index
    return None


def _find_matching_colon(tokens: list[dict], start: int) -> int | None:
    nested = 0
    for index in range(start, len(tokens)):
        token = tokens[index]
        if _is_op(token, "?"):
            nested += 1
        elif _is_op(token, ":"):
            if nested == 0:
                return index
            nested -= 1
    return None


def _dedupe_outcomes(outcomes: list[frozenset[str]]) -> list[frozenset[str]]:
    result: list[frozenset[str]] = []
    for outcome in outcomes:
        if outcome not in result:
            result.append(outcome)
    return result


def _combine_outcomes(groups: list[list[frozenset[str]]]) -> list[frozenset[str]]:
    result = [frozenset()]
    for group in groups:
        combined: list[frozenset[str]] = []
        for base in result:
            for addition in group:
                merged = base | addition
                if merged not in combined:
                    combined.append(merged)
        result = combined
    return _dedupe_outcomes(result)


def _split_top_level(tokens: list[dict], separator: str) -> list[list[dict]]:
    parts: list[list[dict]] = []
    start = 0
    paren = bracket = brace = 0
    for index, token in enumerate(tokens):
        if token.get("kind") == "op":
            op = token.get("value")
            if op == "(":
                paren += 1
            elif op == ")":
                paren -= 1
            elif op == "[":
                bracket += 1
            elif op == "]":
                bracket -= 1
            elif op == "{":
                brace += 1
            elif op == "}":
                brace -= 1
            elif op == separator and paren == 0 and bracket == 0 and brace == 0:
                parts.append(tokens[start:index])
                start = index + 1
    parts.append(tokens[start:])
    return parts


def _eval_class_tokens(tokens: list[dict]) -> list[frozenset[str]]:
    if not tokens:
        return [frozenset()]
    while tokens and _is_op(tokens[0], "("):
        close = _matching_token(tokens, 0, "(", ")")
        if close is None or close != len(tokens) - 1:
            break
        tokens = tokens[1:-1]
        if not tokens:
            return [frozenset()]

    question = _find_top_level_op(tokens, "?")
    if question is not None:
        colon = _find_matching_colon(tokens, question + 1)
        if colon is not None:
            return _dedupe_outcomes(
                _eval_class_tokens(tokens[question + 1 : colon])
                + _eval_class_tokens(tokens[colon + 1 :])
            )

    or_index = _find_top_level_op(tokens, "||")
    if or_index is not None:
        return _dedupe_outcomes(
            _eval_class_tokens(tokens[:or_index])
            + _eval_class_tokens(tokens[or_index + 1 :])
        )

    and_index = _find_top_level_op(tokens, "&&")
    if and_index is not None:
        left = _eval_class_tokens(tokens[:and_index])
        right = _eval_class_tokens(tokens[and_index + 1 :])
        return _dedupe_outcomes([frozenset()] + _combine_outcomes([left, right]))

    if len(tokens) == 1:
        token = tokens[0]
        if token.get("kind") == "string":
            return [frozenset(str(token["value"]).split())]
        if token.get("kind") == "template":
            outcomes = [frozenset()]
            for kind, payload in token["parts"]:
                if kind == "text":
                    additions = frozenset(str(payload).split())
                    outcomes = [outcome | additions for outcome in outcomes]
                else:
                    outcomes = _combine_outcomes([outcomes, _eval_class_tokens(payload)])
            return _dedupe_outcomes(outcomes)
        return [frozenset()]

    # Function calls such as cn(...) / clsx(...): combine all argument outcomes.
    call_open = _find_top_level_op(tokens, "(")
    if call_open is not None and tokens[0].get("kind") == "ident":
        call_close = _matching_token(tokens, call_open, "(", ")")
        if call_close == len(tokens) - 1:
            args = _split_top_level(tokens[call_open + 1 : call_close], ",")
            if args:
                return _combine_outcomes([_eval_class_tokens(arg) for arg in args])
            return [frozenset()]

    plus_index = _find_top_level_op(tokens, "+")
    if plus_index is not None:
        return _combine_outcomes(
            [
                _eval_class_tokens(tokens[:plus_index]),
                _eval_class_tokens(tokens[plus_index + 1 :]),
            ]
        )

    literal_groups: list[list[frozenset[str]]] = []
    for token in tokens:
        if token.get("kind") == "string":
            literal_groups.append([frozenset(str(token["value"]).split())])
        elif token.get("kind") == "template":
            literal_groups.append(_eval_class_tokens([token]))
    if literal_groups:
        return _combine_outcomes(literal_groups)
    return [frozenset()]


def _has_bare_ds_btn(outcomes: list[frozenset[str]]) -> bool:
    return any(
        "ds-btn" in outcome and not (outcome & VISUAL_BTN_VARIANTS)
        for outcome in outcomes
    )


def test_no_button_uses_bare_ds_btn_without_variant():
    bare: list[str] = []
    for path in _source_files():
        if path.suffix != ".tsx":
            continue
        text = _clean_source(path)
        for match in re.finditer(r"\bclassName\s*=", text):
            i = match.end()
            while i < len(text) and text[i] in " \t\r\n":
                i += 1
            if i >= len(text):
                continue
            if text[i] in "\"'":
                quote = text[i]
                j = i + 1
                while j < len(text):
                    if text[j] == "\\":
                        j += 2
                        continue
                    if text[j] == quote:
                        break
                    j += 1
                outcomes = [frozenset(text[i + 1 : j].split())]
            elif text[i] == "{":
                close_index = _find_matching_brace(text, i)
                expr = text[i + 1 : close_index]
                outcomes = _eval_class_tokens(_tokenize_class_expr(expr))
            else:
                continue
            if _has_bare_ds_btn(outcomes):
                line = text[:match.start()].count("\n") + 1
                bare.append(f"{path.relative_to(BACKTESTER)}:{line}")
    assert not bare, (
        "bare ds-btn className without a visual variant "
        f"({', '.join(sorted(VISUAL_BTN_VARIANTS))}): "
        + ", ".join(bare)
    )


def test_class_name_visual_variant_branch_analysis_catches_ternary_bare_branch():
    bare_ternary = _eval_class_tokens(
        _tokenize_class_expr('cond ? "ds-btn ds-btn--primary" : "ds-btn"')
    )
    assert _has_bare_ds_btn(bare_ternary)

    size_only = _eval_class_tokens(
        _tokenize_class_expr('"ds-btn ds-btn--sm ds-btn--pill"')
    )
    assert _has_bare_ds_btn(size_only)

    template_variants = _eval_class_tokens(
        _tokenize_class_expr(
            '`ds-btn ds-btn--sm ${cond ? "ds-btn--primary" : "ds-btn--secondary"}`'
        )
    )
    assert not _has_bare_ds_btn(template_variants)

    conditional_extra = _eval_class_tokens(
        _tokenize_class_expr('cn("ds-btn ds-btn--secondary", cond && "ds-btn--primary")')
    )
    assert not _has_bare_ds_btn(conditional_extra)
