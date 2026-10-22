# 시스템 현황 운영자 runbook

이 문서는 `/trading/system/status`와 `/api/system/ops/*`의 현재 운영 계약만 설명한다. 시스템 현황 읽기는 공개 상태 조회이고, 자격증명 수동 검증과 화면의 `캔들 백필 제어`(내부 E-CTL)는 선택적인 운영자 bearer가 있어야 한다.

## 2026-09-28 봉 batch 요청 캡처 (총괄 검토 대상)

N14-R1b 캡처는 기본 OFF다. 승인된 거래일 관측 창에서만 `.env`의
`MARKET_CANDLE_CAPTURE_ENABLED=true`를 적용해 Gateway를 재시작한다. 별도의
`MARKET_CANDLE_BATCH_POLICY_JSON` 활성화나 실주문은 이 절차에 포함되지 않는다.
운영 변경 실행은 총괄의 배포 절차와 승인 범위에 따른다.

**선행 확인:** 현재 Rust `series_fetch.rs`는 batch 정책이 미설정이면 HTTP 요청 전에
종료한다. 따라서 캡처 스위치만으로 워치봇 batch 기록이 생긴다고 가정할 수 없다.
총괄은 관측 창에서 실제 batch 요청이 발생하는 승인된 경로를 먼저 확인한다.
그 경로가 없거나 유효한 batch 기록이 20건 미만이면 아래 게이트는
`unavailable`로 남기고 활성화 합격으로 판정하지 않는다. GET 기록을 batch
운영 재생본으로 바꿔 합격 처리하지 않는다.

- 대상은 `GET /api/markets/realtime/candles`와 `POST /api/markets/realtime/candles/batch`다. 요청 시각, 코드, 세션·venue·범위, 프로세스별 임의 salt로 해시한 `X-User-Id`(없으면 peer IP·User-Agent 조합), 상태, 응답 바이트, 지연만 남긴다. header·토큰·계좌·원문 body는 남기지 않는다. 해시는 Gateway 재시작을 건너 연결할 수 없다.
- 파일은 별도 진단 마운트 `DIAGNOSTICS_DATA_DIR/candle-request-capture/requests.jsonl`이다. Gateway 내부 경로는 `/app/data/diagnostics/candle-request-capture`이고 모드는 디렉터리 `0700`, 파일 `0600`이다. 파일당 5 MiB, 회전본 3개를 포함해 약 20 MiB로 제한한다. 기록 실패는 응답을 바꾸지 않는다.
- 9/28 캡처 창 종료 뒤 `MARKET_CANDLE_CAPTURE_ENABLED=false`로 되돌리고 Gateway를 승인된 절차로 재시작한다. 파일의 행 수·batch 20건 이상·시작/끝 시각·파일 SHA-256을 비식별 보고에 남긴다. 원본 JSONL은 별도 진단 디렉터리에서 제한된 담당자만 취급하며 저장소에 넣지 않는다. 회전됐다면 아래 명령의 입력은 파일 대신 해당 디렉터리로 주며 `.3 → .2 → .1 → 현재 파일` 순서로 읽는다.
- 격리 게이트에서만 `REDIS_TEST_URL=redis://127.0.0.1:6416/14`를 사용한다. `scripts/n14-r13-batch-measure.py --workload-replay <requests.jsonl> ...`로 계측 JSON을 만든 뒤 `scripts/n14-r13-batch-gate.py --workload-replay <requests.jsonl> --measurements <계측.json> --redis-url redis://127.0.0.1:6416/14 --output <판정.json>`을 실행한다. 두 명령은 같은 원본 파일 SHA-256을 확인한다. 운영 Redis 6379는 사용하지 않는다.
- 게이트는 50/100/200 × cold/warm × 1/2잡 12셀, 각 20표본과 기존 하한을 유지한다. 코드 수는 실제 요청의 순서와 범위를 바탕으로 각 셀 크기에 맞춰 확장하거나 자르므로 `scaled_symbols`를 결과에서 확인한다. 격리 Redis 응답 봉은 fixture다. 요청 모양의 재생이며 운영 응답 데이터·실제 피드 reserve·Rust 평가기 비용까지 관측했다고 판정하지 않는다. 0건·20건 미만·형식 오류·계측 해시 불일치는 `unavailable`이다. Astra가 최종 판정한다.

## 운영자 토큰

- 호스트 파일: `data/secrets/api-gateway/operator-token`
- 컨테이너 파일: `/run/secrets/api-gateway/operator-token`
- 환경 변수: `OPERATOR_TOKEN_FILE=/run/secrets/api-gateway/operator-token`
- 권한: 부모 디렉터리 `0750`, 파일 `0640`
- 최초 생성: `scripts/provision-runtime-secrets.sh`를 실행한다. 스크립트와 애플리케이션은 값을 출력하지 않는다.

