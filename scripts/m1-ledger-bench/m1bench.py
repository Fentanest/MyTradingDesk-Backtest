"""CLI implementation for the M1-A isolated measurement runner.

The fixed conclusion is to spend the four-hour budget on the current revision
before historical expansion, retain every planned process identity as an
explicit result, and keep build resources outside measurement limits while
inside the same overall clock.  A failed 100 MB lane is persisted and blocks
its larger/sequence/contention expansion.  No injectable transport boundary
exists in the authorized archive-only patch, so transport remains null and tool
validation fails instead of manufacturing a zero.  Silent extrapolation and
retaining hundreds of reset copies were rejected because they invent evidence
or exceed the 12 GiB evidence budget.
"""

from __future__ import annotations

import argparse
import json
import shutil
import statistics
import subprocess
import sys
import uuid
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path

from archive_patch import apply_archive_patch
from common import (
    CURRENT_REVISION,
    PROFILE,
    REPO_ROOT,
    REVISIONS,
    SafetyError,
    append_jsonl,
    find_environment,
    load_json,
    require_existing,
    require_output_new,
    run_root_for,
    safe_env,
    sha256_file,
    utc_now,
    write_json_atomic,
    write_json_new,
)
from fixtures import (
    FixtureError,
    generate_series_scale,
    generate_summary_shape,
    hash_file,
)
from fixtures import (
    inventory as stream_inventory,
)
from guard import preflight, run_guarded

ENTRY = Path(__file__).resolve().parent.parent / "m1-ledger-bench.py"
SUPPORT = Path(__file__).resolve().parent
LEDGER_CASES = (
    "projection-single", "projection-seq", "projection-two-same", "projection-two-different",
    "wal-single", "wal-seq", "wal-two-same", "wal-two-different",
    "eligibility-kr", "eligibility-us", "recovery-applied", "recovery-pending",
)
IMPLEMENTED_ARCHIVE_CASES = set(LEDGER_CASES)
HISTORY_CASES = (
    "closed-50-1-un", "closed-50-2-un", "closed-100-1-un", "closed-100-2-un",
    "closed-200-1-un", "closed-200-2-un", "closed-100-1-j", "closed-100-1-nx",
    "opening-100-1-un", "transition-100-1-un",
)
JOINT_CASES = ("history-only", "wal-seq-100mb", "wal-seq-500mb", "eligibility-seq-500mb")
FIXED_SIZES = {1_000_000, 100_000_000, 500_000_000}
BUILD_TOTAL_BUDGET_SECONDS = 5_400
RUN_TOTAL_BUDGET_SECONDS = 14_400
GRADE_COMPLETE = "m1_a_measurement_complete"
GRADE_LIMITED = "m1_a_limited_observation_full_measurement_incomplete"
GRADE_VALIDATION_FAILED = "m1_a_instrumentation_validation_failed"
VALIDATION_CONTRACT = "m1-a-v2-audit-r2"
REQUIRED_PROC_FIELDS = frozenset(
    {"VmRSS", "VmHWM", "Pss", "rchar", "wchar", "read_bytes", "write_bytes"}
)


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="subcommand")
    pre = sub.add_parser("preflight")
    pre.add_argument("--run-root", required=True, type=Path)
    pre.add_argument("--limits", required=True, choices=[PROFILE])

    gen = sub.add_parser("generate")
    gen.add_argument("--output", required=True, type=Path)
    gen.add_argument("--sizes")
    gen.add_argument("--seed", required=True, type=int)
    gen.add_argument("--shape", required=True, choices=["series-scale-v2", "summary-shape-v2", "date-scale", "skew"])
    gen.add_argument("--limits", required=True, choices=[PROFILE])

    inv = sub.add_parser("inventory")
    inv.add_argument("--ledger", required=True, type=Path)
    inv.add_argument("--output", type=Path)
    inv.add_argument("--read-only", action="store_true", required=True)
    inv.add_argument("--max-input-bytes", type=int, default=600_000_000)
    inv.add_argument("--max-record-bytes", type=int, default=8_388_608)
    inv.add_argument("--max-rss-bytes", type=int, default=268_435_456)
    inv.add_argument("--timeout-seconds", type=int, default=120)
    inv.add_argument("--io-rate-bytes", type=int, default=16_777_216)
    inv.add_argument("--limits", choices=[PROFILE], default=PROFILE)

    build = sub.add_parser("build")
    build.add_argument("--source", required=True, type=Path)
    build.add_argument("--revision", required=True, choices=REVISIONS)
    build.add_argument("--output", required=True, type=Path)
    build.add_argument("--profile", required=True, choices=["release"])
    build.add_argument("--limits", required=True, choices=[PROFILE])

    val = sub.add_parser("validate")
    val.add_argument("--build", required=True, type=Path)
    val.add_argument("--fixtures", required=True, type=Path)
    val.add_argument("--output", required=True, type=Path)
    val.add_argument("--limits", required=True, choices=[PROFILE])

    run = sub.add_parser("run")
    run.add_argument("--build", required=True, type=Path)
    run.add_argument("--fixtures", required=True, type=Path)
    run.add_argument("--output", required=True, type=Path)
    run.add_argument("--matrix", required=True, choices=["ledger-v2", "history-v2", "joint-v2"])
    run.add_argument("--repetitions", required=True, type=int)
    run.add_argument("--warm-cycles", required=True, type=int)
    run.add_argument("--limits", required=True, choices=[PROFILE])

    trace = sub.add_parser("trace")
    trace.add_argument("--build", required=True, type=Path)
    trace.add_argument("--fixtures", required=True, type=Path)
    trace.add_argument("--output", required=True, type=Path)
    trace.add_argument("--case", required=True)
    trace.add_argument("--size", required=True, type=int)
    trace.add_argument("--limits", required=True, choices=[PROFILE])

    summary = sub.add_parser("summarize")
    summary.add_argument("--input", required=True, type=Path)
    summary.add_argument("--output", required=True, type=Path)
    summary.add_argument("--criteria", required=True, choices=[PROFILE])
    summary.add_argument("--immutable-source", action="store_true")

    worker = sub.add_parser("_worker", help=argparse.SUPPRESS)
    worker.add_argument("config", type=Path)
    return parser


def _sizes(value: str | None) -> list[int]:
    if not value:
        return []
    try:
        parsed = [int(item) for item in value.split(",")]
    except ValueError as error:
        raise SafetyError("--sizes must contain decimal bytes") from error
    if not parsed or len(set(parsed)) != len(parsed) or any(size not in FIXED_SIZES for size in parsed):
        raise SafetyError("sizes must be a unique subset of 1000000,100000000,500000000")
    return parsed


def _support_manifest() -> dict[str, str]:
    return {path.name: sha256_file(path) for path in sorted(SUPPORT.iterdir()) if path.is_file() and path.suffix in {".py", ".rs"}}


def command_preflight(args: argparse.Namespace) -> None:
    root = run_root_for(args.run_root)
    if args.run_root.resolve() != root:
        raise SafetyError("--run-root must name the root itself")
    environment = preflight(root)
    environment["runner_sha256"] = sha256_file(ENTRY)
    environment["support_sha256"] = _support_manifest()
    write_json_atomic(root / "environment.json", environment)
    print(json.dumps({"large_experiments_allowed": environment["large_experiments_allowed"],
                      "fallback": environment["fallback"]}, sort_keys=True))


