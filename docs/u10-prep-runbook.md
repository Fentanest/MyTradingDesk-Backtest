# U10·U30 실행 준비 및 복구 절차

P8-U10-PREP / 기준 `6ea4a230` / 2026-10-14 / Codx.
이 문서는 후속 승인된 운영 실행용이다. 이번 작업에서는 운영 POST·challenge·수집·삭제·drain·복구를 실행하지 않았다. 코드 반영/배포와 운영 실행 승인은 별도다.

## 공급자 원문 오류 행 예외 승인 입력 (PRE-2/3)

새 U10 reimport 입력은 검수·출고한 추적 계약 파일의 **원본 바이트 SHA와 entries 길이**를 다음처럼 함께 고정한다. 임의 경로/행 목록을 HTTP Intent에 보내지 않는다. 아래 SHA/count는 실행 예제가 아니라 형식이며, 실제 실행서에서 배포 revision·내장 파일과 대조한 값으로 작성한다.

```json
"row_exception_approval": {
  "approval_file_sha256": "<검수·출고한 provider-row-exceptions.json 원본 SHA-256>",
  "entry_count": 18
}
```

`plan`/state는 이 기대값을 보존한다. 최초 새 run inspect 전에 인증된 공개 `GET /api/system/ops/candle-ingestion/reimport/status`의 `{current_approval_file_sha256,current_approval_entry_count,runs}`를 대조하며, 불일치·누락·구 배열이면 inspect/challenge 전에 중단한다. 수동 조회에서 run 목록은 `.runs`로 읽는다. 빈 entries 파일도 실제 파일 SHA/count=0을 입력하되 생성 run의 `approval_file_sha256`는 `null`이다. entries가 있으면 run SHA는 고정 파일 SHA다. inspect 후와 apply 전에도 저장 run SHA·manifest artifact SHA 및 좌표 성공 내역을 대조한다. Rust·Go·u10은 같은 고정 후보로 함께 반영한 뒤 사용한다.

기존 input/state에 이 필드가 없으면 예외 없는 구 run으로만 재개한다. 구 input을 고쳐 새 목록을 주입하지 않으며, 해당 state로 신규 run을 만들려 하면 중단한다. run ID도 없는 구 pending inspect는 보존하고 서버 GET/기존 운영 증거로 먼저 정산하며 새 목록을 선택해 재전송하지 않는다. 기존 run 재개 때 현재 이미지 SHA를 읽어 덮어쓰지 않는다. 목록을 비워 출고해도 기존 고정 run이나 이미 적용한 데이터는 취소되지 않는다. 철회·복구는 제품 계약과 승인된 별도 실행서를 따른다.

성공 행 제외는 batch의 `row_exceptions`에 좌표·run ID·artifact SHA·승인 파일 SHA·`row_exceptions_applied` 전체로 보존한다. 마지막 summary의 `row_exception_candidates`는 후보에서 제외한 논리 행의 좌표 내역이며 `row_exception_applied`는 receipt의 manifest SHA와 settlement까지 확인한 내역이다. `excluded_provider_integrity`의 부적격 좌표와 실패 전용 `failure_detail`에 성공 내역을 섞지 않는다. 상세·해시·영수증/정산이 어긋나면 apply 발주/완료 판정을 중단한다. 이 문구는 PRE-4 운영 trial·재적재 실행을 승인하지 않는다.

## 좌표와 보존 조건

- U10 `reimport`는 D만 받는다. 주식 `venue=krx|nxt|unified`, 6자리 ASCII 영숫자 코드; 지수 `venue=index/krx`, 저장 코드 `001|101|301`. 필드 순서는 venue/period/code/start/target이다. **001→0001, 301→1001, 101→2001**이며 조사서의 101/301 매핑은 정정한다.
- 주식은 한투 FHKST03010100·수정주가 0(`adjusted`), 지수는 FHKUP03500100(`provider_official`)이다. 지수에 주식 수정주가 옵션을 붙이지 않는다. 기존 혼합 LS/KIS/미귀속 행은 원본 그대로 보관하고, 원문 proof가 있는 행은 proof도 보존한다. 과거 출처를 추정해서 LS로 바꾸지 않는다.
- 기존 날짜 전체와 target 날짜가 후보에 없으면 apply 불가다. 빈 원본·손상·proof 누락·깊이 부족을 전체 완료로 집계하지 않는다. D·분봉은 U30 대상이 아니다.
- **F1 보존 수리**: 영숫자 종목 W/M/Y 는 옛 값 보존, 재확보 경로는 정비 이월. `0000D0` 등 문자가 포함된 6자리 종목은 요청 형식 지원만으로 기존 파일을 삭제하지 않는다. 신규 inspect와 이전 artifact의 apply 모두 거부하며, `reset recollection unsupported or unverified; original preserved: <좌표>`가 오류 응답 또는 application 결과와 서버 경고 로그에 남는다. 숫자 6자리 종목의 기존 동작(기존 제외 코드 `008500` 보호 포함)과 지수 경로는 유지한다. 숫자 형식도 실제 공급을 보증한다는 뜻은 아니며 새 재확보 증거 체계·설정은 추가하지 않는다.
- U30 신규 inspect는 정상 수집 형식 밖의 **기존 파일**과 새 수집 제외 코드 `008500`을 거부한다. 없는 파일의 과거 artifact/미수신 상태 조회 호환은 유지한다. 실행기 계획은 없는 파일도 지원 형식만 받는다. 적용 때도 maintenance 잠금 안에서 같은 검사를 반복하므로 이전 버전 artifact로 `008500` 기존 파일을 삭제할 수 없다. 제외된 파일은 입력 원장에 별도로 남겨 보존하며 전체 완료에서 빼버리지 않는다.
- 한투 엑셀 `kis_api_collection-20261004.xlsx`, 주식 기간 시트 B31~G31은 `FID_INPUT_ISCD`, `string`, 길이 12, 종목코드 예시다. 숫자만이라는 제한이 없어 WTS와 같은 6자리 ASCII 영숫자 검증으로 전달한다. 이것은 형식 지원 근거이며 **모든 영숫자·상장폐지·과거 NXT 코드의 실제 공급을 보증하지 않는다**. 운영 조회는 미실행이다. 지수 50건·주식 100건 한도는 날짜창 수집에 반영한다.

