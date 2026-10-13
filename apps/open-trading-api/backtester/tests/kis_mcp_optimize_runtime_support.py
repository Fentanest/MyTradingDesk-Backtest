from __future__ import annotations

from kis_mcp_optimize_preset_support import install_optimize_preset_stubs
from kis_mcp_test_support import use_temp_job_store


def prepare_optimize_runtime(monkeypatch, tmp_path):
    store = use_temp_job_store(monkeypatch, tmp_path)
    install_optimize_preset_stubs(monkeypatch)
    return store
