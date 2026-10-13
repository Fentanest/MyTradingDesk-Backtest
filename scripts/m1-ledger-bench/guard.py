"""Resource guard, network isolation proof, and 50 ms process sampling.

Builds are not measurement children.  They use the separately approved 4 GiB,
four-CPU, 3600-second envelope; applying the 2 GiB/one-CPU measurement cap to
rustc was rejected after it produced only OOM/timeout observations.

The four-hour experiment clock starts before the first preflight child.  A
guard may need bounded teardown after its work deadline, so work time and
cleanup overrun are reported separately instead of silently extending the
budget available to a later child.
"""

from __future__ import annotations

import json
import os
import resource
import shutil
import signal
import subprocess
import sys
import time
import uuid
from pathlib import Path

from common import (
    REPO_ROOT,
    append_jsonl,
    safe_env,
    systemd_env,
    utc_now,
    write_json_atomic,
    write_json_new,
)

LIMITS = {
    "smoke": {"memory_max": 268_435_456, "memory_high": 201_326_592, "pids": 64, "wall": 30},
    "generator": {"memory_max": 268_435_456, "memory_high": 201_326_592, "pids": 64, "wall": 180},
    "measurement_single": {"memory_max": 2_147_483_648, "memory_high": 1_610_612_736, "pids": 128, "wall": 180},
    "measurement_sequence": {"memory_max": 2_147_483_648, "memory_high": 1_610_612_736, "pids": 128, "wall": 1_800},
    "build": {
        "memory_max": 4_294_967_296,
        "memory_high": 3_221_225_472,
        "pids": 128,
        "wall": 3_600,
        "cpu_quota_percent": 400,
        "cargo_build_jobs": 4,
    },
}

# This host permits an unprivileged user+network+mount namespace only when the
# mount propagation change is suppressed.  A fresh procfs/sysfs mount is
# denied by the host AppArmor policy, so /proc from the parent mount namespace
# remains mounted; its network files still follow the new network namespace.
# /proc/net is therefore authoritative.  /sys/class/net is evidence only.
ISOLATION_COMMAND = ["unshare", "-Unm", "--propagation", "unchanged", "--"]


def _run_capture(command: list[str], timeout: int = 20) -> dict[str, object]:
    try:
        completed = subprocess.run(command, env=systemd_env(), text=True, stdout=subprocess.PIPE,
                                   stderr=subprocess.STDOUT, timeout=timeout, check=False)
        return {"command": command, "exit_code": completed.returncode, "output": completed.stdout[-16_384:]}
    except (OSError, subprocess.TimeoutExpired) as error:
        return {"command": command, "exit_code": None, "output": str(error)}


