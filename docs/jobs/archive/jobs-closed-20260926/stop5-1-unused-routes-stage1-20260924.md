# STOP5 ① 미호출 TR 라우트군 축소 — 1단계 실행서 (정본 v7 — Astra r7 「정본화 가능」, 2026-09-24)

> **2026-09-25 사용자 결정: 폐기 취소.** 5군 라우트는 유지한다(4개 증권사 공통 상품군으로 확장 예정, ETF 는 현재 주식 데스크 취급). 1단계 관측 코드는 main 에 register 기본값으로 남아 있으나 observe 활성화·2단계 삭제는 하지 않는다.


- 모드: **`plan-and-implement`** — 캠페인 §C-3·§E 결정 「1단계 등록만 끄고 1주 관측」(사용자 9/24 「전부 시작」). 초안 원문 `stop5-plan-drafts-20260923.md` ①.
- 상태: v1 → **Astra r1 「수정 뒤 재검토」**(`task-muff3gke-6ixoxj`, 차단 4·비차단 6 — 원문 `track-inventory-20260924/astra-stop5-1-r1.md`) → v2 → **Astra r2 「수정 뒤 재검토」**(`task-muffc0o0-yl91zy`, 차단 유지 2·신규 1 — `track-inventory-20260924/astra-stop5-1-r2.md`) → v3 → **Astra r3 「수정 뒤 재검토」**(`task-muffn8bb-pdsi4p`, 순서 해소·실패 이력·경로 2건 유지) → v4 → **Astra r4 「수정 뒤 재검토」**(`task-muffroiw-zraodc`, 경로 해소; 차단 2: 미기록 기동 은폐·창 경계) → v5 → **Astra r5 「수정 뒤 재검토」**(`task-muffuq6r-4bt695`: 기동 이력 원천 불충분·오류 구간 창 귀속·판정 후 기록) → v6 → **Astra r6**(5라운드 3건 해소, 신규 차단 1: 재기동 뒤 새 창 정의) → **v7**(창 = 선택된 기동 구간으로 명시) → **Astra r7 「정본화 가능」**(`task-mufg4bem-nxn8bn`) → **정본 v7, 구현 허가(plan-and-implement, 캠페인 §C-3·§E)**. S1-1 Sol 발주(`w-stop5-1`), S1-2 문서는 Claude. 관측 모드(`observe`) 적용은 배포 시 사용자 승인.
- 기준 소스: main `dd067ff4`. 경로 약어 `G/`=`apps/open-trading-api/api-gateway-go/`, `S/`=`apps/open-trading-api/strategy_builder/frontend/src/`.

## 1. 확인한 사실
| # | 사실 | 근거 |
|---|---|---|
| F1 | 대상 라우트군 5개(국내채권·국내선옵·해외선옵·ELW·ETF/ETN)는 생성 핸들러 11파일(약 1,360행) `G/handlers/generated_{domestic_bond,domestic_futureoption,overseas_futureoption}_{quote,order,account}.go`, `generated_elw_quote.go`, `generated_etfetn_quote.go` | Gemini §1(파일 행수) |
| F2 | 등록 지점: `G/main.go:160-175` — `RegisterDomesticBond{Quote,Order,Account}Generated`, `RegisterDomesticFutureoption*Generated`, `RegisterOverseasFutureoption*Generated`(order/account 는 `RequireExecutionProvider` 그룹), ELW·ETF/ETN 은 같은 블록(줄 확인 필요). `RegisterLSFutureMarketData(domesticFO/quote, overseasFO/quote)`(:165)는 **LS 선물 시세로 대상 아님** | `main.go:155-180` Claude 확인 |
| F3 | 프런트 생성 클라이언트 `S/lib/api/generated/{domesticBond*,domesticFutureoption*,overseasFutureoption*,elwQuote,etfetnQuote}.ts` 는 `generated/index.ts:5-9` 에서 namespace export 만 되고, generated 폴더 밖 실사용 import 는 **0건**(밖에서 import 하는 파일은 `DeskTradePanel.tsx:43`(overseasStockOrder)·`lib/boards/indices-data.ts:14`(domesticStockQuote) 뿐 — 대상 아님) | Claude grep 2026-09-24 |
| F4 | registry 원천 `apps/open-trading-api/tr_registry.json`, 생성물 목록은 `scripts/check-generated-drift.py:442` `validate_output_manifest()` 하드코딩 — 1단계는 생성물·registry 를 건드리지 않아 드리프트 검사 영향 없음 | Gemini §1·§3 |
| 미확인 | 운영에서 이 라우트군이 실제 호출된 적이 있는지(접근 로그 없음) — 그래서 관측 1주 | — |

