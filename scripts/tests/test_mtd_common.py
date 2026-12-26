"""Unit tests for shared scripts/_mtd_common helpers (WTS/BT byte 0-diff)."""

from __future__ import annotations

import io
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
import urllib.error

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

from _mtd_common.ls_coordinator_client import Coordinator  # noqa: E402
from _mtd_common.utils import atomic_write_bytes  # noqa: E402


class _FakeWSSessionError(RuntimeError):
    def __init__(self, status: int | None, code: str, body: str = ""):
        super().__init__(f"ws_error status={status} code={code}")
        self.status = status
        self.code = code
        self.body = body

    @classmethod
    def from_http(cls, status: int, body: str) -> "_FakeWSSessionError":
        return cls(status, f"http_{status}", body)


class _WSCoordinator(Coordinator):
    ws_error_class = _FakeWSSessionError


class TestCoordinatorWSErrorDispatch(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        secret_file = Path(self._tmp.name) / "secret.key"
        secret_file.write_bytes(b"k" * 48)
        self._secret_file = secret_file

    def _make_coordinator(self) -> _WSCoordinator:
        with patch.dict(
            os.environ,
            {"LS_COORDINATOR_AUTH_SECRET_FILE": str(self._secret_file)},
            clear=False,
        ):
            return _WSCoordinator("test-caller", base_url="http://127.0.0.1:2996")

    def test_ws_http_error_calls_ws_error_class_from_http(self) -> None:
        coord = self._make_coordinator()
        for status, body in (
            (409, '{"error":"session_conflict"}'),
            (400, '{"error":"bad_request"}'),
            (503, '{"error":"coordinator_unavailable"}'),
        ):
            with self.subTest(status=status):
                http_err = urllib.error.HTTPError(
                    url="http://127.0.0.1:2996/v2/ws-sessions",
                    code=status,
                    msg="err",
                    hdrs=None,
                    fp=io.BytesIO(body.encode("utf-8")),
                )
                with patch("urllib.request.urlopen", side_effect=http_err):
                    with self.assertRaises(_FakeWSSessionError) as ctx:
                        coord._post_json(
                            "/v2/ws-sessions",
                            {"ws_session_schema_version": 1},
                            timeout=5.0,
                            retry=False,
                        )
                self.assertEqual(ctx.exception.status, status)
                self.assertEqual(ctx.exception.code, f"http_{status}")
                self.assertEqual(ctx.exception.body, body)


class TestAtomicWriteBytes(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)

    def test_mode_sets_explicit_permissions(self) -> None:
        target = self.root / "payload.bin"
        atomic_write_bytes(target, b"hello", mode=0o644)
        self.assertEqual(target.read_bytes(), b"hello")
        self.assertEqual(target.stat().st_mode & 0o777, 0o644)

    def test_immutable_creates_via_os_link_idempotent_and_rejects_conflict(self) -> None:
        target = self.root / "immutable.json"
        real_link = os.link
        link_calls: list[tuple[Path, Path]] = []

        def spy_link(src, dst):
            link_calls.append((Path(src), Path(dst)))
            return real_link(src, dst)

        with patch("os.link", side_effect=spy_link), patch(
            "os.replace", side_effect=AssertionError("os.replace must not run for immutable")
        ):
            atomic_write_bytes(target, b"first-bytes", immutable=True)
            self.assertEqual(len(link_calls), 1)
            self.assertEqual(target.read_bytes(), b"first-bytes")

            # Identical bytes succeed idempotently.
            atomic_write_bytes(target, b"first-bytes", immutable=True)
            self.assertEqual(target.read_bytes(), b"first-bytes")

            # Differing bytes raise RuntimeError and keep existing target intact.
            with self.assertRaisesRegex(RuntimeError, "immutable file conflict"):
                atomic_write_bytes(target, b"different-bytes", immutable=True)
            self.assertEqual(target.read_bytes(), b"first-bytes")

        self.assertEqual([p.name for p in self.root.iterdir()], ["immutable.json"])

    def test_immutable_simulated_race_file_exists_error(self) -> None:
        # Race with identical concurrent content -> returns cleanly.
        same_target = self.root / "race-same.json"

        def race_same(src, dst):
            Path(dst).write_bytes(b"same-data")
            raise FileExistsError(dst)

        with patch("os.link", side_effect=race_same):
            atomic_write_bytes(same_target, b"same-data", immutable=True)
        self.assertEqual(same_target.read_bytes(), b"same-data")

        # Race with conflicting concurrent content -> raises RuntimeError, target immutable.
        conflict_target = self.root / "race-conflict.json"

        def race_conflict(src, dst):
            Path(dst).write_bytes(b"winner-data")
            raise FileExistsError(dst)

        with patch("os.link", side_effect=race_conflict):
            with self.assertRaisesRegex(RuntimeError, "immutable file conflict"):
                atomic_write_bytes(conflict_target, b"loser-data", immutable=True)
        self.assertEqual(conflict_target.read_bytes(), b"winner-data")
        self.assertEqual(
            sorted(p.name for p in self.root.iterdir()),
            ["race-conflict.json", "race-same.json"],
        )


if __name__ == "__main__":
    unittest.main()
