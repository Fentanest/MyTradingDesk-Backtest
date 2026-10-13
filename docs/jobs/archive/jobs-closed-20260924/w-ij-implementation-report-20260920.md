# W-IJ 구현 보고 — N14-I 표시용 추정·재계산 기한 + N14-J 현재가 방향 · 2026-09-21

## 작업 기준과 제출

- 작업 공간/브랜치: `/home/better0101/projects/mytradingdesk/.worktrees/w-ij` / `w-ij`
- 기준: `929f4836`에서 worktree 생성 뒤 W-B 최종 `6b6164f6`을 `--no-ff` 병합한 `246e414b`
- 병합 충돌: 없음
- 제출 커밋: `f7069f968bdb4f69803efc5746419c591443dd79` (`포트폴리오 추정 재계산과 현재가 방향을 바로잡는다`)
- 제출 tree: `400bffce862046e948f732bf2c37217fcd1940fa`
- push/main 통합/배포: 미실행
- `docs/jobs/**`는 커밋하지 않았고, `.env`를 읽거나 수정하지 않았다. 운영 API·브로커·계좌·저장소에는 쓰지 않았다.

## 구현

1. `apps/open-trading-api/api-gateway-go/handlers/pricing.go:74-145,370-570,671-884`
   - 요청 `valuation_basis=strict|display`, 가격 증거 `quoted_at|null`, `price_date`, `source`, `observed_at`, `axis`, `day_change_direction`을 추가했다.
   - 응답에 `valuation_basis`, `next_revaluation_at`, `recalc_identity`, 비용 입력까지 묶은 `valuation_generation`과 행별 증거를 추가했다.
   - display는 `daily_close`/`feed_snapshot`과 최후의 `holding_snapshot`을 표시 전용으로 사용하고, 시각·거래일 증거가 모두 없으면 `price_time_unknown`으로 계산을 막는다. strict의 실제 `ProjectionAsOf` 요구와 stale 판정은 유지했다.
   - 요청마다 W-G generation을 한 번만 Acquire하고 반환 시 release하며 handle 내부 refresh/settings만 사용한다.
   - 국장은 공용 domestic session contract, 미장은 `ussession.Windows`/`ussession.At`에서 축별 다음 상태 전환을 계산한다. 서버 로컬 TZ나 브라우저 달력을 사용하지 않는다.
2. `apps/open-trading-api/api-gateway-go/pricing/resolver.go:34-39,98-117,239-313`
   - display civil `PriceDateBasis`를 추가하되 strict timestamp 요구는 유지했다.
   - 비용 row 적용일, 관측 비용 TTL의 첫 무효 나노초, 관측 수수료 종료 다음 날 중 가장 이른 시각을 재계산 기한으로 반환한다.
3. `apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/portfolio-revaluation-scheduler.ts:16-112`, `PortfolioPanel.tsx:146-270`
   - 1초 projection `setInterval`을 제거하고 입력 identity 변화와 서버 `next_revaluation_at`만 wake-up으로 쓰는 스케줄러를 연결했다.
   - 이전 요청 abort, generation/identity 기반 늦은 응답 폐기, 같은 turn 만료+입력 변화 coalescing, 단일 만료 timer를 적용했다. 서버 나노초 기한은 브라우저가 조기 실행하지 않도록 다음 표현 가능 밀리초로 올림한다.
   - W-B 인계에 따라 NAS 서버 권위를 가져와 `useQuoteOnlyStream`에 `usAuthority`를 전달한다. 권위가 없을 때 브라우저 시계로 미장 축을 확정하지 않는다.
4. `apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/projection-state.ts:36-83`, `PortfolioPanel.tsx:261-390`
   - 현재가 셀만 W-B normalized change를 우선하고 서버 방향을 fallback으로 사용한다. 방향 미확인은 중립이다.
   - 평가액·평가손익·수익률은 기존 매입 기준 부호를 유지한다.
   - `추정 · 종가 (거래일) · 출처`, `추정 · 마지막 체결 (시각) · 출처`와 `현재가 · 전일 종가 대비`를 표시한다.
5. `apps/open-trading-api/strategy_builder/frontend/src/lib/api/pricing.ts:85-182`, `portfolio-contract.ts:42-48`, `tests/fixtures/n13-stage3/projection-v2.json`
   - 확장 DTO를 운반·엄격 디코딩하고 실제 Go HTTP golden을 갱신했다. versionless 구 projection 테스트는 새 v2 필드를 제거한 실제 구형 shape을 합성하도록 고쳤다.
6. 테스트
   - Go `handlers/n14_i_projection_test.go:46-137`: date-only display, `price_time_unknown`, strict 불변, TTL 첫 무효 시각, 공용 미장 DST 전환, 비용 갱신 generation 변경.
   - 프런트 scheduler 3종과 J 반례 3종(다른 열 class의 exact object snapshot 포함).
   - `tests/e2e/specs/n14-ij-portfolio.spec.ts:14-118`: 폐장 공식 종가 추정 문구, 현재가/다른 열 색 분리, 수렴 뒤 2.2초 추가 projection 요청 0건, 장치별 캡처.

## 검사

모든 아래 원로그 첫 줄은 제출 SHA `f7069f968bdb4f69803efc5746419c591443dd79`다.

