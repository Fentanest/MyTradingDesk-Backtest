# W-B 구현 보고 — N14-B 프런트 소비 연결 + 공식 종가 우선

- 작업 브랜치: `w-b`
- 기준 커밋: `c778939dfb8b1df48726e69ab40a1d41fd80bd8d`
- 제출 커밋: `39dd3561e584ca8a1d4767291889afd187847683`
- 제출 tree: `b73cb94e591778d779bbffb0bd0708a246ad5b30`
- push/main 통합/배포: 미실행

## 구현 결과

1. `include_stale=true`에서 공유 세션 계약과 달력 판정으로 요청 축의 개폐를 확인한다. 닫힌 KRX/NXT/통합 축은 기존 core 일봉 경로에서 그 축의 확정 종가를 우선하고, 같은 거래일 일봉이 아직 확정되지 않았으면 피드 last-known으로 폴백한다. 열린 축은 피드 동작을 유지한다.
2. 미국 공식 일봉 종가는 `regular` 축에서만 조회한다. `daytime`·`premarket`·`after`에는 정규장 종가를 삽입하지 않는다.
3. 프런트가 명시 축과 `include_stale=true`로 REST bootstrap한 뒤 SSE와 합친다. `quoted_at`, `price_date`, kind, source 기준을 사용하고 observed/durable 복원 시각은 가격 선후 비교에 쓰지 않는다. 세대·종목·축이 다른 응답은 버린다.
4. REST snapshot은 `ts=0` 표시 전용으로 유지한다. 테이프·차트 틱·주문 입력·계좌/포트폴리오 평가에는 승격하지 않는다. SSE 단절 시 마지막 표시를 유지하면서 REST를 다시 bootstrap한다.
5. 데스크톱·모바일에 `종가 (거래일) · 공식 일봉` 또는 `마지막 체결 (시각) · 출처`를 표시한다.

## 서버 응답 계약

- W-B에서 새 JSON key를 추가하지 않았다. 선행 W-R01의 additive 11필드 계약을 그대로 소비·보존했다.
- quote 11필드: `kind`, `market`, `symbol`, `quote_axis`, `price`, `source`, `price_date`, `quoted_at`, `observed_at`, `stale_reason`, `durable_at`.
- W-B에서 추가한 값 의미: 확정 일봉은 `kind=snapshot`, `source=daily_close`, `quoted_at=null`, `stale_reason=official_daily_close`; 피드 복원본은 `source=feed_snapshot`.
- `include_stale` 생략 또는 `false`인 legacy 분기는 수정하지 않았다. `TestN14BAbsentOptionPreservesLegacyUnavailableBranch`가 생략/false의 status와 body 동일성을 확인했다.

## 검사

| 검사 | 선택 수 | 결과 | 원로그/증거 |
|---|---:|---|---|
| Go `^TestN14B`, TZ=`UTC`,`Asia/Seoul`,`America/New_York`,`Pacific/Kiritimati` | 8건 × 4 TZ = 32 | exit 0, 32 pass | `/tmp/w-b-go-4tz.log` |
| 프런트 snapshot 병합 + quote store + 계좌 격리 | 14건(신설 파일 6건 포함) | exit 0, 14 pass | `/tmp/w-b-frontend-merge.log` |
| 프런트 전체 unit | 663 | exit 0, 663 pass, 0 fail/skip | `/tmp/w-b-frontend-full-final.log` |
| TypeScript `tsc --noEmit` | 1 명령 | exit 0 | `/tmp/w-b-tsc-final.log` |
| 대상 ESLint | 10파일 | exit 0, error/warning 0 | `/tmp/w-b-eslint-final.log` |
| N13 Playwright `--grep 'N14 B'` | 2건(desktop 1, mobile 1) | exit 0, 2 pass | `/tmp/w-b-e2e-final-commit.log` |
| commit diff/status | 1 commit | exit 0, `## w-b` clean | `/tmp/w-b-git-final.log` |

