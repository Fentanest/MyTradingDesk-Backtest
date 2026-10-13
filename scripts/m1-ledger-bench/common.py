"""Shared safety and manifest helpers for the M1-A runner.

The rerun compares exactly f2e052f8, 7b211023, and 2c62fccb archive sources.
The current comparison revision is listed first because the canonical execution
priority requires its smoke and core lanes before historical expansion.  Using
the tool revision as a fourth production source was rejected; the actual
worktree HEAD identifies only the tool/report revision.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import tempfile
from datetime import datetime, timezone
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
TMP_ROOT = Path("/tmp")
OPERATION_ROOT = REPO_ROOT / "data" / "core-engine" / "candle-ingestion"
PROFILE = "m1-a-v2"
CURRENT_REVISION = "2c62fccb503930d9ccddbf12be1a43ca801df7a5"
REVISIONS = (
    CURRENT_REVISION,
    "f2e052f8967adeb0e541414bec1764cb6587b791",
    "7b21102318bf5dc9c9d84a6ef9ccd8dd99b07a2f",
)


class SafetyError(RuntimeError):
    pass


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def sha256_bytes(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while block := handle.read(64 * 1024):
            digest.update(block)
    return digest.hexdigest()


def _absolute_without_resolve(path: Path) -> Path:
    return path if path.is_absolute() else Path.cwd() / path


def _reject_symlink_components(path: Path) -> None:
    absolute = _absolute_without_resolve(path)
    cursor = Path(absolute.anchor)
    for part in absolute.parts[1:]:
        cursor /= part
        if cursor.is_symlink():
            raise SafetyError(f"symlink path component refused: {cursor}")
        if not cursor.exists():
            break


def run_root_for(path: Path) -> Path:
    absolute = _absolute_without_resolve(path)
    _reject_symlink_components(absolute)
    try:
        relative = absolute.relative_to(TMP_ROOT)
    except ValueError as error:
        raise SafetyError("M1 path must be below /tmp") from error
    if not relative.parts or not relative.parts[0].startswith("m1-measure."):
        raise SafetyError("M1 path must be below /tmp/m1-measure.<unique>")
    root = TMP_ROOT / relative.parts[0]
    if root == TMP_ROOT / "m1-measure." or not root.exists() or not root.is_dir():
        raise SafetyError("M1 run root must already exist")
    resolved_root = root.resolve(strict=True)
    if resolved_root != root:
        raise SafetyError("M1 run root may not resolve through a symlink")
    resolved = absolute.resolve(strict=False)
    if resolved == OPERATION_ROOT or OPERATION_ROOT in resolved.parents:
        raise SafetyError("operational candle-ingestion root refused")
    if resolved == REPO_ROOT or REPO_ROOT in resolved.parents:
        raise SafetyError("worktree paths are not experiment inputs or outputs")
    if resolved_root != resolved and resolved_root not in resolved.parents:
        raise SafetyError("path escapes M1 run root")
    return resolved_root


def require_output_new(path: Path) -> tuple[Path, Path]:
    root = run_root_for(path)
    absolute = _absolute_without_resolve(path)
    if absolute.exists() or absolute.is_symlink():
        raise SafetyError(f"existing output refused: {absolute}")
    if not absolute.parent.exists():
        absolute.parent.mkdir(parents=True, exist_ok=False)
    return root, absolute


def require_existing(path: Path, kind: str = "any") -> tuple[Path, Path]:
    root = run_root_for(path)
    absolute = _absolute_without_resolve(path)
    if not absolute.exists():
        raise SafetyError(f"missing input: {absolute}")
    if kind == "file" and not absolute.is_file():
        raise SafetyError(f"file input required: {absolute}")
    if kind == "dir" and not absolute.is_dir():
        raise SafetyError(f"directory input required: {absolute}")
    return root, absolute


def load_json(path: Path) -> object:
    with path.open("r", encoding="utf-8") as handle:
        return json.load(handle, object_pairs_hook=_reject_duplicate_pairs)


def _reject_duplicate_pairs(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise SafetyError(f"duplicate manifest key: {key}")
        result[key] = value
    return result


def write_json_new(path: Path, value: object) -> None:
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
    descriptor = os.open(path, flags, 0o640)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as handle:
            json.dump(value, handle, ensure_ascii=False, indent=2, sort_keys=True)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
    except BaseException:
        try:
            path.unlink()
        except FileNotFoundError:
            pass
        raise


def write_json_atomic(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    descriptor, temporary_name = tempfile.mkstemp(prefix=f".{path.name}.", suffix=".tmp", dir=path.parent)
    temporary = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as handle:
            json.dump(value, handle, ensure_ascii=False, indent=2, sort_keys=True)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
    finally:
        try:
            temporary.unlink()
        except FileNotFoundError:
            pass


def append_jsonl(path: Path, value: object) -> None:
    encoded = json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n"
    with path.open("a", encoding="utf-8") as handle:
        handle.write(encoded)


def find_environment(root: Path) -> dict[str, object]:
    path = root / "environment.json"
    if not path.is_file():
        raise SafetyError("preflight environment.json is required")
    value = load_json(path)
    if not isinstance(value, dict) or value.get("profile") != PROFILE:
        raise SafetyError("invalid preflight environment manifest")
    return value


def safe_env(extra: dict[str, str] | None = None) -> dict[str, str]:
    allowed = ("PATH", "CARGO_HOME", "RUSTUP_HOME", "RUSTC_WRAPPER")
    result = {key: os.environ[key] for key in allowed if key in os.environ}
    result["TZ"] = "UTC"
    result["CARGO_NET_OFFLINE"] = "true"
    result["CARGO_BUILD_JOBS"] = "1"
    # The isolated user namespace has no passwd entry/home.  Pin the already
    # installed offline toolchain paths without exporting or redefining HOME.
    cargo = shutil.which("cargo")
    if cargo:
        cargo_home = Path(cargo).resolve().parent.parent
        rustup_home = cargo_home.parent / ".rustup"
        if cargo_home.is_dir():
            result.setdefault("CARGO_HOME", str(cargo_home))
        if rustup_home.is_dir():
            result.setdefault("RUSTUP_HOME", str(rustup_home))
    if extra:
        result.update(extra)
    return result


def systemd_env() -> dict[str, str]:
    """Environment for the user-manager control client, never the benchmark."""
    result = safe_env()
    for key in ("XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"):
        if key in os.environ:
            result[key] = os.environ[key]
    return result
