"""Small, bounded regressions for the M1-A tooling."""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

from archive_patch import ALLOC, CYCLE, DATA, WATCHBOT, apply_archive_patch
from common import (
    CURRENT_REVISION,
    REPO_ROOT,
    REVISIONS,
    SafetyError,
    run_root_for,
    safe_env,
    write_json_new,
)
from fixtures import (
    FixtureError,
    generate_series_scale,
    inventory,
    stream_ledger,
    summary_date_pool,
)
from guard import ISOLATION_COMMAND, LIMITS, _validate_ready
from m1bench import (
    GRADE_LIMITED,
    GRADE_VALIDATION_FAILED,
    RUN_TOTAL_BUDGET_SECONDS,
    _aggregate_final_jsonl,
    _aggregate_jsonl,
    _budget_snapshot,
    _classify_grade,
    _matrix_cells,
    _normalize_statuses,
    _revision_prerequisites,
    _run_budget_remaining,
    command_run,
    command_summarize,
    command_trace,
)


class M1BenchTests(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(tempfile.mkdtemp(prefix="m1-measure.test.", dir="/tmp"))

    def tearDown(self) -> None:
        shutil.rmtree(self.root)

    def run_args(self, output: str = "run") -> argparse.Namespace:
        environment = {
            "schema_version": 1,
            "profile": "m1-a-v2",
            "created_at": datetime.now(timezone.utc).isoformat(),
            "budget_started_at": datetime.now(timezone.utc).isoformat(),
            "large_experiments_allowed": True,
        }
        write_json_new(self.root / "environment.json", environment)
        build = self.root / "build.json"
        write_json_new(
            build,
            {"status": "success", "revision": CURRENT_REVISION, "binary": "/bin/true"},
        )
        fixtures = self.root / "fixtures"
        fixtures.mkdir()
        return argparse.Namespace(
            build=build,
            fixtures=fixtures,
            output=self.root / output,
            matrix="ledger-v2",
            repetitions=3,
            warm_cycles=20,
            limits="m1-a-v2",
        )

    def test_series_fixture_is_deterministic_and_stream_inventory_matches(self) -> None:
        first = generate_series_scale(self.root / "first.json", 1_000_000, 20_260_907)
        second = generate_series_scale(self.root / "second.json", 1_000_000, 20_260_907)
        self.assertEqual(first["sha256"], second["sha256"])
        self.assertEqual(first["bytes"], second["bytes"])
        measured = inventory(self.root / "first.json")
        self.assertEqual((measured["series"], measured["dates"]), (first["series"], first["dates"]))
        self.assertEqual(measured["sha256"], first["sha256"])

    def test_stream_parser_rejects_duplicate_and_truncated_json(self) -> None:
        complete = {
            "schema_version": 1, "reconciled_at": "x", "window_start": "x", "window_end": "x",
            "scan_complete": True, "series": [],
            "stats": {"files_discovered": 0, "series_scanned": 0, "bytes_read": 0,
                      "entries_written": 0, "limits": {}},
        }
        good = self.root / "good.json"
        good.write_text(json.dumps(complete))
        self.assertEqual(inventory(good)["series"], 0)
        duplicate = self.root / "duplicate.json"
        duplicate.write_text(good.read_text().replace('{"schema_version": 1,',
                                                       '{"schema_version": 1, "schema_version": 1,'))
        with self.assertRaises(FixtureError):
            inventory(duplicate)
        truncated = self.root / "truncated.json"
        truncated.write_bytes(good.read_bytes()[:-2])
        with self.assertRaises(FixtureError):
            inventory(truncated)

    def test_stream_parser_honors_record_cap_and_escapes(self) -> None:
        path = self.root / "escape.json"
        record = {
            "asset": "equity_kr", "market": "kr", "venue": "krx", "symbol": "M1\\\"X",
            "timeframe": "D", "eligibility": {}, "store_ref": "candle-store/krx/D/M1\\\"X.csv",
            "dates": [],
        }
        ledger = {"schema_version": 1, "reconciled_at": "x", "window_start": "x", "window_end": "x",
                  "scan_complete": True, "series": [record],
                  "stats": {"files_discovered": 1, "series_scanned": 1, "bytes_read": 0,
                            "entries_written": 0, "limits": {}}}
        path.write_text(json.dumps(ledger))
        self.assertEqual(inventory(path)["series"], 1)
        streamed = stream_ledger(path, max_record=32)
        with self.assertRaises(FixtureError):
            list(streamed.records)

    def test_path_gate_rejects_symlink_and_non_m1_root(self) -> None:
        self.assertEqual(run_root_for(self.root / "child"), self.root)
        link = self.root / "link"
        link.symlink_to("/tmp")
        with self.assertRaises(SafetyError):
            run_root_for(link / "escape")
        with self.assertRaises(SafetyError):
            run_root_for(Path("/tmp/not-m1/output"))

    def test_manifest_writer_refuses_overwrite(self) -> None:
        path = self.root / "manifest.json"
        write_json_new(path, {"a": 1})
        with self.assertRaises(FileExistsError):
            write_json_new(path, {"a": 2})

    def test_summary_pool_has_fixed_bounds_and_cardinality(self) -> None:
        pool = summary_date_pool()
        self.assertEqual((len(pool), len(set(pool)), pool[0], pool[-1]),
                         (3_953, 3_953, "20110103", "20260904"))

    def test_archive_patch_requires_exact_git_blob_and_is_archive_only(self) -> None:
        for revision in REVISIONS:
            source = self.root / f"source-{revision[:8]}"
            output = self.root / f"patch-output-{revision[:8]}"
            output.mkdir()
            for relative in (DATA, ALLOC, CYCLE, WATCHBOT):
                target = source / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(subprocess.check_output(
                    ["git", "show", f"{revision}:{relative.as_posix()}"], cwd=REPO_ROOT,
                ))
            manifest = apply_archive_patch(source, revision, output)
            self.assertTrue((source / "apps/open-trading-api/core-engine-rust/src/m1_bench.rs").is_file())
            self.assertIn("archive-only", manifest["purpose"])
            self.assertNotEqual(manifest["before"][DATA.as_posix()], manifest["after"][DATA.as_posix()])
        self.assertEqual(
            subprocess.check_output(
                ["git", "diff", "--name-only", "--", "apps/open-trading-api/core-engine-rust"],
                cwd=REPO_ROOT,
                text=True,
            ).strip(),
            "",
        )

    def test_network_gate_uses_proc_and_treats_sysfs_as_auxiliary(self) -> None:
        limits = {"memory_max": 10, "memory_high": 8, "pids": 4}
        ready = {
            "memory.max": "10", "memory.high": "8", "memory.swap.max": "0",
            "cpu.max": "100000 100000", "pids.max": "4",
            "proc_interfaces": ["lo"], "proc_route_rows": 0,
            "sys_interfaces_aux": ["eth0", "lo"],
        }
        self.assertEqual(_validate_ready(ready, limits, "systemd"), (True, None))
        ready["proc_route_rows"] = 1
        self.assertFalse(_validate_ready(ready, limits, "systemd")[0])
        self.assertEqual(ISOLATION_COMMAND[:2], ["unshare", "-Unm"])

    def test_build_limits_are_separate_from_measurement_children(self) -> None:
        build = LIMITS["build"]
        measurement = LIMITS["measurement_sequence"]
        self.assertEqual(
            (build["memory_max"], build["memory_high"], build["cpu_quota_percent"],
             build["cargo_build_jobs"], build["wall"]),
            (4_294_967_296, 3_221_225_472, 400, 4, 3_600),
        )
        self.assertEqual(
            (measurement["memory_max"], measurement["memory_high"], measurement["wall"]),
            (2_147_483_648, 1_610_612_736, 1_800),
        )

    def test_run_budget_uses_preflight_start_and_never_goes_negative(self) -> None:
        recent = {
            "created_at": datetime.now(timezone.utc).isoformat(),
            "budget_started_at": (datetime.now(timezone.utc) - timedelta(seconds=5)).isoformat(),
        }
        self.assertGreater(_run_budget_remaining(recent), RUN_TOTAL_BUDGET_SECONDS - 10)
        expired = {"created_at": (datetime.now(timezone.utc) - timedelta(hours=5)).isoformat()}
        self.assertEqual(_run_budget_remaining(expired), 0)
        snapshot = _budget_snapshot(expired)
        self.assertGreater(snapshot["post_deadline_cleanup_overrun_seconds"], 0)
        self.assertEqual(
            snapshot["start_provenance"], "legacy_environment_created_at_after_preflight",
        )

    def test_ledger_matrix_measures_size_scaling_before_sequences(self) -> None:
        cells = _matrix_cells("ledger-v2")
        self.assertEqual(
            [(cell["size"], cell["case"]) for cell in cells[:4]],
            [
                (100_000_000, "projection-single"),
                (100_000_000, "wal-single"),
                (500_000_000, "projection-single"),
                (500_000_000, "wal-single"),
            ],
        )
        self.assertEqual(len(cells), 24)

    def test_current_revision_precedes_every_historical_matrix(self) -> None:
        self.assertEqual(REVISIONS[0], CURRENT_REVISION)
        self.assertEqual(_revision_prerequisites(CURRENT_REVISION, "ledger-v2"), ())
        self.assertEqual(
            set(_revision_prerequisites(REVISIONS[1], "ledger-v2")),
            {
                (CURRENT_REVISION, "ledger-v2"),
                (CURRENT_REVISION, "history-v2"),
                (CURRENT_REVISION, "joint-v2"),
            },
        )

    def test_failed_100mb_lane_blocks_larger_sequence_and_contention(self) -> None:
        args = self.run_args()
        calls: list[tuple[str, int]] = []

        def guarded(_command, _output, _limit, allow_fallback=False, env=None, **_kwargs):
            del allow_fallback
            config = json.loads(Path(env["M1_CHILD_CONFIG"]).read_text())
            identity = (config["case"], Path(config["fixture"]).stat().st_size)
            calls.append(identity)
            if identity[0] == "projection-single" and identity[1] == 100_000_000:
                return {"status": "censored", "reason": "timeout"}
            return {"status": "success", "reason": None}

        fixtures: dict[int, Path] = {}
        for size in (100_000_000, 500_000_000):
            path = self.root / f"fixture-{size}"
            with path.open("wb") as handle:
                handle.truncate(size)
            fixtures[size] = path

        def fixture(_root, size):
            return {"path": str(fixtures[size]), "sha256": str(size)}

        with (
            mock.patch("m1bench._find_fixture", side_effect=fixture),
            mock.patch("m1bench._run_budget_remaining", return_value=1_000),
            mock.patch("m1bench.run_guarded", side_effect=guarded),
        ):
            command_run(args)
        statuses = [json.loads(line) for line in (args.output / "case-status.jsonl").read_text().splitlines()]
        self.assertEqual(len(statuses), 72)
        self.assertEqual(len({(row["size"], row["case"], row["repetition"]) for row in statuses}), 72)
        projection_calls = [item for item in calls if item[0].startswith("projection-")]
        self.assertEqual(projection_calls, [("projection-single", 100_000_000)])
        self.assertTrue(any(row["reason"] == "lane_prerequisite_failed" for row in statuses))
        lanes = json.loads((args.output / "lane-state.json").read_text())["lanes"]
        self.assertEqual(lanes["projection"]["failed_size"], 100_000_000)

    def test_budget_exhaustion_emits_every_process_identity_and_starts_no_more_children(self) -> None:
        args = self.run_args()
        starts = 0

        def guarded(*_args, **_kwargs):
            nonlocal starts
            starts += 1
            return {"status": "success", "reason": None}

        remaining = iter((100, 0))
        with (
            mock.patch(
                "m1bench._find_fixture",
                return_value={"path": str(self.root / "unused"), "sha256": "fixture"},
            ),
            mock.patch("m1bench._run_budget_remaining", side_effect=lambda _env: next(remaining, 0)),
            mock.patch("m1bench.run_guarded", side_effect=guarded),
        ):
            command_run(args)
        statuses = [json.loads(line) for line in (args.output / "case-status.jsonl").read_text().splitlines()]
        self.assertEqual(starts, 1)
        self.assertEqual(len(statuses), 72)
        self.assertEqual(len({(row["size"], row["case"], row["repetition"]) for row in statuses}), 72)
        self.assertEqual(sum(row["reason"] == "budget_exhausted" for row in statuses), 71)

    def test_legacy_status_accounting_exposes_missing_repetitions(self) -> None:
        revision = CURRENT_REVISION
        matrices = [{
            "source": "matrix.json",
            "manifest": {
                "revision": revision,
                "matrix": "ledger-v2",
                "repetitions": 3,
                "cells": [
                    {"case": "projection-single", "size": 100_000_000},
                    {"case": "wal-single", "size": 100_000_000},
                ],
            },
        }]
        source = str(self.root / "ledger" / "case-status.jsonl")
        statuses = [
            {"revision": revision, "case": "projection-single", "size": 100_000_000,
             "repetition": 0, "status": "not_run", "reason": "budget_exhausted", "source": source},
            {"revision": revision, "case": "wal-single", "size": 100_000_000,
             "planned_process_runs": 3, "status": "not_run", "reason": "budget_exhausted", "source": source},
        ]
        normalized, issues = _normalize_statuses(statuses, matrices)
        self.assertEqual(len(normalized), 6)
        self.assertEqual(len([issue for issue in issues if issue.startswith("missing_status_identity:")]), 2)
        self.assertEqual({item["reason"] for item in normalized}, {"budget_exhausted"})
        self.assertEqual(_classify_grade(issues, False), GRADE_VALIDATION_FAILED)
        self.assertEqual(_classify_grade([], False), GRADE_LIMITED)

    def test_immutable_summary_rejects_descendant_output_before_writing(self) -> None:
        write_json_new(
            self.root / "environment.json",
            {
                "schema_version": 1,
                "profile": "m1-a-v2",
                "created_at": datetime.now(timezone.utc).isoformat(),
            },
        )
        output = self.root / "audit-child" / "summary.json"
        args = argparse.Namespace(
            input=self.root,
            output=output,
            criteria="m1-a-v2",
            immutable_source=True,
        )
        with self.assertRaisesRegex(SafetyError, "outside the input root"):
            command_summarize(args)
        self.assertFalse(output.parent.exists())

    def test_trace_rechecks_budget_after_fixture_work_and_launches_no_child(self) -> None:
        base = self.run_args()
        args = argparse.Namespace(
            build=base.build,
            fixtures=base.fixtures,
            output=self.root / "trace",
            case="projection-single",
            size=100_000_000,
            limits="m1-a-v2",
        )
        fixture = {"path": str(self.root / "fixture.json"), "sha256": "fixture-sha"}
        with (
            mock.patch("m1bench._find_fixture", return_value=fixture),
            mock.patch("m1bench._run_budget_remaining", side_effect=(10, 0)) as budget,
            mock.patch("m1bench.shutil.which", return_value="/usr/bin/strace"),
            mock.patch("m1bench.run_guarded") as guarded,
        ):
            command_trace(args)
        self.assertEqual(budget.call_count, 2)
        guarded.assert_not_called()
        result = json.loads((args.output / "trace-summary.json").read_text())
        self.assertEqual((result["status"], result["reason"]), ("not_run", "budget_exhausted"))
        self.assertFalse((args.output / "raw").exists())

    def test_final_sample_aggregation_does_not_reingest_root_aggregate(self) -> None:
        raw = self.root / "raw" / "cell"
        raw.mkdir(parents=True)
        (raw / "proc.jsonl").write_text('{"sample":1}\n{"sample":2,"final":true}\n')
        aggregate = self.root / "proc.jsonl"
        final = self.root / "proc-final.jsonl"
        self.assertEqual(_aggregate_jsonl(self.root, "proc.jsonl", aggregate), 2)
        self.assertEqual(_aggregate_final_jsonl(self.root, "proc.jsonl", final), 1)
        self.assertEqual(json.loads(final.read_text())["sample"], 2)

    def test_isolated_environment_pins_toolchain_without_home(self) -> None:
        environment = safe_env()
        self.assertNotIn("HOME", environment)
        self.assertIn("CARGO_HOME", environment)
        self.assertIn("RUSTUP_HOME", environment)


if __name__ == "__main__":
    unittest.main()
