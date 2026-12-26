#!/usr/bin/env python3
"""N15 B1 actual route/decoder selection, no full suite or operational inputs.
Fixed test names/counts reject zero selection and a missing fixture's real FAIL.
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
BASE = ROOT / "apps/open-trading-api"
RUST = BASE / "core-engine-rust"
GO = BASE / "api-gateway-go"
TS = BASE / "strategy_builder/frontend"
TS_FILE = "src/lib/api/session-authority.test.ts"
HAS_TS = (TS / TS_FILE).is_file()
# WTS carries the reduced seven-test surface plus the TypeScript suite; BT
# retains the nine-test Rust surface. Capability detection keeps one script.
RUST_NAMES = (
    ["n15_b1_actual_override_complete_replacement", "n15_b1_actual_route_exchange_without_symbol",
     "n15_b1_boundaries_and_midnight_generation", "n15_b1_calendar_states_and_failure_nulls",
     "n15_b1_dst_and_future_unknown", "n15_b1_hash_revision_and_final_snapshot_fence",
     "n15_b1_shared_wire_and_conflicting_holiday_evidence"]
    if HAS_TS else
    ["n15_b1_actual_override_complete_replacement", "n15_b1_actual_route_exchange_without_symbol",
     "n15_b1_boundaries_and_midnight_generation", "n15_b1_calendar_states_and_failure_nulls",
     "n15_b1_closed_snapshot_fields_and_generation_at_clock_edges", "n15_b1_dst_and_future_unknown",
     "n15_b1_hash_revision_and_final_snapshot_fence", "n15_b1_open_snapshot_keeps_session_transitions",
     "n15_b1_shared_wire_and_conflicting_holiday_evidence"]
)
GO_NAMES = ["TestN15SessionAuthorityWireAndNullable", "TestN15SessionAuthorityActualRoutePassFailureAndNoCache",
            "TestN15SessionAuthorityTransitClockAndFailure"]


def check(kind, text, code):
    assert code == 0, f"{kind} actual exit={code}"
    if kind == "rust":
        names = re.findall(r"^test us_session_authority::tests::(\S+) \.\.\. ok$", text, re.MULTILINE)
        expected = set(RUST_NAMES)
        assert set(names) == expected and len(names) == len(expected)
        assert f"{len(expected)} passed; 0 failed; 0 ignored" in text
    elif kind == "go":
        names = re.findall(r"^--- PASS: (\S+) ", text, re.MULTILINE)
        assert set(names) == set(GO_NAMES) and len(names) == 3
        assert "--- SKIP:" not in text and "--- FAIL:" not in text
    else:
        assert "# pass 5" in text and "# fail 0" in text and "# skipped 0" in text


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    env = {**os.environ, "CARGO_BUILD_JOBS": "2", "CARGO_NET_OFFLINE": "true", "GOPROXY": "off", "GOSUMDB": "off"}
    env.setdefault("CARGO_TARGET_DIR", str(Path(tempfile.gettempdir()) / "n15-b1-cargo-target"))
    output = Path(tempfile.mkdtemp(prefix="n15-b1-", dir=os.environ.get("N15_B1_RUN_DIR")))
    records = []

    def run(name, argv, cwd):
        result = subprocess.run(argv, cwd=cwd, env=env, capture_output=True, text=True, check=False)
        text = result.stdout + result.stderr
        log = output / (name + ".log")
        log.write_text(text)
        records.append({"name": name, "argv": argv, "cwd": str(cwd), "exit": result.returncode,
                        "log": str(log), "sha256": hashlib.sha256(log.read_bytes()).hexdigest()})
        return text, result.returncode

    if args.self_test:
        binary = output / "gateway-tests"
        _, code = run("build-go", ["go", "test", "-c", "-o", str(binary), "./handlers"], GO)
        assert code == 0
        for name, pattern, cwd in [("zero", "^NOT_AN_N15_TEST$", GO),
                                   ("real-failure", "^TestN15SessionAuthorityWireAndNullable$", output)]:
            text, code = run(name, [str(binary), "-test.v", "-test.run", pattern], cwd)
            assert (code == 0) if name == "zero" else (code != 0)
            try:
                check("go", text, code)
            except AssertionError:
                pass
            else:
                raise AssertionError("accepted zero/failing actual selection")
        print("N15 B1 actual zero/failure selections rejected=2")
    else:
        listed, code = run("rust-list", ["cargo", "test", "--offline", "--locked", "n15_b1_", "--", "--list"], RUST)
        assert code == 0
        names = re.findall(r"^us_session_authority::tests::(\S+): test$", listed, re.MULTILINE)
        expected = set(RUST_NAMES)
        assert set(names) == expected and len(names) == len(expected)
        listed, code = run("go-list", ["go", "test", "./handlers", "-list", "^TestN15SessionAuthority"], GO)
        assert code == 0 and {s for s in listed.splitlines() if s.startswith("TestN15SessionAuthority")} == set(GO_NAMES)
        if args.list:
            data = {"rust": names, "go": GO_NAMES}
            if HAS_TS:
                data.update(ts_file=TS_FILE, ts_count=5)
            print(json.dumps(data))
        else:
            cases = [
                ("rust", ["cargo", "test", "--offline", "--locked", "n15_b1_", "--", "--nocapture"], RUST),
                ("go", ["go", "test", "-race", "./handlers", "-run", "^TestN15SessionAuthority", "-count=1", "-v"], GO),
            ]
            if HAS_TS:
                cases.append(("ts", ["node", "--import", "tsx", "--test", TS_FILE], TS))
            for kind, argv, cwd in cases:
                text, code = run(kind, argv, cwd)
                check(kind, text, code)
                print(kind, "PASS", flush=True)
    (output / "result.json").write_text(json.dumps({"TZ": env.get("TZ"), "records": records, "passed": True}, indent=2) + "\n")
    print("evidence=" + str(output))


if __name__ == "__main__":
    main()