## 실행 전 고정할 입력

1. 별도 승인된 코드 배포·공식 명세/달력 준비를 확인한다. 20:10·20:30·05:00 KST 자동 갱신에 앞서 drain한다(국장 KRX 갱신은 2026-10-22 부터 16:10→20:10). 일정 사이에 작업이 끝날 것이라는 가정만으로 실행하지 않는다. drain latch가 다음 자동 기동도 차단한다.
2. 원본 파일 목록·SHA256·원천별 행 수·첫 날짜·마지막 확정 날짜·카탈로그 밖/제외 목록을 새로 만든다. 기존 조사 수치는 움직이는 writer 아래의 과거 스냅샷이다. 각 U30 좌표의 재확보 가능성/미지원 처분은 운영 담당이 확인한다. 특히 옛 코드와 NXT 편출 코드가 현재 카탈로그 재수집에서 자동 복원된다고 가정하지 않는다.
3. 아래 drain 완료 후 **복구용 전체 일관 스냅샷**을 먼저 확보한다. 형식·지수 지원 시험은 1~2좌표를 명시한 별도 입력으로 진행한다. trial 성공을 전체 완료로 확대하지 않는다.
4. 최과거 날짜와 target은 승인된 UTC 날짜 라벨(YYYYMMDD)로 고정한다. 지수/주식 모두 현재 형성 D를 넣지 않는다. U30은 좌표별 start/target을 입력에 함께 고정하며 W는 월요일, M은 1일, Y는 1월 1일 라벨을 쓴다. target은 해당 기간의 마지막 개장일 정산까지 끝난 닫힌 기간이어야 한다. 예를 들어 2026-10-14 기준 W=20261005, M=20260901, Y=20250101은 조사 가정이며 운영 달력 확인 없이 확정값으로 쓰지 않는다. 서버는 기존 BoundaryPlan으로 target의 닫힘과 기간 첫날 라벨을 확인하고 형성 중·달력 미확인은 등록을 거부한다. U30 달력/기간 계획 보류가 있으면 reset부터 실행하지 않는다.

입력 예시(설명용; 그대로 운영 실행하지 않음):

```json
{"family":"reimport","coordinates":[{"venue":"krx","period":"D","code":"0000D0","start":"20260102","target":"20261013"},{"venue":"index/krx","period":"D","code":"001","start":"19850104","target":"20261013"}]}
```

```json
{"family":"period-reset","coordinates":[{"coordinate":"candle-store/krx/W/005930.csv","start":"19841231","target":"20261005"},{"coordinate":"candle-store/index/krx/M/001.csv","start":"19850101","target":"20260901"}]}
```

초기 U10 run ID는 빈 값으로 전송하고 서버가 반환한 ID를 보존한다. U30은 실행기 bundle ID와 순번으로 run ID를 만든다. 주식 D 90일창·지수 D 49일창 추정 합계 49,152 이하(65,536 lifetime cap의 25% 여유), 최대 512좌표씩 분할한다. 한 좌표 추정 512호출 이상은 계획 단계에서 중단한다. U30은 최대 1,000좌표씩 분할한다. 추정은 재시도/추가 페이지/실제 공급 깊이의 보장이 아니다.

U30 reset intent에는 기존 경로 문자열만 보낸다. start/target은 UTC 자정 epoch의 기존 required_start_ts/required_end_ts로 변환해 계획 해시와 실행기 상태에 보존하고 receive 등록에 전달한다. 서버 요청 원장과 주식 커서/지수 조회가 이 범위를 사용하며 재시작 시 현재 날짜로 바꾸지 않는다. 기존 경로 문자열 입력은 plan/resume 등 이전 상태 복구용으로 읽을 수 있으나 날짜가 하나라도 없으면 receive는 resume·등록 전에 중단한다. 고정 입력에 날짜를 사후 추가해 기존 state 해시를 바꾸지 않는다. 동일 등록의 재전달은 동일 범위를 유지하며, 기존 요청의 범위가 다르거나 무날짜이면 자동 병합하지 않고 충돌로 거부한다. 날짜 없는 일반 등록 API 동작은 유지한다.

