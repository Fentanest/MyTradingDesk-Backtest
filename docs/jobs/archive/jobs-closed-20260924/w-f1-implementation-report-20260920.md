# W-F1 구현 보고 — N13 F1 raw 거래 소비자 proof 전환 + preview 최소 허용목록

- 실행자: Codx (Sol)
- 기준 커밋: `62a8093e80cdd3cd857e96925f0ecb14ba52a7c5`
- 작업 공간/브랜치: `.worktrees/w-f1` / `w-f1`
- 제출 커밋: `64a13de7e53b2dcfc24e651c7468bb488236316c`
- push/통합/배포: 미실행. 주 작업 공간 HEAD는 기준 커밋 그대로이며 기존 사용자 변경 3건을 건드리지 않았다.

## 구현 결과

1. `backtester/data_loader.rs:43-175,188-242`
   - 요청마다 `ProvenHistoricalLoader`가 고정 authority snapshot을 잡고 `HistoricalCandleCache::load_required`와 `historical_reader::read_required`가 성공한 뒤에만 국내/미국 raw 변환을 허용한다.
   - authority 또는 canonical store 증명이 없거나 변환 결과가 비면 `historical_authority_unavailable` / `historical_data_unavailable`로 run을 실패시킨다.
2. `backtester/series_loader.rs:106-133,197-278`
   - base, benchmark source, self auxiliary series의 raw 직접 읽기를 위 loader 호출로 전환했다. 한 graph build 안에서는 같은 snapshot을 쓴다.
3. `store_routes.rs:945-991,1406-1492`
   - legacy `/api/candles/:code`의 KRX/NXT raw 변환을 proof wrapper 뒤로 옮겼다. proof 부재는 빈 성공이 아니라 typed HTTP 503이다.
4. `ls_overseas_chart.rs:1607-1646,1863-1875,2075-2126`
   - 요청 시작 시 authority를 고정하고 미국 store leg 두 곳을 proof wrapper로 전환했다. 테스트의 raw store helper도 canonical reader로 바꿨다.
5. `watch_bot/evaluation.rs:1246-1266`
   - 지시서 현황 목록에는 없었으나 repo-wide 검사에서 발견한 미국 확대 유니버스 raw 거래 소비자를 기존 `fetch_us_historical_candles_for_session_proven` 호출로 전환했다. 네트워크/대량 요청을 새로 만들지 않고 proof 부재는 `SourceError`로 BUY를 억제한다.
6. `main.rs:993-1000`
   - 비거래 strategy preview의 raw seed는 동작을 바꾸지 않고 소유자/목적 marker를 등록했다.
7. `tests/architecture/n13_f1_raw_consumer_contracts.py`
   - `git ls-files --cached --others --exclude-standard -z`와 `rg --files --hidden -0`의 합집합에서 실행 가능 확장자 전체를 재귀 검사한다.
   - exact file/function 허용목록, proof token, 0건 선택 실패, 신규 호출 실패, raw import/alias 우회 실패를 고정했다. wildcard나 검사 결과로 만드는 자기 생성 허용목록은 없다.

## exact 허용목록

| 파일::함수 | 소유자 | 목적 |
|---|---|---|
| `backtester/data_loader.rs::domestic` | backtester | proven loader 내부 국내 변환 |
| `backtester/data_loader.rs::us` | backtester | proven loader 내부 미국 변환 |
| `ls_overseas_chart.rs::load_us_store_proven` | US desk chart | authority/canonical validation 뒤 차트 변환 |
| `main.rs::execute_strategy` | strategy preview | 비거래 preview 표시용 seed; 유일한 제품 raw 예외 |
| `series_fetch.rs::fetch_us_historical_candles_for_session_proven` | series fetch | 기존 공용 거래 proof wrapper 내부 변환 |
| `store_routes.rs::load_domestic_store_proven` | candle store routes | authority/canonical validation 뒤 국내 차트 변환 |
| `store_routes/today_tests.rs::n13_u11_cost_old130_against_whole_day_cold_and_warm` | N13-U11 regression test | 동결된 old130 성능 비교 fixture |