def preflight(run_root: Path) -> dict[str, object]:
    budget_started_at = utc_now()
    budget_deadline = time.monotonic() + 14_400
    unit = f"m1-preflight-{uuid.uuid4().hex[:12]}"
    shell = (
        "cg=$(awk -F: '$1==\"0\"{print $3}' /proc/self/cgroup); "
        "base=/sys/fs/cgroup$cg; printf 'CGROUP=%s\\n' \"$cg\"; "
        "for f in memory.max memory.high memory.swap.max cpu.max pids.max; do "
        "printf '%s=' \"$f\"; cat \"$base/$f\"; done"
    )
    cgroup = _run_capture([
        "systemd-run", "--user", "--wait", "--pipe", "--service-type=exec", f"--unit={unit}",
        "-p", "MemoryMax=268435456", "-p", "MemoryHigh=201326592", "-p", "MemorySwapMax=0",
        "-p", "CPUQuota=100%", "-p", "TasksMax=64", "-p", "RuntimeMaxSec=10",
        "/bin/sh", "-c", shell,
    ]) if shutil.which("systemd-run") else {"exit_code": None, "output": "systemd-run missing"}
    expected_lines = {
        "memory.max=268435456", "memory.high=201326592", "memory.swap.max=0",
        "cpu.max=100000 100000", "pids.max=64",
    }
    output_lines = set(str(cgroup.get("output", "")).splitlines())
    cgroup_ok = cgroup.get("exit_code") == 0 and expected_lines <= output_lines
    net_unit = f"m1-net-{uuid.uuid4().hex[:12]}"
    network_script = (
        "printf 'UID='; id -u; printf '\\nUID_MAP='; tr '\\n' ';' </proc/self/uid_map; "
        "printf '\\nGID_MAP='; tr '\\n' ';' </proc/self/gid_map; "
        "printf '\\nPROC_IFACES='; awk -F: 'NR>2 {gsub(/ /,\"\",$1); printf \"%s,\",$1}' /proc/net/dev; "
        "printf '\\nPROC_ROUTE_ROWS='; awk 'NR>1 {n++} END {print n+0}' /proc/net/route; "
        "printf 'SYS_IFACES_AUX='; ls -1 /sys/class/net | tr '\\n' ','; printf '\\n'"
    )
    network = _run_capture([
        "systemd-run", "--user", "--wait", "--pipe", "--service-type=exec", f"--unit={net_unit}",
        "-p", "MemoryMax=268435456", "-p", "MemoryHigh=201326592", "-p", "MemorySwapMax=0",
        "-p", "CPUQuota=100%", "-p", "TasksMax=64", "-p", "RuntimeMaxSec=10",
        *ISOLATION_COMMAND, "/bin/sh", "-c", network_script,
    ]) if cgroup_ok and shutil.which("unshare") and time.monotonic() < budget_deadline else {
        "exit_code": None,
        "output": "cgroup/unshare unavailable or whole-run budget exhausted",
    }
    net_text = str(network.get("output", ""))
    network_ok = (network.get("exit_code") == 0
                  and "PROC_IFACES=lo," in net_text
                  and "PROC_ROUTE_ROWS=0" in net_text)
    mem_available_kib = None
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemAvailable:"):
            mem_available_kib = int(line.split()[1])
            break
    stat = shutil.disk_usage(run_root)
    environment = {
        "schema_version": 1,
        "profile": "m1-a-v2",
        "budget_started_at": budget_started_at,
        "created_at": utc_now(),
        "actual_head": subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=REPO_ROOT, text=True,
        ).strip(),
        "run_root": str(run_root),
        "tools": {name: shutil.which(name) for name in ("systemd-run", "unshare", "strace", "prlimit", "cargo", "rustc")},
        "cgroup_probe": cgroup,
        "network_probe": network,
        "cgroup_readback_ok": cgroup_ok,
        "network_namespace_ok": network_ok,
        "network_authority": "/proc/net/dev=lo and /proc/net/route data rows=0",
        "sysfs_authoritative": False,
        "isolation_argv": ISOLATION_COMMAND,
        "large_experiments_allowed": cgroup_ok and network_ok,
        "fallback": None if cgroup_ok and network_ok else "1mb_pure_file_rlimit_only",
        "mem_available_kib": mem_available_kib,
        "filesystem_free_bytes": stat.free,
        "limits": LIMITS,
        "external_calls": 0,
        "broker_attempts": 0,
        "order_attempts": 0,
    }
    write_json_new(run_root / "environment.json", environment)
    return environment


def _cgroup_path() -> Path | None:
    for line in Path("/proc/self/cgroup").read_text().splitlines():
        parts = line.split(":", 2)
        if len(parts) == 3 and parts[0] == "0":
            return Path("/sys/fs/cgroup") / parts[2].lstrip("/")
    return None


def _read_text(path: Path) -> str | None:
    try:
        return path.read_text().strip()
    except OSError:
        return None


def _guard_readback(mode: str) -> dict[str, object]:
    cgroup = _cgroup_path()
    values: dict[str, object] = {
        "pid": os.getpid(),
        "mode": mode,
        "cgroup": str(cgroup) if cgroup else None,
        "uid": os.getuid(),
        "gid": os.getgid(),
        "uid_map": Path("/proc/self/uid_map").read_text().strip(),
        "gid_map": Path("/proc/self/gid_map").read_text().strip(),
        "proc_interfaces": sorted(line.split(":", 1)[0].strip()
                                  for line in Path("/proc/net/dev").read_text().splitlines()[2:]),
        "proc_route_rows": max(0, len(Path("/proc/net/route").read_text().splitlines()) - 1),
        "sys_interfaces_aux": sorted(path.name for path in Path("/sys/class/net").iterdir()),
    }
    if cgroup:
        for name in ("memory.max", "memory.high", "memory.swap.max", "cpu.max", "pids.max"):
            values[name] = _read_text(cgroup / name)
    return values


def guard_worker(config_path: Path) -> int:
    config = json.loads(config_path.read_text())
    control = Path(config["control"])
    mode = config["mode"]
    write_json_atomic(control / "ready.json", _guard_readback(mode))
    deadline = time.monotonic() + 15
    while not (control / "go").exists():
        if time.monotonic() >= deadline:
            write_json_atomic(control / "result.json", {"exit_code": None, "reason": "start_barrier_timeout"})
            return 124
        time.sleep(0.01)
    command = config["command"]
    child = subprocess.Popen(command, env=safe_env(config.get("env")), stdout=None, stderr=None)
    write_json_atomic(control / "target.json", {"pid": child.pid})
    exit_code = child.wait()
    write_json_atomic(control / "result.json", {"exit_code": exit_code, "finished_at": utc_now()})
    deadline = time.monotonic() + 15
    while not (control / "finalize").exists() and time.monotonic() < deadline:
        time.sleep(0.01)
    return 0 if exit_code == 0 else exit_code