## 실행기

`python3 scripts/u10-prep.py plan --input <고정입력.json> --state <작업진행.json>`

`run --trial`도 **기본은 무송신**이다. trial은 입력 전체가 1~2좌표일 때만 허용한다. 자동으로 첫 두 좌표를 골라 범위를 줄이지 않는다. `--execute` 없는 모든 phase는 계획만 출력하고 상태 파일도 만들지 않는다.

실제 실행 인자는 다음처럼 지정한다. drain/resume도 인증된 gateway의 challenge·durable intent 경계를 사용한다. 값은 인증 토큰이 아니라 파일/URL/비밀 아닌 정책값이다. 기존 curl 설정 파일은 운영자가 관리하고 0600으로 제한한다. 토큰을 명령 인자·로그·문서·입력 JSON에 넣지 않는다.

```text
python3 scripts/u10-prep.py <phase> --input <고정입력.json> --state <작업진행.json>
  --gateway <인증된-gateway-origin>
  --auth-config <기존-운영자-curl-config> --execute
  --health-file <신뢰하는-최신관측.json> --disk-path <실제-보관볼륨-경로>
  --min-free-bytes <스냅샷+보관+후보+WAL+여유-예약바이트>
  --max-rps <승인된-총수집유량> --max-error-rate 0
```

인증 curl config는 인증 header만 담는 운영자 관리 파일이어야 한다(다른 URL, output, retry, redirect, trace 지시를 넣지 않는다). core는 기존 사설 경계에서만 접근하며 새 공개 포트를 열지 않는다. collector mutation의 operation_class는 ingestion_collectors_drain/resume, scope는 request_id=collectors 고정이다. core 내부 endpoint는 gateway가 전달하며 실행기가 직결해 인증을 우회하지 않는다. 설정 파일 내용/비밀값은 실행기가 출력하지 않는다. 오류 출력은 HTTP 상태나 고정 분류만 남긴다.

읽기 GET(run 상태·좌표 상세·collector 상태)의 HTTP 503 또는 연결/읽기 시간 초과(curl 28)는 기존 poll deadline 안에서 최대 6회·10초 간격으로 재관측하며 매 시도 health 가드와 남은 요청 시간 한도를 적용한다(단독 GET/상세 묶음은 기존 runner timeout 사용); 미회복·다른 HTTP 오류·파싱/identity/artifact 불일치는 STOP이고 POST 재시도·신규 발주 가드·pending/idempotency 정산은 변경하지 않는다.

`health-file`은 기존 운영 관측자가 원자적으로 갱신하는 입력이다:

```json
{"observed_unix":0,"rps":0,"error_rate":0,"calendar_ready":false,"alarm":null}
```

위 값은 **의도적으로 실행 불가인 형식 예시**다. 관측 시각(UTC epoch seconds), 해당 관측 구간 실제 물리 호출/초, 오류율, 입력 target의 해당 축·주기에 맞는 달력 닫힘 여부, 실제 관측 실패와 run별 GET 경보를 채워야 한다. 60초 넘는 자료·미래 시각·미확인 달력·경보·정책 초과·디스크 여유 부족은 다음 action을 막는다. **신뢰할 최신 관측 공급자가 없으면 execute 불가**이며 값을 0으로 꾸며 통과시키지 않는다. 보관 볼륨과 canonical 볼륨이 다르면 두 볼륨 모두 사전 용량 점검하고 더 엄격한 예약을 적용한다.

P8-U10-OBS 전경 관측 도구(배포된 gateway의 확장 `/metrics`와 core/gateway의 달력 `timeframe` 조회 지원 필요):

```text
python3 scripts/u10-health-sampler.py --gateway <gateway-origin>
  --auth-config <기존-운영자-curl-config> --input <고정입력.json>
  --state <작업진행.json> --health-file <관측.json>
```

출력 부모 디렉터리는 미리 준비한다. 별도 터미널에서 전경으로 실행하며 서비스·타이머를 설치하지 않는다. `--once`는 한 번의 실행 불가 기준 표본만 저장한다. 기본 5초 주기, GET당 최대 3초·한 회차 10초 예산이며, 느린 조회는 회차 실패로 남긴다. 같은 출력은 파일 잠금으로 단독 갱신하고 임시 파일 fsync→원자 교체→부모 fsync로 저장한다. Ctrl-C/SIGTERM은 `sampler_stopped`를 기록한다. 강제 종료·출력 쓰기 실패 시 마지막 파일은 최대 60초 뒤 실행기의 stale 가드에 걸리며, 파일 존재만으로 sampler 생존을 판단하지 않는다. 조회 실패 뒤 다음 회차에 재조회하고, 유량은 연속 두 표본이 확보된 뒤 다시 계산한다. 프로세스 자동 재시작은 제공하지 않는다.