## 2. 설계(1단계) — v2
- **스위치**: gateway env `GATEWAY_UNUSED_TR_ROUTES`(`register` 기본 = 현행, `observe`). 코드 기본값은 `register` 라 배포만으로는 외부 동작이 바뀌지 않는다. `observe` 적용은 배포 시점 **사용자 승인**.
- **관측 핸들러 마운트(v2)**: 대상 5군의 실제 prefix(`main.go:159` `/api/domestic-bond`, `/api/domestic-fo`, `/api/overseas-fo`, `:172` `/api/elw`, `:174` `/api/etfetn`)에 대해 `Group.Use`(Fiber v2.52.5 `router.go:94` HasPrefix 매칭 → `/api/elw-other` 까지 삼킴)를 쓰지 않고 **`app.All("<prefix>/*", …)` 정확 경계**로 등록한다. 대상 아닌 등록(`RegisterLSFutureMarketData` 의 `/api/domestic-fo/quote`·`/api/overseas-fo/quote` LS 선물 시세)은 **먼저** 등록해 catch-all 이 가리지 않게 하고, 순서 테스트로 고정한다.
- **게이트와의 양립(v2)**: order/account 그룹의 `RequireExecutionProvider`(`execution_context.go:106` provider 누락 400, :113 paper 거절)는 그대로 두되, 관측 catch-all 은 그 게이트 **앞**(그룹 미들웨어 체인 이전, `app.All` 최상위)에 놓아 게이트가 400 을 내기 전에 **모든 시도가 집계**되고 410 으로 끝난다. 즉 observe 모드에서는 대상 그룹의 게이트가 실행되지 않는다(게이트 코드 무변경, 등록만 건너뜀). 이 사실을 문서화.
- **응답 계약(v2)**: 410 응답은 기존 오류 봉투(`StandardizeHTTPErrors` `main.go:118`, `handlers/error_envelope.go:106`)를 **그대로** 사용 — `fiber.NewError(fiber.StatusGone, "route_retired_observation")` 식으로 봉투 표준화를 통과시키고, 그룹·라우트 템플릿은 봉투의 기존 detail 필드가 허용하는 형태로만(새 최상위 필드 금지). 봉투 테스트로 고정.
- **카운터(v2)**: 키 = `group × method × route template`(등록된 라우트 패턴; raw path 금지), 그룹당 상한 64 키 + `other` 버킷(초과분 합산). 저장 = 프로세스 메모리 + **내구 append-only JSONL**(`data/api-gateway/retired-routes/observations.jsonl`, 호출마다 1줄 동기 append: ts·group·method·template·status) + 1분 주기 요약 로그 1줄. 재기동 시 JSONL 을 읽어 요약을 복원. status 노출은 **그룹별 합계·마지막 호출 시각·키 수**만(경로별 목록은 JSONL·운영 로그로).
- **관측 연속성·종료 기준(v2)**: 관측 시작 = compose 적용 후 gateway 기동 시각(status 에 `observe_since`). 7일 판정 조건: (i) JSONL 이 창 전체를 덮고(파일 최초 ts ≤ 시작+1분) (ii) 창 안 gateway 재기동 목록을 배포 로그·`observe_since` 변화로 기록해 각 구간에 JSONL 이 존재 (iii) 합계 0. 하나라도 빠지면 「미확인」 으로 창을 연장한다.
- **status 필드(v2)**: `/api/system/status` `schema_version: 1` 유지, 새 최상위 `gateway.retired_routes: {mode, observe_since, groups: {<group>: {calls, last_call_at, keys}}}` 추가(선택 필드, 기존 소비자 영향 0; 프런트 타입은 선택 필드로 추가). 캐시 반환 경로(`system_status.go:75`)와 같은 주기.
- **문서(v2)**: `docs/open-trading-api/market-data-source-ls-unification.md:21`·`openapi.yaml:7` 의 「수동 호환 자산」 표면과 nginx 도달성(`nginx.conf`)을 관측 절차 문서에 명기 — 관측 적용 전 운영자 고지.
- **바꾸지 않는 것**: 생성물 11파일·`tr_registry.json`·프런트 generated 모듈·`check-generated-drift.py`(입력·산출물 불변 → 드리프트 영향 없음; 다만 스위치 배선 자체는 별도 라우팅 테스트로 보증 — `product_market_data_test.go:432` 계열 확장)·`RequireExecutionProvider` 코드·나머지 라우트.


