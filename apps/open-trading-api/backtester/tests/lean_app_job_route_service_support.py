from __future__ import annotations


class JobRouteService:
    def __init__(self) -> None:
        self.workspace_root = "/tmp/workspace"
        self.data_root = "/tmp/data"

    async def get_status(self, job_id: str):
        return {"job_id": job_id, "state": "completed", "result_available": True}

    async def get_result(self, job_id: str):
        return {"run_id": job_id}

    async def delete(self, job_id: str):
        return True
