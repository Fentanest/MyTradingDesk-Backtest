"""One-shot validation, warning baseline, and generated-drift wiring.

Track 9 generated outputs must use an exact file allowlist and zero diff. A
warning-style baseline was rejected because generated drift has no accepted
nonzero state. Track D archived nine completed repair regressions, so the live
shell-test boundary is exactly three files.
"""

from __future__ import annotations

from collections import Counter
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

def test_broker_api_spec_index_accepts_current_evidence_set() -> None:
    result = subprocess.run(
        [sys.executable, "scripts/verify-api-spec-index.py", "--check"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stdout + result.stderr

def test_warning_manifest_pins_tools_packages_codes_and_counts() -> None:
    manifest = json.loads(
        (ROOT / "scripts/validation-warning-baseline.json").read_text(encoding="utf-8")
    )
    assert manifest["schema_version"] == 1
    baselines = {
        entry["tool"]: entry
        for entry in manifest["baselines"]
        if entry["tool"] != "ruff-upi"
    }
    assert set(baselines) == {"cargo-clippy"}
    ruff_upi = {
        entry["package"]: entry
        for entry in manifest["baselines"]
        if entry["tool"] == "ruff-upi"
    }
    assert set(ruff_upi) == {
        "apps/open-trading-api",
    }
    for entry in ruff_upi.values():
        assert entry["select"] == ["UP", "I"]
        assert entry["captured_at_head"]
        assert entry["violation_count"] == sum(entry["violations"].values())
        assert all(key.count("|") == 2 for key in entry["violations"])
    assert baselines["cargo-clippy"]["package"] == (
        "apps/open-trading-api/core-engine-rust"
    )
    assert baselines["cargo-clippy"]["dead_code_allowlist"] == (
        "clippy-dead-code-allowlist.json"
    )
    clippy_counts = baselines["cargo-clippy"]["warning_counts"]
    assert sum(clippy_counts.values()) == 181
    assert "dead_code" not in clippy_counts
    assert "unused_imports" not in clippy_counts
    for entry in baselines.values():
        assert entry["version"]
        assert all(
            isinstance(code, str)
            and code
            and isinstance(count, int)
            and count >= 0
            for code, count in entry["warning_counts"].items()
        )

    allowlist = json.loads(
        (ROOT / "scripts/clippy-dead-code-allowlist.json").read_text(encoding="utf-8")
    )
    assert allowlist["schema_version"] == 1
    entries = allowlist["entries"]
    # WF-1 now consumes HotCommit generation/digest; its stale allowance is removed.
    # P5-b made seven t8451 metadata symbols and scope_minute_symbols test-only.
    assert len(entries) == 18
    assert not any(
        entry["file"] == "src/series_ledger_store/writer.rs"
        and entry["symbol"] == "metadata_generation, projection_digest"
        for entry in entries
    )
    assert Counter(entry["owner"] for entry in entries) == {
        "M2-후속": 10,
        "W-F4": 6,
        "N17": 1,
        "N16-D1": 1,
    }
    assert all(entry["code"] == "dead_code" for entry in entries)
    assert all(
        not any(char in entry[field] for char in "*?[")
        for entry in entries
        for field in ("file", "symbol")
    )

def test_warning_checker_rejects_a_new_or_increased_code(tmp_path: Path) -> None:
    manifest = {
        "schema_version": 1,
        "baselines": [
            {
                "tool": "ruff",
                "version": "fixture",
                "package": "fixture-package",
                "warning_counts": {"F401": 1},
            }
        ],
    }
    manifest_path = tmp_path / "baseline.json"
    diagnostics_path = tmp_path / "ruff.json"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    checker = ROOT / "scripts/check-validation-warning-baseline.py"

    diagnostics_path.write_text(json.dumps([{"code": "F401"}]), encoding="utf-8")
    same = subprocess.run(
        [
            os.fspath(checker),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "ruff",
            "--input",
            os.fspath(diagnostics_path),
        ],
        text=True,
        capture_output=True,
        check=False,
    )
    assert same.returncode == 0

    diagnostics_path.write_text(
        json.dumps([{"code": "F401"}, {"code": "B006"}]), encoding="utf-8"
    )
    increased = subprocess.run(
        [
            os.fspath(checker),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "ruff",
            "--input",
            os.fspath(diagnostics_path),
        ],
        text=True,
        capture_output=True,
        check=False,
    )
    assert increased.returncode == 1
    assert "B006 actual=1 allowed=0" in increased.stdout

def test_warning_checker_deduplicates_same_cargo_diagnostic_across_targets(
    tmp_path: Path,
) -> None:
    manifest = {
        "schema_version": 1,
        "baselines": [
            {
                "tool": "cargo-clippy",
                "version": "fixture",
                "package": "fixture-package",
                "warning_counts": {"dead_code": 2},
            }
        ],
    }
    manifest_path = tmp_path / "baseline.json"
    diagnostics_path = tmp_path / "cargo.jsonl"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    checker = ROOT / "scripts/check-validation-warning-baseline.py"

    def warning(target: str, line: int) -> dict[str, object]:
        return {
            "reason": "compiler-message",
            "target": {"name": target},
            "message": {
                "level": "warning",
                "message": "function is never used",
                "code": {"code": "dead_code"},
                "spans": [
                    {
                        "file_name": "src/main.rs",
                        "line_start": line,
                        "line_end": line,
                        "column_start": 1,
                        "column_end": 8,
                        "is_primary": True,
                    }
                ],
            },
        }

    diagnostics_path.write_text(
        "\n".join(
            json.dumps(item)
            for item in (
                warning("main", 10),
                warning("secondary-bin", 10),
                warning("main", 20),
            )
        ),
        encoding="utf-8",
    )
    result = subprocess.run(
        [
            os.fspath(checker),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "cargo-clippy",
            "--input",
            os.fspath(diagnostics_path),
        ],
        text=True,
        capture_output=True,
        check=False,
    )
    assert result.returncode == 0
    assert "dead_code: 2/2" in result.stdout

def _dead_code_warning(symbol: str, line: int) -> dict[str, object]:
    return {
        "reason": "compiler-message",
        "message": {
            "level": "warning",
            "message": f"function `{symbol}` is never used",
            "code": {"code": "dead_code"},
            "spans": [
                {
                    "file_name": "src/fixture.rs",
                    "line_start": line,
                    "line_end": line,
                    "column_start": 1,
                    "column_end": len(symbol) + 1,
                    "is_primary": True,
                }
            ],
        },
    }

def _write_dead_code_fixture(
    tmp_path: Path, diagnostics: list[dict[str, object]], allow_symbols: list[str]
) -> tuple[Path, Path]:
    allowlist_path = tmp_path / "allowlist.json"
    allowlist_path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "entries": [
                    {
                        "file": "src/fixture.rs",
                        "symbol": symbol,
                        "code": "dead_code",
                        "owner": "fixture-owner",
                        "purpose": "fixture purpose",
                        "release_condition": "fixture release condition",
                    }
                    for symbol in allow_symbols
                ],
            }
        ),
        encoding="utf-8",
    )
    manifest_path = tmp_path / "baseline.json"
    manifest_path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "baselines": [
                    {
                        "tool": "cargo-clippy",
                        "version": "fixture",
                        "package": "fixture-package",
                        "dead_code_allowlist": allowlist_path.name,
                        "warning_counts": {},
                    }
                ],
            }
        ),
        encoding="utf-8",
    )
    diagnostics_path = tmp_path / "cargo.jsonl"
    diagnostics_path.write_text(
        "\n".join(json.dumps(diagnostic) for diagnostic in diagnostics),
        encoding="utf-8",
    )
    return manifest_path, diagnostics_path

