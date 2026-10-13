# Live Write Validation Boundary

작성일: 2026-05-24

이 문서는 통합 `workspace-ui`, 격리 `watch-bot-live-ui`, 백테스터의 브라우저 E2E와 실브리지 검증에서
무엇을 자동화하고, 무엇을 의도적으로 자동화하지 않는지 경계를 고정한다.

핵심 원칙은 단순하다.

- 실서비스 브리지와 읽기 전용 계좌/주문 조회는 실제 same-origin 경로로 자동 검증한다.
- 주문 제출/정정/취소 같은 write 경로의 UI lifecycle은 mock 응답으로 자동 검증한다.
- 실계좌/실주문 write 자동화는 기본 CI·회귀 범위에 넣지 않는다.

이 경계는 “검증이 부족해서 포기”가 아니라, 실제 계좌 상태 변화와 주문 체결을
자동 테스트가 만들어내지 않도록 하기 위한 안전 장치다.

---

## 1. 자동 검증 범위

### 1.1 실브리지 + 실서비스 자동 검증

아래 항목은 실제 서비스에 브라우저가 same-origin으로 붙어 자동 검증한다.

- `8080` 아래 `/trading`, `/backtest`, `/watch-live` 핵심 진입 동선
- `api-gateway` same-origin bridge
- `context-service` same-origin bundle/panel/source diagnostics
- `TradingAgents` health / 보고서 lookup / HTML / DOCX fetch
- 국장 데스크 국내 계좌 read-only 조회
  - `/api/domestic-stock/account/info`
  - `/api/domestic-stock/account/holdings`
  - `/api/domestic-stock/order/pending`
- 미장 데스크 해외 계좌 read-only 조회
  - `/api/overseas-stock/account/inquire-balance`
  - `/api/overseas-stock/account/inquire-nccs`
- `/backtest` 실제 `QuantConnect Lean` 실행
  - run
  - reload / reconnect
  - result recovery
  - 실제 복수 종목 조합 거래내역

### 1.2 mock write lifecycle 자동 검증

아래 항목은 실제 UI 흐름을 브라우저에서 끝까지 태우되, write 응답만 mock으로 고정한다.

- 국장 데스크
  - 국내 주문·미체결 정정 success/reject 계약
- 미장 데스크
  - 예약 취소 success / reject
  - 미체결 취소 success / reject
  - 신규 주문 success / reject
  - 부분 체결 주문 정정 success / reject
- `/backtest`
  - 실패 후 재시도 success
  - reload 후 reconnect
  - 복수 종목 run payload 유지

이 조합의 목적은 다음 둘을 동시에 만족하는 것이다.

1. UI, 상태관리, same-origin API wiring, typed 허브 갱신은 실제 경로로 검증한다.
2. 실계좌 주문을 자동으로 발생시키지 않는다.

---

## 2. 자동화에서 의도적으로 제외하는 항목

기본 자동 회귀 범위에서는 아래를 제외한다.

- 실제 국내 주문 제출
- 실제 해외 주문 제출
- 실제 국내 주문 정정/취소
- 실제 해외 주문 정정/취소
- 실계좌 체결 대기 후 장시간 상태 전이
- 실제 보유 수량 증감이 수반되는 lifecycle

이 항목들은 “중요하지 않다”가 아니라,
자동 테스트가 실제 계좌 자산과 주문 상태를 바꾸지 않아야 하기 때문에
기본 회귀 범위에서 제외한다.

---

## 3. 수동 검증이 필요한 경우의 절차

실제 write lifecycle을 확인해야 할 때는 아래 순서를 따른다.

1. 이 문서의 절차와 [브로커별 로컬 명세](/home/better0101/projects/mytradingdesk/docs/broker-apis/README.md)를 먼저 맞춘다.
2. 선택한 브로커와 계좌 프로필을 확인한다. 키움 실계좌에는 자동 실주문 테스트를 하지 않는다.
3. 테스트 전용 소액/저위험 종목만 사용한다.
4. 각 주문 화면의 `dry-run only` 를 먼저 켜고 한 번씩 preflight를 실행해, 실주문 없이 현재 요청 구조와 인증 상태를 먼저 확인한다.
5. `GET /api/ops/deploy-metadata`에서 현재 stack의 `image tag / digest / build date`가 기대한 배포 버전과 맞는지 확인한다.
6. `GET /api/ops/write-audit?stock_code=<종목>&operation=<작업>`에서 현재 ticker와 대상 operation의 최근 기록을 확인한다.
7. 대상 화면의 same-origin bridge health와 runtime profile 이상 여부를 먼저 확인한다.
8. 주문 전 계좌 상태를 스냅샷한다.
9. 신규 주문 / 정정 / 취소를 한 번씩 수행한다.
10. 국장/미장 데스크의 계좌 요약, 포지션, 주문 활동이 함께 갱신되는지 본다.
11. 실패 시 `trace_id`, 구조화 `error_code`, `request/response snapshot`을 `/api/ops/write-audit` 응답에서 함께 수집한다.
12. 테스트 종료 후 잔여 주문과 포지션을 정리한다.

이 절차는 운영자 수동 점검용이다. 기본 자동화 범위에 포함되지 않는다.

---

## 4. 완료 판정에 쓰는 해석

`실브리지/실계좌 lifecycle` 완료는 아래처럼 해석한다.

- 자동화 완료:
  - 실브리지 + read-only live smoke
  - write lifecycle mock E2E
  - 실제 Lean run/reload/reconnect
- 수동 점검 필요:
  - 실계좌 write lifecycle
  - 장시간 체결/보유 상태 전이

즉 “자동 검증이 가능한 안전 범위”와
“실계좌 보호 때문에 수동으로 남겨야 하는 범위”를 분리해 판단한다.

---

## 5. 관련 증거

- [tests/e2e/specs/smoke.desktop.spec.ts](/home/better0101/projects/mytradingdesk/tests/e2e/specs/smoke.desktop.spec.ts)
- [tests/e2e/specs/smoke.mobile.spec.ts](/home/better0101/projects/mytradingdesk/tests/e2e/specs/smoke.mobile.spec.ts)
- [tests/e2e/specs/smoke.shared.ts](/home/better0101/projects/mytradingdesk/tests/e2e/specs/smoke.shared.ts)
- [docs/architecture-invariants.md](/home/better0101/projects/mytradingdesk/docs/architecture-invariants.md)
- [PROJECT_STRUCTURE_AND_SERVICES.md](/home/better0101/projects/mytradingdesk/PROJECT_STRUCTURE_AND_SERVICES.md)
- [apps/open-trading-api/api-gateway-go/handlers/ops.go](/home/better0101/projects/mytradingdesk/apps/open-trading-api/api-gateway-go/handlers/ops.go)
