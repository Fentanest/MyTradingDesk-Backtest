## BT-PY-BENCH-GUARD — Codx (구현 완료·정식 검수 대기)

- Rust `backtester/report.rs:386`은 요청 구간 안의 마지막 지수 날짜가 요청 종료일에서 달력 14일을 뺀 날짜보다 이르면 `Ok(None)`을 반환한다. 현재 날짜·파일 수정 시각 기준이 아니며 정확히 14일 전은 허용한다.
- Python `lean_backend/service.py`의 비교 지수 준비·곡선 조립에 같은 조건을 적용했다. 준비 시 미제공 사유를 기존 작업 로그에 남기며 LEAN 기본 비교 종목 대체를 막는다. Rust의 필드 생략과 Python의 기존 `benchmark_curve=None`·`benchmark=None`은 프런트 공용 판정에서 모두 「비교 지수 미제공」으로 해석하므로 새 필드·프런트 변경은 추가하지 않았다.
- 수정 전 국장 15일 지연 반례 1건 실패(exit 1)를 확인했다. 수정 후 기존 정상 흐름 2건과 신규 경계 시험 1개(국장·미장 × 14·15일, 4건), 합계 6건 통과(exit 0). 요청 종료일 이후 원본 행이 있어도 구간 안의 최신일로 판정하고, 사유 로그·코드젠·직접 곡선 조립을 확인했다. 원문·입력 해시·영수증·한계는 `.sol-logs/BT-PY-BENCH-GUARD/REPORT.md`에 보존한다. 전체 회귀·컨테이너·push·반영은 수행하지 않았다.

## BT-CALENDAR-EXTERNAL-W3 — Codx (구현 완료·정식 검수 대기)

- W1+W2 검수 후보 9c5d432e의 계약·신규 설치 절차를 5종 문서에 반영했다. frozen 부재만 선택 사항이며 기존 공식 과거 근거 손상은 발행 거부다. 비공식 US/지수 이력 보존은 20260101 이전 범위다.
- 원장이 없는 최초 실패에서도 미발행·최근 시도·오류를 진단하고, 실패 시 이전 current/원장을 보존하되 최신 철회·시도 진단은 기록한다. 공개 v1에 없는 judge metadata를 새 gate로 요구하지 않는다.
- 검수 권고의 원장 없음+손상 archive 시험 1건 및 load_frozen 오류 무시 변이의 실패 증거, 문서/코드 필드·쿼리 대조는 `.sol-logs/BT-CALENDAR-EXTERNAL-W3/REPORT.md`에 보존한다. 운영 인수·전체 검사·push·반영은 수행하지 않는다.

## 2026-11-02 Codx — BT-KR-GENBUSY-RETRY (Reviewer(sonnet) 검수 대기)

- pending 응답 저장에서 parser 점유가 기존 admission 재시도를 소진하면 즉시 격리되는 반례를 합성 physical-v2 root/실제 mutex/단일 mock 응답으로 재현했다. 저장 호출만 제한 재시도하고 fetch·page checkpoint·다른 오류 경계는 유지했다.
- 동일 raw/proof/kh1 의도의 merge-before-checkpoint 재생에서 CSV 바이트와 provenance가 보존되고, 지속 경합은 기존 격리 후 실제 executor가 다음 좌표를 저장한다. 과거 운영 5건의 동일 메시지만으로 내부 try_lock 한 줄이나 당시 소유자를 각각 단정하지 않는다.
- 상세 국소 시험·입력 해시·실패 구분과 멱등 근거는 `.sol-logs/BT-KR-GENBUSY-RETRY/REPORT.md`에 보존한다. 전체 회귀·push·통합·운영 출고는 수행하지 않는다.
## 2026-11-03 Codx — BT-CALIMP-P3-REBASE (Reviewer(sonnet) 검수 대기)

- 원 P3 8f6badf1·F1 f9102e12·F2 236fe7d3를 순서대로 cherry-pick -x 했다. ef0ed034의 도달 불가능 WTS 경로 삭제를 유지하며, 남은 Go 역사 reader seam은 p1_calendar_readers_support_test.go로 옮겼다. 실제 공개 달력은 market_calendar_query.go가 Rust에 프록시한다.
- Go41·Python13·Rust41·architecture10 국소105건 통과. Go C1 자동 기동의 낡은 단언은 core import producer 단독 소유 경계로 바꿨고 라우트/보안 단언은 유지했다.
- state/ledger는 공동 파일시스템 transaction이 아닌 fail-closed 별도 원자 교체다. Rust는 import/legacy counts를 표시하나 현재 Go readiness는 C1 전용이므로 정합이 잔여다. 동결 SHA는 replayed value이며 원시 wire hash와 구분하고, 실제 원장/동결·원복·그림자 비교/생산자 valid scope는 출고 전 인수다.
- 원 커밋 대응·충돌 근거·8항목 표·명령/입력 해시/중단 구분은 `.sol-logs/BT-CALIMP-P3-REBASE/REPORT.md`에 보존한다. 운영/생산자 수정·이관·출고/전체 회귀는 수행하지 않았다.

- 2026-11-02 Codx: BT-BADROW 통합 — U30·Unit 1~4의 고정 검수 후보를 순서대로 merge하고 API 문서 v3/저장 schema 2 및 WAL fixture 정합을 확인했다. Unit 5는 계약 개정이며 최종 필수 검사·운영 인수·출고 판정은 `.sol-logs/BT-BADROW-INTEG/REPORT.md`에서 구분한다.

## 2026-10-28 Codx — BT-GW-READY-TIMEOUT 구현 근거 (정식 검수 대기)

- 2026-11-02 Codx: OPS-REMOVE-JEV 구현 — `check`는 로컬 원문·계획 해시·검사 영수증만 기록하고 의미상 충족 여부는 정식 검수자가 전체 요구사항·소스·증거로 직접 대조한다. 기존 direct 발주기의 폐기된 배정 JSON 의존을 제거하고 실제 검수 모델과 구현자가 같은 경우의 거부를 유지했다. 정식 검수 판정은 미수행이며 결과·검사 로그는 `.sol-logs/OPS-REMOVE-JEV/REPORT.md`에 남긴다.

- 승인 지시서의 안 1을 적용했다. 기존 1.5초 probe는 2.2초 지연 합성 core에서 timeout/503으로 실패하고, 4초 probe는 동일 입력에서 200·healthy를 반환한다. 기존 상류 실패의 503·legacy alias·로컬 liveness 의미는 유지한다.
- 상류 3개가 순차 실행되므로 최대 probe 예산 12초에 자체 검사 여유를 둔 gateway 전용 Compose timeout 15초·interval 20초를 사용한다. 파일 I/O 자체의 상한 보장은 아니며 운영 부하 인수는 미실행이다.
- health 관련 Go 시험 12건(최상위 6·하위 6), compose/healthcheck 계약 22건 통과. 상세 입력 해시·명령·원문·보고는 `.sol-logs/BT-GW-READY-TIMEOUT/REPORT.md`와 git-common-dir의 agent-ops 영수증에 보존한다. 정식 검수·통합·배포 판정은 별도다.

## 2026-10-26 Codx — BT-RESTART-RESUME-F1 원인·시정 (Opus 재검수 대기)

- `scheduled_boot_fire`와 main의 `spawn_update`가 running 체크포인트를 함께 재개했다. 공유 `UPDATE_RUNNING`은 동시 실행만 막으며, main 경로는 예약 완료 표식을 쓰지 않아 그 종료 뒤 300초 폴링이 새 캠페인을 만들었다. 새 회귀 시험은 수정 전 실제 캠페인 ID 교체로 실패했다(exit 101, 선택 1).
- 검수 제안 (a)를 적용: 기동 발동은 `!running && stopped_because == "collectors_paused"`에만 허용한다. 기존 running 재개 경로·저장 형식·예약 완료 판정·다음 정기 발동은 변경하지 않는다. 기존 `running → Some(day)` 단언을 `None`으로 고치고 잔존 drain 사유가 있어도 running이면 제외함을 확인한다.
- 미장 일일 재개는 `spawn_daily_updater`의 pending/30초 루프가 소유하고 main은 독립 period 잔여분만 처리한다. 미장 전체 백필/옛 재개와 국장 백필/reseed는 각각 같은 RUNNING을 쓰고 완료 키를 다시 읽는다. 순차 worker 재호출 자체는 가능하나 완료 원장을 초기화해 전 종목을 다시 수집하는 이번 결함과는 다르다. 미완·stale·명시 reseed 대상 재시도는 기존 계약이다.
- 상세 원문·형제 경로 범위·검사 영수증·미확인은 `.sol-logs/BT-RESTART-RESUME-F1/REPORT.md`에 기록한다. 자체 정식 검수·push·통합·배포는 수행하지 않는다.
## 2026-10-27 Codx — BT-KR-CLOSE-F3 시정·전 이력 재적재 결정

- F2 Opus 재검수(27196cab)는 통과, N1~N3 비차단 시정이다. N1은 오류 생성과 공용 표 변환에서 문맥이 소실됐으므로 LEAN·Rust와 legacy parquet 거부까지 종목·첫 거부 날짜를 보존한다. 내부 문자열을 그대로 노출하지 않고 검증된 문맥만 공용 템플릿에 넣는다.
- N2는 참조한 proof 파일의 I/O·해시·decode/binding 실패를 증명 없는 옛 행과 구분해 `KRX_PROOF_UNAVAILABLE` 및 원인 로그로 남긴다. N3는 LS 경계 등 모든 skip 판단 후 이전 행 삭제와 버킷 색인을 함께 갱신한다. 같은 버킷의 연속 두 재라벨 panic 반례를 추가했다.
- **아래 F2 suffix 계획은 후속 사용자 결정으로 대체**됐다. 2026-10-27: 종목별 전 이력을 한투로 교체하는 기존 U10을 사용하며 신규 suffix 경로는 기각한다. W/M/Y는 기존 U30 범위와 보존 가드 내에서만 재수신한다. 현재 형성 tail·공급 미지원은 원본 유지/보류하며 조건 완화를 하지 않는다.
- 보존 스캔의 U10 지원 KRX D 4,357좌표(9/14 이후 후보4,308 포함) 전 이력 기본 추정464,298호출. W/M/Y 재수신은 별도 추정이며 B6의 합성 병합 성능을 실제 apply I/O ETA로 쓰지 않는다. 계획 정본: `../mytradingdesk-backtest-wt/bt-live3-data/.sol-logs/BT-KR-CLOSE-F3/REIMPORT-PLAN.md`.
- F3는 구현자 국소 검사·준비만 수행한다. 실제 proof mount, trial의 두 엔진 거부→해제, I/O/복구 리허설, 현재 대상/달력은 실행자 확인 사항이다. Opus 정식 검수·Claude 감사·배포·재적재 실행을 대신하지 않는다.

<a id="bt-kr-close-f2-evidence"></a>
## 2026-10-27 Codx — BT-KR-CLOSE-F2 확정 계약·보존 근거

- 2026-10-27 사용자 결정: KRX D/W/M/Y 중 9/14 이전 종료 이력은 기존처럼 확정 취급한다. 이후 봉은 다음 거래일 20:10 이후 받은 적격 KIS 응답의 저장 증명이 필요하다. LEAN·Rust 입력 모두 근거 없는 구간을 거부하며, 수정 출고→재적재→구간별 자동 해제를 택했다. 당일 분봉 OHLC 합성·경고 후 사용·차단 출고 보류는 기각됐다.
- 앞 회차 원응답에서 동화약품(000020) 10/23 종가는 10/25(일) 응답에 5,290, 10/26 20:10 응답에 5,260으로 바뀌었다. 보존 표본의 수신 시각은 `2026-10-26T11:10:25.504844089+00:00`, raw SHA256은 `2881b5e6d0d5963893c24eb52dbd66abcc358955774d52be97667bcfe9a5f19c`다. 그 응답은 10/23 C/L=5,260/5,230, 최신 10/26 C/L=5,090/5,070이었다. 일요일 응답으로 확정을 주장할 수 없다는 원응답 근거이며 모든 날짜의 공급자 정정 시각 보장은 아니다.
- Opus(후보 95806cce) 확인: LEAN proof mount가 없어 재적재 뒤에도 거부되고 Rust에는 확정 가드가 없었다. F2는 exact RO mount·공통 domestic 입력 가드·전용 안내로 시정한다. D 직접 조회/W·M·Y 1회 버킷 색인, 좌표별 오류 격리, 분봉 증인의 범위 읽기와 실패 시 확정 보류를 적용한다. 정식 검수 통과를 뜻하지 않는다.
- 보존 검수의 증인 있는 221행 중 `0004G0`, `0005A0` KRX D 2026-09-28 ETF 2행은 저장 분봉과 모순이라 보류 목록이다. 같은 날짜 새 응답·분봉 출처·기업행위/수정 기준을 조사한 뒤 승인된 교체로 해소한다. 겹침 창 밖 잠정도 목록에 남기며 증인 삭제·허용차 완화·시간 경과로 승격하지 않는다.
- B6 최종 release 실측(기존 thin LTO/codegen 1): merged_rows Replace 1만 행 D 0.005707초, W 0.017951초. 검수의 이전 탐색 실측 D 28.142초와 달리 반복 전체 탐색이 제거됐다. 새 수치는 원본 파일 없는 합성 병합만 측정하며 proof 준비·원본 읽기/검증·WAL/저장·네트워크는 제외한다. 전체 apply/복구 ETA가 아니다.
- 새 재적재 계획은 9/14 이후만 대상으로 한다. 현 U10은 전 이미지·모든 KIS 후보·기존 날짜 누락 없음 조건이므로 suffix 입력만으로 실행할 수 없다. 9/14 이전 원본·proof를 그대로 보존하는 교체 경로의 별도 구현·검수가 실행 선행조건이며 이번 F2에서는 운영 실행하지 않았다. 계획·재산정·검사 증거는 `.sol-logs/BT-KR-CLOSE-F2/`에 인계한다.

## 2026-10-26 Codx — BT-RESTART-RESUME 구현 근거 (Opus 검수 대기)

- 국장 기동은 무조건 다음 예약 시각까지 대기했고 drain 재개는 같은 날짜로 제한했다. 중단 체크포인트가 있는 venue만 기존 발동 폴링에 진입하고, 자정 뒤 다음 발동 전에는 고정 캠페인을 보존한다. 07-10의 별도 backfill 잠금·다음 발동 인계·maintenance admission은 유지한다.
- 출고 전 로그에도 AAPL·AAOX·AAOI의 `CapacityExceeded`가 있다. OS OOM이나 원장 전체 불능이 아니라 좌표 투영 검증의 예산 거부다. proof 누적 보유 결함은 합성 입력으로 수정 전 실패를 재현했다. 다만 운영 로그에는 WAL/CSV/proof 중 실패한 예약 단계·크기가 없어 이 결함이 운영 3건 전부의 원인이라고 확정하지 않는다. 단계별 오류 문맥을 추가했으며 운영 재검증은 미수행이다.
- 미장 백필은 `edate=오늘`과 분봉 무조건 통과 필터로 당일을 포함했다. 달력 없는 날짜의 `committed=false` 거부는 옳지만 그로 인해 과거 묶음도 적재되지 않는 결함을 시정한다. 달력 proof 가드를 완화하거나 경고를 숨기지 않는다.
- 상세 요구사항·원문·검사 영수증·미확인은 `.sol-logs/BT-RESTART-RESUME/REPORT.md`. 구현자 국소 검증이며 자체 정식 검수·원격 반영·배포는 수행하지 않는다.

## 2026-10-26 Codx — LIVE2-FIX-B-DATA-F4 되돌림과 이유

