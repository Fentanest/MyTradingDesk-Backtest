"""Lightweight strategy/template helpers for the Go + Lean runtime.

This module intentionally avoids importing the legacy ``kis_backtest`` package.
The repository source of truth for preset strategies remains
``backtester/templates``, while deployed containers may override that with
``BACKTEST_TEMPLATE_DIR`` or ``DATA_ROOT/templates``.
"""

from __future__ import annotations

from dataclasses import dataclass
import re
import os
from pathlib import Path
from typing import Any, Dict, List, Mapping

import yaml

BUNDLED_TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates"


@dataclass(frozen=True)
class StrategyTemplateSummary:
    strategy_id: str
    name: str
    description: str
    category: str
    tags: List[str]
    params: List[Dict[str, Any]]

    def to_dict(self) -> Dict[str, Any]:
        return {
            "id": self.strategy_id,
            "name": self.name,
            "description": self.description,
            "category": self.category,
            "tags": self.tags,
            "params": self.params,
        }


def template_dirs() -> List[Path]:
    candidates = []
    explicit = os.environ.get("BACKTEST_TEMPLATE_DIR", "").strip()
    if explicit:
        candidates.append(Path(explicit).expanduser())
    data_root = os.environ.get("DATA_ROOT", "").strip()
    if data_root:
        candidates.append(Path(data_root).expanduser() / "templates")
    candidates.append(BUNDLED_TEMPLATES_DIR)

    seen: set[Path] = set()
    existing: List[Path] = []
    for candidate in candidates:
        if candidate in seen:
            continue
        seen.add(candidate)
        if candidate.exists():
            existing.append(candidate)
    return existing or [candidates[0]]


def templates_dir() -> Path:
    return template_dirs()[0]


def available_strategy_ids() -> List[str]:
    strategy_ids = {
        path.stem.removesuffix(".kis")
        for templates_root in template_dirs()
        for path in templates_root.glob("*.kis.yaml")
    }
    return sorted(strategy_ids)


def list_preset_summaries() -> List[Dict[str, Any]]:
    return [get_preset_summary(strategy_id).to_dict() for strategy_id in available_strategy_ids()]


def get_preset_summary(strategy_id: str) -> StrategyTemplateSummary:
    doc = load_preset_doc(strategy_id)
    metadata = _expect_mapping(doc.get("metadata"), "metadata")
    strategy = _expect_mapping(doc.get("strategy"), "strategy")
    raw_params = _expect_mapping(strategy.get("params", {}), "strategy.params")

    params: List[Dict[str, Any]] = []
    for name, value in raw_params.items():
        param = _expect_mapping(value, f"strategy.params.{name}")
        params.append(
            {
                "name": name,
                "label": str(param.get("label") or name),
                "min": _as_number(param.get("min"), 0),
                "max": _as_number(param.get("max"), 0),
                "default": _as_number(param.get("default"), 0),
                "step": _as_number(param.get("step"), 1),
                "type": str(param.get("type") or "number"),
                "description": str(param.get("description") or ""),
            }
        )

    tags = metadata.get("tags")
    normalized_tags = [str(tag) for tag in tags] if isinstance(tags, list) else []

    return StrategyTemplateSummary(
        strategy_id=str(strategy.get("id") or strategy_id),
        name=str(metadata.get("name") or strategy_id),
        description=str(metadata.get("description") or ""),
        category=str(strategy.get("category") or ""),
        tags=normalized_tags,
        params=params,
    )


_STRATEGY_ID_RE = re.compile(r"^[A-Za-z0-9_-]+$")


def template_path(strategy_id: str) -> Path:
    if not isinstance(strategy_id, str) or not _STRATEGY_ID_RE.fullmatch(strategy_id):
        raise ValueError("잘못된 전략 ID입니다.")
    for templates_root in template_dirs():
        candidate = templates_root / f"{strategy_id}.kis.yaml"
        if not candidate.resolve().is_relative_to(templates_root.resolve()):
            raise ValueError("잘못된 전략 ID입니다.")
        if candidate.exists():
            return candidate
    raise ValueError(f"전략 '{strategy_id}'를 찾을 수 없습니다.")


def load_preset_doc(strategy_id: str) -> Dict[str, Any]:
    path = template_path(strategy_id)
    return parse_yaml_document(path.read_text(encoding="utf-8"))


# Rust 엔진(`optimization.rs`)의 화이트리스트와 같다. 미지 키는 조용히 무시하지 않고 거절한다.
_RISK_PERCENT_BLOCKS = {
    "risk.stop_loss_pct": "stop_loss",
    "risk.take_profit_pct": "take_profit",
    "risk.trailing_stop_pct": "trailing_stop",
    "risk.break_even_pct": "break_even",
}
_RISK_PROFIT_PROTECT = {
    "risk.profit_protect.activation_profit_pct": "activation_profit_pct",
    "risk.profit_protect.protect_profit_pct": "protect_profit_pct",
}
_RISK_MAX_DAILY_BUYS = "risk.max_daily_buys_per_symbol"


def _is_risk_key(key: str) -> bool:
    return isinstance(key, str) and key.strip().startswith("risk.")


