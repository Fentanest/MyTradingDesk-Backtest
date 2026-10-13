# W-B 실행 지시 — N14-B 프런트 소비 연결 + 공식 종가 우선 · 2026-09-20

- 정본: 계획 v1.3 §3.2 T-B·§4 W-B(사용자 결정 2026-09-20 "공식 종가 우선" 반영본), N14 정본 §3.3~3.5(`docs/jobs/todo/n14-calendar-liveness-ingest-plan-20260907.md`). 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: W-R01 커밋 뒤(W-N2와 파일 겹침 없음). 기준 HEAD는 호출 메시지에 적는다(W-N2r·W-R01c 커밋 이후).
- 원인: `apps/open-trading-api/api-gateway-go/handlers/market_redis.go:203-222` 축 불일치 시 SSE가 값을 주지 않아 데스크 구독 종목이 "조회 실패"로 남는다. 서버 `include_stale=true` API(`market_redis.go:330-336` → `api-gateway-go/handlers/last_known_prices.go`, DTO 11필드, 축 필수)와 피드 writer는 있고 프런트 사용처 0건.

- **병렬 실행 공간(2026-09-20 밤 지정)**: 주 작업 공간에서는 Sol W-R01d가 검사기·생성물을 수리 중이므로 이 묶음은 별도 worktree에서 작업한다: `git worktree add .worktrees/w-b -b w-b c778939d`(경로는 `.git/info/exclude`로 무시됨). 편집·테스트·커밋은 그 worktree·브랜치 `w-b`에서만. 빌드 산출물·임시 디렉터리·E2E 출력·포트는 작업별로 분리(기존 E2E 설정이 지원하는 환경변수·옵션만 사용, 없는 옵션 발명 금지; 분리 불가한 브라우저 검사는 보고에 적고 통합 단계로 이월). main 통합은 통합 담당이 뒤에 수행한다. 공통 문서(CHANGELOG·review-notes·backlog)는 수정하지 않는다.

## 바꿀 것 (계획 W-B 그대로; 요점)
1. **서버** `apps/open-trading-api/api-gateway-go/handlers/last_known_prices.go`: 요청 축의 세션 상태를 `apps/open-trading-api/contracts/domestic-session-contract.json`·`us-session-contract.json` 기준으로 판정 → **닫힌 축이면 그 축의 확정 일봉 종가**(KRX 축=KRX 일봉, NXT=NXT 일봉, 통합=통합 일봉; 기존 `marketDailyChart`/core-engine `/api/candles/:code` 경로 재사용, 새 저장 없음)를 `kind=snapshot, source=daily_close, price_date=거래일, quoted_at=null`로 우선 반환; 당일 일봉 미확정이면 피드 last-known(`feed_snapshot`); 열린 축은 기존 동작. 미장 프리·애프터·주간 카드에 정규장 종가 삽입 금지(§3.4). `include_stale` 없는 legacy 응답 불변.
2. **프런트**(`apps/open-trading-api/strategy_builder/frontend/`) `src/lib/api/market.ts`(snapshot DTO 디코더·`include_stale=true`+명시 축 요청), `src/components/markets/shared/desk/live/stream.ts`·`useQuoteOnlyStream.ts`(진입 시 REST bootstrap → quote-only store → SSE 병합), 국장/미장 normalizer에 `kind/source/price_date/quoted_at|null/observed_at/stale_reason/durable_at` 보존, 병합 규칙(§3.3: 늦은 `quoted_at` 우선·동률 live_tick·date-only는 `price_date`·세대/축/코드 불일치 병합 금지·`quoted_at=null` snapshot을 tick 배열로 변환 금지; 같은 거래일이면 닫힌 축 daily_close 우선, 열린 축 timed 우선), 소비자 표기 "종가 (거래일)" / "마지막 체결 (시각)" + 출처.
3. 표시 가능한 과거 가격을 거래 입력·주문 허용·완전 capture로 승격하지 않는다.

## 바꾸지 말 것
SSE URL·프로토콜, 워치봇·NPS opt-out, 피드 writer/reader, `PortfolioPanel.tsx`(W-IJ 소유; 훅 시그니처가 바뀌면 최소 호환 유지만).

