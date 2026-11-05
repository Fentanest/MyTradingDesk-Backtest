from __future__ import annotations

from lean_codegen_generate_call_support import generate_code
from lean_codegen_test_support import build_generator


def test_lean_generator_daily_keeps_daily_paths_and_benchmark() -> None:
    generator = build_generator("1d")
    generator.config.benchmark_symbol = "kospi"
    code = generate_code(generator)

    assert "/Data/equity/krx/daily/{symbol}.csv" in code
    assert 'datetime.strptime(cols[0], "%Y%m%d")' in code
    assert "Resolution.Daily" in code
    assert "self.SetBenchmark(result_benchmark)" in code
    assert 'self.SetAccountCurrency("KRW")' in code
    assert 'self.SetCash("KRW", 100000000, 1.0)' in code
