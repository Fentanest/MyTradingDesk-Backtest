#!/usr/bin/env python3
"""Authenticated client for the central LS REST egress.

Callers submit a logical TR/body; they never choose an upstream URL or carry LS
OAuth credentials.  Coordinator retries reuse one request_id, so the server can
deduplicate a lost coordinator response without duplicating broker traffic.
"""

from __future__ import annotations

from pathlib import Path
import random
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.ls_coordinator_client import (  # noqa: E402
    Coordinator as _SharedCoordinator,
    LSCoordinatedHTTPError,
    _default_secret_path,
)


class Coordinator(_SharedCoordinator):
    EXECUTE_PATH = "/v2/execute"

    def _retry_delay(self, attempt: int) -> float:
        return min(0.2 * (2**attempt), 2.0) * random.uniform(0.8, 1.2)


__all__ = ["Coordinator", "LSCoordinatedHTTPError", "_default_secret_path"]
