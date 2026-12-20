"""BT #87: 경로 탐색 거부, 리포트 HTML 이스케이프, kis_auth 안전 로딩."""

from __future__ import annotations

import importlib
import sys
from datetime import datetime

import pytest
import yaml

from kis_mcp import strategy_runtime
from kis_mcp.tools import backtest as bt_tools

PAYLOAD = "<script>alert(1)</script>"


@pytest.mark.parametrize("bad", ["../x", "/etc/passwd", "a/b", r"a\b", "..", ".", "", "a b"])
def test_template_path_rejects_traversal(bad: str) -> None:
    with pytest.raises(ValueError):
        strategy_runtime.template_path(bad)


@pytest.mark.parametrize("bad", ["../x", "a/b", r"a\b", "..", ""])
def test_job_store_rejects_traversal_job_id(tmp_path, monkeypatch, bad: str) -> None:
    monkeypatch.setattr(bt_tools, "_JOB_STORE_DIR", tmp_path / "jobs")
    store = bt_tools.JobStore()
    with pytest.raises(ValueError):
        store._job_path(bad)
    assert store.get(bad) is None
    assert store._job_path("abc-123_x").parent == (tmp_path / "jobs")


def test_generator_escapes_title_and_subtitle() -> None:
    from kis_backtest.report.generator import KISReportGenerator

    html = KISReportGenerator()._build_html(PAYLOAD, PAYLOAD, [])
    assert "&lt;script&gt;alert(1)&lt;/script&gt;" in html
    assert "<script>alert(1)" not in html


def test_trades_table_escapes_symbol() -> None:
    from kis_backtest.report.components.tables import TradesTable

    html = TradesTable().render(
        [{"datetime": "2026-01-02", "symbol": PAYLOAD, "side": "buy", "quantity": 1, "price": 10}]
    )
    assert "&lt;script&gt;" in html and "<script>alert" not in html


def _fresh_kis_auth(monkeypatch, token_dir):
    monkeypatch.setenv("KIS_TOKEN_DIR", str(token_dir))
    sys.modules.pop("kis_auth", None)
    return importlib.import_module("kis_auth")


def test_kis_auth_import_has_no_filesystem_side_effect(tmp_path, monkeypatch) -> None:
    token_dir = tmp_path / "tokens"
    mod = _fresh_kis_auth(monkeypatch, token_dir)
    assert not token_dir.exists()
    mod.save_token("tok", "2099-01-01 00:00:00")
    assert mod.read_token() == "tok"


def test_read_token_does_not_execute_yaml_python_objects(tmp_path, monkeypatch) -> None:
    mod = _fresh_kis_auth(monkeypatch, tmp_path / "tokens")
    marker = tmp_path / "pwned"
    mod._ensure_token_file()
    with open(mod.token_tmp, "w", encoding="utf-8") as f:
        f.write(f"token: !!python/object/apply:pathlib.Path.touch [!!python/object/apply:pathlib.Path [{marker}]]\n")
    assert mod.read_token() is None
    assert not marker.exists()
    with open(mod.token_tmp, encoding="utf-8") as f, pytest.raises(yaml.YAMLError):
        yaml.safe_load(f)


def test_kis_auth_separates_prod_and_vps_token_files(tmp_path, monkeypatch) -> None:
    mod = _fresh_kis_auth(monkeypatch, tmp_path / "tokens")
    mod.save_token("prod_tok", "2099-01-01 00:00:00", svr="prod")
    mod.save_token("vps_tok", "2099-01-01 00:00:00", svr="vps")

    prod_path = mod._token_path("prod")
    vps_path = mod._token_path("vps")
    assert prod_path != vps_path
    assert prod_path.rsplit("/", 1)[-1].endswith("_prod")
    assert vps_path.rsplit("/", 1)[-1].endswith("_vps")
    assert mod.read_token("prod") == "prod_tok"
    assert mod.read_token("vps") == "vps_tok"
    assert mod.read_token() is None