def _parse_proc_status(pid: int) -> dict[str, object]:
    result: dict[str, object] = {}
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            key, _, value = line.partition(":")
            if key in {"VmRSS", "VmHWM", "RssAnon", "RssFile"}:
                result[key] = int(value.split()[0]) * 1024
    except OSError:
        pass
    try:
        for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
            key, _, value = line.partition(":")
            if key in {"Pss", "Pss_Anon", "Pss_File", "Anonymous"}:
                result[key] = int(value.split()[0]) * 1024
    except OSError:
        pass
    try:
        for line in Path(f"/proc/{pid}/io").read_text().splitlines():
            key, value = line.split(":", 1)
            if key in {"rchar", "wchar", "syscr", "syscw", "read_bytes", "write_bytes"}:
                result[key] = int(value.strip())
    except OSError:
        pass
    return result


def _parse_cgroup(cgroup: Path | None) -> dict[str, object]:
    if cgroup is None:
        return {}
    result: dict[str, object] = {}
    for name in ("memory.current", "memory.peak", "memory.events", "memory.stat", "cpu.stat",
                 "memory.pressure", "io.pressure", "cpu.pressure"):
        value = _read_text(cgroup / name)
        if value is not None:
            result[name] = value
    return result


def _flat_counter(value: object, key: str) -> int:
    for line in str(value or "").splitlines():
        name, _, raw = line.partition(" ")
        if name == key:
            try:
                return int(raw)
            except ValueError:
                return 0
    return 0


def _validate_ready(ready: dict[str, object], limit: dict[str, int], mode: str) -> tuple[bool, str | None]:
    if mode == "systemd":
        quota = limit.get("cpu_quota_percent", 100) * 1_000
        expected = {
            "memory.max": str(limit["memory_max"]),
            "memory.high": str(limit["memory_high"]),
            "memory.swap.max": "0",
            "cpu.max": f"{quota} 100000",
            "pids.max": str(limit["pids"]),
        }
        for key, value in expected.items():
            if ready.get(key) != value:
                return False, f"readback_mismatch:{key}:{ready.get(key)}:{value}"
        if ready.get("proc_interfaces") != ["lo"] or ready.get("proc_route_rows") != 0:
            return False, "network_namespace_has_external_interface_or_default_route"
    return True, None