| 검사 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| Go N14-I 4 TZ | `TZ=<UTC\|Asia/Seoul\|America/New_York\|America/Los_Angeles> GOCACHE=/tmp/mtd-w-ij-go-cache go test -p 1 ./handlers -run '^TestN14I' -count=1 -v` | 6 × 4 = 24 | 0 | `/tmp/w-ij-go-4tz.log` |
| 프런트 N14 I/J 단위 | `node --import tsx --test .../portfolio-revaluation-scheduler.test.ts .../portfolio-current-price-direction.test.ts` | 6 | 0 | `/tmp/w-ij-frontend-unit.log` |
| 프런트 전체 단위 | `npm test` | 674 | 0 | `/tmp/w-ij-frontend-all.log` |
| TypeScript | `tsc --noEmit` | 1 project | 0 | `/tmp/w-ij-tsc.log` |
| 변경 프런트 ESLint | `eslint <W-IJ 변경 TS/TSX 8파일>` | 8 files | 0 | `/tmp/w-ij-eslint.log` |
| projection 실제 HTTP golden | `GOCACHE=/tmp/mtd-w-ij-go-cache go test ./handlers -run '^TestN13U8ProjectionV2GoldenActualHTTP$' -count=1 -v` | 1 | 0 | `/tmp/w-ij-golden.log` |
| E2E desktop+mobile | commit/tree 고정 `playwright test -c playwright.n13.config.ts --grep 'N14 (I\|J)' --workers=1` | 2 | 0 | `/tmp/w-ij-e2e.log` |
| 제출 diff/status | `git diff HEAD^ HEAD --check && git status --short && git branch --show-current` | 1 commit | 0, clean `w-ij` | `/tmp/w-ij-git.log` |
| 전체 Go 두 패키지(참고) | `GOCACHE=/tmp/mtd-w-ij-go-cache go test ./pricing ./handlers` | pricing pass, handlers 2 fail | 1 | `/tmp/w-ij-go-packages.log` |
| 전체 프런트 ESLint(참고) | `npm run lint` | 25 diagnostics | 1 | `/tmp/w-ij-eslint-all.log` |

전체 Go 참고 실행의 실패는 변경 밖의 기존 두 건이다: `TestN160aProductionR05USColdWarmStale`의 고정 cache key 부재, `TestN13U11Retained3mResponsesShowDateAndLimitDefect`의 archive fixture 파일 부재. 전체 ESLint도 변경 밖 파일의 기존 19 errors/6 warnings이며, W-IJ 변경 8파일 검사는 별도로 exit 0이다. `scripts/validate-all.sh --full`은 병렬 작업 묶음의 최종 통합 단계로 이월한다.

## E2E 증거와 실제 열람

- source proof: commit `f7069f968bdb4f69803efc5746419c591443dd79`, tree `400bffce862046e948f732bf2c37217fcd1940fa`, `/tmp/n13-step1-artifacts-w-ij-f7069f96/candidate-source-proof.json`
- desktop: `/tmp/n13-step1-artifacts-w-ij-f7069f96/screenshots/desktop-chromium/n14-ij-closed-estimate.png`
- mobile: `/tmp/n13-step1-artifacts-w-ij-f7069f96/screenshots/mobile-chromium/n14-ij-closed-estimate.png`
- 장치별 network count: 같은 `screenshots/<project>/n14-ij-network-count.json`; 초기 수렴 2건 뒤 2,200ms 추가 projection 요청 0건(양쪽 동일)
- 격리 카운터: `/tmp/n13-step1-artifacts-w-ij-f7069f96/network-counters.json`; API forward/unexpected/external/broker/order-send 전부 0
- 실제 열람 판정: desktop/mobile 모두 `33.33 USD`, `추정 · 종가 (2026-09-18) · 공식 일봉`이 보인다. 현재가는 하락색, 평가액·평가손익·수익률은 매입 기준 상승색으로 분리됐다. 모바일 카드의 문구와 색도 잘림 없이 확인했다.

## 미확인·이월

- 운영 세션 전환, 실제 브로커 공식 일봉·마지막 체결, 실계좌 데이터는 격리 fixture 밖에서 확인하지 않았다.
- 기존 전체 Go 2건과 전체 ESLint 25개 진단은 W-IJ 소유 파일 밖이라 수정하지 않았다.
- Astra 결과 검수와 Claude 최종 판정, main 통합, push, 배포는 수행하지 않았다.

Codx


## W-IJ-b — 검수 차단 수리

### 작업 기준과 제출

- 작업 공간/브랜치: `/home/better0101/projects/mytradingdesk/.worktrees/w-ij` / `w-ij`
- 기준 커밋: `f7069f968bdb4f69803efc5746419c591443dd79`
- 제출 커밋:
  - `34245f84e4499812bb67506cc5d3ff499dd61851` (`포트폴리오 만료 재평가 근거를 바로잡는다`)
  - `678c2501af865b566b7b36464636c44d0ac17508` (`미장 전일 종가의 확정 근거를 검증한다`)
- 최종 tree: `7d8e61acada5433393c3948c9c1de54faa88698b`
- worktree 최종 상태: clean `w-ij`; push/main 통합/배포는 미실행했다.
- `docs/jobs/**`는 제품 커밋에 포함하지 않았고 `git add -f`를 사용하지 않았다. `.env`를 읽거나 수정하지 않았으며 운영 API·브로커·계좌·저장소 쓰기를 하지 않았다.

### 구현

