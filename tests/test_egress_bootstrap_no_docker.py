from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class EgressBootstrapTests(unittest.TestCase):
    def test_initial_state_resolution_does_not_call_docker(self):
        template = (ROOT / "ops/systemd/mytradingdesk-backtest-ls-egress-bootstrap.service").read_text()
        self.assertNotIn("/home/", template)
        # scripts/install-systemd-units.sh 가 설치 시점 checkout 경로로 채운다.
        install_root = "/srv/mytradingdesk/mytradingdesk-backtest"
        service = template.replace("@PROJECT_ROOT@", install_root)
        state_file = (
            f"{install_root}/data/operations/"
            "repair-ledger/mtd-backtest-ls-egress-firewall.state.json"
        )
        service_lines = service.split("[Service]\n", 1)[1].split("[Install]", 1)[0].splitlines()
        environment = f"Environment=LS_EGRESS_FIREWALL_STATE_FILE={state_file}"
        self.assertIn(environment, service_lines)
        state_key, state_value = service_lines[service_lines.index(environment)].removeprefix(
            "Environment="
        ).split("=", 1)
        self.assertIn(
            f"ExecStart={install_root}/"
            "scripts/enforce-ls-egress-firewall.sh --bootstrap",
            service_lines,
        )
        self.assertIn("Before=docker.service", service.splitlines())

        script = (ROOT / "scripts/enforce-ls-egress-firewall.sh").read_text()
        # Execute the real initialization, stopping before any firewall operation.
        initial_assignment = 'STATE_FILE="$(resolve_state_file)" || exit $?\n'
        prefix, separator, _ = script.partition(initial_assignment)
        self.assertTrue(separator, "initial state resolution must remain under test")
        with tempfile.TemporaryDirectory() as directory:
            calls = Path(directory) / "forbidden-calls"
            result = subprocess.run(
                ["/bin/bash", "-s", "--", "--bootstrap"],
                input=(
                    'docker() { printf "docker\\n" >> "$MOCK_CALLS"; return 99; }\n'
                    'nft() { printf "nft\\n" >> "$MOCK_CALLS"; return 99; }\n'
                    + prefix + separator
                    + 'printf "%s\\n%s\\n" "$MODE" "$STATE_FILE"\n'
                ),
                env={
                    "PATH": directory,
                    "LS_EGRESS_PROJECT_ROOT": directory,
                    "MOCK_CALLS": str(calls),
                    state_key: state_value,
                },
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, f"--bootstrap\n{state_file}\n")
            self.assertFalse(calls.exists(), "initial resolution called Docker or nft")


if __name__ == "__main__":
    unittest.main()
