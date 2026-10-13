"""Core image build inputs contract.

`validate-all --full` compiles core-engine on the host, where every repository
file is visible. The Docker builder only sees what its Dockerfile copies. On
2026-09-23 a production `include_str!` of `contracts/domestic-session-contract.json`
(32864e35) passed the full gate and then broke the image build. This contract
closes that gap statically instead of adding a slow image build to the gate.
"""

from __future__ import annotations

import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CONTEXT = ROOT / "apps/open-trading-api"
CRATE = CONTEXT / "core-engine-rust"
DOCKERFILE = CRATE / "Dockerfile"
# Builder stage: WORKDIR /usr/src/app, crate sources under /usr/src/app/src.
BUILDER_CRATE = Path("/usr/src/app")

INCLUDE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"\s*\)', re.S)


def _test_region_start(text: str) -> int:
    """Offset of the first `#[cfg(test)]` module; later code is test-only."""
    match = re.search(r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+", text)
    return match.start() if match else len(text)


def _production_includes() -> list[tuple[Path, str, Path]]:
    found = []
    for source in sorted((CRATE / "src").rglob("*.rs")):
        name = source.name
        if name == "tests.rs" or name.endswith("_tests.rs") or "tests" in source.parts[-2:-1]:
            continue
        text = source.read_text(encoding="utf-8")
        limit = _test_region_start(text)
        for match in INCLUDE.finditer(text):
            if match.start() >= limit:
                continue
            target = (source.parent / match.group(1)).resolve()
            try:
                target.relative_to(CRATE / "src")
                continue  # copied with `COPY core-engine-rust/src ./src`
            except ValueError:
                found.append((source, match.group(1), target))
    return found


def _builder_copies() -> set[tuple[str, str]]:
    lines = DOCKERFILE.read_text(encoding="utf-8").splitlines()
    stages = [i for i, line in enumerate(lines) if line.startswith("FROM ")]
    runtime = stages[1]  # builder is the first stage, runtime the second
    copies = set()
    for line in lines[:runtime]:
        parts = line.split()
        if len(parts) >= 3 and parts[0] == "COPY" and not parts[1].startswith("--"):
            copies.add((parts[1], parts[-1]))
    return copies


def test_production_includes_outside_src_are_copied_into_builder() -> None:
    includes = _production_includes()
    # Zero-selection guard: the session contract include is known production code.
    assert any(t.name == "domestic-session-contract.json" for _, _, t in includes), includes
    copies = _builder_copies()
    missing = []
    for source, literal, target in includes:
        context_rel = target.relative_to(CONTEXT).as_posix()
        container = (BUILDER_CRATE / source.parent.relative_to(CRATE) / literal)
        container = Path("/" + "/".join(p for p in container.as_posix().split("/") if p)).resolve()
        if (context_rel, container.as_posix()) not in copies:
            missing.append(f"{source.relative_to(ROOT)}: {literal} -> COPY {context_rel} {container}")
    assert not missing, "core Dockerfile builder stage lacks:\n" + "\n".join(missing)


def test_contract_detects_the_2026_09_23_missing_copy() -> None:
    """Reverting the Dockerfile fix must fail this contract (negative control)."""
    copies = _builder_copies()
    fixed = ("contracts/domestic-session-contract.json", "/usr/src/contracts/domestic-session-contract.json")
    assert fixed in copies
    copies.discard(fixed)
    assert fixed not in copies
