from __future__ import annotations

from kis_mcp_optimize_runtime_support import prepare_optimize_runtime
from kis_mcp_optimize_schedule_support import run_optimize_and_capture_schedule


def run_optimize_with_local_parameter_grid(monkeypatch, tmp_path):
    store = prepare_optimize_runtime(monkeypatch, tmp_path)
    response, scheduled = run_optimize_and_capture_schedule(monkeypatch)
    return store, response, scheduled