- 총괄 결정과 F3 Opus 재판정에 따라 `5ebf0983`의 제품 변경(60초 지연·메타데이터 대체 진단·관련 시험·main 주석)을 되돌렸다. 두 Rust 파일은 `1ab97f42`와 바이트 단위로 동일하다. 정상 비동기 달력 작업을 늦춰 검사 창을 피하던 변경을 제거해 재결속→재개 지연을 복원한다.
- 원인은 `strace -f`의 `<unfinished ...>` 앞줄에 실패 반환값이 없다는 이유로 성공한 open으로 세던 측정 오류다. 같은 PID의 openat 분할 줄을 합친 뒤 비음수 FD 반환만 세며 WAL·New reader·실제 서버의 세 집계 지점에 같은 파서를 쓴다. 기대 집합·기존 단언은 변경하지 않는다.
- New reader fixture는 달력 재구성의 실패 기록과 `last_good_retained=true`를 확인한다. `calendar_bootstrap=executed`를 `reconcile_failed_last_good_retained`로 정정해 성공 재구성처럼 읽힐 여지를 없앴다. 검사·입력 해시·미확인은 `.sol-logs/LIVE2-FIX-B-DATA-F4/REPORT.md`에 기록하며 정식 검수는 Opus 5.5 서브에이전트가 별도로 수행한다.

## 2026-10-26 Codx — LIVE2-FIX-B-DATA-F3 원인·시정 근거

- `1ab97f42`와 `0e8b7d6b`의 변경하지 않은 startup 스크립트는 각각 통과했으나, 두 strace에 달력 bootstrap의 `index/krx/D/001.csv` 열기 시도(ENOENT)가 있었다. 파일이 있는 합성 재현에서는 실제 open 성공과 `bootstrap → reconcile_market_calendar → index_intersection_with_missing → read_valid_daily_rows → replay_cache::open` 호출 스택을 확인했다. 이 경로는 B-DATA 3커밋 이전부터 동일했다.
- 기존 검사 파서는 strace의 unfinished/resumed 분할을 합치지 않아 실패한 open도 분할 시 집계할 수 있다. 당시 통합 실패의 원시 trace가 없어 그 실행의 분할 여부는 미확인이다. 기대값·검사기는 변경하지 않고, 실제 지수 재생과 초기 저장소 재구성을 60초 뒤 유지보수로 옮겼다. 기동 시 달력·필수 지수 원본의 고정 메타데이터 확인·누락 진단, 재구성 실패 시 last-good 유지, 초기 원장의 exclusive 재확인은 보존한다.
- B-DATA의 목록·좌표 상세·미장 별칭·오류 기록 변경과 기동 호출 관계를 확인했다. 추가 기동 스캔 연결은 발견하지 못했으며, 기존 휴지통 복구/폐기 inventory 의미는 그대로다. 국소 실행·해시 영수증·무효 빌드 결과와 미확인은 `.sol-logs/LIVE2-FIX-B-DATA-F3/REPORT.md`에 남긴다. Opus 5.5 서브에이전트 검수는 별도다.

## 2026-10-26 Codx — LIVE2-FIX-B-DATA-F2 구현 근거

- `candle_trash`의 저장 목록 경합 시험이 원장 파일을 직접 작성해 고정 소유자 27개 계약에 위반됐다. 기존 `series_ledger_store::test_materialize_physical`에 합성 논리 원장을 넘겨 소유자 내부에서 fixture를 작성하도록 바꿨다. 소유자 목록·디렉터리 예외·제품 경로는 변경하지 않았다.
- 경합 전 inventory 성공, 원장 메타데이터 예산 소진 후 inventory 실패, 저장 목록의 AAPL·파일 범위 노출 단언을 유지한다. 지정 검사·입력 해시 영수증·LIVE2 두 묶음의 시험 경계 확인 근거는 `.sol-logs/LIVE2-FIX-B-DATA-F2/REPORT.md`에 남긴다. Opus 5.5 서브에이전트 정식 검수는 별도다.

## 2026-10-26 Codx — LIVE2-FIX-B-DATA-F1 구현 근거

- Opus 검수 N1에 따라 `candle_trash::error`에서 Refusal을 제외한 내부 오류만 경고한다. I/O 종류·JSON 분류·원장 오류 종류·task join 여부와 고정 API 경로 범주만 기록하며 오류 Display/Debug 원문은 사용하지 않는다. 기존 503·부분 성공·거부 응답 생성은 유지한다.
- 같은 유형 후보인 미장 backfill은 대소문자 D/W/M/Y를 이미 받았으나 `1d`·`weekly`·`1mo` 등의 별칭은 누락했다. 저장소의 해당 endpoint 참조와 `BackfillOptions` 계약에서 충돌을 찾지 못해 공용 별칭 함수를 사용했다. 기존 분봉 우선 파싱·빈 결과 기본값·minute_days opt-in은 유지한다.
- 국소 검사·입력 해시 영수증·계약 확인 범위와 미확인은 `.sol-logs/LIVE2-FIX-B-DATA-F1/REPORT.md`에 남긴다. Sol 구현 근거이며 Opus 5.5 서브에이전트 정식 검수는 별도다.

## 2026-10-26 Codx — LIVE2-FIX-B-UI-F3 (구현 근거, Opus 정식 검수 통과)

- F2-1: 실제 실패 줄 computed color가 공용 `.ds-caption`에 밀리는 것을 재현했다. 앱 범위 선택자와 danger/ink 혼합색, 보이는 경고 기호를 적용했다. 캔버스 대비 밝음 5.33:1·어두움 7.64:1. 복원한 엔진 배지도 작은 글자 대비 5.40:1·8.28:1을 확보한다.
- 같은 유형 훑기: 수기 TSX 13개·앱 CSS·공용 primitives 원문과 조건부 클래스 목록을 대조했다. 단축 속성을 펼친 실제 computed style 비교로 실패색, 상태 배지, 행 정렬, 실행 버튼 굵기, 요약 격자, 거래 토글 테두리, 모바일 상태 줄 숨김·실행 카드·작업 버튼 간격·상단 여백의 10개 그룹을 수정했다. 공용 원본과 generated 사본은 변경하지 않았다. 최종 백테스트·수집 대상·캔들 관리의 해당 앱 선택자에서 적용 순서 차이 0건. 다른 두 화면의 데이터 응답은 합성 503이며 정상 데이터 전체 기능 검증으로 확대하지 않는다.
- F2-2: 실제 실패 콜백→공통 문구→데스크톱 JSX 렌더를 유지하며 status 본문만 단언한다. title을 보존한 본문 변경·삭제 변이 2건 모두 지정 AssertionError를 검출했다. 최종 tsc·단위 43건·브라우저 4건·변이 검증 2건 통과, 입력 해시 영수증을 보존했다.
- 상세 원문·10개 그룹 표·양 테마 실측·캡처·실패 이력·커밋 결과는 `.sol-logs/LIVE2-FIX-B-UI-F3/REPORT.md`. Jev 배정 표는 쓰기 제한으로 미기록이며 사용자 지정 Sol 배정을 적용했다. Jev 1차 대조 R1 supported 0.88, 보충 R2 0.51·R3 0.48로 두 항목은 0.80 기준 미달·미확인이다. 정식 검수·Claude 감사·통합·배포 판정은 별도다.

## 2026-10-26 Codx — LIVE2-FIX-B-UI-F2 (구현 근거, Opus 정식 검수 통과)

- R1 재현: 합성 실패 뒤 결과 열 오류 카드 top=-80.08px, 데스크톱 실행 버튼 근처 피드백 0건(1440×900, 양 테마). 기존 모바일 `isRunning/result/error` 문구를 공유하는 상태 영역을 실행 버튼 위에 추가했다. 새 상태·effect 없이 `role=status`, 긴 문구 툴팁, 수동 상세 보기를 제공한다.
- 상세 보기는 기존 `focusBacktestAnchor`의 `behavior:auto`와 `focus({preventScroll:true})`를 재사용한다. 완료·실패 시 새 자동 이동을 추가하지 않아 사용자 스크롤을 빼앗지 않는다. 데스크톱 표시는 900px 이하에서 숨기며 모바일은 같은 문구 원천을 사용한다.
- 최종 tsc·단위 43건·양 테마 실패/완료 브라우저 4건 통과. 유효 전후 캡처 20장과 입력·로그 해시 불일치 0건을 확인했다. 보존 커밋은 index.lock 읽기 전용 파일시스템 오류(exit 128)로 생성되지 않았다.
- 요구사항·원문 위치·합성 입력·전후 캡처·검사 영수증·시행착오·커밋 시도 결과는 `.sol-logs/LIVE2-FIX-B-UI-F2/REPORT.md`에 기록한다. 사용자 지정 Sol 배정·기존 Jev Sol 0.82 기록을 재사용하며 정식 검수·통합·배포 판정은 아니다.

## 2026-10-26 Codx — LIVE2-FIX-B-UI-F1 (구현 근거, Opus 정식 검수 통과)

- R1: 휴지통 `expires_at`을 `statusTimestamp`로 표시한다. 수기 TSX 13개 파일의 시각 필드 목록·원문 직접 출력 grep 결과 0건은 `.sol-logs/LIVE2-FIX-B-UI-F1/same-type-sweep.log`와 `temporal-field-inventory.log`에 있다. 날짜만 표시하는 저장 데이터 범위와 기존 체결 시각 포맷은 유지한다.
- R2–R4: 앱 CSS 국소 덮어쓰기로 「분석」 대비 밝음 2.66→6.53:1, 어두움 3.03→5.68:1. 저장 전략 선택 뒤 업로드 완료 표시 0건. 모바일 padding-bottom 224→16px, 실행 카드 높이 202.84px·main 여백 218.84px, 전략 선택칸 하단 552.83px < 카드 상단 563.16px이고 좌표 hit-test 성공(양 테마).
- R5: 기존 frontend 단위 시험에 B03 회귀 1개를 추가했다. 실제 handleFile·부모 import/reset·canRun·handleRun을 합성 검증 응답과 실행해 성공→실패 뒤 입력 해제·실행 차단을 확인한다. 개발 서버·외부 산출물 없이 단독 1건 및 frontend 전체 42건 성공, tsc 성공.
- D 1440×900/M 390×844 양 테마 전후 캡처, 소스·입력 해시 영수증, 명령·종료·초기 캡처 실패·재시도 근거는 `.sol-logs/LIVE2-FIX-B-UI-F1/REPORT.md`에 있다. Jev 배정 기록은 5항목 모두 `ROUTING_LOG_NOT_WRITABLE`로 미기록. 구현자 근거이며 정식 검수·통합·배포 판정은 아니다.

## 2026-10-26 Claude — QA-B-FIX-T 판정 요약

- Opus 3회·Astra 5회 보완(F1~F8). 반복 원인은 오류 지점 수집기의 누락(중첩 라우트·이스케이프 JSON·별칭·변수 코드·생성자 간선)이었고, F6~F7 에서 저장소 전체 분류표(1,199건, 판정 필요 0)와 「그래프 부재」 함수 289개의 이름 참조 교차 대조로 마감했다. 수집은 이름 기반 정적 근사이며 동적 호출 완전성은 보증하지 않는다(Astra 완료 기준: 목록화·원천 연결 또는 타당한 제외 근거·확인된 누락 해소).
- 화면 필터(user-message.ts)는 서버 규칙과 같은 종목 접두어 판별만 하고 흔적 판별은 서버에 둔다(A-F2 의 접두어 소실 결함을 A-F3 에서 시정).
- 기각: LEAN 빈 메시지 예외 시 상태 화면 안내 없음 의심(소비 경로가 「백테스트가 실패했습니다.」 표시), generator.py 395·792 문구 의심(상위 검증 차단·일반 안내 변환).

## 2026-10-26 Codx — BT-INTEG-FIX-F2 구현 근거

- Opus F1 재검수 원문의 결함 2·참고 1~3을 지정 범위에서 반영했다. 화면 `formatPercent`의 양수 `+`·0 무부호 규칙을 원문으로 확인하고 PDF 총 수익률에 적용했으며, 최대 낙폭 0은 「0.00%」로 표시한다.
- 상장 확인 미등록 값은 「확인 설정 미확인」으로 통일했다. 기존 `factsheet_values_match_screen_labels`에만 단언을 보완하고 주기 미등록 값의 원문 표시는 유지했다.
- 읽기 전용 T 생성기를 작업 로그 폴더로 복사해 실행했다. 전수표는 370행 그대로이며 `R091`의 `report.rs` 줄 위치 7개만 각각 +40으로 변경됐다. 위치 외 내용 변경은 없다.
- 지정 검사·입력 해시 영수증·전후 표·미확인은 `.sol-logs/BT-INTEG-FIX-F2/REPORT.md`에 남긴다. 구현자 근거이며 Opus 5.5 서브에이전트의 정식 검수는 별도다.

## 2026-10-26 Codx — BT-INTEG-FIX-F1 구현 근거

- Opus 통합 검수 결함 1과 비차단 낙폭 부호만 `report.rs`에서 수리했다. 화면의 주기 13종·세션 7종·시장 분기·상장 확인 3종 및 지정된 체결 방식 용어를 표시용으로 적용하며, 계산·저장 계약과 화면 소스는 유지한다.
- 주기 미등록 값은 화면처럼 원문, 세션은 「거래 시간대 미확인」, 시장은 `us` 외 「국내 주식」을 쓴다. 체결 방식 미등록 값은 지정대로 「체결 방식 미확인」, 화면에 별도 미등록 문구가 없는 상장 확인 값은 기존 원문을 보존한다.
- 변환표 단언 시험 1개와 기존 report 모듈 필터 검사·입력 해시 영수증·PDF 텍스트 확인의 실제 결과는 `.sol-logs/BT-INTEG-FIX-F1/REPORT.md`에 보존한다. 자체 정식 검수는 하지 않았으며 Opus 5.5 검수·최종 후보 검사·원격 반영·배포는 별도다.

## 2026-10-26 Codx — BT-INTEG-FIX 통합 조정 (구현 근거)

- `fa19a223`의 A·T·PDF 통합 소스를 확인해 PDF 항목명 3개를 화면·서버 안내의 최종 용어에 맞췄다. 수집 관측 라벨 3개와 `invalid_projection`의 관리자 문의 안내는 기존 표와 시험 안에서 보완했다.
- LEAN의 HTTP 400 안내·`details.error_code`, Rust의 HTTP 200 실패 안내·최상위 `error_code`, 작업 상태의 한국어 오류를 화면의 공통 클라이언트·`userMessage`·실행/재연결 호출자가 소비한다. 진행 로그는 한국어이며, `strategies.go`의 직접 예외 원문 응답은 이미 제거돼 해당 경로는 수정하지 않았다.
- 요청된 통합 검사·입력 해시 영수증·초기 실패와 재실행 원인·소스 근거는 `.sol-logs/BT-INTEG-FIX/REPORT.md`에 남긴다. 구현자 근거이며 Opus 5.5 정식 검수·최종 통합 게이트·원격 반영·배포 판정을 대신하지 않는다.

## 2026-10-26 Codx — QA-B-FIX-A-F3 구현 보완

- A-F2 Opus 검수의 종목 접두어 안내 소실을 공통 메시지 판별기에서 수리했다. 접두어는 판별할 때만 제거하며 서버의 내부 흔적 판별은 복제하지 않는다.
- 관측 카드의 옛 수치·원본 시각과 완료 취소를 유지하면서 `degraded_reason`의 기존 한국어 라벨을 한 줄 표시한다. 미등록 값은 기존 일반 문구를 쓴다. `cap_reached`와 `invalid_projection`도 기존 라벨 표에서 보완했다.
- 희소 파일을 실제 `checkpoint::read`·`campaign`·`load_members`에 넣는 디버그 시험 1개로 공통 예산·초과 분류를 확인한다. 대형 시험 2개와 서버 소유 파일은 수정하지 않았다.
- 명령·입력 해시·종료·선택 수·원문 증거는 작업 공간 `.sol-logs/QA-B-FIX-A-F3/REPORT.md`와 영수증에 보존한다. 정식 검수는 Opus 5.5 서브에이전트 담당이며 통합·push·배포는 별도다.

## 2026-10-25 Codx — QA-B-PDF-F1 구현 근거 (정식 검수 아님)

