"""MK-4 credential ownership and cross-language reservation wiring (no real env)."""
from __future__ import annotations

import importlib.util
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]

def test_materializer_reports_only_changed_services_and_preserves_empty_keys(tmp_path, monkeypatch, capsys):
    spec = importlib.util.spec_from_file_location("deploy_materializer", ROOT / "scripts/materialize-owner-secret-files.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    operator = tmp_path / ".env"
    secrets = tmp_path / "secrets"
    monkeypatch.setattr("sys.argv", ["materializer", "--env-file", str(operator),
                                   "--secrets-root", str(secrets), "--changed-services"])
    operator.write_text("KIS_PROD_APP_1=synthetic-kis-old\nLS_PROD_SEC_3=synthetic-ls\n")
    assert module.main() == 0
    assert capsys.readouterr().out == "api-gateway\nls-coordinator\n"
    gateway = secrets / "api-gateway/kis-prod-app-1"
    coordinator = secrets / "ls-coordinator/credentials/ls-prod-sec-3"
    original_stats = [(path.stat().st_ino, path.stat().st_mtime_ns)
                      for path in (gateway, coordinator)]

    assert module.main() == 0
    assert capsys.readouterr().out == ""
    assert [(path.stat().st_ino, path.stat().st_mtime_ns)
            for path in (gateway, coordinator)] == original_stats

    operator.write_text('KIS_PROD_APP_1=synthetic-kis-new\nLS_PROD_SEC_3=""\n')
    assert module.main() == 0
    assert capsys.readouterr().out == "api-gateway\n"
    assert gateway.read_text() == "synthetic-kis-new"
    assert gateway.stat().st_ino != original_stats[0][0]
    assert gateway.stat().st_mode & 0o777 == 0o600
    assert coordinator.read_text() == "synthetic-ls"
    assert (coordinator.stat().st_ino, coordinator.stat().st_mtime_ns) == original_stats[1]

    operator.write_text("KIS_PROD_APP_1=\n")
    assert module.main() == 0
    assert capsys.readouterr().out == ""
    assert gateway.read_text() == "synthetic-kis-new"
    assert coordinator.read_text() == "synthetic-ls"

def test_mk4_owner_materializer_and_shared_mounts(tmp_path, monkeypatch, capsys):
    spec = importlib.util.spec_from_file_location("mk4_materializer", ROOT / "scripts/materialize-owner-secret-files.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    mapping = module.SERVICE_MAPPINGS["api-gateway"]
    # Exercise the startup producer, using only a synthetic operator file.
    operator = tmp_path / ".env"
    operator.write_text("".join(
        f"KIS_PROD_{field}_{n}=synthetic-mk4-{field}-{n}\n"
        for n in (1, 2, 3) for field in ("APP", "SEC")
    ))
    secrets = tmp_path / "secrets"
    monkeypatch.setattr("sys.argv", ["materializer", "--env-file", str(operator), "--secrets-root", str(secrets)])
    assert module.main() == 0
    assert "synthetic-mk4" not in capsys.readouterr().out
    for n in (1, 2, 3):
        for field in ("APP", "SEC"):
            name, filename = f"KIS_PROD_{field}_{n}", f"kis-prod-{field.lower()}-{n}"
            assert mapping[name] == filename
            assert all(name not in values for service, values in module.SERVICE_MAPPINGS.items() if service != "api-gateway")
            target = secrets / "api-gateway" / filename
            assert target.read_text() == f"synthetic-mk4-{field}-{n}"
            assert target.stat().st_mode & 0o777 == 0o600
    assert list((secrets / "ls-coordinator/credentials").iterdir()) == []
    services = yaml.safe_load((ROOT / "docker-compose.yml").read_text())["services"]
    shared = "${SHARED_DATA_DIR:-./data/shared}:/app/data/shared"
    for owner in ("api-gateway", "core-engine"):
        assert shared in services[owner]["volumes"]
    assert "./data/secrets/api-gateway:/run/secrets/api-gateway:ro" in services["api-gateway"]["volumes"]
    assert set(mapping) == {f"KIS_PROD_{field}_{n}" for n in (1, 2, 3) for field in ("APP", "SEC")} | {"FINNHUB_API_KEY"}

def test_mk4_reservation_is_wired_at_both_token_owners():
    go = (ROOT / "apps/open-trading-api/api-gateway-go/auth/auth.go").read_text()
    go_res = (ROOT / "apps/open-trading-api/api-gateway-go/auth/issuance.go").read_text()
    assert "m.reserveTokenIssue(appKey)" in go
    assert '"shared", "kis-token-issuance"' in go_res