## 검증
- Go `^TestN14B` 재사용 + 신설(닫힌 KRX 축→KRX 일봉 종가, NXT→NXT 일봉, 통합→통합, 일봉 미확정→feed last-known, 미장 프리 카드에 정규장 종가 0건, 4 TZ).
- 프런트 `desk-quote-snapshot-merge.test.ts` 신설(snapshot→SSE, SSE→늦은 snapshot, 종목/축/세대 변경 뒤 이전 응답 무시, empty/corrupt/unavailable, `quoted_at=null`, 닫힌 축 daily_close > feed_snapshot, 열린 축 live 우선), `tsc`, ESLint.
- E2E `--grep 'N14 (B)'` desktop+mobile 신설: 진입 부트스트랩·종가 표기·재접속. 실제 열람 캡처 경로 기록.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-b-implementation-report-20260920.md`. 이 묶음의 **제품·테스트·설정 파일만** 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).

## 추가 항목 W-B-b — 검수 차단 수리: 국장 SSE 병합·미장 휴장 bootstrap (브랜치 `w-b`, 별도 커밋)

- 배경(Astra `task-mu9wbeau-9cmxbc`, Claude 3렌즈 → **차단 채택**: 월요일 장중에 금요일 종가가 SSE로 갱신되지 않는 반례는 도달 가능하고 핵심 표시 기능 결함): (1) 국장 SSE 어댑터(`desk/live/kr.ts:1815`)가 `tradeTsOf`·`tradingDateOf`를 병합기에 넘기지 않아 병합기(`useQuoteOnlyStream.ts:103`)가 거래일을 빈 문자열, 수신 시각을 `quotedAt`으로 써서 — 금요일 종가 71,100 → 월요일 SSE 72,000이 채택 0건, 늦은 종가가 SSE를 역행 덮어쓰기, 과거 체결 SSE가 수신 시각으로 이김(Astra 메모리 재현 exit 0); (2) 같은 거래일 `daily_close` 우선에 **축 개폐 조건이 없어** 열린 축 timed 우선 미구현(`:125`); (3) 미장 휴장 시 서버 권위 closed → `session=""`(`useDeskController.ts:177`) → 훅이 축 검사에서 반환(`useQuoteOnlyStream.ts:279`) → REST bootstrap 0회(요구사항 미구현); (4) 병합 테스트가 거래일을 직접 채워(`desk-quote-snapshot-merge.test.ts:73`) 실제 normalizer 경로를 검사하지 않고, E2E가 SSE 가격 프레임을 주입하지 않음.
- 바꿀 것: (1) 국장·미장 normalizer가 **원문 체결 시각·거래일**(시장 존으로 판정, PROJECT_RULES 13)을 `quoted_at`·`price_date`로 전달; 수신 시각을 `quoted_at`으로 쓰지 않는다. (2) 병합 규칙에 **축 개폐 상태**(서버 세션 권위) 입력: 열린 축 → timed(늦은 `quoted_at`) 우선·동률 live_tick; 닫힌 축 → 같은 거래일 `daily_close` 우선; 거래일이 다르면 늦은 거래일 우선; 과거 체결 SSE는 `quoted_at` 비교로 채택 안 함. (3) 미장 휴장(권위 closed)에서도 **표시용 종가 REST bootstrap 1회**(`include_stale=true`+명시 축; 세션 UI 없이 서버 권위 축 사용, PROJECT_RULES 15 미장 조항) 후 SSE 병합; 프리·애프터·주간 카드에 정규장 종가 삽입 금지 유지. (4) 테스트: 병합 테스트를 **실제 normalizer 경유**로 바꾸고 Astra 반례 3종(금→월 SSE 채택, 늦은 종가 역행 금지, 과거 체결 SSE 무시) + 열린/닫힌 축 우선 반례; E2E에 SSE 가격 프레임 주입(격리 서버 지원 범위) 또는 불가 시 보고에 범위 명시; Go·병합 로그 첫 줄에 대상 SHA(권고). (5) 캡처의 데스크톱 종목명 세로 줄바꿈·상단 잘림: 기준(c778939d) fixture 캡처와 비교해 이번 변경(`DeskPage.tsx` 15줄)으로 생겼는지 판정 — 생겼으면 수리, 아니면 backlog 후보로 보고.
- 바꾸지 말 것: 서버 규칙(항목 1 통과), legacy 응답, SSE URL·프로토콜, `PortfolioPanel.tsx`.
- 검증: 위 테스트 + Go `^TestN14B` 4TZ·프런트 전체·tsc·ESLint·E2E desktop+mobile 재실행(실제 열람). 원로그 `/tmp/w-b-b-*.log`.
- 보고: 보고서에 「W-B-b」 절, 브랜치 `w-b` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-B-c — 같은 초 후속 체결 누락 수리 (브랜치 `w-b`, 별도 커밋)

- 배경(Astra 2차 `task-mu9xrcd8-pnf33g`, Claude 판정 **차단 채택**): 1차 반례 3종·미장 휴장 bootstrap·세션 계약은 해소(비차단). **신규 회귀**: `useQuoteOnlyStream.ts:169`가 두 `live_tick`의 `quotedAt`이 같으면 후속 프레임을 거부 → 같은 초(`10:00:00`) 72,000→72,100 체결에서 기준은 두 번째를 채택하지만 후보는 72,000에 남고, 거부 프레임이 테이프 소비자(`useDeskLiveData.ts:1056`)에도 전달되지 않는다. 기존 테스트 fixture `tradeTs: price`(`useQuoteOnlyStream.test.ts:52`)가 가격마다 시각을 바꿔 이 회귀를 놓친다.
- 바꿀 것: (1) `live_tick` 대 `live_tick`의 병합에서 `quotedAt` **동률이면 후속(늦게 수신·시퀀스 큰) 체결을 채택**한다(체결 시퀀스/수신 순서로 tie-break; 과거 시각 SSE 거부 규칙은 `quotedAt`이 **더 이른** 경우에만 적용). snapshot 대 tick의 동률 규칙(live_tick 우선)은 유지. (2) 테이프 소비자에는 같은 초 프레임 전부 전달(병합 store의 채택 여부와 무관하게 테이프는 원문 순서 보존). (3) 테스트: 같은 초 두 체결(가격 변화) 채택·테이프 2건, 같은 초 같은 가격 중복 프레임 처리 명시, fixture의 `tradeTs: price` 결합 제거; E2E에 같은 초 프레임 2건 주입. (4) 권고 반영: `PortfolioPanel.tsx:189`의 `usAuthority` 미전달로 훅 시작 횟수가 1/1→0/0이 되는 점을 **W-IJ 인계 사항**으로 보고에 명시(이 묶음에서 PortfolioPanel은 수정하지 않음 — 소유 W-IJ); 종목명 세로 줄바꿈의 "기준 c778939d에도 존재" 판정은 순수 기준 캡처(`git archive c778939d` fixture)로 재확인하거나 미확인으로 남긴다.
- 검증: 병합·격리 단위·프런트 전체·tsc·ESLint·E2E 재실행. 원로그 `/tmp/w-b-c-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-B-c」 절, 브랜치 `w-b` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.