- 선행 Opus 낮음 L1~L3와 TEXT-110 범위만 수정했다. 화면의 `net_profit_percent`는 「총 수익률」이라 PDF도 이를 사용했고 「최대 낙폭」「샤프 비율」「체결 거래」「시점별 유니버스(PIT)」를 같은 이름으로 맞췄다. 화면 PDF 안내의 Rust 전용 경계는 현행 동작과 맞아 수정하지 않았다.
- FontFile2 `/Length`=697,028, `/Length1`=2,054,744이며 압축 해제 결과는 번들 TTF와 바이트 일치했다. 생성 PDF는 701,640바이트이고 같은 입력 두 출력의 SHA-256이 같다. `pdftotext` 1회 추출로 한국어 항목·전략명 11줄을 대조했다. 빈 값 뒤 공백을 제거하는 추출기 특성에 맞춰 검증 보조 스크립트만 보정하고 같은 추출물을 재사용했다.
- 제품 소스·검사 입력 해시·실제 명령·원로그·산출물은 `docs/jobs/todo/QA-B-PDF-F1/`에 보존한다. 자체 교차 검수·통합·push·배포는 수행하지 않았고 Opus 5.5 정식 검수는 별도다.
- 전체 `cargo test --locked` 1회는 exit 0, 1,617 passed·0 failed·12 ignored였고 환경 실패는 없었다. `.target`은 검사 후 삭제했다.
- Jev 1차 도구는 필수 검사 누락 0이나 coverage·요구별 근거를 insufficient로 분류해 unverified다. 이를 통과나 확정 제품 결함으로 바꾸지 않고 실제 소스·원로그와 함께 Opus 검수로 인계한다.

## 2026-10-25 Codx — BT-P4-F1 문서 수리 (Astra 재검수 대기)

- `bf8b1d63` 초회 Astra 검수의 F1(신규 중간·차단: LEAN KRX 전용 경계 누락)과 F2(기존 낮음: 토큰 캐시 파일명)를 문서로 수리했다. Gateway의 Rust 분기·LEAN 직접 거부와 앱키 지문 파일·prod 호환 이행을 코드 원문으로 대조했다.
- BT-P4 삭제 1,614줄 중 엔진 선택·거래소 축·라우팅·거부 식별자 일치 287줄을 한 번 훑어 YAML 자동 선택·historical event 거부·미장 ET 세션·Rust 비교 조건도 복구했다. 폐기 WTS 경로와 현행 코드에 어긋나는 부모 서술은 복구하지 않았다.
- 저장소 계약 1회 199+431=630건 통과. 문장별 코드 위치·선택 수·종료·상대 링크 결과·입력 해시·로그는 `docs/jobs/todo/BT-P4-F1/REPORT.md`와 동반 산출물에 남긴다. 자체 교차 검수·통합·push·배포는 수행하지 않았으며 Astra 재검수와 총괄 판정은 별도다.

## 2026-10-25 Codx — BT 묶음 판정·기각·실측 취합

범위는 `bt-int` 5640cd8d까지 C1~C5·P1~P3·P2-F1~F6·AU-B이며 P4 자체는 정식 검수 대기다. 아래는 제공된 고정 검수 결과 취합이고 이 잡에서 자체 교차 검수·운영 재현을 하지 않았다. 상세 근거는 `docs/jobs/todo/plan-bt-collect-20261022/`의 PLAN-v0.3·각 review-BT-*와 `BT-P4/` 인계에 보존한다. 옛 기록의 검수 대기·초기 결함은 아래 후속 판정으로 구분한다.

- C3: 수집 대상 유일 입력·동결 계획/분모·레그 직전 제외·미장 전체 자가 시작·창 폐지·정기 갱신 양보를 반영했다. F1의 국장 부분 런이 전체 재적재 대기를 소모하던 비차단은 C3-F2에서 런 범위로 제한했다. `RemoveKeys`를 못 읽는 구 바이너리 rollback 제한은 출고 런북에 남겼다.
- C4: 처음에는 종목명 D/M/W와 봉 토큰을 혼동해 완료 키를 광범위하게 지우는 차단이 있었다. F1은 키 형식의 종목 위치만 비교했고 복제본 완료 키 48,912→48,908에서 D 4개만 제거됨을 확인했다. 정지 확인·잠금 밖 저장 목록/30초 캐시·기동 reset→trash→WAL·207도 수리했다.
- **판단 철회:** 복원 종목을 목록→전체 재적재에서 빼자는 C4 결함7 판정은 휴지통 기간 결손을 남기므로 F1 검수에서 철회했다. F2는 복원 종목도 재적재에 포함했다. 과거 history의 500→409 not_collected·일일 pending 복원·LS 비밀 부재 선점검/유계 실패 대기를 함께 수리한 뒤 C4 전체 Opus 최종 통과(dccc66f6)다.
- C4 복제본: 기준선 47.7분·deleting 정산 포함 45.3분, WAL 29,769개·약 108GB 읽기였다. ① 이행, ③ 숨김→복원→영구 삭제→재기동→재추가, ④ WAL 되살아남 방지, ⑤ 비대상/휴지통 결손 거부를 확인했다. 비일관 사본 대조 보류 1,773건은 제품 결함으로 판정하지 않았다. ② 실제 캠페인 재개는 LS 부재로 미확인이다. LS 부재의 밀집 실패 루프는 F2 수리 후 liveness 500ms 내 응답으로 확인했다.
- C5: 고정 8c324f3e Astra 통과, 차단·확정 비차단 0. 207 성공/실패/미실행 분리·pending만 새 키, 삭제 제한·만료 복원 비활성·느린 조회 공유 Promise를 확인했다. 모바일 가로 밀림 의심은 412px·4상태 넘침 0px 실측으로 기각했다. 오프라인 브라우저 통과를 실제 수집·nginx 운영 인수로 확대하지 않는다.
- P2: Redis 서비스·클라이언트 0과 삭제 대상 소비 부재를 확인했다. F3의 낡은 모바일 「설정 열기」 단계 조건은 F4에서 해소했다. F4는 공개 examples→registry→OpenAPI 자기 순환 삭제를 검수했고 보안 경계 단언은 유지했다. F5 삭제 84건·F6 미사용 7건+C1 진단 14건은 운영/백테스트 호출자와 원문별 근거로 정당 판정했다. F6 dead_code exact 151→130·유지 57건은 배선 완료 선언이 아니다. F4~F6 Astra 통과, 새 차단·비차단 0이다.
- AU-B 결정 정본: 같은 날 앞선 KRX 정의를 최종 사용자 재정정(가격 15:30·거래량 하루 전체·20:10 이후 확정)으로 대체한다. 증권사별 공식 수수료·날짜별 법정 세금·슬리피지 0은 엔진 공유 표를 쓴다. WTS 재사용·삭제 경로 복원·미장 고정 안전창은 현행 운영안으로 쓰지 않는다.

살아 있는 비차단·운영 미확인은 backlog에 분리했다. 이 취합은 각 브랜치 통과를 최종 통합 후보 통과·Claude 감사·배포 승인으로 바꾸지 않는다. 원시 로그·전체 명령은 상시 문서에 복제하지 않는다.

## 2026-10-25 Codx — BT-P2-F6 (정식 Astra 검수 대기)

- 최신 총괄 판정에 따라 C1 진단 수락 경로 14건과 전용 시험을 함께 삭제했다. anchor 수락·epoch/revision·ns 올림 로직을 시험 fixture로 복제하지 않았다. 혼합 시험의 canonical revision/진단 메타데이터와 현역 C1 보호 단언은 유지했다.
- 삭제 가능 7건을 정리하며 six-entrypoint의 periodic 부분과 historical event 거부를 유지했고, series fixture를 명시 세션 하위 로더로 연결했다. dead_code exact 151→130, 유지 57건만 근거 사유 갱신; 일반 경고 허용량·다른 도구 기준선 불변.
- 전체 Rust 1회: 1,628건 중 1,616통과·0실패·기존 ignored12. clippy 신규·증가0, drift9파일 차이0. 저장소 계약 1회에서 폐기 안내문 단언1이 실패해 그 단언만 제거하고 선택1건 통과; 기존198건 재사용+미실행 backtester431건 통과로 총630건 근거 확보. 마지막 cfg(test) 미사용 import 제거 뒤 컴파일만 재확인했다.
- 폐기 단언별 대상 소멸 근거·기준 원문/해시·실행 로그·검사 수는 `docs/jobs/todo/BT-P2-F6/`에 보존한다. 자체 교차 검수·push·통합·배포는 수행하지 않는다.

## 2026-10-23 Codx — BT-P2-F4 (Astra 교차 검수 대기)

- `examples_llm` 제품 런타임 소비자 0을 확인해 표본·registry·OpenAPI 생성 사슬 674파일을 은퇴했다. 폐기한 단언/예외의 대상 부재 증거와 1,557건 기준선 제거(2,722→1,165)는 작업 증거에 저장했다. N18·모의계좌·직접 호출·writer 권한 경계는 보존하고 OpenAPI 문서 정책 단언의 근거를 broker README로 옮겼다.
- `client.py`, `providers/base.py`, `korean_market.py`는 공개 export 및 optimizer 소비 때문에 보존했다. 모바일 `설정 열기` dialog는 현 화면에 없고 `설정 보기`는 인라인 설정으로 스크롤한다. N13 의존성은 격리 복사본을 사용한다.
- repository contracts architecture 200/backtester 430, Gateway Go 383, drift 9파일·차이 0, 환경 예시 77, tsc 2곳·Compose 통과. 상세 명령·로그·대상 부재 증거는 작업 공간 `docs/jobs/todo/BT-P2-F4/`에 보존. N13·정식 검수 결과는 후속 인계 기록으로 연결하며 push·통합·배포는 하지 않았다.

## 2026-10-19 Codx — TEST-HYGIENE-CANDLE 국소 수리(정식 검수 미실행)

- N13 U11 읽기 6파일(514,570 bytes)은 지정 원본과 바이트 SHA 동일하며, intraday_document 9파일의 ignored report 읽기는 추적 baseline `/summary` 전체 객체를 fixture 하나로 복구했다. skip·기대값 약화 없이 Python AST의 경로 대입 외 동일성과 Rust 사례 본문 동일성을 확인했다.
- 두 WF1 owner reopen 실패는 병렬 owner-admission의 clone→exec 사이 inherited flock FD로 확정했다. 서로 다른 worktree 내부 root에서 OwnerBusy/EAGAIN(11)을 포착했고 execve 3초 지연 trace가 원인을 분리했다. 각 WF1의 store를 exec 후 exact-test 자식에서 생성하도록 격리했고 제품 lock/원장 동작은 수정하지 않았다.
- 자연 UTC Rust 스위트는 전후 각4회 모두110통과/기존ignored1(실패0/4→0/4); 같은 exec 지연 제어 조건30회는 WF1 포함 스위트 실패30/30→0/30(개별59/60→0/60)이다. Go는 최상위7/하위포함15, 이관 Python은11 통과했다. 중단한 before-05는 표본에서 제외했다. [보고서](../.sol-logs/TEST-HYGIENE-CANDLE/report.md), [원문·탐색·명령 근거](../.sol-logs/TEST-HYGIENE-CANDLE/evidence.md), [최종 검사 요약](../.sol-logs/TEST-HYGIENE-CANDLE/verification-summary.json)을 참조한다.
- 사용자 다른 모델 금지로 Jev/정식 검수는 미실행이며 이 결과는 통합 후보 validate-all --full 통과가 아니다. 공용 Git index.lock 읽기 전용으로 보존 커밋이 막혀 변경만 남겼다. 운영 쓰기·push·출고는 수행하지 않았다.
## 2026-10-19 Codx — DEPLOY-KEYS-F2 국소 수리(정식 재검수 대기)

- `os.write`의 반환 길이를 소비해 전부 쓰고, 중간 실패·0바이트 쓰기에서는 교체 전에 오류를 내며 기존 파일과 임시 파일 정리 계약을 유지한다. `.env` 주석 제거 후 빈 값은 보존하고 `$` 값은 모든 파일 쓰기 전에 거부한다.
- 추가 시험 4건·직접 관련 기존 시험 6건이 통과했다. 지문 계산 삭제·변경 건수가 0인 재시도의 지문 전달 생략·단일 쓰기 복원·기존 파서 복원·보간 거부 제거 변이 5건은 각각 선택 1건에서 실패했다. 실제 docker 대신 fixture 실행 파일만 호출했다.
- 명령·exit·건수·입력 해시·되돌림 diff는 `.sol-logs/DEPLOY-KEYS/f2/evidence.md`, 6줄 인계 요약은 `.sol-logs/DEPLOY-KEYS/report-f2.md`에 보존한다. 운영 비밀 접근·실제 배포·다른 모델 호출 없이 지정 수리만 수행했다.

## 2026-10-19 Codx — CALIMP-P3-CANDLE-F2 구현 근거(정식 검수 대기)

- A′는 시장 현지 마지막 valid 확인일+7일까지만 과거 만료·경고를 면제한다. D는 저장된 projection/전체 행 대조로 재생만으로 unknown을 승격하지 않으며, E는 Rust producer의 기존 행별 실패 강등을 유지하고, 정상 보존행에는 재검증 결과의 runtime verified 값을 이어받아 writer의 전체 설치 중단을 수리했다. Rust replay cache는 import 재생과 expires를 그대로 호출한다.
- 추가 반례·되돌림 변이·지정 세 언어 검사·입력 해시는 `.sol-logs/CALIMP-P3-CANDLE/report-f2.md`에 기록한다. 사용자 금지에 따라 다른 모델/Jev·운영 접근·출고는 실행하지 않는다. held 뒤 누락 연도 복구 한계는 런북·backlog에만 이월한다.

## 2026-10-19 Codx — CALIMP-P3-CANDLE-F1 수리 근거(정식 재검수 대기)

- 지난 날짜에도 7일 만료를 적용하고 새 묶음의 누락 행을 삭제하던 원인을 수정했다. KR KST·US America/New_York의 오늘 이전만 만료·48시간 경고에서 제외하며, held/stale와 무결성 검증은 유지한다. 누락된 지난 행은 원 proof/묶음을 재검증하고 최신 철회를 적용하며, 누락 미래 행은 미확인이다. 자정에는 캐시도 재평가한다.
- 첫 받기 실패 뒤 5분 간격 최대12회 재시도·성공 중단, state/원장 참조+최근3개 묶음 보존을 연결했다. 정리 오류는 정리만 중단하며 실패한 후보의 미참조 묶음도 같은 정리 대상이다. 동결 런북은 provider-cache/provider-raw를 포함한 실제 원장 또는 완전한 사본만 허용하도록 명시했다.
- 지정 반례와 되돌림 변이20건, 요구된 Rust·Go·Python 검사 명령/선택 건수/입력 해시/로그·초기 시험 실패는 `.sol-logs/CALIMP-P3-CANDLE/report-f1.md`와 `f1/`에 보존한다. Rust의 기존 사본 게이트2건(ignored)과 Go의 승인 사본 전용 검사1건(skip)은 입력 미제공으로 제외됐으며 운영 자료를 읽어 채우지 않았다. Python은 단일 묶음 그림자 변환기로 원장 보존 writer가 아니므로 A/C·철회만 적용하며 B는 Rust writer와 Rust/Go reader에서 처리한다.
- 다른 모델/Jev 호출은 사용자 금지로0이다. 실제 Git common-dir가 허용 쓰기 경로 밖이라 staging exit128(read-only); 작업 변경만 보존했다. 운영 쓰기·원격 반영·재기동·출고는 하지 않았으며 정식 재검수는 Opus 담당이다.

## 2026-10-19 Codx — P8-U10-F6 국소 구현 근거(정식 검수 대기)

- 실제 고정 input·cont12 정지 state·db4365949bb3 manifest를 읽어 작업 폴더의 사본에서 검사했다. 감사 누계10·001440 미해결1·calls27414/잔여38122를 유지하고 STOP하지 않으며 원본 세 파일 해시 불변·네트워크0이다. 운영 재개 검증은 아니다.
- 신규 실패는 공개 시세 HTTP 상태·broker code·본문 원바이트 SHA-256·Retry-After·transport/read/parse 분류를 예약·커서·UTC 관측 시각과 불변 결속한다. 자유문 본문·인증·계좌 필드는 저장하지 않는다. 일반 수집 요청은 기존 오류 경로를 유지한다.
- 저장 빈도 축소는 채택하지 않았다. 인증 좌표 요약 GET으로 작은 합성 manifest(21,933 bytes, 12좌표)의 전체 파싱12→1회·25.052→3.535ms를 측정했다. 운영216좌표는 코드상216→1회이며 전체 수집 속도 실측이나 ETA가 아니다.
- Python34·Rust28·Go25(named/subtest 포함, 최상위9) 통과, 입력 해시·명령·로그·실패 이력은 `.sol-logs/P8-U10-F6/report.md` 및 영수증 참조. 공용 Git 디렉터리 쓰기 제한으로 검사 영수증만 worktree 내부에 저장했다. 다른 모델/Jev 호출은 사용자 금지로0이며 Opus 정식 검수·총괄 최종 검사·운영 반영은 별도다.

