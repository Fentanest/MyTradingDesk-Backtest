#!/usr/bin/env python3
"""Reproduce M1-B allocator retention using an archived core, never the server.

Actual proof persistence and WAL projection run in separate, bounded children.
System live-byte accounting and malloc_trim distinguish live objects from free
arena pages. A synthetic malloc loop or operational ledger replay was rejected:
neither safely attributes retention to the real code path. Requires Linux/glibc,
unshare, a systemd user manager, and cached Cargo dependencies.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
SUPPORT = REPO / "scripts/m1-ledger-bench"
CRATE = Path("apps/open-trading-api/core-engine-rust")
TEST = "m1b_probe::retained_memory"


def bounded(command: list[str], *, build: bool = False) -> list[str]:
    return [
        "systemd-run", "--user", "--wait", "--pipe", "--service-type=exec",
        "-p", f"MemoryMax={4294967296 if build else 2147483648}",
        "-p", "MemorySwapMax=0", "-p", f"CPUQuota={400 if build else 200}%",
        "-p", f"TasksMax={128 if build else 64}",
        "-p", f"RuntimeMaxSec={3600 if build else 900}",
        "unshare", "-Unm", "--propagation", "unchanged", "--", *command,
    ]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--cases", nargs="+", choices=[
        "smoke", "proof-default", "projection-default", "projection-arena2",
    ])
    args = parser.parse_args()
    output = args.output.absolute()
    if output.parent != Path("/tmp") or not output.name.startswith("m1b-"):
        parser.error("output must be a new /tmp/m1b-* directory")
    revision = subprocess.check_output(
        ["git", "rev-parse", "--verify", f"{args.revision}^{{commit}}"], cwd=REPO, text=True,
    ).strip()
    output.mkdir()
    source = output / "source"
    source.mkdir()
    with (output / "source.tar").open("xb") as archive:
        subprocess.run([
            "git", "archive", revision, str(CRATE), "apps/open-trading-api/contracts",
            "apps/open-trading-api/tests/fixtures", "apps/open-trading-api/backtester/templates",
            "apps/open-trading-api/tr_registry.json", "contracts", "docker-compose.yml",
            "apps/open-trading-api/backtester/lean_backend/backtest_cost_defaults.json",
            "apps/open-trading-api/backtester/tests/fixtures",
            "apps/open-trading-api/api-gateway-go/handlers/testdata",
        ], cwd=REPO, stdout=archive, check=True)
    subprocess.run(["tar", "-xf", str(output / "source.tar"), "-C", str(source)], check=True)
    (output / "source.tar").unlink()
    main_rs = source / CRATE / "src/main.rs"
    main_rs.write_text(main_rs.read_text() + "\n#[cfg(test)]\nmod m1b_probe;\n")
    # m1b_probe.rs owns the counting allocator; the core must not declare one.
    owners = [p for p in (source / CRATE / "src").rglob("*.rs") if "#[global_allocator]" in p.read_text()]
    assert not owners, f"archive already declares a global allocator: {owners}"
    shutil.copyfile(SUPPORT / "m1b_probe.rs", source / CRATE / "src/m1b_probe.rs")

    sys.path.insert(0, str(SUPPORT))
    from fixtures import generate_series_scale

    metadata = {"revision": revision, "fixtures": []}
    for size in (4_000_000, 32_000_000):
        metadata["fixtures"].append(generate_series_scale(output / f"ledger-{size}.json", size, 20260907))
    (output / "metadata.json").write_text(json.dumps(metadata, indent=2))
    cargo = shutil.which("cargo")
    assert cargo, "Cargo is required"
    build = bounded([
        cargo, "test", "--offline", "--locked", "--jobs", "4", "--manifest-path",
        str(source / CRATE / "Cargo.toml"), "--target-dir", str(REPO / CRATE / "target"),
        TEST, "--no-run", "--message-format=json",
    ], build=True)
    (output / "build.command.json").write_text(json.dumps(build, indent=2))
    with (output / "build.jsonl").open("x") as out, (output / "build.log").open("x") as err:
        subprocess.run(build, stdout=out, stderr=err, check=True)
    artifacts = [json.loads(line) for line in (output / "build.jsonl").read_text().splitlines()]
    executable = next(x["executable"] for x in artifacts if x.get("reason") == "compiler-artifact"
                      and x.get("executable") and x.get("profile", {}).get("test"))
    shutil.copy2(executable, output / "probe")
    executable = str(output / "probe")
    listing = subprocess.check_output([executable, TEST, "--exact", "--list"], text=True)
    (output / "selected.log").write_text(listing)
    assert listing.count(": test\n") == 1, listing
    print(listing, flush=True)
    cases = [
        ("smoke", 4_000_000, 2, "projection", None),
        ("proof-default", 32_000_000, 16, "proof", None),
        ("projection-default", 32_000_000, 16, "projection", None),
        ("projection-arena2", 32_000_000, 16, "projection", "2"),
    ]
    for label, size, workers, mode, arenas in cases:
        if args.cases and label not in args.cases:
            continue
        env = ["/usr/bin/env", "-i", "PATH=/usr/bin:/bin", "TZ=UTC",
               f"M1B_FIXTURE={output}/ledger-{size}.json", f"M1B_ROOT={output}/run-{label}",
               f"M1B_MODE={mode}", f"M1B_WORKERS={workers}"]
        if arenas:
            env.append(f"MALLOC_ARENA_MAX={arenas}")
        command = bounded([*env, executable, TEST, "--exact", "--nocapture", "--test-threads=1"])
        (output / f"{label}.command.json").write_text(json.dumps(command, indent=2))
        print(f"Starting {label}", flush=True)
        with (output / f"{label}.log").open("x") as log:
            subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
        contents = (output / f"{label}.log").read_text()
        assert "1 passed; 0 failed; 0 ignored" in contents, contents
        for line in contents.splitlines():
            if any(key in line for key in ("workers_alive", "M1B trim", "M1B case=", "test result:")):
                print(line, flush=True)


if __name__ == "__main__":
    main()