def _run_warning_checker(
    manifest_path: Path, diagnostics_path: Path
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            os.fspath(ROOT / "scripts/check-validation-warning-baseline.py"),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "cargo-clippy",
            "--input",
            os.fspath(diagnostics_path),
        ],
        text=True,
        capture_output=True,
        check=False,
    )

def test_warning_checker_rejects_dead_code_outside_exact_allowlist(
    tmp_path: Path,
) -> None:
    manifest_path, diagnostics_path = _write_dead_code_fixture(
        tmp_path,
        [_dead_code_warning("allowed", 10), _dead_code_warning("injected", 20)],
        ["allowed"],
    )

    result = _run_warning_checker(manifest_path, diagnostics_path)

    assert result.returncode == 1
    assert "dead_code allowlist exact matches: 1" in result.stdout
    assert "dead_code: 1/0" in result.stdout
    assert "증가: dead_code actual=1 allowed=0" in result.stdout

def test_warning_checker_rejects_stale_dead_code_allowlist(tmp_path: Path) -> None:
    manifest_path, diagnostics_path = _write_dead_code_fixture(
        tmp_path, [], ["removed_symbol"]
    )

    result = _run_warning_checker(manifest_path, diagnostics_path)

    assert result.returncode == 1
    assert "dead_code allowlist exact matches: 0" in result.stdout
    assert "stale dead_code allowlist entries:" in result.stdout
    assert "dead_code src/fixture.rs::removed_symbol" in result.stdout