def _worker_command(config: Path) -> list[str]:
    return [sys.executable, str(ENTRY), "_worker", str(config)]


def command_generate(args: argparse.Namespace) -> None:
    root, output = require_output_new(args.output)
    environment = find_environment(root)
    output.mkdir()
    configs = output / "configs"
    guards = output / "guards"
    configs.mkdir()
    guards.mkdir()
    requested = _sizes(args.sizes)
    if args.shape == "series-scale-v2" and not requested:
        raise SafetyError("series-scale-v2 requires --sizes")
    if args.shape == "summary-shape-v2" and requested:
        raise SafetyError("summary-shape-v2 does not accept --sizes")
    if args.shape in {"date-scale", "skew"}:
        raise SafetyError(f"{args.shape} is conditional and not implemented before the primary matrix")
    jobs = ([{"size": size, "name": f"series-{size}.json"} for size in requested]
            if args.shape == "series-scale-v2" else [{"size": None, "name": "summary.json"}])
    manifest: dict[str, object] = {
        "schema_version": 1, "profile": PROFILE, "shape": args.shape, "seed": args.seed,
        "created_at": utc_now(), "requested": jobs, "files": [], "statuses": [],
        "generator_sha256": sha256_file(SUPPORT / "fixtures.py"),
    }
    for index, job in enumerate(jobs):
        remaining = _run_budget_remaining(environment)
        if remaining <= 0:
            manifest["statuses"].append(
                {"name": job["name"], "status": "not_run", "reason": "budget_exhausted"}
            )
            continue
        size = job["size"]
        large = size is None or int(size) > 1_000_000
        if large and not environment["large_experiments_allowed"]:
            manifest["statuses"].append({"name": job["name"], "status": "not_run",
                                         "reason": "isolation_unavailable"})
            continue
        fixture_path = output / str(job["name"])
        result_path = output / f"{job['name']}.result.json"
        config = {
            "action": "generate", "shape": args.shape, "seed": args.seed, "size": size,
            "path": str(fixture_path), "result": str(result_path),
        }
        config_path = configs / f"{index}.json"
        write_json_new(config_path, config)
        guarded = run_guarded(_worker_command(config_path), guards / str(index),
                              "generator" if large else "smoke", allow_fallback=not large,
                              wall_override=remaining)
        if guarded["status"] != "success" or not result_path.exists():
            manifest["statuses"].append({"name": job["name"], "status": guarded["status"],
                                         "reason": guarded.get("reason") or "generator_failed"})
            continue
        metadata = load_json(result_path)
        manifest["files"].append(metadata)
        manifest["statuses"].append({"name": job["name"], "status": "success"})
    write_json_new(output / "fixture-manifest.json", manifest)
    print(json.dumps({"files": len(manifest["files"]), "statuses": manifest["statuses"]}, sort_keys=True))


def _find_fixture_identity(ledger: Path) -> dict[str, object]:
    for parent in (ledger.parent, *ledger.parents):
        manifest_path = parent / "fixture-manifest.json"
        if manifest_path.is_file():
            manifest = load_json(manifest_path)
            if not isinstance(manifest, dict):
                break
            for item in manifest.get("files", []):
                if item.get("path") == str(ledger.resolve()):
                    if item.get("sha256") != hash_file(ledger) or item.get("bytes") != ledger.stat().st_size:
                        raise SafetyError("fixture changed after manifest publication")
                    return item
            break
    raise SafetyError("ledger is not identified by a synthetic fixture manifest")


def command_inventory(args: argparse.Namespace) -> None:
    root, ledger = require_existing(args.ledger, "file")
    find_environment(root)
    if args.max_input_bytes != 600_000_000 or args.max_record_bytes != 8_388_608:
        raise SafetyError("m1-a-v2 inventory caps are fixed")
    identity = _find_fixture_identity(ledger)
    output = args.output or ledger.with_suffix(ledger.suffix + ".inventory.json")
    if output.exists():
        raise SafetyError("existing inventory output refused")
    run_root_for(output)
    config = {"action": "inventory", "path": str(ledger), "result": str(output),
              "expected_sha": identity["sha256"]}
    config_path = ledger.parent / f"inventory-{uuid.uuid4().hex}.config.json"
    write_json_new(config_path, config)
    # The fixed smoke target may end after one complete series plus the footer,
    # so its actual byte count is intentionally a little above 1,000,000.
    large = identity.get("target_bytes") != 1_000_000
    environment = find_environment(root)
    remaining = _run_budget_remaining(environment)
    if remaining <= 0:
        raise SafetyError("not_run:budget_exhausted")
    if large and not environment["large_experiments_allowed"]:
        raise SafetyError("not_run:isolation_unavailable")
    guard_path = ledger.parent / f"inventory-guard-{uuid.uuid4().hex}"
    result = run_guarded(_worker_command(config_path), guard_path, "generator" if large else "smoke",
                         allow_fallback=not large, wall_override=remaining)
    if result["status"] != "success":
        raise SafetyError(f"inventory {result['status']}:{result.get('reason')}")
    print(output)


def _source_inventory(source: Path, revision: str) -> dict[str, object]:
    if (source / ".git").exists():
        raise SafetyError("build source must be a git archive without .git")
    files = {}
    for relative in (
        "Cargo.toml", "Cargo.lock", "src/data_integrity_ledger.rs", "src/candle_wal.rs",
        "src/candle_due.rs", "src/watch_bot/cycle/metrics_fixture.rs",
    ):
        path = source / "apps/open-trading-api/core-engine-rust" / relative
        if not path.is_file() or path.is_symlink():
            raise SafetyError(f"archive source missing {relative}")
        files[relative] = sha256_file(path)
    actual_tree = subprocess.check_output(["git", "rev-parse", f"{revision}^{{tree}}"], cwd=REPO_ROOT, text=True).strip()
    return {"revision": revision, "tree": actual_tree, "files": files}


