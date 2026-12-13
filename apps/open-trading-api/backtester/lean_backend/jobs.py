from __future__ import annotations

import asyncio
import json
import logging
import os
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

logger = logging.getLogger(__name__)


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).isoformat()


@dataclass
class JobRecord:
    job_id: str
    state: str
    progress: int
    strategy_name: str
    symbols: list[str]
    start_date: str
    end_date: str
    interval: str
    created_at: str = field(default_factory=utc_now_iso)
    updated_at: str = field(default_factory=utc_now_iso)
    result: dict[str, Any] | None = None
    error: str | None = None
    logs: list[str] = field(default_factory=list)

    def snapshot(self) -> dict[str, Any]:
        snapshot = {
            "job_id": self.job_id,
            "state": self.state,
            "progress": self.progress,
            "strategy_name": self.strategy_name,
            "symbols": list(self.symbols),
            "start_date": self.start_date,
            "end_date": self.end_date,
            "interval": self.interval,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "result_available": self.result is not None,
            "error": self.error,
            "logs": list(self.logs),
        }
        if isinstance(self.result, dict):
            snapshot["data_warnings_count"] = len(self.result.get("data_warnings") or [])
            snapshot["membership_ledger_unavailable"] = any(
                isinstance(evidence, dict) and evidence.get("status") == "ledger_unavailable"
                for evidence in (self.result.get("membership_evidence") or [])
            )
        return snapshot

    def to_dict(self) -> dict[str, Any]:
        return {
            "job_id": self.job_id,
            "state": self.state,
            "progress": self.progress,
            "strategy_name": self.strategy_name,
            "symbols": list(self.symbols),
            "start_date": self.start_date,
            "end_date": self.end_date,
            "interval": self.interval,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "result": self.result,
            "error": self.error,
            "logs": list(self.logs),
        }

    @classmethod
    def from_dict(cls, payload: dict[str, Any]) -> "JobRecord":
        return cls(
            job_id=str(payload["job_id"]),
            state=str(payload["state"]),
            progress=int(payload.get("progress", 0)),
            strategy_name=str(payload.get("strategy_name", "")),
            symbols=[str(symbol) for symbol in payload.get("symbols", [])],
            start_date=str(payload.get("start_date", "")),
            end_date=str(payload.get("end_date", "")),
            interval=str(payload.get("interval", "1d")),
            created_at=str(payload.get("created_at", utc_now_iso())),
            updated_at=str(payload.get("updated_at", utc_now_iso())),
            result=payload.get("result"),
            error=payload.get("error"),
            logs=[str(message) for message in payload.get("logs", [])],
        )


class JobStore:
    def __init__(self, root: Path | None = None) -> None:
        self._items: dict[str, JobRecord] = {}
        self._lock = asyncio.Lock()
        self.root = root
        if self.root is not None:
            try:
                self.root.mkdir(parents=True, exist_ok=True)
                self._load_existing()
                self._mark_incomplete_jobs_interrupted()
            except OSError as exc:
                logger.warning("job store disk unavailable, falling back to memory: %s: %s", self.root, exc)
                self.root = None

    def _path(self, job_id: str) -> Path | None:
        if self.root is None:
            return None
        return self.root / f"{job_id}.json"

    def _load_existing(self) -> None:
        if self.root is None:
            return
        for path in self.root.glob("*.json"):
            try:
                payload = json.loads(path.read_text(encoding="utf-8"))
                job = JobRecord.from_dict(payload)
            except Exception as exc:
                logger.warning("skipping unreadable job file %s: %s", path, exc)
                continue
            self._items[job.job_id] = job

    def _persist(self, job: JobRecord) -> None:
        path = self._path(job.job_id)
        if path is None:
            return
        tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
        try:
            tmp.write_text(
                json.dumps(job.to_dict(), ensure_ascii=False, indent=2),
                encoding="utf-8",
            )
            os.replace(tmp, path)
        except BaseException:
            tmp.unlink(missing_ok=True)
            raise

    def _mark_incomplete_jobs_interrupted(self) -> None:
        for job in self._items.values():
            if job.state not in {"queued", "running"}:
                continue
            job.state = "failed"
            job.progress = 100
            if not job.error:
                job.error = "서버가 재시작되어 백테스트가 중단되었습니다. 다시 실행해 주세요."
            job.logs.append("서버 재시작으로 작업 중단. 다시 실행해 주세요.")
            job.updated_at = utc_now_iso()
            self._persist(job)

    def _delete_persisted(self, job_id: str) -> None:
        path = self._path(job_id)
        if path is None:
            return
        path.unlink(missing_ok=True)

    async def create(
        self,
        *,
        job_id: str,
        strategy_name: str,
        symbols: list[str],
        start_date: str,
        end_date: str,
        interval: str,
    ) -> JobRecord:
        async with self._lock:
            job = JobRecord(
                job_id=job_id,
                state="queued",
                progress=0,
                strategy_name=strategy_name,
                symbols=list(symbols),
                start_date=start_date,
                end_date=end_date,
                interval=interval,
            )
            self._items[job_id] = job
            self._persist(job)
            return job

    async def list(self) -> list[dict[str, Any]]:
        async with self._lock:
            items = sorted(
                self._items.values(),
                key=lambda item: item.created_at,
                reverse=True,
            )
            return [item.snapshot() for item in items]

    async def get(self, job_id: str) -> JobRecord | None:
        async with self._lock:
            return self._items.get(job_id)

    async def update(
        self,
        job_id: str,
        *,
        state: str | None = None,
        progress: int | None = None,
        strategy_name: str | None = None,
        error: str | None = None,
        result: dict[str, Any] | None = None,
        append_log: str | None = None,
    ) -> JobRecord | None:
        async with self._lock:
            job = self._items.get(job_id)
            if job is None or job.state == "cancelled":
                return job
            if state is not None:
                job.state = state
            if progress is not None:
                job.progress = progress
            if strategy_name is not None and strategy_name.strip():
                job.strategy_name = strategy_name.strip()
            if error is not None:
                job.error = error
            if result is not None:
                job.result = result
            if append_log is not None and append_log.strip():
                job.logs.append(append_log.strip())
            job.updated_at = utc_now_iso()
            self._persist(job)
            return job

    async def cancel(self, job_id: str) -> str:
        """대기·실행 중 작업만 원자적으로 cancelled 로 바꾼다. 그 밖의 상태는 건드리지 않는다."""
        async with self._lock:
            job = self._items.get(job_id)
            if job is None:
                return "not_found"
            if job.state not in {"queued", "pending", "running"}:
                return "conflict"
            job.state = "cancelled"
            job.progress = 100
            job.logs.append("사용자가 백테스트를 취소했습니다.")
            job.updated_at = utc_now_iso()
            self._persist(job)
            return "cancelled"

    async def delete(self, job_id: str) -> JobRecord | None:
        async with self._lock:
            job = self._items.pop(job_id, None)
            if job is not None:
                self._delete_persisted(job_id)
            return job
