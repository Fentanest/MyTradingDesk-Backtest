"""리스크 관리 패키지.

미사용 레거시 `PositionSizer`(가짜 켈리 상수)는 BT #81 R3 에서 제거했다. 실제 변동성 사이징은
`strategy.position_sizing.basis: atr_risk` 와 `risk.volatility_target` 으로 Rust 재생 엔진이 실행한다.
"""