1. 휴장 달력 기반 재평가 기한과 typed unknown
   - `apps/open-trading-api/api-gateway-go/handlers/projection_display.go:24-310`: KRX·NXT·미장 거래일 달력과 공용 세션 경계를 함께 읽어 실제 축 상태가 바뀌는 첫 시각만 반환한다. 주말·휴장일을 건너뛰며 달력/경계 증거가 없으면 `calendar_unavailable|calendar_unverified|calendar_horizon_exhausted`를 반환한다.
   - `apps/open-trading-api/api-gateway-go/handlers/pricing.go:139-156,400-410,492-518,611-624`: `next_revaluation_state=scheduled|unknown`과 사유를 DTO에 싣고, 달력 미확인 시 시각을 추정하지 않고 `next_revaluation_at=null`로 둔다.
2. 만료 시 서버 원천 재선택과 D1 유지
   - `apps/open-trading-api/api-gateway-go/handlers/pricing.go:85-105,455-535`: display 요청은 축 선택/상태만 받고 계좌별 가격 벡터가 있으면 거부한다. 요청 방향값을 반환 근거로 사용하지 않는다.
   - `apps/open-trading-api/api-gateway-go/handlers/projection_display.go:312-404`: 서버가 달력의 현재 축 상태를 다시 판정한다. 닫힌 축은 `daily_close → feed_snapshot → holding_snapshot`, 열린 축은 `feed_snapshot → holding_snapshot` 순으로 매 요청마다 새로 선택한다.
   - `apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/PortfolioPanel.tsx:220-288`: `valuation_basis=display`, `axis_states`, `pricing_revision_seen`을 보내고 `prices: []`로 옛 snapshot 재전송을 없앴다.
3. 서버 J 전일 확정 종가 근거
   - `apps/open-trading-api/api-gateway-go/handlers/projection_display.go:406-451`: 국장 confirmed-history 캔들스토어와 미장 `origin=store && finality=final` 일봉 중 표시 거래일보다 앞선 최신 종가로 `prev_close`와 방향을 산출한다. 증명 행이 없으면 `prev_close=null`, `day_change_direction=unknown`이다.
   - `apps/open-trading-api/api-gateway-go/handlers/pricing.go:128-135,526-533`와 `apps/open-trading-api/strategy_builder/frontend/src/lib/api/pricing.ts:95-127,179-185`, `portfolio-contract.ts:45-47`: 축 상태·전일 종가·typed 기한을 운반하고 엄격 디코딩한다.
4. 스케줄러 결함과 트리거
   - `apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/portfolio-revaluation-scheduler.ts:16-26,53-70,93-119`: 동일 identity면 기존 batch를 유지하고, 응답 기한으로 재예약하며, 응답 중 이미 만료됐으면 채택 뒤 서버 재선택을 즉시 한 번 큐잉한다.
   - `PortfolioPanel.tsx:247-288`: identity/dependency에 제세금 토글, pricing revision, 보유·평가 generation, quote revision을 포함하고 실제 identity가 바뀐 경우에만 기존 batch를 비운다.
5. 반례·브라우저 검증
   - `apps/open-trading-api/api-gateway-go/handlers/n14_i_projection_test.go:110-299`: 열린→닫힌 원천 재선택, KRX/NXT/미장 휴장 건너뛰기, 달력 부재 unknown, 국장 전일 종가 방향, 미장 store/final 증명과 미증명 unknown을 고정했다.
   - `portfolio-revaluation-scheduler.test.ts:44-159`: 같은 identity 결과 유지, 만료 중 응답 재예약, 제세금/pricing revision 트리거, 만료와 입력 변경의 양방향 순서를 포함한 7건을 고정했다.
   - `tests/e2e/specs/n14-ij-portfolio.spec.ts:14-191`: display 요청의 빈 가격 벡터/축 상태를 확인하고 fixture 전일 종가에서 서버 방향을 산출한다. bootstrap/SSE를 각각 1회로 단언하며 700ms 기한 뒤 재계산 정확히 1회와 추가 1.2초 무반복을 관찰한다.

### 검사

모든 원로그 첫 줄은 최종 제출 SHA `678c2501af865b566b7b36464636c44d0ac17508`이다.

| 검사 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| Go N14-I 4 TZ | `TZ=<UTC\|Asia/Seoul\|America/New_York\|Pacific/Kiritimati> GOCACHE=/tmp/mtd-w-ij-go-cache go test -p 1 ./handlers -run '^TestN14I' -count=1 -v` | 9 × 4 = 36 | 0 | `/tmp/w-ij-b-go-4tz.log` |
| 프런트 스케줄러 반례 | `node --import tsx --test src/components/portfolio/portfolio-revaluation-scheduler.test.ts` | 7 | 0 | `/tmp/w-ij-b-frontend-scheduler.log` |
| 프런트 전체 단위 | `npm test` | 678 | 0 | `/tmp/w-ij-b-frontend-all.log` |
| TypeScript | `tsc --noEmit` | 1 project | 0 (`TSC_EXIT=0`) | `/tmp/w-ij-b-tsc.log` |
| 변경 프런트 ESLint | `eslint PortfolioPanel.tsx portfolio-revaluation-scheduler{,.test}.ts portfolio-contract.ts pricing.ts` | 5 files | 0 (`ESLINT_EXIT=0`) | `/tmp/w-ij-b-eslint.log` |
| projection 실제 HTTP golden | `GOCACHE=/tmp/mtd-w-ij-go-cache go test ./handlers -run '^TestN13U8ProjectionV2GoldenActualHTTP$' -count=1 -v` | 1 | 0 | `/tmp/w-ij-b-golden.log` |
| E2E desktop+mobile | commit/tree 고정 `playwright test -c playwright.n13.config.ts --grep 'N14 I J' --workers=1` | 2 | 0 | `/tmp/w-ij-b-e2e.log` |
| 제출 diff/status | `git diff f7069f96..HEAD --check; git status --short; git branch --show-current` | 2 commits | 0, clean `w-ij` | `/tmp/w-ij-b-git.log` |

