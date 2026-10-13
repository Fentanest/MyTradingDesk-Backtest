# W-IDXUS 실행 지시 — 미장 지수 적재가 새 거래일로 전진하지 않는다 (2026-09-21)

- 요청 모드: plan-and-implement. 구현 담당 Sol `gpt-5.6-sol`. 검수 Astra, 판정 Claude.
- 기준: `main` = `1bebc995`(3차 통합 완료). 브랜치 `w-idxus`, worktree `/home/better0101/projects/mytradingdesk/.worktrees/w-idxus` 를 만들어 작업한다.
- 공통 규칙 `PROJECT_RULES.md` 전문을 먼저 읽는다.

## 1. 결함 — Claude 가 원본으로 확정했다

**미장 지수 캔들이 2026-09-03 이후 한 번도 새 거래일로 전진하지 않았다.** 일봉·15분 모두 18일째 그대로다.

기전은 이렇다.

- `candle_ingestion.rs` 의 `PROMOTION_SCHEDULES` 에 `PromotionSchedule { asset: "index_us", clock: PromotionClock::NewYork, hour: 16, minute: 25 }` 가 **등록돼 있다.**
- 그런데 실제로 날짜를 전진시키고 재큐잉하는 두 함수가 **`index_kr` 만 처리한다.**
  - `requeue_index_periods_for_finalization` — `request.key.asset != "index_kr"` 이면 건너뛴다(파일 779행 부근).
  - `advance_index_periods_to_confirmed_date` — 같은 조건(832행 부근).
- **`index_us` 를 전진시키는 함수는 코드베이스에 존재하지 않는다.**
- 결과적으로 승격기는 매일 뉴욕 16:25 에 돌아 대상 0건을 받고, 같은 날 중복 실행 방지 표식만 남긴다. 적재는 일어나지 않는다.

**문서에 「미장 지수 적재를 중단한다」는 결정은 없다.** `index_kr` 전진만 먼저 구현하고 `index_us` 가 누락된 상태다.

**국장 지수 분봉이 갱신되지 않는 것은 결함이 아니다** — `candle_ingestion.rs` 762행 부근 주석과 단위 테스트 `index_period_finalization_requeues_only_current_completed_consumer_series` 가 분봉을 잠정일 갱신 계약에서 **의도적으로 제외**한다고 명시한다. **이 설계를 바꾸지 마라.**

## 2. 할 일

`index_us` 가 새 거래일로 전진하게 한다. 방법은 구현자가 정하되 다음을 지킨다.

- **거래일 판정은 미장 달력 권위를 쓴다.** 뉴욕 벽시계 날짜를 거래일로 쓰지 않는다. 주말·휴장일에 빈 요청을 만들지 않는다. `index_kr` 이 KRX 개장 확인(`confirmed_index_kr_date`)을 쓰는 것과 같은 급의 근거가 필요하다.
- **대상 주기는 `index_kr` 과 같은 기준으로 정한다** — 잠정일 갱신 계약 대상(`D`/`W`/`M`)만. 분봉을 끌어들이지 않는다.
- **시간대는 코드에 명시한다.** `America/New_York` 을 코드에 적는다. 컨테이너 `TZ` 에 의존하지 않는다(규칙 13).
- **fail-isolate 를 지킨다.** 한 좌표 실패가 나머지를 막지 않는다(규칙 17-2).
- 기존 `index_kr` 경로의 동작을 바꾸지 않는다.

## 3. 관측 공백도 함께 메운다

지금은 **18일 동안 아무것도 적재되지 않았는데 로그에 지수 관련 출력이 한 줄도 없었다**(Claude 실측: 최근 48시간 `index` 검색 0건). 표식 파일만 보면 정상으로 보인다.

- `index_kr` 전진이 `Ok(advanced) if advanced > 0` 일 때만 로그를 남기는 것과 대칭으로, **대상 0건이 연속되는 상황이 관측 가능**해야 한다. 승격기가 돌았으나 전진 0건인 사실을 남긴다.
- **`promotion-last-runs.json` 의 의미를 바꾸지 마라.** 그 파일은 같은 날 중복 실행을 막는 표식이며 「데이터가 갱신됐다」는 뜻이 아니다. 의미를 바꾸면 중복 실행 방지가 깨진다. 관측은 별도 수단으로 한다.

## 4. 이번 검사

- 새 단위 테스트 prefix 는 `w_idxus_` 로 한다. **선택 건수 0 은 실패다.**
- 최소 반례 넷: ① 미장 거래일에 `index_us` 가 실제로 전진한다 ② **휴장일·주말에는 전진하지 않는다** ③ `index_kr` 경로가 영향받지 않는다 ④ 한 좌표 실패가 나머지를 막지 않는다.
- 시간대 네 존에서 돌린다: UTC · Asia/Seoul · America/New_York · **Pacific/Kiritimati**. Pacific/Honolulu 는 UTC+14 대체가 아니다.
- `validate-all.sh --full` 은 이번 잡에서 돌리지 않는다. 다음 통합 후보로 이월한다.
- **운영 컨테이너를 재기동하거나 운영 데이터에 쓰지 않는다.** 검증은 격리 fixture 로 한다.

## 5. 금지

`.env` 접근 금지. `docs/jobs/**` 커밋 금지·`git add -f` 금지. 운영 Redis(`mytradingdesk-redis-1`, 6379) 쓰기·`FLUSHDB` 금지. 실주문 금지, **키움은 실계좌다.** push·배포 금지. LEAN 제거 금지. 주 저장소의 미커밋 문서 5건(`CLAUDE.md`, `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/deployment-runbook.md`, `docs/review-notes.md`)은 Claude 소유이니 건드리지 않는다. 커밋은 cwd 가 주 저장소일 때만 가능하다.

## 6. 보고

검사마다 명령 전문·대상 SHA·선택 건수·exit·로그 절대경로 `/tmp/idxus-<검사>.log` 를 적고 각 로그 첫 줄에 같은 정보를 적는다. 로그 경로 없는 통과 보고는 무효다. 실행하지 못한 검사는 **실행 불가**로 적는다. 커밋 메시지는 한국어로 쓴다.
