# W-IJ 실행 지시 — N14-I 표시용 추정·재계산 기한 + N14-J 현재가 방향 · 2026-09-20

- 정본: 계획 v1.3 §3.2 T-I·T-J·§4 W-IJ, N14 정본 §3-1(`docs/jobs/todo/n14-calendar-liveness-ingest-plan-20260907.md` :259 holding_snapshot 정의·:272 재계산 식별자). 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: W-B(quote-only store·snapshot DTO 확정)와 W-G(bundle 인수 계약) 커밋 뒤. 기준 HEAD·선행 커밋 SHA는 호출 메시지에 적는다.
- 경로 기준: Go는 `apps/open-trading-api/api-gateway-go/`(`handlers/pricing.go`, `pricing/resolver.go`, projection DTO가 있는 `handlers/portfolio_*.go`), 프런트는 `apps/open-trading-api/strategy_builder/frontend/src/`(`lib/api/pricing.ts`, `PortfolioPanel.tsx`는 `rg -l PortfolioPanel src/components`로 확정).
- 사용자 결정 반영: **D1(추정 표시 원천 우선순위)은 2026-09-20 "공식 종가 우선" 결정에 따라 닫힌 축에서 `daily_close`(확정 일봉 종가) → `feed_snapshot`(마지막 체결가) → `holding_snapshot`(마지막 성공 overview cache) 순으로 확정**한다. 열린 축은 검증 가능한 시각이 가장 늦은 원천(동률 feed_snapshot). 이 순서는 W-B 서버 규칙과 같으며 여기서 재정의하지 않는다. 추정 표시 활성화는 이 결정으로 열린다.

- **병렬 실행 공간(2026-09-21 지정)**: `git worktree add .worktrees/w-ij -b w-ij 929f4836`(w-g 최종) 뒤 `git merge --no-ff 6b6164f6`(w-b 최종)로 두 선행 브랜치를 합친 기준에서 작업(충돌 시 해결 내용 보고). W-B 인계: `PortfolioPanel.tsx:189` 미장 훅에 `usAuthority`(서버 세션 권위) 전달 누락으로 bootstrap/SSE 0/0 — 이 묶음(PortfolioPanel 소유)에서 수리. W-G 인계: 계약 API는 `docs/jobs/todo/w-g-implementation-report-20260920.md` §W-IJ 계약 API(요청당 단일 Acquire·handle 수명·동일 root 재시도·구 원장 규칙). Go GOCACHE `/tmp/mtd-w-ij-go-cache`. 공통 문서 수정 금지.

## 바꿀 것
1. **서버 I**: `handlers/pricing.go`에 요청 `valuation_basis`(strict|display), 응답에 `quoted_at|null·price_date·source·observed_at·valuation_generation·next_revaluation_at·recalc identity(holding_generation/pricing_revision/axis/source/valuation_basis)`. `pricing/resolver.go`: `ResolveInput`에 표시용 date basis 추가, strict basis `ProjectionAsOf` 유지, `price_time_unknown`이면 계산 금지(typed unavailable). `next_revaluation_at`은 세션 계약 기준 다음 상태 변화 시각(축별). `valuation_generation`은 비용(수수료/세율) 갱신에도 증가한다.
2. **서버 J**: projection DTO(`projectionHoldingDTO`)에 `day_change_direction`(up|down|flat|unknown) 또는 `prev_close`. 원천은 전일 종가 증명이 있는 경우만. 없으면 unknown.
3. **프런트 I2**: `PortfolioPanel.tsx`의 1초 `setInterval` 제거 → `next_revaluation_at` 스케줄러 + 입력 변화 트리거. 재계산 조건: 초기·토글·설정/보유 변경 뒤 1회; 입력 불변·만료 전 요청 0; 만료 도달 후 중복 없이 1회; identity 변화 시 재계산; 늦은 응답은 identity 비교로 폐기; abort·연속 갱신·만료와 입력 변경 동시 발생 처리. "N초 폴링"으로 대체 금지.
4. **프런트 J**: 현재가 색만 방향 DTO로 결정. 원천 우선: W-B quote-only store의 normalized change(전일 종가 증명 있을 때) → 서버 `prev_close` 기반 → 중립. 다른 열 색·평가손익/수익률/TWR 의미 불변.
5. 표시 문구: "추정 · 종가 (거래일) · 출처" / "추정 · 마지막 체결 (시각) · 출처". 세율·비용·적용일을 발명하지 않는다.

