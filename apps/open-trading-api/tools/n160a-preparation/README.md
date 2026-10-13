# N16-0a 준비 artifact — Codx, 2026-09-09

N16 정본 §4·§11의 발주 입력이다. production module, route, cache, overlay를 연결하지 않는다. 유일 schema는 `../../contracts/intraday-evidence-v1.schema.json`, golden 정본은 `../../contracts/fixtures/intraday-evidence-v1/manifest.json`이다. Go/Rust/TS는 이 파일을 실제로 읽는다. 언어별 wire 모양을 별도 등록부에 재정의하지 않는다. 기존 generated 영역은 대상이 아니다.

## 기술 선택과 기각한 대안

| 항목 | 고정한 선택과 근거 | 반례/제한 |
|---|---|---|
| fetch | 닫힌 `not_attempted / returned / failed / unknown`. returned는 실제 응답 반환 사실만, complete/정상 OHLCV/피복을 뜻하지 않는다. stop_reason은 비어 있지 않은 open string이며 세부 공급자 사유를 보존한다. page_chain_hash는 nullable lowercase SHA-256. | `producer-*`가 실제 fetch 입력을 그대로 보존. 알 수 없는 fetch enum은 invalid. 실제 조회 후 not_attempted로 채우는 기본값은 없다. |
| 세대 | response/calendar/slot_contract/policy는 필수 opaque nonempty string. source/evidence는 nullable. 숫자 변환·정렬 없음. | 필수 세대 미확보는 `generation_unavailable:<정확 필드>` preparation error, evidence 미발행. 후속 route가 이 원인을 typed unavailable로 전달하는 검사는 아직 남는다. |
| absent/invalid/future | optional 객체 부재와 literal null/빈 객체/필수 필드 오류를 분리한다. 미래 schema integer는 unsupported_schema, 현재 schema의 미래 의미 enum은 invalid_evidence. | old_server_or_not_supported를 producer 완료로 세지 않는다. 미래 capability 문자열은 보존/무시하고 요청 필수 capability 누락은 capability_missing. |
| 부가 필드·roundtrip | additionalProperties를 허용한다. `wire_json`이 검증 후 원 JSON을 보존한다. `evidence`는 schema가 소유하는 필드만의 판정 projection이며 저장/중계 직렬화 원천이 아니다. 미래 부가 값은 syntax만 검사하고 숫자/객체로 해석하지 않는다. | `1e400 / 1e-400 / 큰 정수` 원문을 동일하게 보존한다. 알려진 identity/generation/observation 의미 필드만 비교하고 opaque 추가 필드는 비교/권위에서 제외한다. 필요한 미래 기능은 capability 검사가 소유한다. 원문 positive 주장도 판정 결과를 대신하지 않는다. |
| schema 검증 | schema가 유일 필드/enum/nullable/상한 소유자. 세 codec은 이 schema에 실제 쓰인 keyword 집합을 구현하는 제한 validator다. Python Draft202012Validator로 golden의 구조 허용/거부를 독립 대조한다. | 범용 JSON Schema 라이브러리라고 주장하지 않는다. schema keyword를 추가하면 세 reader의 지원 대조가 필요하다. Rust pattern 구현은 현재 두 패턴만 인식하고 그 밖은 거부한다. |
| slot hash | SHA-256, domain `intraday-slot.v1`. 아래 순서의 UTF-8 길이 접두 tuple. null과 빈 string은 서로 다르다. JSON key 순서/escaping에 의존하지 않는다. | NUL·한글·null/빈 문자열 golden. 빈 required generation은 hash primitive와 달리 wire에서 거부한다. 기존 calendar proof ID를 새 slot ID로 재명명하지 않는다. |
| 시각 | 양수 JS safe integer seconds, 관측 시작은 `_ms`. 시장 존을 명시하고 identity 창의 양끝이 같은 trading_date인지 검사한다. 표현 불가능한 epoch는 거부한다. | 임의 역사 연도 cutoff 없음. US 거래일 wrap은 기존 us-session-contract timezone/windows에서 읽는다. UTC/KST/ET/UTC+14 동일. C1/A0 ns→ms bridge의 구현/실측 인수는 이번에 연결하지 않는다. |
| 정확 정수 | schema가 integer로 소유하는 값은 원문 coefficient/exponent의 수학적 정수 여부와 safe 범위를 검사한 뒤에만 정수 모델로 변환한다. `1.0 / 1e0`는 1과 같고 `1.00000000000000001`은 비정수다. | binary64 변환 뒤 Trunc/fract/Number.isSafeInteger로 검사하는 방법을 기각했다. typed context의 정수 비교도 표기 차이를 허용하며 opaque revision 문자열은 변환하지 않는다. Python 독립 schema 검사도 Decimal을 사용한다. |
| JSON 수용 범위 | UTF-8/Unicode scalar string, 정상 surrogate pair 허용. 짝 없는 high/low surrogate는 부가 필드 안에서도 invalid. container 중첩 128까지 허용한다. 중복된 schema 소유 key는 invalid, opaque key 중복은 원문으로만 보존한다. | 세 언어 같은 기술 선택이며 pair/lone-low/lone-high·128/129·duplicate semantic field 반례를 실행한다. TS 함수의 입력은 이미 UTF-8에서 변환된 string이므로 실제 HTTP 연결에서 invalid UTF-8을 대체문자로 바꾸기 전 거부하는 전달 검사는 후속이다. |
| 원자 창 | SinglePrint는 기존 N2의 ts_end=ts를 허용하고 continuous/partial은 ts_end>ts. positive는 별도 trusted atomic_slots의 slot_id/ts/ts_end/kind/settled_at와 정확히 일치해야 한다. | 원자 authority 제거·kind 변조는 unverified. actual candle_expectations 조회는 후속 adapter 소유이며 이번 입력은 synthetic이다. 정산 전 슬롯을 verified로 승격하지 않는다. |
| source proof | trusted context는 wire와 독립적으로 제공한다. identity/generation/가격/창/명시 expires_at_ts/원문 bytes hash/contract bytes hash/창 검증을 대조한다. expiry null은 명시 무기한이며 필드 누락과 다르다. wire와 exact 결합하여 만료를 null/미래로 완화하지 못한다. trade는 같은 row_ts의 실제 입력 OHLCV 유효성과 권위 row를 대조한다. | hash 모양·legacy complete·단일 tick·sparse·0량만으로 positive가 되지 않는다. 같은 원자창의 유한 양수 거래량 행과 no_trade가 상충하면 conflict, complete=false다. 0량 행만으로 충돌/무체결을 발명하지 않는다. synthetic authority를 실제 LS 보장으로 옮겨 쓰면 안 된다. |
| observation | before_capture는 정확히 같은 trusted observation context와 slot end<=effective_start_ms를 요구한다. 일반 chart context 부재는 unverified. | 시작을 걸친 partial_start를 before_capture로 면제하지 않는다. 미래/휴장 슬롯도 별도 calendar_slots 권위 없이 unverified. |
| coverage | wire summary를 positive 증거로 사용하지 않고 검증된 연속 prefix를 계산한다. 미래 tail은 앞 prefix를 삭제하지 않는다. conflict/truncated는 window_complete=false. finality는 원문 보존하며 시간 경과로 final을 만들지 않는다. | prefix는 seconds 실피복에 대해 보수적으로 연속인 경우만 계산한다. 휴장 공백을 메운 다중 세션 전체완료나 C1 observed_input 적격성을 이 codec이 선언하지 않는다. |
| 크기 | 원 evidence UTF-8 2MiB, slots 4096, proofs 1024. 초과 wire는 invalid. unknown producer는 range_not_supported를 입력 사유로 받을 수 있다. | 기존 candle 자르기 없음. 초기 producer는 빈 evidence만 만들며 pagination을 신설하지 않는다. 4096 경계 fixture는 중복 슬롯을 의도적으로 넣어 구조 허용 후 semantic conflict임을 검사하며 실제 시장 4096개 원자창을 발명하지 않는다. |

