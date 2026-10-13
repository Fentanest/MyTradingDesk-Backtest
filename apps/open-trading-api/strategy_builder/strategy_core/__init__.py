"""
strategy_core - 통합 전략 모듈

전략 등록/조회에 필요한 메타데이터를 제공합니다.

사용:
    from strategy_core import StrategyRegistry

    # 전략 목록
    strategies = StrategyRegistry.get_all()

    # 전략 조회
    schema = StrategyRegistry.get('golden_cross')
"""

from strategy_core.registry import StrategyRegistry

__all__ = ["StrategyRegistry"]
