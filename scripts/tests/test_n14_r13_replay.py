from pathlib import Path
import unittest


SCRIPTS = Path(__file__).resolve().parents[1]


class CaptureReplayTests(unittest.TestCase):
    def test_capture_env_keys_are_retired(self):
        root = SCRIPTS.parent
        compose = (root / "docker-compose.yml").read_text()
        example = (root / ".env.example").read_text()
        for retired in (
            "MARKET_CANDLE_CAPTURE_ENABLED",
            "MARKET_CANDLE_CAPTURE_DIR",
            "MARKET_CANDLE_BATCH_POLICY_JSON",
        ):
            with self.subTest(retired=retired):
                self.assertNotIn(retired, compose)
                self.assertNotIn(retired, example)
