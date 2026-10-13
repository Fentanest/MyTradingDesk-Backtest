#!/usr/bin/env python3
"""Run the five isolated M2 series-ledger gates from one pinned manifest.

The harness refuses implicit/default inputs.  It verifies every protected input,
the exact product and test executables, all 32 adopted caps, the frozen reader
artifact and immutable reader image before creating a scenario directory.  All
data roots live below an explicit temporary output directory; no service,
provider, broker, or operating mount is opened.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
NAMESPACE = Path("candle-ingestion/series-ledger-v2")
ACTIVE = NAMESPACE / "ACTIVE.json"
REQUIRED_INPUT_ROLES = {"source", "csv", "wal", "calendar", "proof"}
CAPS = {
    "os_writer_processes": 1,
    "hot_projection_concurrency": 2,
    "comparison_concurrency": 1,
    "max_input_bytes": 2_147_483_648,
    "max_series": 100_000,
    "max_date_entries": 4_000_000,
    "max_coordinate_bytes": 8_388_608,
    "max_coordinate_dates": 16_384,
    "max_metadata_page_bytes": 1_048_576,
    "max_metadata_root_bytes": 131_072,
    "max_metadata_lock_pin_cache_bytes": 67_108_864,
    "max_hot_transient_bytes": 134_217_728,
    "max_harness_rss_one_writer_bytes": 536_870_912,
    "max_harness_rss_two_hot_projection_bytes": 805_306_368,
    "warm_samples": 100,
    "normal_hot_p95_ms": 250,
    "largest_hot_p95_ms": 2_000,
    "lease_wait_p95_ms": 50,
    "metadata_publication_lock_p95_ms": 250,
    "max_hot_coordinate_temporaries": 2,
    "max_metadata_publication_sets": 1,
    "max_scratch_bytes": 4_294_967_296,
    "max_new_files_and_directories": 250_000,
    "cargo_build_jobs": 2,
    "small_fault_case_deadline_seconds": 30,
    "small_matrix_deadline_seconds": 600,
    "import_deadline_seconds": 600,
    "export_deadline_seconds": 600,
    "unrelated_coordinate_payload_reads": 0,
    "unrelated_coordinate_payload_writes": 0,
    "date_only_full_index_rewrites": 0,
    "hot_whole_ledger_parse_sort": 0,
}


def fail(message: str) -> "NoReturn":
    raise AssertionError(message)


def sha256(path: Path, cap: int | None = None) -> str:
    digest = hashlib.sha256()
    total = 0
    with path.open("rb") as stream:
        while True:
            block = stream.read(64 * 1024)
            if not block:
                break
            total += len(block)
            if cap is not None and total > cap:
                fail(f"input exceeds cap: {path}")
            digest.update(block)
    return digest.hexdigest()


def within(path: Path, parent: Path) -> bool:
    try:
        path.relative_to(parent)
        return True
    except ValueError:
        return False


def reject_floating(value: Any, label: str) -> None:
    encoded = json.dumps(value, sort_keys=True)
    if ":latest" in encoded or "<" in encoded or ">" in encoded:
        fail(f"floating or placeholder value in {label}")


def read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def durable_json(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            json.dump(value, stream, ensure_ascii=False, indent=2, sort_keys=True)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
        parent = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(parent)
        finally:
            os.close(parent)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


class Gate:
    def __init__(self, manifest_path: Path, output: Path) -> None:
        self.manifest_path = manifest_path.resolve(strict=True)
        self.manifest = read_json(self.manifest_path)
        self.output = output.resolve()
        self.records: list[dict[str, Any]] = []
        self.before: dict[str, str] = {}
        self.inputs: dict[str, Path] = {}
        self._validate()

    def _validate_file(self, item: dict[str, Any], label: str, parent: Path | None = None) -> Path:
        if set(item) != {"path", "sha256"}:
            fail(f"{label} requires exact path/sha256")
        path = Path(item["path"])
        if not path.is_absolute() or not path.is_file() or path.is_symlink():
            fail(f"{label} must be an absolute regular non-symlink file")
        path = path.resolve(strict=True)
        if parent is not None and not within(path, parent):
            fail(f"{label} escapes fixture_root")
        expected = item["sha256"]
        if not isinstance(expected, str) or len(expected) != 64 or sha256(path) != expected:
            fail(f"{label} sha256 mismatch")
        return path

    def _validate(self) -> None:
        required = {
            "schema_version",
            "expected_head",
            "caps",
            "fixture_root",
            "inputs",
            "tool",
            "writer_driver",
            "old_reader",
            "migration_ids",
            "expected_listing_sha256_by_market",
        }
        if set(self.manifest) != required or self.manifest["schema_version"] != 1:
            fail("manifest schema/fields mismatch")
        reject_floating(self.manifest, "manifest")
        head = self.manifest["expected_head"]
        observed = subprocess.run(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, check=True, text=True, capture_output=True
        ).stdout.strip()
        if head != observed or len(head) != 40:
            fail(f"expected_head mismatch: {head} != {observed}")
        if self.manifest["caps"] != CAPS:
            fail("32-value cap manifest mismatch")
        if not within(self.output, Path(tempfile.gettempdir()).resolve()):
            fail("output-dir must be under the system temporary directory")
        fixture_root = Path(self.manifest["fixture_root"])
        if not fixture_root.is_absolute() or not fixture_root.is_dir() or fixture_root.is_symlink():
            fail("fixture_root must be an absolute non-symlink directory")
        fixture_root = fixture_root.resolve(strict=True)
        if within(self.output, fixture_root) or within(fixture_root, self.output):
            fail("fixture_root/output-dir overlap")
        inputs = self.manifest["inputs"]
        if set(inputs) != REQUIRED_INPUT_ROLES:
            fail("source/CSV/WAL/calendar/proof hashes are all required")
        for role, item in inputs.items():
            path = self._validate_file(item, f"inputs.{role}", fixture_root)
            self.inputs[role] = path
            self.before[role] = sha256(path, CAPS["max_input_bytes"])
        self.tool = self._validate_file(self.manifest["tool"], "tool")
        driver = self.manifest["writer_driver"]
        if set(driver) != {"executable", "argv"}:
            fail("writer_driver fields")
        self.driver = self._validate_file(driver["executable"], "writer_driver.executable")
        expected_driver_argv = [
            "--ignored",
            "--exact",
            "series_ledger_store::tests::m2_gate_wal_driver",
            "--nocapture",
            "--test-threads=1",
        ]
        if driver["argv"] != expected_driver_argv:
            fail("writer driver argv drift/empty")
        reader = self.manifest["old_reader"]
        reader_fields = {
            "revision",
            "binary",
            "image_id",
            "oci_manifest_digest",
            "image_archive",
            "reader_only_argv",
        }
        if set(reader) != reader_fields or len(reader["revision"]) != 40:
            fail("old_reader manifest fields/revision")
        self._validate_file(reader["binary"], "old_reader.binary")
        self._validate_file(reader["image_archive"], "old_reader.image_archive")
        if not reader["image_id"].startswith("sha256:") or len(reader["image_id"]) != 71:
            fail("old reader image ID must be immutable sha256")
        if not reader["oci_manifest_digest"].startswith("sha256:"):
            fail("old reader OCI digest required")
        if reader["reader_only_argv"] != [
            "/m2-old-reader",
            "full",
            "/fixtures/export",
            "kr",
            "us",
            "KR",
            "absent",
        ]:
            fail("old reader-only argv drift/empty")
        inspected = subprocess.run(
            ["docker", "image", "inspect", reader["image_id"], "--format", "{{.Id}}"],
            text=True,
            capture_output=True,
        )
        if inspected.returncode != 0 or inspected.stdout.strip() != reader["image_id"]:
            fail("pinned old-reader image is not locally available")
        ids = self.manifest["migration_ids"]
        if set(ids) != {"g1", "g2", "g3", "g4", "g5"}:
            fail("five fixed migration IDs required")
        if len(set(ids.values())) != 5 or any(not isinstance(value, str) or not value for value in ids.values()):
            fail("migration IDs must be nonempty and unique")
        hashes = self.manifest["expected_listing_sha256_by_market"]
        if set(hashes) != {"kr", "us", "KR", "absent"} or any(
            not isinstance(value, str) or len(value) != 64 for value in hashes.values()
        ):
            fail("four fixed old listing hashes required")
        if self.output.exists() and any(self.output.iterdir()):
            fail("output-dir must be absent or empty")

    def _record(self) -> None:
        durable_json(self.output / "result.json", {
            "manifest": str(self.manifest_path),
            "manifest_sha256": sha256(self.manifest_path),
            "records": self.records,
        })

    def run(
        self,
        stage: str,
        argv: list[str],
        expected_exit: int,
        timeout: int,
        extra_env: dict[str, str] | None = None,
        parse_status: bool = True,
    ) -> tuple[str, dict[str, Any] | None]:
        if not argv or any(not value for value in argv):
            fail(f"empty argv: {stage}")
        reject_floating(argv, stage)
        env = os.environ.copy()
        env.update(extra_env or {})
        started = time.time()
        process = subprocess.run(
            argv,
            cwd=ROOT,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=timeout,
        )
        log = self.output / "logs" / f"{stage}.log"
        log.parent.mkdir(parents=True, exist_ok=True)
        log.write_text(process.stdout, encoding="utf-8")
        status = None
        if parse_status:
            lines = [line for line in process.stdout.splitlines() if line.startswith("{")]
            if len(lines) != 1:
                fail(f"{stage}: expected one JSON status line")
            status = json.loads(lines[0])
            if set(status) != {"status", "active_state", "migration_id", "epoch", "next_action"}:
                fail(f"{stage}: status DTO drift")
        record = {
            "stage": stage,
            "argv": argv,
            "environment": dict(sorted((extra_env or {}).items())),
            "expected_exit": expected_exit,
            "exit": process.returncode,
            "started": started,
            "ended": time.time(),
            "log": str(log),
            "log_sha256": sha256(log),
            "status": status,
        }
        self.records.append(record)
        self._record()
        if process.returncode != expected_exit:
            fail(f"{stage}: exit {process.returncode}, expected {expected_exit}; {log}")
        return process.stdout, status

    def common(self, command: str, data: Path, work: Path, deadline: int) -> list[str]:
        return [
            str(self.tool),
            command,
            "--data-root", str(data),
            "--work-dir", str(work),
            "--expected-head", self.manifest["expected_head"],
            "--max-input-bytes", str(CAPS["max_input_bytes"]),
            "--max-series", str(CAPS["max_series"]),
            "--max-date-entries", str(CAPS["max_date_entries"]),
            "--max-coordinate-bytes", str(CAPS["max_coordinate_bytes"]),
            "--deadline-seconds", str(deadline),
        ]

    def migration(self, command: str, data: Path, work: Path, migration_id: str) -> list[str]:
        return self.common(command, data, work, CAPS["import_deadline_seconds"]) + [
            "--source", str(self.inputs["source"]),
            "--source-sha256", self.before["source"],
            "--migration-id", migration_id,
        ]

    def prepare(
        self,
        label: str,
        data: Path,
        coordinate: str = "candle-store/krx/D/005930.csv",
        timestamp: int = 1_788_307_200,
    ) -> None:
        data.mkdir(parents=True, exist_ok=True)
        stdout, _ = self.run(
            f"{label}-prepare-committed",
            [str(self.driver), *self.manifest["writer_driver"]["argv"]],
            0,
            CAPS["small_fault_case_deadline_seconds"],
            {
                "M2_GATE_ACTION": "prepare-committed",
                "M2_GATE_DATA_ROOT": str(data),
                "M2_GATE_COORDINATE": coordinate,
                "M2_GATE_TIMESTAMP": str(timestamp),
            },
            parse_status=False,
        )
        if "M2_GATE_WAL=" not in stdout or '"committed":true' not in stdout.replace(" ", ""):
            fail(f"{label}: committed WAL driver evidence missing")

    def new_commit(self, label: str, data: Path) -> None:
        stdout, _ = self.run(
            f"{label}-new-commit",
            [str(self.driver), *self.manifest["writer_driver"]["argv"]],
            0,
            CAPS["small_fault_case_deadline_seconds"],
            {
                "M2_GATE_ACTION": "new-commit",
                "M2_GATE_DATA_ROOT": str(data),
                "M2_GATE_COORDINATE": "candle-store/krx/D/005930.csv",
                "M2_GATE_TIMESTAMP": "1788393600",
            },
            parse_status=False,
        )
        compact = stdout.replace(" ", "")
        if "M2_GATE_WAL=" not in stdout or '"projection":"satisfied"' not in compact:
            fail(f"{label}: physical-v2 commit evidence missing")

    def state(self, data: Path) -> dict[str, Any]:
        active_path = data / ACTIVE
        active_sha = sha256(active_path) if active_path.is_file() else None
        terminals = {"PREPARE": 0, "COMMIT": 0, "APPLIED": 0, "ABORT": 0}
        wal_hashes: dict[str, str] = {}
        wal_root = data / "candle-ingestion/wal"
        if wal_root.is_dir():
            for path in sorted(wal_root.glob("*.wal")):
                raw = path.read_bytes()
                if len(raw) > CAPS["max_input_bytes"]:
                    fail("WAL state exceeds cap")
                wal_hashes[path.name] = hashlib.sha256(raw).hexdigest()
                for terminal in terminals:
                    terminals[terminal] += raw.count(f'"kind":"{terminal}"'.encode())
        return {"active_sha256": active_sha, "wal_terminals": terminals, "wal_sha256": wal_hashes}

    def add_state(self, stage: str, data: Path) -> dict[str, Any]:
        value = self.state(data)
        self.records.append({"stage": stage, "state": value})
        self._record()
        return value

    def import_verify(self, label: str, data: Path, work: Path, migration_id: str) -> None:
        work.mkdir(parents=True, exist_ok=True)
        self.run(
            f"{label}-import",
            self.migration("import", data, work, migration_id),
            0,
            CAPS["import_deadline_seconds"],
        )
        self.run(
            f"{label}-verify",
            self.migration("verify", data, work, migration_id),
            0,
            CAPS["import_deadline_seconds"],
        )

    def activate(
        self,
        label: str,
        data: Path,
        work: Path,
        migration_id: str,
        expected_exit: int = 0,
        extra_env: dict[str, str] | None = None,
    ) -> dict[str, Any]:
        argv = self.migration("activate", data, work, migration_id) + ["--expected-active", "none"]
        _, status = self.run(
            f"{label}-activate",
            argv,
            expected_exit,
            CAPS["import_deadline_seconds"],
            extra_env,
        )
        assert status is not None
        return status

    def export(self, label: str, data: Path, work: Path, epoch: str, output: Path,
               expected_exit: int = 0, extra_env: dict[str, str] | None = None) -> None:
        output.parent.mkdir(parents=True, exist_ok=True)
        argv = self.common("export", data, work, CAPS["export_deadline_seconds"]) + [
            "--expected-epoch", epoch,
            "--output", str(output),
        ]
        self.run(label, argv, expected_exit, CAPS["export_deadline_seconds"], extra_env)

    def old_reader(self, export: Path, label: str) -> None:
        reader_root = self.output / label / "reader-copy"
        destination = reader_root / "candle-ingestion/series-date-ledger.json"
        destination.parent.mkdir(parents=True)
        shutil.copyfile(export, destination)
        destination.chmod(0o444)
        destination.parent.chmod(0o555)
        reader_root.chmod(0o555)
        reader = self.manifest["old_reader"]
        argv = [
            "docker", "run", "--rm", "--network", "none", "--read-only",
            "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
            "--user", "65534:65534",
            "--mount", f"type=bind,src={reader_root},dst=/fixtures/export,readonly",
            "--entrypoint", reader["reader_only_argv"][0],
            reader["image_id"],
            *reader["reader_only_argv"][1:],
        ]
        stdout, _ = self.run(
            f"{label}-old-reader",
            argv,
            0,
            CAPS["small_fault_case_deadline_seconds"],
            parse_status=False,
        )
        result_lines = [line for line in stdout.splitlines() if line.startswith("{")]
        if len(result_lines) != 1:
            fail("old reader did not emit one result")
        result = json.loads(result_lines[0])
        old_logical = json.loads(result["old_serialized_json"])
        exported = read_json(export)
        if old_logical != exported:
            fail("G1 old reader full-field comparison mismatch")
        if result["listing_sha256_by_market"] != self.manifest["expected_listing_sha256_by_market"]:
            fail("G1 old reader listing hashes mismatch")
        self.records.append({
            "stage": f"{label}-old-reader-comparison",
            "full_fields_equal": True,
            "listing_sha256_by_market": result["listing_sha256_by_market"],
            "export_sha256": sha256(export),
            "reader_copy_sha256": sha256(destination),
        })
        self._record()

    def g1(self) -> None:
        base = self.output / "g1"
        data, work = base / "data", base / "work"
        migration_id = self.manifest["migration_ids"]["g1"]
        self.prepare("g1", data)
        work.mkdir(parents=True)
        self.run(
            "g1-inspect",
            self.common("inspect", data, work, CAPS["small_fault_case_deadline_seconds"]),
            0,
            CAPS["small_fault_case_deadline_seconds"],
        )
        self.import_verify("g1", data, work, migration_id)
        status = self.activate("g1", data, work, migration_id)
        epoch = status["epoch"]
        if not isinstance(epoch, str) or len(epoch) != 64:
            fail("G1 activation epoch")
        after_activation = self.add_state("g1-after-activation", data)
        if after_activation["wal_terminals"]["APPLIED"] < 1:
            fail("G1 migration did not terminalize committed WAL")
        self.new_commit("g1", data)
        after_commit = self.add_state("g1-after-new-commit", data)
        if after_commit["wal_terminals"]["APPLIED"] < 2:
            fail("G1 new commit lacks APPLIED")
        export = base / "export" / "candle-ingestion/series-date-ledger.json"
        self.export("g1-export", data, work, epoch, export)
        self.old_reader(export, "g1")

    def g2(self) -> None:
        base = self.output / "g2"
        migration_id = self.manifest["migration_ids"]["g2"]
        data, work = base / "import" / "data", base / "import" / "work"
        self.prepare("g2-import", data)
        work.mkdir(parents=True)
        self.run(
            "g2-import-interrupted",
            self.migration("import", data, work, migration_id),
            3,
            CAPS["import_deadline_seconds"],
            {"M2_FAIL_IMPORT_AFTER_COORDINATES": "1"},
        )
        if (data / ACTIVE).exists():
            fail("G2 interrupted import published ACTIVE")
        self.run(
            "g2-resume",
            self.migration("resume", data, work, migration_id),
            0,
            CAPS["import_deadline_seconds"],
        )
        self.run(
            "g2-verify",
            self.migration("verify", data, work, migration_id),
            0,
            CAPS["import_deadline_seconds"],
        )

        redo_data, redo_work = base / "redo" / "data", base / "redo" / "work"
        self.prepare("g2-redo-first", redo_data)
        self.prepare(
            "g2-redo-second",
            redo_data,
            "candle-store/index/krx/D/001.csv",
            1_788_393_600,
        )
        redo_work.mkdir(parents=True)
        self.run(
            "g2-redo-interrupted",
            self.migration("import", redo_data, redo_work, migration_id),
            3,
            CAPS["import_deadline_seconds"],
            {"M2_FAIL_REDO_AFTER_TRANSACTIONS": "1"},
        )
        if (redo_data / ACTIVE).exists():
            fail("G2 interrupted private redo published ACTIVE")
        checkpoint = read_json(
            redo_work / "candidates" / migration_id / "checkpoint.json"
        )
        if checkpoint.get("redo_next_recovery") != 1 or checkpoint.get("complete") is not False:
            fail("G2 private redo checkpoint did not record one durable replacement")
        self.run(
            "g2-redo-resume",
            self.migration("resume", redo_data, redo_work, migration_id),
            0,
            CAPS["import_deadline_seconds"],
        )
        self.run(
            "g2-redo-verify",
            self.migration("verify", redo_data, redo_work, migration_id),
            0,
            CAPS["import_deadline_seconds"],
        )

    def g3(self) -> None:
        base = self.output / "g3"
        data, work = base / "data", base / "work"
        data.mkdir(parents=True)
        work.mkdir(parents=True)
        argv = self.migration("import", data, work, self.manifest["migration_ids"]["g3"])
        argv[argv.index("--source-sha256") + 1] = "0" * 64
        self.run("g3-source-mismatch", argv, 2, CAPS["import_deadline_seconds"])
        if (data / ACTIVE).exists():
            fail("G3 mismatch published ACTIVE")

    def g4(self) -> None:
        base = self.output / "g4"
        data, work = base / "data", base / "work"
        migration_id = self.manifest["migration_ids"]["g4"]
        self.prepare("g4", data)
        self.import_verify("g4", data, work, migration_id)
        self.activate(
            "g4-parent-fsync-fault",
            data,
            work,
            migration_id,
            4,
            {"M2_FAULT_ATOMIC_STAGE": "parent_fsync", "M2_FAULT_ATOMIC_PATH": "ACTIVE.json"},
        )
        unknown = self.add_state("g4-after-parent-fsync-fault", data)
        if unknown["active_sha256"] is None or unknown["wal_terminals"]["APPLIED"] != 0:
            fail("G4 parent-fsync uncertainty state")
        self.activate(
            "g4-terminal-fault",
            data,
            work,
            migration_id,
            4,
            {"M2_FAULT_TERMINALIZE": "1"},
        )
        terminal_fault = self.add_state("g4-after-terminal-fault", data)
        if terminal_fault["active_sha256"] != unknown["active_sha256"]:
            fail("G4 terminal failure changed ACTIVE")
        self.activate("g4-restart-one", data, work, migration_id)
        first = self.add_state("g4-after-restart-one", data)
        if first["wal_terminals"]["APPLIED"] < 1:
            fail("G4 restart did not terminalize WAL")
        self.activate("g4-restart-two", data, work, migration_id)
        second = self.add_state("g4-after-restart-two", data)
        if second != first:
            fail("G4 second restart is not idempotent")

    def g5(self) -> None:
        base = self.output / "g5"
        data, work = base / "data", base / "work"
        migration_id = self.manifest["migration_ids"]["g5"]
        self.prepare("g5", data)
        self.import_verify("g5", data, work, migration_id)
        status = self.activate("g5", data, work, migration_id)
        epoch = status["epoch"]
        self.new_commit("g5", data)
        active_before = self.state(data)
        output = base / "export" / "latest.json"
        self.export("g5-export-good", data, work, epoch, output)
        output_before = sha256(output)
        self.export(
            "g5-export-rename-fault",
            data,
            work,
            epoch,
            output,
            3,
            {"M2_FAULT_ATOMIC_STAGE": "rename", "M2_FAULT_ATOMIC_PATH": "latest.json"},
        )
        if sha256(output) != output_before or self.state(data) != active_before:
            fail("G5 failed export changed latest output or active new store")
        if any(path.name.endswith(".tmp") for path in output.parent.iterdir()):
            fail("G5 failed export leaked temporary output")

    def execute(self) -> None:
        self.output.mkdir(parents=True, exist_ok=True)
        self._record()
        self.g1()
        self.g2()
        self.g3()
        self.g4()
        self.g5()
        for role, path in self.inputs.items():
            if sha256(path, CAPS["max_input_bytes"]) != self.before[role]:
                fail(f"protected input changed: {role}")
        commands = [record["argv"][1] for record in self.records if record.get("argv") and record["argv"][0] == str(self.tool)]
        if set(commands) != {"inspect", "import", "resume", "verify", "activate", "export"}:
            fail("not all six product subcommands actually executed")
        summary = {
            "status": "PASS",
            "scenarios": ["G1", "G2", "G3", "G4", "G5"],
            "subcommands": sorted(set(commands)),
            "protected_inputs_unchanged": sorted(self.inputs),
            "records": len(self.records),
        }
        durable_json(self.output / "summary.json", summary)
        print(json.dumps(summary, sort_keys=True))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", required=True, type=Path)
    parser.add_argument("--output-dir", required=True, type=Path)
    args = parser.parse_args()
    try:
        Gate(args.manifest, args.output_dir).execute()
        return 0
    except (AssertionError, OSError, subprocess.SubprocessError, ValueError, KeyError) as error:
        print(json.dumps({"status": "FAIL", "error": str(error)}, sort_keys=True), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
