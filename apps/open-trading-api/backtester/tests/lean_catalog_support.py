"""Parse the UI strategy catalog (frontend-shared constants.ts) for LEAN smoke tests."""
from __future__ import annotations

import copy
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
CONSTANTS_TS = ROOT / "apps/open-trading-api/frontend-shared/src/strategy/constants.ts"


class _JsLiteralParser:
    """Minimal parser for the JS object/array literals used by constants.ts."""

    def __init__(self, text: str, symbols: dict | None = None):
        self.text = text
        self.index = 0
        self.symbols = symbols or {}

    def _skip(self) -> None:
        while self.index < len(self.text):
            ch = self.text[self.index]
            if ch.isspace():
                self.index += 1
            elif self.text.startswith("//", self.index):
                end = self.text.find("\n", self.index)
                self.index = len(self.text) if end < 0 else end + 1
            elif self.text.startswith("/*", self.index):
                end = self.text.find("*/", self.index + 2)
                if end < 0:
                    raise ValueError("unterminated block comment")
                self.index = end + 2
            else:
                break

    def parse(self):
        self._skip()
        value = self._value()
        self._skip()
        if self.index != len(self.text):
            raise ValueError(f"unexpected trailing input at {self.index}: {self.text[self.index:self.index + 40]!r}")
        return value

    def _value(self):
        self._skip()
        if self.index >= len(self.text):
            raise ValueError("unexpected end of input")
        ch = self.text[self.index]
        if ch == "{":
            value = self._object()
        elif ch == "[":
            value = self._array()
        elif ch in "\"'":
            value = self._string()
        elif ch.isdigit() or (ch in "+-" and self.index + 1 < len(self.text) and self.text[self.index + 1].isdigit()):
            value = self._number()
        elif ch.isalpha() or ch in "_$":
            ident = self._identifier()
            if ident == "true":
                value = True
            elif ident == "false":
                value = False
            elif ident == "null":
                value = None
            elif ident in self.symbols:
                value = copy.deepcopy(self.symbols[ident])
            else:
                raise ValueError(f"unsupported identifier {ident!r}")
        else:
            raise ValueError(f"unexpected character {ch!r} at {self.index}")
        self._skip()
        if self.text.startswith("as", self.index) and not (
            self.index + 2 < len(self.text) and (self.text[self.index + 2].isalnum() or self.text[self.index + 2] == "_")
        ):
            match = re.match(r"as\s+const\b", self.text[self.index:])
            if match:
                self.index += match.end()
        return value

    def _identifier(self) -> str:
        start = self.index
        while self.index < len(self.text) and (self.text[self.index].isalnum() or self.text[self.index] in "_$"):
            self.index += 1
        return self.text[start:self.index]

    def _string(self) -> str:
        quote = self.text[self.index]
        self.index += 1
        out = []
        while self.index < len(self.text):
            ch = self.text[self.index]
            self.index += 1
            if ch == quote:
                return "".join(out)
            if ch == "\\":
                if self.index >= len(self.text):
                    raise ValueError("unterminated escape")
                esc = self.text[self.index]
                self.index += 1
                out.append({"n": "\n", "r": "\r", "t": "\t", "\\": "\\", "'": "'", '"': '"'}.get(esc, esc))
            else:
                out.append(ch)
        raise ValueError("unterminated string")

    def _number(self):
        start = self.index
        while self.index < len(self.text) and (self.text[self.index].isdigit() or self.text[self.index] in ".+-eE"):
            self.index += 1
        raw = self.text[start:self.index]
        return float(raw) if any(c in raw for c in ".eE") else int(raw)

    def _object(self) -> dict:
        self.index += 1
        out = {}
        while True:
            self._skip()
            if self.index >= len(self.text):
                raise ValueError("unterminated object")
            if self.text[self.index] == "}":
                self.index += 1
                return out
            if self.text[self.index] in "\"'":
                key = self._string()
            else:
                key = self._identifier()
            self._skip()
            if self.text[self.index] != ":":
                raise ValueError(f"expected ':' after key {key!r} at {self.index}")
            self.index += 1
            out[key] = self._value()
            self._skip()
            if self.index < len(self.text) and self.text[self.index] == ",":
                self.index += 1
                continue
            if self.index < len(self.text) and self.text[self.index] == "}":
                continue
            raise ValueError(f"expected ',' or '}}' at {self.index}")

    def _array(self) -> list:
        self.index += 1
        out = []
        while True:
            self._skip()
            if self.index >= len(self.text):
                raise ValueError("unterminated array")
            if self.text[self.index] == "]":
                self.index += 1
                return out
            out.append(self._value())
            self._skip()
            if self.index < len(self.text) and self.text[self.index] == ",":
                self.index += 1
                continue
            if self.index < len(self.text) and self.text[self.index] == "]":
                continue
            raise ValueError(f"expected ',' or ']' at {self.index}")


def _balanced_literal(text: str, start: int, opener: str, closer: str) -> str:
    depth, index, quote = 0, start, None
    while index < len(text):
        ch = text[index]
        if quote:
            if ch == "\\":
                index += 1
            elif ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
        elif text.startswith("//", index):
            end = text.find("\n", index)
            index = len(text) if end < 0 else end
        elif text.startswith("/*", index):
            end = text.find("*/", index + 2)
            if end < 0:
                raise ValueError("unterminated block comment")
            index = end + 1
        elif ch == opener:
            depth += 1
        elif ch == closer:
            depth -= 1
            if depth == 0:
                return text[start:index + 1]
        index += 1
    raise ValueError(f"unterminated literal starting at {start}")


def _slice_array(text: str, start_marker: str) -> str:
    start = text.index(start_marker)
    equals = text.index("=", start)
    bracket = text.index("[", equals)
    return _balanced_literal(text, bracket, "[", "]")


def load_ui_indicators() -> list[dict]:
    text = CONSTANTS_TS.read_text(encoding="utf-8")
    obj_start = text.index("const INDICATOR_SOURCE_PARAM")
    brace = text.index("{", obj_start)
    source_param = _JsLiteralParser(_balanced_literal(text, brace, "{", "}")).parse()
    array_text = _slice_array(text, "const INDICATOR_CATALOG")
    return _JsLiteralParser(array_text, {"INDICATOR_SOURCE_PARAM": source_param}).parse()


def load_ui_candlesticks() -> list[dict]:
    text = CONSTANTS_TS.read_text(encoding="utf-8")
    array_text = _slice_array(text, "export const CANDLESTICK_PATTERNS")
    return _JsLiteralParser(array_text).parse()


_INDICATORS = None
_CANDLESTICKS = None


def ui_indicators() -> list[dict]:
    global _INDICATORS
    if _INDICATORS is None:
        _INDICATORS = load_ui_indicators()
    return _INDICATORS


def ui_candlesticks() -> list[dict]:
    global _CANDLESTICKS
    if _CANDLESTICKS is None:
        _CANDLESTICKS = load_ui_candlesticks()
    return _CANDLESTICKS


def ui_indicator_params(definition: dict) -> dict:
    return {
        param["name"]: param["default"]
        for param in definition.get("params", [])
        if "default" in param
    }