def command_build(args: argparse.Namespace) -> None:
    root, source = require_existing(args.source, "dir")
    _, output = require_output_new(args.output)
    environment = find_environment(root)
    output.mkdir()
    source_manifest = _source_inventory(source, args.revision)
    patch_manifest = apply_archive_patch(source, args.revision, output)
    target = output / "target"
    cargo_json = output / "cargo.jsonl"
    rust = source / "apps/open-trading-api/core-engine-rust"
    command = [
        "cargo", "test", "--offline", "--locked", "--release", "--no-run", "--message-format=json",
    ]
    build_manifest: dict[str, object] = {
        "schema_version": 1, "profile": "release", "revision": args.revision,
        "source": str(source), "source_manifest": source_manifest, "patch": patch_manifest,
        "cargo_lock_sha256": sha256_file(rust / "Cargo.lock"), "status": "not_run",
        "reason": "isolation_unavailable", "binary": None,
        "build_command": command, "created_at": utc_now(),
        "resource_limits": {
            "memory_max": 4_294_967_296,
            "memory_high": 3_221_225_472,
            "memory_swap_max": 0,
            "cpu_quota_percent": 400,
            "cargo_build_jobs": 4,
            "wall_seconds": 3_600,
            "three_revision_budget_seconds": BUILD_TOTAL_BUDGET_SECONDS,
        },
    }
    if not environment["large_experiments_allowed"]:
        write_json_new(output / "build-manifest.json", build_manifest)
        print("not_run:isolation_unavailable")
        return
    spent = 0.0
    for prior_path in root.rglob("build-manifest.json"):
        if prior_path == output / "build-manifest.json":
            continue
        prior = load_json(prior_path)
        if isinstance(prior, dict):
            spent += float(prior.get("guard_wall_seconds", 0.0))
    build_remaining = BUILD_TOTAL_BUDGET_SECONDS - spent
    whole_run_remaining = _run_budget_remaining(environment)
    remaining = min(build_remaining, whole_run_remaining)
    if remaining <= 0:
        reason = "build_budget_exhausted" if build_remaining <= 0 else "budget_exhausted"
        build_manifest.update(status="not_run", reason=reason,
                              build_budget_spent_seconds=spent, build_budget_remaining_seconds=max(0, build_remaining),
                              whole_run_budget_remaining_seconds=max(0, whole_run_remaining))
        write_json_new(output / "build-manifest.json", build_manifest)
        print(f"not_run:{reason}")
        return
    config = {"action": "command", "command": command, "cwd": str(rust),
              "stdout": str(cargo_json), "env": {"CARGO_TARGET_DIR": str(target),
                                                   "CARGO_BUILD_JOBS": "4"}}
    config_path = output / "build-worker.json"
    write_json_new(config_path, config)
    guarded = run_guarded(
        _worker_command(config_path), output / "guard", "build", allow_fallback=False,
        wall_override=max(1, min(3_600, int(remaining))),
    )
    build_manifest.update(
        guard_wall_seconds=guarded.get("wall_seconds"),
        build_budget_spent_before_seconds=spent,
        build_budget_remaining_before_seconds=build_remaining,
        whole_run_budget_remaining_before_seconds=whole_run_remaining,
        resource_readback=guarded.get("readback"),
        configured_limits=guarded.get("configured_limits"),
    )
    if guarded["status"] != "success":
        build_manifest.update(status=guarded["status"], reason=guarded.get("reason") or "cargo_failed")
        write_json_new(output / "build-manifest.json", build_manifest)
        raise SafetyError(f"archive build failed: {guarded}")
    executables: set[str] = set()
    for line in cargo_json.read_text().splitlines():
        try:
            item = json.loads(line)
        except json.JSONDecodeError:
            continue
        executable = item.get("executable")
        if executable and item.get("profile", {}).get("test") and item.get("target", {}).get("name") == "core-engine-rust":
            executables.add(executable)
    if len(executables) != 1:
        raise SafetyError(f"ambiguous test executable count={len(executables)}")
    binary = Path(executables.pop())
    if not binary.is_file():
        raise SafetyError("cargo-reported test executable missing")
    build_manifest.update(status="success", reason=None, binary=str(binary), binary_sha256=sha256_file(binary),
                          rustc=subprocess.check_output(["rustc", "--version"], env=safe_env(), text=True).strip(),
                          cargo=subprocess.check_output(["cargo", "--version"], env=safe_env(), text=True).strip())
    write_json_new(output / "build-manifest.json", build_manifest)
    print(binary)


def _fixture_manifests(fixtures: Path) -> list[dict[str, object]]:
    found: list[dict[str, object]] = []
    for path in sorted(fixtures.rglob("fixture-manifest.json")):
        value = load_json(path)
        if isinstance(value, dict):
            for item in value.get("files", []):
                file_path = Path(item["path"])
                if not file_path.is_file() or sha256_file(file_path) != item["sha256"] or file_path.stat().st_size != item["bytes"]:
                    raise SafetyError(f"fixture manifest mismatch: {file_path}")
            found.append(value)
    if not found:
        raise SafetyError("no fixture manifests found")
    return found


def command_validate(args: argparse.Namespace) -> None:
    root, build_path = require_existing(args.build, "file")
    _, fixtures = require_existing(args.fixtures, "dir")
    _, output = require_output_new(args.output)
    environment = find_environment(root)
    build = load_json(build_path)
    fixture_manifests = _fixture_manifests(fixtures)
    output.mkdir()
    tests = [sys.executable, "-m", "unittest", "discover", "-s", str(SUPPORT), "-p", "test_*.py", "-v"]
    remaining = _run_budget_remaining(environment)
    python_result = (
        run_guarded(
            tests,
            output / "python",
            "smoke",
            allow_fallback=True,
            wall_override=remaining,
        )
        if remaining > 0
        else {"status": "not_run", "reason": "budget_exhausted"}
    )
    result: dict[str, object] = {
        "python": python_result, "fixture_manifest_count": len(fixture_manifests),
        "archive": {"status": "not_run", "reason": "build_not_available"},
        "created_at": utc_now(),
    }
    if isinstance(build, dict) and build.get("status") == "success" and environment["large_experiments_allowed"]:
        binary = Path(build["binary"])
        commands = [
            [str(binary), "candle_wal::tests", "--test-threads=1"],
            [str(binary), "data_integrity_ledger::tests", "--test-threads=1"],
            [str(binary), "scheduled_candidates_do_not_hide_holiday_boundaries", "--test-threads=1"],
            [str(binary), "cold_boundary_covers_every_member_independently_of_the_daily_slice", "--test-threads=1"],
            [str(binary), "m1_bench_", "--test-threads=1"],
        ]
        archive_results = []
        for index, command in enumerate(commands):
            remaining = _run_budget_remaining(environment)
            if remaining <= 0:
                archive_results.append({"status": "not_run", "reason": "budget_exhausted"})
                continue
            archive_results.append(
                run_guarded(
                    command,
                    output / f"archive-{index}",
                    "measurement_sequence",
                    allow_fallback=False,
                    wall_override=remaining,
                )
            )
        result["archive"] = {"status": "success" if all(item["status"] == "success" for item in archive_results) else "failed",
                             "commands": archive_results}
    elif not environment["large_experiments_allowed"]:
        result["archive"] = {"status": "not_run", "reason": "isolation_unavailable"}
    archive_required = (
        isinstance(build, dict) and build.get("status") == "success"
        and environment["large_experiments_allowed"]
    )
    result["status"] = (
        "success"
        if python_result["status"] == "success"
        and (not archive_required or result["archive"]["status"] == "success")
        else "failed"
    )
    result["transport"] = {
        "status": "unmeasured",
        "reason": "archive_transport_boundary_not_injectable",
        "attempts": None,
    }
    result["status"] = "failed"
    result["semantic_contract"] = VALIDATION_CONTRACT
    result["required_checks"] = [
        "complete_process_identities",
        "lane_expansion_gate",
        "current_revision_priority",
        "whole_run_budget",
        "archive_transport_boundary_instrumented",
    ]
    write_json_new(output / "validation.json", result)
    if result["status"] != "success":
        raise SafetyError("tool or archive validation failed")
    print(json.dumps({"status": result["status"], "archive": result["archive"]["status"]}, sort_keys=True))


def _matrix_cells(matrix: str) -> list[dict[str, object]]:
    if matrix == "ledger-v2":
        # The fixed four-hour gate makes ordering part of the measurement
        # contract: establish the 100/500 MB single-operation scale before
        # spending the remaining budget on sequences and writer contention.
        singles = ("projection-single", "wal-single")
        remainder = tuple(case for case in LEDGER_CASES if case not in singles)
        return (
            [{"case": case, "size": size} for size in (100_000_000, 500_000_000) for case in singles]
            + [{"case": case, "size": size} for size in (100_000_000, 500_000_000) for case in remainder]
        )
    if matrix == "history-v2":
        return [{"case": case, "size": 1_000_000} for case in HISTORY_CASES]
    return [{"case": case, "size": 100_000_000 if "100mb" in case else 500_000_000 if "500mb" in case else 1_000_000}
            for case in JOINT_CASES]