def test_warning_checker_accepts_exact_dead_code_allowlist(tmp_path: Path) -> None:
    manifest_path, diagnostics_path = _write_dead_code_fixture(
        tmp_path, [_dead_code_warning("allowed", 10)], ["allowed"]
    )

    result = _run_warning_checker(manifest_path, diagnostics_path)

    assert result.returncode == 0
    assert "dead_code allowlist exact matches: 1" in result.stdout
    assert "신규·증가 경고 0" in result.stdout

def test_warning_checker_inline_symbols_require_complete_exact_group(tmp_path: Path) -> None:
    grouped = _dead_code_warning("first", 10)
    grouped["message"]["message"] = "multiple methods are never used"
    grouped["message"]["spans"] = [
        {
            "file_name": "src/fixture.rs", "is_primary": True,
            "line_start": line, "line_end": line,
            "column_start": 4, "column_end": 4 + len(symbol),
            "text": [{"text": f"fn {symbol}() {{}}", "highlight_start": 4,
                      "highlight_end": 4 + len(symbol)}],
        }
        for line, symbol in [(10, "first"), (20, "second")]
    ]
    manifest, diagnostics = _write_dead_code_fixture(tmp_path, [grouped], ["first", "second"])
    payload = json.loads(manifest.read_text())
    baseline = payload["baselines"][0]
    baseline["dead_code_exact"] = json.loads((tmp_path / "allowlist.json").read_text())["entries"]
    del baseline["dead_code_allowlist"]
    manifest.write_text(json.dumps(payload))
    assert _run_warning_checker(manifest, diagnostics).returncode == 0

    # One missing method cannot suppress the whole rustc diagnostic.
    second = baseline["dead_code_exact"].pop()
    manifest.write_text(json.dumps(payload))
    result = _run_warning_checker(manifest, diagnostics)
    assert result.returncode == 1
    assert "dead_code: 1/0" in result.stdout
    baseline["dead_code_exact"].append(second)

    # A new same-named occurrence is not covered by the registered one.
    manifest.write_text(json.dumps(payload))
    with diagnostics.open("a") as output:
        output.write("\n" + json.dumps(_dead_code_warning("first", 30)))
    assert _run_warning_checker(manifest, diagnostics).returncode == 1
    diagnostics.write_text("")
    assert _run_warning_checker(manifest, diagnostics).returncode == 1
    baseline["dead_code_exact"][0]["symbol"] = "*"
    manifest.write_text(json.dumps(payload))
    assert _run_warning_checker(manifest, diagnostics).returncode == 2