### 2-1 v3 보완(Astra r2)
- **모든 시도 집계(미들웨어 순서 확정)**: `main.go:118-127` 순서는 `StandardizeHTTPErrors` → `recover` → `logger` → `cors` → `RejectLegacyTradeMode`. 관측 `app.All("<prefix>/*")` 는 **`StandardizeHTTPErrors`·`recover`·`logger` 뒤, `cors`·`RejectLegacyTradeMode` 앞**에 등록해, legacy 모드 거절이나 CORS preflight 종료보다 먼저 집계·410 응답한다(OPTIONS 도 집계, CORS 헤더는 관측 응답에 직접 붙이지 않고 다음 미들웨어에 위임하지 않으므로 preflight 는 410 — 이는 관측 모드의 의도된 동작이며 문서화). 순서는 라우트 스택 스냅샷 테스트(`app.Stack()`)로 고정.
- **0건 연속성 증거**: JSONL 에 호출 행 외에 **하트비트 행**(`{"t":ts,"kind":"hb","mode":"observe"}`)을 1분마다 append, 기동·정상 종료 행(`start`/`stop`). 7일 판정 = 창 안 하트비트 간격이 모두 ≤2분(재기동 구간은 `start` 행으로 연결)이고 호출 행 0. 간격 >2분·`start` 없는 공백은 **미확인 구간**으로 창을 연장. append 실패는 status `durable_write_error=true` + error 로그 1회/분; 실패 중 카운트는 메모리에만 남으므로 그 구간도 미확인.
- **내구 경로 계약(v4)**: compose `:484` 가 호스트 `./data/api-gateway` 를 컨테이너 `/app/data`(= `DATA_ROOT`, `:450`) 로 마운트하므로 컨테이너 경로는 **`${DATA_ROOT}/retired-routes/observations.jsonl`**(호스트 `data/api-gateway/retired-routes/observations.jsonl`) — `api-gateway` 를 중복하지 않는다. 호스트 상위 `data/api-gateway` 는 0750 1000:1000, gateway 는 `user` 미지정(root 실행 추정) → 기동 시 디렉터리 생성·쓰기 self-test, 실패 시 `durable_write_error=true`. 운영 데이터 폴더이므로 gateway 만 쓴다.
- **쓰기 실패 이력·창 경계(v6, 판정 규칙 단순화)**:
  (i) **기록 불가면 관측 모드에 들어가지 않는다**: 기동 시 `${DATA_ROOT}/retired-routes/` 생성·`start` 행 동기 append(fsync)·`state.json`(`boot_seq` 원자 갱신)이 하나라도 실패하면 프로세스는 **`register` 모드로 기동**(대상 라우트 정상 등록)하고 status `observe_degraded=true`·error 로그를 낸다. 따라서 「기록되지 않은 관측 기동」은 존재하지 않는다 — 관측 기동은 반드시 `start` 행을 남긴다.
  (ii) **기동 횟수 불변 조건**: 판정자는 W0·W1 시점에 `docker inspect`(`RestartCount`, `State.StartedAt`, `Id`)를 기록해 두 값이 같고(`RestartCount` 불변, 같은 컨테이너 Id, `StartedAt` ≤ W0−1분), 그 `StartedAt` 이 JSONL 첫 `start` 행 시각과 ±60초 안에서 일치해야 한다. 창 안 재기동(운영자 배포·크래시 자동 재시작 모두 `RestartCount`/`StartedAt` 변화로 드러남)이 있으면 그 창은 **무조건 미확인**(기동별 시각 목록이 필요 없다). 배포 로그와의 대조는 보조.
  (iii) **호출 기록 동기화 계약**: 관측 핸들러는 진입 즉시 `inflight+1`, append(성공 또는 `write_error` 상태 갱신) 뒤 응답, 응답 뒤 `inflight-1`. hb 행은 `{"t","kind":"hb","calls_total","inflight","write_error_active"}` 를 싣는다.
  (iv) **오류 구간 창 귀속**: `write_error` 행(`since`,`until`,`lost_calls`)·hb 의 `write_error_active=true` 가 [W0−1분, W1+2분] 과 **겹치면** 그 창은 미확인.
  (v) **판정 대상 구간 정의**: JSONL 은 append-only 로 여러 기동 구간이 누적된다. 판정은 **선택된 기동 구간** — `state.json` 의 현재 `boot_seq` 를 가진 `start` 행(그 시각이 `docker inspect State.StartedAt` 과 ±60초 일치)부터 파일 끝까지 — 만 본다. 「`start` 1개·`stop` 0개」는 이 구간 안의 조건이며, 이전 기동 구간의 행은 무시한다. 재기동이 일어나면 새 `boot_seq` 의 구간에서 새 창 W0 을 잡아 다시 시작할 수 있다(영구 탈락 아님). **7일 판정** = (i)·(ii) 충족 + 선택 구간의 `start` 시각 ≤ W0−1분·구간 안 `stop` 0개 + hb 간격 ≤2분이 W0−1분부터 **W1+2분 이후 첫 hb 까지** 연속 + 그 마지막 hb 의 `inflight=0`·`calls_total=0`·`write_error_active=false` + (iv) 겹침 0 + `durable_write_error`/`observe_degraded` 관측 0. 하나라도 미충족이면 미확인·창 연장(사유 기록). 판정 근거(inspect 출력 2회·JSONL 발췌)는 backlog 관측 항목에 첨부.