slot hash 순서: domain; identity의 provider, market, listing_exchange, symbol, venue, price_basis, source_period, label_version, trading_date; slot ts와 ts_end의 10진 정수 문자열; generation.slot_contract; generation.source. 각 null은 `N;`, 문자열은 `S<UTF-8 byte length>:<value>;`로 연결하고 lowercase SHA-256을 낸다. 시간·정산·source freshness를 해시에 몰래 합쳐 slot identity를 변경하지 않는다.

## 입력 신뢰 경계

`context.identity`, `context.generation`, `atomic_slots`, `calendar_slots`, `observation_epoch`, `authorities`, `rows`는 wire의 자기 신고에서 복제하면 안 되는 독립 adapter 입력이다. 특히 authorities는 원문/원천 계약을 실제 검증한 소유자가 만드는 내부 입력이다. 준비 fixture의 authority는 전부 synthetic이며 네트워크·실계좌·시세 소켓을 사용하지 않는다. public DTO가 이 context를 클라이언트에서 받아 증명으로 신뢰하는 경로도 만들지 않았다.

결과의 status/slots/window_complete/verified_prefix_end_ts가 유효 판정이다. `evidence`/`wire_json`은 원문 전달용이므로 원문 `verified_trade` 또는 `coverage.window_complete`를 판정 대신 소비하면 안 된다. positive proof와 finality, C1 observed_input은 서로 다른 의미다.

