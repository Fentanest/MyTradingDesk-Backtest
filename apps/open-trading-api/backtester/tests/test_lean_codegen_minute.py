from __future__ import annotations

from lean_codegen_render_test_support import render_generated_code


def test_lean_generator_minute_switches_to_minute_paths_and_resolution() -> None:
    code = render_generated_code("5m")

    assert "/Data/equity/krx/minute/{symbol}.csv" in code
    assert 'datetime.strptime(cols[0], "%Y%m%d %H:%M")' in code
    assert "self.SetTimeZone('Asia/Seoul')" in code
    assert 'self.krx_exchange_hours = SecurityExchangeHours.AlwaysOpen(self.TimeZone)' in code
    assert 'SymbolProperties(symbol_str, "KRW", 1, 1, 1, symbol_str)' in code
    assert "self.AddData(KRXEquity, symbol_str, equity_properties, self.krx_exchange_hours, Resolution.Minute).Symbol" in code
    # `SetWarmUp` 은 더 이상 쓰지 않는다 — 커스텀 데이터(PythonData)에서 봉을
    # 기대만큼 세지 못해 프리롤 데이터를 실어도 지표가 구간 안에서야 익었다.
    # 대신 프리롤 구간을 백테스트 구간에 포함시키고 주문만 게이트한다.
    assert "self.SetWarmUp(" not in code
    assert "self.signal_start" in code
    assert "in_warmup = bar.Time < self.signal_start" in code
    # 주문만 막고 지표·직전값은 계속 갱신해야 한다 — `continue` 로 건너뛰면
    # 교차 판정용 직전 값이 워밍업 내내 초기값으로 남는다.
    assert "and not in_warmup" in code
    assert "self.SetBenchmark(kospi)" not in code
    # 벤치마크를 아예 비워두면 LEAN 이 기본값 SPY(USD)를 붙이고, KRW 계좌와
    # 사이에 환산 경로가 없어 셋업이 죽는다. 상수 벤치마크는 증권을 추가하지
    # 않아 통화가 끼지 않는다. 이게 빠지면 분봉 백테스트가 통째로 실패한다.
    assert "self.SetBenchmark(lambda _dt: 0)" in code
    # LEAN 기본 CashBook 의 USD 도 같은 환산 요구를 만든다.
    assert 'self.Portfolio.CashBook.Remove("USD")' in code
    # 계좌 통화는 종목 표시통화(KRW)와 같아야 한다. USD 로 두면 환율 피드가
    # 없어 LEAN 이 주문 수량을 계산하지 못하고 체결이 0건이 된다.
    assert 'self.SetAccountCurrency("KRW")' in code
    assert 'self.SetCash("KRW"' in code
