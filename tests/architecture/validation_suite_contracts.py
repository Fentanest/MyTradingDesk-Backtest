"""One-shot validation, warning baseline, and generated-drift wiring.

Track 9 generated outputs must use an exact file allowlist and zero diff. A
warning-style baseline was rejected because generated drift has no accepted
nonzero state. The live shell-test boundary is an explicit list of filenames
that must match the shell tests in the repository.
"""

from __future__ import annotations

import importlib.util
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
    shell_test_names = source.split("shell_tests=(\n", 1)[1].split("\n)", 1)[0]
    assert sorted(shell_test_names.split()) == sorted(
        path.name for path in (ROOT / "scripts/tests").glob("*.test.sh")
    )
    for module in (
        "apps/open-trading-api/api-gateway-go",
        "apps/open-trading-api/ls-coordinator",
    ):
        assert module in source
    for package in (
        "apps/open-trading-api/backtester/frontend",
        "apps/open-trading-api/frontend-shared",
        "tests/e2e",
    ):
        assert package in source
    assert "TypeScript: tests/e2e test discovery" in source
    assert (
        'run_in_dir "backtester frontend tests" \\\n'
        "  apps/open-trading-api/backtester/frontend npm run test"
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

def test_generated_drift_gate_pins_active_outputs() -> None:
    source = (ROOT / "scripts/check-generated-drift.py").read_text(encoding="utf-8")
    makefile = (ROOT / "apps/open-trading-api/Makefile").read_text(encoding="utf-8")

    assert "EXPECTED_GENERATED_PATHS = (" in source
    assert "git\",\n            \"diff\",\n            \"--exit-code\",\n            \"--\"," in source
    # P1: the unregistered gateway quote handlers are no longer generated.
    assert "generated_domestic_stock_quote.go" not in source
    assert "gen_go_handler.py" not in source
    assert "backtester/frontend/src/generated/frontend-shared/api/client-core.ts" in source
    assert "domestic-session-contract.json" in source
    assert "us-session-contract.json" in source
    assert "check-generated-drift:" in makefile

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

def test_tz_matrix_keeps_latency_records_and_go_failure_lines(
    tmp_path: Path,
) -> None:
    fake_root = tmp_path / "repo"
    (fake_root / "apps/open-trading-api/api-gateway-go").mkdir(parents=True)
    fake_bin = tmp_path / "bin"
    fake_bin.mkdir()
    fake_go = fake_bin / "go"
    env = os.environ.copy()
    env["TZ_MATRIX_ROOT"] = os.fspath(fake_root)
    env["TZ_MATRIX_GO_CACHE"] = os.fspath(tmp_path / "gocache")
    env["PATH"] = f"{fake_bin}:{env['PATH']}"
    script = ROOT / "scripts/tz-matrix-test.sh"
    record = (
        "LATENCY-BUDGET-EXCEEDED (non-blocking) test=fixture metric=elapsed "
        "measured_ms=9 budget_ms=1"
    )

    # A passing zone (and the control run) must still print the non-blocking record.
    fake_go.write_text(
        f"#!/usr/bin/env bash\necho '{record}'\nexit 0\n", encoding="utf-8"
    )
    fake_go.chmod(0o755)
    passed = subprocess.run(
        ["bash", os.fspath(script), "gateway"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    assert passed.returncode == 0, passed.stdout + passed.stderr
    # Four zones plus the control run.
    assert passed.stdout.count("LATENCY-BUDGET-EXCEEDED") == 5

    # A failing zone must show the child Go test's failure line, which sits inside
    # the Rust panic body and used to be dropped by the excerpt filter.
    fake_go.write_text(
        "#!/usr/bin/env bash\n"
        "echo '    n7s9_lrh_test.go:49: attempt 0 immediate Rust admission failed: status=503'\n"
        "exit 1\n",
        encoding="utf-8",
    )
    fake_go.chmod(0o755)
    failed = subprocess.run(
        ["bash", os.fspath(script), "gateway"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    assert failed.returncode == 0, failed.stdout + failed.stderr
    assert "n7s9_lrh_test.go:49: attempt 0 immediate Rust admission failed" in failed.stdout


def test_tz_matrix_control_only_failure_prints_failing_test_excerpt(
    tmp_path: Path,
) -> None:
    # #90·#47: 네 존은 통과, 대조군만 실패. 대조군 출력은 지연 기록 줄만 남겨 어느
    # 시험이 깨졌는지 로그에서 알 수 없었다. 판정(네 존 동일 → 계약 유지)은 그대로 두고
    # 대조군 실패 발췌에 시험 이름과 Go 실패 위치가 보여야 한다.
    fake_root = tmp_path / "repo"
    (fake_root / "apps/open-trading-api/api-gateway-go").mkdir(parents=True)
    fake_bin = tmp_path / "bin"
    fake_bin.mkdir()
    fake_go = fake_bin / "go"
    env = os.environ.copy()
    env["TZ_MATRIX_ROOT"] = os.fspath(fake_root)
    env["TZ_MATRIX_GO_CACHE"] = os.fspath(tmp_path / "gocache")
    env["COUNTER"] = os.fspath(tmp_path / "count")
    env["PATH"] = f"{fake_bin}:{env['PATH']}"
    script = ROOT / "scripts/tz-matrix-test.sh"
    fake_go.write_text(
        "#!/usr/bin/env bash\n"
        'n=$(( $(cat "$COUNTER" 2>/dev/null || echo 0) + 1 )); echo $n > "$COUNTER"\n'
        "if [ \"$n\" -le 4 ]; then\n"
        "  printf 'ok  \\tgithub.com/x/feed\\t0.1s\\n'\n"
        "  exit 0\n"
        "fi\n"
        "printf -- '--- FAIL: TestControlOnly (0.30s)\\n'\n"
        "printf '    feed_test.go:87: control replay mismatch\\nFAIL\\n'\n"
        "exit 1\n",
        encoding="utf-8",
    )
    fake_go.chmod(0o755)
    result = subprocess.run(
        ["bash", os.fspath(script), "gateway"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    # 판정 로직은 바뀌지 않는다 — 네 존이 같으면 기본 판정은 여전히 0.
    assert result.returncode == 0, result.stdout + result.stderr
    assert "대조군 TZ=UTC ❌ 실패 (exit 1)" in result.stdout
    assert "TestControlOnly" in result.stdout
    assert "feed_test.go:87: control replay mismatch" in result.stdout


def _fake_gateway_env(tmp_path: Path, script_body: str) -> dict[str, str]:
    fake_root = tmp_path / "repo"
    (fake_root / "apps/open-trading-api/api-gateway-go").mkdir(parents=True)
    fake_bin = tmp_path / "bin"
    fake_bin.mkdir()
    fake_go = fake_bin / "go"
    fake_go.write_text(script_body, encoding="utf-8")
    fake_go.chmod(0o755)
    env = os.environ.copy()
    env["TZ_MATRIX_ROOT"] = os.fspath(fake_root)
    env["TZ_MATRIX_GO_CACHE"] = os.fspath(tmp_path / "gocache")
    env["PATH"] = f"{fake_bin}:{env['PATH']}"
    return env


def _run_tz_matrix(env: dict[str, str], *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", os.fspath(ROOT / "scripts/tz-matrix-test.sh"), "gateway", *args],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )


def test_tz_matrix_detects_indented_go_subtest_failures(tmp_path: Path) -> None:
    # `go test` 들여쓰기 실패(`    --- FAIL: TestX/sub`)를 시그니처에서 놓치면
    # 한 존만 실패해도 "네 존 통과" 로 읽혔다. 실패 시그니처가 이를 담아야 한다.
    env = _fake_gateway_env(
        tmp_path,
        "#!/usr/bin/env bash\n"
        'if [ "$TZ" = Asia/Seoul ]; then\n'
        "  printf '    --- FAIL: TestSplit/subcase (0.01s)\\nFAIL\\n'\n"
        "  exit 1\n"
        "fi\n"
        "printf 'ok  \\tgithub.com/x/feed\\t0.1s\\n'\n"
        "exit 0\n",
    )

    result = _run_tz_matrix(env)

    assert result.returncode == 1, result.stdout + result.stderr
    assert "시간대 결함" in result.stdout
    assert "TestSplit/subcase" in result.stdout


def test_tz_matrix_treats_all_skipped_zones_as_not_run(tmp_path: Path) -> None:
    # 러너가 0건을 실행하고 exit 0 하면 미실행이다. 이를 uniform("네 존에서
    # 똑같이 실패")으로 분류하면 검사하지 않은 스위트가 판정된 것처럼 보인다.
    env = _fake_gateway_env(
        tmp_path,
        "#!/usr/bin/env bash\n"
        "printf 'ok  \\tgithub.com/x/feed\\t[no tests to run]\\n'\n"
        "exit 0\n",
    )

    default = _run_tz_matrix(env)
    strict = _run_tz_matrix(env, "--strict")

    assert default.returncode == 0, default.stdout + default.stderr
    assert "똑같이 실패" not in default.stdout
    assert "실행된 테스트가 없다" in default.stdout
    assert strict.returncode == 1
    assert "strict 판정" in strict.stdout


def test_check_generated_drift_restores_uncommitted_worktree_edits(
    tmp_path: Path,
) -> None:
    spec = importlib.util.spec_from_file_location(
        "check_generated_drift", ROOT / "scripts/check-generated-drift.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)

    generated = tmp_path / "generated.txt"
    generated.write_bytes(b"uncommitted edit\n")
    snapshot = module.snapshot_worktree(("generated.txt", "added.txt"), tmp_path)
    # 재생성은 작업트리 수정본을 덮어쓰고, 이전에 없던 산출물을 만든다.
    generated.write_bytes(b"regenerated\n")
    added = tmp_path / "added.txt"
    added.write_bytes(b"new\n")
    assert module.regeneration_drift(snapshot, tmp_path) == ["generated.txt", "added.txt"]

    module.restore_worktree(snapshot, tmp_path)

    assert generated.read_bytes() == b"uncommitted edit\n"
    assert not added.exists()


def test_validate_all_runs_strategy_schema_and_python_suite_allowlist() -> None:
    script = (ROOT / "scripts/validate-all.sh").read_text(encoding="utf-8")
    assert "scripts/sync-strategy-schema.py" in script
    assert '"${ROOT}/scripts/sync-strategy-schema.py" --check' in script

    allowlist = script.split("script_python_tests=(\n", 1)[1].split("\n)", 1)[0].split()
    tz_matrix = script.split("tz_matrix_python_tests=(\n", 1)[1].split("\n)", 1)[0].split()
    assert sorted(allowlist + tz_matrix) == sorted(
        path.name for path in (ROOT / "scripts/tests").glob("test_*.py")
    )
    assert "test_official_calendar_c2.py" in allowlist
    for suite in (
        "tests/test_egress_bootstrap_no_docker.py",
        "tests/test_egress_policy_order.py",
        "tests/agent_ops/test_agent_ops.py",
        "scripts/m1-ledger-bench/test_m1_bench.py",
    ):
        assert suite in script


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

def test_backtester_scripts_pin_checkout_backtester_on_pythonpath() -> None:
    for script, marker in (
        ("scripts/verify-repository-contracts.sh", "${BACKTESTER_DIR}${PYTHONPATH"),
        ("scripts/tz-matrix-test.sh", "$ROOT/apps/open-trading-api/backtester${PYTHONPATH"),
        (
            "scripts/verify-bt-uncover-final.sh",
            "$task_root/apps/open-trading-api/backtester${PYTHONPATH",
        ),
    ):
        text = (ROOT / script).read_text(encoding="utf-8")
        assert "apps/open-trading-api/backtester" in text
        assert marker in text, script


def test_rust_test_runners_pass_shared_test_python() -> None:
    validate = (ROOT / "scripts/validate-all.sh").read_text(encoding="utf-8")
    matrix = (ROOT / "scripts/tz-matrix-test.sh").read_text(encoding="utf-8")
    assert 'R_TEST_PYTHON="${TEST_PYTHON}" cargo test' in validate
    assert validate.count('R_TEST_PYTHON="${TEST_PYTHON}" \\\n    bash "${ROOT}/scripts/tz-matrix-test.sh"') == 2
    assert 'R_TEST_PYTHON="${R_TEST_PYTHON:-${MTD_TEST_PYTHON:-$ROOT/.venv-tests/bin/python}}" cargo test' in matrix
