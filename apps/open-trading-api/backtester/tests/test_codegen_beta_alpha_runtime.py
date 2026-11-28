"""beta/alpha LEAN codegen contract: approved mapping, no dummy, shared math."""
from __future__ import annotations

import ast
import csv
import math
from collections import deque
from datetime import date, datetime, timezone
from pathlib import Path

import pytest

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.historical_store import HistoricalCandleStore
from lean_backend.service import LeanBacktestError
from lean_service_service_builder_support import build_test_service


def _yaml(target: str = "auto") -> str:
    return f'''version: "1.0"
metadata:
  name: benchmark runtime
strategy:
  id: benchmark_runtime
  category: swing
  indicators:
    - id: beta
      alias: beta_1
      benchmark_target: {target}
      params: {{period: 3}}
    - id: alpha
      alias: alpha_1
      benchmark_target: {target}
      params: {{period: 3}}
  entry:
    logic: AND
    conditions:
      - indicator: beta_1
        operator: greater_than
        compare_to: 0
  exit:
    logic: OR
    conditions:
      - indicator: alpha_1
        operator: less_than
        compare_to: 0
'''


def _generator(target: str = "auto", market: str = "krx") -> LeanCodeGenerator:
    schema = StrategyFileLoader.load_schema_with_params(_yaml(target), {})
    return LeanCodeGenerator(
        schema,
        CodeGenConfig(
            market=market,
            interval="1d",
            currency="USD" if market == "us" else "KRW",
            symbol_markets={"005930": "KOSPI"} if market == "krx" else None,
        ),
    )


def test_codegen_uses_ls_runtime_benchmark_without_lean_dummy() -> None:
    code = _generator().generate(["005930"], "2026-01-01", "2026-03-31")
    assert "{'005930': {'alpha_1': 'kospi', 'beta_1': 'kospi'}}" in code
    assert "/Data/index/krx/1d/{target}.csv" in code
    assert "self.B(" not in code
    assert "self.A(" not in code
    assert "kospi 없을 때 더미" not in code
    assert "variance <= 2.220446049250313e-16" in code
    assert "100.0 * (mean_asset - beta * mean_benchmark)" in code


def test_auto_requires_master_and_cross_market_or_ndx_is_rejected() -> None:
    schema = StrategyFileLoader.load_schema_with_params(_yaml("auto"), {})
    with pytest.raises(ValueError, match="symbols.json"):
        LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="1d")).generate(
            ["005930"], "2026-01-01", "2026-03-31"
        )

    with pytest.raises(ValueError, match="사용할 수 없습니다"):
        _generator("spx").generate(["005930"], "2026-01-01", "2026-03-31")
    with pytest.raises(ValueError, match="사용할 수 없습니다"):
        _generator("ndx", market="us").generate(["AAPL"], "2026-01-01", "2026-03-31")


def test_generated_helper_matches_the_shared_python_rust_fixture() -> None:
    code = _generator().generate(["005930"], "2026-01-01", "2026-03-31")
    tree = ast.parse(code)
    algorithm = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == "Algorithm")
    method = next(
        node for node in algorithm.body
        if isinstance(node, ast.FunctionDef) and node.name == "_update_benchmark_indicator"
    )
    namespace = {"math": math}
    exec(compile(ast.fix_missing_locations(ast.Module(body=[method], type_ignores=[])), "<helper>", "exec"), namespace)
    update = namespace["_update_benchmark_indicator"]

    fixture_path = Path(__file__).resolve().parents[2] / "tests" / "fixtures" / "beta-alpha-runtime.csv"
    rows = list(csv.DictReader(fixture_path.open(encoding="utf-8")))

    class Runtime:
        pass

    runtime = Runtime()
    runtime.benchmark_latest = {}
    runtime.indicators = {
        "asset": {
            "beta_1": math.nan,
            "beta_1__target": "kospi",
            "beta_1__previous_pair": None,
            "beta_1__returns": deque(maxlen=3),
            "beta_1__period": 3,
            "alpha_1": math.nan,
            "alpha_1__target": "kospi",
            "alpha_1__previous_pair": None,
            "alpha_1__returns": deque(maxlen=3),
            "alpha_1__period": 3,
        }
    }
    values: dict[int, tuple[float, float]] = {}
    for row in rows:
        timestamp = int(row["timestamp"])
        if row["benchmark_close"]:
            runtime.benchmark_latest["kospi"] = (timestamp, float(row["benchmark_close"]))
        update(runtime, "asset", "beta_1", timestamp, float(row["asset_close"]), False)
        update(runtime, "asset", "alpha_1", timestamp, float(row["asset_close"]), True)
        values[timestamp] = (
            runtime.indicators["asset"]["beta_1"],
            runtime.indicators["asset"]["alpha_1"],
        )

    assert math.isnan(values[300][0])
    assert math.isnan(values[600][0])
    assert abs(values[500][0] - (-0.6285714285714287)) < 1e-9
    assert abs(values[500][1] - 8.42857142857143) < 1e-9
    assert abs(values[700][0] - (-0.3666666666666667)) < 1e-9
    assert abs(values[700][1] - 8.166666666666666) < 1e-9


