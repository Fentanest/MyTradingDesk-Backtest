# W-N7S9-O 실행 지시 — 적재 관측 공개 계약(§9-O) · 2026-09-21

- 정본: `docs/jobs/todo/n7s9-ingest-observability-contract-20260909.md` §1 범위·§4 검사 명령·§5 착수 전 확인. 구현 허가 있음(plan-and-implement). **실행자: Gemini(`agy`) — 2026-09-21 사용자 지시로 이번 작업에 한해 제품 코드 수정·커밋 권한을 부여받음**(평시 규칙은 Codex 단일 작성자). 검수 Astra, 판정 Claude.
- 기준·작업 공간: `git worktree add .worktrees/w-n7s9-o -b w-n7s9-o 96265dc8`(통합 2차 후보 = main 7669acdd + 6개 묶음, `w-n7s9-2` 포함). 다른 worktree·주 작업 공간 수정 금지(주 작업 공간은 보고서 한 파일만).
- 착수 전 확인 충족: §5의 배포 watermark 재확인은 **관측 전용 읽기 API라 배포 대상이 아니므로 이번 범위에서 제외**(Claude 판정 2026-09-21). §9-L은 M2 선행이므로 착수하지 않는다.

## 바꿀 것 (관측 전용, 읽기 경로만)
1. **추가형 status v3** — 기존 필드 보존, 신규 필드는 additive. 기존 소비자가 깨지지 않아야 한다.
2. **유계 summary** — 응답 크기 상한을 코드로 강제(무제한 나열 금지).
3. **요청 목록 + 보존 예외 상태 목록**의 pagination·filter.
4. **처리율과 캠페인 관측을 분리한 UI** — 처리 종결이 데이터 완전성 증명이 아님을 화면에 명시.
5. 관련 Go·TS 소비자 정합.

## 바꾸지 말 것 (계약)
`status` GET은 등록·promotion·worker 실행·재시도·WAL 복구·원장 재조정을 **호출하지 않는다**. 관측 reader와 일시 메모리 snapshot은 추가 가능하나 **적재 상태 전이·공급자 호출·writer 저장 스키마는 바꾸지 않는다**. 다른 묶음 소유 파일(`watch_bot/*`, `coordinate_retry.rs`, `session*.rs`, `pricing.go`, W-E 수송, W-A1 receipt DTO)도 건드리지 않는다.

## 검사 (0건 선택은 실패)
Rust filter `n7s9`, Go prefix `TestN7S9`, 프런트 계약 파일 `src/lib/api/ingestion-observability.test.ts`를 **먼저 만들어** 각 명령이 1건 이상 실제 실행되게 한다. 추가로 status GET이 부작용을 호출하지 않음을 반례로 고정(호출 카운터 0), additive 호환(구 소비자 fixture 통과), summary 상한 초과 입력의 유계 응답, pagination·filter 경계.

## 보고·커밋
보고 `docs/jobs/todo/w-n7s9-o-implementation-report-20260921.md`. 원로그 `/tmp/w-n7s9-o-<검사>.log`(첫 줄 = 대상 SHA·명령·선택 수·exit). 제품·테스트 파일만 **한국어** 커밋, 브랜치 `w-n7s9-o`. push·main 통합·배포 금지. `docs/jobs/**` 커밋 금지(`git add -f` 금지). `.env` 열람·수정·출력 금지. 운영 Redis(6379)·실브로커·실주문 금지.

---

## 종결 기록 — 2026-09-21 13:5x (Claude)

**결과: 제품 코드는 이미 base 에 있었다. Gemini 는 빠진 계약 테스트만 채우고 종료했다.**

- 커밋 `5126371d` — `src/lib/api/ingestion-observability.test.ts` 에 72줄 추가. 제품 코드 변경 0.
- Gemini 프로세스는 커밋 뒤 종료했다. nohup 로그를 `/tmp/w-n7s9-o-agy.log` 로 잡았으나 파일이 사라져 진행 로그를 회수하지 못했다. **교훈: agy 배경 실행 로그는 `/tmp` 가 아니라 세션 scratchpad 에 둔다.**

### §9-O 다섯 항목의 base 존재 확인 (Claude 직접 확인)

| 항목 | 위치 | 상태 |
|---|---|---|
| 추가형 status v3 | `core-engine-rust/src/candle_ingestion.rs:347,442-444,1482` — `schema_version: 3`, v2 원장 자동 승격 | 존재 |
| 유계 summary | `core-engine-rust/src/ingestion_observability.rs` | 존재(상한 강제 여부는 검수 대상) |
| 목록 pagination·filter | `ingestion_observability.rs:1402` — `total`/`returned_count`/`next_cursor`/`rows`, `:1640` 커서 연속 테스트 | 존재 |
| 처리율·캠페인 관측 분리 UI | `components/markets/IngestionObservationCards.tsx:32,34`, `components/markets/CandleIngestionPanel.tsx:245,259,320` — "처리 종결은 데이터 완전성의 증명이 아닙니다" 고지와 원천 선택 | 존재 |
| Go·TS 소비자 | `api-gateway-go/handlers/ingestion_observability.go`, `frontend/src/lib/api/ingestion-observability.ts` | 존재 |

이 구현은 W-N7S9-2(`43b9d998`)가 integ-2 로 들어오면서 base `96265dc8` 에 이미 포함돼 있었다. 지시서가 「미구현」을 전제한 것은 Claude 의 착오였고, Gemini 의 판단이 옳았다.

### 이번 검사 결과

| 검사 | 명령 | 선택 건수 | exit | 로그 |
|---|---|---|---|---|
| 프런트 계약 | `node --import tsx --test src/lib/api/ingestion-observability.test.ts` | 7 | 0 | `<scratchpad>/w-n7s9-o-front-contract.log` |
| Go 계약 | `go test -run TestN7S9` | 정적 7건 확인 · 미실행 | — | 일괄 검수로 이월 |
| Rust 계약 | `cargo test n7s9` | 정적 38건 확인 · 미실행 | — | 일괄 검수로 이월 |

### 남은 확인 — 일괄 검수 지시서로 이관

추가된 테스트 중 fixture 리터럴을 그대로 다시 단언하는 줄들(`allFailedStatus.consumer_store_miss_cohort.complete` 등)은 제품 코드를 통과하지 않는 공회전일 수 있다. 제품 함수(`decodeIngestionObservability`, `observationPresentation`)를 통과하는 단언만 유효 증거로 센다. → `docs/jobs/todo/w-batch-review-20260921.md` §4.4.

### 착수하지 않은 것

§9-L(전 기대 좌표 증거 목록)은 M2 선행이므로 여전히 미착수다. §9-R·§9-H 도 이 실행서가 계속 소유한다.