- `open_trading_api_kis_business_send_*`: gateway의 모든 KIS **business HTTP Do 시도**(키 풀 전체 포함), 완료 결과 6종, inflight, 계측 세대 UUID·단조 uptime을 한 잠금 안에서 노출한다. 인증/송신 승인/유량 대기 실패는 시도에 넣지 않는다. 완료는 본문 판독·HTTP/브로커/schema 판정 이후다. tokenP·다른 프로세스·LS 호출은 이 범위가 아니다. 비밀·요청 URL·본문·종목·키 라벨은 새 지표에 없다.
- `rps=Δ송신시도/Δuptime`, `error_rate=Δ실패완료/Δ전체완료`다. 완료율을 송신율로 쓰지 않는다. 수집 풀의 기존 단일 송신 transport만 물리 시도와 대응한다. redirect/내부 재시도가 가능한 일반 transport의 시도가 섞인 구간은 `physical_send_scope_unverified`로 보류한다. 최초 표본·세대 변경·카운터 감소/누락·관측 실패는 `-1`과 경보를 쓴다. 무송신 구간의 RPS 0은 실측 delta이며, 완료가 없는 구간 오류율은 `-1`(미확인)이다. 누적 counters와 interval/delta는 별도 필드다.
- F5: scope 경보는 `Δunbounded_attempts_total > 0`일 때만 발생하며 과거 누계와 전체 inflight를 결합하지 않는다; run·artifact 결속과 정상 inspection이 확인된 live applying의 미정산은 `application_pending`으로 기존 deadline 내 GET만 대기하고 신규 POST·정지 후 미정산·실패·identity/artifact 불일치·기타 안전 가드는 계속 차단한다. — Codx
- **확인된 idle의 시작·재개**: sampler의 완전한 연속 두 metrics 표본이 같은 세대, `0 < Δuptime <= 60`, 정상 카운터·음수 delta 없음·물리 송신 범위 검증을 통과하고 `attempts_delta=completed_delta=0`, 앞/현재 `inflight=0`일 때만 `idle_observed=true`다. 실행기 health는 이 표식과 `flow_scope=gateway_kis_business_http_do`, interval/delta·현재 inflight·RPS 0을 확인해 **유일한 경보가 `no_completed_requests`인 경우만** 허용한다. `error_rate=-1`과 경보·원래 counters는 그대로 보존하며 공급자 성공이나 오류율 0을 뜻하지 않는다. 다른 경보·오래된/미래 관측·달력 미확인·디스크 부족·유량 상한은 계속 차단한다. 신뢰하는 이 sampler의 원자 출력이 출처 전제이며 표식은 인증 서명이 아니다. 외부 작성 JSON의 RPS 0/오류율 -1만으로 허용하지 않고, 값을 수동 추가해 통과시키지 않는다. 이 예외의 계측 범위는 gateway KIS business HTTP Do뿐이며 다른 프로세스·LS·tokenP의 무송신을 증명하지 않는다.
- **이미 발주한 U10 run의 GET 대기**: 최신·정상 유량·calendar_ready·검증된 metrics scope/interval이며 다른 경보 없이 완료 표본만 없는 `error_rate=-1`은 기존 poll deadline 안에서 GET과 다음 표본을 기다린다. run identity가 일치하고 첫 inspect가 inspecting 중이며 고정 artifact가 아직 없으면 sampler는 `artifact_pending`으로 구분한다. 두 대기 상태는 신규 inspect/apply 발주를 허용하지 않는다. 완료/실패 상태의 artifact 누락·고정 hash 변경·stale·과유량·실제 오류율 초과·다른 경보·디스크 부족은 계속 중단한다. 미확인이 계속되면 기존 poll deadline으로 종료한다.
- `calendar_ready`는 모든 입력 target이 해당 축·주기의 달력 조건을 통과할 때만 true다. U10 D는 해당 날짜의 `confirmed_open`과 서버 `reimport/operator.rs::closed`와 같은 **Asia/Seoul의 오늘보다 이전 날짜**를 모두 요구한다. U30 W/M/Y는 같은 GET에 `timeframe=W|M|Y`를 보내고 `target_period_closed=true`를 확인한다. 서버는 DATEPIN 등록과 동일한 `BoundaryPlan`의 `Due` 및 UTC 자정 `physical_ts` 일치를 사용하므로 기간 첫날 라벨·마지막 개장일 정산·달력 증거를 재사용한다. W/M/Y의 기간 첫날이 확정 휴장일이어도 서버 기간 판정이 true면 허용하며, 라벨 날짜의 `confirmed_open`을 추가로 요구하지 않는다. 형성 중 기간·잘못된 라벨·기간 내 달력미확인·판정 false/필드 누락은 계속 차단한다. 실제 W `20261005`와 Y `20250101`의 달력 증거 부족은 별도 운영 선행조건이며 projected 증거를 확정으로 바꾸거나 target을 앞당겨 통과시키지 않는다. **U10·U30 모두 좌표별 target**을 사용한다. U30 입력은 위 예시의 `{coordinate,start,target}` 객체이며 실행기는 이를 좌표 경로와 `required_start_ts`/`required_end_ts`로 변환해 등록한다. 최상위 target만으로는 재수집 날짜를 고정할 수 없다. index/krx는 KRX 달력, unified는 KRX/NXT 양쪽을 확인한다. `calendars[].confirmed`는 라벨 날짜의 확정 개장 여부 그대로이며, `closed`는 해당 주기의 닫힘 판정이다. 따라서 W/M/Y는 `confirmed=false, closed=true`여도 준비될 수 있다. 전체 과거 범위의 날짜별 준비나 W/M/Y 데이터 완전성 증명은 health 책임이 아니다.
- 인증 `GET /api/system/ops/candle-ingestion/reimport/status`는 run 목록 배열(`[]` 포함)을 그대로 반환한다. 개별 run 상세와 period-reset 조회는 기존 객체 응답을 유지하며 coordinate/page index는 reimport 개별 run에만 허용한다.
- state에 생성된 run ID가 있으면 인증 GET으로 failed/interrupted·미정산·고정 artifact와의 불일치를 확인한다. 아직 생성 전인 계획 batch는 조회할 run이 없으므로 경보가 아니며 첫 inspect를 막지 않는다. 입력/state/GET 누락·관측 실패, 세대 변경·카운터 감소 등 실제 관측 이상은 계속 차단한다. 관측 JSON에는 원문 응답/오류/인증 자료를 저장하지 않는다.
- **역할 분담:** health는 유량·오류율·target 달력·run 상태를 관측한다. 서버 U10 inspect/apply는 원본·후보·proof/hash·닫힌 D·기존 날짜 전체 포함 여부를 재검증하고 실패하면 교체를 거부한다(`kis_reimport.rs:332,490,863`, `kis_reimport/operator.rs:69,82,350`). U30은 별도 period-reset의 artifact/좌표·보관 검증과 수신 경로를 따른다. 실행 전 일관 snapshot manifest가 보관 범위와 파일 해시를 증명한다. live 원본/후보/보관 전체의 주기적 재해시는 health 범위 밖이므로 상시 `live_hash_binding_unverified` 경보를 만들지 않는다. health 통과가 snapshot 검증·서버 검사·출고 검수를 대신하지 않는다.

