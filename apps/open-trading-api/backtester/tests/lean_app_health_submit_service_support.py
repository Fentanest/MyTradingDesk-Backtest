from __future__ import annotations


class HealthSubmitService:
    def __init__(self) -> None:
        self.workspace_root = "/tmp/workspace"
        self.data_root = "/tmp/data"

    async def submit(self, request):
        return "job-123"

    async def get_jobs(self):
        return [{"job_id": "job-123", "state": "running"}]
