from __future__ import annotations

from kis_mcp.tools import report


def get_report_json(job_id: str = "job-1") -> dict[str, object]:
    return report.get_report(job_id, format="json")