def test_warning_checker_matches_same_named_dead_code_by_allowlist_multiplicity(
    tmp_path: Path,
) -> None:
    diagnostics = [_dead_code_warning("allocation", line) for line in (97, 353)]
    for diagnostic in diagnostics:
        diagnostic["message"]["message"] = "field `allocation` is never read"
    manifest_path, diagnostics_path = _write_dead_code_fixture(
        tmp_path, diagnostics, ["allocation", "allocation"]
    )

    both = _run_warning_checker(manifest_path, diagnostics_path)
    assert both.returncode == 0, both.stdout + both.stderr
    assert "신규·증가 경고 0" in both.stdout

    manifest_path, diagnostics_path = _write_dead_code_fixture(
        tmp_path, diagnostics, ["allocation"]
    )
    one = _run_warning_checker(manifest_path, diagnostics_path)
    assert one.returncode == 1, one.stdout + one.stderr
    assert "dead_code: 1/0" in one.stdout

def test_validate_all_keeps_explicit_language_boundaries() -> None:
    source = (ROOT / "scripts/validate-all.sh").read_text(encoding="utf-8")
    assert "scripts/verify-repository-contracts.sh" in source
    assert "scripts/verify-api-spec-index.py" in source
    assert "scripts/check-generated-drift.py" in source
    assert "scripts/tz-matrix-test.sh\" all --strict" in source
    assert 'scripts/tests/*.test.sh' in source
    assert "${#shell_tests[@]} -ne 4" in source
    for module in (
        "apps/open-trading-api/api-gateway-go",
        "apps/open-trading-api/ls-coordinator",
    ):
        assert module in source
    for package in (
        "apps/open-trading-api/backtester/frontend",
        "apps/open-trading-api/frontend-shared",
        "apps/open-trading-api/strategy_builder/frontend",
        "tests/e2e",
    ):
        assert package in source
    assert "TypeScript: tests/e2e test discovery" in source
    assert (
        'run_in_dir "strategy_builder frontend tests" \\\n'
        "  apps/open-trading-api/strategy_builder/frontend npm run test"
    ) in source

    broker_index_source = (ROOT / "scripts/verify-api-spec-index.py").read_text(
        encoding="utf-8"
    )
    assert "EXPECTED_FILES = frozenset(" in broker_index_source
    assert "CLASSIFIED_FILES = {" in broker_index_source
    assert 'BROKER_ROOT.glob("*.md")' in broker_index_source

    matrix_source = (ROOT / "scripts/tz-matrix-test.sh").read_text(encoding="utf-8")
    for outcome in ("fail", "flaky", "uniform", "skip"):
        assert f"[ ${outcome} -ne 0 ]" in matrix_source

def test_generated_drift_gate_pins_outputs_and_deleted_openapi_policy() -> None:
    source = (ROOT / "scripts/check-generated-drift.py").read_text(encoding="utf-8")
    makefile = (ROOT / "apps/open-trading-api/Makefile").read_text(encoding="utf-8")

    assert "EXPECTED_GENERATED_PATHS = (" in source
    assert "git\",\n            \"diff\",\n            \"--exit-code\",\n            \"--\"," in source
    assert "apps/open-trading-api/tr_registry.json" in source
    # P1: the unregistered gateway quote handlers are no longer generated.
    assert "generated_domestic_stock_quote.go" not in source
    assert "gen_go_handler.py" not in source
    assert "backtester/frontend/src/lib/api/generated/base.ts" in source
    assert "strategy_builder/frontend/src/lib/api/generated/base.ts" in source
    assert "backtester/frontend/src/generated/frontend-shared/api/client-core.ts" in source
    assert "strategy_builder/frontend/src/generated/frontend-shared/api/client-core.ts" in source
    assert "domestic-session-contract.json" in source
    assert "us-session-contract.json" in source
    assert "ls-market-event-contract.json" in source
    assert ".pytest_cache/phase2-openapi.yaml" not in source
    assert 'cache_dir / "phase2-openapi.yaml"' in source
    assert 'OPEN_API_ROOT / "docs/openapi.yaml"' in source
    assert "check-generated-drift:" in makefile