## 실제 실행

격리 worktree 루트에서:

```bash
python3 apps/open-trading-api/tools/n160a-preparation/run.py /tmp/todo-execution-20260909 frozen
```

runner는 fixture hash·독립 JSON Schema 대조, Rust standalone test/build, Go package race, 세 언어 × 네 TZ, Rust→Go→TS→Rust raw roundtrip을 수행하고 각 argv/cwd/env/exit/원출력을 기록한다. Rust dependency는 기존 core-engine-rust lock의 chrono/chrono-tz/serde/serde_json/sha2 버전으로 고정했고 offline/locked/CARGO_BUILD_JOBS=2로 실행한다. 출력의 golden count는 실제 manifest 순회/assert 수이며 Rust의 test 함수 수(1개)와 구별한다. Go/TS는 golden별 subtest다.

독립 검수 R1~R5 수리는 `intraday_json.rs`, Go `intraday/wire.go`, TS `intraday-json.ts`의 국소 raw projector를 사용한다. Rust harness는 기존 production crate에서도 이미 사용하는 serde_json `raw_value`만 활성화한다. `arbitrary_precision`과 production Cargo.toml/Cargo.lock 변경은 없다. 기존 snapshot/delta/canonical hash의 전역 파싱·직렬화를 바꾸는 해결을 기각했다. 독립 harness에서 모듈을 복사할 때 새 sibling 파일/TS import/Go package 파일과 raw_value feature까지 함께 인수해야 한다.

`review-regressions.json`은 검수자가 보존한 반례 16개를 원 raw bytes/context/producer 그대로 고정한 입력이다. 그 출처는 independent cases manifest SHA `75fc9e58437598a571b34e8ac0fe483a24e365bc0935d859be925a0ad9a62b3a`다. 초기 검수의 실패 원출력을 수정하지 않고 수리 회귀 시험에 연결했다.

두 번째 재검수의 23개 raw/context/review_expect는 `repair2-review-inputs.json`에 원 파일 byte 그대로 보존했다(SHA `28d41b99844c0f8552cc0cc5280146f947c07640c2a3aa856ac3e1ff5b12af8c`). R6 수리는 record 비교 양쪽의 object 여부를 먼저 검사한다. 허용된 observation=null은 before_capture 권위가 없다는 부정 판정이며 가짜 객체를 만들거나 예외를 던지지 않는다. R7 수리는 이미 타입/범위를 검증한 행의 ts/OHLCV 숫자만 값으로 비교한다. 정수/실수 variant가 같다는 이유로 raw numeric 검사를 완화하거나 원문 hash를 재계산하지 않는다. 필드 개수/이름과 그 밖의 row metadata는 그대로 대조하고 revision 문자열은 숫자로 바꾸지 않는다. 정상/부재/null/다른 observation, 행 숫자별 동등 표기/실제 변조와 opaque revision 대조를 추가했다.

동시 작업과 Cargo target lock을 분리할 때 `N160A_CARGO_TARGET=/tmp/todo-execution-20260909/n160a-repair2-cargo-target`로 위 runner를 실행한다. 이는 준비 빌드 경로만 바꾸며 production Cargo feature/lock에는 영향이 없다.

`build-fixtures.py`는 수동 재생성용이다. 시험 runner는 이 파일을 실행하지 않고 이미 고정한 golden을 읽는다. 기대 판정은 제작 스크립트에서 정본 요구별로 명시하며 decoder 출력으로 생성하지 않는다. 합성 원문 provenance와 SHA는 fixture manifest에 있다.

## 후속 production 인수

준비 codec unknown 생성과 source complete 확보는 다르다. Rust main 등록, store/US source adapter, KR U11 실제 SHA, before/after generation 재조회, Go core→public/cache/overlay 전달, frontend HTTP/live 소비와 늦은 identity 거부, 실제 schema 자원 공급/번들링이 남는다. 오류 미발행 원인도 typed unavailable로 노출해야 한다. A1 full-capture/C0를 이 준비의 선행으로 새로 묶지 않는다. cache/overlay 전달·배포 gate는 이번 검증 0건이며 완료라고 쓰지 않는다.
