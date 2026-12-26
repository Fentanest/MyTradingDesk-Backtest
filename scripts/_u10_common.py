"""Shared primitives for the two standalone U10/U30 operator scripts."""

from __future__ import annotations

from pathlib import Path
import re
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.utils import atomic_write_json  # noqa: E402


def recovered_reset_application(status, batch):
    """Only bound current receipts can classify a reset failure as history.

    Shared by the standalone sampler and operator runner. This never changes
    the server failure result.
    """
    coordinates = batch.get("coordinates")
    artifact = batch.get("artifact_sha256")
    inspection = status.get("inspection_result") or {}
    application = status.get("application_result") or {}
    return (isinstance(coordinates, list) and len(coordinates) > 0
            and all(isinstance(c, str) and c for c in coordinates)
            and len(set(coordinates)) == len(coordinates)
            and isinstance(batch.get("run_id"), str) and bool(batch["run_id"])
            and status.get("run_id") == batch["run_id"]
            and isinstance(artifact, str) and re.fullmatch(r"[a-f0-9]{64}", artifact) is not None
            and status.get("artifact_sha256") == artifact
            and all(type(status.get(k)) is int for k in ("coordinate_count", "settled_count", "unsettled_count"))
            and status["coordinate_count"] == status["settled_count"] == len(coordinates)
            and status["unsettled_count"] == 0 and status.get("failed_count", 0) == 0
            and status.get("unsettled") == [] and status.get("unsettled_omitted") is False
            and status.get("applying") is False
            and inspection.get("inspection") == "complete" and not inspection.get("error")
            and application.get("application") in ("failed", "interrupted"))


def save(path, value, *, allow_nan: bool = False, ensure_ascii: bool = True) -> None:
    atomic_write_json(
        Path(path),
        value,
        indent=2,
        ensure_ascii=ensure_ascii,
        allow_nan=allow_nan,
    )


class HTTP:
    """Shared gateway origin/config validation for sampler and operator HTTP."""

    error_cls: type[Exception] = RuntimeError
    origin_error = "invalid_gateway_origin"
    permission_error = "auth_config_permissions"

    def __init__(self, base, config):
        self.base = base.rstrip("/")
        self.config = config
        if not re.fullmatch(r"https?://[^/?#@]+", self.base):
            raise self.error_cls(self.origin_error)
        if config and Path(config).stat().st_mode & 0o077:
            raise self.error_cls(self.permission_error)


__all__ = ["HTTP", "recovered_reset_application", "save"]