- E2E 고정 소스: commit `39dd3561e584ca8a1d4767291889afd187847683`, tree `b73cb94e591778d779bbffb0bd0708a246ad5b30`.
- 후보 source proof: `/tmp/n13-step1-artifacts-w-b-final-commit/candidate-source-proof.json`.
- N13 네트워크: API forward 0, unexpected 0, external 0, broker 0, order send 0. 증거 `/tmp/n13-step1-artifacts-w-b-final-commit/network-counters.json` 및 `network-tests/*.json`.
- 실제 열람 캡처:
  - `/tmp/n13-step1-artifacts-w-b-final-commit/screenshots/desktop-chromium-n14-b.png`
  - `/tmp/n13-step1-artifacts-w-b-final-commit/screenshots/mobile-chromium-n14-b.png`
- 첫 E2E 시도는 worktree backtester `node_modules` 링크 부재로 서버 시작 전 ENOENT(exit 1)였다. 원로그 `/tmp/w-b-e2e.log`. 제품 실패가 아니며 기존 설치 의존성을 읽는 임시 링크를 작업 트리에만 만들고 재실행한 뒤 제거했다.

## 미확인·이월

- 운영 컨테이너·운영 Redis·실브로커·실 core-engine에는 접근하지 않았다. 실제 운영 달력/일봉 응답과 장중 전환은 격리 fixture 밖에서 미확인이다.
- N13 설정의 포트 `18080/13000/13001/13002`는 설정상 분리할 수 없어 다른 브라우저 작업과 겹치지 않게 worker 1로 직렬 실행했다. 산출물 경로는 W-B 전용으로 분리했다.
- `scripts/validate-all.sh --full` 최종 통합 검사는 작업 묶음 통합 단계로 이월한다.
- Astra 결과 검수와 Claude 최종 판정, main 통합, push, 배포는 아직 수행되지 않았다.

Codx

## W-B-b — 검수 차단 수리: 국장 SSE 병합·미장 휴장 bootstrap

- 작업 브랜치/기준: `w-b` / `39dd3561e584ca8a1d4767291889afd187847683`
- 제출 커밋: `4214d5592fd02608f120550c6bd5642b2cb1018d`
- 제출 tree: `fd26b0915c0a0ce547f8e8020c1826b7dca9ddb4`
- push/main 통합/배포: 미실행

### 항목별 구현

1. `kr.ts:1791-1871`, `us.ts:1441-1463`: 국장 원문의 `date`·`trade_time`·`tz=Asia/Seoul`을 엄격히 절대 시각으로 바꾸고, 국장·미장 SSE 모두 실제 normalizer가 원문 체결 시각과 거래일을 `tradeTs`/`tradingDate`로 보존하게 했다. 수신 시각 `frame.ts`는 가격 시각 폴백으로 쓰지 않는다.
2. `useQuoteOnlyStream.ts:108-179,217-249,332-380`: 서버 권위에서 열린/닫힌 축을 명시하고 거래일을 먼저 비교한다. 더 늦은 거래일은 항상 채택하고, 같은 거래일은 열린 축에서 실제 timed 체결, 닫힌 축에서 `daily_close`를 우선한다. 금요일 종가 뒤 월요일 첫 실제 체결은 열린 축으로 전환하며 과거 체결 SSE와 늦게 온 과거 종가는 버린다.
3. `useQuoteOnlyStream.ts:108-137,313-350`, `useDeskLiveData.ts:1138`: 미장 휴장 권위는 표시 전용 `regular` 축을 정확히 한 번 `include_stale=true`로 bootstrap한다. 열린 미장에서는 서버의 현재 `premarket`/`regular`/`after`/`daytime` 축만 사용하므로 정규장 종가가 활성 비정규장 축에 들어가지 않는다.
4. `desk-quote-snapshot-merge.test.ts:131-229`, `useQuoteOnlyStream.test.ts:58-127`, `n14-b-last-known.spec.ts:9-247`: 실제 KR/US normalizer를 거쳐 Astra 반례 3종(금요일 종가→월요일 SSE 채택, 늦은 금요일 종가의 역행 금지, 과거 체결 SSE 무시), 열린/닫힌 축 우선, 축·세대 격리를 검증했다. E2E는 실제 mock EventSource에 체결을 주입해 채택·재연결을 확인하고 미장 휴장 bootstrap 1회를 확인한다.
5. 데스크톱 현재 캡처의 종목명 세로 줄바꿈과 상단 잘림을 기준 `c778939d` fixture 캡처와 육안 대조했다. 기준에도 같은 현상이 있고 W-B-b는 레이아웃 파일을 수정하지 않았으므로 이번 변경의 회귀가 아니라 별도 백로그 후보로 판정해 제품 수정은 하지 않았다.