@pytest.mark.asyncio
async def test_lean_projection_keeps_exact_intersections_and_missing_values_local(
    tmp_path: Path, caplog,
) -> None:
    service = build_test_service(
        tmp_path,
        gateway=object(),
        candle_store=HistoricalCandleStore(tmp_path / "data", "http://core.test"),
    )
    workspace = service._prepare_workspace("benchmark-intersection")
    schema = StrategyFileLoader.load_schema_with_params(_yaml(), {})
    config = CodeGenConfig(
        market="krx",
        interval="1d",
        symbol_markets={"005930": "KOSPI"},
    )
    store = (
        service.data_root
        / "candle-store"
        / "index"
        / "krx"
        / "D"
        / "001.csv"
    )
    store.parent.mkdir(parents=True, exist_ok=True)
    rows = []
    for day in range(1, 6):
        ts = int(datetime(2026, 1, day, tzinfo=timezone.utc).timestamp())
        rows.append(f"{ts},100,101,99,{100 + day},0")
    # 1월 5일은 요청 범위 밖이며 readiness를 채우는 데 쓰이면 안 된다.
    store.write_text("\n".join(rows) + "\n", encoding="utf-8")

    primary = workspace.data_dir / "equity" / "krx" / "daily" / "005930.csv"
    primary.parent.mkdir(parents=True, exist_ok=True)
    primary.write_text(
        "20260101,10,10,10,10,0\n"
        "20260102,11,11,11,11,0\n"
        "20260103,12,12,12,12,0\n",
        encoding="utf-8",
    )
    await service._prepare_runtime_benchmark_data(
        workspace,
        schema,
        config,
        ["005930"],
        date(2026, 1, 1),
        date(2026, 1, 4),
    )

    assert "값 없음으로 실행" in caplog.text
    primary.write_text(
        primary.read_text(encoding="utf-8") + "20260104,13,13,13,13,0\n",
        encoding="utf-8",
    )
    snapshot = await service._prepare_runtime_benchmark_data(
        workspace,
        schema,
        config,
        ["005930"],
        date(2026, 1, 1),
        date(2026, 1, 4),
    )
    assert snapshot[("005930", "beta_1")] == "kospi"
    projected = workspace.data_dir / "index" / "krx" / "1d" / "kospi.csv"
    assert "20260105" not in projected.read_text(encoding="utf-8")


