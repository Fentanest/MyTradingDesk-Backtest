#!/usr/bin/env python3
"""Build a machine-readable TR registry from examples_llm source files.

Track 9 keeps field-level parameter corrections in ``param_overrides``. Full
``params`` replacement was rejected because a later upstream parameter could
be silently hidden by a frozen override list.
"""

from __future__ import annotations

import argparse
import ast
import json
import re
from collections import Counter
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import yaml

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES_ROOT = ROOT / "examples_llm"
DEFAULT_OUTPUT = ROOT / "tr_registry.json"
DEFAULT_OVERRIDES = ROOT / "tr_registry.overrides.yaml"
HEADER_RE = re.compile(
    r"#\s*\[(?P<category_label>[^\]]+)\]\s*(?:(?P<section>[^>\n]+)\s*>\s*)?"
    r"(?P<title>[^\[\n]+?)(?:\[(?P<doc_id>[^\]]+)\])?\s*$",
    re.MULTILINE,
)


@dataclass
class ParsedModule:
    key: str
    payload: dict[str, Any]


def iter_example_files() -> list[Path]:
    files: list[Path] = []
    for category_dir in sorted(EXAMPLES_ROOT.iterdir()):
        if not category_dir.is_dir():
            continue
        for api_dir in sorted(category_dir.iterdir()):
            if not api_dir.is_dir():
                continue
            candidate = api_dir / f"{api_dir.name}.py"
            if candidate.exists():
                files.append(candidate)
    return files


def first_public_function(module: ast.Module) -> ast.FunctionDef | None:
    for node in module.body:
        if isinstance(node, ast.FunctionDef) and not node.name.startswith("_"):
            return node
    return None


def collect_constants(module: ast.Module) -> dict[str, Any]:
    constants: dict[str, Any] = {}
    for node in module.body:
        if isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name):
                    try:
                        constants[target.id] = ast.literal_eval(node.value)
                    except Exception:
                        continue
    return constants


def infer_method(tree: ast.Module, source: str) -> tuple[str, str]:
    if "ka.data_fetch(" in source:
        return "WS", "websocket"
    if re.search(r"requests\.post\(", source):
        return "POST", "rest"
    if re.search(r"requests\.get\(", source):
        return "GET", "rest"
    if re.search(r"_url_fetch\(", source):
        if re.search(r"postFlag\s*=\s*True", source):
            return "POST", "rest"
        return "GET", "rest"
    return "UNKNOWN", "unknown"


def infer_tr_ids(source: str, method: str) -> dict[str, Any]:
    real_match = re.search(r'if\s+env_dv\s*==\s*"real"\s*:\s*[\r\n]+\s*tr_id\s*=\s*"([^"]+)"', source)
    paper_match = re.search(r'elif\s+env_dv\s*==\s*"demo"\s*:\s*[\r\n]+\s*tr_id\s*=\s*"([^"]+)"', source)
    if real_match or paper_match:
        real = real_match.group(1) if real_match else None
        paper = paper_match.group(1) if paper_match else real
        return {"real": real, "paper": paper, "paper_inferred": False}

    values = list(dict.fromkeys(re.findall(r'\btr_id\s*=\s*"([^"]+)"', source)))
    if not values:
        return {"real": None, "paper": None, "paper_inferred": False}

    real = values[0]
    paper = real
    paper_inferred = False

    if len(values) >= 2:
        real = values[0]
        paper = values[1]
    elif method == "POST" and real[:1] in {"T", "J", "C"}:
        paper = "V" + real[1:]
        paper_inferred = True

    return {"real": real, "paper": paper, "paper_inferred": paper_inferred}


def extract_header(source: str) -> dict[str, str | None]:
    for match in HEADER_RE.finditer(source):
        category_label = match.group("category_label")
        if category_label == "인증" or match.group("title"):
            return {
                "category_label": category_label.strip() if category_label else None,
                "section": match.group("section").strip() if match.group("section") else None,
                "title": match.group("title").strip() if match.group("title") else None,
                "kis_doc_id": match.group("doc_id").strip() if match.group("doc_id") else None,
            }
    return {
        "category_label": None,
        "section": None,
        "title": None,
        "kis_doc_id": None,
    }


def extract_columns(func: ast.FunctionDef) -> list[str]:
    for node in ast.walk(func):
        if isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name) and target.id == "columns":
                    try:
                        value = ast.literal_eval(node.value)
                    except Exception:
                        return []
                    if isinstance(value, list):
                        return [str(item) for item in value]
    return []


def extract_response_keys(source: str) -> list[str]:
    keys = set(re.findall(r"getBody\(\)\.(output\d*)", source))
    if "response.json()" in source:
        keys.add("response_json")
    if not keys and "msg, columns" in source:
        keys.add("message")
    return sorted(keys)


