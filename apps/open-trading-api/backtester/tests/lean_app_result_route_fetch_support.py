from __future__ import annotations

from httpx import Response


def fetch_job_result(client, job_id: str) -> Response:
    return client.get(f"/api/backtest/{job_id}/result")