@pytest.mark.asyncio
@pytest.mark.parametrize("available_count", [None, 0, 1])
async def test_w3c_missing_or_short_benchmark_keeps_only_indicators_unready(tmp_path, available_count):
    from types import SimpleNamespace

    from lean_backend.historical_store import CandleStoreRangeError
    class Store:
        async def fetch_index(self, **_):
            if available_count is None:
                raise CandleStoreRangeError("index_kr","krx","001","D",date(2026,1,1),date(2026,1,1))
            return [SimpleNamespace(time=datetime(2026,1,1), open=100., high=101., low=99., close=100., volume=7.)][:available_count]
    service=build_test_service(tmp_path,gateway=object(),candle_store=Store())
    workspace=service._prepare_workspace("missing-benchmark")
    primary=workspace.data_dir/'equity/krx/daily/005930.csv'
    primary.parent.mkdir(parents=True, exist_ok=True)
    original="20260101,100,101,99,100,7\n"
    primary.write_text(original)
    warnings=[]
    bindings=await service._prepare_runtime_benchmark_data(workspace,
        StrategyFileLoader.load_schema_with_params(_yaml(),{}),
        CodeGenConfig(market="krx",interval="1d",symbol_markets={"005930":"KOSPI"}),
        ["005930"],date(2026,1,1),date(2026,1,1),warnings=warnings)
    assert bindings == {("005930","beta_1"):"kospi",("005930","alpha_1"):"kospi"}
    lines=(workspace.data_dir/'index/krx/1d/kospi.csv').read_text().strip().splitlines()
    assert len(lines)==(available_count or 0)
    assert primary.read_text()==original
    assert warnings and all("값 없음으로 실행" in w for w in warnings)

    if available_count == 0:
        assert (workspace.data_dir/'index/krx/1d/kospi.csv').read_text() == "\n"
        assert any("유효 캔들이 0/" in warning for warning in warnings)
        assert any("같은 시각 유효 종가가 0/" in warning for warning in warnings)


@pytest.mark.asyncio
@pytest.mark.parametrize('market,interval,symbol,relative', [
    ('krx','1d','005930','index/krx/D/001.csv'),
    ('us','1y','AAPL','index/us/M/SPI@SPX.csv'),
])
@pytest.mark.parametrize('state',['missing','corrupt','directory'])
async def test_d2_runtime_benchmark_only_absence_becomes_no_value(tmp_path,market,interval,symbol,relative,state):
    import httpx
    from lean_backend.historical_store import CandleStoreDataError
    store=HistoricalCandleStore(tmp_path/'data','http://offline',transport=httpx.MockTransport(
        lambda request:httpx.Response(409,json={'status':'not_collected','reason':'offline missing'})))
    path=store.root/relative
    path.parent.mkdir(parents=True)
    if state=='corrupt':path.write_text('broken,row\n')
    elif state=='directory':path.mkdir()
    service=build_test_service(tmp_path,gateway=object(),candle_store=store)
    workspace=service._prepare_workspace('d2-'+state)
    primary=workspace.data_dir/('equity/krx/daily/005930.csv' if market=='krx' else 'equity/usa/daily/aapl.csv')
    primary.parent.mkdir(parents=True,exist_ok=True)
    primary.write_text('20260101,100,101,99,100,7\n')
    before=primary.read_bytes()
    config=CodeGenConfig(market=market,interval=interval,**({'symbol_markets':{symbol:'KOSPI'}} if market=='krx' else {}))
    warnings=[]
    operation=service._prepare_runtime_benchmark_data(workspace,StrategyFileLoader.load_schema_with_params(_yaml(),{}),config,
        [symbol],date(2026,1,1),date(2026,1,1),warnings=warnings)
    if state=='missing':
        await operation
        assert warnings and any('자료 없음' in message for message in warnings)
        assert all('값 없음으로 실행' in message for message in warnings)
    else:
        with pytest.raises(CandleStoreDataError):await operation
        assert warnings==[]
    assert primary.read_bytes()==before


@pytest.mark.asyncio
async def test_d2_temporary_primary_read_error_is_not_reported_as_absent(tmp_path):
    from types import SimpleNamespace
    class Store:
        async def fetch_index(self,**kwargs):
            return [SimpleNamespace(time=datetime(2026,1,1),open=100.,high=101.,low=99.,close=100.,volume=7.)]
    service=build_test_service(tmp_path,gateway=object(),candle_store=Store())
    workspace=service._prepare_workspace('d2-primary-io')
    path=workspace.data_dir/'equity/krx/daily/005930.csv'
    path.mkdir(parents=True)
    with pytest.raises(IsADirectoryError):
        await service._prepare_runtime_benchmark_data(workspace,StrategyFileLoader.load_schema_with_params(_yaml(),{}),
            CodeGenConfig(market='krx',interval='1d',symbol_markets={'005930':'KOSPI'}),
            ['005930'],date(2026,1,1),date(2026,1,1))
    assert path.is_dir()