선택 결과는 7개 함수, raw 호출 8개다. 제품 예외는 preview 1개뿐이고 나머지는 proof wrapper 내부 owner 또는 동결 테스트 fixture다.

## 출력 계약과 소비자 영향

- 성공 payload의 필드/DTO/전략 의미는 바꾸지 않았다.
- backtester는 authority/canonical proof가 없을 때 과거 raw/Parquet 입력으로 계속하지 않고 typed unavailable 오류로 job을 실패시킨다.
- 국내 legacy `/api/candles`는 authority 부재 시 `503 {code:"historical_authority_unavailable", candles:[]}`, canonical/변환 부재 시 `503 {code:"historical_data_unavailable", ...}`를 낸다. unified의 한 축도 증명되지 않으면 조용히 다른 축만 합성하지 않고 503이다.
- Go의 기존 소비자는 스키마 변경 없이 기존 non-2xx 경로를 탄다. `market_daily.go`는 nil, `market_minute_candles.go`와 `market_daily_live.go`는 `코어엔진 HTTP 503`, `market_minute_today.go`는 외부 502로 승격한다. Go 수정은 필요하지 않았다.
- 해외차트는 usable stale cache가 있으면 기존 stale 응답과 typed reason을 유지하고, 없으면 기존 502의 `error`에 `historical_authority_unavailable` 또는 `historical_data_unavailable`을 싣는다. `market_overseas_chart.go`는 이 error 본문을 이미 보존한다.
- TS는 core-engine raw DTO를 직접 소비하지 않고 gateway의 기존 empty/error 상태를 사용한다. 성공 DTO 변화가 없어 TS 수정은 하지 않았다.
- watch-bot 확대 유니버스는 proof 부재 시 `FetchOutcome::SourceError`가 되어 기존 stale-candle BUY 억제 경로를 탄다. preview 성공/실패 계약은 변하지 않았다.

## 검증

모든 Rust 명령은 `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4`로 실행했다.

| 판정 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| PASS | `cargo test --locked n13_f1_ -- --test-threads=1` | 1 | 0 | `/tmp/w-f1-rust-n13-f1.log` |
| PASS | `cargo test --locked n13_ -- --test-threads=1` | 16 | 0 | `/tmp/w-f1-rust-n13.log` |
| PASS | `cargo test --locked n13_f -- --test-threads=1` | 3 | 0 | `/tmp/w-f1-rust-n13-f.log` |
| PASS | `cargo test --locked backtester:: -- --test-threads=1` | 35 | 0 | `/tmp/w-f1-rust-backtester.log` |
| PASS | `cargo test --locked ls_overseas_chart::tests:: -- --test-threads=1` | 53 | 0 | `/tmp/w-f1-rust-ls-overseas-chart.log` |
| PASS | `cargo test --locked store_routes::tests:: -- --test-threads=1` | 31 | 0 | `/tmp/w-f1-rust-store-routes.log` |
| PASS | `/home/better0101/projects/mytradingdesk/.venv-tests/bin/python -m pytest tests/architecture/n13_f1_raw_consumer_contracts.py -q` | 3 tests / 7 functions / 8 calls | 0 | `/tmp/w-f1-architecture-focused.log` |
| PASS | `git diff --check` | N/A | 0 | `/tmp/w-f1-diff-check.log` |
| PASS | `git diff --cached --check` | N/A | 0 | `/tmp/w-f1-cached-diff-check.log` |
| 기존 실패 | `cargo test --locked watch_bot::evaluation::tests:: -- --test-threads=1` | 6 (5 pass, 1 fail) | 101 | `/tmp/w-f1-rust-watch-evaluation.log` |
| 환경 경계 | `/home/better0101/projects/mytradingdesk/.venv-tests/bin/python -m pytest tests/test_architecture_invariants.py -q` | 184 (183 pass, 1 fail) | 1 | `/tmp/w-f1-architecture-regression.log` |

