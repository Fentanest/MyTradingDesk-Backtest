from __future__ import annotations

from httpx import Response


def delete_job(client, job_id: str) -> Response:
    return client.delete(f"/api/backtest/{job_id}")