## 2026-10-16 Codx — Candle U10 복구 수리 검수·적용·원 설정 복원

- 고정 제품 `9d331266e9e6bd230e3f286d4cb8a81d1085b0d3`는 `98fc70c5` 기준 4파일/66줄 추가·9줄 삭제다. 독립 Sol 검수에서 첫 후보 `5efa63f9`의 B1(F3 E1 복구 오류 계약)·B2(정확 WAL 소유자 검사) 두 결함을 수리한 뒤 [후속 소스 검수](../../mytradingdesk-backtest-wt/rv-u10-scoped-recovery/.sol-logs/P8-U10-SCOPED-REVIEW-F1/result.json)를 통과했다. 새 scope 회귀는 1건이며 Rust 6건·scanner 4건의 실제 PASS와 입력·로그 SHA를 확인해 재사용했다. clippy 0·baseline 0, 신규·증가 경고 0이다. 기존 full/TZ 등은 영향 없는 유효 증거만 범위별 재사용했으며 새 literal full 통과나 원격 push를 주장하지 않는다.
- 실제 7이미지 build exit0과 로컬 main `ce77a8fd`의 기존 문서 2개·제품 4파일 보존을 확인했다. 첫 동일 9d Core의 healthy를 인수하고 binding 1회 뒤 whole ledger/generation 불변을 확인했다. 기본 nonloss는 4467건/보호 4449건/손실 0이었다. 후속 정상 projection은 generation 5478개 entry/proof·방향·clock 일치를 확인했고, 최종 write-free는 5416건/보호 5416건/손실 0·차이 0이었다. write-free 전후 whole ledger/generation/binding SHA는 같다.
- 원래 같은 U10 run/artifact의 실제 적용은 새 inspection 없이 calls 489·applied 2·settled 2·unsettled 0으로 성공했다. 두 canonical은 각 candidate SHA, 두 application backup은 original SHA와 일치하며 원 manifest·artifact·US113·U30 현재 CSV와 원 백업을 보존했다. 마지막 Core만 교체해 auto3 원값 true/1/1·RUST_LOG=info·SEEDfalse와 이전 actual env fingerprint를 복원했다. 최종 교체 Core의 native healthy·양 reader/generation·보존 인수: **2026-10-16 04:32:14 KST 읽기 전용 인수 완료(동일 Core instance/restart 0·Go/Rust 9d·같은 현재 generation/binding·보호 126파일 일치, [실제 인수](../../mytradingdesk-backtest-wt/rv-u10-scoped-recovery/.sol-logs/P8-CANDLE-9D-RELEASE-PREP/final-restore/final-native-acceptance.json))**.
- U30 역사 깊이 품질 차단은 별도 backlog로 유지한다. 장시간 기동·실패 원문·PID·관측 이력은 [진행 기록](../../mytradingdesk/PROGRESS-2026-10-15.md)과 [운영 산출물](../../mytradingdesk-backtest-wt/rv-u10-scoped-recovery/.sol-logs/P8-CANDLE-9D-RELEASE-PREP/final-restore/final-restore-coldstart-handoff.json)에 보존하며 영구 문서에 로그를 옮기지 않는다.

## 2026-10-15 Codx — Candle nft 호환·부팅 복구 후 인수

- 기존 nft 1.1.6 출력의 선언 유형 순서만 달라졌다. Sol의 정규화 3줄과 합성 회귀 1건을 독립 Astra가 고정 SHA로 검수했다. 전체 script에서 해당 부분 외 바이트 불변, 기존 fixture·Go consumer 지문 유지, 실제 kernel JSON을 새 함수로 읽어 기존 기대 SHA 일치를 확인했다. Jev의 근거 부족 원결과는 보존하고 전체 원문·실행 영수증으로 보충했다.
- 지정 통합 Sol의 main 적용은 GitRO exit128이었다. 승인된 Root 정확명령 대행으로 script/test 두 파일만 로컬 955fff01에 반영했다. 기존 정상 refresh와 다음 timer 모두 exit0, boot ID·기대 지문·state ready·coordinator healthy를 인수했다. 기존 bootstrap 고정 state-file host drop-in도 이번 부팅에서 정상 기동했다. 부팅 수리와 NFT 수리 네 파일은 원 작업 브랜치 caa1d071에 보존했고 사용자 .codex 설정 변경은 제외했다.
- 제품 runtime e26과 원격은 그대로다. core는 동일 PID로 약 40분간 기동 복구를 진행한 뒤 healthy가 됐다. U30 원 run의 receipt는 이번 재부팅 전 13:38 mtime의 Settled/receiving=true이며 원 CSV/WAL 백업 두 SHA가 일치한다. 새 GET에서 applying=false·unsettled0·paused/drained·writers/inflight0을 확인했다. 수신 완료와 ACK 성공으로 확대하지 않으며 ACK를 반복하지 않는다.
- 소스 검수는 WTS `.worktrees/rv-nft-order-20261015/.sol-logs/P8-NFT-ORDER-REVIEW/candle-result.json`, 운영 인수는 WTS `.git/agent-ops/recovery-20261015/nft-host-recovery-acceptance.json`, 상세 원문은 Candle `p8-official-integ/.sol-logs/P8-CANDLE-NFT-HOST-RECOVERY/`에 보존했다. 신규 제품 full·U10/U30 시험·US 나머지 5일은 별도 미완료 작업이다.

## 2026-10-15 Codx — Candle 공식 달력 통합 소스·full 수리 검수 취합

승인된 제품 후보는 `0bc266e82d76854ca5ab92cf92ad9eb5026a0d44`다. 사용자 승인으로 Codx가 총괄 대행했으며 Astra 구현/Sol 독립검수 예외와 기존 서명을 유지한다. [C2-F2 감사](jobs/todo/split-review-candle/official-calendar-c2-f2-review-20261014/root-source-audit.md), [full 수리 source 검수](jobs/todo/split-review-candle/candle-full-repair-review-20261015/report.md), [고정 결과 JSON](jobs/todo/split-review-candle/candle-full-repair-review-20261015/result.json), [full 입력 재사용 범위](jobs/todo/split-review-candle/candle-full-repair-review-20261015/full-input-reuse.json), [배정/Jev 원기록](jobs/todo/jev-routing-log.md)을 연결한다. 이 문서 취합은 제품 알고리즘의 추가 변경이나 전체 full 통과 판정이 아니다.

- 공식 권위는 검증된 규정·연간표·시행일·공식 원문으로 판정하며 key 없는 bootstrap이 실제 수집이나 미래 실제 체결 확정을 뜻하지 않는다. 과거 공식 자료·2016 첫 기간/UTF8/목록·2912 날짜의 유효 증거는 불변 입력 범위에서 재사용하고 특별시간 unknown은 숨기지 않는다.
- 저장본 metadata-free v2 판독과 신규 schema2/3 write의 revision/holiday raw 검증을 구분한다. v1 별도 처리, official 증거의 legacy 위장 거부, duplicate/boundary/weekend/cap와 read1/2/3·write3·cache1/2 계약은 유지한다. 원장 충돌은 현재 공식 권위·관측 좌표/방향/시간·raw 재생 일치 없이 삭제하지 않는다.
- US 합성 fixture는 replay 가능한 KIS raw·요청/SHA/종결 증거를 갖추도록 수리했고 midnight/weekend advance=2 및 증거 없는 advance=0·중복 방지 기대는 유지했다. IGW40011 qrycnt 타입 오류와 LS 5xx는 확정 휴장 근거가 아니다. 생산 US parser/reader·advance 알고리즘은 해당 fixture 수리로 바뀌지 않았다.
- 수리 source 검수는 Rust unique8/Python unique3의 실제 유효 범위와 독립 표본2를 확인했다. 공식 fixture 3개의 exact 자식 실행은 부모 건수와 중복 합산하지 않는다. ignored 역사 새 harness 미실행을 과거 2912 증거로 대체해 실행했다고 쓰지 않는다. 최종 full은 변경된 ledger/verifier 전체 영향, 기존 gateway의 archived JSON 누락과 미도달 shell/Rust/P0/clippy/Go/Ruff/TypeScript/discovery/frontend 단계를 별도로 닫아야 한다. 현재 full의 원명령·source/fixture SHA·선택/pass/fail/skip·exit는 `.sol-logs/P8-CANDLE-FINAL-GATE/`가 정본이다.
- [snapshot 최종 보고서](jobs/todo/split-review-candle/u10-exec/snapshot-final-20261015/report.md)의 원본/사본 manifest SHA는 `6a2ee0a9bf5935980320393481e1127e01bce634263ec2aca638dced783dfc9b`, 파일바이트 `106357053363`, 항목 `1312139`다. SHA/size/metadata 불일치0과 483 비지원 nonempty D/4920 영문자 W/M/Y 보존이 확인됐다. 비밀·token·env는 제외했고 현재 8개 candle 서비스의 stopped/paused는 계획된 출고 대기다. 복구 리허설·U10 stage1 전체 완료·새 image/runtime 인수로 확대하지 않는다.

후속은 Root 최종 gate 뒤 최종 source image7 build와 실제 main/env/프로젝트 디렉터리 `./`, 포트3097/3098에서의 기동·official 전환·손실 가드·고정입력·별도 trial이다. 이 검사 작업은 이를 실행하지 않으며 본실행11D/23WMY와 WTS 통합 판정도 하지 않는다.

- 2026-09-27 Codx: CAL-0f 구현 판단(정식 검수 아님) — 하루 1회 송신을 유지하고 BASS_DT exact-date 첫 페이지를 채택했다. 완료/스키마 캐시 플래그를 신뢰하거나 연속 조회를 늘리는 대신 HTTP·요청 튜플·요청 해시·원본 해시·페이지 스키마를 양 언어에서 재검증한다. 다른 날짜 행과 원본 없는 emergency 우회는 증거에서 제외한다. 운영 사본 9/22~25 공통 fixture, 9/24·25 재조정·원본 불변·충돌·재생 검사는 `.sol-logs/CAL-0f/CAL-0f-report.md`에 기록한다. Opus 정식 검수·통합·배포는 별도다.

## 2026-09-29 Codx — CAL-0k 보정 2 구현 근거(정식 검수 아님)

- Opus r2 K2: 기준 b44f6e28의 `coordinate_retry::`는 7 passed / 1 failed, 기존 N7S9 보호 POST→dispatcher 테스트에서 503 물리 송신 기대 1 / 실제 0. 수동 실행만 기존 `collection_gate::scope`로 감싼 판별 실행은 기대값·fixture 변경 없이 8 passed / 0 failed여서 배치 건강 키 대기가 원인임을 확인했다.
- N7S9 정본 `docs/jobs/todo/n7s9-lrh-execution-20260920.md` §5.3의 단일 dispatcher·UPDATE_RUNNING·native intent fsync·기존 예산/기한을 유지한다. 수동 명령은 배치 병렬 worker가 아니므로 배치 capacity 대기만 제외했다. 실제 키 건강 판정·TR pacing·signed window는 코디네이터에서 유지한다. 자동 캠페인·daily retry·UC-3 게이트는 그대로다.
- 적재 실패는 매 호출마다 실제로 재확인하되 root·daily/period별 같은 원인은 오류 경보를 반복하지 않고 5분마다 info 요약한다. 첫 실패·원인 변경은 error, 복구는 info로 기록한다. 파일 보존·송신 차단 의미는 유지하며 상태 전이/요약·6종 실패 복구를 검사한다.
- 요청 검사·선택 건수·원 로그·입력 해시와 미확인은 `.sol-logs/CAL-0k/fix2-report.md`에 기록한다. Astra 구현분의 Opus 재검수와 Claude 최종 판정은 별도다.
# 중요한 판정·기각·운영 교훈

정책은 PROJECT_RULES.md, 실행 절차는 해당 런북이 정본이다. 여기는 근거·기각·적용 한계를 기록하며 원시 로그와 정상 결과를 반복 누적하지 않는다.

## 2026-09-24 Claude — LS SC1/AS1 은 구독 칸을 먹는가(Gemini `ls-notice-slot`)

- 체결통보 전용 연결은 앱키당 3세션 중 1개를 쓴다(9/23 공지 「세션: 계좌(앱키)당 3개」 + `ls_fill_hub.rs`) — 확실.
- 「구독」은 TR×종목 단위(9/23 공지 인용 「동일 종목의 다른 실시간 구독 경우 개별 구독 적용 ex) US3 + UH1 = 2건」, Gemini 인용·Claude 재대조 못 함). 계좌 TR(SC0~4/AS0~4) 예외 문구 없음 → 200칸에 1건씩 센다고 **추정**. 2025-03-17 공지의 IP 초당 100회는 「TR코드 구분 없이 모든 실시간 요청」(원문).
- 200칸 제한은 10/1 적용이라 지금 실측 불가 → 10/1 뒤 LS #2 키로 200건 + SC1 등록 실측(backlog). 현재는 SC1/AS1 이 코어 전용 연결에 2건뿐이라 피드 예산과 무관.

## 2026-09-24 Claude — 한투 호가·체결통보도 세션 41칸을 먹는다(실측)

- `scratchpad/kis_slot_kinds_test.py`(등록·해제만, 키·HTS ID 미출력), 한 세션: 체결(H0UNCNT0) 40 성공 → 호가(H0UNASP0) 1 성공(41) → 호가 1 더 `OPSP0008 MAX SUBSCRIBE OVER` → 41칸 찬 상태에서 체결통보(H0STCNI0) `OPSP0008` → 체결 1 해제 뒤 체결통보 `SUBSCRIBE SUCCESS`. 판정: 세션 41칸은 체결·호가·체결통보를 가리지 않고 (TR, 키) 등록 1건마다 1칸. 정리 해제까지 확인.
- 체결통보는 HTS ID 와 짝인 앱키(주문 키)에서만 된다: 구독 전용 키(KIS_WS_APP_2)로 등록하면 `OPSP0017 htsid가잘못되었습니다` 뒤 서버가 연결을 끊는다.
- 공식 예제 `examples_llm/kis_auth.py:764` 의 「40 상한」은 등록 건수가 아니라 구독 함수(TR 종류) 개수(`open_map` 키)를 센다 — 서버 한도의 근거가 아니다.
- 한 연결 공유(backlog) 시 한투 #1 예산: 41 − 데스크 1 − 체결통보(국내 H0STCNI0·해외 H0GSCNI0) 2 = 38.

## 2026-09-24 Claude — 한투 공식 예제의 체결통보·시세 한 연결 처리(Gemini `kis-notice`, 원문 대조)

- 공식 예제 `legacy/websocket/python/ops_ws_sample.py`(148 `websockets.connect` 1회, 170~179 H0STCNT0·H0STCNI0 함께 등록)와 `examples_llm/kis_auth.py`(764 등록 40 상한, 771 연결 1회에 open_map 전부 등록)는 **한 연결에 시세와 체결통보를 함께** 싣는다. 체결통보 때문에 시세를 끊는 코드는 없다(검색: examples_llm·legacy 파이썬). 앱키당 1세션 공식 문구는 없다(9/24 실측 OPSP8996 뿐).
- 판정: 현재 「#1 구독 양보」는 피드·코어가 다른 프로세스라 생긴 차선책이다. 공식 방식(한 연결 공유)으로 가려면 한 프로세스가 한투 주문 키 연결을 소유해 체결통보를 다른 쪽에 넘겨야 한다 — 주문 체결 경로 변경이라 계획·검수 대상(backlog).