수정 중 보존 로그:

- 최초 `n13_f1_` compile 시 `String`에서 `anyhow::Error` 변환 2건을 잡아 수정했다: 0 tests, exit 101, `/tmp/w-f1-rust-n13-f1-initial.log`.
- backtester fixture 수정 직후 집중 재검사: 1 pass, exit 0, `/tmp/w-f1-rust-backtester-fix.log`.

## 미확인·이월

1. `watch_bot::evaluation::tests::n7f_held_correlation_reads_selected_session_cache`는 본 변경과 무관한 기존 hard-coded cache key 때문에 실패한다. 테스트는 `J::005930::1m`을 넣지만 현재 정본 생성기는 `kr::krx::J::005930::1m`을 읽는다. 해당 함수/테스트는 기준 커밋과 동일하고 이번 diff는 1250행의 raw 소비 전환뿐이므로 범위 밖 기존 결함으로 남겼다.
2. architecture 전체 묶음의 유일한 실패는 `compose_contracts.py::test_image_overrides_are_cli_only_and_preserve_14_service_13_image_contract`가 worktree의 `.env`를 요구한 것이다. 지시서가 `.env` 읽기/수정을 금지하므로 복사·조회하지 않았다. 나머지 183건과 신설 3건은 통과했다.
3. 실제 운영 데이터의 authority/store 세대와 HTTP UI 흐름은 병렬 worktree 범위에서 기동하지 않았다. push·통합·배포도 수행하지 않았다.

## W-F1-b — 검수 차단 2건 수리

- 실행자: Codx (Sol)
- 기준/선행 커밋: `64a13de7e53b2dcfc24e651c7468bb488236316c`
- 제출 커밋: `cc99215c67ad4e397de96a94301c5049f30f4b0c`
- 작업 공간/브랜치: `.worktrees/w-f1` / `w-f1`
- push/main 통합/배포: 미실행

### 선택한 방식과 변경 범위

1. preview raw 봉은 provenance 필드 추가 대신 **전용 캐시 키 분리**를 선택했다.
   - `main.rs:902-920`에 `preview-raw::<session-qualified-key>` 생성·저장 helper를 추가했다.
   - `main.rs:1010-1042`에서 proof-bearing 거래 키를 먼저 읽고, 표시 전용 raw는 preview 전용 키에서만 읽고 쓴다. proof-bearing fallback 성공은 기존 거래 키에 저장하므로 출력 계약과 preview 표시 동작은 유지한다.
   - `main.rs:1406-1433` 회귀 테스트는 preview 전용 키에서 raw 표시 봉을 읽을 수 있고, 같은 입력이 거래 키를 채우지 않으며, 직후 워치봇 상관 조회가 typed unavailable인 것을 함께 고정한다.
   - W-D와 겹칠 수 있는 `main.rs` 제품 변경은 위 helper 19행과 `execute_strategy` 캐시 선택/저장 구간 16행으로 제한했다. 나머지 `main.rs` 동작은 변경하지 않았다. W-D는 통합 전에 이 커밋 위로 rebase 또는 해당 두 구간의 충돌 대조가 필요하다.
2. `watch_bot/evaluation.rs:43-80,2239-2250`은 proof-bearing 세션 키가 없거나 비면 `HeldCorrelationCandlesUnavailable::ProofBearingSeriesMissing`을 반환하고 BUY 상관검사를 기존 문구로 차단한다. `watch_bot.rs`에는 이 crate 내부 경계만 재노출했다.
   - 기존 evaluation 테스트의 옛 하드코딩 키는 `session_candle_cache_key` 정본 생성기로 교체했다. W-F1 때 이월됐던 1건 실패가 해소되어 evaluation 6건이 모두 통과했다.
