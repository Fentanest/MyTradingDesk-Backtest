"""Indicator Parameter Validator.

Lean에서 지표가 정확히 동작하도록 파라미터를 검증합니다.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Dict, List, Optional, Tuple

from kis_backtest.core.indicator import INDICATOR_REGISTRY, IndicatorInfo
from kis_backtest.core.candlestick import CANDLESTICK_REGISTRY


@dataclass
class ValidationError:
    """검증 에러"""
    indicator_id: str
    param_name: str
    message: str
    expected: Any = None
    actual: Any = None


@dataclass
class ValidationResult:
    """검증 결과"""
    is_valid: bool
    errors: List[ValidationError]
    warnings: List[str]
    
    def raise_if_invalid(self) -> None:
        """에러가 있으면 예외 발생"""
        if not self.is_valid:
            error_msgs = [
                f"{e.indicator_id}.{e.param_name}: {e.message}"
                for e in self.errors
            ]
            raise ValueError("INDICATOR_PARAMETER_INVALID: 지표 파라미터 검증 실패:\n" + "\n".join(error_msgs))


class IndicatorValidator:
    """지표 파라미터 검증기
    
    Lean 호환성을 위한 파라미터 검증:
    1. 필수 파라미터 존재 여부
    2. 파라미터 타입 검증
    3. 파라미터 값 범위 검증
    """
    
    # 파라미터별 검증 규칙
    PARAM_RULES: Dict[str, Dict[str, Any]] = {
        "period": {
            "type": int,
            "min": 1,
            "max": 1000,
            "description": "기간 (1~1000)",
        },
        "fast": {
            "type": int,
            "min": 1,
            "max": 500,
            "description": "빠른 기간 (1~500)",
        },
        "slow": {
            "type": int,
            "min": 1,
            "max": 500,
            "description": "느린 기간 (1~500)",
        },
        "signal": {
            "type": int,
            "min": 1,
            "max": 100,
            "description": "시그널 기간 (1~100)",
        },
        "k_period": {
            "type": int,
            "min": 1,
            "max": 100,
            "description": "%K 기간 (1~100)",
        },
        "d_period": {
            "type": int,
            "min": 1,
            "max": 100,
            "description": "%D 기간 (1~100)",
        },
        "smooth_k": {
            "type": int,
            "min": 1,
            "max": 50,
            "description": "%K 평활 기간 (1~50, 1=Fast)",
        },
        "pivot_span": {
            "type": int,
            "min": 1,
            "max": 20,
            "description": "pivot 판정 좌우 확인 봉 수 (1~20)",
        },
        "std": {
            "type": float,
            "min": 0.1,
            "max": 10.0,
            "description": "표준편차 배수 (0.1~10.0)",
        },
        "multiplier": {
            "type": float,
            "min": 0.1,
            "max": 10.0,
            "description": "배수 (0.1~10.0)",
        },
        "direction": {
            "type": str,
            "allowed": ["up", "down"],
            "description": "방향 (up 또는 down)",
        },
        "lookback_bars": {
            "type": int,
            "min": 1,
            "max": 500,
            "description": "조회 봉 수 (1~500)",
        },
        "offset_bars": {
            "type": int,
            "min": 1,
            "max": 50,
            "description": "제외할 최근 완료 봉 수 (1~50)",
        },
        "opening_bars": {
            "type": int,
            "min": 1,
            "max": 60,
            "description": "시초 범위를 구성할 초기 봉 수 (1~60)",
        },
        "allow_entry_after_hhmm": {
            "type": int,
            "min": 0,
            "max": 2359,
            "description": "신규 진입 허용 시작 시각 HHMM (0은 미사용)",
        },
        "allow_entry_before_hhmm": {
            "type": int,
            "min": 0,
            "max": 2359,
            "description": "신규 진입 허용 마감 시각 HHMM (0은 미사용)",
        },
        "force_exit_at_hhmm": {
            "type": int,
            "min": 0,
            "max": 2359,
            "description": "강제 청산 시각 HHMM (0은 미사용)",
        },
        "allow_overnight": {
            "type": int,
            "min": 0,
            "max": 1,
            "description": "오버나잇 허용 여부 (0 또는 1)",
        },
        "bull_floor": {
            "type": float,
            "min": 0.0,
            "max": 100.0,
            "description": "강세 레짐 하단 RSI 기준 (0~100)",
        },
        "bear_ceiling": {
            "type": float,
            "min": 0.0,
            "max": 100.0,
            "description": "약세 레짐 상단 RSI 기준 (0~100)",
        },
        "regime_lookback": {
            "type": int,
            "min": 1,
            "max": 100,
            "description": "레짐 판정 최근 RSI 확인 봉 수 (1~100)",
        },
        "base_trail_pct": {
            "type": float,
            "min": 0.01,
            "max": 99.99,
            "description": "일반 구간 trailing 비율 (0.01~99.99)",
        },
        "bull_trail_pct": {
            "type": float,
            "min": 0.01,
            "max": 99.99,
            "description": "강세 보호 구간 trailing 비율 (0.01~99.99)",
        },
        "overheat_rsi": {
            "type": float,
            "min": 0.0,
            "max": 100.0,
            "description": "과열 청산 허용 RSI 기준 (0~100)",
        },
        "slope_lookback": {
            "type": int,
            "min": 1,
            "max": 50,
            "description": "EMA 기울기 비교 봉 수 (1~50)",
        },
        "atr_long_period": {
            "type": int,
            "min": 2,
            "max": 200,
            "description": "장기 ATR 기간 (2~200)",
        },
        "min_atr_ratio": {
            "type": float,
            "min": 0.1,
            "max": 10.0,
            "description": "단기 ATR / 장기 ATR 최소 비율 (0.1~10.0)",
        },
        "min_volume_ratio": {
            "type": float,
            "min": 0.1,
            "max": 20.0,
            "description": "거래량 확장 최소 비율 (0.1~20.0)",
        },
        "min_score": {
            "type": float,
            "min": 0.0,
            "max": 4.0,
            "description": "슈퍼사이클 활성 최소 점수 (0~4)",
        },
        "group_bars": {
            "type": int,
            "min": 1,
            "max": 30,
            "description": "상위 봉으로 묶을 하위 봉 개수 (1~30)",
        },
        "pullback_pct": {
            "type": float,
            "min": 0.01,
            "max": 99.99,
            "description": "고점 대비 하락 비율 (0.01~99.99)",
        },
        "rebound_pct": {
            "type": float,
            "min": 0.01,
            "max": 99.99,
            "description": "저점 대비 상승 비율 (0.01~99.99)",
        },
        "anchor_side": {
            "type": str,
            "allowed": ["high", "low"],
            "description": "기준 측 (high 또는 low)",
        },
        "anchor_percent": {
            "type": float,
            "min": 0.01,
            "max": 99.99,
            "description": "기준 측 퍼센트 (0.01~99.99)",
        },
        "other_side_mode": {
            "type": str,
            "allowed": ["ratio", "absolute"],
            "description": "반대 측 계산 방식 (ratio 또는 absolute)",
        },
        "other_side_percent": {
            "type": float,
            "min": 0.01,
            "max": 99.99,
            "description": "반대 측 절대 퍼센트 (0.01~99.99)",
        },
        "other_side_ratio": {
            "type": float,
            "min": 0.01,
            "max": 10.0,
            "description": "반대 측 비례값 (0.01~10.0)",
        },
        "fast_period": {
            "type": int,
            "min": 1,
            "max": 500,
            "description": "빠른 이동평균 기간 (1~500)",
        },
        "slow_period": {
            "type": int,
            "min": 1,
            "max": 500,
            "description": "느린 이동평균 기간 (1~500)",
        },
        "breakout_pct": {
            "type": float,
            "min": 0.01,
            "max": 99.99,
            "description": "돌파 진입선 상승 비율 (0.01~99.99)",
        },
    }
    
    # Lean 특수 규칙 (2026-01-30 테스트 결과 반영)
    LEAN_SPECIAL_RULES: Dict[str, Dict[str, Any]] = {
        "aroon": {
            # AroonOscillator(upPeriod, downPeriod) - 두 파라미터 필요
            "params": ["up_period", "down_period"],
            "init_template": "AroonOscillator({up_period}, {down_period})",
            "warning": "AroonOscillator는 up_period와 down_period 두 파라미터가 필요합니다.",
        },
        "stochastic": {
            # Stochastic(k_period, slowing, d_period)
            "params": ["k_period", "d_period", "smooth_k"],
            "init_template": "Stochastic({k_period}, {smooth_k}, {d_period})",
            "warning": "Stochastic은 smooth_k=1(Fast)이 기본값입니다.",
        },
        "ichimoku": {
            # IchimokuKinkoHyo(tenkan, kijun, senkou_a, senkou_b, chikou)
            "params": ["tenkan", "kijun", "senkou_b"],
            "init_template": "IchimokuKinkoHyo({tenkan}, {kijun}, {kijun}, {senkou_b}, {kijun})",
            "warning": "Ichimoku는 5개 파라미터가 필요하며, senkou_a=kijun, chikou=kijun로 기본 설정됩니다.",
        },
        "supertrend": {
            # SuperTrend(period, multiplier, MovingAverageType)
            "params": ["period", "multiplier"],
            "init_template": "SuperTrend({period}, {multiplier}, MovingAverageType.Wilders)",
            "warning": "SuperTrend은 MovingAverageType.Wilders를 사용합니다.",
        },
        "consecutive": {
            # 커스텀 지표 - 연속 상승/하락 일수
            "params": ["direction"],
            "init_template": "0",  # 단순 카운터로 초기화
            "warning": "consecutive는 커스텀 로직이 필요합니다. direction='up' 또는 'down'.",
            "is_custom": True,
        },
        "disparity": {
            "params": ["period"],
            "init_template": "SimpleMovingAverage({period})",
            "warning": "disparity는 SMA 기반 커스텀 계산입니다.",
            "is_custom": True,
        },
        "volatility_ind": {
            "params": ["period"],
            "init_template": "StandardDeviation({period})",
            "warning": "volatility_ind는 일간 수익률 기반 커스텀 계산입니다.",
            "is_custom": True,
        },
        "change": {
            "params": [],
            "init_template": "0",
            "warning": "change는 전일대비 등락률 커스텀 계산입니다.",
            "is_custom": True,
        },
        "volume_sma": {
            "params": ["period"],
            "init_template": "float('nan')",
            "warning": "volume_sma는 최근 거래량 평균을 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "volume_ema": {
            "params": ["period"],
            "init_template": "float('nan')",
            "warning": "volume_ema는 거래량 지수이동평균(SMA 시드)을 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "turnover": {
            "params": ["period"],
            "init_template": "float('nan')",
            "warning": "turnover는 종가×거래량(period>1이면 SMA)을 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "volume_ratio": {
            "params": ["period", "offset_bars"],
            "init_template": "float('nan')",
            "warning": "volume_ratio는 기준 봉 거래량과 직전 평균 거래량 비율을 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "volume_spike": {
            "params": ["period", "threshold_ratio"],
            "init_template": "float('nan')",
            "warning": "volume_spike는 현재 봉 거래량이 직전 평균 거래량 대비 일정 배수 이상인지 판정하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "range_compression": {
            "params": ["window_bars", "baseline_window_bars", "offset_bars"],
            "init_template": "float('nan')",
            "warning": "range_compression은 최근 짧은 박스 폭이 직전 더 긴 박스 폭 대비 얼마나 줄었는지 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "opening_range": {
            "params": ["opening_bars"],
            "init_template": "{'high': float('nan'), 'low': float('nan'), 'mid': float('nan'), 'range_pct': float('nan')}",
            "warning": "opening_range는 세션 첫 N개 봉의 고저 범위를 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "time_window_guard": {
            "params": ["allow_entry_after_hhmm", "allow_entry_before_hhmm", "force_exit_at_hhmm", "allow_overnight"],
            "init_template": "{'allow_entry': float('nan'), 'force_exit': float('nan'), 'overnight_allowed': float('nan')}",
            "warning": "time_window_guard는 HHMM 신규 진입 창, 강제 청산 시각, 오버나잇 허용 여부를 함께 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "rsi_regime": {
            "params": ["period", "lookback_bars", "bull_floor", "bear_ceiling"],
            "init_template": "{'bull': float('nan'), 'bear': float('nan')}",
            "warning": "rsi_regime는 최근 RSI 구간의 bull/bear regime을 판정하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "macd_divergence": {
            "params": ["fast", "slow", "signal", "pivot_span", "lookback_bars"],
            "init_template": "{'bull': float('nan'), 'bear': float('nan')}",
            "warning": "macd_divergence는 최근 price pivot과 MACD line의 divergence를 판정하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "rsi_divergence": {
            "params": ["period", "pivot_span", "lookback_bars"],
            "init_template": "{'bull': float('nan'), 'bear': float('nan')}",
            "warning": "rsi_divergence는 최근 price pivot과 RSI pivot의 divergence를 판정하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "stochastic_divergence": {
            "params": ["k_period", "d_period", "pivot_span", "lookback_bars"],
            "init_template": "{'bull': float('nan'), 'bear': float('nan')}",
            "warning": "stochastic_divergence는 최근 price pivot과 Stochastic %D pivot의 divergence를 판정하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "adaptive_exit": {
            "params": [
                "lookback_bars",
                "offset_bars",
                "trend_period",
                "rsi_period",
                "regime_lookback",
                "bull_floor",
                "base_trail_pct",
                "bull_trail_pct",
                "overheat_rsi",
            ],
            "init_template": "{'trail_level': float('nan'), 'inhibit_exit': float('nan'), 'allow_exit': float('nan'), 'overheat_exit': float('nan'), 'bull_mode': float('nan'), 'trail_pct': float('nan')}",
            "warning": "adaptive_exit는 RSI bull regime과 추세 EMA를 이용해 동적 trailing level과 청산 억제 신호를 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "supercycle_regime": {
            "params": [
                "trend_period",
                "slope_lookback",
                "rsi_period",
                "regime_lookback",
                "bull_floor",
                "atr_period",
                "atr_long_period",
                "min_atr_ratio",
                "volume_period",
                "min_volume_ratio",
                "min_score",
            ],
            "init_template": "{'active': float('nan'), 'score': float('nan')}",
            "warning": "supercycle_regime은 RSI bull regime, EMA slope, ATR expansion, volume ratio를 합쳐 강추세 점수를 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "higher_tf_ema": {
            "params": ["group_bars", "period"],
            "init_template": "float('nan')",
            "warning": "higher_tf_ema는 상위 봉으로 묶은 종가 기준 EMA를 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "higher_tf_rsi_regime": {
            "params": ["group_bars", "period", "lookback_bars", "bull_floor", "bear_ceiling"],
            "init_template": "{'bull': float('nan'), 'bear': float('nan')}",
            "warning": "higher_tf_rsi_regime은 상위 봉으로 묶은 종가 기준 RSI bull/bear regime을 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "returns": {
            "params": ["period"],
            "init_template": "RateOfChangePercent({period})",
            "warning": "returns는 RateOfChangePercent 기반입니다.",
            "is_custom": True,
        },
        "highest_high": {
            "params": ["lookback_bars", "offset_bars"],
            "init_template": "float('nan')",
            "warning": "highest_high는 최근 완료 봉 고가 기준 커스텀 계산입니다.",
            "is_custom": True,
        },
        "lowest_low": {
            "params": ["lookback_bars", "offset_bars"],
            "init_template": "float('nan')",
            "warning": "lowest_low는 최근 완료 봉 저가 기준 커스텀 계산입니다.",
            "is_custom": True,
        },
        "high_pullback_level": {
            "params": ["lookback_bars", "offset_bars", "pullback_pct"],
            "init_template": "float('nan')",
            "warning": "high_pullback_level은 최근 최고가 기준 커스텀 계산입니다.",
            "is_custom": True,
        },
        "low_rebound_level": {
            "params": ["lookback_bars", "offset_bars", "rebound_pct"],
            "init_template": "float('nan')",
            "warning": "low_rebound_level은 최근 최저가 기준 커스텀 계산입니다.",
            "is_custom": True,
        },
        "recent_extrema_band": {
            "params": [
                "lookback_bars",
                "offset_bars",
                "anchor_side",
                "anchor_percent",
                "other_side_mode",
                "other_side_percent",
                "other_side_ratio",
            ],
            "init_template": "{'high_ref': float('nan'), 'low_ref': float('nan'), 'high_trigger': float('nan'), 'low_trigger': float('nan')}",
            "warning": "recent_extrema_band는 최근 고저점 기반 커스텀 계산입니다.",
            "is_custom": True,
        },
        "high_breakout_level": {
            "params": ["lookback_bars", "offset_bars", "breakout_pct"],
            "init_template": "float('nan')",
            "warning": "high_breakout_level은 직전 최고가 기준 커스텀 계산입니다.",
            "is_custom": True,
        },
        "ma_gap_pct": {
            "params": ["fast_period", "slow_period", "lookback_bars"],
            "init_template": "{{'gap_pct': float('nan'), 'change_pct': float('nan')}}",
            "warning": "ma_gap_pct는 두 SMA 이격률과 최근 N봉 변화량을 계산하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "price_source": {
            "params": [],
            "init_template": "{{'close': float('nan'), 'open': float('nan'), 'high': float('nan'), 'low': float('nan'), 'volume': float('nan'), 'change': float('nan')}}",
            "warning": "price_source는 현재 봉의 OHLCV 필드를 그대로 노출하는 커스텀 지표입니다.",
            "is_custom": True,
        },
        "foreign_net_buy": {
            "params": ["period"],
            "init_template": "{{'value': float('nan'), 'qty': float('nan'), 'consecutive_days': float('nan')}}",
            "warning": "foreign_net_buy는 LEAN 직접 코드젠에서는 수급 원천이 없어 NaN으로 유지됩니다.",
            "is_custom": True,
        },
        "inst_net_buy": {
            "params": ["period"],
            "init_template": "{{'value': float('nan'), 'qty': float('nan'), 'consecutive_days': float('nan')}}",
            "warning": "inst_net_buy는 LEAN 직접 코드젠에서는 수급 원천이 없어 NaN으로 유지됩니다.",
            "is_custom": True,
        },
        "retail_net_buy": {
            "params": ["period"],
            "init_template": "{{'value': float('nan'), 'qty': float('nan'), 'consecutive_days': float('nan')}}",
            "warning": "retail_net_buy는 LEAN 직접 코드젠에서는 수급 원천이 없어 NaN으로 유지됩니다.",
            "is_custom": True,
        },
    }
    
    # `source`(입력 원천)를 받는 단일 계열 지표. Rust `indicator_map::SOURCE_CAPABLE_INDICATORS` 외에
    # LEAN `maximum`/`minimum`도 `source`(close/high·low)를 지원한다.
    SOURCE_CAPABLE_INDICATORS = (
        "sma", "ma", "ema", "dema", "tema", "hma", "kama", "alma", "lwma", "trima",
        "t3", "zlema", "wma", "vidya", "rsi", "roc", "momentum", "std", "variance", "bollinger",
        "maximum", "minimum",
    )
    SOURCE_VALUE_RULES = {
        "maximum": ("close", "high"),
        "minimum": ("close", "low"),
    }
    BUILTIN_SOURCES = ("close", "open", "high", "low", "volume", "hl2", "hlc3", "ohlc4")

    @classmethod
    def allowed_param_keys(cls, indicator_id: str) -> set:
        """등록부·특수 규칙·초기화 템플릿이 실제로 읽는 파라미터 키 전체."""
        import re

        keys: set = set()
        info = INDICATOR_REGISTRY.get(indicator_id)
        if info is not None:
            keys.update(info.params)
            for template in (info.init_template, info.value_template or "", *info.outputs.values()):
                keys.update(re.findall(r"\{(\w+)\}", template))
            keys.discard("name")
        special = cls.LEAN_SPECIAL_RULES.get(indicator_id, {})
        keys.update(special.get("params", []))
        keys.update(re.findall(r"\{(\w+)\}", special.get("init_template", "")))
        if indicator_id in cls.SOURCE_CAPABLE_INDICATORS:
            keys.add("source")
        return keys

    @classmethod
    def resolve_params(cls, indicator_id: str, params: dict[str, Any]) -> dict[str, Any]:
        """Reuse existing custom-generator defaults verified against Rust.

        General templates and differing defaults still require explicit values.
        """
        if indicator_id == 'beta':
            return {**params,
                    'period': params.get('period', 252),
                    }
        if indicator_id == 'alpha':
            return {**params,
                    'period': params.get('period', 252),
                    }
        if indicator_id in ('maximum', 'minimum'):
            return {**params,
                    'source': params.get('source', 'close'),
                    }
        if indicator_id == 'ma_gap_pct':
            return {**params,
                    'fast_period': params.get('fast_period', 60),
                    'slow_period': params.get('slow_period', 120),
                    'lookback_bars': params.get('lookback_bars', 5),
                    }
        if indicator_id == 'high_breakout_level':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 20),
                    'offset_bars': params.get('offset_bars', 1),
                    'breakout_pct': params.get('breakout_pct', 1.0),
                    }
        if indicator_id in ('foreign_net_buy', 'inst_net_buy', 'retail_net_buy'):
            return {**params,
                    'period': params.get('period', 1),
                    }
        if indicator_id == 'highest_high':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 20),
                    'offset_bars': params.get('offset_bars', 1),
                    }
        if indicator_id == 'stochastic':
            return {**params,
                    'smooth_k': params.get('smooth_k', 1),
                    }
        if indicator_id == 'volume_sma':
            return {**params,
                    'period': params.get('period', 20),
                    }
        if indicator_id == 'volume_ema':
            return {**params,
                    'period': params.get('period', 20),
                    }
        if indicator_id == 'turnover':
            return {**params,
                    'period': params.get('period', 1),
                    }
        if indicator_id == 'volume_ratio':
            return {**params,
                    'period': params.get('period', 5),
                    'offset_bars': params.get('offset_bars', 1),
                    }
        if indicator_id == 'volume_spike':
            return {**params,
                    'period': params.get('period', 5),
                    'threshold_ratio': params.get('threshold_ratio', 2.0),
                    }
        if indicator_id == 'ema_distance_pct':
            return {**params,
                    'period': params.get('period', 20),
                    }
        if indicator_id == 'range_compression':
            return {**params,
                    'window_bars': params.get('window_bars', 4),
                    'baseline_window_bars': params.get('baseline_window_bars', 12),
                    'offset_bars': params.get('offset_bars', 1),
                    }
        if indicator_id == 'lower_high_count':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 5),
                    'offset_bars': params.get('offset_bars', 1),
                    }
        if indicator_id == 'higher_low_count':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 5),
                    'offset_bars': params.get('offset_bars', 1),
                    }
        if indicator_id == 'opening_range':
            return {**params,
                    'opening_bars': params.get('opening_bars', 1),
                    }
        if indicator_id == 'rsi_regime':
            return {**params,
                    'period': params.get('period', 14),
                    'lookback_bars': params.get('lookback_bars', 10),
                    'bull_floor': params.get('bull_floor', 40.0),
                    'bear_ceiling': params.get('bear_ceiling', 60.0),
                    }
        if indicator_id == 'macd_divergence':
            return {**params,
                    'fast': params.get('fast', 12),
                    'slow': params.get('slow', 26),
                    'signal': params.get('signal', 9),
                    'lookback_bars': params.get('lookback_bars', 20),
                    'pivot_span': params.get('pivot_span', 3),
                    }
        if indicator_id == 'rsi_divergence':
            return {**params,
                    'period': params.get('period', 14),
                    'lookback_bars': params.get('lookback_bars', 20),
                    'pivot_span': params.get('pivot_span', 3),
                    }
        if indicator_id == 'stochastic_divergence':
            return {**params,
                    'k_period': params.get('k_period', 14),
                    'd_period': params.get('d_period', 3),
                    'lookback_bars': params.get('lookback_bars', 20),
                    'pivot_span': params.get('pivot_span', 3),
                    }
        if indicator_id == 'atr_trailing_stop':
            return {**params,
                    'atr_period': params.get('atr_period', 14),
                    'lookback_bars': params.get('lookback_bars', 20),
                    'offset_bars': params.get('offset_bars', 1),
                    'multiplier': params.get('multiplier', 2.5),
                    }
        if indicator_id == 'supercycle_regime':
            return {**params,
                    'trend_period': params.get('trend_period', 20),
                    'rsi_period': params.get('rsi_period', 14),
                    'regime_lookback': params.get('regime_lookback', 10),
                    'atr_period': params.get('atr_period', 14),
                    'atr_long_period': params.get('atr_long_period', 28),
                    'volume_period': params.get('volume_period', 5),
                    'slope_lookback': params.get('slope_lookback', 3),
                    'bull_floor': params.get('bull_floor', 40.0),
                    'min_atr_ratio': params.get('min_atr_ratio', 1.05),
                    'min_volume_ratio': params.get('min_volume_ratio', 1.2),
                    'min_score': params.get('min_score', 3.0),
                    }
        if indicator_id == 'higher_tf_ema':
            return {**params,
                    'group_bars': params.get('group_bars', 5),
                    'period': params.get('period', 20),
                    }
        if indicator_id == 'higher_tf_rsi_regime':
            return {**params,
                    'group_bars': params.get('group_bars', 5),
                    'period': params.get('period', 14),
                    'lookback_bars': params.get('lookback_bars', 10),
                    'bull_floor': params.get('bull_floor', 40.0),
                    'bear_ceiling': params.get('bear_ceiling', 60.0),
                    }
        if indicator_id == 'lowest_low':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 20),
                    'offset_bars': params.get('offset_bars', 1),
                    }
        if indicator_id == 'high_pullback_level':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 20),
                    'offset_bars': params.get('offset_bars', 1),
                    'pullback_pct': params.get('pullback_pct', 10.0),
                    }
        if indicator_id == 'low_rebound_level':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 20),
                    'offset_bars': params.get('offset_bars', 1),
                    'rebound_pct': params.get('rebound_pct', 10.0),
                    }
        if indicator_id == 'recent_extrema_band':
            return {**params,
                    'lookback_bars': params.get('lookback_bars', 20),
                    'offset_bars': params.get('offset_bars', 1),
                    'anchor_side': params.get('anchor_side', 'high'),
                    'anchor_percent': params.get('anchor_percent', 10.0),
                    'other_side_mode': params.get('other_side_mode', 'ratio'),
                    'other_side_percent': params.get('other_side_percent', 5.0),
                    'other_side_ratio': params.get('other_side_ratio', 0.5),
                    }
        if indicator_id == 'consecutive':
            return {**params,
                    'direction': params.get('direction', 'up'),
                    }
        if indicator_id == 'disparity':
            return {**params,
                    'period': params.get('period', 20),
                    }
        if indicator_id == 'volatility_ind':
            return {**params,
                    'period': params.get('period', 10),
                    }
        return dict(params)

    @classmethod
    def validate(
        cls,
        indicator_id: str,
        params: Dict[str, Any],
    ) -> ValidationResult:
        """지표 파라미터 검증
        
        Args:
            indicator_id: 지표 ID
            params: 파라미터 딕셔너리
        
        Returns:
            ValidationResult
        """
        errors: List[ValidationError] = []
        warnings: List[str] = []
        
        # 1. 지표 존재 확인
        indicator_info = INDICATOR_REGISTRY.get(indicator_id)
        is_candlestick = indicator_id in CANDLESTICK_REGISTRY

        if indicator_info is None and not is_candlestick:
            # 지원하지 않는 지표
            errors.append(ValidationError(
                indicator_id=indicator_id,
                param_name="",
                message=f"지원하지 않는 지표입니다. 지원 지표: {list(INDICATOR_REGISTRY.keys())}",
            ))
            return ValidationResult(is_valid=False, errors=errors, warnings=warnings)

        # 캔들스틱 패턴은 파라미터 없이 유효
        if is_candlestick:
            return ValidationResult(is_valid=True, errors=[], warnings=[])
        
        params = cls.resolve_params(indicator_id, params)

        # 1b. 정의되지 않은 키(오타)는 기본값으로 조용히 대체하지 않고 거절한다.
        allowed_keys = cls.allowed_param_keys(indicator_id)
        for key in params:
            if key not in allowed_keys:
                errors.append(ValidationError(
                    indicator_id=indicator_id,
                    param_name=key,
                    message=(
                        f"UNKNOWN_EXECUTION_KEY: 지표 '{indicator_id}'에 정의되지 않은 파라미터 "
                        f"'{key}'입니다 (허용: {', '.join(sorted(allowed_keys)) or '없음'})"
                    ),
                ))
        if errors:
            return ValidationResult(is_valid=False, errors=errors, warnings=warnings)
        if 'source' in params and (not isinstance(params['source'], str) or not params['source'].strip()):
            errors.append(ValidationError(
                indicator_id=indicator_id,
                param_name='source',
                message=(
                    f"INDICATOR_PARAMETER_INVALID: 지표 '{indicator_id}' 파라미터 'source' 값이 올바르지 않습니다 "
                    "(비어 있지 않은 문자열이 필요합니다)"
                ),
            ))
        allowed_sources = cls.SOURCE_VALUE_RULES.get(indicator_id)
        if allowed_sources is not None and 'source' in params:
            source_value = params['source']
            if isinstance(source_value, str) and source_value.strip() and source_value.strip() not in allowed_sources:
                errors.append(ValidationError(
                    indicator_id=indicator_id,
                    param_name='source',
                    message=(
                        f"INDICATOR_PARAMETER_INVALID: 지표 '{indicator_id}' 파라미터 'source'는 "
                        f"{list(allowed_sources)} 중 하나여야 합니다 (받음: {source_value!r})"
                    ),
                    expected=str(list(allowed_sources)),
                    actual=source_value,
                ))

        # 2. Defaults absent from the verified generator still require a value.
        required_params = indicator_info.params
        for param_name in required_params:
            if param_name not in params:
                errors.append(ValidationError(
                    indicator_id=indicator_id,
                    param_name=param_name,
                    message=f"필수 파라미터 '{param_name}'이(가) 없습니다.",
                ))
        
        # 3. 파라미터 타입 및 범위 검증
        for param_name, param_value in params.items():
            if param_name in cls.PARAM_RULES:
                rule = cls.PARAM_RULES[param_name]
                
                # 타입 검증
                expected_type = rule["type"]
                numeric_rule = expected_type in (int, float)
                is_bool_ok = param_name == "allow_overnight"
                if (
                    param_value is None
                    or (numeric_rule and isinstance(param_value, bool) and not is_bool_ok)
                    or (numeric_rule and isinstance(param_value, float) and param_value != param_value)
                    or not isinstance(param_value, (expected_type, int if expected_type == float else type(None)))
                ):
                    errors.append(ValidationError(
                        indicator_id=indicator_id,
                        param_name=param_name,
                        message=(
                            f"INDICATOR_PARAMETER_INVALID: 지표 '{indicator_id}' 파라미터 '{param_name}' 값이 올바르지 않습니다 "
                            f"({'숫자' if numeric_rule else '문자열'}가 필요합니다: {expected_type.__name__} 예상, "
                            f"{type(param_value).__name__} 받음)"
                        ),
                        expected=expected_type.__name__,
                        actual=type(param_value).__name__,
                    ))
                    continue
                
                # 범위 검증
                min_val = rule.get("min")
                max_val = rule.get("max")
                
                if min_val is not None and param_value < min_val:
                    errors.append(ValidationError(
                        indicator_id=indicator_id,
                        param_name=param_name,
                        message=f"값이 너무 작습니다. 최소: {min_val}",
                        expected=f">= {min_val}",
                        actual=param_value,
                    ))
                
                if max_val is not None and param_value > max_val:
                    errors.append(ValidationError(
                        indicator_id=indicator_id,
                        param_name=param_name,
                        message=f"값이 너무 큽니다. 최대: {max_val}",
                        expected=f"<= {max_val}",
                        actual=param_value,
                    ))
                
                # 허용값 검증 (string 타입용)
                allowed = rule.get("allowed")
                if allowed is not None and param_value not in allowed:
                    errors.append(ValidationError(
                        indicator_id=indicator_id,
                        param_name=param_name,
                        message=f"허용되지 않는 값: {param_value}. 허용값: {allowed}",
                        expected=str(allowed),
                        actual=param_value,
                    ))
        
        # 4. Lean 특수 규칙 경고
        if indicator_id in cls.LEAN_SPECIAL_RULES:
            rule = cls.LEAN_SPECIAL_RULES[indicator_id]
            if "warning" in rule:
                warnings.append(rule["warning"])
        
        # 5. MACD fast < slow 검증
        if indicator_id == "macd":
            fast = params.get("fast", 12)
            slow = params.get("slow", 26)
            if fast >= slow:
                errors.append(ValidationError(
                    indicator_id=indicator_id,
                    param_name="fast",
                    message=f"fast({fast})는 slow({slow})보다 작아야 합니다.",
                    expected=f"fast < slow",
                    actual=f"fast={fast}, slow={slow}",
                ))
        
        is_valid = len(errors) == 0
        return ValidationResult(is_valid=is_valid, errors=errors, warnings=warnings)
    
    @classmethod
    def get_lean_init_code(
        cls,
        indicator_id: str,
        params: Dict[str, Any],
        name: str = "indicator",
    ) -> Tuple[str, int]:
        """Lean 초기화 코드 생성
        
        Args:
            indicator_id: 지표 ID
            params: 파라미터
            name: 변수명
        
        Returns:
            (초기화 코드, warmup 기간)
        """
        params = cls.resolve_params(indicator_id, params)
        # 검증
        result = cls.validate(indicator_id, params)
        result.raise_if_invalid()
        
        # 특수 규칙 확인
        if indicator_id in cls.LEAN_SPECIAL_RULES:
            rule = cls.LEAN_SPECIAL_RULES[indicator_id]
            template = rule["init_template"]
            init_code = f"{name} = {template.format(**params)}"
        else:
            # 기본 템플릿 사용
            indicator_info = INDICATOR_REGISTRY[indicator_id]
            init_code = indicator_info.init_template.format(name=name, **params)
        
        # Warmup 기간 계산
        warmup = cls._calculate_warmup(indicator_id, params)
        
        return init_code, warmup
    
    @classmethod
    def _calculate_warmup(cls, indicator_id: str, params: Dict[str, Any]) -> int:
        """Warmup 기간 계산"""
        params = cls.resolve_params(indicator_id, params)
        if indicator_id in ["sma", "ema", "rsi", "atr", "cci", "momentum", "roc", "williams_r", "maximum", "minimum", "donchian"]:
            return params.get("period", 14) + 1
        elif indicator_id == "macd":
            return params.get("slow", 26) + params.get("signal", 9)
        elif indicator_id == "bollinger":
            return params.get("period", 20) + 1
        elif indicator_id == "stochastic":
            return (
                params.get("k_period", 14)
                + params.get("smooth_k", 1) - 1
                + params.get("d_period", 3)
            )
        elif indicator_id == "session_vwap":
            return 2
        elif indicator_id == "volume_sma":
            return params['period'] + 2
        elif indicator_id in ("volume_ema", "turnover"):
            return params['period'] + 2
        elif indicator_id == "volume_ratio":
            return params['period'] + params['offset_bars'] + 2
        elif indicator_id == "volume_spike":
            return params['period'] + 2
        elif indicator_id == "ema_distance_pct":
            return params['period'] + 2
        elif indicator_id == "adx":
            return params.get("period", 14) * 2
        elif indicator_id == "supertrend":
            return params.get("period", 10) + 1
        elif indicator_id == "keltner":
            return params.get("period", 20) + 1
        elif indicator_id == "aroon":
            return max(params.get("up_period", 25), params.get("down_period", 25)) + 1
        elif indicator_id == "ichimoku":
            return params.get("senkou_b", 52) + params.get("kijun", 26)
        elif indicator_id == "consecutive":
            return 2  # 연속 카운터는 최소 2일 필요
        elif indicator_id == "opening_range":
            return params['opening_bars'] + 2
        elif indicator_id == "time_window_guard":
            return 2
        elif indicator_id == "rsi_regime":
            return params['period'] + params['lookback_bars'] + 2
        elif indicator_id == "macd_divergence":
            # Shared definition: contracts/strategy/macd-divergence-c1.json.
            length, span = int(params['lookback_bars']), int(params['pivot_span'])
            seed = max(int(params['fast']), int(params['slow'])) - 1
            context = length + max(span, seed) if length > span else max(length, 2*span+1)
            return max(context, length + seed)
        elif indicator_id == "rsi_divergence":
            return (
                params['period']
                + params['lookback_bars']
                + params['pivot_span'] * 2
                + 2
            )
        elif indicator_id == "stochastic_divergence":
            return (
                params['k_period']
                + params['d_period']
                + params['lookback_bars']
                + params['pivot_span'] * 2
                + 2
            )
        elif indicator_id == "adaptive_exit":
            return max(
                params.get("lookback_bars", 12) + params.get("offset_bars", 1) + 2,
                params.get("trend_period", 20) + 2,
                params.get("rsi_period", 14) + params.get("regime_lookback", 10) + 2,
            )
        elif indicator_id == "atr_trailing_stop":
            return max(
                params['atr_period'] + 2,
                params['lookback_bars'] + params['offset_bars'] + 2,
            )
        elif indicator_id == "supercycle_regime":
            return max(
                params['trend_period'] + params['slope_lookback'] + 2,
                params['rsi_period'] + params['regime_lookback'] + 2,
                params['atr_long_period'] + 2,
                params['volume_period'] + 3,
            )
        elif indicator_id == "higher_tf_ema":
            return params['group_bars'] * params['period'] + 2
        elif indicator_id == "higher_tf_rsi_regime":
            return (
                params['group_bars']
                * (params['period'] + params['lookback_bars'])
                + 2
            )
        elif indicator_id == "range_compression":
            return (
                params['window_bars']
                + params['baseline_window_bars']
                + params['offset_bars']
                + 2
            )
        elif indicator_id in {"lower_high_count", "higher_low_count"}:
            return params.get("lookback_bars", 5) + params.get("offset_bars", 1) + 2
        elif indicator_id in {
            "highest_high",
            "lowest_low",
            "high_pullback_level",
            "low_rebound_level",
            "high_breakout_level",
            "recent_extrema_band",
        }:
            return params.get("lookback_bars", 20) + params.get("offset_bars", 1) + 2
        elif indicator_id == "ma_gap_pct":
            return max(params['fast_period'], params['slow_period']) + params['lookback_bars'] + 2
        elif indicator_id == "price_source":
            return 2
        elif indicator_id in {"foreign_net_buy", "inst_net_buy", "retail_net_buy"}:
            return 2
        else:
            return 30  # 기본값

    @classmethod
    def validate_output(cls, indicator_id: str, output: str) -> bool:
        """지표의 output 필드 존재 여부 확인

        Args:
            indicator_id: 지표 ID
            output: 출력 필드명 (value, signal, upper, lower, ...)

        Returns:
            True if output is valid for the indicator
        """
        indicator_info = INDICATOR_REGISTRY.get(indicator_id)
        if indicator_info is None:
            return False

        # 기본 output은 "value"
        if output == "value":
            return True

        # 멀티 아웃풋 지표인 경우 outputs 딕셔너리 확인
        if indicator_info.outputs:
            return output in indicator_info.outputs

        return False

    @classmethod
    def requires_tradebar(cls, indicator_id: str) -> bool:
        """지표가 TradeBar 업데이트를 필요로 하는지 확인

        Args:
            indicator_id: 지표 ID

        Returns:
            True if indicator requires TradeBar.Update() instead of Update(DateTime, decimal)
        """
        indicator_info = INDICATOR_REGISTRY.get(indicator_id)
        if indicator_info is None:
            return False

        return indicator_info.requires_tradebar

    @classmethod
    def get_candlestick_init_code(
        cls,
        pattern_id: str,
        alias: str,
    ) -> Tuple[str, int]:
        """캔들스틱 패턴 초기화 코드 생성

        Args:
            pattern_id: 패턴 ID (marubozu, doji, engulfing, ...)
            alias: 변수명

        Returns:
            (초기화 코드, warmup 기간)

        Note:
            캔들스틱 패턴은 Lean의 CandlestickPatterns 네임스페이스를 사용합니다.
            패턴은 TradeBar로 업데이트하며, Current.Value로 신호를 읽습니다.
            - +1: 상승 신호 (bullish)
            - -1: 하락 신호 (bearish)
            - 0: 신호 없음
        """
        pattern_info = CANDLESTICK_REGISTRY.get(pattern_id)
        if pattern_info is None:
            raise ValueError(f"Unknown candlestick pattern: {pattern_id}")

        if pattern_info.lean_unsupported:
            raise ValueError(
                f"캔들스틱 패턴 '{pattern_id}' ({pattern_info.lean_class})은(는) "
                f"현재 Lean 버전에서 지원하지 않습니다. "
                f"{pattern_info.description}"
            )

        lean_class = pattern_info.lean_class
        candle_count = pattern_info.candle_count

        # Lean 초기화 코드 생성
        # CandlestickPatterns.ClassName()은 QCAlgorithm 헬퍼 메서드 (symbol 필요)
        # ClassName()은 직접 클래스 생성자 (이름만 필요)
        # 직접 클래스 생성자 사용 (from QuantConnect.Indicators.CandlestickPatterns import ClassName)
        init_code = f'{alias} = {lean_class}("{alias}")'

        if pattern_id in {"upside_tasuki_gap", "downside_tasuki_gap"}:
            direction = 1 if pattern_id == "upside_tasuki_gap" else -1
            init_code = f'{alias} = _DirectionalPattern({lean_class}("{alias}"), {direction})'

        # Warmup: 캔들 수 + 여유분
        warmup = candle_count + 5
        # LEAN 17744 a2537513: U10A constructors' Period / IsReady.
        if pattern_id in {"hammer", "hanging_man", "inverted_hammer", "shooting_star"}:
            warmup = 12
        elif pattern_id in {"doji", "dragonfly_doji", "gravestone_doji", "long_legged_doji",
                            "marubozu", "closing_marubozu", "spinning_top", "belt_hold",
                            "high_wave", "rickshaw_man"}:
            warmup = 11

        warmup = {
            "deliberation": 13, "upside_tasuki_gap": 8, "downside_tasuki_gap": 8,
            "side_by_side_white_lines": 8, "meeting_lines": 12, "opening_marubozu": 11,
            "matching_high": 7, "tweezer_top": 7, "tweezer_bottom": 7,
        }.get(pattern_id, warmup)
        return init_code, warmup