### 검사

| 검사 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| Go N14-B 4 TZ | `GOCACHE=/tmp/w-b-b-go-cache-final TZ=<UTC\|Asia/Seoul\|America/New_York\|America/Los_Angeles> go test -p 1 ./handlers -run '^TestN14B' -count=1 -v` | 8건 × 4 TZ = 32 | 0 (32 pass) | `/tmp/w-b-b-go-4tz.log` |
| 실제 normalizer 병합 + quote store | `node --import tsx --test src/components/markets/shared/desk/live/desk-quote-snapshot-merge.test.ts src/components/markets/shared/desk/live/useQuoteOnlyStream.test.ts` | 12 | 0 (12 pass) | `/tmp/w-b-b-merge.log` |
| 프런트 전체 unit | `npm test` | 666 | 0 (666 pass, fail/skip 0) | `/tmp/w-b-b-frontend-full.log` |
| TypeScript | `./node_modules/.bin/tsc --noEmit` | 1 명령 | 0 | `/tmp/w-b-b-tsc.log` |
| 대상 ESLint | `./node_modules/.bin/eslint <변경 프런트 6파일>` | 6파일 | 0 (error 0, 기존 warning 1) | `/tmp/w-b-b-eslint.log` |
| E2E 선택 확인 | N13 commit 고정 + `npm test -- --config=playwright.n13.config.ts specs/n14-b-last-known.spec.ts --grep 'N14 B' --list` | 4 | 0 | `/tmp/w-b-b-e2e-list.log` |
| E2E desktop/mobile 직렬 | 위와 동일하되 `--list` 제외, worker 1 | 4 (장치별 2) | 0 (4 pass) | `/tmp/w-b-b-e2e.log` |
| 제출 diff/status | `git diff HEAD^ HEAD --check && git status --short && git branch --show-current` | 1 commit | 0 (`w-b`, clean) | `/tmp/w-b-b-git.log` |

- 모든 최종 로그 첫 줄은 제출 SHA `4214d5592fd02608f120550c6bd5642b2cb1018d`다. E2E는 같은 commit/tree를 config와 서버에서 재검증했다.
- ESLint warning은 `kr.ts:1131`의 기존 미사용 `minuteLabelFromTs`이며 기준 커밋에도 존재한다.
- 환경/작성 중 실패도 숨기지 않고 보존했다: 의존성 링크 전 loader 실패와 초기 기대값 교정 `/tmp/w-b-b-merge-pre.log`, `/tmp/w-b-b-merge-pre2.log`; 잘못된 lint 대상 경로 `/tmp/w-b-b-eslint-pre.log`; E2E fixture 교정 전 `/tmp/w-b-b-e2e-pre.log`, `/tmp/w-b-b-e2e-pre2.log`; 읽기 전용 기본 Go cache와 PATH에 없는 `pnpm` `/tmp/w-b-b-go-4tz-attempt1.log`, `/tmp/w-b-b-tsc-attempt1.log`, `/tmp/w-b-b-eslint-attempt1.log`. 최종 재실행은 위 표와 같다.
- 격리 E2E 네트워크 카운터는 API forward/unexpected/external/broker/order-send 모두 0이다: `/tmp/n13-step1-artifacts-w-b-b-4214d559/network-counters.json`.