def _find_fixture(fixtures: Path, size: int) -> dict[str, object] | None:
    for manifest in _fixture_manifests(fixtures):
        for item in manifest.get("files", []):
            if item.get("target_bytes") == size and item.get("shape") == "series-scale-v2":
                return item
    return None


def _budget_snapshot(
    environment: dict[str, object], now: datetime | None = None,
) -> dict[str, object]:
    """Return one authoritative whole-run clock snapshot.

    Older evidence predates ``budget_started_at`` and therefore falls back to
    ``created_at``.  That fallback is provenance, not a claim that old
    preflight work was timed.
    """
    raw_started = environment.get("budget_started_at", environment["created_at"])
    started = datetime.fromisoformat(str(raw_started))
    observed = now or datetime.now(timezone.utc)
    elapsed = max(0.0, (observed - started).total_seconds())
    remaining = max(0.0, RUN_TOTAL_BUDGET_SECONDS - elapsed)
    return {
        "budget_started_at": started.isoformat(),
        "observed_at": observed.isoformat(),
        "elapsed_seconds": elapsed,
        "remaining_seconds": remaining,
        "post_deadline_cleanup_overrun_seconds": max(
            0.0, elapsed - RUN_TOTAL_BUDGET_SECONDS
        ),
        "start_provenance": (
            "preflight_entry"
            if "budget_started_at" in environment
            else "legacy_environment_created_at_after_preflight"
        ),
    }


def _run_budget_remaining(environment: dict[str, object]) -> int:
    return int(_budget_snapshot(environment)["remaining_seconds"])


def _revision_prerequisites(revision: str, matrix: str) -> tuple[tuple[str, str], ...]:
    if revision == CURRENT_REVISION:
        if matrix == "history-v2":
            return ((CURRENT_REVISION, "ledger-v2"),)
        if matrix == "joint-v2":
            return (
                (CURRENT_REVISION, "ledger-v2"),
                (CURRENT_REVISION, "history-v2"),
            )
        return ()
    return (
        (CURRENT_REVISION, "ledger-v2"),
        (CURRENT_REVISION, "history-v2"),
        (CURRENT_REVISION, "joint-v2"),
    )


def _matrix_attempts(root: Path) -> set[tuple[str, str]]:
    attempts: set[tuple[str, str]] = set()
    for path in root.rglob("matrix-plan.json"):
        if path.parent == root:
            continue
        value = load_json(path)
        status_path = path.parent / "case-status.jsonl"
        if not isinstance(value, dict) or not status_path.is_file():
            continue
        expected = {
            (int(cell["size"]), str(cell["case"]), repetition)
            for cell in value.get("cells", [])
            for repetition in range(int(value.get("repetitions", 0)))
        }
        rows = [json.loads(line) for line in status_path.read_text().splitlines() if line.strip()]
        observed = {
            (int(row["size"]), str(row["case"]), int(row["repetition"]))
            for row in rows
            if row.get("repetition") is not None
        }
        if expected == observed and value.get("revision") and value.get("matrix"):
            attempts.add((str(value["revision"]), str(value["matrix"])))
    return attempts


def _assert_revision_priority(root: Path, revision: str, matrix: str) -> None:
    missing = set(_revision_prerequisites(revision, matrix)) - _matrix_attempts(root)
    if missing:
        rendered = ",".join(f"{item[0][:8]}:{item[1]}" for item in sorted(missing))
        raise SafetyError(f"current_revision_priority_prerequisite_missing:{rendered}")


def _case_lane(case: str) -> str:
    if case.startswith("projection-"):
        return "projection"
    if case.startswith("wal-"):
        return "wal"
    return case


def _is_lane_expansion(cell: dict[str, object]) -> bool:
    case = str(cell["case"])
    return int(cell["size"]) > 100_000_000 or "-seq" in case or "-two-" in case


def _append_process_statuses(
    path: Path,
    cell: dict[str, object],
    revision: object,
    repetitions: int,
    status: str,
    reason: str,
) -> None:
    for repetition in range(repetitions):
        append_jsonl(
            path,
            {
                **cell,
                "revision": revision,
                "repetition": repetition,
                "status": status,
                "reason": reason,
            },
        )


def command_run(args: argparse.Namespace) -> None:
    if args.repetitions != 3 or args.warm_cycles != 20:
        raise SafetyError("m1-a-v2 fixes repetitions=3 and warm-cycles=20")
    root, build_path = require_existing(args.build, "file")
    _, fixtures = require_existing(args.fixtures, "dir")
    _, output = require_output_new(args.output)
    environment = find_environment(root)
    build = load_json(build_path)
    revision = build.get("revision") if isinstance(build, dict) else None
    if revision:
        _assert_revision_priority(root, str(revision), args.matrix)
    output.mkdir()
    cells = _matrix_cells(args.matrix)
    plan = {"schema_version": 1, "matrix": args.matrix, "revision": revision,
            "cells": cells, "repetitions": args.repetitions, "warm_cycles": args.warm_cycles,
            "process_runs": len(cells) * args.repetitions, "created_at": utc_now()}
    write_json_new(output / "matrix-plan.json", plan)
    status_path = output / "case-status.jsonl"
    if not environment["large_experiments_allowed"] or not isinstance(build, dict) or build.get("status") != "success":
        reason = "isolation_unavailable" if not environment["large_experiments_allowed"] else "build_not_available"
        for cell in cells:
            _append_process_statuses(
                status_path, cell, plan["revision"], args.repetitions, "not_run", reason,
            )
        print(f"not_run:{reason} cells={len(cells)} process_runs={len(cells) * args.repetitions}")
        return
    binary = Path(build["binary"])
    budget_exhausted = False
    lane_failures: dict[str, dict[str, object]] = {}
    lane_state_path = output / "lane-state.json"
    for cell_index, cell in enumerate(cells):
        if budget_exhausted:
            _append_process_statuses(
                status_path,
                cell,
                plan["revision"],
                args.repetitions,
                "not_run",
                "budget_exhausted",
            )
            continue
        lane = _case_lane(str(cell["case"]))
        if lane in lane_failures and _is_lane_expansion(cell):
            _append_process_statuses(
                status_path,
                cell,
                plan["revision"],
                args.repetitions,
                "not_run",
                "lane_prerequisite_failed",
            )
            lane_failures[lane].setdefault("blocked_cells", []).append(cell)
            write_json_atomic(
                lane_state_path,
                {"schema_version": 1, "revision": plan["revision"], "lanes": lane_failures},
            )
            continue
        fixture = _find_fixture(fixtures, int(cell["size"]))
        if fixture is None:
            _append_process_statuses(
                status_path,
                cell,
                plan["revision"],
                args.repetitions,
                "not_run",
                "fixture_not_available",
            )
            continue
        if args.matrix != "ledger-v2" or cell["case"] not in IMPLEMENTED_ARCHIVE_CASES:
            _append_process_statuses(
                status_path,
                cell,
                plan["revision"],
                args.repetitions,
                "not_run",
                "archive_seam_case_unavailable",
            )
            continue
        for repetition in range(args.repetitions):
            if budget_exhausted:
                append_jsonl(
                    status_path,
                    {
                        **cell,
                        "revision": plan["revision"],
                        "repetition": repetition,
                        "status": "not_run",
                        "reason": "budget_exhausted",
                    },
                )
                continue
            remaining = _run_budget_remaining(environment)
            if remaining <= 0:
                append_jsonl(status_path, {**cell, "revision": plan["revision"],
                                          "repetition": repetition, "status": "not_run",
                                          "reason": "budget_exhausted"})
                budget_exhausted = True
                continue
            run_dir = output / "raw" / f"cell-{cell_index:03d}-r{repetition}"
            run_dir.parent.mkdir(parents=True, exist_ok=True)
            root_path = run_dir / "synthetic-root"
            result_path = run_dir / "child-result.json"
            config = {
                "root": str(root_path), "fixture": fixture["path"], "output": str(result_path),
                "case": cell["case"], "warm_cycles": args.warm_cycles,
                "revision": plan["revision"], "fixture_sha": fixture["sha256"],
            }
            config_path = output / f"child-{cell_index:03d}-r{repetition}.json"
            write_json_new(config_path, config)
            command = [str(binary), "--exact", "data_integrity_ledger::m1_bench::m1_projection_child",
                       "--ignored", "--nocapture", "--test-threads=1"]
            limit = "measurement_single" if str(cell["case"]).endswith("single") else "measurement_sequence"
            guarded = run_guarded(command, run_dir, limit, allow_fallback=False,
                                  env={"M1_CHILD_CONFIG": str(config_path)},
                                  wall_override=remaining)
            append_jsonl(status_path, {**cell, "revision": plan["revision"], "repetition": repetition,
                                      "status": guarded["status"], "reason": guarded.get("reason"),
                                      "result": str(result_path) if result_path.exists() else None})
            # The copied ledger is a per-process reset input, not raw evidence.
            # Keeping all 342 copies would violate the fixed 12 GiB run budget;
            # child result plus phase/proc/cgroup logs remain reproducible.
            if root_path.is_dir() and not root_path.is_symlink():
                shutil.rmtree(root_path)
            if guarded["status"] != "success":
                if int(cell["size"]) == 100_000_000:
                    lane_failures[lane] = {
                        "failed_case": cell["case"],
                        "failed_size": cell["size"],
                        "failed_repetition": repetition,
                        "status": guarded["status"],
                        "reason": guarded.get("reason"),
                        "blocked_cells": [],
                    }
                    write_json_atomic(
                        lane_state_path,
                        {"schema_version": 1, "revision": plan["revision"], "lanes": lane_failures},
                    )
                for skipped in range(repetition + 1, args.repetitions):
                    append_jsonl(
                        status_path,
                        {
                            **cell,
                            "revision": plan["revision"],
                            "repetition": skipped,
                            "status": "not_run",
                            "reason": "case_stopped_after_failure",
                        },
                    )
                break
    if not lane_state_path.exists():
        write_json_new(
            lane_state_path,
            {"schema_version": 1, "revision": plan["revision"], "lanes": {}},
        )


