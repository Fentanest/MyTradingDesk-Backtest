"""LEAN backtester HTTP composition root.

P4c removes the dormant context-service candle client and its environment
wiring. Historical data is injected only through ``HistoricalCandleStore``.
"""

from __future__ import annotations

import asyncio
import logging
import os
from contextlib import asynccontextmanager
from pathlib import Path

from fastapi import FastAPI, HTTPException, Query
from fastapi.responses import JSONResponse

from .gateway_client import GatewayClient
from .http_errors import error_response, install_error_handlers, user_error
from .jobs import JobStore
from .schemas import (
    BacktestResponse,
    BacktestRunRequest,
    DeleteJobResponse,
    JobListResponse,
    JobStatusResponse,
)
from .service import LeanBacktestError, LeanBacktestService

logger = logging.getLogger(__name__)


def build_service() -> LeanBacktestService:
    data_root = Path(os.environ.get("DATA_ROOT", "/app/data"))
    workspace_root = Path(os.environ.get("LEAN_WORKSPACE_ROOT", str(data_root / "workspace" / "lean")))
    gateway_url = os.environ.get(
        "TRADING_API_GATEWAY_URL",
        os.environ.get("KIS_API_BASE_URL", "http://api-gateway:2997"),
    )
    timeout_seconds = int(os.environ.get("LEAN_BACKTEST_TIMEOUT_SECONDS", "900"))
    image_pull_timeout_seconds = int(os.environ.get("LEAN_IMAGE_PULL_TIMEOUT_SECONDS", "1800"))
    max_concurrent_runs = int(os.environ.get("LEAN_MAX_CONCURRENT_RUNS", "2"))
    return LeanBacktestService(
        gateway=GatewayClient(
            gateway_url,
            timeout=float(os.environ.get("KIS_API_TIMEOUT", "60")),
        ),
        jobs=JobStore(workspace_root / "_job_state"),
        workspace_root=workspace_root,
        data_root=data_root,
        timeout_seconds=timeout_seconds,
        image_pull_timeout_seconds=image_pull_timeout_seconds,
        max_concurrent_runs=max_concurrent_runs,
    )


def create_app(service: LeanBacktestService | None = None) -> FastAPI:
    runtime = service or build_service()

    @asynccontextmanager
    async def lifespan(_: FastAPI):
        recover = getattr(runtime, "recover_stale_lean_containers", None)
        if callable(recover):
            await recover()
        yield

    app = FastAPI(title="KIS Lean Backtester", version="0.1.0", lifespan=lifespan)
    install_error_handlers(app)
    app.state.service = runtime

    @app.post("/api/strategy/check")
    async def strategy_check(body: dict):
        from .strategy_check import check_strategy
        return await asyncio.to_thread(check_strategy, body)

    @app.exception_handler(LeanBacktestError)
    async def lean_backtest_error_handler(_, exc: LeanBacktestError) -> JSONResponse:
        code, message = user_error(str(exc), exc.path)
        logger.warning("LEAN backtest request rejected: %s", exc, exc_info=True)
        return error_response(400, {"success": False, "error_code": code, "reason": str(exc)}, message=message)

    # Track 12: filesystem/container failures are surfaced by real requests;
    # speculative work is not launched from readiness. Cross-service probing
    # is kept in API Gateway to avoid dependency cycles.
    def health_payload(status: str) -> dict[str, object]:
        return {
            "status": status,
            "service": "lean-backtester",
            "workspace_root": str(runtime.workspace_root),
            "data_root": str(runtime.data_root),
            "max_concurrent_runs": getattr(runtime, "max_concurrent_runs", 1),
        }

    @app.get("/health/live")
    async def health_live() -> dict[str, object]:
        return health_payload("live")

    @app.get("/health/ready")
    async def health_ready() -> dict[str, object]:
        return health_payload("ready")

    @app.get("/api/health")
    async def health() -> dict[str, object]:
        return health_payload("healthy")

    @app.post("/api/backtest/run", response_model=BacktestResponse)
    async def run_backtest(request: BacktestRunRequest) -> BacktestResponse:
        try:
            job_id = await runtime.submit(request)
        except LeanBacktestError as exc:
            return await lean_backtest_error_handler(None, exc)
        return BacktestResponse(success=True, job_id=job_id, status="running")

    @app.get("/api/backtest/confirmed-end-date")
    async def confirmed_end_date(symbols: str = Query(max_length=256), interval: str = "1d", market: str = "kr", venue: str = "krx"):
        from .historical_store import CandleStoreError, HistoricalCandleStore
        try:
            store = HistoricalCandleStore(runtime.data_root, "")
            value = store.latest_confirmed_end_date(symbols.split(","), interval, market, venue)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=str(exc) or "요청 파라미터를 확인하세요.") from exc
        except (OSError, CandleStoreError) as exc:
            raise HTTPException(status_code=503, detail="마지막 확정 봉을 확인할 수 없습니다. 종료일을 직접 선택하세요.") from exc
        return {"success": True, "data": {"end_date": value}}

    @app.get("/api/backtest/jobs", response_model=JobListResponse)
    async def list_jobs() -> JobListResponse:
        return JobListResponse(success=True, data=await runtime.get_jobs())

    @app.get("/api/backtest/{job_id}/status", response_model=JobStatusResponse)
    async def get_status(job_id: str) -> JobStatusResponse:
        status = await runtime.get_status(job_id)
        if status is None:
            raise HTTPException(status_code=404, detail="백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요.")
        return JobStatusResponse(success=True, data=status)

    @app.get("/api/backtest/{job_id}/result", response_model=BacktestResponse)
    async def get_result(job_id: str) -> BacktestResponse:
        status = await runtime.get_status(job_id)
        if status is None:
            raise HTTPException(status_code=404, detail="백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요.")
        if status["state"] != "completed":
            if status["state"] == "failed":
                return BacktestResponse(success=False, message=status.get("error") or "백테스트에 실패했습니다. 실행 조건을 확인한 뒤 다시 실행해 주세요.")
            raise HTTPException(status_code=409, detail="백테스트가 아직 완료되지 않았습니다. 완료 후 다시 확인해 주세요.")
        result = await runtime.get_result(job_id)
        return BacktestResponse(success=True, data=result)

    @app.post("/api/backtest/{job_id}/cancel")
    async def cancel_job(job_id: str) -> dict[str, object]:
        outcome = await runtime.cancel(job_id)
        if outcome == "not_found":
            raise HTTPException(status_code=404, detail="백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요.")
        if outcome == "conflict":
            raise HTTPException(status_code=409, detail="이미 끝났거나 취소된 백테스트는 취소할 수 없습니다.")
        return {"success": True, "job_id": job_id, "status": "cancelled"}

    @app.delete("/api/backtest/{job_id}", response_model=DeleteJobResponse)
    async def delete_job(job_id: str) -> DeleteJobResponse:
        deleted = await runtime.delete(job_id)
        if not deleted:
            raise HTTPException(status_code=404, detail="백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요.")
        return DeleteJobResponse(success=True, job_id=job_id, message="백테스트 작업을 삭제했습니다.")

    return app


app = create_app()