## 2026-09-24 Claude — 한투 실시간 한도 실측과 LS 등록 제한 원문

- **한투 실측(`scratchpad/kis_ws_limit_test.py`, 읽기 전용, 두 구독 키·같은 공인 IP)**: 두 키가 동시에 H0UNCNT0 40건씩 80건을 0.002초에 등록 → 80건 모두 `SUBSCRIBE SUCCESS`(IP 단위 거절 없음). 한 세션에 5건 더 → 41번째 성공, 42번째부터 `OPSP0008 MAX SUBSCRIBE OVER`(세션당 41). 같은 앱키로 두 번째 세션 → `OPSP8996 ALREADY IN USE appkey` 후 연결 끊김, 첫 세션 유지(앱키당 1세션). 판정: 주문 키 '구독 겸용'은 코어 주문 체결통보와 한 세션을 다툰다 → 양보 규칙.
- **LS 원문(포털 공지, 2025-03-17 「실시간 등록 요청 제한 안내」)**: 「제한기준: IP (TR 구분 없이 모든 실시간 요청), 초당 등록 100회 제한, 100회 등록 후 1초간 등록 요청 제한」. 여러 키 세션이 동시에 등록하면 넘는다 → 프로세스 공용 80/s.
- **REST 제한 단위(Gemini `rest-rate-limit-units`)**: LS·한투 모두 IP/앱키 단위를 밝힌 공식 문구 없음. LS 차트 TR 은 2026-06 카탈로그 기준 초당 1건(2025-11 유량 확대 뒤에도). 한투는 「신규 신청 3일 초당 3건」 공지로 앱키 단위로 보이나 IP 부정 문구 없음. 병렬 수집 효과는 두 번째 LS 키로 실측해야 한다(미실행).
- **KIS 최소화 제거(사용자 결정 9/24)**: 「LS 가 종목 제한을 둬 가치가 낮다」. 한투 REST 시세·봉 수집을 허용하는 방향 — 실제 수집 경로는 별도 계획(아직 구현 없음).

## 2026-09-24 Claude — F1 옛 샤드 정리와 B 한투 실시간 (사용자 지시: Codex 복구 전까지 Claude 직접 구현)

- **한투 한도 원문(Gemini `f1-b-kis-ws-limits`, 모델 gemini-3.1-pro)**: 세션당 구독은 공식 GitHub 예제 `examples_llm/kis_auth.py` 가 40 초과를 거절하는 것이 유일한 공식 근거다. 「41건(시세 40+체결통보 1)」은 비공식만. 앱키당 세션 수·approval_key 재발급 시 기존 세션 영향·9/16 유량 공지 본문은 미확인(포털 SPA·비공개). 그래서 키당 세션 1·세션당 39로 둔다.
- **설계 판정**: 한투 프레임을 LS 본문 이름으로 옮겨 적어 기존 경로를 재사용했다 — 공급자별 정규화를 새로 두면 봉·신선도·영수증 계약이 갈라진다. 미장 레코드는 예제(SYMB 시작)와 포털(RSYM 선행) 순서가 달라 선행 1칸을 실시간 키 모양일 때만 받는다. 거래대금은 단위 미실측이라 싣지 않는다(국장 LS `value` 는 백만원 실측, 한투는 미상).
- **코어 경계**: 분봉 영수증 검증(`series_fetch.rs`)이 공급자를 `ls` 로 고정해 한투 봉을 거부할 수 있었다 → 봉의 `source` 로 공급자를 고른다. 그 밖의 `provider: "ls"` 는 테스트 코드였다.
- **방화벽**: 사용자 「한투 실시간 방화벽도 열어」 — `mtd_ls_egress` 는 8080·9443 LS 대상만 거절하고 21000 은 규칙이 없다. 피드 컨테이너 네트워크 네임스페이스에서 `210.107.75.39:21000`·`210.107.75.32:9443` TCP 연결 성공(9/24 실측). 규칙 변경 불필요.
- **검수 상태**: 전부 Astra 정식 검수 전. 한투 키 실연결은 사용자가 키를 넣은 뒤에만 가능하다(미실행).
- **공식 문서 대조(API 전체문서 엑셀, `apiportal…/API_COLLECTION_PROVIDER`, 9/24 받음)**: 국장 통합 체결 47·호가 66 칼럼은 예제와 같다. 미장 체결 `HDFSCNT0` 는 앞에 RSYM 한 칸(26), 미장 실시간호가 `HDFSASP0` 는 **10호가**(RSYM+70) — examples_llm 의 16칼럼은 아시아 지연호가 모양이었다(내가 처음 쓴 것은 틀렸고 수정). approval_key 24시간·접속 1회. 세션 수·세션당 한도는 이 문서에 없다.
- **영수증 게시 정지 발견(9/24 배포 직전)**: 피드 로그 `writer receipt owner snapshot exceeds 4 MiB` 2시간 1,000회, 마지막 게시 본문 9/23 10:52(4,194,233 B). 원장 62,118건 중 활성화 0 인 레코드 62,019, 은퇴도 안 된 레코드 19,646(이전 프로세스 잔재 — 만료 규칙이 은퇴 레코드에만 걸림). 기동 정리로 99건만 남는다(운영 사본 모의).
- **§3.8 원장 판정**: 비용 원인은 등록마다 원장 전체 재기록+fsync(할당·결속·활성·은퇴 4회). 저널로 바꿔 쓰기량이 변경 크기에 비례한다. 용량 원인은 소유자 26시간 보관 — 코어는 소유자를 봉·실패 대조에만 쓰고(`n16_writer_receipt_adapter.rs`), 게시 스크립트는 활성 토큰만 받으므로 **한 번도 활성화되지 않은 소유자는 참조될 수 없다** → 즉시 제거. 9/23 폭주는 활성화 전 종료였으므로 이 경로로 막힌다. 활성 소유자 보관은 계약(26h)이라 유지.
- **LS 체결통보 공유**: 앱키당 세션 3 중 코어 몫 1개를 첫 잡이 독점하던 A0-min 제한을 허브로 바꿨다. SC1/AS1 은 계좌 단위 통보라 모든 잡이 같은 흐름을 읽고 각자 자기 주문 체결만 받는다(`build_owned_native_event`). 끊김은 모든 구독자에게 알리고 각 잡의 기존 재접속 백오프가 새 소켓을 연다.

## 2026-09-23 Claude — LS 피드 영수증 결함 판정과 F1 A0-min 구현 (사용자 예외: Claude 직접 구현, 9/24~26 연장)

- **결함 판정(판별 실험)**: 응급 정지한 피드 로그에서 AAPL 의 `first_valid_received`(21:48:16.1916) 직후 같은 순간 `generation_ended:read_error`(16.1917) — 첫 체결부터 영수증이 비활성이었다. 원인은 ACK 경로 활성화가 `codeFromFrame(ACK 헤더)` 로 종목을 찾는데 **LS ACK 헤더에 `tr_key` 가 없다**(`docs/broker-apis/ls-sec-openapi-structure-and-functional-spec-ko.md:600`, 2026-08-03 실측). 재현 테스트는 수리 전 코드에서 운영과 같은 `no active receipt for US3/005930`·`GSC/SOXL` 로 실패하고 수리 뒤 통과. 「33초 뒤 실패」로 보인 것은 재접속 경로의 원장(29.6 MB) 저장이 로그 출력을 늦춘 것이다.
- **기각**: Gemini 의 「구독 등록 병목이 28 MB fsync 로 LS 가 끊는다」(`n16c1-0923`) — 끊김의 1차 원인은 영수증 비활성이다. 등록마다 원장 전체 저장은 여전히 비용 문제로 A1 §3.8 에 남긴다. 「ACK 를 전송 순서로 매칭」안은 같은 tr_cd 여러 키·거절 응답이 섞이면 틀어지므로 택하지 않았다.
- **긴급 재기동 순서**: 수리 커밋 → 피드 이미지만 빌드(`b9a9ef2b`) → 축소 설정으로 재기동(22:05) → 체결 720·코어 수락 486·재접속 0 확인 → 사후 `validate-all --full`. 첫 사후 검사는 Gemini 조사가 저장소 루트에 남긴 추적 밖 파일 4개(`search_results.txt` 등, 읽기 전용 지시 위반)로 아키텍처 계약 1건이 실패 — 파일을 scratchpad 로 옮기고 재실행.
- **A0-min 구현**: 피드 수요 구독(`251f9760`), 코어 봇 수요 내보내기(`3159c0ce`), 관심종목 안내(`1ce8dd49`), 코어 LS 체결통보 소켓 1개 제한(`17ea6f49`). 계획의 「통합 모드 강제」는 실제 등록 수로 예산을 세는 방식으로 대체했다(KRX 모드의 종목별 VI 도 자동 포함, 테스트 `TestPlanKrxModeCountsPerSymbolVI`).
- **검수 상태**: 전부 Astra 정식 검수 전(Codex 9/26 22:35 복구 뒤). 거래일·자격증명 경계는 아니지만 에이전트가 운영 실시간 경로를 바꿨으므로 정식 검수 대상.

## 2026-09-23 Claude — 5차 통합(코어 보완·TradingAgents v0.5.0·DB 배선)과 국장 일봉 19일 정지 발견 (사용자 1일 예외: Claude 직접 실행)