def command_trace(args: argparse.Namespace) -> None:
    root, build_path = require_existing(args.build, "file")
    _, fixtures = require_existing(args.fixtures, "dir")
    _, output = require_output_new(args.output)
    environment = find_environment(root)
    build = load_json(build_path)
    remaining = _run_budget_remaining(environment)
    output.mkdir()
    result = {
        "case": args.case, "size": args.size, "status": "not_run", "reason": None,
        "timing_table": False, "runner_sha256": sha256_file(ENTRY),
        "support_sha256": _support_manifest(),
    }
    if not environment["large_experiments_allowed"]:
        result["reason"] = "isolation_unavailable"
    elif not isinstance(build, dict) or build.get("status") != "success":
        result["reason"] = "build_not_available"
    elif args.case not in IMPLEMENTED_ARCHIVE_CASES:
        result["reason"] = "archive_seam_case_unavailable"
    elif _find_fixture(fixtures, args.size) is None:
        result["reason"] = "fixture_not_available"
    elif not shutil.which("strace"):
        result["reason"] = "strace_unavailable"
    elif remaining <= 0:
        result["reason"] = "budget_exhausted"
    else:
        fixture = _find_fixture(fixtures, args.size)
        assert fixture is not None
        raw = output / "raw"
        root_path = raw / "synthetic-root"
        result_path = raw / "child-result.json"
        trace_path = raw / "strace-summary.txt"
        config_path = output / "child.json"
        write_json_new(config_path, {
            "root": str(root_path), "fixture": fixture["path"], "output": str(result_path),
            "case": args.case, "warm_cycles": 0, "revision": build["revision"],
            "fixture_sha": fixture["sha256"],
        })
        syscalls = (
            "read,write,readv,writev,pread64,pwrite64,openat,close,fsync,fdatasync,"
            "rename,renameat,renameat2,unlink,unlinkat"
        )
        command = [
            "strace", "-f", "-c", "-e", f"trace={syscalls}", "-o", str(trace_path),
            str(build["binary"]), "--exact", "data_integrity_ledger::m1_bench::m1_projection_child",
            "--ignored", "--nocapture", "--test-threads=1",
        ]
        remaining = _run_budget_remaining(environment)
        if remaining <= 0:
            result["reason"] = "budget_exhausted"
        else:
            guarded = run_guarded(
                command, raw, "measurement_single", allow_fallback=False,
                env={"M1_CHILD_CONFIG": str(config_path)},
                wall_override=remaining,
            )
            result.update(status=guarded["status"], reason=guarded.get("reason"), guard=guarded,
                          trace=str(trace_path) if trace_path.exists() else None,
                          child_result=str(result_path) if result_path.exists() else None)
            if root_path.is_dir() and not root_path.is_symlink():
                shutil.rmtree(root_path)
    write_json_new(output / "trace-summary.json", result)
    print(json.dumps({"status": result["status"], "reason": result["reason"]}, sort_keys=True))


def _read_statuses(root: Path) -> list[dict[str, object]]:
    statuses = []
    for path in sorted(root.rglob("case-status.jsonl")):
        if path == root / "case-status.jsonl":
            continue
        for line in path.read_text().splitlines():
            if line.strip():
                value = json.loads(line)
                value["source"] = str(path)
                statuses.append(value)
    return statuses


def _aggregate_json_manifests(input_root: Path, name: str, excluded: Path) -> list[dict[str, object]]:
    values = []
    for path in sorted(input_root.rglob(name)):
        if path == excluded:
            continue
        value = load_json(path)
        if isinstance(value, dict):
            values.append({"source": str(path), "manifest": value})
    return values


def _aggregate_jsonl(input_root: Path, pattern: str, output: Path) -> int:
    count = 0
    sources = [
        path for path in sorted(input_root.rglob(pattern))
        if path != output and path.parent != input_root
    ]
    for path in sources:
        for line in path.read_text().splitlines():
            if not line.strip():
                continue
            value = json.loads(line)
            if not isinstance(value, dict):
                value = {"value": value}
            value["source"] = str(path)
            append_jsonl(output, value)
            count += 1
    return count


def _count_jsonl(input_root: Path, pattern: str) -> int:
    count = 0
    for path in sorted(input_root.rglob(pattern)):
        if path.parent == input_root:
            continue
        with path.open("r", encoding="utf-8") as handle:
            count += sum(bool(line.strip()) for line in handle)
    return count