- **U10 공급자 HTTP 실패 재개(F3)**: 단일 HTTP 실패 건강 표본은 기존 deadline 안에서 GET으로 대기하고 정상 또는 검증된 idle 표본 뒤에 POST한다. `page_fetch_failed`는 run·artifact·좌표·빈 pending·미종료 cursor·잔여 예산·적용 미착수를 확인해 같은 run에서 이어 받는다. 같은 좌표에서 3회 연속 실패하면 `permanent_page_fetch_failed`로 분리하고 원본을 보존한다. 러너는 분리 좌표와 사유를 기록하고 남은 적격 좌표를 적용·정산한다. 전체가 제외되면 적용 호출 없이 미완료로 기록한다.
- F3 전체 정지는 5분 안에 서로 다른 실패 예약이 성공 진전 없이 5회 관측될 때 발생한다. 좌표의 신규 완주 또는 반영된 성공 페이지(`last_successful_call` 증가)가 연속 실패를 끊는다. 커서·누적 예산·감사용 `page_fetch_failure_count`와 관측 기록은 재기동에도 보존하고 같은 예약을 중복 집계하지 않는다. 기록된 정지 시각에서 5분이 지난 뒤 같은 state로 재개할 때도 기존 건강·승인 검사를 통과해야 한다. 새 sampler의 `http_failure_delta`가 없으면 기존 오류율 차단을 유지한다.
- **관측 일시 불가(F4)**: sampler의 `observation_failures`는 고정 endpoint 분류(metrics/calendar/run/input/state), HTTP 상태·timeout·GET 경과시간을 비밀 없이 기록한다; 기존 run GET 대기는 달력/run timeout·503만 기존 poll deadline 안에서 재관측하고 지속하면 STOP하며, 실제 달력 불허·잘못된 관측·stale·유량/오류율/디스크 차단은 유지한다. 미확인 표본을 정상으로 바꾸지 않고 신규 inspect/apply/drain/resume 및 challenge POST 직전 정상 관측·달력을 다시 확인하며, 완료 표본 없음(-1)은 실제 오류율 초과와 별도 중단 사유로 남긴다.

phase 순서:

**건강 경보로 실행기 drain이 막힌 긴급 정지**는 권한 있는 운영자가 기존 인증 gateway 절차로 수행한다(이번 작업에서는 미실행). 먼저 같은 실행기 state의 `collector_pending`을 확인하고, 미확정 drain이면 기존 scope/idempotency key를 보존한다. 미확정 resume이 있으면 그 전달 결과부터 조회·정산해 중복 제어하지 않는다. 새 drain은 새 identity를 영속 기록한 뒤 운영자 인증으로 `POST /api/system/ops/challenges`에 `{operation_class:"ingestion_collectors_drain",scope:{request_id:"collectors"},idempotency_key:<고정 key>}`를 보내고, 반환 challenge를 기록한 후 같은 인증으로 `POST /api/system/ops/candle-ingestion/collectors/drain`에 `{scope:{request_id:"collectors"},idempotency_key:<같은 key>,challenge_id:<반환 ID>}`를 보낸다. 결과 불명/만료 시 같은 binding/key에 새 challenge를 받아 재전달하고 기존 pending을 삭제하지 않는다. 인증 GET `.../collectors/status`의 `paused=true, drained=true`와 writers/inflight/maintenance 정지를 확인해야 정지 완료다. HTTP 성공만으로 완료라 하지 않는다. 이 직접 절차는 긴급 **drain**용이며 health 파일 조작·resume 우회·core 직결·새 API/CLI 옵션을 허용하지 않는다.

1. `drain`: gateway `POST /api/system/ops/candle-ingestion/collectors/drain`; `GET /api/system/ops/candle-ingestion/collectors/status`에서 `paused=true, drained=true`까지 기다린다. writers/inflight/maintenance가 실제 0/0/false인지 확인한다. 응답은 관측 UTC를 포함한다. 요청 취소는 작업 취소가 아니다.
2. `run`: 각 묶음의 challenge→inspect→GET→현재 hash 고정→새 challenge→apply→GET 정산을 **직렬** 수행한다. 각 묶음의 적격 좌표는 GET 정산 근거를 확인한 뒤 다음 묶음으로 넘어간다. U10 300초 시한 종료는 같은 run으로 새 inspect를 발주한다. 단 `range_complete && !eligible`의 서버 사유가 `candidate_integrity_or_proof_failed` 하나이면 해당 좌표는 원본을 유지하고 apply에서 제외한다. state의 `excluded_provider_integrity`에 좌표·사유·run/artifact 근거를 남기고 나머지는 계속한다. 서버는 run 단위 apply에서 부적격 좌표를 건너뛴다. 제외 좌표는 최종 `incomplete_count`로 분리하며 묶음을 성공(settled)으로 표시하지 않는다. 그 외 호출 상한·no_progress·파싱·날짜/proof 등 부적격 사유는 중단한다. 재개 후 calls 증가가 없으면 중단한다. action별 6회/분을 위해 10.1초 간격을 둔다.
3. U30 전체 reset 묶음이 settled인 뒤 `receive`: admission을 resume하고 **입력의 정확한 좌표마다** E-CTL registration을 전송한다. 따라서 카탈로그 밖 좌표도 등록 경로는 생기지만 실제 공급·완료는 별도다. 별도 전체 backfill을 중복 발주하지 않는다. 등록 응답(duplicate 포함)은 요청 ID 기록이며 coverage 완료가 아니다. 이 phase는 등록 발주까지만 담당한다.
4. `resume`: 수집기 latch를 여는 독립 동작이다. 정상 완료 뒤에는 applied/settled 수를 GET으로 별도 확인한다. 취소/실패로 run이 없거나 미완료여도 아래 중단 탈출 절차로 resume할 수 있으며, 이것을 U10/U30 성공으로 표시하지 않는다. E-CTL pending wake가 재개된다. 원래 paused 상태였던 개별 E-CTL 요청을 임의로 resume하지 않는다. 인증된 collector 재개는 gateway `POST /api/system/ops/candle-ingestion/collectors/resume`이며 위 실행기의 운영자 Bearer·challenge 경로로 호출한다. 이것이 updater/backfill을 시작하지는 않는다.

   **기본은 수집기 resume 뒤 자동 일정으로 따라잡기를 기다리는 절차다.** 원문 기본 시각은 KST **KRX 20:10·NXT 20:30**(KRX 는 2026-10-22 부터 애프터 종료 뒤 20:10, 코어가 이보다 이른 설정을 20:10 으로 올림), 미장은 **ET 16:00(KST 05:00 EDT / 06:00 EST)**다. 실제 활성 venue·일정 설정과 달력/수집 안전창을 확인한다(`candle_store.rs::venue_update_time`, `spawn_daily_updater`, `us_candle_store.rs`, `docker-compose.yml`). 자동 시각 대기는 실행 중이 아니며, 이미 지나간 자동 발화나 latch 해제만으로 따라잡기 완료를 보장하지 않는다. 실제 상태 GET·최신 진행 시각·기간별 증가량으로 시작과 완료를 확인한다.

   **즉시 따라잡기가 필요하면 운영 담당이 기존 사설 경계(core 컨테이너 네트워크) 안에서만, 인증 진입점 마련 전까지 총괄 승인 하에** `POST http://core-engine:2998/api/candles/update` 또는 `POST http://core-engine:2998/api/candles/backfill/start`를 사용한다. 사전 기록한 venue/period/throttle 인자와 backfill `force=false`를 유지하고 완료 키/페이지 예산을 초기화하지 않는다. U30 receive와 전체 backfill을 중복 발주하지 않는다. 확인 URL은 같은 경계의 `GET http://core-engine:2998/api/candles/update/status`, `GET http://core-engine:2998/api/candles/backfill/status`다. 이 core URL은 인증된 운영 진입점이 아니다. 총괄 확인상 별도 인증 재개 진입점은 없으며 이번 작업에서 새로 만들지 않는다. 인증 없는 `/api/engine/*` 경로를 운영 재개에 사용하지 않는다.