### E2E 증거와 실제 열람

- source proof: `/tmp/n13-step1-artifacts-w-ij-b-678c2501/candidate-source-proof.json` — commit `678c2501af865b566b7b36464636c44d0ac17508`, tree `7d8e61acada5433393c3948c9c1de54faa88698b`
- desktop: `/tmp/n13-step1-artifacts-w-ij-b-678c2501/screenshots/desktop-chromium/n14-ij-closed-estimate.png`
- mobile: `/tmp/n13-step1-artifacts-w-ij-b-678c2501/screenshots/mobile-chromium/n14-ij-closed-estimate.png`
- 장치별 계수: 같은 `screenshots/<project>/n14-ij-network-count.json` — bootstrap 1, SSE 1, 짧은 기한 요청 1, 만료 뒤 재계산 1, 이후 1.2초 추가 요청 0(양쪽 동일).
- 격리 카운터: `/tmp/n13-step1-artifacts-w-ij-b-678c2501/network-counters.json` — API forward/unexpected/external/broker/order-send 모두 0.
- 실제 열람: desktop/mobile 모두 `33.33 USD`, `추정 · 종가 (2026-09-18) · 공식 일봉`이 보이고 현재가는 전일 확정 종가 34 대비 하락색이다. 평가액·평가손익·수익률은 기존 매입 기준 상승색을 유지하며 모바일 카드에도 문구/색 잘림이 없다.

### 미확인·이월

- 운영 세션 전환, 실제 운영 휴장 달력 산출물, 실브로커 공식 일봉·마지막 체결, 실계좌 데이터는 격리 fixture 밖에서 확인하지 않았다.
- `scripts/validate-all.sh --full`과 배포 게이트는 병렬 작업 묶음의 최종 통합 단계로 이월한다.
- Astra 결과 검수와 Claude 최종 판정, main 통합, push, 배포는 수행하지 않았다.

Codx

## W-IJ-c — W-B 종가 날짜 조건 보존·설정 저장 재평가 연결

### 작업 기준과 제출

- 작업 공간/브랜치: `/home/better0101/projects/mytradingdesk/.worktrees/w-ij` / `w-ij`
- 기준 커밋: `678c2501af865b566b7b36464636c44d0ac17508`
- 제출 커밋: `62923c3eb3a092f259e2817df06b6fe26141762e` (`종가 날짜와 설정 재평가 연결을 바로잡는다`)
- 제출 tree: `bb527be95aee75bc716ae5e1fcb0fb4323f8dcc0`
- push/main 통합/배포는 미실행했다. `docs/jobs/**`는 제품 커밋에 포함하지 않았고 `git add -f`를 사용하지 않았다. `.env`와 운영 Redis·브로커·실계좌·실주문 경로를 읽거나 쓰지 않았다.

### 구현

1. `apps/open-trading-api/api-gateway-go/handlers/projection_display.go`
   - 닫힌 축의 일봉 선택을 기존 W-B `lastKnownDailyClosePolicy`의 `eligible`·`requireDate` 판정 뒤에만 수행한다. 정책 함수와 DTO는 수정·복제하지 않았다.
   - 당일 거래일 종가가 아직 없으면 전일 일봉을 채택하지 않고 기존 순서대로 `feed_snapshot → holding_snapshot`으로 내려간다.
2. `apps/open-trading-api/api-gateway-go/handlers/n14_i_projection_test.go`
   - 2026-09-18 15:31 KST에 저장소가 9/17 종가 70,500만 가진 경우 HTTP projection이 당일 feed 70,900을 선택하고, 저장소 날짜가 9/18이면 `daily_close` 70,500을 선택하는 두 반례를 추가했다.
   - 기존 종가/방향 fixture는 W-B 정책이 요구하는 KRX·NXT rule-projected 달력 증거와 주말 휴장 증거를 모두 제공하도록 바로잡았다. 제품의 W-B 정책은 바꾸지 않았다.
3. `pricing-revision-sync.ts`, `PricingSettingsPanel.tsx`, `PortfolioPanel.tsx`
   - 설정 mutation 성공 직후 서버가 반환한 revision을 localStorage(다른 탭)와 CustomEvent(같은 문서)에 게시한다. 저장소 쓰기 실패가 같은 문서 통지를 막거나 성공한 서버 저장을 실패로 표시하지 않는다. 설정 재조회가 실패해도 mutation 성공 revision은 이미 전달된다.
   - 열린 PortfolioPanel은 revision을 scheduler identity에 반영한다. 같은 revision 재통지는 요청을 만들지 않으며, 요청 중 더 새 revision이 도착하면 늦은 projection 응답이 이를 되돌리지 않는다.
4. 테스트
   - `pricing-revision-sync.test.ts`: 같은 문서/다른 탭 전달, storage 실패, 구독 해제, publisher→subscriber→실제 scheduler 재계산 정확히 1회, 늦은 응답 revision 역행 방지를 6건으로 고정했다.
   - `n14-ij-portfolio.spec.ts`: 두 번째 설정 탭의 실제 입력·저장 버튼과 mock challenge/mutation 성공을 거쳐 열린 PortfolioPanel의 만료 전 재계산 1회, 응답 revision 일치, 이후 1.2초 추가 요청 0을 desktop/mobile에서 확인한다. 전역 mutation guard는 완화하지 않았다.

### 검사