def apply_risk_overrides(doc: Dict[str, Any], overrides: Mapping[str, Any]) -> None:
    """`risk.*` 점 표기 오버라이드를 문서의 `risk` 블록에 반영한다. 미지 키·잘못된 값은 ValueError."""
    risk = doc.get("risk")
    if risk is None:
        risk = {}
        doc["risk"] = risk
    risk = _expect_mapping(risk, "risk")
    for raw_key, value in overrides.items():
        key = raw_key.strip()
        if key == _RISK_MAX_DAILY_BUYS:
            if isinstance(value, bool) or not isinstance(value, int) or value < 0:
                raise ValueError(f"{key}: 0 이상의 정수를 입력해 주세요.")
            risk["max_daily_buys_per_symbol"] = value
            continue
        if isinstance(value, bool) or not isinstance(value, (int, float)) or value != value or value in (float("inf"), float("-inf")):
            raise ValueError(f"{key}: 숫자를 입력해 주세요.")
        if key in _RISK_PERCENT_BLOCKS:
            block = _expect_mapping(risk.setdefault(_RISK_PERCENT_BLOCKS[key], {}), key)
            block["enabled"] = True
            block["percent"] = value
        elif key in _RISK_PROFIT_PROTECT:
            block = _expect_mapping(risk.setdefault("profit_protect", {}), key)
            block["enabled"] = True
            block[_RISK_PROFIT_PROTECT[key]] = value
        else:
            raise ValueError(
                f"지원하지 않는 위험 관리 항목입니다: {key}. 허용: "
                + ", ".join(sorted([*_RISK_PERCENT_BLOCKS, *_RISK_PROFIT_PROTECT, _RISK_MAX_DAILY_BUYS]))
            )


def render_preset_yaml(
    strategy_id: str,
    param_overrides: Mapping[str, Any] | None = None,
) -> str:
    doc = load_preset_doc(strategy_id)
    overrides = dict(param_overrides or {})
    risk_overrides = {k: overrides.pop(k) for k in list(overrides) if _is_risk_key(k)}
    strategy = _expect_mapping(doc.get("strategy"), "strategy")
    params = _expect_mapping(strategy.get("params", {}), "strategy.params")

    unknown = sorted(set(overrides) - set(params))
    if unknown:
        raise ValueError(f"알 수 없는 파라미터: {', '.join(unknown)}")

    for name, override in overrides.items():
        param = _expect_mapping(params[name], f"strategy.params.{name}")
        param["default"] = override
    if risk_overrides:
        apply_risk_overrides(doc, risk_overrides)

    return yaml.safe_dump(doc, allow_unicode=True, sort_keys=False)


def parse_strategy_name(yaml_content: str) -> str:
    doc = parse_yaml_document(yaml_content)
    metadata = _expect_mapping(doc.get("metadata"), "metadata")
    strategy = _expect_mapping(doc.get("strategy"), "strategy")
    return str(metadata.get("name") or strategy.get("id") or "Strategy")


def validate_yaml_content(yaml_content: str) -> List[str]:
    try:
        doc = parse_yaml_document(yaml_content)
    except ValueError as exc:
        return [str(exc)]

    errors: List[str] = []
    metadata = doc.get("metadata")
    strategy = doc.get("strategy")
    if not isinstance(metadata, dict):
        errors.append("metadata 섹션이 필요합니다.")
    elif not str(metadata.get("name") or "").strip():
        errors.append("metadata.name 이 필요합니다.")

    if not isinstance(strategy, dict):
        errors.append("strategy 섹션이 필요합니다.")
        return errors

    if not str(strategy.get("id") or "").strip():
        errors.append("strategy.id 가 필요합니다.")

    params = strategy.get("params", {})
    if params is None:
        params = {}
    if not isinstance(params, dict):
        errors.append("strategy.params 는 객체여야 합니다.")
        params = {}

    declared_params = set(params)
    missing_params = sorted(_iter_param_refs(doc) - declared_params)
    for name in missing_params:
        errors.append(f"정의되지 않은 파라미터 참조: ${name}")

    indicators = strategy.get("indicators", [])
    if indicators is not None and not isinstance(indicators, list):
        errors.append("strategy.indicators 는 배열이어야 합니다.")
    elif isinstance(indicators, list):
        for index, indicator in enumerate(indicators):
            if not isinstance(indicator, dict):
                errors.append(f"strategy.indicators[{index}] 는 객체여야 합니다.")
                continue
            if not str(indicator.get("id") or "").strip():
                errors.append(f"strategy.indicators[{index}].id 가 필요합니다.")

    return errors


def parse_yaml_document(yaml_content: str) -> Dict[str, Any]:
    try:
        raw = yaml.safe_load(yaml_content)
    except yaml.YAMLError as exc:
        raise ValueError(f"YAML 파싱 실패: {exc}") from exc
    if not isinstance(raw, dict):
        raise ValueError("루트 YAML 문서는 객체여야 합니다.")
    return raw


def _iter_param_refs(value: Any) -> set[str]:
    refs: set[str] = set()
    if isinstance(value, dict):
        for nested in value.values():
            refs.update(_iter_param_refs(nested))
    elif isinstance(value, list):
        for nested in value:
            refs.update(_iter_param_refs(nested))
    elif isinstance(value, str) and value.startswith("$") and len(value) > 1:
        refs.add(value[len("$params."):] if value.startswith("$params.") else value[1:])
    return refs


def _expect_mapping(value: Any, label: str) -> Dict[str, Any]:
    if value is None:
        return {}
    if not isinstance(value, dict):
        raise ValueError(f"{label} 는 객체여야 합니다.")
    return value


def _as_number(value: Any, default: float) -> float:
    if isinstance(value, bool):
        return float(default)
    if isinstance(value, (int, float)):
        return float(value)
    try:
        return float(value)
    except (TypeError, ValueError):
        return float(default)
