"""Shared owner-secret materializer core (WTS/BT byte 0-diff).

Never log secret values. Fingerprints hash metadata (name, mtime_ns, size)
only and never read credential file contents.
"""

from __future__ import annotations

import ast
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import stat
from typing import Any


def closing_quote(value: str, quote: str) -> int:
    """Index of the quote closing value[0]; a backslash escapes inside double quotes."""
    index = 1
    while index < len(value):
        if quote == '"' and value[index] == "\\":
            index += 2
            continue
        if value[index] == quote:
            return index
        index += 1
    return -1


def parse_env(path: Path) -> tuple[dict[str, str], set[str]]:
    """Read .env like Compose for the cases keys use; never expand ${VAR}.

    Unquoted values drop an inline comment that starts at whitespace + '#'.
    Keys whose unquoted or double-quoted value contains '$' are returned in the
    second set: Compose would interpolate them, so callers decide whether to
    refuse them. Single quotes stay literal.
    """
    values: dict[str, str] = {}
    interpolated: set[str] = set()
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, raw_value = line.split("=", 1)
        key = key.strip()
        value = raw_value.strip()
        quote = value[:1] if value[:1] in "\"'" else ""
        if quote:
            end = closing_quote(value, quote)
            trailing = value[end + 1 :].strip() if end != -1 else ""
            if end == -1 or (trailing and not trailing.startswith("#")):
                raise SystemExit(f"invalid quoted value for {key}")
            if quote == "'":
                value = value[1:end]  # single quotes are literal in Compose env files
            else:
                try:
                    value = ast.literal_eval(value[: end + 1])
                except (SyntaxError, ValueError):
                    raise SystemExit(f"invalid quoted value for {key}") from None
        else:
            value = re.split(r"\s#", raw_value, maxsplit=1)[0].strip()
        if quote != "'" and "$" in value:
            interpolated.add(key)
        values[key] = value
    return values, interpolated


def atomic_write_secret(
    path: Path | str,
    value: str,
    *,
    owner: tuple[int, int] | None = None,
    exclusive: bool = False,
) -> bool:
    """Atomically write an owner-only (0600) secret file without printing values."""
    target = Path(path)
    try:
        existing = target.lstat()
    except FileNotFoundError:
        existing = None
    if existing is not None:
        if stat.S_ISLNK(existing.st_mode) or not stat.S_ISREG(existing.st_mode):
            raise SystemExit(f"refusing non-regular credential target: {target}")
        if stat.S_IMODE(existing.st_mode) != 0o600:
            raise SystemExit(f"existing credential file mode must be 0600: {target}")
        try:
            fd = os.open(target, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
            try:
                current = b""
                while chunk := os.read(fd, 65_536):
                    current += chunk
            finally:
                os.close(fd)
        except PermissionError:
            raise SystemExit(
                f"cannot read credential file: {target}; fix ownership: "
                f'sudo chown -- "$(id -u):$(id -g)" {shlex.quote(str(target))}'
            ) from None
        if current == value.encode("utf-8"):
            return False
    temporary = target.with_name(f".{target.name}.tmp-{os.getpid()}")
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    fd = os.open(temporary, flags, 0o600)
    try:
        try:
            pending = memoryview(value.encode("utf-8"))
            while pending:
                written = os.write(fd, pending)
                if written <= 0:
                    raise OSError(
                        f"credential write made no progress: {target.name}"
                    )
                pending = pending[written:]
            if owner is not None:
                current = os.fstat(fd)
                if (current.st_uid, current.st_gid) != owner:
                    os.fchown(fd, owner[0], owner[1])
            os.fsync(fd)
        finally:
            os.close(fd)
        if exclusive:
            # Exclusive publication also refuses a file created by another tool.
            os.link(temporary, target)
            temporary.unlink(missing_ok=True)
        else:
            os.replace(temporary, target)
    except BaseException:
        # A leftover temp name would make allowlist-only consumers refuse to start.
        temporary.unlink(missing_ok=True)
        raise
    target.chmod(0o600)
    return True


def secret_files_fingerprint(directory: Path | str) -> str:
    """Hash regular-file names, mtime_ns and sizes only; never read values."""
    target = Path(directory)
    try:
        paths = sorted(target.iterdir())
    except FileNotFoundError:
        return "missing"
    metadata = []
    for path in paths:
        info = path.lstat()
        if stat.S_ISREG(info.st_mode):
            metadata.append((path.name, info.st_mtime_ns, info.st_size))
    # Only names/timestamps/sizes enter this hash, never file contents.
    return hashlib.sha256(json.dumps(metadata).encode("utf-8")).hexdigest()


# WTS compose labels call the shorter name; behavior is intentionally identical.
secret_fingerprint = secret_files_fingerprint


def fingerprint_variable(service: str) -> str:
    return service.upper().replace("-", "_") + "_OWNER_SECRET_FINGERPRINT"
