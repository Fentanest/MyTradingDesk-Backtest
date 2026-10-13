"""KIS Trading MCP 입력값이 실행 source로 삽입되지 않는지 검증한다."""

from __future__ import annotations

import json
import importlib.util
from pathlib import Path
import sys
import types

import pytest

ROOT = Path(__file__).resolve().parents[1]

# 저장소 공용 테스트 환경에는 MCP 선택 의존성이 없다. 이 단위 테스트가 쓰지
# 않는 외부 클래스만 최소 스텁하고 base.py 자체를 직접 로드한다.
fastmcp = types.ModuleType("fastmcp")
fastmcp.FastMCP = type("FastMCP", (), {})
fastmcp.Context = type("Context", (), {})
sys.modules.setdefault("fastmcp", fastmcp)

module_pkg = types.ModuleType("module")
module_pkg.__path__ = []
plugin = types.ModuleType("module.plugin")
plugin.MasterFileManager = type("MasterFileManager", (), {})
database = types.ModuleType("module.plugin.database")
database.Database = type("Database", (), {})
factory = types.ModuleType("module.factory")
sys.modules.setdefault("module", module_pkg)
sys.modules.setdefault("module.plugin", plugin)
sys.modules.setdefault("module.plugin.database", database)
sys.modules.setdefault("module.factory", factory)

spec = importlib.util.spec_from_file_location(
    "kis_trading_mcp_base", ROOT / "tools" / "base.py"
)
assert spec and spec.loader
base = importlib.util.module_from_spec(spec)
spec.loader.exec_module(base)
API_RUNNER_TEMPLATE = base.API_RUNNER_TEMPLATE
ApiExecutor = base.ApiExecutor


@pytest.mark.parametrize("value", ["real"])
def test_env_dv_allowlist(value: str) -> None:
    assert ApiExecutor._validate_env_dv(value) == value


@pytest.mark.parametrize("value", ["demo", "demo\nraise SystemExit", "prod", "", None])
def test_env_dv_injection_is_rejected(value) -> None:
    with pytest.raises(ValueError, match="env_dv"):
        ApiExecutor._validate_env_dv(value)


def test_runner_parameters_are_json_data_not_python_source(tmp_path: Path) -> None:
    api_path = tmp_path / "api_code.py"
    marker = "quote'); raise SystemExit('injected') #"
    api_path.write_text(
        "def sample(env_dv='demo', note=''):\n    return {'ok': True}\n",
        encoding="utf-8",
    )
    ApiExecutor._modify_api_code(
        str(api_path),
        {"env_dv": "real", "note": marker},
        "domestic_stock",
    )

    generated = api_path.read_text(encoding="utf-8")
    payload = json.loads((tmp_path / "params.json").read_text(encoding="utf-8"))
    assert marker not in generated
    assert payload["params"]["note"] == marker
    assert API_RUNNER_TEMPLATE.replace("__FUNCTION_NAME__", "sample") in generated


def test_trenv_expression_allowlist_rejects_attribute_escape() -> None:
    with pytest.raises(ValueError, match="Invalid trenv expression"):
        ApiExecutor._serialize_params_for_runner(
            {"cano": "ka._TRENV.my_acct.__class__"}
        )