def test_registry_overrides_own_preexisting_generated_handler_corrections() -> None:
    registry = json.loads(
        (ROOT / "apps/open-trading-api/tr_registry.json").read_text(encoding="utf-8")
    )["entries"]

    domestic_params = {
        item["name"]: item
        for item in registry["domestic_stock.investor_trade_by_stock_daily"]["params"]
    }
    assert domestic_params["FID_ORG_ADJ_PRC"]["required"] is False
    assert domestic_params["FID_ETC_CLS_CODE"]["required"] is False

    overseas_nccs = registry["overseas_stock.inquire_nccs"]
    assert overseas_nccs["tr_id"]["paper"] == "VTTS3018R"
    nccs_params = {item["name"]: item for item in overseas_nccs["params"]}
    assert nccs_params["CTX_AREA_FK200"]["required"] is False
    assert nccs_params["CTX_AREA_NK200"]["required"] is False

    builder_source = (
        ROOT / "apps/open-trading-api/tools/build_tr_registry.py"
    ).read_text(encoding="utf-8")
    assert 'override_fields.pop("param_overrides", {})' in builder_source
    assert "param_overrides references unknown params" in builder_source

def test_tz_matrix_strict_rejects_uniform_failure_without_changing_default(
    tmp_path: Path,
) -> None:
    fake_root = tmp_path / "repo"
    (fake_root / "apps/open-trading-api/api-gateway-go").mkdir(parents=True)
    fake_bin = tmp_path / "bin"
    fake_bin.mkdir()
    fake_go = fake_bin / "go"
    fake_go.write_text(
        "#!/usr/bin/env bash\necho 'fixture failure'\nexit 1\n",
        encoding="utf-8",
    )
    fake_go.chmod(0o755)
    env = os.environ.copy()
    env["TZ_MATRIX_ROOT"] = os.fspath(fake_root)
    env["PATH"] = f"{fake_bin}:{env['PATH']}"
    script = ROOT / "scripts/tz-matrix-test.sh"

    default = subprocess.run(
        ["bash", os.fspath(script), "gateway"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    strict = subprocess.run(
        ["bash", os.fspath(script), "gateway", "--strict"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    assert default.returncode == 0
    assert "똑같이 실패" in default.stdout
    assert strict.returncode == 1
    assert "strict 판정" in strict.stdout

def _run_ruff_upi_checker(
    manifest_path: Path,
    diagnostics_path: Path,
    source_root: Path,
    *extra: str,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            os.fspath(ROOT / "scripts/check-validation-warning-baseline.py"),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "ruff-upi",
            "--package",
            "fixture-package",
            "--source-root",
            os.fspath(source_root),
            "--input",
            os.fspath(diagnostics_path),
            *extra,
        ],
        text=True,
        capture_output=True,
        check=False,
    )

def _ruff_upi_diagnostic(
    source_root: Path, relative: str, code: str, row: int, end_row: int | None = None
) -> dict[str, object]:
    return {
        "cell": None,
        "code": code,
        "filename": os.fspath(source_root / relative),
        "location": {"row": row, "column": 1},
        "end_location": {"row": end_row or row, "column": 20},
        "message": f"fixture {code}",
    }

def _write_ruff_upi_fixture(
    tmp_path: Path,
    violations: dict[str, int] | None,
    diagnostics: list[dict[str, object]],
) -> tuple[Path, Path]:
    manifest = {
        "schema_version": 1,
        "baselines": [
            {
                "tool": "ruff",
                "version": "fixture",
                "package": "other-package",
                "warning_counts": {},
            }
        ],
    }
    if violations is not None:
        manifest["baselines"].append(
            {
                "tool": "ruff-upi",
                "version": "fixture",
                "package": "fixture-package",
                "select": ["UP", "I"],
                "captured_at_head": "fixture",
                "violation_count": sum(violations.values()),
                "violations": violations,
            }
        )
    manifest_path = tmp_path / "baseline.json"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    diagnostics_path = tmp_path / "ruff-upi.json"
    diagnostics_path.write_text(json.dumps(diagnostics), encoding="utf-8")
    return manifest_path, diagnostics_path

def _ruff_upi_source(tmp_path: Path, relative: str, text: str) -> Path:
    source_root = tmp_path / "src"
    target = source_root / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text, encoding="utf-8")
    return source_root

FIXTURE_SOURCE = "from typing import Optional\n\nx: Optional[int] = None\n"

def test_ruff_upi_checker_fails_on_one_new_violation_with_empty_baseline(
    tmp_path: Path,
) -> None:
    source_root = _ruff_upi_source(tmp_path, "pkg/mod.py", FIXTURE_SOURCE)
    manifest_path, diagnostics_path = _write_ruff_upi_fixture(
        tmp_path, {}, [_ruff_upi_diagnostic(source_root, "pkg/mod.py", "UP045", 3)]
    )

    result = _run_ruff_upi_checker(manifest_path, diagnostics_path, source_root, "--check")

    assert result.returncode == 1, result.stdout + result.stderr
    assert "actual=1, allowed=0, new=1, stale=0" in result.stdout
    assert "신규 위반 1" in result.stdout
    assert "pkg/mod.py:3 UP045" in result.stdout

def test_ruff_upi_write_baseline_then_check_passes_and_keeps_other_entries(
    tmp_path: Path,
) -> None:
    source_root = _ruff_upi_source(tmp_path, "pkg/mod.py", FIXTURE_SOURCE)
    diagnostics = [
        _ruff_upi_diagnostic(source_root, "pkg/mod.py", "UP045", 3),
        _ruff_upi_diagnostic(source_root, "pkg/mod.py", "UP035", 1),
    ]
    manifest_path, diagnostics_path = _write_ruff_upi_fixture(
        tmp_path, None, diagnostics
    )

    written = _run_ruff_upi_checker(
        manifest_path,
        diagnostics_path,
        source_root,
        "--write-baseline",
        "--tool-version",
        "ruff fixture",
        "--captured-at-head",
        "deadbeef",
    )
    assert written.returncode == 0, written.stdout + written.stderr
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    tools = [(entry["tool"], entry["package"]) for entry in manifest["baselines"]]
    assert tools == [("ruff", "other-package"), ("ruff-upi", "fixture-package")]
    entry = manifest["baselines"][1]
    assert entry["version"] == "ruff fixture"
    assert entry["captured_at_head"] == "deadbeef"
    assert entry["select"] == ["UP", "I"]
    assert entry["violation_count"] == 2
    assert sorted(key.split("|")[:2] for key in entry["violations"]) == [
        ["pkg/mod.py", "UP035"],
        ["pkg/mod.py", "UP045"],
    ]

    checked = _run_ruff_upi_checker(manifest_path, diagnostics_path, source_root, "--check")
    assert checked.returncode == 0, checked.stdout + checked.stderr
    assert "actual=2, allowed=2, new=0, stale=0" in checked.stdout
    assert "신규 위반 0" in checked.stdout

def test_ruff_upi_checker_reports_stale_entries_without_failing(
    tmp_path: Path,
) -> None:
    source_root = _ruff_upi_source(tmp_path, "pkg/mod.py", FIXTURE_SOURCE)
    diagnostics = [_ruff_upi_diagnostic(source_root, "pkg/mod.py", "UP045", 3)]
    manifest_path, diagnostics_path = _write_ruff_upi_fixture(
        tmp_path, None, diagnostics
    )
    written = _run_ruff_upi_checker(
        manifest_path,
        diagnostics_path,
        source_root,
        "--write-baseline",
        "--tool-version",
        "ruff fixture",
        "--captured-at-head",
        "deadbeef",
    )
    assert written.returncode == 0, written.stdout + written.stderr
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    manifest["baselines"][1]["violations"]["pkg/gone.py|I001|0000000000000000"] = 1
    manifest["baselines"][1]["violation_count"] = 2
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")

    result = _run_ruff_upi_checker(manifest_path, diagnostics_path, source_root, "--check")

    assert result.returncode == 0, result.stdout + result.stderr
    assert "actual=1, allowed=2, new=0, stale=1" in result.stdout
    assert "stale baseline entries (정리 권고, 실패 아님): 1" in result.stdout
    assert "pkg/gone.py|I001|0000000000000000" in result.stdout
    assert "신규 위반 0" in result.stdout

def test_ruff_upi_checker_matches_across_line_number_shift(tmp_path: Path) -> None:
    source_root = _ruff_upi_source(tmp_path, "pkg/mod.py", FIXTURE_SOURCE)
    manifest_path, diagnostics_path = _write_ruff_upi_fixture(
        tmp_path, None, [_ruff_upi_diagnostic(source_root, "pkg/mod.py", "UP045", 3)]
    )
    written = _run_ruff_upi_checker(
        manifest_path,
        diagnostics_path,
        source_root,
        "--write-baseline",
        "--tool-version",
        "ruff fixture",
        "--captured-at-head",
        "deadbeef",
    )
    assert written.returncode == 0, written.stdout + written.stderr

    # Insert two lines above the violation: same code, new row number.
    (source_root / "pkg/mod.py").write_text(
        "# shifted\n# shifted\n" + FIXTURE_SOURCE, encoding="utf-8"
    )
    diagnostics_path.write_text(
        json.dumps([_ruff_upi_diagnostic(source_root, "pkg/mod.py", "UP045", 5)]),
        encoding="utf-8",
    )
    shifted = _run_ruff_upi_checker(manifest_path, diagnostics_path, source_root, "--check")
    assert shifted.returncode == 0, shifted.stdout + shifted.stderr
    assert "actual=1, allowed=1, new=0, stale=0" in shifted.stdout

    # Changing the offending line itself is a new violation (and the old one is stale).
    (source_root / "pkg/mod.py").write_text(
        "from typing import Optional\n\ny: Optional[str] = None\n", encoding="utf-8"
    )
    diagnostics_path.write_text(
        json.dumps([_ruff_upi_diagnostic(source_root, "pkg/mod.py", "UP045", 3)]),
        encoding="utf-8",
    )
    changed = _run_ruff_upi_checker(manifest_path, diagnostics_path, source_root, "--check")
    assert changed.returncode == 1, changed.stdout + changed.stderr
    assert "actual=1, allowed=1, new=1, stale=1" in changed.stdout

def test_ruff_upi_checker_rejects_write_baseline_for_other_tools(tmp_path: Path) -> None:
    manifest_path, diagnostics_path = _write_ruff_upi_fixture(tmp_path, {}, [])
    result = subprocess.run(
        [
            os.fspath(ROOT / "scripts/check-validation-warning-baseline.py"),
            "--manifest",
            os.fspath(manifest_path),
            "--tool",
            "ruff",
            "--input",
            os.fspath(diagnostics_path),
            "--write-baseline",
        ],
        text=True,
        capture_output=True,
        check=False,
    )
    assert result.returncode == 2
    assert "apply only to --tool ruff-upi" in result.stderr

def test_validate_all_runs_ruff_upi_baseline_for_remaining_package() -> None:
    script = (ROOT / "scripts/validate-all.sh").read_text(encoding="utf-8")
    assert "--tool ruff-upi" in script
    assert "--select UP,I --output-format=json" in script
    stage = script.split("ruff_upi_packages=(", 1)[1].split(")", 1)[0].split()
    assert stage == [
        "apps/open-trading-api",
    ]