모든 최종 원로그 첫 줄은 제출 SHA `62923c3eb3a092f259e2817df06b6fe26141762e`와 명령·실제 선택 수·exit를 기록한다.
E2E는 `/home/better0101/projects/mytradingdesk/.worktrees/w-ij/tests/e2e`에서 실행했으며 전체 환경·옵션은 아래 명령과 각 원로그 첫 줄에 동일하게 남겼다.

| 검사 | 명령 | 대상 SHA | 선택 수 | exit | 원로그 |
|---|---|---|---:|---:|---|
| Go N14-I 4 TZ | `TZ=<UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati> GOCACHE=/tmp/mtd-w-ij-go-cache go test -p 1 ./handlers -run '^TestN14I' -count=1 -v` | `62923c3e` | 10 × 4 = 40 | 0 | `/tmp/w-ij-c-go-4tz.log` |
| Go N14-B 회귀 | `GOCACHE=/tmp/mtd-w-ij-go-cache go test -p 1 ./handlers -run '^TestN14B' -count=1 -v` | `62923c3e` | 8 | 0 | `/tmp/w-ij-c-go-n14b.log` |
| revision·scheduler 단위 | `tsx --test pricing-revision-sync.test.ts portfolio-revaluation-scheduler.test.ts` | `62923c3e` | 13 | 0 | `/tmp/w-ij-c-frontend-focused.log` |
| 프런트 전체 단위 | `npm test` | `62923c3e` | 684 | 0 | `/tmp/w-ij-c-frontend-all.log` |
| TypeScript | `tsc --noEmit` | `62923c3e` | 1 project | 0 | `/tmp/w-ij-c-tsc.log` |
| 변경 파일 ESLint | `eslint PortfolioPanel.tsx pricing-revision-sync.ts pricing-revision-sync.test.ts PricingSettingsPanel.tsx` | `62923c3e` | 4 files | 0 | `/tmp/w-ij-c-eslint.log` |
| E2E 선택 확인 | `N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts-w-ij-c-62923c3e WEB_GATEWAY_URL=http://127.0.0.1:18080 N13_SOURCE_PHASE=commit N13_EXPECTED_HEAD=62923c3eb3a092f259e2817df06b6fe26141762e N13_EXPECTED_TREE=bb527be95aee75bc716ae5e1fcb0fb4323f8dcc0 playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium --list` | `62923c3e` | 2 | 0 | `/tmp/w-ij-c-e2e-list.log` |
| E2E desktop+mobile | `N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts-w-ij-c-62923c3e WEB_GATEWAY_URL=http://127.0.0.1:18080 N13_SOURCE_PHASE=commit N13_EXPECTED_HEAD=62923c3eb3a092f259e2817df06b6fe26141762e N13_EXPECTED_TREE=bb527be95aee75bc716ae5e1fcb0fb4323f8dcc0 playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium --workers=1` | `62923c3e` | 2 | 0 | `/tmp/w-ij-c-e2e.log` |
| 제출 diff/status | `git diff 678c2501..HEAD --check; git status --short --branch; git log -1` | `62923c3e` | 1 commit | 0 | `/tmp/w-ij-c-git.log` |

### E2E 증거

- source proof: `/tmp/n13-step1-artifacts-w-ij-c-62923c3e/candidate-source-proof.json` — commit `62923c3eb3a092f259e2817df06b6fe26141762e`, tree `bb527be95aee75bc716ae5e1fcb0fb4323f8dcc0`
- desktop/mobile 캡처: `/tmp/n13-step1-artifacts-w-ij-c-62923c3e/screenshots/<desktop-chromium|mobile-chromium>/n14-ij-closed-estimate.png`; 부모 세션이 두 캡처를 실제 열람해 양쪽 모두 `33.33 USD`가 하락색이고 `추정 · 종가 (2026-09-18) · 공식 일봉` 문구가 표시되며, 평가액·평가손익·수익률은 기존 상승색을 유지함을 확인했다.
- 장치별 계수: 같은 디렉터리의 `n14-ij-network-count.json` — 짧은 만료 재계산 1, 설정 저장 뒤 재계산 1, 이후 1.2초 추가 요청 0.
- 격리 카운터: API forward/unexpected/external/broker/order-send/denied mutation 모두 0.

### 실패·이월·미확인

- 첫 4 TZ 실행은 기존 `TestN14IDisplayServerReselectsClosedDailyCloseAndDerivesDirection` fixture의 KRX 단일 confirmed 달력 때문에 W-B 정책상 unknown이 되어 실패했다. 제품 기대값이나 정책을 낮추지 않고 KRX·NXT rule-projected/휴장 증거를 보완했다. 실패 원로그는 `/tmp/w-ij-c-go-4tz-failed-780ccd02.log`, 최종 재실행은 통과했다.
- 초기 프런트 탐색 실행은 worktree 의존성 부재(`tsx` 없음)와 잘못된 절대 실행 방식의 module resolution 실패였으며 당시 원로그를 지정 경로에 보존하지 못했다. 이후 기존 설치본만 임시 링크해 최종 로그를 새로 생성했고 링크는 모두 제거했다.
- E2E 준비 중 artifact 경로 규칙 위반과 backtester 의존성 부재 실패는 `/tmp/w-ij-c-e2e-failed-artifact-path-b577ef08.log`, `/tmp/w-ij-c-e2e-failed-backtester-deps-b577ef08.log`에 보존했다. 18082 포트 불일치 중단은 `/tmp/w-ij-c-e2e-interrupted-port-mismatch-b577ef08.log`에 보존했다. mock 하위 URL 미소유 실패의 원로그는 최종 로그로 교체되어 별도 보존하지 못했으며, 증거는 `/tmp/n13-step1-artifacts-w-ij-c-b577ef08-r3/network-tests/`와 trace에 남아 있다. 정확한 하위 route만 추가한 뒤 전역 차단 0으로 통과했다.
- 운영 데이터·실브로커·실계좌, 실제 브라우저 다중 탭 외부 환경은 격리 fixture 밖이라 확인하지 않았다.
- `bash scripts/validate-all.sh --full`은 작업지시서와 기존 검토에 따라 병렬 작업 묶음의 최종 통합 후보 단계로 이월한다. Astra 결과 검수와 Claude 최종 판정, main 통합, push, 배포는 미실행이다.