5. 수신 후 run별 GET `unreceived_count=0`, KIS 출처/기간 첫날 라벨/닫힌 버킷/깊이/달력·원장 증거, D 새 basis_mismatch 재발 여부를 확인한다. 실패/무자료/미지원은 따로 판정한다. U30 receiving=0은 이 추가 출고 검사를 대신하지 않는다.
6. **출고 검수 후** `release --release-reviewed`, GET 확인 후 `cleanup --release-reviewed`. 모든 run이 수신/정산/출고조건을 충족했는지 먼저 확인한다. 실행기는 미수신 동의를 자동 생성하지 않는다. 명시적인 미수신 예외 승인/acknowledge는 원인 확인 후 기존 운영 API 절차로 처리하고 근거를 남긴다. U10에는 HTTP cleanup이 없다.

새 POST 직전 pending intent·challenge·idempotency identity를 fsync한다. 동일 state의 파일 잠금이 실행기 중복 기동을 막는다. 고정 입력을 바꾸면 재개를 거부한다. 통신 결과 불명이면 **같은 phase/입력/state**로 재실행하여 같은 identity로 재조회/재전송한다. 새 state로 다시 시작하지 않는다. 재개 때는 60초 TTL이 지난 challenge를 재사용하지 않고 같은 intent/idempotency key에 새 challenge를 발급한다. 서버의 기존 durable ledger가 중복 전달을 정산한다. 정산 충돌은 자동 acknowledge하지 않는다.

상태 파일은 bundle ID, run 목록, artifact hash, 좌표, pending action, 시각별 calls 누적/관측 간 delta, settled 수, 등록 ID를 보존한다. 오래된 파일은 현재 실행 생존 증거가 아니다. 이 실행기는 전경 도구이며 대화 밖 감시 서비스/자동 재시작을 설치하지 않았다. 시간 초과·Ctrl-C·건강 중단 시 이미 발주한 inspect/apply는 서버에서 계속될 수 있다. GET으로 생존/정산을 확인하고 추가 발주만 멈춘다. 필요하면 collector drain을 별도 실행하고 실제 drain을 기다린다.

### 중단 후 수집기 다시 켜기

drain 직후 취소(run ID 없음), inspect/apply 실패, receive/release/cleanup 중단 모두 **같은 입력·state로 `resume --execute`**를 실행한다. 위 공통 인증·최신 health·디스크/유량 인자를 그대로 사용한다. 건강 중단의 원인을 해결하고 실제 관측을 갱신하며 정상값을 꾸미지 않는다. 실행기는 run_id나 전체 settled를 요구하지 않고, 미완료 run·pending apply·보관·오류 기록을 그대로 보존한다. `receive`와 달리 등록·apply·cleanup을 실행하지 않는다.

drain 응답이 끊겨 `collector_pending=drain`이면 같은 identity로 그 전달부터 정산한 뒤 새 resume을 요청한다. resume 응답 실패는 같은 phase로 재시도한다. gateway는 성공 기록이 없는 identity를 GET으로 확인하고 목표 latch 상태가 아니면 같은 action을 다시 전달한다. 성공한 identity의 재전달은 조회만 한다. 이후 새 drain을 수행한 경우 새 resume identity를 써야 하므로 이전 성공 기록을 지우거나 예전 HTTP 요청을 임의 재사용하지 않는다.

core가 `collectors_not_drained`로 거부하면 inspect/apply 및 writer의 실제 종료를 확인하고 같은 `resume`을 재시도한다. latch를 강제로 삭제하거나 미정산 receipt를 지우지 않는다. 재개 후 collector GET의 `paused=false`를 확인한다. 실패 좌표의 WAL/원장/receipt 문제는 기존 좌표 보호와 별도 원인 확인·정산 절차로 처리하며, latch가 열렸다고 실패 작업을 완료로 바꾸지 않는다. core/gateway 자체가 내려갔으면 서비스 복구 후 같은 state로 재시도한다.

## 보관 묶음과 되돌리기

HTTP rollback/restore는 현재 없다. `acknowledge`는 기존 WAL과 intent의 재대조·정산이며 옛 데이터 복원이 아니다. U30 old canonical.csv만 새 reader 아래로 복사하면 기간말/기간첫날 계약과 원장/WAL/커서가 어긋난다.

**실행 전 필수 복구 단위**: 모든 writer를 정지/drain한 시점의 (a) canonical 전체 root와 별도 equity/index bind, (b) physical-v2 ACTIVE·generation·WAL·legacy 원장·수집 요청/staging·updater/backfill 체크포인트를 포함한 상태 root 전체, (c) root와 분리된 `data-kis-reimport` 전체, (d) 해당 저장 계약을 읽는 코드/image revision 및 비밀 없는 mount 목록. 심볼릭 링크나 다른 파일시스템 때문에 빠진 bind가 없는지 `Mounts`만 읽어 목록화한다. 자격증명/.env는 복구 묶음에 담지 않는다. 사용자 데이터가 있는 모든 볼륨을 이 목록에 매칭한다. 스냅샷 원자성이 보장되지 않으면 후속 승인 하에 서비스를 정상 종료하고 복사한 뒤 다시 drain latch를 유지하여 시작한다. 데이터 볼륨은 삭제하지 않는다.

