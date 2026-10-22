"""Strategy MCP tools — 4 tools.

list_presets, get_preset_yaml, validate_yaml, list_indicators
"""

from __future__ import annotations

import logging
import os
from typing import Any, Dict, List, Optional

import requests

from kis_mcp.schemas import success_response, error_response
from kis_mcp.strategy_runtime import (
    list_preset_summaries,
    render_preset_yaml,
    validate_yaml_content,
)

logger = logging.getLogger(__name__)


def _api_base_url() -> str:
    return os.environ.get(
        "TRADING_API_GATEWAY_URL",
        os.environ.get("KIS_API_BASE_URL", f"http://127.0.0.1:{os.environ.get('API_GATEWAY_PORT', '3097')}"),
    ).rstrip("/")


def _trade_mode() -> str:
    return "prod"


def _api_timeout() -> float:
    raw = os.environ.get("KIS_API_TIMEOUT", "30")
    try:
        return float(raw)
    except ValueError:
        return 30.0


def list_presets() -> dict:
    """10개 프리셋 전략 목록과 파라미터 정의를 반환합니다.

    Returns:
        10개 전략 목록 — id, name, category, description, tags, params
    """
    try:
        strategies = list_preset_summaries()
        return success_response(strategies)
    except Exception as exc:
        logger.exception("list_presets 실패")
        return error_response(str(exc))


def get_preset_yaml(
    strategy_id: str,
    param_overrides: Optional[Dict[str, Any]] = None,
) -> dict:
    """프리셋 전략을 .kis.yaml 문자열로 반환합니다.

    Args:
        strategy_id: 전략 ID (예: "sma_crossover", "momentum")
        param_overrides: 파라미터 오버라이드 (예: {"period": 21, "oversold": 25})

    Returns:
        .kis.yaml 포맷 문자열
    """
    try:
        overrides = param_overrides or {}
        yaml_str = render_preset_yaml(strategy_id, overrides)
        return success_response({"strategy_id": strategy_id, "yaml": yaml_str})
    except ValueError as exc:
        return error_response(
            str(exc), details={"available": [s["id"] for s in list_preset_summaries()]}
        )
    except Exception as exc:
        logger.exception("get_preset_yaml 실패")
        return error_response(str(exc))


def validate_yaml(yaml_content: str) -> dict:
    """YAML 전략 문자열의 유효성을 검증합니다.

    Args:
        yaml_content: .kis.yaml 포맷 문자열

    Returns:
        검증 결과 — valid(bool), errors(list), warnings(list)
    """
    try:
        errors = validate_yaml_content(yaml_content)
        if errors:
            return success_response({"valid": False, "errors": errors, "warnings": []})

        return success_response({"valid": True, "errors": [], "warnings": []})
    except Exception as exc:
        logger.exception("validate_yaml 실패")
        return error_response(str(exc))


def list_indicators() -> dict:
    """지원하는 런타임 지표 목록과 파라미터 정의를 반환합니다.

    Returns:
        지표 목록 — id, name, description, params, runtime
    """
    try:
        response = requests.get(
            f"{_api_base_url()}/api/strategies/indicators",
            headers={"X-Trade-Mode": _trade_mode()},
            timeout=_api_timeout(),
        )
        response.raise_for_status()
        payload = response.json()
        indicators: List[Dict[str, Any]] = []
        for info in payload.get("indicators", []):
            indicators.append(
                {
                    "id": info.get("name"),
                    "name": info.get("label") or info.get("name"),
                    "description": info.get("description") or "",
                    "params": info.get("params") or [],
                    "runtime": "rust",
                    "outputs": info.get("outputs") or ["value"],
                }
            )
        return success_response(indicators)
    except Exception as exc:
        logger.exception("list_indicators 실패")
        fallback = [
            {
                "id": "ma",
                "name": "이동평균",
                "description": "",
                "params": ["period"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "ema",
                "name": "지수이동평균",
                "description": "",
                "params": ["period"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "rsi",
                "name": "RSI",
                "description": "",
                "params": ["period"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "macd",
                "name": "MACD",
                "description": "",
                "params": ["fast", "slow", "signal"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "bb_upper",
                "name": "볼린저 상단",
                "description": "",
                "params": ["period", "std"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "bb_lower",
                "name": "볼린저 하단",
                "description": "",
                "params": ["period", "std"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "atr",
                "name": "ATR",
                "description": "",
                "params": ["period"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "adx",
                "name": "ADX",
                "description": "",
                "params": ["period"],
                "runtime": "rust",
                "outputs": ["value"],
            },
            {
                "id": "stoch_k",
                "name": "스토캐스틱 %K",
                "description": "",
                "params": ["period"],
                "runtime": "rust",
                "outputs": ["value"],
            },
        ]
        return success_response(
            fallback,
            message=f"원격 지표 카탈로그 조회 실패, 런타임 기본 지표로 대체: {exc}",
        )