## 바꾸지 말 것
strict 계산 경로, overview cache 저장 형식, W-B가 확정한 snapshot DTO·병합 규칙, 주문·거래 입력(표시 가능한 과거 가격을 거래 입력으로 승격 금지), `PortfolioPanel.tsx` 외 데스크 컴포넌트.

## 검증
- Go `^TestN14I` 신설: 만료 전 요청 0·도래 후 1회·identity 변경 재계산·`price_time_unknown` 계산 거부·strict 불변·비용 갱신→`valuation_generation` 변경→재계산 1회. 4 TZ(`tz-matrix-test.sh`의 Go 스위트 또는 TZ 4종 직접 실행).
- 프런트 `portfolio-revaluation-scheduler.test.ts` 신설(늦은 응답·abort·동시 발생·만료 1회), J 반례 3종 단위(매입 이익/당일 하락→down, 매입 손실/당일 상승→up, 방향 미확인→중립), 다른 열 색 불변 스냅샷, `tsc`, ESLint.
- E2E `--grep 'N14 (I|J)'` desktop+mobile 신설(폐장 구간 추정 표기·색·1초 요청 0건 네트워크 카운트). 실제 열람 캡처 경로 기록.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-ij-implementation-report-20260920.md`. 제품·테스트 파일만 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).** N14 정본 §3-1 "source 우선순위" 결정 기록은 Claude가 별도로 갱신한다.

## 추가 항목 W-IJ-b — 검수 차단 수리: 휴장 달력 기한·폐장 원천 전환·서버 J 근거·스케줄러 결함·트리거·UTC+14 (브랜치 `w-ij`, 별도 커밋)

- 배경(Astra `task-mua0g6y8-86zrj9`, Claude 판정 **차단 채택**): 비차단 확인 — DTO 확장·strict 유지·`price_time_unknown` 거부·비용 generation·W-G handle 읽기·setInterval 제거·J 색 분리·표기·거래 경계·캡처. **차단**: (1) `pricing.go:826` `nextProjectionAxisTransition` 국장 분기가 주말·휴장 달력 없이 다음 개장/폐장 반환(금요일 폐장 뒤 토요일 개장 예약), 미장도 휴장 달력 미사용 → "실제 다음 상태 변화 시각" 계약 위반. (2) `PortfolioPanel.tsx:247` 만료 시 기존 가격 요청을 재전송해 국장 폐장 전환 뒤 새 bootstrap 없으면 `feed_snapshot`이 남아 D1 공식 종가 우선 미적용. (3) 서버 J `pricing.go:689`가 전일 종가 증명을 조회·검증하지 않고 요청 `day_change_direction`을 정규화해 반환(테스트도 증거 없이 `down` 기대) → 서버 fallback이 독립 근거 아님. (4) 프런트 I2: effect가 batch를 먼저 지우고 스케줄러가 같은 identity라 요청 생략 → 같은 입력에서 결과 소실(메모리 재현 `hasBatch true→false`, 9,000ms 공백); 응답 중 만료되면 채택 뒤 타이머 미예약(`scheduler.ts:90`, `pendingTimers=0`); 제세금 토글·pricing 설정 변경이 identity/의존성에 없어 재계산 트리거 누락(`:233`). (5) Go 4 TZ 실행에 `Pacific/Kiritimati` 누락(LA 사용); bootstrap/SSE 1/1 계수 assertion 없음; E2E가 방향을 주입하고 만료 대기 없음.
- 바꿀 것: (1) `next_revaluation_at`을 세션 계약+휴장 달력(국장 KRX 달력·NXT 달력 산출물, 미장 거래일 달력)으로 계산 — 주말·휴장일을 건너뛴 실제 다음 전이; 달력 부재 시 typed unknown(추정 금지). (2) 만료 재계산은 서버가 **현재 축 상태로 원천을 다시 선택**(닫힌 축이면 daily_close 우선)하도록 요청에 `valuation_basis=display`+축 상태를 실어 서버가 재결정; 클라이언트가 옛 snapshot을 재전송하지 않음. (3) 서버 J는 `prev_close`를 **일봉 캔들스토어의 전일 확정 종가**에서 조회해 방향을 계산(증명 없으면 unknown), 요청값을 근거로 쓰지 않음; 테스트를 증거 기반으로. (4) 스케줄러: 같은 identity면 기존 batch 유지(지우지 않음), 응답 채택 시 응답의 `next_revaluation_at`으로 재예약(만료 응답도), 제세금 토글·pricing 설정 revision을 identity·의존성에 포함; 반례 3종+동시 발생 양방향 순서 테스트. (5) Go 4 TZ에 `Pacific/Kiritimati` 포함; 미장 훅 bootstrap/SSE 1/1 계수 assertion; E2E는 서버 방향 산출(fixture 전일 종가)과 만료 뒤 1회 재계산 관찰(짧은 `next_revaluation_at` fixture).
- 검증: Go `^TestN14I`(휴장 경계·원천 전환·J 증거 기반) 4 TZ(UTC·Asia/Seoul·America/New_York·Pacific/Kiritimati), 프런트 스케줄러 반례·전체 단위·tsc·ESLint, E2E desktop+mobile(실제 열람). 원로그 `/tmp/w-ij-b-*.log`(첫 줄 SHA; tsc·ESLint는 exit도 로그에 기록).
- 보고·커밋: 보고서 「W-IJ-b」 절, 브랜치 `w-ij` 별도 한국어 커밋(서버/프런트 분리 가능), push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-IJ-c — 검수 차단 수리: W-B 종가 날짜 조건 보존·설정 저장 트리거 연결 (브랜치 `w-ij`, `678c2501` 위 별도 커밋)

- 배경(Astra `task-mua208gj-yg6q64`, Claude 판정 **차단 채택**, 원본 확인 완료): W-IJ-b 수리(달력 전이·서버 J 캔들스토어 prev_close·스케줄러 batch 유지/재예약·토글·UTC+14·E2E 1/1 계수)는 비차단 확인. **차단 2**: (1) **신규 회귀** — `handlers/projection_display.go:387` `projectionDisplayPrice`가 닫힌 축에서 `lastKnownDailyCloseDTO(deps, market, axis, symbol, "" /*requireDate*/, at)`로 종가를 조회해 즉시 반환. W-B의 `last_known_prices.go:50` `lastKnownDailyClosePolicy`가 돌려주는 `requireDate`(당일 거래일)를 거치지 않아, 9/18 15:31 KST에 저장소가 9/17 종가 70,500만 갖고 당일 피드가 70,900이면 W-B 규칙(`n14_b_include_stale_test.go:190` 미확정 종가→feed last-known)과 달리 전날 종가를 선택한다. (2) 1차 잔존 — identity의 `pricingRevision`을 갱신하는 곳이 `PortfolioPanel.tsx:281` projection 응답 수신뿐이고, `settings/PricingSettingsPanel.tsx:120` 설정 저장에서 열린 포트폴리오로 전달되는 경로가 없어 폐장 중 설정 변경이 다음 만료까지 재계산되지 않음(단위 검사는 revision 문자열 직접 변경만 검증).
- 바꿀 것: (1) 닫힌 축 종가 선택을 W-B의 `lastKnownDailyClosePolicy`(eligible·requireDate) 경유로 바꾸고, 날짜 불일치(미확정 종가)면 W-B와 동일하게 feed_snapshot → holding_snapshot으로 내려간다. W-B 정책 함수를 재사용하며 재정의·복제 금지. Go 반례: 위 fixture(저장 9/17 종가·당일 피드 70,900·now 9/18 15:31 KST)를 projection HTTP 경로에도 적용해 `source=feed_snapshot·price=70,900`을 요구, 확정 종가(당일 날짜)면 `daily_close`를 요구. (2) 설정 저장 → 열린 PortfolioPanel로 `pricingRevision`(또는 서버 `valuation_generation`) 변화를 전달하는 실제 경로를 연결(기존 설정 스토어/컨텍스트/이벤트 중 현행 구조를 따르고 새 전역 상태 발명 최소화). 프런트 반례: 만료 전 설정 저장 1회 → 재계산 정확히 1회, 그 외 요청 0.
- 바꾸지 말 것: W-B `last_known_prices.go` 정책·DTO, strict 경로, W-IJ-b에서 확정된 달력·스케줄러 계약.
- 검증: Go `^TestN14I`+신규 반례 4 TZ(UTC·Asia/Seoul·America/New_York·Pacific/Kiritimati), `^TestN14B` 회귀(변경 없음 확인), 프런트 스케줄러·PortfolioPanel 단위·tsc·변경 파일 ESLint. E2E는 W-IJ-b 결과 재사용(소스 diff가 E2E 대상에 없을 때, 근거 기록) — 있으면 재실행. 권고(비차단): 국장 평일 휴장 반례 추가. 원로그 `/tmp/w-ij-c-*.log`(첫 줄 SHA·명령·선택 수·exit).
- 보고·커밋: 보고서 「W-IJ-c」 절, 브랜치 `w-ij` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지, `.env` 열람·수정·출력 금지.

## 추가 항목 W-IJ-d — 설정 저장 1회 → projection 요청 정확히 1회 (브랜치 `w-ij`, `62923c3e` 위 별도 커밋)

- 배경(Astra `task-mua3h134-us4epg`, Claude 판정 **차단 채택** — 완료 기준 "재계산 정확히 1회" 미충족, Astra 독립 재현 exit 1): 종가 날짜 정책(W-B 재사용·HTTP 반례 2·4TZ)·기존 계약·E2E·범위는 비차단·해소. **차단**: 설정 mutation은 **계좌별** revision을 반환(`pricing.go:981`)하지만 PortfolioPanel은 `accounts` 배열 batch라 서버 응답은 **집계** revision(`pricing.go:600`) → 저장 통지로 계좌별 revision을 identity에 넣어 1차 요청, 응답의 집계 revision을 다시 채택(`PortfolioPanel.tsx:154/284`)하며 identity가 또 바뀌어 2차 요청. E2E(`n14-ij-portfolio.spec.ts:143`)는 요청 revision을 그대로 응답해 차이를 가림.
- 바꿀 것: 저장 변경 **통지**와 서버 batch revision의 역할을 분리 — 통지는 "재계산 트리거"(한 번의 요청을 만들고 identity에는 응답의 집계 revision만 기록)로 쓰고, 응답 채택이 같은 변경에 대한 재요청을 만들지 않게 한다(예: 통지 시퀀스 번호를 identity에 두고 응답의 집계 revision은 표시·다음 비교 기준으로만 채택; 또는 서버가 batch 응답에 계좌별 revision도 함께 내려 클라이언트가 같은 값으로 비교). 서버 계약 변경 시 additive. 프런트 반례: 만료 전 설정 저장 1회 → 요청 정확히 1회(실제 batch 집계 규칙을 흉내낸 mock 서버), 저장 2회 연속 → 요청 ≤2·마지막 응답 채택. E2E fixture는 실제 계좌별/집계 revision 차이를 반영해 응답(요청 revision 그대로 반환 금지).
- 바꾸지 말 것: W-IJ-c 종가 날짜 정책, W-IJ-b 달력·스케줄러·서버 J, strict 경로.
- 검증: 프런트 스케줄러·PortfolioPanel·revision 단위(신규 반례 포함), tsc·변경 파일 ESLint, E2E desktop+mobile 재실행(fixture 변경이므로 재사용 불가; 실제 열람 캡처), Go는 서버 계약을 바꿨을 때만 `^TestN14I` 4TZ. 원로그 `/tmp/w-ij-d-*.log`(첫 줄 SHA·명령·선택 수·exit).
- 보고·커밋: 보고서 「W-IJ-d」 절, 브랜치 `w-ij` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지, `.env` 금지.