한 상위 출고 보관 디렉터리에 `bundle.json`(base, snapshot 시각, mount 대응, 상대경로·SHA256·크기, 실행기 state, 각 run ID/artifact SHA)을 두고 아래 run 보관물을 모은다. **실행기의 state는 목록이지 실제 파일 보관 검증이 아니다.** 실행 담당이 실제 보관 복사본과 해시를 대조한 뒤 전체 삭제를 시작한다. 서버의 1,000좌표 제한 때문에 내부 run은 여러 개이며, 상위 보관 단위를 1개로 묶는다. 이 해석의 출고 승인이 없다면 U30 전체 실행은 보류한다.

- U30: `data-kis-reimport/period-reset/<run_id>/manifest.json`, `shared.json`, 좌표별 `canonical.csv`, `retired.wal`, `ledger.json`; 별도 root의 `candle-ingestion/period-reset/runs/` artifact/receipt와 coordinates 상태도 포함.
- U10: `<run_id>/originals`, response/provider/row proofs, manifest, comparison, `applications/<index>/canonical.csv`와 원본 proof, receipt, settlement. 원본/후보/WAL binding을 함께 보존.

**되돌리기 실효성 리허설은 미실행·미확인이다.** collector latch만으로 전체 writer 정지를 입증하지 않는다. 외부 writer·별도 bind까지 포함한 전체 writer 정지와 일관 snapshot 확보가 아래 복구 절차의 전제다.

최소 정식 복구 절차(이번에 실행하지 않음):

1. 추가 발주를 중단하고 drain latch를 닫는다. 서버 inspect/apply가 끝났는지 GET·실제 프로세스 확인 후, 별도 복구 승인으로 **관련 writer 서비스 전체를 정상 종료**한다. 강제 kill·receipt 삭제·WAL 잘라내기를 사용하지 않는다. 중간 충돌이면 종료 전 증거를 보존한다.
2. 사고 시점 root/보관/상태를 별도 사건 묶음으로 보존한다. 기존 운영 경로 위로 파일을 덮어쓰지 않는다.
3. 실행 전 전체 snapshot을 **새 격리 경로**로 복원한다. bundle manifest의 모든 해시/크기를 대조하고 mount 대응/소유권을 확인한다. 부분 artifact밖에 없다면 여기서 멈춘다: CSV+retired.wal만으로 physical-v2와 요청/checkpoint 전체를 역산하는 자동 복구는 제공하지 않는다.
4. snapshot과 호환되는 코드 revision으로 격리 기동한다(브로커/스케줄러 송신 차단, collectors latch 유지). 기존 시작 WAL recovery·series ledger readiness를 실행하고 root/원장/CSV·proof·요청/커서가 snapshot과 정합인지 읽기 검증한다. U30 이전 기간말 라벨 snapshot은 그 라벨을 읽는 승인된 이전 코드와 함께 복원해야 하며 U28 reader에 그대로 노출하지 않는다.
5. 복구 후보 검수 후 권한 있는 운영 담당이 정지된 서비스의 data bind를 검증된 복구 root로 교체한다. 사고 원본 root는 보존한다. 운영 GET/readiness 및 지정 표본 확인 뒤에만 writer를 명시 재개한다. 복구 성공 확인 전 snapshot·U10/U30 보관을 정리하지 않는다.

전체 snapshot이 없거나 코드/달력 계약이 맞지 않으면 **되돌리기 불가/미확인**으로 보고하고 전진 수리 여부를 총괄에게 넘긴다. 이 문서는 부분 파일 복사로 복구됐다고 선언할 수 있는 근거가 아니다.

서명 — Codx

- **U10 F6 관측·증거**: inspect 종료 뒤 인증 `?coordinates=true` GET 한 번으로 같은 manifest hash의 좌표 요약을 대조한다. 기존 개별 `coordinate_index/page_index` GET과 apply/정산 결속은 유지한다. core·gateway·runner를 함께 반영해야 하며 구 gateway의 요약 미지원은 결속 오류로 정지한다. 기존 schema-v2 manifest와 고정 input/state는 그대로 재개하며 원자 저장 빈도는 줄이지 않는다. 신규 page fetch 실패는 run 아래 `failures/{coordinate_index}-{reservation}.json`에 좌표·커서·UTC 관측 시각·gateway/provider HTTP·msg_cd·본문 SHA-256·Retry-After·분류를 불변 저장한다. U10 전용 요청 표식에만 구조화된 공개 시세 오류 메타데이터를 반환하며 인증·계좌·자유문 본문/메시지는 저장하지 않는다. 과거 소실 원문은 복원되지 않는다. — Codx