- **통합 후보 `17b8a569`** = main `a925a3a4` + `w-core-0923`(M2 되돌리기 상한 실측 재판정 `27071213`, WAL 투영 달력 파일 신원 캐시·이관 fail-closed `7ce8428d`, core healthcheck 유예 300초 `98d3354a`, Dockerfile include 정적 계약 `99be4155`, 지수 당일 빈 차트 사유·「마지막 저장일 보기」 `477d74ba`) + `w-ta-sync3`(TradingAgents v0.5.0 Sync #3 `c68842bf`, SEC 직접 송신 벤더 기각 `2424a055`) + `w-public-0923`(context-service DB URL 을 `POSTGRES_*` 로 조립 `9aed9e78`). `validate-all --full` **통과**(`evidence/integ-5/validate-all-full-17b8a569.log`, exit 0).
- **1차 통합 후보 `b6963411` 실패 1건 → 수리**: `test_sec_direct_transport_inventory_is_context_adapter_only` 가 upstream `dataflows/sec_edgar.py` 를 새 SEC 송신처로 잡았다. 사용자 지시(「우리 커스텀을 없애면 안 된다」)대로 포크의 SEC 단일 송신 규칙을 유지하고 upstream 벤더를 기각했다.
- **477d74ba 전체 검사 중단**: 엔진 TZ 행렬 America/New_York 에서 `timeout_singleflight_and_warm_gets_do_not_start_new_reads` 1회 실패 → 단독 6회 통과(부하 의존 시간 경쟁, 이번 변경과 무관, backlog). integ-5 가 이를 포함하므로 중복 실행을 중단했다.
- **🔴 국장 종목 일봉 정지(9/5 이후 0건)**: 16:40 첫 쓰기 점검에서 발견. 판정: **N7-G(9/6) 이후 설계 순서 모순** — 갱신기(16:10)는 오늘 포함 과거 날짜 확정을 요구하나 국장 확정 근거인 지수 3중 교집합은 16:20 이후·소비자 조회가 있어야 생기고, KIS CTCA0903R 은 `tr_cont=M` 으로 설계상 미채택(20건 전부). 코스피200(101)은 9/3 이후 조회가 없어 교착이 굳었다. M2 이관·오늘 배포와 무관(9/5 부터). **수리는 거래일 계약 변경이라 사용자 결정 대기**(선택지 backlog). **기각**: Gemini 의 「KRX 갱신기가 전역 락을 쥐어 NXT 가 못 돈다」(`_update.json` `running:false` 와 모순).
- **KRX 시간 변경 반영 점검(Gemini `krx-time`)**: 세션·주문 경로 소비자 일관. 애프터마켓 주문은 KIS 허용·LS/키움 차단 유지. 일봉 거래량의 애프터마켓 포함 여부는 미실측(backlog).
- **참조 레포**: 6개 갱신, KIS 보안 수정은 8/31 선별 반영에 이미 포함, 반영할 신규 없음. `kiwoom-rest-api`(분기)·`~/projects/TradingAgents`(로컬 수정)는 손대지 않았다.
- **배포(18:21)**: `deploy-compose.sh` `--check`·`--build-only`(13 이미지)·기본·`--verify` 모두 exit 0, revision `17b8a569`, 13 컨테이너 healthy·재시작 0, compose 파일 정본 하나(overlay 없음), `CANDLE_UPDATE_ENABLED=true`·`VENUES=krx,nxt`, 원장 `selection=New write=new ready`. NXT 게이트 쓰기 없는 검증 exit 0(`written=false`, C=20260905, 양 reader 17b8a569). context-service DB 인증 오류 0. 지수 빈 차트 사유 표시는 실제 브라우저 캡처로 확인.
- **16:40 첫 쓰기 점검 결과**: 코어 오류 0·재시작 0, 16:10 국장 적재는 0건(아래 🔴), 새 원장 v2 파일 변경 0·WAL 2,999 불변 — 이관 결함이 아니라 적재 자체가 없었다.
- **STOP 5건**: 정본 계획 0건 → 구현하지 않고 결정 질문·권장안 초안만 작성(`docs/jobs/todo/stop5-plan-drafts-20260923.md`).

## 2026-09-23 Claude — 4차 통합·9/12 이후 첫 전체 배포·M2 이관 2회 중단 (사용자 1회 예외: Claude 직접 실행)

- **판정 근거**: Codex 주간 한도 소진으로 사용자가 통합·배포·이관·정리를 Claude 직접 실행으로 1회 허가했다. 운영 코어가 9/12 `ca1b251a` 이미지라 M2 메모리 수리(`81f9e9fc`)가 미배포였고, **「남은 것은 실행뿐」이라는 9/22 인계가 틀렸다** — 배포 없이 이관하면 같은 지점에서 실패한다.
- **4차 통합** `w-idxus`→`w-n16c1a`→`w-m2` + Astra 지정 README 보완 → `validate-all --full` 1차 실패 9건: 8건은 호스트에 `rg` 부재(환경), **1건은 `w-n16c1a` 가 compose 마운트를 추가하고 Track D 정확 일치 계약을 갱신하지 않은 결함** → 계약 수리 후 full 통과(`ed437d06`). Astra 가 「통합 후보에서 full 회수」를 지정한 이유가 그대로 적중.
- **배포에서 드러난 결함 둘**: ① core Dockerfile 이 `domestic-session-contract.json` 을 빌드 단계에 복사하지 않아 이미지 빌드 실패(`32864e35` 기원, `b68c9cd0` 수리) — full 검사는 이미지를 빌드하지 않는다. ② 피드 UID 65532 전환 뒤 coordinator 키 파일(1000:1000 0640)을 못 읽어 연결 0 — 키 그룹을 65532 로. 배포 `b68c9cd0` 13 서비스·`--verify` 통과·NXT C=`20260905` 재결속(`written=true`)·overlay 잔류 없음.
- **M2 1차(`m2k`) 중단**: 공개 직전 옛 reader 전 필드 SHA 불일치. 원인은 **도구 컨테이너에 `data/shared` 미마운트 → 투영이 달력을 못 읽어 redo 784 좌표의 `calendar_proof_id` 1,381,754 건이 빈 값**. 남은 21건(좌표 1개)은 SIGKILL 시점 legacy 미반영 WAL 이었고 writer 재기동 뒤 legacy 와 일치 확인. **9/22 Sol 명령도 같은 누락** — 어제 「낡은 후보」 판정이 이 결함을 가렸을 가능성이 높다.
- **M2 2차(`m2m`) 중단**: 마운트를 고치자 투영이 좌표마다 달력을 재적재해 느려짐. import 는 resume 로 완주, **verify 는 resume 이 없어 600초 deadline exit 3**. cap 을 올리지 않고 코드 수리(달력 1회 적재) 대상으로 Sol 에 넘긴다. 두 번 모두 ACTIVE 미공개·writer 복구 확인(`Legacy/old`, NXT ready). 코어 정지 10:55–11:20, 11:29–12:07.
- **판정 기준 정정**: 「export 와 동결 legacy 의 전 필드 SHA 동일」은 SIGKILL 로 legacy 가 WAL 을 덜 반영한 상태에서는 성립하지 않는다. 다음 시도 기준은 listing 4종 동일 · `calendar_proof_id` 차이 0 · 날짜 필드 차이는 WAL 행 증명 필드만 · 차이 좌표 ≤ redo tx · export 전용 날짜 수 = recovered−imported. 이 기준은 1차 결과를 달력 필드로만 정확히 FAIL 시킨다(기준 검증).
- **기각**: verify 600초 cap 상향(정본 §10 — 수치를 조용히 올리지 않는다), 임시 `.env` 로 worktree full 검사, 달력 없이 공개.
- **M2 완료(14:17, 4차 시도 `m2p`)**: Claude 가 투영 달력 1회 적재를 수리(`101be466`, 사용자 「필요한걸 해」) → 3차 `m2n` 은 `calendar_proof_id` 차이 5,432 로 보류. 원인은 redo 가 **이미 legacy 에 반영된 WAL 784 tx 를 현재 달력으로 재투영**해 옛 증거 번호를 새 번호로 바꾸는 것. 예: KRX 2026-04-20 옛 번호 `e033…` 은 현재 달력·아카이브 어디에도 없고 새 번호 `873a…` 는 「확정·개장」을 가리키며 수집 상태·행 수는 불변 — 사실은 같고 증거 번호 버전만 바뀐다(직접 대조 1,153 전부 확정·개장, 4,279 미확인). **사용자 결정 A 로 §6-4 예외 허용**, 빈 값 0 조건은 유지(판정 v2 는 1차 `m2k` 를 여전히 FAIL). `m2p` 판정 v2 PASS(갱신 5,849·빈 값 0) → activate → **20초 만에 `New/new` ready**, RSS 277 MiB. 앞서 「이력 손실」이라 한 판단은 과장이었다 — 옛 번호는 이미 추적 불가였다.

## 2026-09-21 Claude — 잡 감시 실패와 유실 미커밋 추적

### 감시 실패 — Monitor 를 단일 완료 알림에 쓴 것이 틀렸다

3차 통합 완료(19:19)를 **1시간 30분 늦게** 알았다. `Monitor` 는 최대 30분에 만료되는데 잡 하나의 종료를 기다리는 데 썼고, 재무장 사이에 잡이 끝나 알림을 놓쳤다. 도구 계약에 「완료를 한 번만 알리려면 배경 Bash 의 종료 조건 루프를 쓰고, `Monitor` 는 같은 사건이 여러 번 일어날 때만 쓰라」고 명시돼 있는데 어겼다. 사용자 질책을 받았다.

**조치**: 런북 「감시·복구」와 메모리 `event-driven-job-watch` 를 정정했다. 잡 종료는 `until <terminal status>; do sleep 30; done` 을 `run_in_background` 로 띄운다 — 만료가 없고 조건 충족 시 1회 알린다. `Monitor` 는 로그의 오류 줄마다처럼 **반복 사건** 전용이다. 실행 중이던 미장 지수 잡부터 이 방식으로 교체했다.

### 유실 미커밋 추적 — 되돌림이었고 커밋하면 안 되는 것이었다

전 worktree 를 전수 조사했다. 미커밋이 남은 곳은 둘뿐이다.

- **주 저장소**: Claude 소유 문서 5건(의도된 상태).
- **`.worktrees/integ-1`**: **스테이징된** 채 남은 2건 — `CHANGELOG.md`, `tests/architecture/n13_f1_raw_consumer_contracts.py`.

**판정: 완료된 작업도 미완료 작업도 아니다. 커밋하면 정상 변경 두 개가 되돌아가는 낡은 인덱스 잔재였다.** 스테이징된 내용이 ① 1차 통합 CHANGELOG 항목을 **지우고** ② `RUNTIME_SOURCE_SCAN_EXCLUSIONS` 와 `rg --glob !data/**` 제외를 **지운다**. 현행 `main` 에는 둘 다 정상으로 들어 있음을 확인했고(CHANGELOG 항목 1건, 상수 2건), `integ-1` 브랜치는 `main` 에 완전 병합된 상태다.

**조치**: 스테이징 diff 를 `scratchpad/integ1-stale-index.patch` 로 보존한 뒤 인덱스와 작업 트리를 HEAD 로 복원했다. 복원 후 `git status` 가 비었고 두 파일의 정상 내용을 확인했다.

**교훈**: 런북의 「단순 `git diff` 만으로 스테이징된 변경과 새 파일까지 보존했다고 쓰지 않는다」가 정확히 이 경우를 가리킨다. 세션이 죽은 뒤 남은 인덱스는 **최신이 아니라 과거 상태일 수 있으므로, 커밋 대상인지 되돌림인지 방향을 먼저 판정해야 한다.** 2026-09-19 에도 옛 CHANGELOG 사본이 스테이징돼 마스킹을 되살릴 뻔한 같은 사고가 있었다.

## 2026-09-21 Claude — 2차 통합 완료와 그날의 판정 셋

**2차 통합이 main으로 들어갔다.** `main = d7fcbcc9`. 전체 검증 통과(exit 0), 프런트 691/691, Rust 1,231 통과·0 실패·3 ignored, Clippy `actual=177 / allowed=181`(dead_code 허용목록 정확히 45건, 신규·증가 0). 원로그 `/tmp/integ2d-full.log`·`/tmp/integ2d-unit.log`를 직접 확인했다. 포함 묶음은 w-r04·w-n10p·w-ij·w-a1-4·w-n7s9-2·w-n18s 와 수리분이다.

### 판정 1 — N17 빈 identity는 `invalid_metadata`가 맞다 (제품 유지, 테스트 정정)

전체 검증이 프런트 691건 중 1건에서 멈췄다. `overseas-market-cache-authority.test.ts`가 persistence 사유로 `identity_mismatch`를 기대하는데 `invalid_metadata`가 나왔다. **제품이 맞고 기대값이 낡았다**고 판정했다.

- Go fixture `handlers/testdata/n17-expired-overseas.json`의 identity 여섯 필드가 모두 빈 문자열인데, **이 fixture는 2차 통합에서 바뀌지 않았다**(diff에 없음).
- 바뀐 것은 `n7s9-lrh.ts`의 `persistenceIdentity`로, `text(...)`(빈 문자열 허용)에서 `nonempty(...) && length <= 128`로 강화됐다. 이 강화는 W-N7S9-2c(`b01dab84`)가 Astra 차단 「decoder 필수 필드 결손 수용」을 해소하며 **의도적으로** 넣은 수리다.
- 강화 검사(`:80`)가 identity 비교(`:82`)보다 앞서므로 빈 identity는 `invalid_metadata`가 된다. 의미상으로도 「다른 레코드의 영수증」이 아니라 「identity를 주장하지 않는 응답」이다.
- 안전 등급은 불변이다. 두 경로 모두 `status: unavailable`이고, 권위 만료의 정확한 사유는 같은 테스트의 `intradayEvidence.verdict.reason = cache_authority_expired`가 이미 들고 있다. `identity_mismatch` 검사 자체도 `n7s9-lrh.test.ts:28`에 따로 살아 있고 통과했다.

**재현은 실패했다.** integ-2 worktree에 `tsx`가 없어 테스트가 실행조차 되지 않았다. 판정은 코드 경로 대조로 확정한 것이며 실행 증거가 아니다. 진단 해상도가 한 단계 준 부작용(권위 철회와 메타데이터 손상이 같은 사유로 합쳐짐)은 backlog에 남겼다.

### 판정 2 — W-F4 축출 인덱스 누수는 차단, 수리 확인

읽기 전용으로 돌아버린 일괄 검수가 그 상태에서도 잡아낸 차단이다. 축출 시 예산은 `charge_bytes`를 전액 차감하는데 외부 캐시 인덱스는 남았다. legacy는 같은 키의 실패한 `get`에서만 정리했고, historical의 전체 정리는 `metrics()` 안에 있어 **제품 호출처가 없었다**(호출 2곳 모두 `#[cfg(test)]`). 기준 `96265dc8`은 축출 시 항목을 실제로 제거했으므로 신규 결함이다.

수리(`7a84f30e`)는 예산이 resident마다 정리 콜백을 들고 있다가 축출 시 제품 경로에서 부르는 방식이다. 반례가 수리 전 `left: 12` 대 기대 2로 실패하고 수리 후 통과한다. 테스트 이름에 「without an observation call」을 박아 관측 의존 복귀를 막았다.

**콜백이 캐시 락을 다시 잡는 구조라 교착을 직접 따졌다.** `cleanup()`은 `state` 락을 놓은 뒤 `_admission`만 든 채 호출되고, 두 캐시 모두 예산 진입 시 자기 락을 들지 않는다. 기존 `candle.rs::put`이 캐시 락을 `admit` 너머까지 유지하던 것도 이번에 제거됐다. Astra가 9스레드 동시성 재현 10회로 독립 확인했다(차단 0).

### 판정 3 — 메타데이터 과소 계상은 비차단

Astra N1: historical 항목당 과금 540 B 대 보유 하한 963 B, 최소 423 B 부족. 차단으로 올리지 않았다. **원 차단은 무한 증가였고 이것은 항목당 고정 상수 오차라 총량이 예산에 비례해 유계다.** 부족분 중 이번 수리가 더한 몫은 콜백 128 B뿐이고 나머지는 기존 설계 오차다. 실측 기준 항목당 상주 ≈787 KB라 오차는 0.05% 수준이다. W-F4 정본이 `R_limit`을 발명 금지로 남겨 예산의 절대 보정 자체가 이미 열린 쟁점이므로 그것과 함께 다루도록 backlog에 넘겼다.

### 운영 — 보호 문서는 보존됐다

주 작업 공간의 Claude 소유 미커밋 문서 5건이 2시간 가까운 작업과 두 번의 detached HEAD 전환을 거치고도 `M` 상태로 남았다. 지시서에 `stash`·`checkout --`·`reset`·`clean` 금지를 명시한 것이 실제로 지켜졌다.

## 2026-09-21 Claude — Codex 발주 모델 누락 사고(Sol 잡이 gpt-6-astra로 실행)

- **사실**: codex-rescue 포워더는 "사용자가 명시할 때만 `--model`"이라는 규칙이라 프롬프트 본문의 "역할: Codex Sol(gpt-5.6-sol)"만으로는 모델이 전달되지 않았고, Codex 기본값(`~/.codex/config.toml` `model = "gpt-6-astra"`)으로 실행됐다. 세션 rollout의 `turn_context.model` 대조 결과 2026-09-21 02:05~05:20 사이의 Sol 구현·통합 잡 전부(W-N18S 계열, W-IJ-c·d, W-N10P 계열, W-R04-c, W-D-g, W-E 계열, 통합 1차-c, W-A1 ④ 1회차)가 gpt-6-astra로 돌았다. 그 이전 잡과 Astra 검수 잡은 지정 모델대로였다. W-A1 ④ 세션은 스스로 "GPT-6라 Sol을 자칭할 수 없다"고 밝힌 뒤에도 커밋을 만들었다.
- **판정**: 사용자 9/6 지시(코딩=Sol, 검수=Astra)의 모델 분리 위반. 다만 해당 산출물은 별개 gpt-6-astra 검수 세션의 원로그·소스 대조와 Claude 판정을 거쳤고 제품 동작 근거는 유효하므로 폐기하지 않고 유지한다. 예외: 발견 시점에 진행 중이던 W-N7S9 2단계는 취소·미커밋 폐기, W-A1 ④ 1회차 커밋 3개는 `git reset --hard`로 폐기(reflog 보존) 후 `--model gpt-5.6-sol`로 재발주. 사용자에게 유지 산출물의 Sol 재검수 필요 여부를 결정 요청한다.
- **교훈·조치**: 발주 프롬프트 첫 줄에 `--model` 명시(런북·메모리 반영), 발주 직후 rollout `turn_context.model` 확인, 잡 기록은 worktree별 state 디렉터리에도 생기므로 감시는 `state/*/jobs` 전체. 백틱이 포워더 셸에서 실행되는 문제(같은 날 실측)와 함께 codex-rescue 프롬프트 작성 규칙으로 고정.

## 2026-09-21 Claude — 발주 cwd 표류와 W-N7S9-O 지시서 오판

두 가지를 같은 날 확인했다.

**하나. 포워더는 Claude 셸의 현재 작업 디렉터리를 그대로 물려받는다.** 일괄 검수 잡을 발주했을 때 모델은 `gpt-6-astra`로 정확했으나 state 디렉터리가 `w-n7s9-o-...`로 잡혔다. 직전 명령들이 worktree 안에서 실행돼 셸 cwd가 거기 머물러 있었기 때문이고, 프롬프트 첫 줄에 주 저장소 cwd를 적어도 소용없었다. 그대로 뒀으면 검수 대상 네 worktree 중 나머지 셋에 빌드 쓰기가 막혀 한참 뒤 실패했을 것이다. `mtd-codex-model-check.sh`의 `CWD_MISMATCH`로 즉시 잡아 취소·재발주했고 재발주분은 model·dir 모두 ok. **조치**: `CLAUDE.md` 발주 절차에 (6) 발주 직전 주 저장소로 `cd`, `CWD_MISMATCH`는 모델 불일치와 동일한 즉시 취소 사유로 추가. 메모리에도 반영.

**둘. W-N7S9-O 지시서가 「미구현」을 전제한 것은 내 오판이었다.** N7S9 §9-O의 다섯 항목(추가형 status v3·유계 summary·요청/보존예외 목록 pagination·처리율과 캠페인 관측을 분리한 UI·Go/TS 소비자)은 W-N7S9-2가 통합되면서 이미 base에 들어와 있었다. 실행자로 지정한 Gemini가 그것을 알아보고 제품 코드를 건드리지 않은 채 빠진 계약 테스트만 채웠다(커밋 `5126371d`). **교훈**: 「미구현」을 지시서에 쓰기 전에 대상 심볼·경로를 실제로 검색한다. 그리고 에이전트 산출물이 지시서보다 적다는 사실 자체를 실패로 읽지 않는다 — 이번엔 산출물이 적은 쪽이 옳았다.

부수 교훈 하나. `agy`를 배경 실행하면서 로그를 `/tmp`에 두면 사라진다. 30분 뒤 파일째 없어져 진행 이력을 회수하지 못했다. 세션 scratchpad에 쓴다.

## 2026-09-20 Claude — jobs/todo 정리 판정

사용자가 "모든 문서가 다 완료된 건지 검토하고 맞다면 정리하라"고 했다. 판정: **전부 완료가 아니다.** 정본 16종은 반영 계획(§3·§8)대로 미완이고, N7S9 L/R/H 실행 계약·C1 index anchor 결정·N15 B 잔여·N14 E/F 인수·N9 오류0 분석·N1-B3 인증은 살아 있는 문서다. 그 밖의 실행서·인수·구현 보고·검수·배포 검증 119건은 통합 커밋 ff51c969와 9/12~9/13 배포, 9/13·9/19 검수로 종결된 기록이라 `docs/jobs/archive/jobs-closed-20260920/`로 옮기고 SHA를 남겼다. 문서 자체 선언 상태는 Gemini 인벤토리로 뽑았으나 존재하지 않는 파일명의 중복 절이 섞여 있어 참고로만 썼고, 최종 분류는 Claude가 반영 계획 판정으로 했다. 도우미 폴더 `broker-api-survey-20260919/`는 Gemini 호출 도구가 있어 todo에 두었다.

## 2026-09-20 Claude — M1 격리 임시 파일 삭제와 NXT 쓰기 없는 검증

사용자 결정(삭제)과 실행 지시("파일 지우라고 해, 스크립트도 돌려도 돼")에 따라 진행했다. Sol(Codex)은 샌드박스의 권한 상승 금지로 `sudo -n true`가 실패해 아무것도 하지 않고 보고했고, 런북의 대체 규정대로 Claude가 실행했다. 격리 폴더 `data/archive/m1-orphan-tmp-quarantine-20260909T042218Z`의 `manifest.json`(5건, 이름·inode·크기·SHA-256)과 실제 파일을 하나씩 대조해 전부 일치·열린 핸들 0을 확인한 뒤 5개(628,536,538바이트)를 삭제했다. `manifest.json`은 남기고 `deleted-20260920.json`(시각·해시·실행자·승인 문구·전후 용량)을 같은 폴더에 남겼다. 파일시스템 가용 공간은 599MiB 늘었다.
NXT 검증: 양 리더 readiness는 ready·C=20260905·revision ca1b251a. main의 `scripts/nxt-calendar-cutover.py`로 돌리면 "boundary proof writer mismatch"(새 검증기가 요구하는 `boundary_proof_write_sha256`을 구 리더가 내지 않음), ca1b251a 스크립트에 main의 계약 파일을 주면 "candidate differs from raw evidence replay"(계약 파일이 통합 커밋 ff51c969에서 `68537dcf…`→`bed7d742…`로 바뀜)로 실패했다. **배포된 리비전의 스크립트와 계약 파일**로 돌리자 exit 0, `written=false`, C=20260905, walk `8129fd70…`(9/13 20:35 후보)로 통과했다. 교훈: 런북의 쓰기 없는 검증은 배포된 리비전의 스크립트·계약 파일로 실행해야 하며, 다음 배포에서 계약 파일 변경(N13 F2)은 양 reader·publisher와 함께 나가야 한다. 런북에 한 줄 추가했다.

## 2026-09-20 Claude — 운영 게이트웨이의 중첩 바인드 마운트 부재 발견(미조치)

지수 워크벤치 빈 차트 조사(Sol 격리 캡처)에서 국내 지수 API가 `market-ledger.json` ENOENT를 내는 것을 보고 컨테이너를 읽기 전용으로 확인했다. `mytradingdesk-api-gateway-1`(9/15 01:41Z 시작, 재시작 0)의 PID 1 mount 표에는 `/app/data` 하나뿐이고 compose가 선언한 `/app/data/shared`·`candle-store:ro`·`investor-flow-store:ro`·`diagnostics`·`backtester`·`strategy-builder` 바인드가 없다. 코어엔진·피드는 같은 경로가 정상이다. 게이트웨이는 자기 데이터 디렉터리 아래에 `shared/market-calendar/`를 새로 만들어(9/20 11:41) 읽고 있어 달력 원장·NXT cutover가 보이지 않고, 헬스는 healthy이지만 `calendar_reader.nxt_calendar=unavailable`이다. 영향 범위는 게이트웨이가 공유 데이터·캔들스토어에서 읽는 모든 API다. 원인은 미확정(9/15 재시작 경위)이며, 복구는 배포 런북 정본 경로의 컨테이너 재생성과 마운트·NXT 재검증이다. 사용자 승인(같은 날 저녁) 뒤 Sol이 런북 범위에서 api-gateway 컨테이너 한 개를 같은 이미지(`730033c6…`, revision `ca1b251a`)로 재생성했다(`docker compose up -d --no-deps --force-recreate api-gateway`, build·pull·다른 서비스 교체 없음). Claude가 직접 재확인한 결과 PID 1 마운트에 중첩 바인드 8개와 `last-known-quotes:ro`가 있고, `market-ledger.json`·`nxt-cutover.json`이 보이며, `/api/health`는 `nxt_calendar ready(watermark 20260905)`, 국내 지수 시간대별 API는 `chart_freshness fresh·381건`, 일봉 API는 200이다. 런북의 쓰기 없는 NXT 검증 스크립트는 운영 data root의 `calendar-candidate.json` 읽기 권한 거부로 종료 코드 1이며 우회하지 않고 미통과로 남겼다(reader revision 불변이라 재결속 대상은 아님). 후속: (1) 9/15 재부팅 재시작 때 게이트웨이만 중첩 바인드를 잃은 경위 조사(docker 로그·journal), (2) healthcheck/`--verify`에 컨테이너 안 `mountinfo`와 달력 원장 가시성 대조 추가, (3) docker가 root로 만든 `data/shared/last-known-quotes` 소유자는 N14-B 배포 때 피드 쓰기 UID로 정리. 교훈: 헬스체크가 마운트·달력 가용성을 포함하지 않아 5일간 healthy로 보였다.

## 2026-09-20 Claude — 3주 검수 반영 계획 정본화(계획만)

`!계획만!` 지시로 `docs/jobs/todo/three-week-remediation-plan-20260920.md` v1.2를 정본화했다(구현 대기). 검수 R01~R12의 사실 관계는 현재 main에서 전부 성립하며 통합 커밋 이후 제품 변경은 0이다. 검수와 다른 판정 넷: R01-6의 실패 원인은 함수명 교체가 아니라 preview 경로에서 제거된 `fetch_feed_minute_candles`이고 guard 선행은 유지된다. R01-4의 LS 명세 변경은 t8451 6필드뿐이라 t1901 fixture 계보는 새 원본 채택으로 잇는다. R01-5 mount는 ls-market-feed 2건도 대상이다. 통합 후 image override 실패는 worktree `.env` 부재의 환경 문제다.
계획 작성 중 내가 낸 오판 하나를 Astra가 잡았다. N7S9 L/R/H 실행 계약을 "부재"로 적었으나 통합 보관 tar 안에 있었고 SHA가 일치했다. 압축 보관을 검색하지 않은 탓이며, 문서를 복원해 계획을 원문 대비 대조로 바꿨다. 그 밖에 Astra 차단 5건(F2의 schema 3 대상은 `nxt-cutover.json`, N16-A1은 Go/Rust receipt 타입 불일치로 SHA만으로 연결 불가, E0 계측은 실제 Redis pipeline 경로 포함, W-G와 W-IJ는 같은 generation bundle이라 직렬, `validate-all --full`은 Playwright를 `--list`만 해 E2E 회수 불가)을 전부 채택했다. 2차 재검토에서 차단 0으로 정본화했다.
조사 위임은 Claude 서브에이전트 셋으로 진행하다 세션 한도(5시간 창)에 걸려 둘이 중단됐고 한도 해제 후 같은 에이전트로 재개했다. 사용자 지시로 이후 조사는 Gemini, 한도 초과 시 gpt-5.6-terra로 돌리는 규칙을 `CLAUDE.md`에 넣었다. 제품 코드·구현 발주·커밋·배포는 없다.

## 2026-09-19 Claude — 증권사 API 조사 판정과 Gemini 산출물 정정

Gemini 1차 보고의 네 가지를 원본으로 기각·정정했다. (1) "KIS 9월 공지가 목록에 없다"는 틀렸다. 포럼 API 응답에 9/9 애프터마켓 공지와 9/16 유량제한 공지가 있었고 전자는 본문까지 확보했다. (2) KIS 변경 시트 11개(주문 ORD_DVSN·잔고 AFHR_FLPR_YN·실시간 필드)를 보고에서 빠뜨렸다. 추가·삭제 시트 수만 적혀 있었다. (3) Kiwoom "엑셀은 로그인 필수"는 틀렸다. 엑셀은 명세 JSON으로 브라우저에서 생성되며 JSON 원천 URL을 확보했다. 1차가 받은 `kiwoom_api_spec.json`은 출처가 없어 첨부에서 뺐고, 그 파일과 비교해 낸 "JSON 구조 전면 개편" 결론도 기각했다. (4) LS "변경 없음"은 API 목록 건수만 비교한 것이었고, t8451 필드 추가 주장은 grep 실패 상태에서 나온 것이었다. property API로 직접 조회해 t8451 6필드 추가는 맞고 주문 TR 3개는 변동 없음을 확정했다.
Gemini 비대화 실행은 허용 목록 밖 도구를 부르면 즉시 죽는다(7회 중 6회). 도우미 스크립트 한 줄 호출로 우회했고, 죽은 대화는 `--conversation`으로 이어 받았다. 교훈은 런북·메모리에 남겼다. 조사 결과 자체는 유용했으나 결론 문장은 원본 대조 없이 쓸 수 없다는 「모든 에이전트 산출물은 원본 증거로 확인한다」의 실례다.

## 2026-09-19 Claude — 비밀 노출 점검과 GitHub 최초 push

Fentanest/MyTradingDesk(비공개) 연결 전에 저장소 전체를 점검했다. `.env`·`.env.bak-*`·`data/**`는 gitignore에 잡혀 있고, 추적 파일 중 `.env.live` 하나는 MCP 포트 설정뿐이라 비밀이 아니다. 현재 `.env`의 API 키·앱키·시크릿·비밀번호·계좌번호 21개 값을 바늘로 1,368커밋·14,731 blob 전부와 대조했고, 키 형식(KIS `PS…`, `sk-`, `AIza`, `ghp_`, `AKIA`, JWT, 개인키)·계좌번호 형태·개인 이메일 패턴으로 추적 파일과 히스토리를 다시 훑었다.
결과: API 키·앱키·시크릿은 어느 커밋에도 없다. 발견은 CHANGELOG 한 줄의 LS 계좌번호 두 개(현재 `.env` 계좌와 과거 계좌)뿐이며 HEAD에서 마스킹해 커밋했다. 그 밖의 패턴 일치는 공식 문서 예시값(KIS 포스트맨 README `ex.PS…`, LS 명세의 샘플 토큰), E2E 더미 계좌 `12345678-01`, SEC/NXT 요청 헤더용 연락 이메일이었고 비밀이 아니다. `POSTGRES_PASSWORD`는 프로젝트 이름과 같은 기본값이라 `.env.example`과 문서 134곳에 나타나는데, 외부 노출 포트가 아니면 노출은 아니지만 운영에서는 바꾸는 것이 낫다(권고).
남은 것: 히스토리의 옛 CHANGELOG 버전에는 두 계좌번호가 그대로 있다. 비공개 저장소라 push는 진행했고, 완전 제거는 `git filter-repo`로 이력을 다시 써야 하므로 사용자 승인 뒤 별도 작업으로 둔다. 옛 CHANGELOG 사본이 스테이징돼 있어 그대로 커밋하면 마스킹이 되살아나므로 인덱스를 HEAD로 되돌렸다. push는 `gh auth setup-git`으로 자격 증명을 연결해 dev·main을 올렸고, 빈 저장소에 dev가 먼저 올라가 기본 브랜치가 dev가 됐다.

## 2026-09-19 Claude — 역할 분담 갱신 판정

worklazytools의 공통·역할·호출 문서를 참조해 협업 구조를 갱신했다. 반영한 것은 Claude 총괄·감사와 Astra 검수의 책임 분리, `!계획!`/`!계획만!` 요청 모드와 구현 허가 상태의 지시서 기록, 반박 라운드 1+1회를 상한이 아닌 점검 시점으로 두는 종결 기준, 독립 작업의 병렬 구현과 통합 담당 한 명 지정이다.
이 프로젝트에 맞춘 판정 셋. 첫째, Muse(OpenCode) 구현자·세션 연속성 절은 사용자 지시로 제외하고 구현·검수 모델을 Claude와 Codex(Sol·Astra)로 한정했다. 병렬 구현은 Sol 잡을 작업마다 하나씩 별도 브랜치·worktree에 발행하는 방식으로 옮겼다. 둘째, Gemini 조사·시각 검토 역할은 유지했다. 9월 13일 작업들(U7 화면 검토, B-UI 인수, 다섯 번째 통합)이 실제로 Gemini를 사용했고 사용자가 GEMINI.md를 참조 문서로 지목했기 때문이며, 사용자가 Gemini까지 제외할 뜻이었다면 GEMINI.md·런북 agy 절·스킬 표를 별도로 정리한다. 셋째, worklazytools의 「작업 브랜치에서만 커밋」은 병렬 작업에만 적용하고 단일 구현 작업은 기존대로 승인된 대상 브랜치(dev)에서 진행하도록 했다. 구현자가 하나인 통상 작업에 브랜치 분리를 강제할 근거가 없어서다.
검사는 문서 변경 규칙대로 참조 경로·`git diff --check`·검증 스킬 두 사본의 바이트 일치만 확인했다. 제품 빌드·전체 회귀는 대상이 아니다. 커밋은 하지 않았으며 작업트리에 다른 작업의 staged 변경(N13 3단계)이 있으므로 이번 문서 변경만 분리해 커밋한다.

## 2026-09-13 Codx — 포트폴리오 자동 기록과 통화별 표시 검수

N13 3단계는 계좌 조회 전에 당일 예상 계좌 집합을 원자적으로 저장하고, 확인된 원화·달러 매입/평가/현금을 별도 상태로 전달한다. 최신 §11.3의 수량×평균단가 산식을 적용하며, 원본 float의 정밀도를 복원했다고 주장하지 않는다. 미확보 현금·증거는 null로 유지한다. 같은 시점의 배치 가격으로 행과 합계를 함께 갱신하며 페이지의 수동 토큰·기록 제어를 제거했다.

독립 반례에서 조회 전 durable 기록 누락과 특정 통화 중복이 다른 통화의 검증된 빈 잔고까지 무효화하는 결함을 찾아 수리했다. 원 반례 3개는 재검수에서 통과했다. 모바일 테마 버튼의 접근 가능한 이름을 추가했고, 제미나이가 실제 실행한 화면 검증은 최종 고유 6건이다. 내부 스크롤 때문에 전체 페이지 캡처가 보유 행을 담지 못한 증거 공백은 4폭×2테마의 행 캡처 8개를 추가해 실제 열람했다. 이 증거 공백을 제품 미렌더링으로 단정한 소견은 DOM 위치와 직접 열람으로 기각했다.

최초 전체 검사는 제거한 수동 확인창을 요구하던 정적 검사 1건에서 실패했다. 자동 조회·무토큰 및 외부 수동 API 경계를 보존하도록 검사만 수리했고, 잘못된 수동 제어·자동 GET 인증을 넣는 음성 대조 3건도 거부했다. 원 제품·E2E 51파일의 동일성을 확인해 기존 국소 검증을 재사용하고, 미실행된 전체 단계는 별도 두 번째 결과로 회수한다. 최초 실패와 수정별 고정 소스·로그·캡처는 오프라인 증거에 보존한다.

## 2026-09-13 Codx — 여섯 번째 배포 복구와 관측 한계

관심종목 가격 표시 수리 `ca1b251a8cbe71c0b1aa2653e81d3cfdad3fd874`는 최종 전체 검사(내장 strict TZ 포함)를 통과했다. 최초 배포는 core readiness 대기에서 exit 1이었다. 같은 core가 이후 healthy임을 확인한 뒤 `docker compose up -d --no-build --no-recreate --wait --wait-timeout 600`으로 이미 생성된 서비스를 시작했다. 컨테이너 15개의 ID·이미지를 유지했고 `deploy-compose.sh --verify`, 실제 revision·intraday bundle·NXT reader 재결속 및 읽기 전용 게이트는 모두 exit 0이었다. 최초 실패를 성공으로 덮지 않으며 시작 지연 원인은 미확정이다.

피드 시작 후 첫 10분에 EOF/socket 오류 81건을 관측했다. 같은 컨테이너의 restart/OOM은 없었지만 N9의 오류 0 완료 기준은 실패다. 이 관측만으로 연결 간격 조정의 효과를 주장하지 않는다. 원출력·복구·runtime 결속은 오프라인 sixth 배포/관측 기록에 보존하며, 다음 07:55 재연결 관측과 9월 14일 운영 인수는 별도 미완이다.

## 2026-09-13 Codx — 두 독립 관측 작업 종결

N16-A0 진단과 N7-§9-O 관측 공개 계약은 원 검수본의 최초 배포 일치(7/7·14/14), 보존된 실패·수리·국소/전체 검증 및 실제 운영 게이트를 대조해 종결했다. 현재 A0 소스7개는 불변이며 종목별 진단 응답에서 송신 시각과 미관측 null을 확인했다. N7의 후속 변경을 포함한 현행 전체 검사도 실제 관측 테스트9개를 통과했다. 이 판정은 full-capture 증명이나 N7 운영 coverage 완료로 확대하지 않는다. 부모 작업의 참조를 위해 원 작업서는 유지하고 원출력·source/실행 결속을 오프라인 종결 기록에 남긴다.

## 2026-09-13 Codx — ETF 과표 가용성 조사 종료

N4 정본이 허용한 정상 종료 상태에 따라 E2 조사를 ‘미입증’으로 닫았다. 기존 오프라인 원본3개의 SHA 불변과 빈 예제 보존 결과를 확인했다. 이는 API 전체의 미지원 판정이 아니며, E3/E4 계산 활성화는 분류·과표·취득 계보·계좌 지위·단위/절사 근거가 확보될 때까지 보류한다. Gemini의 ‘영구 차단’ 표현은 기각했고 기존 적격 opaque_total 계약을 유지한다. E5 공개 수수료 조사는 기존20행의 실제 계좌 적용 미확인 종료를 재사용하며 제품 요율은 변경하지 않았다. 원증거와 판정은 오프라인 N4 조사 기록에 보존한다.

## 2026-09-12 Codx — 에이전트 지침·프로젝트 스킬 정리

사용자 승인 범위는 직전 브리핑의 지침·검증·호출/배포 런북 정리와 스킬 7종 도입이다. 제품 구현 계획 게이트를 다시 요구하지 않는 명시적 문서·스킬 유지보수로 수행했다. 기준 HEAD는 `20dbc926f314a2074d948c2d338adaed91542a2c`이며 기존 제품 변경·운영·계좌는 이번 대상이 아니다.

### 근거와 기각

- `scripts/validate-all.sh`의 full 분기는 이미 `tz-matrix-test.sh all --strict`를 호출한다. 기준 HEAD와 작업트리 양쪽 소스를 대조했다. 별도 전체 시간대 실행을 요구하던 문구를 정리했고 검사 스크립트 자체는 수정하지 않았다.
- `rg --files --hidden --no-ignore docs/jobs/todo`와 지침/스킬 관련 검색으로 열린 계획을 확인했다. N15 계획의 미장 세션 제품 정책 변경은 별도 작업이다. 이번 공통 규칙의 기존 Ⅲ~Ⅴ 절은 바이트 그대로 보존했다. 옛 열린 지시서의 작업별 완료 기준·배포 범위를 이 유지보수로 일괄 재작성하지 않았다.
- worklazytools 런북 전체 교체는 기각했다. 이 저장소에서 필요했던 write·실제 모델/경로 확인, coordinator 교체 순서, 운영 overlay 잔류 방지, NXT reader 재결속을 보존해야 한다.
- `scripts/nxt-calendar-cutover.py`는 `--write`를 생략한 검증을 지원하며 `--verify-only`라는 옵션은 없다. 기본 deploy/verify 스크립트는 NXT 게이트를 실행하지 않는다. 현재 C를 유지하는 reader 재결속과 C 전진을 배포 런북에서 구분했다.
- 과거 AppArmor/bwrap·옛 broker 잔류·삭제 프록시·자기 프로세스를 찾는 감시·운영 overlay·OOM 오판 교훈은 호출/배포 런북의 관련 절차로 요약했다. 사고별 상세 원문은 기준 HEAD의 `CLAUDE.md` Git 이력에 보존되어 있다. 옛 복구 명령을 현행 원인 확인 없이 실행하는 방식은 기각했다.
- 외부 스킬 전체 복사는 기각했다. 별도 Playwright CLI 설치, Next.js 제외, 일반 UI 수리의 재디자인·자동 전체 검사·스킬 연쇄 호출을 피하고 기존 저장소 진입점에 연결했다.

### 검증 기록

정적 검증과 독립 시나리오 검토 결과를 아래에 기록한다. 브라우저·제품 전체 검사·배포 게이트는 이번 문서·스킬 작업의 적용 대상이 아니며 실행하지 않았다. 이는 제품 작업의 미실행 게이트를 통과로 바꾸는 판정이 아니다.

| 검사 | 실제 결과 |
|---|---|
| skill-creator의 `scripts/quick_validate.py`를 각 SKILL 디렉터리에 실행 | 9개 설치본 모두 exit 0, `Skill is valid!` |
| Markdown 상대 링크의 실제 파일 존재 | 46/46 확인 |
| `.agents`·`.claude` 중복 설치본 비교 | 2쌍 바이트 일치 |
| 공통 규칙 기존 Ⅲ~Ⅴ 절 비교 | 바이트 일치, SHA-256 `b59e3b81471ae2e84a070a121c6414ac4d0920134e8fccfdd33092137eb42c92` |
| `git diff --check -- <이번 문서 경로>` | exit 0 |
| 이번 범위 밖 기존 추적 파일 대조 | 4,739개 SHA 불변. 다른 세션의 us_candle_store.rs·us_candle_update.rs·backlog 변경 3개를 별도 확인 |
| 독립 읽기 전용 검토 | 의견 요청·문서 승인과 기존 staging·검사 후 소스 변경·세션 UI 재현·reader 부분 배포의 5개 시나리오에서 중대한 지시 충돌 없음 |

처음 수행한 전체 작업트리 `git diff --check`는 기존 `docs/broker-apis/toss_openapi.json:11011`의 EOF 빈 줄로 exit 2였다. 해당 파일은 이번 범위 밖이라 수정하지 않았다. 이후 이번 문서 범위를 지정한 검사와 새 스킬 정적 검사를 수행했다.
최초 기존 변경 보존 검사는 실행 중 다른 세션의 제품 수리 통합을 감지해 실패했다. 후속으로 변경 경로와 스테이징 갱신을 확인했다. 공용 CHANGELOG·구조 문서에는 우리 추가분과 다른 세션 추가분이 함께 존재한다. 기존 인덱스를 복원하거나 사용자 수리를 되돌리지 않고, 별도 인덱스에 기준 HEAD와 이번 추가분만 담아 커밋한다. 현재 인덱스의 다른 작업 blob과 공용 파일의 나머지 내용을 유지한다.

검사 명령·원출력과 읽기 전용 검토 요약은 gitignored `docs/jobs/archive/agent-guides-maintenance-20260912/`에 보존한다. 재검증 시 quick_validate·상대 링크·두 사본·해당 변경 diff를 대조한다. 이 기록은 신규 스킬의 실제 제품 작업 성공이나 모든 런타임의 자동 인식을 증명하지 않는다.

## 2026-09-20 · N9 기동 소켓 오류 — 원인은 공급자 비영업 상태 (W-N9I 판정)

같은 컨테이너·같은 이미지(ca1b251a)의 두 기동을 원로그로 대조했다. 9/13 일요일 05:26 KST 배포 기동은 첫 10분 EOF 81건(미장 샤드 28~52만, 전부 TLS handshake 단계 bare EOF, close 1006 0건), 9/15 화요일 10:41 KST 재부팅 재시작은 첫 10분 소켓 오류 0건. 이전 오류 기동 5회(74·42·193·42·81)는 모두 KST 토·일 새벽이었다. 판정: 코드 결함이 아니라 LS 야간·주말 게이트웨이 상태이며, N9-10의 「기동 오류 0」 기준은 평일 장중 또는 07:55 직전 기동에만 적용한다. 부수 관측: LS는 매일 06:10 KST 정각 전 소켓에 `close 1000 Bye`를 보낸다(07:55 재구축과 별개); 9/19 토요일 낮 서버 무응답 2시간 동안 dial 재시도 약 5,000건은 57샤드×(45초 handshake timeout+backoff≤30초)의 산술치 → backoff 상한 확대는 backlog 권고. 이전 집계의 `10003` 건수는 종목코드·revision 문자열 오집계였다(실제 rate limit 0). 조사 Gemini(agy), 원로그 재확인 Claude. — Claude

## 2026-09-27 CAL-0c r7b 잔여 P2 비차단 판정 (Claude)
- Astra CAL-0c-r7b F01(P2): `kis_request_range` 가 길이 ≤ 창이면 target 포함을 보지 않아, running 캠페인의 W/M/Y frozen target 이 KIS 창(W 400·M 1200·Y 4000일)보다 오래되면 보충 요청에서 빠진다.
- 판정: 비차단. 도달 조건이 캠페인 400일 이상 정지(매일 실행·W/M/Y 평가일 = 오늘)로 사실상 불가능하고, 실패 형태가 fail-safe(대상 종목 pending·미해결 표시, 데이터 손상 없음)다. 국장·미장 일봉 수집 전면 정지(listing 예산 초과)를 푸는 64d36163 배포가 우선. backlog 후속으로 target 포함 guard 추가.

## 2026-09-28 CALREPLAY r4 잔존 B1 비차단 판정 (Claude)
- Astra CALREPLAY r4(`9892dca6`): r3 B1 중 「반복 Busy 이월이 매 실행 예산을 먼저 소비해 현재 좌표가 보류」가 남음(재현: 매 실행 `RunBudget::new(1)`, 실행 간격 >300초).
- 판정: 비차단. 운영 미장 캠페인은 `NO_CALL_GUARD`(`us_candle_store.rs:349`, `US_CANDLE_UPDATE_RUNAWAY_MAX_CALLS` 미설정 — 운영 컨테이너 env 확인)라 호출 수로 예산이 소진되지 않는다. 반례는 운영자가 명시적으로 아주 작은 호출 가드를 줄 때만 성립하고, 그 경우에도 Busy 이월은 좌표당 300초에 1회·최대 64좌표로 제한된다. 실패 형태는 지연(현재 좌표 pending)이며 데이터 손상·잘못된 저장이 아니다.
- r4 비차단(공급 공백 조기 반환에서 busy_retry_count 미초기화)과 함께 backlog 로 둔다. r1~r3 의 다른 차단은 모두 해소 판정.

## 2026-09-29 주·월·년봉 저장 시점 변경 (Claude)
- 사용자 결정: 주·월·년봉 확정봉은 기간 마감 당일 저장(국장 9/28 「내가 제안한 방식으로 해」, 미장 「미장도 제한 풀어」). N14-D 주말 창은 주식 W/M/Y 에서 폐지. 근거 실측: 005930 W 응답(include_today=1)이 9/4 다음 9/28 — 차트는 현재 칸 1개만 API, 과거 칸은 저장소.
- 주말 큐 방식 CAL-0g(1b52d46d)는 Opus r3 통과했으나 통합하지 않음(참고 보존). CAL-0h Opus r1 차단 2(소진 반복·rebase 소실) → r2 차단 1(커버리지 이전 이력) → r3 통과. CAL-0i Opus r1 차단 2(정산 D 재개·N1 미장 전송) → r2 통과(운영본 02c8e8b1 병합 포함).
- 비차단: 영구 결손 좌표는 새 기간당 LS2·KIS1(Y 는 LS2), 레거시 US 주말 항목 Completed 표시의 관측 집계, W-D-f 수동 재시도 계약이 일일 지연으로 대체, 계획마다 달력 원장 복제 비용.

## 2026-09-29 Codx — CAL-0k 구현 판단(정식 검수 아님)

미장 병렬 상한은 국장과 같은 `CANDLE_UPDATE_MAX_INFLIGHT`를 재사용한다. TR별 건강한 고유 키 수는 코디네이터 capabilities가 권위이며, 물리 요청 간격은 코디네이터가 계속 소유한다. 완료 순서와 커서를 분리하고 좌표 저널을 먼저 기록해 재기동 시 완료 좌표와 커밋된 WAL intent를 재송신하지 않는다. 일일/기간 저널의 정리 범위를 분리해 다른 단계의 미완료 기록을 지우지 않는다. 명시적 유한 호출 예산은 작업자별 예약으로 나눠 총량 초과를 막으며, 한 작업자가 예약을 소진하면 해당 실행은 보수적으로 이월할 수 있다.

사용자 제공 운영 수치는 2,346 legs/163분이며 단계별 운영 원자료는 이번 공간에 없다. 합성 fixture의 permit/HTTP 입력과 실제 로컬 저장·CPU·쓰기량은 운영 처리량 추정과 구분한다. 작은 정상 집합에서는 저널 바이트가 늘 수 있고, 격리 이월 집합이 클수록 전체 체크포인트 반복 쓰기를 줄인다. 근거·국소 검사·미확인은 `.sol-logs/CAL-0k/report.md`에 기록한다.

## 2026-10-07 Codx — SPLIT-P6-U7-F2 구현 근거(정식 검수 아님)

옛 graph의 left/right_indicator_output은 실행기가 읽던 별칭이 아니었다. 분리 전 interpreter는 지표 노드 output의 alias 캐시를 읽었으므로 정본 left/right_output으로 변환하면 새 의미가 생긴다. 역사 생성기의 kind별 장식만 제거하고, 같은 승인 표본에서 확인한 typed state null 거부도 기존 미설정 의미로 수리했다. 원문 키 51개·실제 생성 입력·역사 plan/판정·검사 증거는 `.sol-logs/SPLIT/p6-u7-f2-report.md`에 보존한다.


## 2026-10-19 Codx — CALIMP-P2-CANDLE 구현 근거(정식 검수 아님)

새 proof는 schema3 원장 행이 명시했을 때만 읽는다. 외부 bundle이 존재한다는 이유로
기존 원장을 교체하지 않는다. manifest/file/행 해시뿐 아니라 Python 변환 결과와
Rust 재계산 전체 투영을 대조하며 실패 날짜만 미확인이다. 특수일 경계는 기존
boundary_overrides 소비자에도 같은 값으로 전달한다. scope 만료는 파일 변화 없는
replay 캐시에서도 갱신한다. 동결 도구는 기존 C1 판독기의 날짜/상태/창/종료 시각과
미확인 값을 별도 파일로 보존하며 원본에 쓰지 않는다. 이전 replay 고정 코드의
혼합 원장 거부를 원복 근거로 시험하고, 이전 전체 이미지 운영 검증과는 구분한다.
상세 입력·명령·검사 수·권한 제한은 `.sol-logs/CALIMP-P2-CANDLE/report.md`.


## 2026-10-23 Codx — BT-C4 구현 근거(정식 검수 아님)

미장 전체 실행이 보유하던 원장 쓰기 허가를 실제 변이에 한정하고, 활성 동결 종목 집합과 정비 요청을 기존 collection gate에서 함께 직렬화했다. 휴지통은 좌표를 없애지 않고 reads를 가리며, 영구 은퇴만 원장 dates·WAL·체크포인트를 U30 단계로 정산한다. 보안 경계 단언 삭제는 없고, 투자자 수급은 범위 밖이다. `docs/bt-c4-handoff.md`에 승인 요구·소비자·실행 조건·C5 응답 계약·검증 증거를 연결했다.

## 2026-10-19 Codx — CALIMP-P3-CANDLE 구현 판단(정식 검수 아님)

- C1: Go도 manifest/file/source-row SHA와 P1 동형 변환을 재검증한다. NXT 새 proof는 C1 binding이 필요 없고, KRX 지수 신선도는 정규+종가단일가의 15:30 종료를 사용한다. 만료는 매 판정과 캐시 만료에 반영한다.
- C2: 코어 기동은 기존 원장 판독만, 주기 writer는 외부 import만 한다. 수동으로 남은 reconcile도 import state/행이 있으면 쓰지 않는다. 삭제는 P4.
- C3: 같은 manifest의 재수신은 proof.downloaded_at을 고정한다. transport 성공 시각은 따로 기록한다. state/ledger는 개별 원자 교체라 교체 중 mismatch는 미확인; 다음 기동/지정 시각에 재투영한다.
- P2 동결은 공식 행만 포함한다. 이전 US/index 비공식 근거는 재생성 없이 보존하며, 동결에서 빠진 이전 공식 좌표는 전환을 차단한다.
- NXT 가격 아카이브 날짜 page-walk는 C1과 독립이어서 유지했다. C1 refresh/규칙투영/후보 생성의 자동 실행은 정지했다. 입력 분리·코드 삭제는 P4다.
- 공개 2026/2027 자료는 격리 경로에만 GET했다. 운영 원장·WTS 저장소·브로커·비밀값·호스트 설정은 접근/변경하지 않았다. nft 커널 판독은 권한 제한으로 미확인; Compose/정책 소스 판독과 실제 공개 GET 성공을 구분했다.
- 상세 명령·선택 건수·격리 이행 결과·미확인 사항: `.sol-logs/CALIMP-P3-CANDLE/report.md`. 다른 모델 호출 금지에 따라 Jev/Opus 호출은 없으며 정식 검수 통과를 주장하지 않는다.
