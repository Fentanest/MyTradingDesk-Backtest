"""Backtest MCP tools backed by the Go + QuantConnect Lean runtime.

run_backtest, run_preset_backtest, get_backtest_result

비동기 Job 방식:
  1. run_backtest / run_preset_backtest → { job_id, status: "running" }
  2. 내부 background task 가 Lean 백테스트 잡을 호출
  3. get_backtest_result(job_id) → completed / failed / running
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
import re
from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path
from typing import Any, Dict, List, Literal, Optional
from uuid import uuid4

import requests

from kis_mcp.parameter_grid import build_parameter_combinations
from kis_mcp.schemas import error_response, success_response
from kis_mcp.strategy_runtime import (
    available_strategy_ids,
    get_preset_summary,
    parse_strategy_name,
    render_preset_yaml,
)

logger = logging.getLogger(__name__)


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[3]


def _mcp_data_root() -> Path:
    configured = os.environ.get("KIS_MCP_DATA_DIR", "").strip()
    if configured:
        return Path(configured)
    data_root = os.environ.get("DATA_ROOT", "").strip()
    if data_root:
        return Path(data_root) / "mcp"
    return _repo_root() / ".data" / "mcp"


@dataclass
class BacktestJob:
    job_id: str
    status: Literal["pending", "running", "completed", "failed"]
    result: Optional[Dict[str, Any]] = None
    report_path: Optional[Path] = None
    error: Optional[str] = None
    strategy_name: str = ""
    symbols: List[str] = field(default_factory=list)
    start_date: str = ""
    end_date: str = ""
    created_at: datetime = field(default_factory=datetime.now)
    finished_at: Optional[datetime] = None
    remote_job_id: Optional[str] = None
    request_kind: Literal["preset", "custom"] = "custom"
    request_payload: Dict[str, Any] = field(default_factory=dict, repr=False)
    _initial_capital: float = 10_000_000
    _commission_rate: float | None = None
    _tax_rate: float | None = None
    _slippage: float | None = None


_MCP_DATA_DIR = _mcp_data_root()
_JOB_STORE_DIR = _MCP_DATA_DIR / "jobs"
_REPORT_STORE_DIR = _MCP_DATA_DIR / "reports"


def report_store_dir() -> Path:
    _REPORT_STORE_DIR.mkdir(parents=True, exist_ok=True)
    return _REPORT_STORE_DIR


class JobStore:
    """Job 상태 파일 영속화 + 메모리 캐시."""

    def __init__(self) -> None:
        _JOB_STORE_DIR.mkdir(parents=True, exist_ok=True)
        self._cache: Dict[str, BacktestJob] = {}
        self.cleanup()

    def _job_path(self, job_id: str) -> Path:
        if not isinstance(job_id, str) or not re.fullmatch(r"[A-Za-z0-9_-]+", job_id):
            raise ValueError("잘못된 job_id입니다.")
        path = _JOB_STORE_DIR / f"{job_id}.json"
        if not path.resolve().is_relative_to(_JOB_STORE_DIR.resolve()):
            raise ValueError("잘못된 job_id입니다.")
        return path

    def save(self, job: BacktestJob) -> None:
        self._cache[job.job_id] = job
        data = {
            "job_id": job.job_id,
            "status": job.status,
            "result": job.result,
            "report_path": str(job.report_path) if job.report_path else None,
            "error": job.error,
            "strategy_name": job.strategy_name,
            "symbols": job.symbols,
            "start_date": job.start_date,
            "end_date": job.end_date,
            "created_at": job.created_at.isoformat(),
            "finished_at": job.finished_at.isoformat() if job.finished_at else None,
            "remote_job_id": job.remote_job_id,
            "request_kind": job.request_kind,
            "request_payload": job.request_payload,
            "_initial_capital": job._initial_capital,
            "_commission_rate": job._commission_rate,
            "_tax_rate": job._tax_rate,
            "_slippage": job._slippage,
        }
        try:
            self._job_path(job.job_id).write_text(
                json.dumps(data, ensure_ascii=False), encoding="utf-8"
            )
        except Exception as exc:
            logger.warning(f"[JobStore] 파일 저장 실패 ({job.job_id}): {exc}")

    def get(self, job_id: str) -> Optional[BacktestJob]:
        if job_id in self._cache:
            return self._cache[job_id]
        try:
            path = self._job_path(job_id)
        except ValueError:
            return None
        if not path.exists():
            return None
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            job = BacktestJob(
                job_id=data["job_id"],
                status=data["status"],
                result=data.get("result"),
                report_path=Path(data["report_path"])
                if data.get("report_path")
                else None,
                error=data.get("error"),
                strategy_name=data.get("strategy_name", ""),
                symbols=data.get("symbols", []),
                start_date=data.get("start_date", ""),
                end_date=data.get("end_date", ""),
                created_at=datetime.fromisoformat(data["created_at"]),
                finished_at=datetime.fromisoformat(data["finished_at"])
                if data.get("finished_at")
                else None,
                remote_job_id=data.get("remote_job_id"),
                request_kind=data.get("request_kind", "custom"),
                request_payload=data.get("request_payload", {}),
                _initial_capital=data.get("_initial_capital", 10_000_000),
                _commission_rate=data.get("_commission_rate"),
                _tax_rate=data.get("_tax_rate"),
                _slippage=data.get("_slippage"),
            )
            self._cache[job_id] = job
            return job
        except Exception as exc:
            logger.warning(f"[JobStore] 파일 로드 실패 ({job_id}): {exc}")
            return None

    def cleanup(self, max_age_hours: int = 24) -> int:
        cutoff = datetime.now().timestamp() - max_age_hours * 3600
        removed = 0
        try:
            for path in _JOB_STORE_DIR.glob("*.json"):
                if path.stat().st_mtime < cutoff:
                    path.unlink(missing_ok=True)
                    removed += 1
        except Exception as exc:
            logger.warning(f"[JobStore] cleanup 실패: {exc}")
        return removed


_job_store = JobStore()
_BACKTEST_SEMAPHORE = asyncio.Semaphore(3)


def _api_base_url() -> str:
    return os.environ.get(
        "TRADING_API_GATEWAY_URL",
        os.environ.get("KIS_API_BASE_URL", f"http://127.0.0.1:{os.environ.get('API_GATEWAY_PORT', '3097')}"),
    ).rstrip("/")


def _trade_mode() -> str:
    return "prod"


def _api_timeout() -> float:
    raw = os.environ.get("KIS_API_TIMEOUT", "600")
    try:
        return float(raw)
    except ValueError:
        return 600.0


def _api_headers() -> Dict[str, str]:
    return {
        "Content-Type": "application/json",
        "X-Trade-Mode": _trade_mode(),
    }


def _classify_error(msg: str) -> str:
    lowered = msg.lower()
    if "connection refused" in lowered or "failed to establish" in lowered:
        return "api_not_running"
    if "timed out" in lowered or "timeout" in lowered:
        return "timeout"
    if "yaml" in lowered:
        return "yaml_error"
    return "unknown"


_ERROR_HINTS: Dict[str, str] = {
    "api_not_running": "API Gateway가 실행되지 않았습니다. 루트에서 'make up' 또는 'docker compose up -d api-gateway core-engine' 를 실행하세요.",
    "timeout": "백테스트 시간이 오래 걸리고 있습니다. 종목 수나 기간을 줄여 다시 시도해보세요.",
    "yaml_error": "전략 YAML 형식을 다시 확인하세요.",
}


def _remote_path() -> str:
    return "/api/backtest/run"


def _status_remote_path(job_id: str) -> str:
    return f"/api/backtest/{job_id}/status"


def _result_remote_path(job_id: str) -> str:
    return f"/api/backtest/{job_id}/result"


def _submit_remote_backtest(request_payload: Dict[str, Any]) -> Dict[str, Any]:
    url = f"{_api_base_url()}{_remote_path()}"
    response = requests.post(
        url,
        headers=_api_headers(),
        json=request_payload,
        timeout=_api_timeout(),
    )
    raw_text = response.text
    try:
        payload = response.json()
    except ValueError as exc:
        raise RuntimeError(
            f"원격 백테스트 응답 파싱 실패: {exc}; body={raw_text[:200]}"
        ) from exc

    if not response.ok:
        raise RuntimeError(
            payload.get("message")
            or payload.get("error")
            or raw_text
            or f"HTTP {response.status_code}"
        )
    if not payload.get("success"):
        raise RuntimeError(payload.get("message") or "원격 백테스트 실행 실패")
    if not payload.get("job_id"):
        raise RuntimeError("원격 백테스트가 job_id 를 반환하지 않았습니다.")
    return payload


def _wait_remote_backtest(job_id: str) -> Dict[str, Any]:
    deadline = datetime.now().timestamp() + _api_timeout()
    last_error: Optional[str] = None

    while datetime.now().timestamp() < deadline:
        status_response = requests.get(
            f"{_api_base_url()}{_status_remote_path(job_id)}",
            headers=_api_headers(),
            timeout=min(_api_timeout(), 30.0),
        )
        raw_text = status_response.text
        try:
            payload = status_response.json()
        except ValueError as exc:
            raise RuntimeError(
                f"원격 백테스트 상태 응답 파싱 실패: {exc}; body={raw_text[:200]}"
            ) from exc

        if not status_response.ok or not payload.get("success"):
            raise RuntimeError(
                payload.get("message") or raw_text or "원격 상태 조회 실패"
            )

        status = payload.get("data") or {}
        state = status.get("state")
        if state == "completed":
            result_response = requests.get(
                f"{_api_base_url()}{_result_remote_path(job_id)}",
                headers=_api_headers(),
                timeout=min(_api_timeout(), 30.0),
            )
            result_text = result_response.text
            try:
                result_payload = result_response.json()
            except ValueError as exc:
                raise RuntimeError(
                    f"원격 백테스트 결과 응답 파싱 실패: {exc}; body={result_text[:200]}"
                ) from exc
            if not result_response.ok or not result_payload.get("success"):
                raise RuntimeError(
                    result_payload.get("message")
                    or result_text
                    or "원격 결과 조회 실패"
                )
            return result_payload

        if state == "failed":
            last_error = (
                status.get("error") or payload.get("message") or "원격 백테스트 실패"
            )
            raise RuntimeError(last_error)

        last_error = payload.get("message")
        import time

        time.sleep(2.0)

    raise RuntimeError(last_error or "원격 백테스트 결과 대기 시간 초과")


def _explicit_costs(
    broker: str | None, commission_rate: float | None, tax_rate: float | None, slippage: float | None
) -> dict[str, Any]:
    """입력한 비용만 보낸다. 생략하면 백테스트 서버가 공식 기본표를 쓴다 — 수수료 기본값은
    broker(kiwoom·toss·ls·kis_bankis·kis_branch)가 있어야 정해진다."""
    costs = {"broker": broker, "commission_rate": commission_rate, "tax_rate": tax_rate, "slippage": slippage}
    return {name: value for name, value in costs.items() if value is not None}


def _prepare_custom_request(
    yaml_content: str,
    symbols: List[str],
    start_date: str,
    end_date: str,
    interval: str,
    initial_capital: float,
    broker: str | None,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
) -> tuple[str, Dict[str, Any]]:
    strategy_name = parse_strategy_name(yaml_content)
    return strategy_name, {
        "yaml_content": yaml_content,
        "symbols": symbols,
        "start_date": start_date,
        "end_date": end_date,
        "interval": interval,
        "initial_capital": initial_capital,
        **_explicit_costs(broker, commission_rate, tax_rate, slippage),
        "mode": _trade_mode(),
    }


def _prepare_preset_request(
    strategy_id: str,
    symbols: List[str],
    start_date: str,
    end_date: str,
    interval: str,
    initial_capital: float,
    param_overrides: Optional[Dict[str, Any]],
    broker: str | None,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
) -> tuple[str, Dict[str, Any]]:
    overrides = param_overrides or {}
    # Validate strategy existence/override keys against the shared YAML template.
    render_preset_yaml(strategy_id, overrides)
    summary = get_preset_summary(strategy_id)
    return summary.name, {
        "strategy_id": strategy_id,
        "symbols": symbols,
        "start_date": start_date,
        "end_date": end_date,
        "interval": interval,
        "initial_capital": initial_capital,
        **_explicit_costs(broker, commission_rate, tax_rate, slippage),
        "param_overrides": overrides,
        "mode": _trade_mode(),
    }


async def _run_backtest_task(job_id: str) -> None:
    async with _BACKTEST_SEMAPHORE:
        job = _job_store.get(job_id)
        if job is None:
            logger.error(f"[MCP job={job_id}] job을 찾을 수 없습니다.")
            return

        job.status = "running"
        _job_store.save(job)

        try:
            submitted = await asyncio.to_thread(
                _submit_remote_backtest, job.request_payload
            )
            job.remote_job_id = submitted.get("job_id")
            _job_store.save(job)
            payload = await asyncio.to_thread(_wait_remote_backtest, job.remote_job_id)
            job.status = "completed"
            job.result = payload.get("data")
        except Exception as exc:
            logger.exception(f"[MCP job={job_id}] 실패")
            err_msg = str(exc)
            err_type = _classify_error(err_msg)
            hint = _ERROR_HINTS.get(err_type, "")
            job.status = "failed"
            job.error = f"{err_msg}\n\n💡 {hint}" if hint else err_msg
        finally:
            job.finished_at = datetime.now()
            _job_store.save(job)


def _submit_job(
    request_kind: Literal["preset", "custom"],
    request_payload: Dict[str, Any],
    strategy_name: str,
    symbols: List[str],
    start_date: str,
    end_date: str,
    initial_capital: float,
    commission_rate: float | None = None,
    tax_rate: float | None = None,
    slippage: float | None = None,
) -> str:
    job_id = str(uuid4())
    job = BacktestJob(
        job_id=job_id,
        status="pending",
        strategy_name=strategy_name,
        symbols=symbols,
        start_date=start_date,
        end_date=end_date,
        request_kind=request_kind,
        request_payload=request_payload,
        _initial_capital=initial_capital,
        _commission_rate=commission_rate,
        _tax_rate=tax_rate,
        _slippage=slippage,
    )
    _job_store.save(job)
    asyncio.create_task(_run_backtest_task(job_id))
    return job_id


def run_backtest(
    yaml_content: str,
    symbols: List[str],
    start_date: str,
    end_date: str,
    interval: str = "1d",
    initial_capital: float = 10_000_000,
    broker: str | None = None,
    commission_rate: float | None = None,
    tax_rate: float | None = None,
    slippage: float | None = None,
) -> dict:
    try:
        strategy_name, payload = _prepare_custom_request(
            yaml_content=yaml_content,
            symbols=symbols,
            start_date=start_date,
            end_date=end_date,
            interval=interval,
            initial_capital=initial_capital,
            broker=broker,
            commission_rate=commission_rate,
            tax_rate=tax_rate,
            slippage=slippage,
        )
        job_id = _submit_job(
            request_kind="custom",
            request_payload=payload,
            strategy_name=strategy_name,
            symbols=symbols,
            start_date=start_date,
            end_date=end_date,
            initial_capital=initial_capital,
            commission_rate=commission_rate,
            tax_rate=tax_rate,
            slippage=slippage,
        )
        return success_response(
            {"job_id": job_id, "status": "running"},
            message="백테스트 시작됨. get_backtest_result(job_id)로 결과를 조회하세요.",
        )
    except ValueError as exc:
        return error_response(f"YAML 파싱 오류: {exc}")
    except Exception as exc:
        logger.exception("run_backtest: job 제출 실패")
        return error_response(str(exc))


def run_preset_backtest(
    strategy_id: str,
    symbols: List[str],
    start_date: str,
    end_date: str,
    interval: str = "1d",
    initial_capital: float = 10_000_000,
    param_overrides: Optional[Dict[str, Any]] = None,
    broker: str | None = None,
    commission_rate: float | None = None,
    tax_rate: float | None = None,
    slippage: float | None = None,
) -> dict:
    try:
        strategy_name, payload = _prepare_preset_request(
            strategy_id=strategy_id,
            symbols=symbols,
            start_date=start_date,
            end_date=end_date,
            interval=interval,
            initial_capital=initial_capital,
            param_overrides=param_overrides,
            broker=broker,
            commission_rate=commission_rate,
            tax_rate=tax_rate,
            slippage=slippage,
        )
        job_id = _submit_job(
            request_kind="preset",
            request_payload=payload,
            strategy_name=strategy_name,
            symbols=symbols,
            start_date=start_date,
            end_date=end_date,
            initial_capital=initial_capital,
            commission_rate=commission_rate,
            tax_rate=tax_rate,
            slippage=slippage,
        )
        return success_response(
            {
                "job_id": job_id,
                "status": "running",
                "strategy_id": strategy_id,
                "strategy_name": strategy_name,
            },
            message="백테스트 시작됨. get_backtest_result(job_id)로 결과를 조회하세요.",
        )
    except ValueError as exc:
        return error_response(
            str(exc),
            details={"available": available_strategy_ids()},
        )
    except Exception as exc:
        logger.exception("run_preset_backtest: job 제출 실패")
        return error_response(str(exc))


def get_backtest_result(job_id: str) -> dict:
    job = _job_store.get(job_id)
    if job is None:
        return error_response(f"job_id '{job_id}'를 찾을 수 없습니다.")
    return _job_to_response(job)


async def get_backtest_result_wait(
    job_id: str,
    poll_interval: float = 3.0,
    timeout: float = 300.0,
) -> dict:
    job = _job_store.get(job_id)
    if job is None:
        return error_response(f"job_id '{job_id}'를 찾을 수 없습니다.")

    elapsed = 0.0
    while elapsed < timeout:
        job = _job_store.get(job_id)
        if job is None:
            return error_response(f"job_id '{job_id}'가 사라졌습니다.")
        if job.status in ("completed", "failed"):
            return _job_to_response(job)
        await asyncio.sleep(poll_interval)
        elapsed += poll_interval

    return success_response(
        {
            "job_id": job_id,
            "status": job.status if job else "unknown",
            "waited_seconds": round(elapsed, 1),
        },
        message=f"타임아웃 ({timeout}초). 백테스트가 아직 실행 중입니다. 다시 호출하세요.",
    )


def _job_to_response(job: BacktestJob) -> dict:
    payload: Dict[str, Any] = {
        "job_id": job.job_id,
        "status": job.status,
        "strategy_name": job.strategy_name,
        "symbols": job.symbols,
        "created_at": job.created_at.isoformat(),
    }
    if job.remote_job_id:
        payload["remote_job_id"] = job.remote_job_id

    if job.status == "completed":
        payload["result"] = job.result
        payload["finished_at"] = (
            job.finished_at.isoformat() if job.finished_at else None
        )
        elapsed = (
            (job.finished_at - job.created_at).total_seconds()
            if job.finished_at
            else 0.0
        )
        payload["elapsed_seconds"] = round(elapsed, 1)
        return success_response(payload, message="백테스트 완료")

    if job.status == "failed":
        payload["error"] = job.error
        return error_response(f"백테스트 실패: {job.error}", details=payload)

    if job.result and "progress" in job.result:
        payload["progress"] = job.result["progress"]
    return success_response(payload, message="백테스트 진행 중...")


def retry_backtest(job_id: str) -> dict:
    job = _job_store.get(job_id)
    if job is None:
        return error_response(f"job_id '{job_id}'를 찾을 수 없습니다.")
    if job.status == "completed":
        return error_response(
            "이미 완료된 백테스트입니다.",
            details={"job_id": job_id, "status": "completed"},
        )
    if job.status in ("pending", "running"):
        return error_response(
            "백테스트가 아직 실행 중입니다.",
            details={"job_id": job_id, "status": job.status},
        )
    if not job.request_payload:
        return error_response("재시도에 필요한 요청 정보가 없습니다.")

    try:
        new_job_id = _submit_job(
            request_kind=job.request_kind,
            request_payload=job.request_payload,
            strategy_name=job.strategy_name,
            symbols=job.symbols,
            start_date=job.start_date,
            end_date=job.end_date,
            initial_capital=job._initial_capital,
            commission_rate=job._commission_rate,
            tax_rate=job._tax_rate,
            slippage=job._slippage,
        )
        return success_response(
            {
                "new_job_id": new_job_id,
                "original_job_id": job_id,
                "status": "running",
                "strategy_name": job.strategy_name,
                "symbols": job.symbols,
            },
            message="재시도 시작됨. get_backtest_result(new_job_id)로 결과를 조회하세요.",
        )
    except Exception as exc:
        logger.exception("retry_backtest: job 제출 실패")
        return error_response(str(exc))


_SUPPORTED_METRICS = (
    "sharpe_ratio",
    "sortino_ratio",
    "calmar_ratio",
    "total_return",
    "annual_return",
    "max_drawdown",
    "win_rate",
    "profit_loss_ratio",
    "profit_factor",
)


def _validate_metric(metric: str) -> None:
    if metric not in _SUPPORTED_METRICS:
        raise ValueError(
            f"unsupported metric: {metric}. supported: {', '.join(_SUPPORTED_METRICS)}"
        )


def _extract_metric(result_data: Optional[Dict[str, Any]], metric: str) -> float:
    # 모르는 지표는 0.0 으로 덮지 않는다(최적화가 아무 조합이나 "최고"로 고르게 된다).
    _validate_metric(metric)
    if not result_data:
        return 0.0
    m = result_data.get("metrics", {})
    lookup: Dict[str, float] = {
        "sharpe_ratio": m.get("risk", {}).get("sharpe_ratio", 0.0),
        "sortino_ratio": m.get("risk", {}).get("sortino_ratio", 0.0),
        "calmar_ratio": m.get("risk", {}).get("calmar_ratio", 0.0),
        "total_return": m.get("basic", {}).get("total_return", 0.0),
        "annual_return": m.get("basic", {}).get("annual_return", 0.0),
        "max_drawdown": m.get("basic", {}).get("max_drawdown", 0.0),
        "win_rate": m.get("trading", {}).get("win_rate", 0.0),
        "profit_loss_ratio": m.get("trading", {}).get("profit_loss_ratio", 0.0),
        "profit_factor": m.get("trading", {}).get("profit_factor", 0.0),
    }
    return float(lookup[metric])


def _build_comparison(runs: List[Dict[str, Any]]) -> Dict[str, Any]:
    successful = [r for r in runs if r.get("status") == "completed" and r.get("result")]

    def _row(run: Dict[str, Any]) -> Dict[str, Any]:
        res = run.get("result") or {}
        return {
            "job_id": run.get("job_id"),
            "strategy_name": run.get("strategy_name") or res.get("strategy_name", ""),
            "symbols": run.get("symbols") or res.get("symbols", []),
            "sharpe_ratio": _extract_metric(res, "sharpe_ratio"),
            "total_return": _extract_metric(res, "total_return"),
            "annual_return": _extract_metric(res, "annual_return"),
            "max_drawdown": _extract_metric(res, "max_drawdown"),
            "win_rate": _extract_metric(res, "win_rate"),
        }

    return {
        "total_submitted": len(runs),
        "completed": len(successful),
        "failed": len(runs) - len(successful),
        "comparison": {
            "by_sharpe": [
                _row(run)
                for run in sorted(
                    successful,
                    key=lambda item: _extract_metric(
                        item.get("result"), "sharpe_ratio"
                    ),
                    reverse=True,
                )
            ],
            "by_return": [
                _row(run)
                for run in sorted(
                    successful,
                    key=lambda item: _extract_metric(
                        item.get("result"), "total_return"
                    ),
                    reverse=True,
                )
            ],
            "by_drawdown": [
                _row(run)
                for run in sorted(
                    successful,
                    key=lambda item: _extract_metric(
                        item.get("result"), "max_drawdown"
                    ),
                )
            ],
        },
    }


async def run_batch_backtest(
    items: List[Dict[str, Any]],
    start_date: str,
    end_date: str,
    interval: str = "1d",
    initial_capital: float = 10_000_000,
    broker: str | None = None,
    commission_rate: float | None = None,
    tax_rate: float | None = None,
) -> dict:
    if not items:
        return error_response("items가 비어있습니다.")

    job_ids: List[str] = []
    submission_errors: List[Dict[str, Any]] = []

    for index, item in enumerate(items):
        try:
            symbols = item.get("symbols") or []
            if not symbols:
                submission_errors.append(
                    {"index": index, "error": "symbols 누락", "item": item}
                )
                continue

            if "strategy_id" in item:
                request_interval = item.get("interval", interval)
                strategy_name, payload = _prepare_preset_request(
                    strategy_id=item["strategy_id"],
                    symbols=symbols,
                    start_date=start_date,
                    end_date=end_date,
                    interval=request_interval,
                    initial_capital=initial_capital,
                    param_overrides=item.get("param_overrides"),
                    broker=broker,
                    commission_rate=commission_rate,
                    tax_rate=tax_rate,
                    slippage=item.get("slippage"),
                )
                jid = _submit_job(
                    request_kind="preset",
                    request_payload=payload,
                    strategy_name=strategy_name,
                    symbols=symbols,
                    start_date=start_date,
                    end_date=end_date,
                    initial_capital=initial_capital,
                    commission_rate=commission_rate,
                    tax_rate=tax_rate,
                    slippage=item.get("slippage"),
                )
            elif "yaml_content" in item:
                request_interval = item.get("interval", interval)
                strategy_name, payload = _prepare_custom_request(
                    yaml_content=item["yaml_content"],
                    symbols=symbols,
                    start_date=start_date,
                    end_date=end_date,
                    interval=request_interval,
                    initial_capital=initial_capital,
                    broker=broker,
                    commission_rate=commission_rate,
                    tax_rate=tax_rate,
                    slippage=item.get("slippage"),
                )
                jid = _submit_job(
                    request_kind="custom",
                    request_payload=payload,
                    strategy_name=strategy_name,
                    symbols=symbols,
                    start_date=start_date,
                    end_date=end_date,
                    initial_capital=initial_capital,
                    commission_rate=commission_rate,
                    tax_rate=tax_rate,
                    slippage=item.get("slippage"),
                )
            else:
                submission_errors.append(
                    {
                        "index": index,
                        "error": "strategy_id 또는 yaml_content 필요",
                        "item": item,
                    }
                )
                continue

            job_ids.append(jid)
        except Exception as exc:
            submission_errors.append({"index": index, "error": str(exc), "item": item})

    if not job_ids:
        return error_response(
            "제출된 job이 없습니다.", details={"errors": submission_errors}
        )

    wait_results = await asyncio.gather(
        *[get_backtest_result_wait(jid) for jid in job_ids]
    )

    runs: List[Dict[str, Any]] = []
    for jid, resp in zip(job_ids, wait_results):
        job = _job_store.get(jid)
        resp_data = resp.get("data", {}) if resp.get("success") else {}
        runs.append(
            {
                "job_id": jid,
                "status": resp_data.get("status", "failed"),
                "strategy_name": job.strategy_name if job else "",
                "symbols": job.symbols if job else [],
                "result": resp_data.get("result"),
                "error": resp.get("error") if not resp.get("success") else None,
                "elapsed_seconds": resp_data.get("elapsed_seconds"),
            }
        )

    comparison = _build_comparison(runs)
    comparison["job_ids"] = job_ids
    comparison["submission_errors"] = submission_errors
    comparison["runs"] = runs

    return success_response(
        comparison,
        message=f"배치 백테스트 완료: {comparison['completed']}/{comparison['total_submitted']}개 성공",
    )


async def _run_optimize_task(
    parent_job_id: str,
    strategy_id: str,
    symbols: List[str],
    start_date: str,
    end_date: str,
    interval: str,
    param_combinations: List[Dict[str, Any]],
    target: str,
    initial_capital: float,
    broker: str | None,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None = None,
) -> None:
    parent_job = _job_store.get(parent_job_id)
    if parent_job is None:
        return

    total = len(param_combinations)
    parent_job.status = "running"
    parent_job.result = {"progress": {"done": 0, "total": total}}
    _job_store.save(parent_job)

    sub_job_ids: List[Optional[str]] = []
    for params in param_combinations:
        try:
            strategy_name, payload = _prepare_preset_request(
                strategy_id=strategy_id,
                symbols=symbols,
                start_date=start_date,
                end_date=end_date,
                interval=interval,
                initial_capital=initial_capital,
                param_overrides=params,
                broker=broker,
                commission_rate=commission_rate,
                tax_rate=tax_rate,
                slippage=slippage,
            )
            jid = _submit_job(
                request_kind="preset",
                request_payload=payload,
                strategy_name=strategy_name,
                symbols=symbols,
                start_date=start_date,
                end_date=end_date,
                initial_capital=initial_capital,
                commission_rate=commission_rate,
                tax_rate=tax_rate,
                slippage=slippage,
            )
            sub_job_ids.append(jid)
        except Exception as exc:
            logger.warning(
                f"[optimize parent={parent_job_id}] sub-job 제출 실패 params={params}: {exc}"
            )
            sub_job_ids.append(None)

    done_count = 0

    async def _wait_one(
        params: Dict[str, Any], sub_jid: Optional[str]
    ) -> Dict[str, Any]:
        nonlocal done_count
        if sub_jid is None:
            done_count += 1
            pj = _job_store.get(parent_job_id)
            if pj and pj.result:
                pj.result = {
                    **pj.result,
                    "progress": {"done": done_count, "total": total},
                }
                _job_store.save(pj)
            return {
                "params": params,
                "job_id": None,
                "status": "failed",
                "error": "sub-job 제출 실패",
                "result": None,
            }

        resp = await get_backtest_result_wait(sub_jid)
        done_count += 1
        pj = _job_store.get(parent_job_id)
        if pj and pj.result:
            pj.result = {**pj.result, "progress": {"done": done_count, "total": total}}
            _job_store.save(pj)

        resp_data = resp.get("data", {}) if resp.get("success") else {}
        return {
            "params": params,
            "job_id": sub_jid,
            "status": resp_data.get("status", "failed"),
            "result": resp_data.get("result"),
            "error": resp.get("error") if not resp.get("success") else None,
        }

    all_run_results: List[Dict[str, Any]] = await asyncio.gather(
        *[
            _wait_one(params, sub_jid)
            for params, sub_jid in zip(param_combinations, sub_job_ids)
        ]
    )

    successful = [
        r for r in all_run_results if r.get("status") == "completed" and r.get("result")
    ]
    minimize_targets = {"max_drawdown"}
    if successful:
        if target in minimize_targets:
            best: Optional[Dict[str, Any]] = min(
                successful, key=lambda r: _extract_metric(r.get("result"), target)
            )
        else:
            best = max(
                successful, key=lambda r: _extract_metric(r.get("result"), target)
            )
    else:
        best = None

    final_result: Dict[str, Any] = {
        "best_params": best["params"] if best else None,
        "best_job_id": best["job_id"] if best else None,
        "best_metrics": {
            "sharpe_ratio": _extract_metric(best.get("result"), "sharpe_ratio"),
            "total_return": _extract_metric(best.get("result"), "total_return"),
            "annual_return": _extract_metric(best.get("result"), "annual_return"),
            "max_drawdown": _extract_metric(best.get("result"), "max_drawdown"),
            "win_rate": _extract_metric(best.get("result"), "win_rate"),
        }
        if best
        else None,
        "target": target,
        "total_runs": total,
        "successful_runs": len(successful),
        "failed_runs": total - len(successful),
        "all_runs": [
            {
                "params": r["params"],
                "job_id": r.get("job_id"),
                "status": r.get("status"),
                "sharpe_ratio": _extract_metric(r.get("result"), "sharpe_ratio"),
                "total_return": _extract_metric(r.get("result"), "total_return"),
                "max_drawdown": _extract_metric(r.get("result"), "max_drawdown"),
                "win_rate": _extract_metric(r.get("result"), "win_rate"),
                "error": r.get("error"),
            }
            for r in all_run_results
        ],
        "progress": {"done": total, "total": total},
    }

    pj = _job_store.get(parent_job_id)
    if pj:
        pj.status = "completed"
        pj.result = final_result
        pj.finished_at = datetime.now()
        _job_store.save(pj)


def run_optimize(
    strategy_id: str,
    symbols: List[str],
    start_date: str,
    end_date: str,
    parameters: List[Dict[str, Any]],
    interval: str = "1d",
    search_type: str = "grid",
    max_samples: int = 20,
    target: str = "sharpe_ratio",
    initial_capital: float = 10_000_000,
    broker: str | None = None,
    commission_rate: float | None = None,
    tax_rate: float | None = None,
    seed: Optional[int] = None,
    slippage: float | None = None,
) -> dict:
    try:
        render_preset_yaml(strategy_id)
    except Exception as exc:
        return error_response(f"전략 검증 실패: {exc}")

    try:
        _validate_metric(target)
    except ValueError as exc:
        return error_response(str(exc))

    try:
        param_combinations = build_parameter_combinations(
            parameters=parameters,
            search_type=search_type,
            max_samples=max_samples,
            seed=seed,
        )
        total_combinations = len(param_combinations)
    except Exception as exc:
        return error_response(f"파라미터 그리드 생성 실패: {exc}")

    if total_combinations == 0:
        return error_response("파라미터 조합이 없습니다. parameters 범위를 확인하세요.")

    parent_job_id = str(uuid4())
    parent_job = BacktestJob(
        job_id=parent_job_id,
        status="pending",
        strategy_name=f"{strategy_id} [optimize/{search_type}]",
        symbols=symbols,
        start_date=start_date,
        end_date=end_date,
        _initial_capital=initial_capital,
        _commission_rate=commission_rate,
        _tax_rate=tax_rate,
        _slippage=slippage,
    )
    parent_job.result = {"progress": {"done": 0, "total": total_combinations}}
    _job_store.save(parent_job)

    asyncio.create_task(
        _run_optimize_task(
            parent_job_id=parent_job_id,
            strategy_id=strategy_id,
            symbols=symbols,
            start_date=start_date,
            end_date=end_date,
            interval=interval,
            param_combinations=param_combinations,
            target=target,
            initial_capital=initial_capital,
            broker=broker,
            commission_rate=commission_rate,
            tax_rate=tax_rate,
            slippage=slippage,
        )
    )

    return success_response(
        {
            "job_id": parent_job_id,
            "status": "running",
            "strategy_id": strategy_id,
            "search_type": search_type,
            "total_combinations": total_combinations,
            "target": target,
        },
        message=f"최적화 시작됨 ({total_combinations}개 조합). get_backtest_result(job_id)로 진행/결과를 조회하세요.",
    )