토큰 파일은 선택 사항이다. 파일이 없어도 API Gateway와 `/health/ready`는 기동하며, `/api/system/ops/*` 전체만 `503`으로 fail-closed된다.

Gateway는 토큰을 시작할 때 한 번만 읽는다. 회전할 때는 새 값을 임시 파일에 `0640`으로 만들고 원자 교체한 뒤 `api-gateway`를 recreate/restart해야 한다. 파일만 바꾸면 실행 중 프로세스의 인증 값은 바뀌지 않는다.

브라우저에서는 시스템 현황 화면의 비밀번호 입력란에 운영자가 직접 넣는다. 값은 현재 React mount의 메모리에만 있고 local storage, session storage, URL, 서버 로그, 감사 원장에 저장하지 않는다. 화면을 새로 고치거나 떠나면 다시 입력한다.

## 보호 실행 순서

화면에서는 `1. 실행 확인 요청` 뒤 `2. 백필 {시작/일시정지/재개/재시작} 실행`으로
표시한다. 이는 아래 E-CTL challenge·mutation 계약의 목적을 풀어 쓴 카피이며 기능과
operation class는 바꾸지 않는다.

1. 작업 종류, 정확히 하나의 scope(`all`, `asset`, `symbol`, `request_id`), 멱등키를 정한다.
2. `POST /api/system/ops/challenges`로 challenge를 발급한다. challenge는 고정 principal `operator`와 operation class, scope, 멱등키에 결합되며 TTL은 60초이고 한 번만 쓸 수 있다.
3. 같은 결합값과 challenge ID로 mutation을 호출한다.
4. Gateway는 principal×operation class rate bucket을 검사하고, 실행 전에 intent를 `fsync`한다. intent 저장 실패 시 upstream을 호출하지 않고 `503`을 반환한다.
5. Gateway는 E-CTL 내부 어댑터만 호출하고 결과도 `fsync`한다. 멱등 replay는 upstream을 다시 호출하지 않는다.

mutation 한도는 operation class별 분당 6회, 자격증명 수동 검증은 분당 10회다. 초과 응답은 HTTP `429`, `Retry-After` 헤더와 `retry_after` 본문 필드를 함께 준다.

감사 원장은 `data/api-gateway/audit/operator-ledger-YYYYMM.jsonl`이다. 파일은 `0640`, 디렉터리는 `0750`이며 symlink를 거부한다. 원장에는 정해진 10개 sanitized 필드만 있고 원문 scope 중 요청 ID는 digest 처리된다. URL, query, request body, raw error, bearer, `X-User-Id`는 기록하지 않는다.

## 자격증명 수동 검증

수동 검증은 각 transport 소유자가 정한 고정 읽기 전용 요청만 쓴다. 임의 URL·파라미터를 받을 수 없고 자동 주기 ping도 없다.

- 지원: KIS, LS, Toss, Finnhub, context OpenDART, TradingAgents OpenDART, Alpha Vantage, SEC client identity
- 제외: Kiwoom. `실계좌 안전 경계 — 수동 검증 제외`로 표시하며 툴팁도 같은 사유를
  설명한다. 버튼과 서버가 모두 거부한다.
- SEC는 API key가 아니라 `SEC_API_USER_AGENT` client identity 설정/관측으로 표시한다.

관측 원장은 소유자별로 `timestamp`, `owner`, `logical_credential`, `operation_class`, `success_failure_class` 다섯 필드만 저장한다. 상태 API는 여기서 마지막 성공/실패 시각을 파생하며 값 자체는 `••••` 이외에 반환하지 않는다.

## 읽기 상태

`GET /api/system/status`는 명시적 service API를 동시에 probe하고 5초 캐시한다. Docker socket은 사용하지 않으며 내부 URL과 원문 오류를 반환하지 않는다. `/health/ready`의 기존 하드 의존 5개 계약은 바뀌지 않는다.

NXT archiver는 `/app/data/diagnostics/nxt-archiver/status.json`을 원자 교체한다. freshness는 경과 시간이 아니라 거래소가 준 휴장 반영 기대 최신 거래일과 실제 최신 archive 거래일을 비교한다. 캔들 통계는 파일을 재탐색하지 않고 E6 materialized inventory를 재사용하며, 등록 종목·1행 이상 시계열·목표 범위 완료를 구분한다. Alpha Vantage 잔여량은 공급자 권위 quota가 아니라 본 앱 관측 기반 보수적 추정이고, 나머지 공급자는 `unsupported`로 표시해 임의 잔여량을 만들지 않는다.

## 국장 일봉 달력 확정 대기·재시도·경보 (2026-09-24 KR 복구 계획, KR-1~KR-6)