def _aggregate_final_jsonl(input_root: Path, pattern: str, output: Path) -> int:
    count = 0
    sources = [
        path for path in sorted(input_root.rglob(pattern))
        if path != output and path.parent != input_root
    ]
    for path in sources:
        lines = [line for line in path.read_text().splitlines() if line.strip()]
        if not lines:
            continue
        value = json.loads(lines[-1])
        if not isinstance(value, dict):
            value = {"value": value}
        value["source"] = str(path)
        append_jsonl(output, value)
        count += 1
    return count


def _aggregate_guards(input_root: Path, output: Path) -> int:
    count = 0
    for path in sorted(input_root.rglob("guard.json")):
        value = load_json(path)
        if not isinstance(value, dict):
            continue
        append_jsonl(output, {"source": str(path), **value})
        count += 1
    return count


def _planned_process_identities(
    matrices: list[dict[str, object]],
) -> set[tuple[str, str, int, str, int]]:
    identities: set[tuple[str, str, int, str, int]] = set()
    for item in matrices:
        manifest = item["manifest"]
        revision = str(manifest.get("revision"))
        matrix = str(manifest.get("matrix"))
        repetitions = int(manifest.get("repetitions", 0))
        for cell in manifest.get("cells", []):
            for repetition in range(repetitions):
                identities.add(
                    (revision, matrix, int(cell["size"]), str(cell["case"]), repetition)
                )
    return identities


def _status_identity(item: dict[str, object], repetition: int) -> tuple[str, str, int, str, int]:
    source = Path(str(item["source"]))
    matrix = source.parent.name
    if matrix in {"ledger", "history", "joint"}:
        matrix = f"{matrix}-v2"
    return (
        str(item.get("revision")),
        matrix,
        int(item.get("size", 0)),
        str(item.get("case")),
        repetition,
    )


def _normalize_statuses(
    statuses: list[dict[str, object]], matrices: list[dict[str, object]],
) -> tuple[list[dict[str, object]], list[str]]:
    """Expand legacy cell rows and account for every planned process identity."""
    planned = _planned_process_identities(matrices)
    by_identity: dict[tuple[str, str, int, str, int], dict[str, object]] = {}
    issues: list[str] = []
    for item in statuses:
        repetitions = (
            [int(item["repetition"])]
            if item.get("repetition") is not None
            else list(range(int(item.get("planned_process_runs", 1))))
        )
        for repetition in repetitions:
            identity = _status_identity(item, repetition)
            expanded = {**item, "repetition": repetition}
            expanded.pop("planned_process_runs", None)
            if item.get("repetition") is None:
                expanded["expanded_from_legacy_cell_record"] = True
            if identity in by_identity:
                issues.append("duplicate_status_identity:" + ":".join(map(str, identity)))
                continue
            by_identity[identity] = expanded
    for identity in sorted(planned - set(by_identity)):
        revision, matrix, size, case, repetition = identity
        peers = [
            value
            for key, value in by_identity.items()
            if key[:4] == identity[:4]
        ]
        budget_exhausted = any(item.get("reason") == "budget_exhausted" for item in peers)
        by_identity[identity] = {
            "revision": revision,
            "size": size,
            "case": case,
            "repetition": repetition,
            "status": "not_run",
            "reason": "budget_exhausted" if budget_exhausted else "status_record_missing",
            "source": f"audit-derived:{matrix}",
            "derived_for_complete_accounting": True,
        }
        issues.append("missing_status_identity:" + ":".join(map(str, identity)))
    for identity in sorted(set(by_identity) - planned):
        issues.append("unplanned_status_identity:" + ":".join(map(str, identity)))
    ordered = [by_identity[identity] for identity in sorted(by_identity)]
    return ordered, sorted(set(issues))


def _cell_counts(statuses: list[dict[str, object]]) -> Counter[str]:
    cells: dict[tuple[str, str, int, str], list[dict[str, object]]] = {}
    for item in statuses:
        source = str(item.get("source", ""))
        matrix = source.split(":", 1)[1] if source.startswith("audit-derived:") else Path(source).parent.name
        if matrix in {"ledger", "history", "joint"}:
            matrix = f"{matrix}-v2"
        key = (str(item.get("revision")), matrix, int(item.get("size", 0)), str(item.get("case")))
        cells.setdefault(key, []).append(item)
    counts: Counter[str] = Counter()
    for records in cells.values():
        if len(records) == 3 and all(item.get("status") == "success" for item in records):
            counts["success"] += 1
        elif any(item.get("status") == "failed" for item in records):
            counts["failed"] += 1
        elif any(item.get("status") == "censored" for item in records):
            counts["censored"] += 1
        else:
            counts["not_run"] += 1
    return counts


def _current_revision_priority_ok(matrices: list[dict[str, object]]) -> bool:
    created: dict[tuple[str, str], datetime] = {}
    for item in matrices:
        manifest = item["manifest"]
        try:
            timestamp = datetime.fromisoformat(str(manifest["created_at"]))
        except (KeyError, ValueError):
            return False
        created[(str(manifest.get("revision")), str(manifest.get("matrix")))] = timestamp
    current = [
        created.get((CURRENT_REVISION, matrix))
        for matrix in ("ledger-v2", "history-v2", "joint-v2")
    ]
    historical = [time for (revision, _), time in created.items() if revision != CURRENT_REVISION]
    return all(time is not None for time in current) and bool(historical) and max(current) <= min(historical)


def _measurement_proc_coverage(
    successful_results: list[dict[str, object]], statuses: list[dict[str, object]],
) -> tuple[int, int]:
    covered = 0
    successful_paths = [
        Path(str(item["result"]))
        for item in statuses
        if item.get("status") == "success" and item.get("result")
    ]
    for result_path in successful_paths:
        proc = result_path.parent / "proc.jsonl"
        if not proc.is_file():
            continue
        lines = [line for line in proc.read_text().splitlines() if line.strip()]
        if lines and REQUIRED_PROC_FIELDS <= json.loads(lines[-1]).keys():
            covered += 1
    return covered, len(successful_results)


def _classify_grade(
    instrumentation_failures: list[str], mandatory_complete: bool,
) -> str:
    if instrumentation_failures:
        return GRADE_VALIDATION_FAILED
    if mandatory_complete:
        return GRADE_COMPLETE
    return GRADE_LIMITED


def _assert_immutable_output_outside_source(input_root: Path, output: Path) -> None:
    source = input_root.resolve(strict=True)
    resolved_output = output.resolve(strict=False)
    if resolved_output == source or source in resolved_output.parents:
        raise SafetyError("--immutable-source output must be outside the input root")


