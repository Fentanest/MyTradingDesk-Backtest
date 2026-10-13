# N15-A1 완료 보고 — 2026-09-09

## 상태

- 구현·focused 검증 완료.
- 기준 HEAD: `a88be50ce3fa50be499957b72a4113873b5ed73e`.
- 최종 검증 index tree: `12526eaff3b22dffc7f9526d37acff135d469445` (`N13_SOURCE_PHASE=staged`).
- 커밋, CHANGELOG/구조도, 전체 검사, 배포는 통합 담당 root가 수행한다.
- N16/N7 동시 작업과 broker 문서 2개는 보존했고 N15-A1 index tree에 포함하지 않았다.

## 착수 게이트

- `PROJECT_RULES.md`, `AGENTS.md`, 정본 `n15-us-session-candles-plan-20260908.md` §3 A1·§5, 열린 계획 INDEX를 읽었다.
- `cb315fe2..a88be50`은 `CHANGELOG.md`, `docs/backlog.md` 두 문서뿐이며 `apps/`, `scripts/`, Compose 제품 diff는 0임을 확인해 문서-only 재기준화를 적용했다.
- N16-A0가 소유한 `ls-market-feed` 및 N7 표면과 겹치지 않는다.

## 구현 결론

- 공용 `createDeskChartTimeFormatter(market, timeframe)`를 원본 formatter에 추가했다.
  - D/W/M/Y: UTC 거래일 날짜.
  - `Nm`: KR `Asia/Seoul`, US `America/New_York`의 실제 순간.
  - timestamp 보정, UTC offset 가산, BusinessDay 변환은 하지 않는다.
- `DeskChartPanel`의 최초 생성, 테마 재적용, 시장/presentation 재생성, D↔분봉 `applyOptions`에서 `tickMarkFormatter`와 `localization.timeFormatter`를 함께 교체한다.
- 자체 크로스헤어는 같은 formatter ref를 사용한다.
- 공용 원본은 정식 `sync:shared`로 strategy/backtester 생성 사본에 동기화했다. 세 파일 SHA-256은 모두 `fc9b1abebfe6cde659243ba991351dee5d17aa682d54d7db80594c8f51530c94`로 같다.
- 제품에 테스트 전용 날짜 진단 속성을 남기지 않았다.

## 변경 파일

1. `apps/open-trading-api/frontend-shared/src/utils/desk-format.ts`
2. `apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/utils/desk-format.ts`
3. `apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/desk-format.ts`
4. `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/DeskChartPanel.tsx`
5. `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/desk-chart-time-format.test.ts`
6. `tests/e2e/specs/n15-us-session-candles.spec.ts`
7. `tests/e2e/support/n13-server.mjs`

최종 SHA-256 원출력: `/tmp/todo-execution-20260909/n15a1-file-sha256.txt`.
최종 HEAD/tree/index 파일 목록: `/tmp/todo-execution-20260909/n15a1-final-index.txt`.
source publication: `/tmp/todo-execution-20260909/n15a1-source-publication-4.json`.

## 검증

### formatter 단위/TZ 행렬

명령:

```bash
TZ=<zone> node --import tsx --test src/components/markets/shared/desk/desk-chart-time-format.test.ts
```

`UTC`, `Asia/Seoul`, `America/New_York`, `Pacific/Kiritimati` 네 환경에서 각각 5 selected, 5 passed, 0 failed, 0 skipped. KR/US×D/W/M/Y 8 fixture, 분봉 KST/ET, 12월↔1월, 월말, 2026-03-08/11-01 DST, D→3m→W, 생성/theme/주기/crosshair 배선 반례를 포함한다.

원출력: `/tmp/todo-execution-20260909/n15a1-unit-tz-final.log`.

### TypeScript

```bash
npx tsc --noEmit
```

exit 0. 원출력: `/tmp/todo-execution-20260909/n15a1-frontend-tsc-final.log`.

### N13 staged-tree Playwright

최종 명령:

```bash
N13_SOURCE_PHASE=staged \
N13_EXPECTED_HEAD=a88be50ce3fa50be499957b72a4113873b5ed73e \
N13_EXPECTED_TREE=12526eaff3b22dffc7f9526d37acff135d469445 \
N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts/n15a1-12526eaf \
npx playwright test specs/n15-us-session-candles.spec.ts \
  --config playwright.n13.config.ts --grep 'N15 A1'
```

- 선택 2건: desktop 1 + mobile 1.
- 결과: 2 passed, 0 failed, 0 skipped, 총 2.3분.
- 실제 `CanvasRenderingContext2D.fillText`를 페이지 시작 전 가로채되 중복 제거·500문자 상한으로 기록했다.
- desktop/mobile 모두 D/W/M/Y의 TV 축 `4일`, localization 칩 `2026-09-04`, 자체 크로스헤어 `2026-09-04`를 확인했다.
- desktop/mobile 모두 1m TV 축 `09:30`, localization 칩과 자체 크로스헤어 `2026-09-03 09:30`을 확인했다.
- 두 환경 모두 D→W→M→Y→1m→D 양방향 전환을 실제 canvas에서 확인했다.
- desktop은 실제 테마 버튼 전환 뒤 1m의 세 시간 표면을 다시 확인했다.
- mobile은 trusted CDP long-touch로 커스텀 크로스헤어를 열어 확인했다. 제품 원본상 mobile 분기는 `DeskMobileShell`만 받고 테마 버튼은 desktop `DeskLayout` 분기에만 있으므로 모바일 테마 전환 동작은 존재하지 않는다. 정본 A1은 formatter의 테마 재적용 경로를 요구하며 viewport별 테마 컨트롤 신설은 요구하지 않으므로 desktop 실제 전환으로 검증했다. 원본 근거는 `/tmp/todo-execution-20260909/n15a1-mobile-theme-source.txt`에 있다.
- N13 gateway: API forward 0, unexpected 0, external 0, broker 0, order send 0.

최종 원출력: `/tmp/todo-execution-20260909/n15a1-n13-run-4.log`.
후보 source proof: `/tmp/n13-step1-artifacts/n15a1-12526eaf/candidate-source-proof.json`.
네트워크 증거: `/tmp/n13-step1-artifacts/n15a1-12526eaf/network-counters.json`.
최종 통과는 config의 `screenshot: only-on-failure`, `trace/video: retain-on-failure`에 따라 screenshot/trace/video를 만들지 않았다. 1~3차 실패 산출물의 정확한 경로는 `/tmp/todo-execution-20260909/n15a1-browser-artifacts.txt`에 보존했다.

### 실패 이력 보존

- 1차: fixture가 `quotes: []`를 반환해 AAPL 선택 전 실패. `/tmp/todo-execution-20260909/n15a1-n13-run.log`.
- 2차: desktop에서 축 초기 렌더 기록을 검사 전에 지워 tick 문자열을 잃었고, mobile 단순 tap이 long-touch를 열지 못했다. `/tmp/todo-execution-20260909/n15a1-n13-run-2.log`.
- 3차: desktop 통과, mobile은 존재하지 않는 desktop 테마 버튼 selector에서 실패했다. 시간축/crosshair 검증은 그 전까지 통과했다. `/tmp/todo-execution-20260909/n15a1-n13-run-3.log`.
- 실패를 제품 통과로 세지 않았고 매 수리마다 root가 exact 7개만 다시 stage해 새 tree literal을 발행했다.

## 통합 담당 인계

- final full 두 명령, CHANGELOG Codx 항목, 구조도 갱신, 한국어 커밋, 배포 게이트는 root 통합 단계에서 수행해야 한다.
- 배포는 코드 검수 뒤에만 가능하다.