3. `tests/architecture/n13_f1_raw_consumer_contracts.py`는 정규식 호출 형태 대신 주석·문자열을 제외한 식별자/경로 토큰과 `use` 트리를 검사한다.
   - raw reader의 직접 호출뿐 아니라 함수 값 참조, `use ... as`, 중첩 모듈 alias, 중첩 함수 import, 경로 alias를 거부한다.
   - Astra 반례 3종(`use crate::{candle_store as raw}`, 중첩 함수 import, 함수 포인터)을 각각 치환 소스에 넣어 검사기 실패를 확인한다.
   - repo-wide 입력은 `git ls-files`와 `rg --files --hidden` 합집합이며 C/C++·C#·Delphi(`.dpr/.pas`)·Go·Rust·Python·JS/TS 등 실행 소스 확장자와 Dockerfile/Makefile을 포함한다. `.dfm`은 Delphi form resource, `.dproj`는 Delphi project metadata로서 비실행 제외하며 둘 다 owner를 `legacy KIS sample`로 명시했다. exact 허용목록은 계속 7함수·8참조이고 wildcard/자기 생성 허용은 없다.

### 검증

모든 Rust 명령은 `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4`로 실행했다. 아래 원로그 첫 줄의 대상 SHA는 모두 `cc99215c67ad4e397de96a94301c5049f30f4b0c`이다.

| 판정 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| PASS | `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4 cargo test --locked n13_f1_ -- --test-threads=1` | 2 | 0 | `/tmp/w-f1-b-rust-n13-f1.log` |
| PASS | `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4 cargo test --locked n13_ -- --test-threads=1` | 17 | 0 | `/tmp/w-f1-b-rust-n13.log` |
| PASS | `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4 cargo test --locked n13_f -- --test-threads=1` | 4 | 0 | `/tmp/w-f1-b-rust-n13-f.log` |
| PASS | `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4 cargo test --locked backtester:: -- --test-threads=1` | 35 | 0 | `/tmp/w-f1-b-rust-backtester.log` |
| PASS | `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4 cargo test --locked ls_overseas_chart::tests:: -- --test-threads=1` | 53 | 0 | `/tmp/w-f1-b-rust-ls-overseas-chart.log` |
| PASS | `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4 cargo test --locked store_routes::tests:: -- --test-threads=1` | 31 | 0 | `/tmp/w-f1-b-rust-store-routes.log` |
| PASS | `CARGO_TARGET_DIR=/tmp/mtd-w-f1-target CARGO_BUILD_JOBS=4 cargo test --locked watch_bot::evaluation::tests:: -- --test-threads=1` | 6 | 0 | `/tmp/w-f1-b-rust-watch-evaluation.log` |
| PASS | `/home/better0101/projects/mytradingdesk/.venv-tests/bin/python -m pytest tests/architecture/n13_f1_raw_consumer_contracts.py -q -s` | 6 tests / 7함수 / 8참조 | 0 | `/tmp/w-f1-b-architecture-focused.log` |
| PASS | `git diff --check && git diff --check HEAD^ HEAD` | working diff 0건 / 제출 커밋 4파일 | 0 | `/tmp/w-f1-b-diff-check.log` |

### 미확인·이월

1. 실제 HTTP preview 요청을 띄운 브라우저/서버 E2E와 운영 데이터 authority/store 세대는 실행하지 않았다. 합성 Rust 회귀에서 표시 유지·거래 캐시 격리·워치봇 typed 거부를 확인했다.
2. 전체 architecture 묶음은 이번 W-F1-b 지시의 선정 범위가 아니며 `.env` 읽기 금지를 유지했다. 변경한 검사기와 세 Astra 반례 6건은 전부 실행했다.
3. push, main 통합, 배포는 금지 범위라 실행하지 않았다. W-D의 `main.rs` 통합 충돌 여부는 W-D 현행 diff를 읽거나 수정하지 않았으므로 통합 담당 확인이 필요하다.

## W-F1-c — 검사기 잔여 우회(glob import) 수리