def run_guarded(command: list[str], output: Path, limit_name: str, allow_fallback: bool,
                env: dict[str, str] | None = None, wall_override: int | None = None) -> dict[str, object]:
    limit = LIMITS[limit_name]
    wall = min(limit["wall"], wall_override) if wall_override is not None else limit["wall"]
    if wall <= 0:
        raise ValueError("wall override must be positive")
    output.mkdir(parents=True, exist_ok=False)
    control = output / "control"
    control.mkdir()
    mode = "systemd" if not allow_fallback else "fallback"
    config = {"control": str(control), "mode": mode, "command": command, "env": env or {}}
    config_path = output / "guard-config.json"
    write_json_new(config_path, config)
    worker = str(Path(__file__).resolve())
    worker_command = [sys.executable, worker, "--worker", str(config_path)]
    unit = None
    if mode == "systemd":
        unit = f"m1-{uuid.uuid4().hex[:16]}"
        launch = [
            "systemd-run", "--user", "--wait", "--pipe", "--service-type=exec", f"--unit={unit}",
            "-p", f"MemoryMax={limit['memory_max']}", "-p", f"MemoryHigh={limit['memory_high']}",
            "-p", "MemorySwapMax=0", "-p", f"CPUQuota={limit.get('cpu_quota_percent', 100)}%",
            "-p", f"TasksMax={limit['pids']}",
            "-p", f"RuntimeMaxSec={wall + 30}", *ISOLATION_COMMAND, *worker_command,
        ]
    else:
        if not shutil.which("strace"):
            result = {"status": "failed", "reason": "strace_missing_for_fallback_network_audit"}
            write_json_new(output / "guard.json", result)
            return result
        launch = [
            "prlimit", "--as=536870912", "--cpu=20", f"--nproc={limit['pids']}", "--",
            "strace", "-f", "-qq", "-e", "trace=network", "-o", str(output / "network.trace"),
            *worker_command,
        ]
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    started = time.monotonic()
    with (output / "guard.log").open("w", encoding="utf-8") as log:
        launch_env = systemd_env() if mode == "systemd" else safe_env()
        process = subprocess.Popen(launch, env=launch_env, stdout=log, stderr=subprocess.STDOUT)
        ready_path = control / "ready.json"
        deadline = started + 20
        while not ready_path.exists() and process.poll() is None and time.monotonic() < deadline:
            time.sleep(0.01)
        if not ready_path.exists():
            process.terminate()
            process.wait(timeout=10)
            result = {"status": "failed", "reason": "guard_ready_missing", "exit_code": process.returncode}
            write_json_new(output / "guard.json", result)
            return result
        ready = json.loads(ready_path.read_text())
        valid, reason = _validate_ready(ready, limit, mode)
        if not valid:
            process.terminate()
            process.wait(timeout=10)
            result = {"status": "failed", "reason": reason, "readback": ready, "exit_code": process.returncode}
            write_json_new(output / "guard.json", result)
            return result
        (control / "go").touch(exist_ok=False)
        target_path = control / "target.json"
        result_path = control / "result.json"
        while not target_path.exists() and not result_path.exists() and process.poll() is None:
            time.sleep(0.01)
        target_pid = json.loads(target_path.read_text())["pid"] if target_path.exists() else ready["pid"]
        cgroup = Path(ready["cgroup"]) if ready.get("cgroup") else None
        proc_log = output / "proc.jsonl"
        cgroup_log = output / "cgroup.jsonl"
        hard_deadline = started + wall
        timed_out = False
        result_observed_at = None
        while not result_path.exists() and process.poll() is None:
            now = time.monotonic_ns()
            append_jsonl(proc_log, {"monotonic_ns": now, "pid": target_pid, **_parse_proc_status(target_pid)})
            append_jsonl(cgroup_log, {"monotonic_ns": now, **_parse_cgroup(cgroup)})
            if time.monotonic() > hard_deadline:
                timed_out = True
                if unit:
                    subprocess.run(["systemctl", "--user", "kill", "--kill-whom=all", unit],
                                   env=systemd_env(), stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, check=False)
                else:
                    process.send_signal(signal.SIGKILL)
                break
            time.sleep(0.05)
        result_observed_at = time.monotonic()
        if result_observed_at > hard_deadline:
            timed_out = True
        append_jsonl(proc_log, {"monotonic_ns": time.monotonic_ns(), "pid": target_pid,
                                **_parse_proc_status(target_pid), "final": True})
        final_cgroup = _parse_cgroup(cgroup)
        append_jsonl(cgroup_log, {"monotonic_ns": time.monotonic_ns(), **final_cgroup, "final": True})
        child_result = json.loads(result_path.read_text()) if result_path.exists() else {
            "exit_code": None, "reason": "timeout" if timed_out else "missing_result"
        }
        (control / "finalize").touch(exist_ok=True)
        try:
            process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
    finished = time.monotonic()
    result = {
        "status": "success" if child_result.get("exit_code") == 0 and not timed_out else "censored" if timed_out else "failed",
        "reason": (
            "timeout"
            if timed_out
            else child_result.get("reason")
            or (f"child_exit_{child_result.get('exit_code')}" if child_result.get("exit_code") != 0 else None)
        ),
        "exit_code": child_result.get("exit_code"),
        "guard_exit_code": process.returncode,
        "mode": mode,
        "unit": unit,
        "readback": ready,
        "configured_limits": {**limit, "effective_wall": wall},
        "wall_seconds": finished - started,
        "work_deadline_overrun_seconds": max(0.0, result_observed_at - hard_deadline),
        "cleanup_seconds": max(0.0, finished - result_observed_at),
        "wait4_user_seconds": after.ru_utime - before.ru_utime,
        "wait4_system_seconds": after.ru_stime - before.ru_stime,
    }
    if (_flat_counter(final_cgroup.get("memory.events"), "oom_kill") > 0
            or _flat_counter(final_cgroup.get("memory.events"), "oom") > 0):
        result.update(status="censored", reason="memory_limit")
    # A transient unit may be collected before the final cgroup read.  Preserve
    # systemd's explicit OOM result as the authority in that race.
    guard_log = output / "guard.log"
    if guard_log.is_file() and "Finished with result: oom-kill" in guard_log.read_text():
        result.update(status="censored", reason="memory_limit")
    network_trace = output / "network.trace"
    if mode == "fallback" and network_trace.exists():
        network_lines = [
            line
            for line in network_trace.read_text().splitlines()
            if " socket(" in line or " connect(" in line or " sendto(" in line or " sendmsg(" in line
        ]
        external_lines = [
            line for line in network_lines if "AF_INET" in line or "AF_INET6" in line
        ]
        result["network_syscall_lines"] = len(network_lines)
        result["local_unix_network_syscall_lines"] = len(network_lines) - len(external_lines)
        result["external_network_syscall_lines"] = len(external_lines)
        if external_lines:
            result.update(status="failed", reason="fallback_external_network_syscall_observed")
    write_json_new(output / "guard.json", result)
    return result


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--worker":
        raise SystemExit(guard_worker(Path(sys.argv[2])))
    raise SystemExit("guard.py is an internal M1-A worker")
