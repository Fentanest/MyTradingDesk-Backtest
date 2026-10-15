import copy
import hashlib
import json
from pathlib import Path
import re
import subprocess
import unittest


ROOT = Path(__file__).resolve().parents[1]
EXPECTED = "f063adf857bbe57c56291ba9db1e759f85b12013a72d44af5b215c3c5ba5a438"


class EgressPolicyOrderTests(unittest.TestCase):
    def test_declaration_order_compatibility_preserves_rule_sensitivity(self):
        script = (ROOT / "scripts/enforce-ls-egress-firewall.sh").read_text()
        self.assertEqual(
            re.search(r'EXPECTED_POLICY_FINGERPRINT="([0-9a-f]{64})"', script).group(1),
            EXPECTED,
        )
        # Execute the production function only; nft_run supplies synthetic JSON.
        body = script.split("normalized_static_policy() {\n", 1)[1].split("\n}\n", 1)[0]
        command = (
            "set -euo pipefail\nnft_run() { cat; }\n"
            + "normalized_static_policy() {\n" + body + "\n}\nnormalized_static_policy\n"
        )

        def fingerprint(declarations):
            result = subprocess.run(
                ["/bin/bash", "-c", command],
                input=json.dumps({"nftables": declarations}),
                env={"PATH": "/usr/bin:/bin", "TABLE_NAME": "mtd_backtest_ls_egress"},
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            return hashlib.sha256(result.stdout.encode()).hexdigest()

        fixture = (ROOT / "tests/fixtures/ls-egress-backtest-policy.json").read_bytes()
        declarations = json.loads(fixture)
        self.assertEqual(hashlib.sha256(fixture).hexdigest(), EXPECTED)
        self.assertEqual(fingerprint(declarations), EXPECTED)
        new_order = [
            item for kind in ("table", "chain", "set", "rule")
            for item in declarations if kind in item
        ]
        self.assertEqual(fingerprint(new_order), EXPECTED)

        reordered = copy.deepcopy(new_order)
        rule_indices = [i for i, item in enumerate(reordered) if "rule" in item]
        first, second = rule_indices[:2]
        reordered[first], reordered[second] = reordered[second], reordered[first]
        self.assertNotEqual(fingerprint(reordered), EXPECTED)

        changed = copy.deepcopy(new_order)
        changed[rule_indices[-1]]["rule"]["expr"][-1] = {"accept": None}
        self.assertNotEqual(fingerprint(changed), EXPECTED)


if __name__ == "__main__":
    unittest.main()