- 실행자: Codx (Sol)
- 기준/선행 커밋: `cc99215c67ad4e397de96a94301c5049f30f4b0c`
- 제출 커밋: `a337ad2f6132715894bd94ae076b6c3234b64085`
- 작업 공간/브랜치: `.worktrees/w-f1` / `w-f1`
- push/main 통합/배포: 미실행

### 변경 결과

1. `tests/architecture/n13_f1_raw_consumer_contracts.py`의 Rust `use` 트리 판정에 raw 모듈 glob import를 추가했다.
   - `use crate::candle_store::*;`와 `use crate::{candle_store::*};` 같은 raw 모듈 glob을 금지한다.
   - raw glob이 있는 파일에서는 무접두사 `read_for_timeframe(...)` / `read_for_timeframe_tail(...)` 호출도 raw 참조로 계수한다.
   - writer-only 모듈 alias는 기존 검사 범위를 유지해 이번 reader/glob 계약을 쓰기 경계까지 확대하지 않았다.
2. Astra 반례를 검사기 자체 테스트에 고정했다.
   - 단독 반례에서 glob 금지와 무접두사 reader 참조 1건을 함께 확인한다.
   - 현행 `main.rs` 허용 호출을 glob import + 무접두사 호출로 치환한 소스가 `raw module glob import`로 실패하는지 확인한다.
3. 추적 중인 `.xlsm` 2개를 경로별 최소 제외 목록에 등록했다.
   - `apps/open-trading-api/legacy/rest/vba_sample.xlsm`: KIS REST API VBA 예제, 소유자 `legacy KIS REST sample`.
   - `apps/open-trading-api/legacy/rest/한국투자증권 오픈API엑셀_샘플(국내주식시세주문).xlsm`: KIS 국내주식 시세·주문 Excel VBA 예제, 소유자 `legacy KIS REST sample`.
   - `git ls-files -- '*.xlsm'` 결과와 두 경로가 정확히 일치하고 목적·소유자가 비어 있지 않은지 자체 테스트로 고정했다. 확장자 wildcard 제외는 추가하지 않았다.
4. 제출 커밋은 위 architecture 검사기 1파일만 바꾼다. 제품 코드 변경은 0건이다.

### 검증

아래 원로그 첫 줄의 대상 SHA는 모두 `a337ad2f6132715894bd94ae076b6c3234b64085`이다.

| 판정 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| PASS | `PYTHONDONTWRITEBYTECODE=1 /home/better0101/projects/mytradingdesk/.venv-tests/bin/python -m pytest -p no:cacheprovider --capture=sys tests/architecture/n13_f1_raw_consumer_contracts.py -q` | 8 passed | 0 | `/tmp/w-f1-c-architecture-focused.log` |
| PASS | `PYTHONDONTWRITEBYTECODE=1 /home/better0101/projects/mytradingdesk/.venv-tests/bin/python -m pytest -p no:cacheprovider --capture=sys tests/architecture/n13_f1_raw_consumer_contracts.py -q -k 'not glob_import_counterexample and not non_executable_xlsm_exclusions'` | 6 passed, 2 deselected | 0 | `/tmp/w-f1-c-architecture-existing-focused.log` |
| PASS | `git diff --stat HEAD^ HEAD`; `git diff --stat`; `git diff --check HEAD^ HEAD` | 제출 diff 1 test file / 제품 0파일; working diff 0파일 | 0 | `/tmp/w-f1-c-diff-stat.log` |

Rust와 제품 회귀는 검사기·명시 제외 목록만 바꾼 이번 범위에 적용 대상이 아니다. `.env`는 읽거나 수정하지 않았다. 개발 중 첫 검사에서 reader 이름이 없는 writer-only raw 모듈 alias까지 과잉 금지하는 판정을 확인했고, alias의 기존 reader 조건은 보존하되 glob 금지만 독립 판정하도록 좁힌 뒤 최종 8건을 다시 통과시켰다.