def extract_params(func: ast.FunctionDef) -> list[dict[str, Any]]:
    params: dict[str, dict[str, Any]] = {}

    arg_defaults: dict[str, Any] = {}
    positional = list(func.args.args)
    defaults = list(func.args.defaults)
    default_offset = len(positional) - len(defaults)
    for index, arg in enumerate(positional):
        entry = {"name": arg.arg, "required": index < default_offset}
        if index >= default_offset:
            try:
                entry["default"] = ast.literal_eval(defaults[index - default_offset])
            except Exception:
                entry["default"] = None
        arg_defaults[arg.arg] = entry.get("default")

    for node in ast.walk(func):
        if isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name) and target.id == "params" and isinstance(node.value, ast.Dict):
                    for key_node, value_node in zip(node.value.keys, node.value.values):
                        if not isinstance(key_node, ast.Constant) or not isinstance(key_node.value, str):
                            continue
                        params[key_node.value] = {
                            "name": key_node.value,
                            "source": render_expr(value_node),
                            "required": infer_required(value_node, arg_defaults),
                        }
                if (
                    isinstance(target, ast.Subscript)
                    and isinstance(target.value, ast.Name)
                    and target.value.id == "params"
                ):
                    key = literal_string(target.slice)
                    if not key:
                        continue
                    params[key] = {
                        "name": key,
                        "source": render_expr(node.value),
                        "required": infer_required(node.value, arg_defaults),
                    }

    if params:
        return list(params.values())

    return [
        {
            "name": arg.arg,
            "source": arg.arg,
            "required": arg.arg not in {"self", "cls"},
        }
        for arg in positional
        if arg.arg not in {"self", "cls"}
    ]


def infer_required(node: ast.AST, arg_defaults: dict[str, Any]) -> bool:
    if isinstance(node, ast.Name):
        return node.id not in arg_defaults or arg_defaults[node.id] is None
    return False


def render_expr(node: ast.AST) -> str:
    if isinstance(node, ast.Name):
        return node.id
    if isinstance(node, ast.Constant):
        return repr(node.value)
    try:
        return ast.unparse(node)
    except Exception:
        return node.__class__.__name__


def literal_string(node: ast.AST) -> str | None:
    try:
        value = ast.literal_eval(node)
    except Exception:
        return None
    return value if isinstance(value, str) else None


def supports_paging(source: str) -> bool:
    return "tr_cont" in source and ("getHeader().tr_cont" in source or 'tr_cont in ["M", "F"]' in source)


def infer_stream_kind(
    protocol: str,
    title: str | None,
    section: str | None,
    slug: str,
    tr_id: str | None,
) -> str:
    if protocol != "websocket":
        return "other"

    normalized_title = (title or "").lower()
    normalized_section = (section or "").lower()
    normalized_slug = (slug or "").lower()
    normalized_tr_id = (tr_id or "").upper()
    normalized_context = f"{normalized_title} {normalized_slug} {normalized_section}"
    normalized_slug_words = normalized_slug.replace("_", " ").replace("-", " ")
    combined_context = f"{normalized_context} {normalized_slug_words}"

    if (
        "통보" in normalized_context
        or "notice" in combined_context
        or "ccnl_notice" in normalized_slug
        or normalized_tr_id.endswith("CNI0")
        or normalized_tr_id.endswith("C2C0")
        or normalized_tr_id.endswith("C1C0")
    ):
        return "notice"

    if (
        "예상체결" in normalized_context
        or "expected" in combined_context
        or "exp_ccnl" in normalized_slug
        or normalized_tr_id.endswith("ANC0")
        or normalized_tr_id.endswith("OAC0")
    ):
        return "expected_trade"

    if (
        "프로그램" in normalized_context
        or "program" in combined_context
        or normalized_tr_id.endswith("PGM0")
    ):
        return "program_trade"

    if (
        ("market" in normalized_context and "status" in normalized_context)
        or "market_status" in normalized_slug
        or normalized_tr_id.endswith("MKO0")
    ):
        return "market_status"

    if (
        "회원" in normalized_context
        or "member" in combined_context
        or normalized_tr_id.endswith("MBC0")
    ):
        return "member"

    if normalized_tr_id.endswith("NAV0") or " nav" in normalized_context:
        return "nav"

    if (
        "호가" in normalized_context
        or "asking" in combined_context
        or normalized_tr_id.endswith("ASP0")
        or normalized_tr_id.endswith("ASP1")
        or normalized_tr_id.endswith("OAA0")
    ):
        return "asking"

    if (
        "체결" in normalized_context
        or "ccnl" in combined_context
        or normalized_tr_id.endswith("CNT0")
        or normalized_tr_id.endswith("OUP0")
    ):
        return "trade"

    return "other"


def infer_owner(protocol: str, section: str | None, method: str, tr_ids: dict[str, Any]) -> str:
    if protocol == "websocket":
        return "rust-engine"
    if section == "주문/계좌" and method == "POST":
        return "rust-engine"
    real = tr_ids.get("real") or ""
    if method == "POST" or real.endswith("U"):
        return "rust-engine"
    return "go-gateway"