def command_summarize(args: argparse.Namespace) -> None:
    root, input_root = require_existing(args.input, "dir")
    if args.immutable_source:
        _assert_immutable_output_outside_source(input_root, args.output)
    output_root = args.output.parent
    run_root_for(args.output)
    if args.output.exists():
        raise SafetyError("existing summary output refused")
    raw_statuses = _read_statuses(input_root)
    successful_results = []
    for item in raw_statuses:
        result = item.get("result")
        if item.get("status") == "success" and result and Path(str(result)).is_file():
            successful_results.append(load_json(Path(str(result))))
    logical_runs = []
    for result in successful_results:
        events = result.get("events", [])
        logical_runs.append({
            "revision": result.get("revision"), "case": result.get("case"),
            "fixture_sha": result.get("fixture_sha"), "total_ns": result.get("total_ns"),
            "logical_read_bytes": sum(int(event.get("logical_read_bytes", 0)) for event in events),
            "logical_write_bytes": sum(int(event.get("logical_write_bytes", 0)) for event in events),
            "allocator_live_bytes": result.get("allocator_live_bytes"),
            "allocator_peak_live_bytes": result.get("allocator_peak_live_bytes"),
        })
    environment = find_environment(root)
    root_build = output_root / "build-manifest.json"
    root_fixture = output_root / "fixture-manifest.json"
    root_matrix = output_root / "matrix-plan.json"
    root_status = output_root / "case-status.jsonl"
    root_phase = output_root / "phase.jsonl"
    root_proc = output_root / "proc.jsonl"
    root_cgroup = output_root / "cgroup.jsonl"
    root_proc_final = output_root / "proc-final.jsonl"
    root_cgroup_final = output_root / "cgroup-final.jsonl"
    root_guards = output_root / "guard-results.jsonl"
    builds = _aggregate_json_manifests(input_root, "build-manifest.json", input_root / "build-manifest.json")
    fixtures = _aggregate_json_manifests(input_root, "fixture-manifest.json", input_root / "fixture-manifest.json")
    matrices = _aggregate_json_manifests(input_root, "matrix-plan.json", input_root / "matrix-plan.json")
    validations = _aggregate_json_manifests(input_root, "validation.json", input_root / "validation.json")
    trace_sources = _aggregate_json_manifests(
        input_root, "trace-summary.json", input_root / "trace-summary.json",
    )
    planned_cells = sum(len(item["manifest"].get("cells", [])) for item in matrices)
    planned_process_runs = sum(int(item["manifest"].get("process_runs", 0)) for item in matrices)
    statuses, status_identity_issues = _normalize_statuses(raw_statuses, matrices)
    counts = Counter(str(item.get("status")) for item in statuses)
    reasons = Counter(str(item.get("reason")) for item in statuses if item.get("reason"))
    cell_counts = _cell_counts(statuses)
    trace_successes = sum(
        item["manifest"].get("status") == "success" for item in trace_sources
    )
    trace_failures = sum(
        item["manifest"].get("status") == "failed" for item in trace_sources
    )
    proc_covered, proc_required = _measurement_proc_coverage(
        successful_results, raw_statuses,
    )
    # The authorized archive patch has no injectable production transport
    # boundary.  A helper-local counter would observe only itself, so it cannot
    # turn the network namespace proof into an attempts==0 measurement.
    transport_attempts = None
    transport_all_denied = None
    validation_contract_ok = (
        len(validations) == len(REVISIONS)
        and all(
            item["manifest"].get("status") == "success"
            and item["manifest"].get("semantic_contract") == VALIDATION_CONTRACT
            and item["manifest"].get("archive", {}).get("status") == "success"
            for item in validations
        )
    )
    instrumentation_failures: list[str] = []
    if status_identity_issues:
        instrumentation_failures.append("planned_process_identity_accounting_incomplete")
    if reasons.get("archive_seam_case_unavailable"):
        instrumentation_failures.append("required_archive_seam_case_unavailable")
    if proc_required and proc_covered != proc_required:
        instrumentation_failures.append("required_measurement_proc_fields_missing")
    instrumentation_failures.append("transport_boundary_unavailable_unmeasured")
    if not validation_contract_ok:
        instrumentation_failures.append("tool_validation_semantic_contract_missing")
    if not _current_revision_priority_ok(matrices):
        instrumentation_failures.append("current_revision_priority_violated")
    if counts.get("failed") or trace_failures:
        instrumentation_failures.append("child_or_trace_failure")
    instrumentation_failures = sorted(set(instrumentation_failures))
    limitation_reasons = {
        reason: count
        for reason, count in sorted(reasons.items())
        if reason in {
            "budget_exhausted", "isolation_unavailable", "memory_limit", "timeout",
            "fixture_size_cap", "build_budget_exhausted", "offline_dependency_unavailable",
        }
    }
    mandatory_cells_complete = (
        planned_cells == 114
        and planned_process_runs == 342
        and len(statuses) == 342
        and cell_counts.get("success", 0) == 114
        and trace_successes == 3
        and not instrumentation_failures
    )
    grade = _classify_grade(instrumentation_failures, mandatory_cells_complete)
    write_json_atomic(root_build, {"schema_version": 1, "revisions": builds})
    write_json_atomic(root_fixture, {"schema_version": 1, "manifests": fixtures})
    write_json_atomic(root_matrix, {"schema_version": 1, "plans": matrices,
                                    "planned_cells": planned_cells,
                                    "planned_process_runs": planned_process_runs})
    for aggregate in (
        root_status, root_phase, root_proc, root_cgroup, root_proc_final, root_cgroup_final, root_guards,
    ):
        aggregate.unlink(missing_ok=True)
    for item in statuses:
        append_jsonl(root_status, item)
    phase_count = 0
    for result in successful_results:
        for event in result.get("events", []):
            append_jsonl(root_phase, {**event, "case": result.get("case"), "revision": result.get("revision"),
                                      "pid": result.get("pid"), "fixture_sha": result.get("fixture_sha")})
            phase_count += 1
    if phase_count == 0:
        append_jsonl(root_phase, {"status": "not_run", "reason": "archive_measurement_not_started"})
    if args.immutable_source:
        proc_samples = _count_jsonl(input_root, "proc.jsonl")
        cgroup_samples = _count_jsonl(input_root, "cgroup.jsonl")
    else:
        proc_samples = _aggregate_jsonl(input_root, "proc.jsonl", root_proc)
        cgroup_samples = _aggregate_jsonl(input_root, "cgroup.jsonl", root_cgroup)
    proc_final_samples = _aggregate_final_jsonl(input_root, "proc.jsonl", root_proc_final)
    cgroup_final_samples = _aggregate_final_jsonl(input_root, "cgroup.jsonl", root_cgroup_final)
    guard_results = _aggregate_guards(input_root, root_guards)
    write_json_atomic(output_root / "trace-summary.json", {"schema_version": 1, "runs": trace_sources})
    logical_groups: dict[tuple[str, str, str], list[dict[str, object]]] = {}
    for item in logical_runs:
        key = (str(item["revision"]), str(item["case"]), str(item["fixture_sha"]))
        logical_groups.setdefault(key, []).append(item)
    logical_summary = []
    for key, values in sorted(logical_groups.items()):
        logical_summary.append({
            "revision": key[0], "case": key[1], "fixture_sha": key[2], "runs": len(values),
            "logical_read_bytes_median": statistics.median(
                int(item["logical_read_bytes"]) for item in values
            ),
            "logical_write_bytes_median": statistics.median(
                int(item["logical_write_bytes"]) for item in values
            ),
            "total_ns_median": statistics.median(int(item["total_ns"]) for item in values),
            "allocator_live_bytes_median": statistics.median(
                int(item["allocator_live_bytes"]) for item in values
            ),
            "allocator_peak_live_bytes_median": statistics.median(
                int(item["allocator_peak_live_bytes"]) for item in values
            ),
        })
    source_summary_path = input_root / "summary.json"
    source_summary = load_json(source_summary_path) if source_summary_path.is_file() else {}
    source_observed = (
        datetime.fromisoformat(str(source_summary["created_at"]))
        if isinstance(source_summary, dict) and source_summary.get("created_at")
        else datetime.now(timezone.utc)
    )
    budget = _budget_snapshot(environment, source_observed)
    raw_weighted_process_records = sum(
        1 if item.get("repetition") is not None else int(item.get("planned_process_runs", 1))
        for item in raw_statuses
    )
    provenance_files = {}
    for name in ("environment.json", "summary.json", "summary-rerun.json", "case-status.jsonl", "report.md"):
        path = input_root / name
        if path.is_file():
            provenance_files[name] = {"bytes": path.stat().st_size, "sha256": sha256_file(path)}
    summary = {
        "schema_version": 2, "criteria": PROFILE, "created_at": utc_now(),
        "actual_head": environment.get("actual_head"),
        "head_at_summarize": subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=REPO_ROOT, text=True,
        ).strip(),
        "grade": grade, "synthetic_contribution_verdict": "unknown",
        "incident_0856_verdict": "unknown_missing_historical_process_cgroup_kernel_correlation",
        "source_run_root": str(input_root),
        "source_files": provenance_files,
        "source_status_records": len(raw_statuses),
        "source_weighted_process_records": raw_weighted_process_records,
        "status_records": len(statuses), "status_counts": dict(sorted(counts.items())),
        "status_identity_issues": status_identity_issues,
        "cell_counts": dict(sorted(cell_counts.items())),
        "reason_counts": dict(sorted(reasons.items())), "successful_child_results": len(successful_results),
        "instrumentation_validation_failures": instrumentation_failures,
        "resource_limitation_reasons": limitation_reasons,
        "validation_contract": VALIDATION_CONTRACT,
        "validation_contract_ok": validation_contract_ok,
        "current_revision_priority_ok": _current_revision_priority_ok(matrices),
        "h0_full_io": "unknown", "cpu_dominance": "unknown", "memory_dominance": "unknown",
        "joint_worker_delay": "unknown", "retained_growth": "unknown",
        "limits_readback": {"cgroup": environment["cgroup_readback_ok"],
                            "network_namespace": environment["network_namespace_ok"]},
        "preflight_runner_sha256": environment.get("runner_sha256"),
        "preflight_support_sha256": environment.get("support_sha256"),
        "summarizer_runner_sha256": sha256_file(ENTRY),
        "summarizer_support_sha256": _support_manifest(),
        "transport_attempts": transport_attempts,
        "transport_measurement_status": "unmeasured_no_injectable_boundary",
        "transport_all_attempts_denied": transport_all_denied,
        "fixture_requests": None,
        "fixture_request_measurement_status": "unmeasured_legacy_constant",
        "planned_cells": planned_cells, "planned_process_runs": planned_process_runs,
        "phase_events": phase_count, "proc_samples": proc_samples, "cgroup_samples": cgroup_samples,
        "proc_final_samples": proc_final_samples, "cgroup_final_samples": cgroup_final_samples,
        "guard_results": guard_results,
        "trace_successes": trace_successes, "trace_failures": trace_failures,
        "measurement_proc_required": proc_required,
        "measurement_proc_complete": proc_covered,
        "required_proc_fields": sorted(REQUIRED_PROC_FIELDS),
        "whole_run_budget": budget,
        "logical_io_runs": logical_runs, "logical_io_groups": logical_summary,
        "notes": [
            "Missing or censored cells are not imputed or extrapolated.",
            "Legacy cell-level not-run rows are expanded; four missing repetition identities are audit-derived as budget-exhausted and remain validation defects.",
            "The source raw tree is read-only; this audit summary and its aggregates are written to a separate run root.",
            "Synthetic 2GiB outcomes cannot prove the 2026-09-07 08:56 incident.",
            "No phase p95 sums are used as a total p95.",
        ],
    }
    write_json_new(args.output, summary)
    report = output_root / "report.md"
    if not report.exists():
        report.write_text(
            "# M1-A 계측 감사 교정 보고\n\n"
            f"- 등급: `{grade}` (계측 도구 검증 실패)\n"
            f"- 원시 자료: `{input_root}` (수정하지 않음)\n"
            f"- synthetic 기여 판정: `unknown`\n"
            f"- 08:56 사고 인과/OOM 판정: `unknown`\n"
            f"- process 상태 342건: `{dict(sorted(counts.items()))}`\n"
            f"- cell 상태 114건: `{dict(sorted(cell_counts.items()))}`\n"
            f"- 미실행/실패 사유: `{dict(sorted(reasons.items()))}`\n"
            f"- 계측 검증 실패: `{instrumentation_failures}`\n"
            f"- 자원 제한 사유(별도): `{limitation_reasons}`\n"
            f"- 원시 status 행/가중 process 수: `{len(raw_statuses)}/{raw_weighted_process_records}`\n"
            f"- 보정 status 행/계획 process 수: `{len(statuses)}/{planned_process_runs}`\n"
            f"- 계측 process 필수 proc 필드 완비: `{proc_covered}/{proc_required}`\n"
            "- transport 계측: `unmeasured_no_injectable_boundary`; 상수/자기시험 counter를 사용하지 않음\n"
            f"- 전체 예산 elapsed/overrun: `{budget['elapsed_seconds']:.6f}s/{budget['post_deadline_cleanup_overrun_seconds']:.6f}s`\n"
            f"- cgroup readback: `{environment['cgroup_readback_ok']}`; network namespace: `{environment['network_namespace_ok']}`\n"
            "- 운영 원장·운영 코드·배포·브로커/주문·외부 호출은 사용하지 않았다.\n"
            "- 누락 표본을 보간하지 않았으므로 지배/보조/기각 판정은 내리지 않는다.\n",
            encoding="utf-8",
        )
    print(json.dumps({"grade": grade, "counts": dict(counts)}, sort_keys=True))