국장 일봉 갱신기(20:10 KST — 2026-10-22 부터 KRX 애프터 종료 뒤, 이전 16:10)는 오늘 `krx` 달력 항목이 `ConfirmedOpen/Closed` 일 때만 D 를 due 로 본다. 확정 근거는 LS 지수 001·101·301 D 의 3중 교집합이며, 9/5~9/23 은 지수 요청이 없어 확정이 멈췄다(원인은 `docs/jobs/todo/kr-daily-recovery-plan-20260924.md` §0). 복구 뒤 동작:

- **16:12 KST 달력 증거 등록**(KR-1): 코어가 지수 3종 D 를 소비자 없이 매일 등록하고 16:20 승격에서 t1511 로 확정한다. 로그 `calendar evidence index series registered: 3` → `candle ingestion index D finalized: symbol=001/101/301`. 마커 `index_kr_calendar_evidence_v1`(하루 1회). 시각은 `CANDLE_INDEX_CALENDAR_EVIDENCE_AT`(기본 16:12, 16:20 이상이면 16:12 로 되돌림).
- **확정 가드**(KR-1b/1c/1d): 커밋된 CSV 에 요청 날짜 행이 있을 때만 t1511 을 호출한다(휴장일 스킵 로그 `represented row absent, finalization skipped`). 실행일 ≠ 요청 날짜면 `finalization_stale` 로 보류(상태 API 에 노출)하고 전일 행을 덮지 않는다. 16:20 이후 늦게 완료된 요청은 그 시점에 확정 재큐된다.
- **같은 날 재시도**(KR-2): 갱신기가 `boundary_wait_calendar` 로 멈추면 `candle-store/_calendar-retry.json` 에 venue 별 `{date, waiting_since, attempts, last_stopped_because}` 를 남기고, `CANDLE_UPDATE_CALENDAR_RETRY_POLL_SECS`(300초)마다 달력을 다시 읽어 D 가 due 가 되면 자동 재실행한다(`CANDLE_UPDATE_CALENDAR_RETRY_UNTIL` 23:30 KST 까지, 일 `CANDLE_UPDATE_CALENDAR_RETRY_MAX` 12회, 대상 `CANDLE_UPDATE_CALENDAR_RETRY_VENUES`=krx). 수동 `POST /api/candles/update?venue=krx&periods=D` 가 D 를 실행해도 같은 경로에서 대기가 해제된다. 재시도 횟수는 재기동에도 보존된다.
- **경보**(KR-4): `_update.json`·`GET /api/candles/update/status`·`/api/candles/ingestion/status` 요약·시스템 현황에 `calendar_wait: {krx: {since_target_date, open_days}}` 가 나온다. `open_days` 는 휴장(규칙 투영·확정)·주말을 세지 않는다. severity: 0일 warning → 1일 이상 error → `CANDLE_UPDATE_CALENDAR_WAIT_CRITICAL_DAYS`(기본 2)일 이상 critical(`calendar_wait_stalled`). UI 라벨 「달력 확정 대기 N일」. D 가 실제 실행되면 초기화.
- **지수 CSV 변경 → N1 재조정**(KR-3): 001/101/301 D CSV mtime 이 바뀌면 30초 폴링에서 감지해 재조정한다(원장 기록 완료는 재조정 실행 시간 별도).
- **비상 스위치 폐기**(KR-5 → CAL-0f, 2026-09-27): `N1_KR_CALENDAR_KIS_FIRST_ROW_EMERGENCY` 는 코드에서 제거돼 켜도 아무 효과가 없다(no-op). KIS CTCA0903R 첫 페이지의 요청 날짜 행은 이제 항상 원본·요청 해시 검증 뒤 확정 근거로 쓰이고(연속 페이지 표시와 무관), open/closed 충돌은 Unverified 로 남는다.
- **D 창**(KR-6): `CANDLE_UPDATE_WINDOW_DAYS_D`(기본 30, 1..400). 10/5 이후로 복구가 밀리면 60 으로 1회 `POST /api/candles/update?venue=krx&periods=D&throttle_ms=250` 실행 뒤 env 제거.

**복구 절차·인수 기준**(계획 §5): 배포는 9/28 16:10 이전 권장. 첫 거래일 16:12~16:26 로그·`market-ledger.json` 의 `20260928 confirmed_open`·`_update.json` `stopped_because` 빈 값을 확인한다. 인수 기준은 **9/4~9/23 확정 거래일별 기대 행과 실제 행의 차집합 = 0**(표본 종목 + 지수 3종). `axis_stale_days=0` 은 결손 증거가 아니다. D 창 산술: 9/28 실행은 8/29부터, 10/5 는 9/5부터. 롤백은 코어 이전 revision 재배포(새 필드는 `serde(default)`, 추가된 지수 요청·마커는 무해).

**설계 한계**: 국장 휴장이 `ConfirmedClosed` 가 되는 경로는 없다(F22) — 휴장을 포함한 W/M/Y 버킷은 대기가 남는다(backlog). 9/4~9/23 지수 행은 첫 실행의 t8429 provisional 로 남는다.
