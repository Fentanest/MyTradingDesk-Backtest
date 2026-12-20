"""Indicator definitions and registry.

Defines all supported technical indicators with their Lean class mappings.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple, Union

from kis_backtest.core.condition import Condition, CompositeCondition


@dataclass
class Indicator:
    """기술적 지표
    
    비교 연산자를 오버로딩하여 직관적인 조건 생성 가능.
    
    Attributes:
        id: 지표 식별자 (sma, ema, rsi, macd, ...)
        params: 지표 파라미터
        alias: 별칭 (자동 생성 가능)
        output: 출력값 (macd의 경우 signal, histogram 등)
    
    Example:
        sma_fast = SMA(5)
        sma_slow = SMA(20)
        condition = sma_fast > sma_slow  # Condition 객체 반환
    """
    id: str
    params: Dict[str, Any] = field(default_factory=dict)
    alias: Optional[str] = None
    output: str = "value"
    
    def __post_init__(self) -> None:
        if self.alias is None:
            # 자동 alias 생성: sma_20, rsi_14 등
            param_str = "_".join(str(v) for v in self.params.values())
            self.alias = f"{self.id}_{param_str}" if param_str else self.id
    
    # 비교 연산자 오버로딩
    def __gt__(self, other: Union[Indicator, float, int]) -> Condition:
        """Greater than (>)"""
        return Condition("greater_than", self, other)
    
    def __lt__(self, other: Union[Indicator, float, int]) -> Condition:
        """Less than (<)"""
        return Condition("less_than", self, other)
    
    def __ge__(self, other: Union[Indicator, float, int]) -> Condition:
        """Greater or equal (>=)"""
        return Condition("greater_equal", self, other)
    
    def __le__(self, other: Union[Indicator, float, int]) -> Condition:
        """Less or equal (<=)"""
        return Condition("less_equal", self, other)
    
    def __mul__(self, other: Union[float, int]) -> "ScaledIndicator":
        """곱셈 연산 (Indicator * float)
        
        Example:
            ma * 0.9  # MA의 90%
        """
        return ScaledIndicator(self, other, "mul")
    
    def __rmul__(self, other: Union[float, int]) -> "ScaledIndicator":
        """역방향 곱셈 연산 (float * Indicator)"""
        return ScaledIndicator(self, other, "mul")

    def __add__(self, other: Union[float, int]) -> "ScaledIndicator":
        """덧셈 연산 (Indicator + float)"""
        return ScaledIndicator(self, other, "add")

    def __radd__(self, other: Union[float, int]) -> "ScaledIndicator":
        """역방향 덧셈 연산 (float + Indicator)"""
        return ScaledIndicator(self, other, "add")

    def __sub__(self, other: Union[float, int]) -> "ScaledIndicator":
        """뺄셈 연산 (Indicator - float)"""
        return ScaledIndicator(self, other, "sub")
    
    def crosses_above(self, other: Union[Indicator, float]) -> Condition:
        """상향 돌파 (Cross Above)
        
        Example:
            SMA(5).crosses_above(SMA(20))  # 골든크로스
        """
        return Condition("cross_above", self, other)
    
    def crosses_below(self, other: Union[Indicator, float]) -> Condition:
        """하향 돌파 (Cross Below)
        
        Example:
            SMA(5).crosses_below(SMA(20))  # 데드크로스
        """
        return Condition("cross_below", self, other)
    
    def between(self, low: float, high: float) -> CompositeCondition:
        """범위 내 (Between)
        
        Example:
            RSI(14).between(30, 70)  # RSI가 30~70 사이
        """
        return (self >= low) & (self <= high)
    
    def to_dict(self) -> Dict[str, Any]:
        """선언적 정의로 변환"""
        return {
            "id": self.id,
            "alias": self.alias,
            "params": self.params,
            "output": self.output,
        }


@dataclass
class ScaledIndicator:
    """스케일된 지표 (Indicator * scalar, + offset 등)
    
    MA * 0.9, MA + 1000 등의 연산 결과를 표현합니다.
    
    Attributes:
        indicator: 원본 지표
        scalar: 스케일/오프셋 값
        operation: 연산 종류 ("mul", "div", "add", "sub")
    """
    indicator: Indicator
    scalar: Union[float, int]
    operation: str = "mul"
    
    def __gt__(self, other: Union[Indicator, "ScaledIndicator", float, int]) -> Condition:
        """Greater than (>)"""
        return Condition("greater_than", other, self)
    
    def __lt__(self, other: Union[Indicator, "ScaledIndicator", float, int]) -> Condition:
        """Less than (<)"""
        return Condition("less_than", other, self)
    
    def __ge__(self, other: Union[Indicator, "ScaledIndicator", float, int]) -> Condition:
        """Greater or equal (>=)"""
        return Condition("greater_equal", other, self)
    
    def __le__(self, other: Union[Indicator, "ScaledIndicator", float, int]) -> Condition:
        """Less or equal (<=)"""
        return Condition("less_equal", other, self)
    
    def to_dict(self) -> Dict[str, Any]:
        """선언적 정의로 변환"""
        return {
            "type": "scaled_indicator",
            "indicator": self.indicator.to_dict(),
            "scalar": self.scalar,
            "operation": self.operation,
        }


# ============================================================
# Indicator Registry - Lean 클래스 매핑
# ============================================================

@dataclass(frozen=True)
class IndicatorInfo:
    """지표 메타데이터

    Attributes:
        id: 지표 식별자
        name: 지표 이름
        lean_class: Lean 클래스명
        params: 파라미터 목록
        value_template: 값 접근 템플릿
        outputs: 다중 출력 템플릿
        init_template: 초기화 템플릿
        description: 설명
        requires_tradebar: TradeBar 업데이트 필요 여부
            True인 경우 Update(TradeBar)만 지원
            False인 경우 Update(DateTime, decimal) 가능
    """
    id: str
    name: str
    lean_class: str
    params: List[str]
    value_template: Optional[str]
    outputs: Dict[str, str] = field(default_factory=dict)
    init_template: str = ""
    description: str = ""
    requires_tradebar: bool = False


INDICATOR_REGISTRY: Dict[str, IndicatorInfo] = {
    # ============================================================
    # 이동평균 계열 (Moving Averages) - 14개
    # ============================================================
    "sma": IndicatorInfo(
        id="sma",
        name="Simple Moving Average",
        lean_class="SimpleMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = SimpleMovingAverage({period})",
        description="단순 이동평균",
    ),
    "ema": IndicatorInfo(
        id="ema",
        name="Exponential Moving Average",
        lean_class="ExponentialMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = ExponentialMovingAverage({period})",
        description="지수 이동평균",
    ),
    "dema": IndicatorInfo(
        id="dema",
        name="Double Exponential Moving Average",
        lean_class="DoubleExponentialMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = DoubleExponentialMovingAverage({period})",
        description="이중 지수 이동평균",
    ),
    "tema": IndicatorInfo(
        id="tema",
        name="Triple Exponential Moving Average",
        lean_class="TripleExponentialMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = TripleExponentialMovingAverage({period})",
        description="삼중 지수 이동평균",
    ),
    "hma": IndicatorInfo(
        id="hma",
        name="Hull Moving Average",
        lean_class="HullMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = HullMovingAverage({period})",
        description="헐 이동평균 (노이즈 감소)",
    ),
    "kama": IndicatorInfo(
        id="kama",
        name="Kaufman Adaptive Moving Average",
        lean_class="KaufmanAdaptiveMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = KaufmanAdaptiveMovingAverage({period})",
        description="카우프만 적응형 이동평균",
    ),
    "alma": IndicatorInfo(
        id="alma",
        name="Arnaud Legoux Moving Average",
        lean_class="ArnaudLegouxMovingAverage",
        params=["period", "sigma", "offset"],
        value_template="{name}.Current.Value",
        init_template="{name} = ArnaudLegouxMovingAverage({period}, int({sigma}), {offset})",
        description="아르노 르구 이동평균",
    ),
    "lwma": IndicatorInfo(
        id="lwma",
        name="Linear Weighted Moving Average",
        lean_class="LinearWeightedMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = LinearWeightedMovingAverage({period})",
        description="선형 가중 이동평균",
    ),
    "trima": IndicatorInfo(
        id="trima",
        name="Triangular Moving Average",
        lean_class="TriangularMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = TriangularMovingAverage({period})",
        description="삼각 이동평균",
    ),
    "t3": IndicatorInfo(
        id="t3",
        name="T3 Moving Average",
        lean_class="T3MovingAverage",
        params=["period", "volume_factor"],
        value_template="{name}.Current.Value",
        init_template="{name} = T3MovingAverage({period}, {volume_factor})",
        description="T3 이동평균",
    ),
    "zlema": IndicatorInfo(
        id="zlema",
        name="Zero Lag Exponential Moving Average",
        lean_class="ZeroLagExponentialMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = ZeroLagExponentialMovingAverage({period})",
        description="제로 래그 지수 이동평균",
    ),
    "wma": IndicatorInfo(
        id="wma",
        name="Wilder Moving Average",
        lean_class="WilderMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = WilderMovingAverage({period})",
        description="와일더 이동평균",
    ),
    "frama": IndicatorInfo(
        id="frama",
        name="Fractal Adaptive Moving Average",
        lean_class="FractalAdaptiveMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = FractalAdaptiveMovingAverage({period})",
        description="프랙탈 적응형 이동평균",
        requires_tradebar=True,
    ),
    "vidya": IndicatorInfo(
        id="vidya",
        name="Variable Index Dynamic Average",
        lean_class="VariableIndexDynamicAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = VariableIndexDynamicAverage({period})",
        description="VIDYA 이동평균",
    ),
    
    # ============================================================
    # 오실레이터 계열 (Oscillators) - 20개
    # ============================================================
    "rsi": IndicatorInfo(
        id="rsi",
        name="Relative Strength Index",
        lean_class="RelativeStrengthIndex",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = RelativeStrengthIndex({period}, MovingAverageType.Wilders)",
        description="상대강도지수",
    ),
    "stochastic": IndicatorInfo(
        id="stochastic",
        name="Stochastic Oscillator",
        lean_class="Stochastic",
        params=["k_period", "d_period", "smooth_k"],
        value_template=None,
        outputs={
            "k": "{name}.StochK.Current.Value",
            "d": "{name}.StochD.Current.Value",
        },
        init_template="{name} = Stochastic({k_period}, {smooth_k}, {d_period})",
        description="스토캐스틱 오실레이터 (Fast/Slow %K, %D — smooth_k=1 Fast, 3 Slow)",
        requires_tradebar=True,
    ),
    "stochrsi": IndicatorInfo(
        id="stochrsi",
        name="Stochastic RSI",
        lean_class="StochasticRelativeStrengthIndex",
        params=["rsi_period", "stoch_period", "k_period", "d_period"],
        value_template=None,
        outputs={
            "k": "{name}.K.Current.Value",
            "d": "{name}.D.Current.Value",
        },
        init_template="{name} = StochasticRelativeStrengthIndex({rsi_period}, {stoch_period}, {k_period}, {d_period})",
        description="스토캐스틱 RSI",
    ),
    "macd": IndicatorInfo(
        id="macd",
        name="MACD",
        lean_class="MovingAverageConvergenceDivergence",
        params=["fast", "slow", "signal"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "signal": "{name}.Signal.Current.Value",
            "histogram": "{name}.Histogram.Current.Value",
        },
        init_template="{name} = MovingAverageConvergenceDivergence({fast}, {slow}, {signal}, MovingAverageType.Exponential)",
        description="MACD",
    ),
    "cci": IndicatorInfo(
        id="cci",
        name="Commodity Channel Index",
        lean_class="CommodityChannelIndex",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = CommodityChannelIndex({period}, MovingAverageType.Simple)",
        description="상품채널지수",
        requires_tradebar=True,
    ),
    "williams_r": IndicatorInfo(
        id="williams_r",
        name="Williams %R",
        lean_class="WilliamsPercentR",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = WilliamsPercentR({period})",
        description="윌리엄스 %R",
        requires_tradebar=True,
    ),
    "momentum": IndicatorInfo(
        id="momentum",
        name="Momentum Percent",
        lean_class="MomentumPercent",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = MomentumPercent({period})",
        description="모멘텀",
    ),
    "roc": IndicatorInfo(
        id="roc",
        name="Rate of Change Percent",
        lean_class="RateOfChangePercent",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = RateOfChangePercent({period})",
        description="변화율",
    ),
    "apo": IndicatorInfo(
        id="apo",
        name="Absolute Price Oscillator",
        lean_class="AbsolutePriceOscillator",
        params=["fast", "slow"],
        value_template="{name}.Current.Value",
        init_template="{name} = AbsolutePriceOscillator({fast}, {slow}, MovingAverageType.Exponential)",
        description="절대 가격 오실레이터",
    ),
    "ppo": IndicatorInfo(
        id="ppo",
        name="Percentage Price Oscillator",
        lean_class="PercentagePriceOscillator",
        params=["fast", "slow"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "signal": "{name}.Signal.Current.Value",
            "histogram": "{name}.Histogram.Current.Value",
        },
        init_template="{name} = PercentagePriceOscillator({fast}, {slow}, MovingAverageType.Exponential)",
        description="백분율 가격 오실레이터",
    ),
    "aroon": IndicatorInfo(
        id="aroon",
        name="Aroon Oscillator",
        lean_class="AroonOscillator",
        params=["up_period", "down_period"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "aroon_up": "{name}.AroonUp.Current.Value",
            "aroon_down": "{name}.AroonDown.Current.Value",
        },
        init_template="{name} = AroonOscillator({up_period}, {down_period})",
        description="아룬 오실레이터",
        requires_tradebar=True,
    ),
    "cmo": IndicatorInfo(
        id="cmo",
        name="Chande Momentum Oscillator",
        lean_class="ChandeMomentumOscillator",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = ChandeMomentumOscillator({period})",
        description="챈드 모멘텀 오실레이터",
    ),
    "ao": IndicatorInfo(
        id="ao",
        name="Awesome Oscillator",
        lean_class="AwesomeOscillator",
        params=["fast", "slow"],
        value_template="{name}.Current.Value",
        init_template="{name} = AwesomeOscillator({fast}, {slow}, MovingAverageType.Simple)",
        description="오썸 오실레이터",
        requires_tradebar=True,
    ),
    "cho": IndicatorInfo(
        id="cho",
        name="Chaikin Oscillator",
        lean_class="ChaikinOscillator",
        params=["fast", "slow"],
        value_template="{name}.Current.Value",
        init_template="{name} = ChaikinOscillator({fast}, {slow})",
        description="채킨 오실레이터",
        requires_tradebar=True,
    ),
    "ultosc": IndicatorInfo(
        id="ultosc",
        name="Ultimate Oscillator",
        lean_class="UltimateOscillator",
        params=["period1", "period2", "period3"],
        value_template="{name}.Current.Value",
        init_template="{name} = UltimateOscillator({period1}, {period2}, {period3})",
        description="궁극 오실레이터",
        requires_tradebar=True,
    ),
    "trix": IndicatorInfo(
        id="trix",
        name="TRIX",
        lean_class="Trix",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = Trix({period})",
        description="TRIX 오실레이터",
    ),
    "tsi": IndicatorInfo(
        id="tsi",
        name="True Strength Index",
        lean_class="TrueStrengthIndex",
        params=["long_period", "short_period", "signal_period"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "signal": "{name}.Signal.Current.Value",
        },
        init_template="{name} = TrueStrengthIndex({long_period}, {short_period}, {signal_period})",
        description="참 강도 지수",
    ),
    "rvi": IndicatorInfo(
        id="rvi",
        name="Relative Vigor Index",
        lean_class="RelativeVigorIndex",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template='{name} = RelativeVigorIndex({name!r}, {period}, MovingAverageType.Simple)',
        description="상대 활력 지수",
        requires_tradebar=True,
    ),
    "dpo": IndicatorInfo(
        id="dpo",
        name="Detrended Price Oscillator",
        lean_class="DetrendedPriceOscillator",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = DetrendedPriceOscillator({period})",
        description="추세 제거 가격 오실레이터",
    ),
    "kvo": IndicatorInfo(
        id="kvo",
        name="Klinger Volume Oscillator",
        lean_class="KlingerVolumeOscillator",
        params=["fast", "slow", "signal"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "signal": "{name}.Signal.Current.Value",
        },
        init_template="{name} = KlingerVolumeOscillator({fast}, {slow}, {signal})",
        description="클링거 거래량 오실레이터",
        requires_tradebar=True,
    ),
    
    # ============================================================
    # 추세 지표 (Trend) - 12개
    # ============================================================
    "adx": IndicatorInfo(
        id="adx",
        name="Average Directional Index",
        lean_class="AverageDirectionalIndex",
        params=["period"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "plus_di": "{name}.PositiveDirectionalIndex.Current.Value",
            "minus_di": "{name}.NegativeDirectionalIndex.Current.Value",
        },
        init_template="{name} = AverageDirectionalIndex({period})",
        description="평균방향지수",
        requires_tradebar=True,
    ),
    "adxr": IndicatorInfo(
        id="adxr",
        name="Average Directional Movement Rating",
        lean_class="AverageDirectionalMovementIndexRating",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = AverageDirectionalMovementIndexRating({period})",
        description="평균방향운동등급",
        requires_tradebar=True,
    ),
    "ichimoku": IndicatorInfo(
        id="ichimoku",
        name="Ichimoku Kinko Hyo",
        lean_class="IchimokuKinkoHyo",
        params=["tenkan", "kijun", "senkou_b"],
        value_template=None,
        outputs={
            "tenkan": "{name}.Tenkan.Current.Value",
            "kijun": "{name}.Kijun.Current.Value",
            "senkou_a": "{name}.SenkouA.Current.Value",
            "senkou_b": "{name}.SenkouB.Current.Value",
            "chikou": "{name}.Chikou.Current.Value",
        },
        init_template="{name} = IchimokuKinkoHyo({tenkan}, {kijun}, {kijun}, {senkou_b}, {kijun})",
        description="일목균형표",
        requires_tradebar=True,
    ),
    "sar": IndicatorInfo(
        id="sar",
        name="Parabolic SAR",
        lean_class="ParabolicStopAndReverse",
        params=["af_start", "af_step", "af_max"],
        value_template="{name}.Current.Value",
        init_template="{name} = ParabolicStopAndReverse({af_start}, {af_step}, {af_max})",
        description="파라볼릭 SAR",
        requires_tradebar=True,
    ),
    "vortex": IndicatorInfo(
        id="vortex",
        name="Vortex Indicator",
        lean_class="Vortex",
        params=["period"],
        value_template=None,
        outputs={
            "plus_vi": "{name}.PlusVortex.Current.Value",
            "minus_vi": "{name}.MinusVortex.Current.Value",
        },
        init_template="{name} = Vortex({period})",
        description="볼텍스 지표",
        requires_tradebar=True,
    ),
    "chop": IndicatorInfo(
        id="chop",
        name="Choppiness Index",
        lean_class="ChoppinessIndex",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = ChoppinessIndex({period})",
        description="혼잡 지수",
        requires_tradebar=True,
    ),
    "kst": IndicatorInfo(
        id="kst",
        name="Know Sure Thing",
        lean_class="KnowSureThing",
        params=["roc1", "roc2", "roc3", "roc4"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "signal": "{name}.SignalLine.Current.Value",
        },
        init_template="{name} = KnowSureThing({roc1}, {roc2}, {roc3}, {roc4}, 10, 13, 15, 20, 9)",
        description="KST 지표 (Python.NET은 C# 기본값 미지원 → SMA/signal 기본값 명시)",
    ),
    "coppock": IndicatorInfo(
        id="coppock",
        name="Coppock Curve",
        lean_class="CoppockCurve",
        params=["short_roc", "long_roc", "wma"],
        value_template="{name}.Current.Value",
        init_template="{name} = CoppockCurve({short_roc}, {long_roc}, {wma})",
        description="코폭 곡선",
    ),
    "supertrend": IndicatorInfo(
        id="supertrend",
        name="SuperTrend",
        lean_class="SuperTrend",
        params=["period", "multiplier"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            # Stateful (previous direction on ties): emitted by the code generator.
            "direction": "{name}.Current.Value",
        },
        init_template="{name} = SuperTrend({period}, {multiplier})",
        description="슈퍼트렌드",
        requires_tradebar=True,
    ),
    "mass_index": IndicatorInfo(
        id="mass_index",
        name="Mass Index",
        lean_class="MassIndex",
        params=["ema_period", "sum_period"],
        value_template="{name}.Current.Value",
        init_template="{name} = MassIndex({ema_period}, {sum_period})",
        description="매스 인덱스",
        requires_tradebar=True,
    ),
    "schaff": IndicatorInfo(
        id="schaff",
        name="Schaff Trend Cycle",
        lean_class="SchaffTrendCycle",
        params=["cycle", "fast", "slow"],
        value_template="{name}.Current.Value",
        init_template="{name} = SchaffTrendCycle({cycle}, {fast}, {slow})",
        description="샤프 추세 사이클",
    ),
    "fisher": IndicatorInfo(
        id="fisher",
        name="Fisher Transform",
        lean_class="FisherTransform",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = FisherTransform({period})",
        description="피셔 변환",
        requires_tradebar=True,
    ),
    
    # ============================================================
    # 거래량 지표 (Volume) - 12개
    # ============================================================
    "obv": IndicatorInfo(
        id="obv",
        name="On Balance Volume",
        lean_class="OnBalanceVolume",
        params=[],
        value_template="{name}.Current.Value",
        init_template="{name} = OnBalanceVolume()",
        description="OBV",
        requires_tradebar=True,
    ),
    "ad": IndicatorInfo(
        id="ad",
        name="Accumulation/Distribution",
        lean_class="AccumulationDistribution",
        params=[],
        value_template="{name}.Current.Value",
        init_template="{name} = AccumulationDistribution()",
        description="누적/분산",
        requires_tradebar=True,
    ),
    "adl": IndicatorInfo(
        id="adl",
        name="Accumulation/Distribution Line",
        lean_class="AccumulationDistribution",
        params=[],
        value_template="{name}.Current.Value",
        init_template="{name} = AccumulationDistribution()",
        description="누적/분산 라인 (AccumulationDistribution 별칭)",
        requires_tradebar=True,
    ),
    "cmf": IndicatorInfo(
        id="cmf",
        name="Chaikin Money Flow",
        lean_class="ChaikinMoneyFlow",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = ChaikinMoneyFlow({period})",
        description="채킨 머니플로우",
        requires_tradebar=True,
    ),
    "mfi": IndicatorInfo(
        id="mfi",
        name="Money Flow Index",
        lean_class="MoneyFlowIndex",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = MoneyFlowIndex({period})",
        description="자금흐름지수",
        requires_tradebar=True,
    ),
    "force": IndicatorInfo(
        id="force",
        name="Force Index",
        lean_class="ForceIndex",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = ForceIndex({period})",
        description="포스 인덱스",
        requires_tradebar=True,
    ),
    "vwap": IndicatorInfo(
        id="vwap",
        name="Volume Weighted Average Price",
        lean_class="VolumeWeightedAveragePriceIndicator",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = VolumeWeightedAveragePriceIndicator({period})",
        description="거래량 가중 평균가",
        requires_tradebar=True,
    ),
    "session_vwap": IndicatorInfo(
        id="session_vwap",
        name="Session VWAP",
        lean_class="SessionVWAP",
        params=[],
        value_template="{name}.Current.Value",
        init_template="{name} = SessionVWAP()",
        description="시장 거래일 시작 기준 누적 VWAP (KR KST / US ET 세션 리셋)",
        requires_tradebar=True,
    ),
    "vwma": IndicatorInfo(
        id="vwma",
        name="Volume Weighted Moving Average",
        lean_class="VolumeWeightedMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = VolumeWeightedMovingAverage({period})",
        description="거래량 가중 이동평균",
        requires_tradebar=True,
    ),
    "eom": IndicatorInfo(
        id="eom",
        name="Ease of Movement",
        lean_class="EaseOfMovementValue",
        params=["period", "scale"],
        value_template="{name}.Current.Value",
        init_template="{name} = EaseOfMovementValue({period}, {scale})",
        description="움직임의 용이성",
        requires_tradebar=True,
    ),
    
    # ============================================================
    # 변동성 지표 (Volatility) - 10개
    # ============================================================
    "atr": IndicatorInfo(
        id="atr",
        name="Average True Range",
        lean_class="AverageTrueRange",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = AverageTrueRange({period}, MovingAverageType.Wilders)",
        description="평균진폭",
        requires_tradebar=True,
    ),
    "natr": IndicatorInfo(
        id="natr",
        name="Normalized Average True Range",
        lean_class="NormalizedAverageTrueRange",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = NormalizedAverageTrueRange({period})",
        description="정규화 ATR",
        requires_tradebar=True,
    ),
    "bollinger": IndicatorInfo(
        id="bollinger",
        name="Bollinger Bands",
        lean_class="BollingerBands",
        params=["period", "std"],
        value_template=None,
        outputs={
            "upper": "{name}.UpperBand.Current.Value",
            "middle": "{name}.MiddleBand.Current.Value",
            "lower": "{name}.LowerBand.Current.Value",
            "percent_b": (
                "(float('nan') if not (({name}.UpperBand.Current.Value - {name}.LowerBand.Current.Value) > 2.220446049250313e-16) "
                "else ({name}.Price.Current.Value - {name}.LowerBand.Current.Value) "
                "/ ({name}.UpperBand.Current.Value - {name}.LowerBand.Current.Value))"
            ),
            "bandwidth": (
                "(float('nan') if not (abs({name}.MiddleBand.Current.Value) > 2.220446049250313e-16) "
                "else ({name}.UpperBand.Current.Value - {name}.LowerBand.Current.Value) "
                "/ {name}.MiddleBand.Current.Value * 100.0)"
            ),
        },
        init_template="{name} = BollingerBands({period}, {std}, MovingAverageType.Simple)",
        description="볼린저 밴드 (상단, 중단, 하단, %B, 밴드폭)",
    ),
    "keltner": IndicatorInfo(
        id="keltner",
        name="Keltner Channels",
        lean_class="KeltnerChannels",
        params=["period", "multiplier"],
        value_template=None,
        outputs={
            "upper": "{name}.UpperBand.Current.Value",
            "middle": "{name}.MiddleBand.Current.Value",
            "lower": "{name}.LowerBand.Current.Value",
        },
        init_template="{name} = KeltnerChannels({period}, {multiplier}, MovingAverageType.Exponential)",
        description="켈트너 채널",
        requires_tradebar=True,
    ),
    "donchian": IndicatorInfo(
        id="donchian",
        name="Donchian Channel",
        lean_class="DonchianChannel",
        params=["period"],
        value_template=None,
        outputs={
            "upper": "{name}.UpperBand.Current.Value",
            "lower": "{name}.LowerBand.Current.Value",
        },
        init_template="{name} = DonchianChannel({period})",
        description="돈치안 채널",
        requires_tradebar=True,
    ),
    "std": IndicatorInfo(
        id="std",
        name="Standard Deviation",
        lean_class="StandardDeviation",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = StandardDeviation({period})",
        description="표준편차",
    ),
    "variance": IndicatorInfo(
        id="variance",
        name="Variance",
        lean_class="Variance",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = Variance({period})",
        description="분산",
    ),
    "accbands": IndicatorInfo(
        id="accbands",
        name="Acceleration Bands",
        lean_class="AccelerationBands",
        params=["period", "width"],
        value_template=None,
        outputs={
            "upper": "{name}.UpperBand.Current.Value",
            "middle": "{name}.MiddleBand.Current.Value",
            "lower": "{name}.LowerBand.Current.Value",
        },
        init_template="{name} = AccelerationBands({period}, {width})",
        description="가속 밴드",
        requires_tradebar=True,
    ),
    "beta": IndicatorInfo(
        id="beta",
        name="Beta",
        lean_class="Beta",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = Beta({period})",
        description="베타",
    ),
    "alpha": IndicatorInfo(
        id="alpha",
        name="Alpha",
        lean_class="Alpha",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = Alpha({period})",
        description="알파",
    ),
    
    # ============================================================
    # 기타 지표 (Misc) - 10개
    # ============================================================
    "maximum": IndicatorInfo(
        id="maximum",
        name="Maximum",
        lean_class="Maximum",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = Maximum({period})",
        description="기간 내 최고가 (source: close 또는 high)",
    ),
    "minimum": IndicatorInfo(
        id="minimum",
        name="Minimum",
        lean_class="Minimum",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = Minimum({period})",
        description="기간 내 최저가 (source: close 또는 low)",
    ),
    "price_source": IndicatorInfo(
        id="price_source",
        name="Price Source",
        lean_class="",
        params=[],
        value_template="{name}['close']",
        outputs={
            "close": "{name}['close']",
            "price": "{name}['close']",
            "open": "{name}['open']",
            "high": "{name}['high']",
            "low": "{name}['low']",
            "volume": "{name}['volume']",
            "change": "{name}['change']",
        },
        init_template="{name} = {'close': float('nan'), 'open': float('nan'), 'high': float('nan'), 'low': float('nan'), 'volume': float('nan'), 'change': float('nan')}",
        description="선택한 종목/지수와 시간봉의 캔들 필드를 그대로 가져옵니다.",
        requires_tradebar=True,
    ),
    "ma_gap_pct": IndicatorInfo(
        id="ma_gap_pct",
        name="MA Gap %",
        lean_class="",
        params=["fast_period", "slow_period", "lookback_bars"],
        value_template="{name}['gap_pct']",
        outputs={
            "gap_pct": "{name}['gap_pct']",
            "change_pct": "{name}['change_pct']",
        },
        init_template="{name} = {'gap_pct': float('nan'), 'change_pct': float('nan')}",
        description="두 단순 이동평균선 사이의 이격률과 최근 N봉 동안의 이격 변화량",
        requires_tradebar=True,
    ),
    "highest_high": IndicatorInfo(
        id="highest_high",
        name="Highest High",
        lean_class="",
        params=["lookback_bars", "offset_bars"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 N개 완료 봉의 고가 기준 최고값",
        requires_tradebar=True,
    ),
    "volume_sma": IndicatorInfo(
        id="volume_sma",
        name="Volume SMA",
        lean_class="",
        params=["period"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 N봉 거래량의 단순 평균",
        requires_tradebar=True,
    ),
    "volume_ema": IndicatorInfo(
        id="volume_ema",
        name="Volume EMA",
        lean_class="",
        params=["period"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 N봉 거래량의 지수이동평균",
        requires_tradebar=True,
    ),
    "turnover": IndicatorInfo(
        id="turnover",
        name="Turnover",
        lean_class="",
        params=["period"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="종가×거래량 (period>1이면 N봉 평균 거래대금)",
        requires_tradebar=True,
    ),
    "foreign_net_buy": IndicatorInfo(
        id="foreign_net_buy",
        name="Foreign Net Buy",
        lean_class="",
        params=["period"],
        value_template="{name}['value']",
        outputs={
            "value": "{name}['value']",
            "qty": "{name}['qty']",
            "consecutive_days": "{name}['consecutive_days']",
        },
        init_template="{name} = {'value': float('nan'), 'qty': float('nan'), 'consecutive_days': float('nan')}",
        description="국내(KR) KIS 일별 외국인 순매수 금액(백만원)·수량(주)·연속 순매수 일수 (미국 미지원)",
    ),
    "inst_net_buy": IndicatorInfo(
        id="inst_net_buy",
        name="Institution Net Buy",
        lean_class="",
        params=["period"],
        value_template="{name}['value']",
        outputs={
            "value": "{name}['value']",
            "qty": "{name}['qty']",
            "consecutive_days": "{name}['consecutive_days']",
        },
        init_template="{name} = {'value': float('nan'), 'qty': float('nan'), 'consecutive_days': float('nan')}",
        description="국내(KR) KIS 일별 기관 순매수 금액(백만원)·수량(주)·연속 순매수 일수 (미국 미지원)",
    ),
    "retail_net_buy": IndicatorInfo(
        id="retail_net_buy",
        name="Retail Net Buy",
        lean_class="",
        params=["period"],
        value_template="{name}['value']",
        outputs={
            "value": "{name}['value']",
            "qty": "{name}['qty']",
            "consecutive_days": "{name}['consecutive_days']",
        },
        init_template="{name} = {'value': float('nan'), 'qty': float('nan'), 'consecutive_days': float('nan')}",
        description="국내(KR) KIS 일별 개인 순매수 금액(백만원)·수량(주)·연속 순매수 일수 (미국 미지원)",
    ),
    "volume_ratio": IndicatorInfo(
        id="volume_ratio",
        name="Volume Ratio",
        lean_class="",
        params=["period", "offset_bars"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="기준 봉 거래량 / 직전 평균 거래량 비율",
        requires_tradebar=True,
    ),
    "volume_spike": IndicatorInfo(
        id="volume_spike",
        name="Volume Spike",
        lean_class="",
        params=["period", "threshold_ratio"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="현재 봉 거래량이 직전 평균 거래량 대비 일정 배수 이상인지 계산",
        requires_tradebar=True,
    ),
    "ema_distance_pct": IndicatorInfo(
        id="ema_distance_pct",
        name="EMA Distance %",
        lean_class="",
        params=["period"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="현재 종가가 기준 EMA에서 몇 % 위/아래에 있는지 계산",
        requires_tradebar=True,
    ),
    "range_compression": IndicatorInfo(
        id="range_compression",
        name="Range Compression",
        lean_class="",
        params=["window_bars", "baseline_window_bars", "offset_bars"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 짧은 박스 폭이 직전 더 긴 박스 폭 대비 얼마나 줄었는지 계산",
        requires_tradebar=True,
    ),
    "lower_high_count": IndicatorInfo(
        id="lower_high_count",
        name="Lower High Count",
        lean_class="",
        params=["lookback_bars", "offset_bars"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 N봉 안에서 이전 봉보다 고점이 낮아진 횟수",
        requires_tradebar=True,
    ),
    "higher_low_count": IndicatorInfo(
        id="higher_low_count",
        name="Higher Low Count",
        lean_class="",
        params=["lookback_bars", "offset_bars"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 N봉 안에서 이전 봉보다 저점이 높아진 횟수",
        requires_tradebar=True,
    ),
    "opening_range": IndicatorInfo(
        id="opening_range",
        name="Opening Range",
        lean_class="",
        params=["opening_bars"],
        value_template="{name}",
        outputs={
            "high": "{name}['high']",
            "low": "{name}['low']",
            "mid": "{name}['mid']",
            "range_pct": "{name}['range_pct']",
        },
        init_template="{name} = {'high': float('nan'), 'low': float('nan'), 'mid': float('nan'), 'range_pct': float('nan')}",
        description="세션 첫 N개 봉으로 계산한 시초 범위",
        requires_tradebar=True,
    ),
    "time_window_guard": IndicatorInfo(
        id="time_window_guard",
        name="Time Window Guard",
        lean_class="",
        params=["allow_entry_after_hhmm", "allow_entry_before_hhmm", "force_exit_at_hhmm", "allow_overnight"],
        value_template="{name}",
        outputs={
            "allow_entry": "{name}['allow_entry']",
            "force_exit": "{name}['force_exit']",
            "overnight_allowed": "{name}['overnight_allowed']",
        },
        init_template="{name} = {'allow_entry': float('nan'), 'force_exit': float('nan'), 'overnight_allowed': float('nan')}",
        description="HHMM 신규 진입 창과 강제 청산, 오버나잇 허용 여부를 함께 계산하는 시간 규칙 가드",
        requires_tradebar=True,
    ),
    "rsi_regime": IndicatorInfo(
        id="rsi_regime",
        name="RSI Regime",
        lean_class="",
        params=["period", "lookback_bars", "bull_floor", "bear_ceiling"],
        value_template="{name}",
        outputs={
            "bull": "{name}['bull']",
            "bear": "{name}['bear']",
        },
        init_template="{name} = {'bull': float('nan'), 'bear': float('nan')}",
        description="최근 RSI 구간의 bull/bear regime 판정",
        requires_tradebar=False,
    ),
    "macd_divergence": IndicatorInfo(
        id="macd_divergence",
        name="MACD Divergence",
        lean_class="",
        params=["fast", "slow", "signal", "pivot_span", "lookback_bars"],
        value_template="{name}",
        outputs={
            "bull": "{name}['bull']",
            "bear": "{name}['bear']",
        },
        init_template="{name} = {'bull': float('nan'), 'bear': float('nan')}",
        description="최근 price pivot과 MACD pivot의 방향 차이를 이용한 divergence 판정",
        requires_tradebar=False,
    ),
    "rsi_divergence": IndicatorInfo(
        id="rsi_divergence",
        name="RSI Divergence",
        lean_class="",
        params=["period", "pivot_span", "lookback_bars"],
        value_template="{name}",
        outputs={
            "bull": "{name}['bull']",
            "bear": "{name}['bear']",
        },
        init_template="{name} = {'bull': float('nan'), 'bear': float('nan')}",
        description="최근 price pivot과 RSI pivot의 방향 차이를 이용한 divergence 판정",
        requires_tradebar=False,
    ),
    "stochastic_divergence": IndicatorInfo(
        id="stochastic_divergence",
        name="Stochastic Divergence",
        lean_class="",
        params=["k_period", "d_period", "pivot_span", "lookback_bars"],
        value_template="{name}",
        outputs={
            "bull": "{name}['bull']",
            "bear": "{name}['bear']",
        },
        init_template="{name} = {'bull': float('nan'), 'bear': float('nan')}",
        description="최근 price pivot과 Stochastic %D pivot의 방향 차이를 이용한 divergence 판정",
        requires_tradebar=False,
    ),
    "adaptive_exit": IndicatorInfo(
        id="adaptive_exit",
        name="Adaptive Exit",
        lean_class="",
        params=[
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
        value_template="{name}",
        outputs={
            "trail_level": "{name}['trail_level']",
            "inhibit_exit": "{name}['inhibit_exit']",
            "allow_exit": "{name}['allow_exit']",
            "overheat_exit": "{name}['overheat_exit']",
            "bull_mode": "{name}['bull_mode']",
            "trail_pct": "{name}['trail_pct']",
        },
        init_template=(
            "{name} = {'trail_level': float('nan'), 'inhibit_exit': float('nan'), "
            "'allow_exit': float('nan'), 'overheat_exit': float('nan'), "
            "'bull_mode': float('nan'), 'trail_pct': float('nan')}"
        ),
        description="RSI bull regime과 추세 EMA를 함께 보고 동적 trailing level과 청산 억제 신호를 계산",
        requires_tradebar=True,
    ),
    "atr_trailing_stop": IndicatorInfo(
        id="atr_trailing_stop",
        name="ATR Trailing Stop",
        lean_class="",
        params=["atr_period", "lookback_bars", "multiplier", "offset_bars"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 고점과 ATR 배수를 이용해 chandelier-style trailing stop level을 계산",
        requires_tradebar=True,
    ),
    "supercycle_regime": IndicatorInfo(
        id="supercycle_regime",
        name="Supercycle Regime",
        lean_class="",
        params=[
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
        value_template="{name}",
        outputs={
            "active": "{name}['active']",
            "score": "{name}['score']",
        },
        init_template="{name} = {'active': float('nan'), 'score': float('nan')}",
        description="RSI bull regime, EMA slope, ATR expansion, 거래량 확장을 합쳐 강추세 점수를 계산",
        requires_tradebar=True,
    ),
    "higher_tf_ema": IndicatorInfo(
        id="higher_tf_ema",
        name="Higher TF EMA",
        lean_class="",
        params=["group_bars", "period"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="상위 봉으로 묶은 종가 기준 EMA",
        requires_tradebar=True,
    ),
    "higher_tf_rsi_regime": IndicatorInfo(
        id="higher_tf_rsi_regime",
        name="Higher TF RSI Regime",
        lean_class="",
        params=["group_bars", "period", "lookback_bars", "bull_floor", "bear_ceiling"],
        value_template="{name}",
        outputs={
            "bull": "{name}['bull']",
            "bear": "{name}['bear']",
        },
        init_template="{name} = {'bull': float('nan'), 'bear': float('nan')}",
        description="상위 봉으로 묶은 종가 기준 RSI bull/bear regime",
        requires_tradebar=True,
    ),
    "lowest_low": IndicatorInfo(
        id="lowest_low",
        name="Lowest Low",
        lean_class="",
        params=["lookback_bars", "offset_bars"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 N개 완료 봉의 저가 기준 최저값",
        requires_tradebar=True,
    ),
    "high_pullback_level": IndicatorInfo(
        id="high_pullback_level",
        name="High Pullback Level",
        lean_class="",
        params=["lookback_bars", "offset_bars", "pullback_pct"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 최고가에서 지정 비율만큼 하락한 가격선",
        requires_tradebar=True,
    ),
    "low_rebound_level": IndicatorInfo(
        id="low_rebound_level",
        name="Low Rebound Level",
        lean_class="",
        params=["lookback_bars", "offset_bars", "rebound_pct"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="최근 최저가에서 지정 비율만큼 상승한 가격선",
        requires_tradebar=True,
    ),
    "high_breakout_level": IndicatorInfo(
        id="high_breakout_level",
        name="High Breakout Level",
        lean_class="",
        params=["lookback_bars", "offset_bars", "breakout_pct"],
        value_template="{name}",
        init_template="{name} = float('nan')",
        description="직전 N봉 최고가에서 지정 비율만큼 상승한 가격선",
        requires_tradebar=True,
    ),
    "recent_extrema_band": IndicatorInfo(
        id="recent_extrema_band",
        name="Recent Extrema Band",
        lean_class="",
        params=[
            "lookback_bars",
            "offset_bars",
            "anchor_side",
            "anchor_percent",
            "other_side_mode",
            "other_side_percent",
            "other_side_ratio",
        ],
        value_template="{name}",
        outputs={
            "high_ref": "{name}['high_ref']",
            "low_ref": "{name}['low_ref']",
            "high_trigger": "{name}['high_trigger']",
            "low_trigger": "{name}['low_trigger']",
        },
        init_template="{name} = {'high_ref': float('nan'), 'low_ref': float('nan'), 'high_trigger': float('nan'), 'low_trigger': float('nan')}",
        description="최근 고저점을 기준으로 절대값 또는 비례값 트리거를 함께 계산",
        requires_tradebar=True,
    ),
    "midpoint": IndicatorInfo(
        id="midpoint",
        name="Mid Point",
        lean_class="MidPoint",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = MidPoint({period})",
        description="중간값",
    ),
    "midprice": IndicatorInfo(
        id="midprice",
        name="Mid Price",
        lean_class="MidPrice",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = MidPrice({period})",
        description="중간가격",
        requires_tradebar=True,
    ),
    "logr": IndicatorInfo(
        id="logr",
        name="Log Return",
        lean_class="LogReturn",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = LogReturn({period})",
        description="로그 수익률",
    ),
    "ibs": IndicatorInfo(
        id="ibs",
        name="Internal Bar Strength",
        lean_class="InternalBarStrength",
        params=[],
        value_template="{name}.Current.Value",
        init_template="{name} = InternalBarStrength()",
        description="내부 바 강도",
        requires_tradebar=True,
    ),
    "bop": IndicatorInfo(
        id="bop",
        name="Balance of Power",
        lean_class="BalanceOfPower",
        params=[],
        value_template="{name}.Current.Value",
        init_template="{name} = BalanceOfPower()",
        description="힘의 균형",
        requires_tradebar=True,
    ),
    "regression": IndicatorInfo(
        id="regression",
        name="Linear Regression",
        lean_class="LeastSquaresMovingAverage",
        params=["period"],
        value_template="{name}.Current.Value",
        outputs={
            "value": "{name}.Current.Value",
            "slope": "{name}.Slope.Current.Value",
            "intercept": "{name}.Intercept.Current.Value",
        },
        init_template="{name} = LeastSquaresMovingAverage({period})",
        description="선형 회귀",
    ),
    "pivot": IndicatorInfo(
        id="pivot",
        name="Pivot Points",
        lean_class="PivotPointsHighLow",
        params=["left_bars", "right_bars"],
        value_template=None,
        outputs={
            "high": "{name}.High.Current.Value",
            "low": "{name}.Low.Current.Value",
        },
        init_template="{name} = PivotPointsHighLow({left_bars}, {right_bars})",
        description="피봇 포인트",
        requires_tradebar=True,
    ),
    "augen": IndicatorInfo(
        id="augen",
        name="Augen Price Spike",
        lean_class="AugenPriceSpike",
        params=["period"],
        value_template="{name}.Current.Value",
        init_template="{name} = AugenPriceSpike({period})",
        description="오겐 가격 스파이크",
    ),
    # ============================================================
    # 커스텀 지표 (Custom Indicators)
    # ============================================================
    "consecutive": IndicatorInfo(
        id="consecutive",
        name="Consecutive Days",
        lean_class="ConsecutiveDays",  # 커스텀 구현 필요
        params=["direction"],
        value_template="{name}",
        init_template="{name} = 0  # Consecutive {direction} counter",
        description="연속 상승/하락 일수 (커스텀 지표)",
    ),
    "disparity": IndicatorInfo(
        id="disparity",
        name="Disparity Index",
        lean_class="",
        params=["period"],
        value_template="{name}",
        init_template="{name}_sma = SimpleMovingAverage({period})",
        description="이격도 (현재가 / SMA * 100)",
    ),
    "volatility_ind": IndicatorInfo(
        id="volatility_ind",
        name="Volatility",
        lean_class="",
        params=["period"],
        value_template="{name}",
        init_template="{name}_std = StandardDeviation({period})",
        description="변동성 (일간 수익률의 표준편차)",
    ),
    "change": IndicatorInfo(
        id="change",
        name="Daily Change",
        lean_class="",
        params=[],
        value_template="{name}",
        init_template="{name} = 0",
        description="전일대비 등락률 (%)",
    ),
    "returns": IndicatorInfo(
        id="returns",
        name="Returns",
        lean_class="",
        params=["period"],
        value_template="{name}",
        init_template="{name}_roc = RateOfChangePercent({period})",
        description="N일 수익률",
    ),
}


def get_indicator_info(indicator_id: str) -> Optional[IndicatorInfo]:
    """지표 정보 조회"""
    return INDICATOR_REGISTRY.get(indicator_id)


def list_indicators() -> List[Dict[str, Any]]:
    """모든 지표 목록"""
    return [
        {
            "id": info.id,
            "name": info.name,
            "params": info.params,
            "description": info.description,
            "has_multiple_outputs": bool(info.outputs),
        }
        for info in INDICATOR_REGISTRY.values()
    ]


# ============================================================
# Price 클래스 (가격 데이터)
# ============================================================

class Price:
    """가격 데이터
    
    현재가, 고가, 저가, 시가에 접근.
    
    Example:
        condition = Price.close() > SMA(20)  # 현재가가 20일 이평선 위
    """
    @staticmethod
    def close() -> Indicator:
        """종가 (Close)"""
        return Indicator("price", {}, alias="close", output="close")
    
    @staticmethod
    def high() -> Indicator:
        """고가 (High)"""
        return Indicator("price", {}, alias="high", output="high")
    
    @staticmethod
    def low() -> Indicator:
        """저가 (Low)"""
        return Indicator("price", {}, alias="low", output="low")
    
    @staticmethod
    def open() -> Indicator:
        """시가 (Open)"""
        return Indicator("price", {}, alias="open", output="open")
    
    @staticmethod
    def volume() -> Indicator:
        """거래량 (Volume)"""
        return Indicator("volume", {}, alias="volume", output="value")


# ============================================================
# Bollinger Bands 클래스 (다중 출력)
# ============================================================

class BollingerBands:
    """볼린저 밴드 (다중 출력)
    
    상단, 중단, 하단 밴드에 각각 접근 가능.
    
    Example:
        bb = BB(20, 2.0)
        buy_condition = Price.close() < bb.lower
        sell_condition = Price.close() > bb.upper
    """
    def __init__(self, period: int = 20, std: float = 2.0):
        self.period = period
        self.std = std
    
    @property
    def _base_alias(self) -> str:
        """공통 alias (멀티 아웃풋 지표는 같은 alias 사용)"""
        if float(self.std) == 2.0:
            return f"bb_{self.period}"
        return f"bb_{self.period}_{str(self.std).replace('.', '_')}"
    
    @property
    def upper(self) -> Indicator:
        """상단 밴드"""
        return Indicator(
            "bollinger",
            {"period": self.period, "std": self.std},
            alias=self._base_alias,
            output="upper"
        )
    
    @property
    def middle(self) -> Indicator:
        """중간 밴드 (SMA)"""
        return Indicator(
            "bollinger",
            {"period": self.period, "std": self.std},
            alias=self._base_alias,
            output="middle"
        )
    
    @property
    def lower(self) -> Indicator:
        """하단 밴드"""
        return Indicator(
            "bollinger",
            {"period": self.period, "std": self.std},
            alias=self._base_alias,
            output="lower"
        )

    @property
    def percent_b(self) -> Indicator:
        """%B = (종가 - 하단) / (상단 - 하단)"""
        return Indicator(
            "bollinger",
            {"period": self.period, "std": self.std},
            alias=self._base_alias,
            output="percent_b"
        )

    @property
    def bandwidth(self) -> Indicator:
        """밴드폭 (%) = (상단 - 하단) / 중단 * 100"""
        return Indicator(
            "bollinger",
            {"period": self.period, "std": self.std},
            alias=self._base_alias,
            output="bandwidth"
        )