def command_worker(args: argparse.Namespace) -> None:
    config = load_json(args.config)
    if not isinstance(config, dict):
        raise SafetyError("invalid worker config")
    action = config.get("action")
    if action == "generate":
        path = Path(config["path"])
        run_root_for(path)
        if path.exists():
            raise SafetyError("worker fixture output exists")
        if config["shape"] == "series-scale-v2":
            result = generate_series_scale(path, int(config["size"]), int(config["seed"]))
        elif config["shape"] == "summary-shape-v2":
            result = generate_summary_shape(path, int(config["seed"]))
        else:
            raise SafetyError("worker shape unsupported")
        write_json_new(Path(config["result"]), result)
    elif action == "inventory":
        path = Path(config["path"])
        run_root_for(path)
        if hash_file(path) != config["expected_sha"]:
            raise SafetyError("inventory input changed before child start")
        write_json_new(Path(config["result"]), stream_inventory(path))
    elif action == "command":
        stdout = Path(config["stdout"])
        run_root_for(stdout)
        with stdout.open("x", encoding="utf-8") as handle:
            completed = subprocess.run(config["command"], cwd=config["cwd"], env=safe_env(config.get("env")),
                                       stdout=handle, stderr=subprocess.STDOUT, check=False)
        if completed.returncode:
            raise SystemExit(completed.returncode)
    else:
        raise SafetyError(f"unknown worker action: {action}")


def main() -> None:
    parser = _parser()
    args = parser.parse_args()
    if args.subcommand is None:
        parser.print_help()
        return
    dispatch = {
        "preflight": command_preflight, "generate": command_generate,
        "inventory": command_inventory, "build": command_build,
        "validate": command_validate, "run": command_run,
        "trace": command_trace, "summarize": command_summarize,
        "_worker": command_worker,
    }
    try:
        dispatch[args.subcommand](args)
    except (SafetyError, FixtureError) as error:
        raise SystemExit(f"M1-A refused: {error}") from error
