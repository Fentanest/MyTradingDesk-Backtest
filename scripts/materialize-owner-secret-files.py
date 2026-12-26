#!/usr/bin/env python3
"""Migrate allowlisted .env credentials into owner-specific startup files.

The script never prints values. Writes use an owner-only temporary file plus
fsync/atomic replace, and symlink targets are rejected. Copying the whole .env
was rejected because each consumer would retain unrelated credentials.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

try:
    from _mtd_common.secret_materializer import (  # noqa: E402
        atomic_write_secret,
        parse_env as _parse_env,
        secret_files_fingerprint,
    )
except ModuleNotFoundError:  # standalone copy (deploy fixture)
    import ast
    import hashlib
    import json
    import re
    import shlex
    import stat

    def _fallback_parse_env(path):
        values = {}
        interpolated = set()
        for raw_line in path.read_text(encoding="utf-8").splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, raw_value = line.split("=", 1)
            key = key.strip()
            value = raw_value.strip()
            quote = value[:1] if value[:1] in "\"'" else ""
            if quote:
                end = -1
                index = 1
                while index < len(value):
                    if quote == '"' and value[index] == "\\":
                        index += 2
                        continue
                    if value[index] == quote:
                        end = index
                        break
                    index += 1
                trailing = value[end + 1 :].strip() if end != -1 else ""
                if end == -1 or (trailing and not trailing.startswith("#")):
                    raise SystemExit(f"invalid quoted value for {key}")
                if quote == "'":
                    value = value[1:end]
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

    _parse_env = _fallback_parse_env

    def atomic_write_secret(path: Path, value: str) -> bool:
        try:
            existing = path.lstat()
        except FileNotFoundError:
            existing = None
        if existing is not None:
            if stat.S_ISLNK(existing.st_mode) or not stat.S_ISREG(existing.st_mode):
                raise SystemExit(f"refusing non-regular credential target: {path}")
            if stat.S_IMODE(existing.st_mode) != 0o600:
                raise SystemExit(f"existing credential file mode must be 0600: {path}")
            try:
                fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
                try:
                    current = b""
                    while chunk := os.read(fd, 65_536):
                        current += chunk
                finally:
                    os.close(fd)
            except PermissionError:
                raise SystemExit(
                    f"cannot read credential file: {path}; fix ownership: "
                    f'sudo chown -- "$(id -u):$(id -g)" {shlex.quote(str(path))}'
                ) from None
            if current == value.encode("utf-8"):
                return False
        temporary = path.with_name(f".{path.name}.tmp-{os.getpid()}")
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
        fd = os.open(temporary, flags, 0o600)
        try:
            try:
                pending = memoryview(value.encode("utf-8"))
                while pending:
                    written = os.write(fd, pending)
                    if written <= 0:
                        raise OSError(f"credential write made no progress: {path.name}")
                    pending = pending[written:]
                os.fsync(fd)
            finally:
                os.close(fd)
            os.replace(temporary, path)
        except BaseException:
            temporary.unlink(missing_ok=True)
            raise
        path.chmod(0o600)
        return True

    def secret_files_fingerprint(directory: Path) -> str:
        try:
            paths = sorted(directory.iterdir())
        except FileNotFoundError:
            return "missing"
        metadata = []
        for path in paths:
            info = path.lstat()
            if stat.S_ISREG(info.st_mode):
                metadata.append((path.name, info.st_mtime_ns, info.st_size))
        return hashlib.sha256(json.dumps(metadata).encode("utf-8")).hexdigest()


# U7: collection-only keys; §10 retains optional Finnhub calendar evidence.
# No account/order, Toss or Kiwoom credentials.
# KIS_PROD_APP/SEC_1~3 -> kis-prod-app/sec-1~3; #2 and #3 use the same rule.
SERVICE_MAPPINGS = {
    "api-gateway": {
        **{f"KIS_PROD_{field}_{n}": f"kis-prod-{field.lower()}-{n}"
           for n in (1, 2, 3) for field in ("APP", "SEC")},
        "FINNHUB_API_KEY": "finnhub-api-key",
    },
    "ls-coordinator": {
        f"LS_PROD_{field}_{n}": f"ls-prod-{field.lower()}-{n}"
        for n in (1, 2, 3) for field in ("APP", "SEC")
    },
}
SERVICE_DIRECTORIES = {
    "api-gateway": Path("api-gateway"),
    "ls-coordinator": Path("ls-coordinator/credentials"),
}


def parse_env(path: Path) -> dict[str, str]:
    values, interpolated = _parse_env(path)
    for key in sorted(interpolated):
        raise SystemExit(
            f"interpolation is not supported for {key}; use a literal value without '$'"
        )
    return values


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--env-file", type=Path, default=Path(".env"))
    parser.add_argument("--secrets-root", type=Path, default=Path("data/secrets"))
    args = parser.parse_args()
    values = parse_env(args.env_file)
    counts: dict[str, int] = {}
    for service, mapping in SERVICE_MAPPINGS.items():
        root = args.secrets_root / SERVICE_DIRECTORIES[service]
        root.mkdir(parents=True, exist_ok=True, mode=0o700)
        root.chmod(0o700)
        written = 0
        for env_name, filename in mapping.items():
            value = values.get(env_name, "")
            if not value:
                continue
            written += int(atomic_write_secret(root / filename, value))
        counts[service] = written
    summary = ", ".join(
        f"{service}={count}" for service, count in sorted(counts.items())
    )
    print(f"materialized credential files (values suppressed): {summary}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