Codx


## W-IJ-d — 설정 저장 통지와 batch 집계 revision 분리

### 기준·판단·수정

- 요청 모드 `plan-and-implement`, 구현 허가 있음. `/home/better0101/projects/mytradingdesk/.worktrees/w-ij`, 브랜치 `w-ij`, 기준 `62923c3eb3a092f259e2817df06b6fe26141762e`의 clean 상태에서 마지막 W-IJ-d만 수행했다. 제품 구현·검사·커밋은 지정 `gpt-5.6-sol`이 수행했다. 부모 세션은 원문·증거 대조와 이 절 취합을 수행했다.
- `PROJECT_RULES.md`, `AGENTS.md`, 지시서 및 companion의 Astra `task-mua3h134-us4epg` 원문을 확인했다. 원문 보존: `/tmp/w-ij-d-astra-original.txt`. 열린 execution 지시서에서 W-B/W-N18S/W-N10P도 PortfolioPanel을 W-IJ 소유로 명시하여 충돌은 없었다.
- Astra 소견과 지시서 사이 해석 차이는 없다. 실제 `handlers/pricing.go:600`은 계좌가 하나인 accounts batch도 revision map 해시를 반환하고, mutation `:981`은 계좌별 revision을 반환한다. 종전 PortfolioPanel은 두 값을 같은 state/identity로 채택하여 저장 뒤 재요청을 만들었다.
- `PortfolioPanel.tsx`: 저장 통지마다 `pricingChangeSequence`만 증가시킨다. batch 응답의 `pricing_revision`은 별도 `batchPricingRevision`으로 채택하여 표시와 다음 요청의 `pricing_revision_seen`에만 사용한다.
- `portfolio-revaluation-scheduler.ts`: identity에 통지 sequence를 포함하고 요청의 `pricing_revision_seen`은 제외한다. 집계 응답 채택은 같은 변경의 두 번째 요청을 만들지 않으며, 기존 scheduler의 abort/generation·만료·늦은 응답 폐기 동작을 유지한다.
- `pricing-revision-sync.ts`: account revision은 변경 통지임을 헤더에 명시하고, account/batch revision을 비교하던 helper를 제거했다. 기존 localStorage/CustomEvent 배선은 유지했다.
- `pricing-revision-sync.test.ts`, `portfolio-revaluation-scheduler.test.ts`: 실제 publisher/subscriber·identity·scheduler와 account revision map의 SHA-256 응답으로 저장당 1회, 연속 저장 2회에서 2회 및 마지막 응답 채택/늦은 첫 응답 폐기를 검증한다. 응답 집계값만 바뀌면 identity가 유지되는 반례도 포함한다. 별도 React 렌더 단위 대신 실제 PortfolioPanel 연결은 아래 브라우저 E2E로 확인했다.
- `tests/e2e/specs/n14-ij-portfolio.spec.ts`: 요청 revision echo를 제거했다. mutation은 `account-revision-N`, batch 응답은 `SHA256(JSON.stringify({account_ref: account_revision}))`으로 만들어 실제 집계 규칙을 반영한다. 설정 탭의 실제 입력·저장을 두 번 수행하며 이전 batch revision 요청/새 batch revision 응답과 요청 횟수를 직접 단언한다.
- 변경은 제품·테스트 6파일이다. 서버 계약은 변경하지 않았으므로 additive 확장도 필요하지 않았다. W-IJ-c 종가 날짜 정책, W-IJ-b 달력·서버 J, strict 경로는 무변경이다. 주 공간은 이 보고서만 추가 작성했고 `.env` 열람·수정·출력, 운영 Redis/브로커 연결/실주문, push/main 통합/배포는 하지 않았다. `docs/jobs/**` 및 보고서는 커밋하지 않았다.

### 브라우저 직접 증거·실제 열람

최종 artifact root는 `/tmp/n13-step1-artifacts/w-ij-d-final-9687`이다. `candidate-source-proof.json`의 staged HEAD `62923c3e…`, tree `9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f`는 최종 커밋 tree와 같다. 장치별 출력 디렉터리를 분리했고 이전 실행 artifact를 덮어쓰지 않았다.

| 관찰 | desktop | mobile |
|---|---:|---:|
| bootstrap / SSE | 1 / 1 | 1 / 1 |
| 짧은 만료 뒤 추가 projection | 1 | 1 |
| 설정 저장 1회 뒤 추가 projection | 1 | 1 |
| 설정 저장 2회 뒤 누적 추가 projection | 2 | 2 |
| 응답 뒤 1,200ms 관찰 중 추가 요청 | 0 | 0 |

