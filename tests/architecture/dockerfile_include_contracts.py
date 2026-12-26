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

from ._helpers import (
    dockerfile_stage_copies,
    production_rust_includes,
    rust_test_region_start,
)


ROOT = Path(__file__).resolve().parents[2]
CONTEXT = ROOT / "apps/open-trading-api"
CRATE = CONTEXT / "core-engine-rust"
DOCKERFILE = CRATE / "Dockerfile"
BACKTESTER_DOCKERFILE = CONTEXT / "backtester" / "Dockerfile"
# Builder stage: WORKDIR /usr/src/app, crate sources under /usr/src/app/src.
BUILDER_CRATE = Path("/usr/src/app")


def _test_region_start(text: str) -> int:
    return rust_test_region_start(text)


def _production_includes() -> list[tuple[Path, str, Path]]:
    return production_rust_includes(CRATE)


def _stage_copies(dockerfile: Path, builder_stage: int = 0) -> set[tuple[str, str]]:
    return dockerfile_stage_copies(dockerfile, builder_stage)


def _builder_copies() -> set[tuple[str, str]]:
    return _stage_copies(DOCKERFILE)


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


def test_backtester_core_builder_stage_copies_every_production_include_outside_src() -> None:
    """Backtester's embedded core build shares the crate contract COPY surface."""
    includes = _production_includes()
    assert any(t.name == "domestic-session-contract.json" for _, _, t in includes), includes
    copies = _stage_copies(BACKTESTER_DOCKERFILE, 1)
    missing = []
    for source, literal, target in includes:
        context_rel = target.relative_to(CONTEXT).as_posix()
        container = (BUILDER_CRATE / source.parent.relative_to(CRATE) / literal)
        container = Path("/" + "/".join(p for p in container.as_posix().split("/") if p)).resolve()
        if (context_rel, container.as_posix()) not in copies:
            missing.append(f"{source.relative_to(ROOT)}: {literal} -> COPY {context_rel} {container}")
    assert not missing, "backtester Dockerfile core-builder stage lacks:\n" + "\n".join(missing)


def test_backtester_core_builder_stage_has_dummy_cargo_cache_layer() -> None:
    text = BACKTESTER_DOCKERFILE.read_text(encoding="utf-8")
    builder = text.split("FROM python:3.14-slim", 1)[0]
    assert 'echo "fn main() {}" > src/main.rs' in builder
    assert "for f in ws parser indicators state dsl candle strategy master kis_rest kis_ws kis_auth kis_config" in builder
    assert "cargo build --release --locked --bin core-engine-rust" in builder
    assert 'find src -name "*.rs" -exec touch {} +' in text


def test_contract_copy_lines_keep_exact_paths_and_sources_exist() -> None:
    """Canonical contract COPY convention: never merge or wildcard a 1:1 contract COPY.

    Every `COPY contracts/...` source must exist in the build context, and the
    temporary-order-policy line must stay an exact single-source/single-destination COPY.
    """
    runtime_dockerfiles = [
        path
        for path in (
            CONTEXT / "api-gateway-go" / "Dockerfile",
            CRATE / "Dockerfile",
            CONTEXT / "ls-coordinator" / "Dockerfile",
            CONTEXT / "ls-market-feed" / "Dockerfile",
            BACKTESTER_DOCKERFILE,
        )
        if path.exists()
    ]
    for dockerfile in runtime_dockerfiles:
        for line in dockerfile.read_text(encoding="utf-8").splitlines():
            words = line.split()
            if not words or words[0] != "COPY":
                continue
            args = [w for w in words[1:] if not w.startswith("--")]
            if len(args) < 2:
                continue
            for source in args[:-1]:
                if source.startswith("contracts/"):
                    assert (CONTEXT / source).exists(), f"{dockerfile.name}: missing {source}"
    policy_copy = "COPY contracts/temporary-order-policy.json /app/contracts/temporary-order-policy.json"
    if (CONTEXT / "contracts/temporary-order-policy.json").exists():
        for dockerfile in (CONTEXT / "api-gateway-go" / "Dockerfile", CRATE / "Dockerfile"):
            assert policy_copy in dockerfile.read_text(encoding="utf-8"), dockerfile.name
