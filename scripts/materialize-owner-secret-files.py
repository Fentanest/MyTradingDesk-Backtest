#!/usr/bin/env python3
"""Migrate allowlisted .env credentials into owner-specific startup files.

The script never prints values. Writes use an owner-only temporary file plus
fsync/atomic replace, and symlink targets are rejected. Copying the whole .env
was rejected because each consumer would retain unrelated credentials.
"""

from __future__ import annotations

import argparse
import ast
import os
import re
import stat
from pathlib import Path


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
    values: dict[str, str] = {}
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, raw_value = line.split("=", 1)
        key = key.strip()
        value = raw_value.strip()
        if value.startswith(("\"", "'")):
            try:
                value = ast.literal_eval(value)
            except (SyntaxError, ValueError):
                raise SystemExit(f"invalid quoted value for {key}") from None
        else:
            value = re.split(r"\s+#", raw_value, maxsplit=1)[0].strip()
        if "$" in value:
            raise SystemExit(f"interpolation is not supported for {key}; use a literal value without '$'")
        values[key] = value
    return values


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
        if path.read_bytes() == value.encode("utf-8"):
            return False
    temporary = path.with_name(f".{path.name}.tmp-{os.getpid()}")
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    fd = os.open(temporary, flags, 0o600)
    try:
        try:
            remaining = memoryview(value.encode("utf-8"))
            while remaining:
                written = os.write(fd, remaining)
                if written <= 0:
                    raise OSError("credential write made no progress")
                remaining = remaining[written:]
            os.fsync(fd)
        finally:
            os.close(fd)
        os.replace(temporary, path)
        path.chmod(0o600)
        return True
    finally:
        temporary.unlink(missing_ok=True)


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
