"""Historical KRW tick rules. Keep in sync with Rust backtester/krx_tick.rs."""
import inspect
import json


def krx_tick_size(price, trading_date, market, product):
    if trading_date < "1998-03-02":
        raise ValueError("KRX_TICK_DATE_UNSUPPORTED: " + trading_date)
    if market not in ("KOSPI", "KOSDAQ", "KONEX") or product not in ("STOCK", "ETF", "ETN", "ELW"):
        raise ValueError("KRX_TICK_METADATA_UNAVAILABLE: market/product")
    price = abs(price)
    if product == "ELW" and trading_date >= "2010-10-04":
        return 5
    if product == "ETF" and trading_date < "2005-07-18":
        # §32 inherited ETF exception; amendment 88 appendix: July 18, not May 13.
        for ceiling, tick in ((5000, 5), (50000, 10), (100000, 100), (500000, 500)):
            if price < ceiling:
                return tick
        return 1000
    if product in ("ETF", "ETN"):
        return 1 if trading_date >= "2023-12-11" and price < 2000 else 5
    current = trading_date >= "2023-01-25"
    if current:
        for ceiling, tick in ((2000, 1), (5000, 5), (20000, 10), (50000, 50), (200000, 100), (500000, 500)):
            if price < ceiling:
                return tick
        return 1000
    if trading_date >= "2010-10-04" and price < 1000:
        return 1
    for ceiling, tick in ((5000, 5), (10000, 10), (50000, 50)):
        if price < ceiling:
            return tick
    if market != "KOSPI" or price < 100000:
        return 100
    return 500 if price < 500000 else 1000


TICK_SOURCE = inspect.getsource(krx_tick_size)


def load_krx_instruments(data_root, symbols, start=None, end=None):
    try:
        rows = json.loads((data_root / "shared/catalog/kr/symbols.json").read_text())
    except (OSError, ValueError) as exc:
        raise ValueError("KRX_TICK_METADATA_UNAVAILABLE: catalog") from exc
    if start is not None and start < "1998-03-02":
        raise ValueError("KRX_TICK_DATE_UNSUPPORTED: " + start)
    # S7A-F1: current master is an approved approximation for historical
    # market/product (including transferred listings), without lifecycle coverage.
    result = {}
    for symbol in symbols:
        row = next((r for r in rows if r.get("code") == symbol), {})
        etp, group = row.get("etf_gubun"), row.get("security_group")
        # LS t8436 numeric groups follow KRX §32(2)1 alongside KIS codes.
        product = "ELW" if group == "EW" else "ETF" if etp == "1" else "ETN" if etp == "2" else "STOCK" if group in ("01", "03", "04", "06", "10", "12", "14", "ST", "MF", "RT", "SC", "IF", "DR", "FS", "SW", "SR", "BC") and etp == "0" else ""
        market = str(row.get("market", "")).upper()
        krx_tick_size(1, "2023-01-25", market, product)
        result[symbol] = {"market": market, "product": product}
    return result
