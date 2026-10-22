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
    # Gateway routes US and NXT/통합 to Rust. These fields remain on the LEAN
    # request so KRX results can persist the same explicit assumption schema.
    market: str = "kr"
    session: str = "J"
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
    # 이 프로젝트는 KIS 모의투자를 쓰지 않는다. 종전 기본값이 "vps" 라
    # 백테스터가 **모의 도메인 시세로 백테스트를 돌리고 있었다** — 모의는
    # 시세 커버리지가 실전과 달라서 검증 결과가 실전에서 성립하지 않는다.
    # 필드는 하위 호환으로 받되 값은 무시하고 항상 실전으로 취급한다.
    mode: str = "prod"
    access_token: str | None = None

    @field_validator("symbols")
    @classmethod
    def validate_symbols(cls, value: list[str]) -> list[str]:
        cleaned = [item.strip() for item in value if item and item.strip()]
        if not cleaned:
            raise ValueError("at least one symbol is required")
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
            raise ValueError(f"unsupported interval: {value}")
        return interval

    @field_validator("market")
    @classmethod
    def validate_market(cls, value: str) -> str:
        market = value.strip().lower() or "kr"
        if market not in {"kr", "us"}:
            raise ValueError("market must be kr or us")
        return market

    @field_validator("venue")
    @classmethod
    def validate_venue(cls, value: str) -> str:
        venue = value.strip().lower() or "krx"
        if venue not in {"krx", "nxt", "unified"}:
            raise ValueError("venue must be krx, nxt, or unified")
        return venue

    @field_validator("start_date", "end_date")
    @classmethod
    def validate_date_format(cls, value: str) -> str:
        date.fromisoformat(value)
        return value

    @model_validator(mode="after")
    def validate_request(self) -> "BacktestRunRequest":
        if not self.strategy_id.strip() and not self.yaml_content.strip():
            raise ValueError("provide one of: strategy_id or yaml_content")
        if date.fromisoformat(self.end_date) < date.fromisoformat(self.start_date):
            raise ValueError("end_date must be greater than or equal to start_date")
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
