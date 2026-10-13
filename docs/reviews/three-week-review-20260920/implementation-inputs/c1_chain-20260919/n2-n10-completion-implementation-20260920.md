# N2 §1–§10 구현 및 N10 착수 게이트 판정 — 2026-09-20

## 실행 기준

- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- 기존 index tree: `520d126dc8c11be74cfc0976e5fa2266ccaf3950` (변경하지 않음)
- 선행 N16-C1 구현을 같은 작업 사본에서 인수했다.
- 커밋·push·배포·브로커 호출·실주문·전체 검사는 실행하지 않았다.

## N2 구현

- J/NX/UN 및 미국 daytime/premarket/regular/aftermarket 세션을 정본 계약으로 읽는 `SessionEvaluationContext`를 추가했다.
- ET/DST, 자정 경계, daytime wrap, 휴장/조기폐장을 `KnownOpen`·`KnownClosed`·`Unknown`으로 분리하고 불명 상태는 fail-closed로 처리했다.
- exact-axis 1분/틱 경계 증거, 180초 grace, 동일 경계 재발화 방지, 재기동 후 소급 발화를 금지했다.
- 통합축 내부 공백을 단일가/연속 창으로 분리하고, 축 없는 Redis 분봉을 J/NX/UN으로 재라벨하지 않는다. gateway가 증명한 bus axis가 선택 축과 일치할 때만 소비한다.
- 작업의 `market_session`을 필수화하고 명시적 legacy migration과 rollback/read 호환을 추가했다.
- live·dry-run·backtest가 같은 세션 컨텍스트를 소비한다. D/240m 신호 시각과 세션 경계 시각은 독립 증거를 사용한다.
- 선택 축을 캐시 키·시간창·세션 집계에 전달해 다른 세션 및 legacy cache 재사용을 막았다.
- 기존 N16-C1의 주식 관측창 구현과 typed unavailable 분기를 보존했다. 지수 앵커 정책은 선택하지 않았다.

## 집중 검사

- Rust session evaluation: 6/6 PASS.
- graph session-open exact-axis/grace/재발화 방지: 1/1 PASS.
- 기존 미국 DST expected-slot 회귀: 1/1 PASS.
- contract 계열: 20/20 PASS.
- backtest boundary clock 독립 회귀: 1/1 PASS (`1078 filtered out`).
- `boundary_fixtures`라는 잘못된 필터로 실행된 0건 결과는 증거에서 제외했다.
- 마지막 backtest 실행에는 기존 경고 8건이 있었고 실패는 없었다.

## N10 판정

N10 production 구현은 시작하지 않았다. 다음 네 착수 게이트가 모두 닫혀 있다.

1. 측정/계측 동결 단위와 승인된 입력이 없다.
2. native 60분 mapping resolver와 revision 계약이 확정되지 않았다.
3. 실제 LEAN `Slice`/`OnData` 격리 fixture 및 공급자 실물 대조가 없다.
4. N16-C1·N2·N14-E·N9 intake의 검수 SHA/manifest가 완결되지 않았다.

따라서 N10 코드를 추측 구현하지 않았고, 이 묶음은 N2 본체 구현과 N10 gate audit까지를 완료 범위로 한다.