## W-F1-d — 파일 간 재수출 별칭 우회 수리

- 실행자: Codx (Sol)
- 기준/선행 커밋: `a337ad2f6132715894bd94ae076b6c3234b64085`
- 제출 커밋: `57d43d281775aa90ae595df49b00febc2e8ae767`
- 작업 공간/브랜치: `.worktrees/w-f1` / `w-f1`
- push/main 통합/배포: 미실행

### 변경 결과

1. `tests/architecture/n13_f1_raw_consumer_contracts.py`가 전체 Rust 소스의 `use` 트리를 먼저 펼치고 raw 모듈의 로컬 별칭과 파일 주소 가능 별칭 경로를 고정점으로 수집한다.
   - `use … as`, `pub use`, `pub(crate) use`, 중첩 `self as`를 같은 경로 모델로 해석한다.
   - `src/foo.rs`, `src/foo/mod.rs`와 합성 반례 경로를 `crate::…` 모듈 경로로 환산하며 연결된 재수출 별칭도 반복 수집한다.
2. raw 모듈명이 없는 파일을 건너뛰던 조기 반환을 제거했다. 모든 Rust 파일에서 직접 완전 경로와 수집된 로컬/파일 간 별칭 경로를 통한 `read_for_timeframe`·`read_for_timeframe_tail` 참조를 raw 소비로 계수한다.
   - 파일 간 재수출 경로를 실제 reader 참조에 사용하면 `raw exported path alias`로 거부한다.
   - 사용되지 않는 writer-only 별칭을 새로 금지하지 않아 W-F1-c에서 확정한 범위를 유지한다.
3. Astra 두 파일 반례를 자체 테스트로 고정했다.
   - `unexpected/raw_exports.rs`의 `pub(crate) use crate::candle_store::{self as cs};`가 `crate::unexpected::raw_exports::cs`로 수집되는지 확인한다.
   - 다른 파일의 `crate::unexpected::raw_exports::cs::read_for_timeframe(...)`가 raw 참조 1건이자 금지 별칭 사용으로 판정되는지 확인한다.
   - 현행 허용 함수의 직접 raw 호출을 같은 재수출 경로 호출로 치환한 사본도 실패하는지 확인한다.
4. 제출 커밋은 architecture 검사기 1파일만 바꾼다. `git diff --stat HEAD^ HEAD`와 clean working diff 기준 제품 코드 변경은 0건이다. `.env`는 읽거나 수정하지 않았다.

### 검증

아래 원로그 첫 줄의 대상 SHA는 모두 `57d43d281775aa90ae595df49b00febc2e8ae767`이다.

| 판정 | 명령 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| PASS | `PYTHONDONTWRITEBYTECODE=1 /home/better0101/projects/mytradingdesk/.venv-tests/bin/python -m pytest -p no:cacheprovider --capture=sys tests/architecture/n13_f1_raw_consumer_contracts.py -q` | 9 passed | 0 | `/tmp/w-f1-d-architecture-focused.log` |
| PASS | `PYTHONDONTWRITEBYTECODE=1 /home/better0101/projects/mytradingdesk/.venv-tests/bin/python -m pytest -p no:cacheprovider --capture=sys tests/architecture/n13_f1_raw_consumer_contracts.py -q -k 'not glob_import_counterexample and not non_executable_xlsm_exclusions'` | 7 passed, 2 deselected | 0 | `/tmp/w-f1-d-architecture-existing-focused.log` |
| PASS | `git diff --stat HEAD^ HEAD`; `git diff --stat`; `git diff --check HEAD^ HEAD`; `git diff --quiet` | 제출 diff 1 test file / 제품 0파일 / working diff 0파일 | 0 | `/tmp/w-f1-d-diff-stat.log` |

Rust·제품 회귀는 검사기 자체만 바꾼 이번 범위에 적용 대상이 아니다. push, main 통합, 배포는 금지 범위라 실행하지 않았다.
