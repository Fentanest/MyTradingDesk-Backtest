from __future__ import annotations

from kis_mcp_report_call_support import get_report_json
from kis_mcp_report_job_support import seed_completed_report_job


def get_completed_report_response(monkeypatch, tmp_path):
    seed_completed_report_job(monkeypatch, tmp_path)
    return get_report_json("job-1")
