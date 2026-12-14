from __future__ import annotations

from datetime import date
from typing import Any

from kis_backtest.file.schema import RiskConfig
from pydantic import BaseModel, Field, field_validator, model_validator

VALID_INTERVALS = {
    "1m",
    "3m",
    "5m",
    "10m",
    "15m",
    "30m",
    "60m",
    "120m",
    "240m",
    "1d",
    "1w",
    "1mo",
    "1y",
}

INTERVAL_ALIASES = {
    "minute": "1m",
    "min": "1m",
    "intraday": "1m",
    "daily": "1d",
    "day": "1d",
    "weekly": "1w",
    "week": "1w",
    "monthly": "1mo",
    "month": "1mo",
    "yearly": "1y",
    "year": "1y",
}


class BacktestRunRequest(BaseModel):
    # Same optional policy inputs as Rust; omission differs from false/zero.
    risk: RiskConfig | None = None
    auto_sell: bool | None = None
    protective_stop_price: float | None = None
    protective_take_profit_price: float | None = None
    entry_allowed_after_hhmm: str | None = None
    entry_allowed_before_hhmm: str | None = None
    force_exit_at_hhmm: str | None = None
    allow_overnight: bool | None = None
    strategy_id: str = ""
    yaml_content: str = ""
    symbols: list[str] = Field(default_factory=list)
    start_date: str
    end_date: str
    interval: str = "1d"
    # Execution capabilities validate the selected data axis before job creation.
    market: str = "kr"
    # 비교 지수: 생략·auto = 시장별 기본. kospi/kospi200/kosdaq(국장), spx/comp(미장).
    benchmark_target: str | None = None
    # The existing wire field carries the US order window for minute runs.
    session: str | None = None
    venue: str = "krx"
    initial_capital: float = 100_000_000
    # 비용: 생략(None) = 공식 기본표(lean_backend/backtest_cost_defaults.json),
    # 값이 있으면(0 포함) 사용자 입력. 슬리피지는 입력할 때만 적용(생략 = 0).
    # 증권사 id(backtest_cost_defaults.json brokers[].id). 수수료 기본값을 고르는 축.
    broker: str | None = None
    commission_rate: float | None = None
    tax_rate: float | None = None
    slippage: float | None = None
    param_overrides: dict[str, Any] = Field(default_factory=dict)
    # Rust 전용 탐색 입력. LEAN 은 단일 실행만 하므로 값이 있으면 조용히 무시하지 않고 거절한다.
    parameter_grid: dict[str, Any] | None = None
    walk_forward: dict[str, Any] | None = None
    optimization_objective: str | None = None
    # Rust 전용 배분 선택(equal_rebalance·shared_cash). LEAN 은 equal_static 만 실행하며 다른 값은 조용히 무시하지 않고 거절한다
    # (shared_cash 는 LEAN_PORTFOLIO_RISK_UNSUPPORTED).
    portfolio_allocation: str = "equal_static"
    # Rust 전용 체결 모델(BT #80 B1). LEAN 은 candle_close 만 지원하며 다른 값은 명시 거절한다.
    fill_model: str = ""
    rebalance_every_bars: int | None = None
    # Rust 전용 동적 유니버스(BT #82-B). LEAN 은 받아서 명시 거절한다.
    dynamic_universe: dict[str, Any] | None = None
    # 이 프로젝트는 KIS 모의투자를 쓰지 않는다. 종전 기본값이 "vps" 라
    # 백테스터가 **모의 도메인 시세로 백테스트를 돌리고 있었다** — 모의는
    # 시세 커버리지가 실전과 달라서 검증 결과가 실전에서 성립하지 않는다.
    # 필드는 하위 호환으로 받되 값은 무시하고 항상 실전으로 취급한다.
    mode: str = "prod"
    access_token: str | None = None

    @property
    def uses_chronological_minutes(self) -> bool:
        return self.market == "us" and INTERVAL_ALIASES.get(self.interval, self.interval).endswith("m")

    @property
    def order_window(self) -> str | None:
        return self.session if self.uses_chronological_minutes else None

    @field_validator("symbols")
    @classmethod
    def validate_symbols(cls, value: list[str]) -> list[str]:
        cleaned = [item.strip() for item in value if item and item.strip()]
        if not cleaned:
            raise ValueError("종목을 하나 이상 선택해 주세요.")
        return cleaned

    @field_validator("mode")
    @classmethod
    def force_prod_mode(cls, _value: str) -> str:
        """무엇이 들어와도 실전. 모의 값이 게이트웨이로 새어나가지 않게 한다."""
        return "prod"

    @field_validator("interval")
    @classmethod
    def validate_interval(cls, value: str) -> str:
        interval = value.strip().lower() or "1d"
        interval = INTERVAL_ALIASES.get(interval, interval)
        if interval not in VALID_INTERVALS:
            raise ValueError("지원하지 않는 캔들 주기입니다. 주기를 다시 선택해 주세요.")
        return interval

    @field_validator("market")
    @classmethod
    def validate_market(cls, value: str) -> str:
        market = value.strip().lower() or "kr"
        if market not in {"kr", "us"}:
            raise ValueError("국내 주식 또는 미국 주식을 선택해 주세요.")
        return market

    @field_validator("venue")
    @classmethod
    def validate_venue(cls, value: str) -> str:
        venue = value.strip().lower() or "krx"
        if venue not in {"krx", "nxt", "unified", "us"}:
            raise ValueError("지원하는 거래소를 선택해 주세요.")
        return venue

    @field_validator("start_date", "end_date")
    @classmethod
    def validate_date_format(cls, value: str) -> str:
        try:
            date.fromisoformat(value)
        except ValueError:
            raise ValueError("날짜를 YYYY-MM-DD 형식의 실제 날짜로 입력해 주세요.") from None
        return value

    @model_validator(mode="after")
    def validate_request(self) -> "BacktestRunRequest":
        # Older US clients omit venue (default krx) or replay that stored token.
        # Keep it as an input alias; jobs and results use the executed US axis.
        if self.market == "us" and self.venue == "krx":
            self.venue = "us"
        if self.market == "kr" and self.session is None:
            self.session = "J"
        if not self.strategy_id.strip() and not self.yaml_content.strip():
            raise ValueError("전략을 선택하거나 전략 파일을 올려 주세요.")
        if date.fromisoformat(self.end_date) < date.fromisoformat(self.start_date):
            raise ValueError("종료일은 시작일과 같거나 이후여야 합니다.")
        # 다른 시장·모르는 비교 지수는 조용히 기본값으로 바꾸지 않고 거절한다.
        from kis_backtest.benchmark import resolve_result_benchmark
        resolve_result_benchmark("us" if self.market == "us" else "krx", [], None, "1d", self.benchmark_target)
        return self


class BacktestResponse(BaseModel):
    success: bool
    job_id: str | None = None
    status: str | None = None
    data: dict[str, Any] | None = None
    message: str | None = None


class JobStatusResponse(BaseModel):
    success: bool
    data: dict[str, Any] | None = None
    message: str | None = None


class JobListResponse(BaseModel):
    success: bool
    data: list[dict[str, Any]]


class DeleteJobResponse(BaseModel):
    success: bool
    job_id: str | None = None
    message: str | None = None
