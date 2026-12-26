"""Common standard-library utilities for standalone WTS/BT scripts.

This module is byte-identical in both repositories. It has no repository
specific paths or policy; callers supply their own data.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import sys
import tempfile
from typing import Any, Callable, Iterable

_GIT_REPOSITORY_ENV = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
)


class ContractError(RuntimeError):
    """A checked-in contract or generated artifact is missing or inconsistent."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ContractError(message)


def require_contains(text: str, needle: str, message: str | None = None) -> None:
    require(
        needle in text,
        message or f"missing required content: {needle!r}",
    )


def require_not_contains(text: str, needle: str, message: str | None = None) -> None:
    require(
        needle not in text,
        message or f"forbidden content present: {needle!r}",
    )


def git_env() -> dict[str, str]:
    """Repository-selecting variables override cwd, so git calls must not inherit them."""
    return {k: v for k, v in os.environ.items() if k not in _GIT_REPOSITORY_ENV}


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path | str, *, chunk_size: int = 64 * 1024) -> str:
    digest = hashlib.sha256()
    with Path(path).open("rb") as handle:
        while chunk := handle.read(chunk_size):
            digest.update(chunk)
    return digest.hexdigest()


def _fsync_directory(directory: Path) -> None:
    try:
        fd = os.open(directory, os.O_RDONLY | getattr(os, "O_DIRECTORY", 0))
    except OSError:
        return
    try:
        try:
            os.fsync(fd)
        except OSError:
            pass
    finally:
        os.close(fd)


def atomic_write_bytes(
    path: Path | str,
    data: bytes,
    *,
    mode: int | None = None,
    dir_mode: int | None = None,
    immutable: bool = False,
) -> None:
    """Write via a same-directory temp file, fsync, replace and fsync the dir.

    When ``immutable=True``, atomically link the temp file into place via
    ``os.link`` so an existing target is never overwritten. If the target
    already exists with identical bytes, return cleanly; if bytes differ,
    raise ``RuntimeError``.
    """
    target = Path(path)
    if dir_mode is not None:
        target.parent.mkdir(parents=True, exist_ok=True, mode=dir_mode)
    else:
        target.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary_name = tempfile.mkstemp(
        prefix=f".{target.name}.", suffix=".tmp", dir=target.parent
    )
    temporary = Path(temporary_name)
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        if mode is not None:
            os.chmod(temporary, mode)
        if immutable:
            try:
                os.link(temporary, target)
            except FileExistsError:
                if target.read_bytes() != data:
                    raise RuntimeError(f"immutable file conflict: {target}") from None
                return
            _fsync_directory(target.parent)
        else:
            os.replace(temporary, target)
            _fsync_directory(target.parent)
    finally:
        try:
            temporary.unlink()
        except FileNotFoundError:
            pass


def atomic_write_chunks(
    path: Path | str,
    chunks: Iterable[bytes],
    *,
    mode: int | None = None,
    dir_mode: int | None = None,
) -> None:
    target = Path(path)
    if dir_mode is not None:
        target.parent.mkdir(parents=True, exist_ok=True, mode=dir_mode)
    else:
        target.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary_name = tempfile.mkstemp(
        prefix=f".{target.name}.", suffix=".tmp", dir=target.parent
    )
    temporary = Path(temporary_name)
    try:
        with os.fdopen(fd, "wb") as handle:
            for chunk in chunks:
                handle.write(chunk)
            handle.flush()
            os.fsync(handle.fileno())
        if mode is not None:
            os.chmod(temporary, mode)
        os.replace(temporary, target)
        _fsync_directory(target.parent)
    finally:
        try:
            temporary.unlink()
        except FileNotFoundError:
            pass


def atomic_write_text(
    path: Path | str,
    text: str,
    *,
    encoding: str = "utf-8",
    mode: int | None = None,
    dir_mode: int | None = None,
) -> None:
    atomic_write_bytes(
        path, text.encode(encoding), mode=mode, dir_mode=dir_mode
    )


def atomic_write_json(
    path: Path | str,
    data: Any,
    *,
    indent: int | None = 2,
    sort_keys: bool = False,
    ensure_ascii: bool = False,
    newline: str | None = "\n",
    allow_nan: bool = True,
    separators: tuple[str, str] | None = None,
    mode: int | None = None,
    dir_mode: int | None = None,
) -> None:
    text = json.dumps(
        data,
        indent=indent,
        sort_keys=sort_keys,
        ensure_ascii=ensure_ascii,
        allow_nan=allow_nan,
        separators=separators,
    )
    if newline is not None:
        text += newline
    atomic_write_text(path, text, mode=mode, dir_mode=dir_mode)


def load_script_module(
    path: Path | str, name: str | None = None, *, register: bool = True
) -> Any:
    """Load a standalone script (including hyphenated names) by path."""
    source = Path(path).resolve()
    module_name = name or source.stem.replace("-", "_")
    spec = importlib.util.spec_from_file_location(module_name, source)
    if spec is None or spec.loader is None:
        raise ImportError(f"cannot load script module: {source}")
    module = importlib.util.module_from_spec(spec)
    if register:
        sys.modules[module_name] = module
    spec.loader.exec_module(module)
    return module


def write_atomic_lines(
    path: Path | str,
    lines: Iterable[str],
    *,
    preserve_mode: bool = True,
    encoding: str = "utf-8",
) -> None:
    target = Path(path)
    mode = None
    if preserve_mode:
        try:
            mode = target.stat().st_mode & 0o777
        except FileNotFoundError:
            mode = None
    body = "".join(lines).encode(encoding)
    atomic_write_bytes(target, body, mode=mode)


def ensure_local_import(script_file: str | Path) -> Path:
    """Make sibling `_common` imports work even under importlib dynamic loading."""
    scripts_dir = Path(script_file).resolve().parent
    text = str(scripts_dir)
    if text not in sys.path:
        sys.path.insert(0, text)
    return scripts_dir


__all__ = [
    "ContractError",
    "atomic_write_bytes",
    "atomic_write_chunks",
    "atomic_write_json",
    "atomic_write_text",
    "ensure_local_import",
    "git_env",
    "load_script_module",
    "require",
    "require_contains",
    "require_not_contains",
    "sha256_bytes",
    "sha256_file",
    "write_atomic_lines",
]