- **LS 우선 등록 경로**: 실제 LS 선물 시세 경로는 `handlers/market_ls_microstructure.go:85` 기준(`/api/domestic-fo/quote/…`·`/api/overseas-fo/quote/…`)으로 표기하고, 관측 catch-all 이 그 경로를 가리지 않음을 경로별 테스트로 고정.
- **`register` 모드 동일성**: 「바이트 동일」 → 「등록 라우트 목록(`app.Stack()` 메서드·경로) 스냅샷이 현행과 동일」 로 정정. status 선택 필드는 `system_status.go:32` 구조체에 `omitempty` 로 추가, 프런트 타입 선택 필드.
- **검사 목록**: `product_market_data_test.go:435` 참조 삭제 → 신규 `retired_routes_test.go`(모드별 스택 스냅샷·410 봉투 `details:null`·프리픽스 경계·LS 경로 보존·JSONL hb/호출 행·복원·상한 64+other·쓰기 실패 플래그).

## 3. 세부 작업
| ID | 내용 | 손댈 곳 | 완료 기준 | 테스트 | 난이도 |
|---|---|---|---|---|---|
| S1-1 | 스위치·관측 catch-all(`app.All` 정확 경계, 게이트 앞)·오류 봉투 410·내구 JSONL 카운터(템플릿 키·상한 64)·status 노출 | `G/main.go:159-175`, 새 `G/handlers/retired_routes.go`, `G/handlers/system_status.go`(선택 필드), 프런트 status 타입(선택), compose 주석(값 미설정) | `register` 기본 동작 바이트 동일(기존 라우트 테스트 불변); `observe` 에서 대상 5군 경로 → 표준 봉투 410 + JSONL 1줄 + 집계, 게이트 400 보다 먼저 집계; 비대상(`/api/domestic-fo/quote` LS 선물, `/api/elw-other` 류 인접 prefix, 국내/해외 주식) 영향 0; 키 상한·other 버킷; 재기동 복원; status 필드; 순서 회귀 | `go test ./handlers/... -run 'Retired|RouteRegistration'`, 기존 라우트 테스트, `python3 scripts/check-generated-drift.py`, 아키텍처 검사(`tests/architecture` 라우트 관련) | Sol |
| S1-2 | 문서·관측 절차 | `docs/open-trading-api/system-status-operator-runbook.md`, backlog 관측 항목(시작일·종료 기준) | 운영자가 카운터를 읽는 방법·2단계 조건 기재 | — | Claude |

## 4. 위험·미확인
- 사용자 승인 없이 관측 모드를 켜지 않는다(기본 `register`). 켠 뒤 필요한 호출이 410 을 받으면 즉시 env 제거·재기동으로 복귀(데이터 손상 없음).
- ELW·ETF/ETN 등록 함수의 정확한 줄·그룹 prefix 는 Sol 착수 게이트에서 원문 확인.

> **구현·검수 결과(2026-09-25 01:5x)**: S1-1 Sol `11d35513` → Astra 정식 검수 needs_changes(S5-R1 LS 경로 trailing slash·preflight, S5-R2 재기동 요약 미복원) → S1b `8446edf7`(Fiber 매칭 정합·OPTIONS LS CORS 204, 현재 기동 0 + `previous_boots_*` 복원) → **재검수 passed**(`task-mufr9ppw-qx2x6t`). 상태: 구현 완료·검수 통과, **main 통합·배포 대기**(기본 `register` 라 배포만으로 동작 변화 없음; `observe` 적용은 사용자 승인). S1-2 문서(운영 런북 관측 절차·2단계 조건)는 통합 시 함께.
