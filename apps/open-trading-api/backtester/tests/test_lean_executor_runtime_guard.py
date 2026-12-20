from __future__ import annotations

import subprocess

import pytest

from kis_backtest.lean.executor import LEAN_CONTAINER_LABEL, LeanExecutor
from lean_executor_mount_path_support import prepare_translated_mount_project
from lean_executor_mount_test_support import run_executor_with_translated_mounts


def test_run_names_and_resource_limits_each_container(monkeypatch, tmp_path) -> None:
    monkeypatch.setenv("LEAN_CONTAINER_MEMORY", "3g")
    monkeypatch.setenv("LEAN_CONTAINER_CPUS", "1.5")
    monkeypatch.setenv("LEAN_CONTAINER_PIDS_LIMIT", "256")

    cmd, _ = run_executor_with_translated_mounts(monkeypatch, tmp_path)

    assert cmd[cmd.index("--name") + 1] == "mtd-lean-job-1"
    assert cmd[cmd.index("--label") + 1] == LEAN_CONTAINER_LABEL
    assert cmd[cmd.index("--memory") + 1] == "3g"
    assert cmd[cmd.index("--cpus") + 1] == "1.5"
    assert cmd[cmd.index("--pids-limit") + 1] == "256"


def test_timeout_force_removes_the_exact_run_container(monkeypatch, tmp_path) -> None:
    project, _, _ = prepare_translated_mount_project(monkeypatch, tmp_path)
    removed: list[str] = []

    def time_out(cmd, capture_output, text, timeout, encoding=None, errors=None):
        raise subprocess.TimeoutExpired(cmd=cmd, timeout=timeout)

    monkeypatch.setattr("subprocess.run", time_out)
    monkeypatch.setattr(
        LeanExecutor,
        "_remove_container",
        classmethod(lambda cls, name: removed.append(name)),
    )

    with pytest.raises(RuntimeError, match="타임아웃"):
        LeanExecutor.run(project, timeout=1)

    assert removed == ["mtd-lean-job-1"]


def test_stale_cleanup_targets_only_owned_label(monkeypatch) -> None:
    calls: list[list[str]] = []

    class Result:
        def __init__(self, stdout: str = "", returncode: int = 0) -> None:
            self.stdout = stdout
            self.returncode = returncode
            self.stderr = ""

    def fake_run(cmd, capture_output, text, timeout, encoding=None, errors=None):
        calls.append(cmd)
        return Result("abc\ndef\n") if cmd[1:3] == ["ps", "-aq"] else Result()

    monkeypatch.setattr("subprocess.run", fake_run)

    assert LeanExecutor.cleanup_stale_containers() == 2
    assert calls[0] == [
        "docker",
        "ps",
        "-aq",
        "--filter",
        f"label={LEAN_CONTAINER_LABEL}",
    ]
    assert calls[1] == ["docker", "rm", "-f", "abc", "def"]