def parse_example(path: Path) -> ParsedModule:
    source = path.read_text(encoding="utf-8")
    tree = ast.parse(source, filename=str(path))
    func = first_public_function(tree)
    if func is None:
        raise ValueError(f"no public function found in {path}")

    constants = collect_constants(tree)
    header = extract_header(source)
    method, protocol = infer_method(tree, source)
    tr_ids = infer_tr_ids(source, method)
    category = path.parent.parent.name
    slug = path.parent.name
    key = f"{category}.{slug}"

    payload: dict[str, Any] = {
        "key": key,
        "category": category,
        "slug": slug,
        "function": func.name,
        "protocol": protocol,
        "method": method,
        "title": header["title"] or slug,
        "section": header["section"],
        "category_label": header["category_label"],
        "kis_doc_id": header["kis_doc_id"],
        "api_url": constants.get("API_URL"),
        "tr_id": tr_ids,
        "params": extract_params(func),
        "response_output_keys": extract_response_keys(source),
        "columns": extract_columns(func),
        "supports_paging": supports_paging(source),
        "stream_kind": infer_stream_kind(
            protocol,
            header["title"],
            header["section"],
            slug,
            tr_ids.get("real"),
        ),
        "owner": infer_owner(protocol, header["section"], method, tr_ids),
        "source": {
            "file": str(path.relative_to(ROOT)),
            "function": func.name,
        },
    }
    return ParsedModule(key=key, payload=payload)


def load_overrides(path: Path) -> dict[str, Any]:
    if not path.exists():
        return {}
    data = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
    if not isinstance(data, dict):
        raise ValueError(f"override file must contain a mapping: {path}")
    return data


def deep_merge(base: dict[str, Any], override: dict[str, Any]) -> dict[str, Any]:
    merged = dict(base)
    for key, value in override.items():
        if isinstance(value, dict) and isinstance(merged.get(key), dict):
            merged[key] = deep_merge(merged[key], value)
        else:
            merged[key] = value
    return merged


def apply_override(base: dict[str, Any], override: dict[str, Any]) -> dict[str, Any]:
    override_fields = dict(override)
    param_overrides = override_fields.pop("param_overrides", {})
    if not isinstance(param_overrides, dict):
        raise TypeError("param_overrides must contain a mapping")

    merged = deep_merge(base, override_fields)
    if not param_overrides:
        return merged

    params = merged.get("params")
    if not isinstance(params, list):
        raise TypeError("param_overrides requires a params list")
    remaining = set(param_overrides)
    patched_params: list[dict[str, Any]] = []
    for param in params:
        if not isinstance(param, dict):
            raise TypeError("params entries must be mappings")
        name = param.get("name")
        patch = param_overrides.get(name)
        if patch is None:
            patched_params.append(param)
            continue
        if not isinstance(patch, dict):
            raise TypeError(f"param_overrides.{name} must contain a mapping")
        patched_params.append(deep_merge(param, patch))
        remaining.discard(name)
    if remaining:
        unknown = ", ".join(sorted(str(name) for name in remaining))
        raise ValueError(f"param_overrides references unknown params: {unknown}")
    merged["params"] = patched_params
    return merged


def build_registry(overrides: dict[str, Any]) -> dict[str, Any]:
    registry: dict[str, Any] = {}
    for path in iter_example_files():
        parsed = parse_example(path)
        payload = parsed.payload
        if parsed.key in overrides:
            payload = apply_override(payload, overrides[parsed.key])
        registry[parsed.key] = payload
    return dict(sorted(registry.items()))


def build_summary(registry: dict[str, Any]) -> dict[str, Any]:
    by_category = Counter(entry["category"] for entry in registry.values())
    by_protocol = Counter(entry["protocol"] for entry in registry.values())
    by_owner = Counter(entry["owner"] for entry in registry.values())
    by_stream_kind = Counter(entry.get("stream_kind", "other") for entry in registry.values())
    return {
        "total": len(registry),
        "by_category": dict(sorted(by_category.items())),
        "by_protocol": dict(sorted(by_protocol.items())),
        "by_owner": dict(sorted(by_owner.items())),
        "by_stream_kind": dict(sorted(by_stream_kind.items())),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--overrides", type=Path, default=DEFAULT_OVERRIDES)
    parser.add_argument("--pretty", action="store_true")
    args = parser.parse_args()

    overrides = load_overrides(args.overrides)
    registry = build_registry(overrides)
    summary = build_summary(registry)

    payload = {
        "_meta": {
            "generated_from": str(EXAMPLES_ROOT.relative_to(ROOT)),
            "overrides": str(args.overrides.relative_to(ROOT)) if args.overrides.exists() else None,
            "summary": summary,
        },
        "entries": registry,
    }

    args.output.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None) + "\n",
        encoding="utf-8",
    )

    print(
        f"Generated {summary['total']} TR entries -> {args.output.relative_to(ROOT)} "
        f"(REST={summary['by_protocol'].get('rest', 0)}, WS={summary['by_protocol'].get('websocket', 0)})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
