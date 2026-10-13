import re
from pathlib import Path
import unittest


SCRIPTS = Path(__file__).resolve().parents[1]


class CaptureReplayTests(unittest.TestCase):
    def test_capture_compose_env_contract_is_off_by_default(self):
        root = SCRIPTS.parent
        compose = (root / "docker-compose.yml").read_text()
        example = (root / ".env.example").read_text()
        gateway = re.search(r"(?ms)^  api-gateway:\n(.*?)(?=^  [\w-]+:|\Z)", compose.split("\nservices:\n", 1)[1])
        self.assertIsNotNone(gateway)
        self.assertIn("MARKET_CANDLE_CAPTURE_ENABLED: ${MARKET_CANDLE_CAPTURE_ENABLED:-false}", gateway.group(1))
        self.assertIn("MARKET_CANDLE_CAPTURE_DIR: /app/data/diagnostics/candle-request-capture", gateway.group(1))
        self.assertIn("MARKET_CANDLE_CAPTURE_ENABLED=false", example)
        self.assertNotIn("MARKET_CANDLE_BATCH_POLICY_JSON:", compose)