### 캡처와 육안 판정

- 국장 desktop: `/tmp/n13-step1-artifacts-w-b-b-4214d559/screenshots/desktop-chromium/n14-b-kr-sse.png`
- 미장 휴장 desktop: `/tmp/n13-step1-artifacts-w-b-b-4214d559/screenshots/desktop-chromium/n14-b-us-closed.png`
- 국장 mobile: `/tmp/n13-step1-artifacts-w-b-b-4214d559/screenshots/mobile-chromium/n14-b-kr-sse.png`
- 미장 휴장 mobile: `/tmp/n13-step1-artifacts-w-b-b-4214d559/screenshots/mobile-chromium/n14-b-us-closed.png`
- 기준 대조: `/tmp/n13-step1-artifacts-w-b-final/screenshots/desktop-chromium-n14-b.png` (manifest head `c778939dfb8b1df48726e69ab40a1d41fd80bd8d`). 기준과 현재 모두 데스크톱 종목명이 세로로 줄바꿈되고 상단이 잘린다. W-B-b 신규 회귀 아님, 백로그 후보다.
- 국장 캡처는 `72,000`, `마지막 체결 (10:00:01) · LS 실시간`; 미장 휴장 캡처는 `249.75`, `종가 (2026-09-18) · 공식 일봉`, `장 마감`을 확인했다.

### 미확인·이월

- 운영 컨테이너·운영 Redis·실브로커·실계좌에는 접근하지 않았다. 실제 운영 장 전환과 운영 데이터 응답은 미확인이다.
- `scripts/validate-all.sh --full` 최종 통합 검사는 작업 묶음 통합 단계로 이월한다.
- Astra 결과 재검수와 Claude 최종 판정, main 통합, push, 배포는 수행하지 않았다.

Codx

## W-B-c — 같은 초 후속 체결 누락 수리

- 작업 브랜치/기준: `w-b` / `4214d5592fd02608f120550c6bd5642b2cb1018d`
- 제출 커밋: `6b6164f657a9d82aab323cd00751fd387c68c8ce`
- 제출 tree: `1f49eec7431159ac27c2e836831c398fe1fd918e`
- push/main 통합/배포: 미실행

### 항목별 구현

1. `useQuoteOnlyStream.ts:155-180`: `quotedAt`이 같은 `live_tick`끼리는 `openQuoteStream`이 보존한 수신 순서에서 후속 프레임을 최신 값으로 채택한다. `quotedAt`이 더 이른 프레임의 역행 거부와 snapshot 대 tick 동률 시 live tick 우선은 유지했다.
2. `useQuoteOnlyStream.ts:222-286,379-402`: 현재 축·양수 가격 검사를 한 곳에 묶고, 현재가 store의 채택 배열과 테이프 소비 배열을 분리했다. 테이프는 store가 역행/중복 여부를 판정하는 것과 무관하게 현재 축의 원문 체결을 배치 순서대로 전부 받는다. effect key·의존성·연결 수는 바꾸지 않았다.
3. `useQuoteOnlyStream.test.ts:38-62,112-157`: fixture의 `tradeTs: price` 결합을 제거했다. 같은 초 72,000→72,100의 후속 현재가 채택과 테이프 2건, 같은 초·같은 가격이지만 수량이 다른 두 체결의 보존을 고정했다. 수정 전 실제 재현은 6건 중 3건 실패(`/tmp/w-b-c-repro-pre.log`, exit 1), 수정 뒤 관련 묶음은 14/14 통과했다.
4. `n14-b-last-known.spec.ts:110-158`: mock EventSource에 `10:00:00` 프레임 72,000·72,100을 연속 주입하고 desktop/mobile에서 현재가 72,100 및 테이프 두 행의 역순 표시(최신 72,100, 이전 72,000)를 확인한다.

### 검사

