"""MK-4 credential ownership and cross-language reservation wiring (no real env)."""
from __future__ import annotations

import importlib.util
import os
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[2]

def test_materializer_replaces_only_changed_values_and_preserves_empty_keys(tmp_path, monkeypatch, capsys):
    spec = importlib.util.spec_from_file_location("deploy_materializer", ROOT / "scripts/materialize-owner-secret-files.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    operator = tmp_path / ".env"
    secrets = tmp_path / "secrets"
    monkeypatch.setattr("sys.argv", ["materializer", "--env-file", str(operator),
                                   "--secrets-root", str(secrets)])
    operator.write_text("KIS_PROD_APP_1=synthetic-kis-old\nLS_PROD_SEC_3=synthetic-ls\n")
    assert module.main() == 0
    assert capsys.readouterr().out.endswith("api-gateway=1, ls-coordinator=1\n")
    gateway = secrets / "api-gateway/kis-prod-app-1"
    coordinator = secrets / "ls-coordinator/credentials/ls-prod-sec-3"
    original_stats = [(path.stat().st_ino, path.stat().st_mtime_ns)
                      for path in (gateway, coordinator)]

    assert module.main() == 0
    assert capsys.readouterr().out.endswith("api-gateway=0, ls-coordinator=0\n")
    assert [(path.stat().st_ino, path.stat().st_mtime_ns)
            for path in (gateway, coordinator)] == original_stats

    operator.write_text('KIS_PROD_APP_1=synthetic-kis-new\nLS_PROD_SEC_3=""\n')
    assert module.main() == 0
    assert capsys.readouterr().out.endswith("api-gateway=1, ls-coordinator=0\n")
    assert gateway.read_text() == "synthetic-kis-new"
    assert gateway.stat().st_ino != original_stats[0][0]
    assert gateway.stat().st_mode & 0o777 == 0o600
    assert coordinator.read_text() == "synthetic-ls"
    assert (coordinator.stat().st_ino, coordinator.stat().st_mtime_ns) == original_stats[1]

    operator.write_text("KIS_PROD_APP_1=\n")
    assert module.main() == 0
    assert capsys.readouterr().out.endswith("api-gateway=0, ls-coordinator=0\n")
    assert gateway.read_text() == "synthetic-kis-new"
    assert coordinator.read_text() == "synthetic-ls"


def test_secret_fingerprint_uses_metadata_without_reading_values(tmp_path, monkeypatch):
    spec = importlib.util.spec_from_file_location("secret_fingerprint", ROOT / "scripts/secret-files-fingerprint.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    directory = tmp_path / "credentials"
    fingerprint = module.secret_files_fingerprint
    assert fingerprint(directory) == "missing"
    directory.mkdir()
    empty = fingerprint(directory)
    key = directory / "ls-prod-app-1"
    key.write_text("synthetic-old")
    original = key.stat()
    first = fingerprint(directory)
    assert first != empty
    # Different values with identical metadata must yield the same fingerprint.
    key.write_text("synthetic-new")
    os.utime(key, ns=(original.st_atime_ns, original.st_mtime_ns))
    def reject_read(*args, **kwargs):
        pytest.fail("fingerprint must not read credential contents")
    monkeypatch.setattr(Path, "read_bytes", reject_read)
    monkeypatch.setattr(Path, "read_text", reject_read)
    assert fingerprint(directory) == first
    os.utime(key, ns=(original.st_atime_ns, original.st_mtime_ns + 1))
    changed = fingerprint(directory)
    assert changed != first
    assert fingerprint(directory) == changed  # Stable on retry without a write.


def test_materializer_cleans_temporary_file_when_replace_fails(tmp_path, monkeypatch):
    spec = importlib.util.spec_from_file_location("failed_materializer", ROOT / "scripts/materialize-owner-secret-files.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    target = tmp_path / "ls-prod-app-1"
    assert module.atomic_write_secret(target, "synthetic-old")
    def fail_replace(*args):
        raise OSError("injected replace failure")
    monkeypatch.setattr(module.os, "replace", fail_replace)
    with pytest.raises(OSError, match="injected replace failure"):
        module.atomic_write_secret(target, "synthetic-new")
    assert list(tmp_path.iterdir()) == [target]
    assert target.read_text() == "synthetic-old"


def test_materializer_short_writes_failure_and_retry_preserve_target(tmp_path, monkeypatch):
    spec = importlib.util.spec_from_file_location("short_write_materializer", ROOT / "scripts/materialize-owner-secret-files.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    target = tmp_path / "kis-prod-app-1"
    assert module.atomic_write_secret(target, "synthetic-old")
    original = target.stat()
    real_write = module.os.write
    calls = 0
    def interrupted_write(fd, data):
        nonlocal calls
        calls += 1
        if calls == 1:
            return real_write(fd, data[:2])
        raise OSError("injected mid-write failure")
    with monkeypatch.context() as patch:
        patch.setattr(module.os, "write", interrupted_write)
        with pytest.raises(OSError, match="injected mid-write failure"):
            module.atomic_write_secret(target, "synthetic-new")
    assert target.read_text() == "synthetic-old"
    assert (target.stat().st_ino, target.stat().st_mtime_ns) == (original.st_ino, original.st_mtime_ns)
    assert list(tmp_path.iterdir()) == [target]
    # A zero-byte write must fail instead of looping forever or replacing the target.
    with monkeypatch.context() as patch:
        patch.setattr(module.os, "write", lambda fd, data: 0)
        with pytest.raises(OSError, match="no progress"):
            module.atomic_write_secret(target, "synthetic-new")
    assert target.read_text() == "synthetic-old"
    assert list(tmp_path.iterdir()) == [target]
    # Retry on the same path, still forcing genuine short writes.
    with monkeypatch.context() as patch:
        patch.setattr(module.os, "write", lambda fd, data: real_write(fd, data[:2]))
        assert module.atomic_write_secret(target, "synthetic-new")
    assert target.read_text() == "synthetic-new"
    assert target.stat().st_mode & 0o777 == 0o600
    assert list(tmp_path.iterdir()) == [target]


def test_materializer_inline_comments_and_interpolation_fail_before_writes(tmp_path, monkeypatch, capsys):
    spec = importlib.util.spec_from_file_location("env_materializer", ROOT / "scripts/materialize-owner-secret-files.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    operator = tmp_path / ".env"
    secrets = tmp_path / "secrets"
    monkeypatch.setattr("sys.argv", ["materializer", "--env-file", str(operator),
                                   "--secrets-root", str(secrets)])
    operator.write_text("KIS_PROD_APP_1=synthetic-old\n")
    assert module.main() == 0
    target = secrets / "api-gateway/kis-prod-app-1"
    original = target.stat()
    operator.write_text('KIS_PROD_APP_1= # preserve $COMMENT\n'
                        'LS_PROD_APP_1=synthetic-ls # memo\n'
                        'LS_PROD_SEC_1=synthetic#literal\n'
                        'KIS_PROD_SEC_1="synthetic # quoted" # memo\n')
    assert module.main() == 0
    assert target.read_text() == "synthetic-old"
    assert (target.stat().st_ino, target.stat().st_mtime_ns) == (original.st_ino, original.st_mtime_ns)
    assert (secrets / "ls-coordinator/credentials/ls-prod-app-1").read_text() == "synthetic-ls"
    assert (secrets / "ls-coordinator/credentials/ls-prod-sec-1").read_text() == "synthetic#literal"
    assert (secrets / "api-gateway/kis-prod-sec-1").read_text() == "synthetic # quoted"
    before = {path: (path.read_bytes(), path.stat().st_ino, path.stat().st_mtime_ns)
              for path in secrets.rglob("*") if path.is_file()}
    capsys.readouterr()
    for interpolation in ("${TOKEN}", "$TOKEN"):
        operator.write_text(f"KIS_PROD_APP_1=synthetic-new\nLS_PROD_APP_1={interpolation}\n")
        with pytest.raises(SystemExit, match="interpolation is not supported for LS_PROD_APP_1") as error:
            module.main()
        assert interpolation not in str(error.value)
        assert {path: (path.read_bytes(), path.stat().st_ino, path.stat().st_mtime_ns)
                for path in secrets.rglob("*") if path.is_file()} == before
        assert not list(secrets.rglob(".*.tmp-*"))
        assert not capsys.readouterr().out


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