- 네트워크 원본: `/tmp/n13-step1-artifacts/w-ij-d-final-9687/screenshots/desktop-chromium/n14-ij-network-count.json`, `/tmp/n13-step1-artifacts/w-ij-d-final-9687/screenshots/mobile-chromium/n14-ij-network-count.json`.
- 저장 1의 요청/응답은 각각 `5f52f3ee…` / `6953599a…`, 저장 2는 `6953599a…` / `816b71d1…`로 다르다. fixture는 요청값을 반환하지 않고 저장 상태에서 새 집계 해시를 계산한다.
- `/tmp/n13-step1-artifacts/w-ij-d-final-9687/network-counters.json`: API forward/unexpected/external/broker/order-send 모두 0, denied 목록 없음.
- desktop 캡처: `/tmp/n13-step1-artifacts/w-ij-d-final-9687/screenshots/desktop-chromium/n14-ij-closed-estimate.png` — **구현 Sol 및 부모 실제 열람 완료**.
- mobile 캡처: `/tmp/n13-step1-artifacts/w-ij-d-final-9687/screenshots/mobile-chromium/n14-ij-closed-estimate.png` — **구현 Sol 및 부모 실제 열람 완료**.
- 두 화면에서 `33.33 USD` 현재가는 하락색, `추정 · 종가 (2026-09-18) · 공식 일봉`은 표시되며 평가액/평가손익/미실현 수익률은 상승색을 유지한다.
- 중간 d7e0 캡처도 부모가 실제 열람했다: `/tmp/n13-step1-artifacts/w-ij-d-final-d7e0/screenshots/desktop-chromium/n14-ij-closed-estimate.png`, `/tmp/n13-step1-artifacts/w-ij-d-final-d7e0/screenshots/mobile-chromium/n14-ij-closed-estimate.png`. 최종 판정 근거는 위 9687 캡처다.

### 실패·복구와 대상 식별

- 최초 직접 loader 실행은 discovery 전에 실패(exit 7, 0건). 이어 잘못된 의존성 링크로 npm 실행이 73파일 loader 오류(exit 1)로 실패했다. 통과로 세지 않았다. 이후 기존 설치본을 임시 연결하고 최종 검사를 실행했으며 임시 링크는 제거했다.
- 초기 E2E는 backtester frontend `node_modules/.bin/next` 부재로 webServer 시작 전에 실패했다(exit 1, 선택 2건/실행 0건). 원인 원문은 `/tmp/n13-step1-artifacts/w-ij-d-final/server-error.log`, 실행 로그는 아래 표에 있다. 기존 설치본 연결 후 새 artifact root에서 통과했다.
- 초기 탐색 결과의 일부 원로그는 즉시 파일로 보존하지 못했다. 이후 Codex rollout JSONL의 실제 `CommandExecution.aggregated_output`에서 **원출력을 그대로 복구**했고 각 헤더에 `tool-output recovered`와 ordinal을 기록했다. tsc/ESLint 탐색 명령은 원래 stdout/stderr 0 bytes이며 이 사실을 헤더에 남겼다. 재실행 출력으로 과거 실패를 대체하지 않았다.
- 초기 관련 단위 건수는 원출력 기준 **11건**이다. 중간 진행 보고의 12건 표기를 바로잡는다. 초기 탐색 후보의 미커밋 tree는 기록되지 않아 최종 통과 증거로 재사용하지 않는다.
- 관련 단위 14건은 staged tree `d7e0d84b…`에서 실행했다. 이후 차이는 E2E fixture 파일 하나뿐이므로 해당 단위 결과를 재사용한다. 전체 단위 685건과 최종 E2E는 최종 tree `9687d6b…`에서 새 실행했다. 로그 SHA를 실행 후 최종 SHA로 소급 치환하지 않고 HEAD+tree와 최종 커밋의 관계를 보존했다.

### 최종 커밋·검사 결과 요약 표

최종 커밋: **`fdb56927ff4fe7772800ba451515de35e48afd4d`** (`설정 저장과 배치 리비전 역할을 분리한다`). 최종 tree: `9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f`. 부모: `62923c3eb3a092f259e2817df06b6fe26141762e`. 브랜치 `w-ij`, worktree clean.

단위/tsc/ESLint/npm 명령의 작업 경로는 `/home/better0101/projects/mytradingdesk/.worktrees/w-ij/apps/open-trading-api/strategy_builder/frontend`이다. 표의 단위 파일 basename은 `src/components/portfolio/` 아래 파일을 가리킨다. E2E 작업 경로는 `/home/better0101/projects/mytradingdesk/.worktrees/w-ij/tests/e2e`이다.

최종 E2E 전체 환경·명령(선택 확인은 끝에 `--list` 추가):

```bash
N13_SOURCE_PHASE=staged N13_EXPECTED_HEAD=62923c3eb3a092f259e2817df06b6fe26141762e N13_EXPECTED_TREE=9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts/w-ij-d-final-9687 WEB_GATEWAY_URL=http://127.0.0.1:18080 ./node_modules/.bin/playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium
```

검사 로그 첫 줄의 대상·명령·선택 수·exit를 아래에 취합했다. `--list`는 선택 확인이며 실행 통과가 아니다.

