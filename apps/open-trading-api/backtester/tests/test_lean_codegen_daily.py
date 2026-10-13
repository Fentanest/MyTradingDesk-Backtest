from __future__ import annotations

from lean_codegen_render_test_support import render_generated_code


def test_lean_generator_daily_keeps_daily_paths_and_benchmark() -> None:
    code = render_generated_code("1d")

    assert "/Data/equity/krx/daily/{symbol}.csv" in code
    assert 'datetime.strptime(cols[0], "%Y%m%d")' in code
    assert "Resolution.Daily" in code
    assert "self.SetBenchmark(kospi)" in code
    assert 'self.SetAccountCurrency("KRW")' in code
    assert 'self.SetCash("KRW", 100000000, 1.0)' in code