| 검사 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| 병합·격리 단위 | `node --import tsx --test src/components/markets/shared/desk/live/desk-quote-snapshot-merge.test.ts src/components/markets/shared/desk/live/useQuoteOnlyStream.test.ts` | 14 | 0 (14 pass) | `/tmp/w-b-c-merge.log` |
| 프런트 전체 unit | `npm test` | 668 | 0 (668 pass, fail/skip 0) | `/tmp/w-b-c-frontend-full.log` |
| TypeScript | `./node_modules/.bin/tsc --noEmit` | 1 명령 | 0 | `/tmp/w-b-c-tsc.log` |
| 대상 ESLint | `./node_modules/.bin/eslint src/components/markets/shared/desk/live/useQuoteOnlyStream.ts src/components/markets/shared/desk/live/useQuoteOnlyStream.test.ts` | 2파일 | 0 | `/tmp/w-b-c-eslint.log` |
| E2E 선택 확인 | commit 고정 + `npm test -- --config=playwright.n13.config.ts specs/n14-b-last-known.spec.ts --grep 'N14 B' --list` | 4 | 0 | `/tmp/w-b-c-e2e-list.log` |
| E2E desktop/mobile 직렬 | 위와 동일하되 `--list` 제외, worker 1 | 4 (장치별 2) | 0 (4 pass) | `/tmp/w-b-c-e2e.log` |
| 제출 diff/status | `git diff HEAD^ HEAD --check && git status --short && git branch --show-current` | 1 commit | 0 (`w-b`, clean) | `/tmp/w-b-c-git.log` |

- 최종 로그 첫 줄은 모두 제출 SHA `6b6164f657a9d82aab323cd00751fd387c68c8ce`다.
- E2E source proof는 commit/tree를 각각 `6b6164f657a9d82aab323cd00751fd387c68c8ce` / `1f49eec7431159ac27c2e836831c398fe1fd918e`로 고정했다. 산출물은 `/tmp/n13-step1-artifacts-w-b-c-6b6164f6/`이고 API forward/unexpected/external/broker/order-send는 모두 0이다.
- 첫 재현은 worktree frontend `node_modules` 링크 부재로 loader 전 중단했다(`/tmp/w-b-c-repro-loader-attempt.log`, exit 1). 첫 E2E도 backtester 링크 부재로 서버 시작 전 ENOENT였다(`/tmp/w-b-c-e2e-dev.log`, exit 1). 기존 설치를 읽는 임시 링크만 추가해 staged 후보 4/4(`/tmp/w-b-c-e2e-dev-retry.log`)와 commit 후보 4/4를 확인한 뒤 링크를 모두 제거했다. 패키지 설치와 `.env` 접근은 하지 않았다.

### W-IJ 인계

- `PortfolioPanel.tsx:189`의 미장 `useQuoteOnlyStream` 호출은 `usAuthority`를 전달하지 않는다. 현 계약에서는 미장 축이 `null`이 되어 예상 bootstrap/SSE 시작 횟수 1/1이 0/0이 된다. `PortfolioPanel.tsx`는 W-IJ 소유라 이번 커밋에서 수정하지 않았다. W-IJ가 서버 권위를 전달하고 열린 축/휴장 regular 축에서 각각 연결 1회·bootstrap 1회를 회귀 검사해야 한다.

### 미확인·이월

- 종목명 세로 줄바꿈이 기준 `c778939d`에도 존재한다는 이전 판정은 순수 `git archive c778939d` fixture 캡처로 다시 만들지 않아 **미확인**으로 남긴다. 이번 commit E2E 캡처는 기준 증거로 사용하지 않았다.
- 운영 컨테이너·운영 Redis·실브로커·실계좌에는 접근하지 않았다. 실제 운영 체결 스트림은 미확인이다.
- `scripts/validate-all.sh --full`은 작업 묶음 통합 단계로 이월한다. Astra 결과 재검수와 Claude 최종 판정, main 통합, push, 배포는 수행하지 않았다.

Codx