| 검사명 | 명령 | 대상 | 선택 건수 | exit | 로그 절대경로 |
|---|---|---|---:|---:|---|
| 관련 단위(재사용) | `node --import /home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs --test --experimental-test-isolation=none pricing-revision-sync.test.ts portfolio-revaluation-scheduler.test.ts` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:d7e0d84b8dfa1b7e4f554e3514f16364b149b331` | 14 | 0 | `/tmp/w-ij-d-frontend-unit.log` |
| 최종 프런트 전체 단위 | `npm test` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f` | 685 | 0 | `/tmp/w-ij-d-frontend-all.log` |
| TypeScript | `./node_modules/.bin/tsc --noEmit` | `commit:fdb56927ff4fe7772800ba451515de35e48afd4d tree:9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f` | 1 project | 0 | `/tmp/w-ij-d-tsc.log` |
| 변경 파일 ESLint | `./node_modules/.bin/eslint src/components/portfolio/PortfolioPanel.tsx src/components/portfolio/portfolio-revaluation-scheduler.ts src/components/portfolio/portfolio-revaluation-scheduler.test.ts src/components/portfolio/pricing-revision-sync.ts src/components/portfolio/pricing-revision-sync.test.ts` | `commit:fdb56927ff4fe7772800ba451515de35e48afd4d tree:9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f` | 5 files | 0 | `/tmp/w-ij-d-eslint.log` |
| 최종 E2E 선택 | `playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium --list` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f` | 2 | 0 | `/tmp/w-ij-d-e2e-list-hash.log` |
| 최종 E2E 실행 | `playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:9687d6b31f4e1f10cad29c7967e2ec87c5a57d6f` | 2 | 0 | `/tmp/w-ij-d-e2e-hash.log` |
| 초기 loader 실패 | `node --import ./node_modules/tsx/dist/loader.mjs --test --experimental-test-isolation=none pricing-revision-sync.test.ts portfolio-revaluation-scheduler.test.ts` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e pre-stage-worktree-tree=unrecorded` | 0 (loader failed before discovery) | 7 | `/tmp/w-ij-d-frontend-direct-loader-failure.log` |
| 초기 npm loader 실패 | `ln dependency symlinks from frontend cwd; npm test -- --test-name-pattern='N14 I\|설정 저장\|storage\|batch aggregate' && npm run typecheck --if-present` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e pre-stage-worktree-tree=unrecorded` | 73 files | 1 | `/tmp/w-ij-d-frontend-initial-loader-failure.log` |
| 초기 단위(복구) | `node --import /home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs --test --experimental-test-isolation=none pricing-revision-sync.test.ts portfolio-revaluation-scheduler.test.ts` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e pre-stage-worktree-tree=unrecorded` | 11 | 0 | `/tmp/w-ij-d-frontend-unit-exploratory.log` |
| 중간 전체 단위(복구) | `npm test -- --test-name-pattern='N14 I\|설정 저장\|storage\|batch aggregate'` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e pre-stage-worktree-tree=unrecorded` | 683 | 0 | `/tmp/w-ij-d-frontend-683-exploratory.log` |
| 중간 tsc/ESLint(복구) | `./node_modules/.bin/tsc --noEmit && ./node_modules/.bin/eslint <5 changed files>` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e pre-stage-worktree-tree=unrecorded` | 1 project + 5 files | 0 | `/tmp/w-ij-d-tsc-eslint-exploratory.log` |
| 중간 단위 | `node --import /home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs --test --experimental-test-isolation=none pricing-revision-sync.test.ts portfolio-revaluation-scheduler.test.ts` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:79b67f9cc2f03f6d006a379e893101e8564233d5` | 13 | 0 | `/tmp/w-ij-d-frontend-unit-preliminary.log` |
| 초기 E2E 선택 | `playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium --list` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:09c45fe6e758402683fff76151302fbe04f35472` | 2 | 0 | `/tmp/w-ij-d-e2e-list.log` |
| 초기 E2E 시작 실패 | `playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:09c45fe6e758402683fff76151302fbe04f35472` | 2 | 1 | `/tmp/w-ij-d-e2e.log` |
| 중간 E2E 선택 | `playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium --list` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:d7e0d84b8dfa1b7e4f554e3514f16364b149b331` | 2 | 0 | `/tmp/w-ij-d-e2e-list-final.log` |
| 중간 E2E 실행 | `playwright test --config=playwright.n13.config.ts specs/n14-ij-portfolio.spec.ts --project=desktop-chromium --project=mobile-chromium` | `HEAD:62923c3eb3a092f259e2817df06b6fe26141762e tree:d7e0d84b8dfa1b7e4f554e3514f16364b149b331` | 2 | 0 | `/tmp/w-ij-d-e2e-prehash.log` |
| 최종 diff·증거·기존 보고 보존 대조 | `python3 /tmp/w-ij-d-evidence-check.py` | `fdb56927ff4fe7772800ba451515de35e48afd4d` | 10 assertion groups | 0 | `/tmp/w-ij-d-evidence-check.log` |

### 미확인·이월

- 초기 탐색 후보의 정확한 미커밋 tree는 미기록이다. 복구 로그는 당시 실패/실행 이력으로만 남기고 최종 소스의 검사 통과 근거로 쓰지 않는다.
- 서버 계약 무변경이므로 W-IJ-d의 조건부 Go `^TestN14I` 4TZ는 **대상 아님**이다. 별도 Go 실행이나 운영 데이터 검증으로 확대하지 않았다.
- `bash scripts/validate-all.sh --full`은 병렬 묶음의 **최종 통합 후보 단계로 이월**한다(PROJECT_RULES 및 Astra 원문에 명시). 이 브랜치의 통과를 통합 후보의 전체 통과로 간주하지 않는다.
- 운영 데이터·실제 브로커·실계좌·실주문 및 fixture 밖 실행은 확인하지 않았다. 새 Astra 결과 검수·Claude 최종 판정, main 통합, push, 배포는 수행하지 않았다.

Codx
