from __future__ import annotations

import json
from pathlib import Path
from typing import Any


def install_successful_run_capture(monkeypatch: Any, results_dir: Path) -> dict[str, list[str]]:
    captured: dict[str, list[str]] = {}

    class Result:
        returncode = 0
        stdout = ""
        stderr = ""

    def fake_run(cmd, capture_output, text, timeout, encoding=None, errors=None):
        captured["cmd"] = cmd
        (results_dir / "Algorithm.json").write_text(
            json.dumps({"statistics": {}, "orders": {}, "charts": {}})
        )
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)
    return captured
