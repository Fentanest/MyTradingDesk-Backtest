"""S7A date boundaries and explicit metadata failures; no market/product guesses."""
import json
from pathlib import Path

import pytest
from kis_backtest.codegen.krx_ticks import krx_tick_size, load_krx_instruments


def test_date_boundaries_and_market_split():
    for date, price, tick in (("1998-03-02",999,5),("2010-10-03",999,5),("2010-10-04",999,1),
                             ("2023-01-24",1500,5),("2023-01-25",1500,1),
                             ("2023-01-24",15000,50),("2023-01-25",15000,10),
                             ("2023-01-24",150000,500),("2023-01-25",150000,100)):
        assert krx_tick_size(price,date,"KOSPI","STOCK") == tick
    for market in ("KOSDAQ","KONEX"):
        assert krx_tick_size(600000,"2023-01-24",market,"STOCK") == 100
        assert krx_tick_size(600000,"2023-01-25",market,"STOCK") == 1000
    for product in ("ETF","ETN"):
        assert krx_tick_size(1999,"2023-01-25","KOSPI",product) == 5
        assert krx_tick_size(1999,"2023-12-10","KOSPI",product) == 5
        assert krx_tick_size(1999,"2023-12-11","KOSPI",product) == 1
        assert krx_tick_size(2000,"2023-12-11","KOSPI",product) == 5
    assert krx_tick_size(15001,"2010-10-03","KOSPI","ELW") == 50
    assert krx_tick_size(15001,"2010-10-04","KOSPI","ELW") == 5
    for price in (1999, 2000):
        assert krx_tick_size(price,"2023-12-11","KOSPI","ELW") == 5
    for price, tick in ((4999,5),(5000,10),(10000,10),(50000,100),(100000,500),(500000,1000)):
        assert krx_tick_size(price,"2005-07-17","KOSPI","ETF") == tick
        assert krx_tick_size(price,"2005-07-18","KOSPI","ETF") == 5


def test_missing_metadata_and_unsupported_date_fail(tmp_path):
    with pytest.raises(ValueError, match="KRX_TICK_DATE_UNSUPPORTED"):
        krx_tick_size(999,"1998-03-01","KOSPI","STOCK")
    with pytest.raises(ValueError, match="KRX_TICK_METADATA_UNAVAILABLE"):
        krx_tick_size(999,"2023-01-25","","STOCK")
    with pytest.raises(ValueError, match="KRX_TICK_METADATA_UNAVAILABLE"):
        load_krx_instruments(tmp_path,["005930"])


def test_historical_catalog_uses_current_classification_or_fails_explicitly(tmp_path):
    catalog = tmp_path / "shared/catalog/kr"
    catalog.mkdir(parents=True)
    for market, group, flag, product in (("KOSDAQ","ST","0","STOCK"), ("KOSPI","RT","0","STOCK"),
                                        ("KOSPI","EF","1","ETF"), ("KOSPI","EN","2","ETN"), ("KOSPI","EW","0","ELW")):
        catalog.joinpath("symbols.json").write_text(json.dumps([dict(code="S",market=market,etf_gubun=flag,security_group=group)]))
        assert load_krx_instruments(tmp_path,["S"],"2005-07-15","2005-07-18")["S"] == dict(market=market,product=product)
    for group in ("01", "03", "04", "06", "10", "12", "14", "SW", "SR", "BC"):
        catalog.joinpath("symbols.json").write_text(json.dumps([dict(code="S",market="KOSPI",etf_gubun="0",security_group=group)]))
        assert load_krx_instruments(tmp_path,["S"],"2010-01-01","2010-01-02")["S"]["product"] == "STOCK"
    special = json.loads((Path(__file__).resolve().parents[2] / "api-gateway-go/handlers/testdata/pricing-catalog-special-50.json").read_text())
    assert len(special) == 50
    catalog.joinpath("symbols.json").write_text(json.dumps(special))
    loaded = load_krx_instruments(tmp_path, [r["code"] for r in special if r["security_group"]], "2026-01-01", "2026-01-02")
    assert len(loaded) == 48
    assert all(i["product"] == "STOCK" for i in loaded.values())
    unknown = [r for r in special if not r["security_group"]]
    assert len(unknown) == 2
    for row in unknown:
        with pytest.raises(ValueError, match="KRX_TICK_METADATA_UNAVAILABLE"):
            load_krx_instruments(tmp_path, [row["code"]], "2026-01-01", "2026-01-02")
    for row in (dict(code="OTHER"), dict(code="S",market="",security_group="ST",etf_gubun="0"),
                dict(code="S",market="UNKNOWN",security_group="ST",etf_gubun="0"),
                dict(code="S",market="KOSPI",security_group="",etf_gubun="0"),
                dict(code="S",market="KOSPI",security_group="UNKNOWN",etf_gubun="0")):
        catalog.joinpath("symbols.json").write_text(json.dumps([row]))
        with pytest.raises(ValueError, match="KRX_TICK_METADATA_UNAVAILABLE"):
            load_krx_instruments(tmp_path,["S"],"2020-01-01","2020-01-02")
    with pytest.raises(ValueError, match="KRX_TICK_DATE_UNSUPPORTED"):
        load_krx_instruments(tmp_path,["S"],"1998-03-01","2000-01-01")


def test_generated_slippage_preserves_fractional_raw():
    """L4: 100 * .001 must move a buy to 101; integer-rounded raw would stay 100."""
    import math
    from datetime import datetime
    from types import SimpleNamespace

    from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
    from kis_backtest.file.loader import StrategyFileLoader

    schema = StrategyFileLoader.load_schema_from_string('''metadata: {name: L4}
strategy:
  id: l4
  entry: {conditions: [{indicator: close, operator: greater_than, value: 0}]}
''')
    source = LeanCodeGenerator(schema, CodeGenConfig(market="krx", slippage=.001))._generate_slippage_model()
    from kis_backtest.codegen.execution import execution_fill_price
    scope = {"math": math, "krx_tick_size": krx_tick_size, "execution_fill_price": execution_fill_price}
    exec(source, scope)
    model = scope["KRXSlippageModel"]("KOSPI", "STOCK")
    asset = SimpleNamespace(Price=100, GetLastData=lambda: SimpleNamespace(Time=datetime(2026, 9, 4)))
    assert model.GetSlippageApproximation(asset, SimpleNamespace(Direction=0)) == 1
    assert model.GetSlippageApproximation(asset, SimpleNamespace(Direction=1)) == 1


def test_compact_dates_cannot_bypass_the_tick_history_lower_bound(tmp_path):
    catalog = tmp_path / "shared/catalog/kr"
    catalog.mkdir(parents=True)
    catalog.joinpath("symbols.json").write_text(json.dumps([dict(code="S", market="KOSPI", etf_gubun="0", security_group="ST")]))
    with pytest.raises(ValueError, match="KRX_TICK_DATE_UNSUPPORTED"):
        load_krx_instruments(tmp_path, ["S"], "19980301", "20000101")
    assert load_krx_instruments(tmp_path, ["S"], "19980302", "20000101")["S"]["product"] == "STOCK"
    with pytest.raises(ValueError, match="COST_INPUT_INVALID"):
        load_krx_instruments(tmp_path, ["S"], "2026-02-30", "2026-03-01")
    with pytest.raises(ValueError, match="COST_INPUT_INVALID"):
        load_krx_instruments(tmp_path, ["S"], "20260301", "20260201")
