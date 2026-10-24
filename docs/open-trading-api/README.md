# 캔들·백테스트 운영 문서

현재 7서비스 캔들 저장소의 운영 진입점이다. 과거 WTS의 주문·시장 데스크·TradingAgents 문서는 당시 비교·검수 근거이며 현재 기동 지침이 아니다.

| 문서 | 내용 |
| --- | --- |
| [서비스 구조](../../PROJECT_STRUCTURE_AND_SERVICES.md) | 현재 경로·서비스·포트·소유권 |
| [구조 불변식](../architecture-invariants.md) | LEAN/Rust·writer·수집 대상·보호 경계 |
| [백테스트 구조](lean-backtester-architecture.md) | 엔진 분기·YAML·비용·LEAN Docker |
| [저장 계약](runtime-architecture-and-storage.md) | exact mount·수집 대상·재적재·휴지통·영구 삭제 |
| [운영자 런북](system-status-operator-runbook.md) | 메뉴·API·인증·부분 처리·상태·정비 |
| [배포 런북](../deployment-runbook.md) | drain·기동 복구·재결속·출고 인수 |
| [검증 가이드](../verification-guide.md) | 관련 국소 검사와 최종 후보 검사 구분 |
| [앱 README](../../apps/open-trading-api/backtester/README.md) | 백테스터·자체 MCP·템플릿 |
| [변경 이력](../../CHANGELOG.md) · [검수 판정](../review-notes.md) · [후속](../backlog.md) | 의미 있는 변경·근거·미확인 |

## 보존 범위

KIS 공개 원본 예제·legacy·upstream MCP·strategy_builder는 제거됐다. backtester 자체 `kis_mcp`와 전략 템플릿·LEAN은 유지한다. 과거 경로를 복구하라는 지침으로 보존 문서를 해석하지 않는다.

`docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md`는 운영 계획이 아니라 `test_intraday_document_*`의 추적성 fixture다. 과거 검수·cutover 문안은 당시 근거를 보존한다. 완료 작업의 원시 로그는 Git 제외 jobs 산출물에 두고 핵심 판정·후속만 상시 문서에 기록한다.

— Codx (BT-P4, 2026-10-25)
