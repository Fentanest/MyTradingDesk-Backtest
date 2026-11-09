"""U7: fixed candle inventory, rejecting WTS keys without exposing values."""
import importlib.util
from pathlib import Path
import pytest
ROOT = Path(__file__).resolve().parents[2]

@pytest.fixture(scope="module")
def verifier():
    spec = importlib.util.spec_from_file_location("verify_env_contracts", ROOT / "scripts/verify-env-contracts.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

def test_numbered_inventory_and_examples_only_never_reads_operator(verifier, monkeypatch):
    original = verifier.load_keys
    def read(path):
        assert path != verifier.ROOT_ENV
        return original(path)
    monkeypatch.setattr(verifier, "load_keys", read)
    verifier.check(examples_only=True)
    for broker in ("KIS", "LS"):
        for n in (1, 2, 3):
            for field in ("APP", "SEC"):
                assert f"{broker}_PROD_{field}_{n}" in verifier.EXPECTED_KEYS
    assert "FINNHUB_API_KEY" in verifier.EXPECTED_KEYS
    assert not any("KIWOOM" in key or "TOSS" in key or "ACCOUNT" in key or "ORDER" in key for key in verifier.EXPECTED_KEYS)

def test_retired_operator_key_fails_without_echoing_value(verifier, tmp_path, monkeypatch):
    operator = tmp_path / ".env"
    operator.write_text("KIWOOM_PROD_APP_KEY=synthetic-hidden-value\n")
    monkeypatch.setattr(verifier, "ROOT_ENV", operator)
    with pytest.raises(verifier.ContractError) as exc:
        verifier.check()
    assert "KIWOOM_PROD_APP_KEY" in str(exc.value)
    assert "synthetic-hidden-value" not in str(exc.value)


def test_optional_host_firewall_gate_allows_operator_choice(verifier, tmp_path, monkeypatch):
    operator = tmp_path / ".env"
    monkeypatch.setattr(verifier, "ROOT_ENV", operator)
    for value in ("false", "true"):
        operator.write_text(f"LS_EGRESS_FIREWALL_STATE_REQUIRED={value}\n")
        verifier.check()

def test_optional_calendar_key_materializes_only_to_gateway(verifier, tmp_path, monkeypatch, capsys):
    spec = importlib.util.spec_from_file_location("calendar_materializer", ROOT / "scripts/materialize-owner-secret-files.py")
    materializer = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(materializer)
    operator = tmp_path / ".env"
    operator.write_text("FINNHUB_API_KEY=synthetic-calendar-key\n")
    monkeypatch.setattr(verifier, "ROOT_ENV", operator)
    verifier.check()
    secrets = tmp_path / "secrets"
    monkeypatch.setattr("sys.argv", ["materializer", "--env-file", str(operator), "--secrets-root", str(secrets)])
    assert materializer.main() == 0
    output = capsys.readouterr().out
    assert "synthetic-calendar-key" not in output
    credential = secrets / "api-gateway/finnhub-api-key"
    assert credential.read_text() == "synthetic-calendar-key"
    assert credential.stat().st_mode & 0o777 == 0o600
    assert list((secrets / "ls-coordinator/credentials").iterdir()) == []


def test_cli_check_compatibility_without_operator_env():
    import subprocess
    import sys
    command = [sys.executable, str(ROOT / "scripts/verify-env-contracts.py")]
    result = subprocess.run(command + ["--check", "--examples-only"], capture_output=True, text=True)
    assert result.returncode == 0, result.stderr
    assert subprocess.run(command + ["--examples-only"], capture_output=True).returncode == 2


def test_backtester_inventory_and_live_source_references(verifier, monkeypatch):
    original = verifier.load_keys
    monkeypatch.setattr(verifier, "load_keys", lambda path: original(path)[:-1] if path == verifier.BACKTESTER_EXAMPLE else original(path))
    with pytest.raises(verifier.ContractError, match="backtester example key inventory"):
        verifier.check(examples_only=True)
    monkeypatch.setattr(verifier, "load_keys", original)
    monkeypatch.setattr(verifier, "scoped_reference_tokens", lambda root: {"MCP_PORT", "MCP_HOST", "KIS_API_TIMEOUT"})
    with pytest.raises(verifier.ContractError, match="unreferenced keys.*KIS_MCP_DATA_DIR"):
        verifier.check(examples_only=True)
