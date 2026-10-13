# W-N10P 구현 보고 — 2026-09-21

## 대상과 결론

- 작업 공간: `/home/better0101/projects/mytradingdesk/.worktrees/w-n10p`, 브랜치 `w-n10p`, 기준 `6d374245283d1080e00c04155e8d660989515eb3`.
- 최종 대상 SHA: `8338f478983c45e5a26b16dd6c971d23faaefe22`.
- 범위: ② provider-native 60m resolver/revision/회귀, ③ 실제 QuantConnect LEAN Slice/OnData fixture와 재현기, ① synthetic 측정 하네스만 구현했다. production 연결, 수치·retention 정책 동결, N10 본 구현은 하지 않았다.
- 기존 후보 소유 파일과 production 모듈은 수정하지 않았다. LEAN 래퍼를 보존했고 운영 컨테이너·Redis 6379·실주문·`.env`를 사용하지 않았다.

## 구현 산출물

1. `apps/open-trading-api/tools/n10p_native60_resolver/`
   - `Grid(1/3/5/15/30m)` / `ProviderNative(60m)` / `OfficialPeriod(D/W/M/Y)` 명시 dispatch.
   - native key의 provider/TR/axis/symbol/interval/trading date/가격·label 규약/calendar proof/mapping revision을 모두 검사한다.
   - LS `t8452`/KRX/005930/20260904 실물만 지원한다. 기대 label 7개를 먼저 만들고 actual row를 대조하므로 이전 행으로 결손 경계를 늘리지 않는다. missing/duplicate/unmatched와 미검증 축은 typed 오류다.
   - 마지막 bucket은 시작 `15:00 KST`(epoch ms `1788501600000`), 연속 coverage `[15:00,15:20)`, 경매 point `15:30`, settled_at `15:30`이다. finality는 `as_of >= settled_at`과 별도 synthetic calendar proof가 함께 있어야 closed다.
2. `apps/open-trading-api/contracts/n10p_native60_mapping_revision_v1.json`
   - revision `n10p-ls-t8452-krx-native60-r1`. synthetic fixed-date gate proof이며 production 달력 인수 증거라고 주장하지 않는다.
3. `apps/open-trading-api/backtester/fixtures/n10p_lean_ondata/`, `scripts/n10p_reproduce_lean_ondata.sh`
   - 이미지 `quantconnect/lean@sha256:fdfa19f8d2f4f2b0d0b5ba790533a0f2d54b482d942e12a228c10e8bbd94337e`를 pin하고 pull을 금지한다.
   - Compose project `w-n10p-lean`, network none, 출력 `/tmp/mtd-w-n10p-lean`. `--env-file /dev/null`로 암묵 `.env` 탐색을 막는다.
   - 현 generator와 같은 UTC always-open exchange 설정에서 실제 Slice를 실행했다. primary는 원 label 시각, auxiliary는 `+5m` 시각에 처음 보였으며 둘 다 `Time == EndTime`; algorithm timezone은 LEAN 기본 `America/New_York`이다. 이 fixture는 현 불일치를 실측한 착수 게이트다. 두 convention의 production 정렬은 후속 N10 구현에 남아 있다.
4. `scripts/n10p_measurement_harness.py`, Rust `examples/n10p_measurement.rs`
   - synthetic JSON 크기, append/checkpoint fsync, 새 Python 프로세스의 readback/replay, retry interval과 deadline 전/동시/후 도착, count/byte retention 후보를 측정한다.
   - pending·미완 intent·unknown proof 보호, terminal eviction, tombstone 재배송 dedupe, 보호 레코드가 byte cap을 넘을 때 admission 보류라는 toy policy를 실행한다. 입력 수치는 사용자 옵션이며 production 정책이 아니다.
   - Rust synthetic serde로 attempt/event/job/workspace와 append/terminal/GC/compaction bytes를 출력한다. production schema 채택이나 지원 상한 동결은 아니다.

## 검사

| 검사·범위 | 처리 상태 | 결과 | 선택 수 | 원로그 |
|---|---|---:|---:|---|
| `TZ=UTC CARGO_HOME=/tmp/mtd-w-n10p-cargo CARGO_TARGET_DIR=/tmp/mtd-w-n10p-target cargo test --manifest-path apps/open-trading-api/tools/n10p_native60_resolver/Cargo.toml --locked -- n10p_` | 재사용(`b643d3d1`; resolver/fixture 불변) | 통과, exit 0 | 6 | `/tmp/w-n10p-rust-utc-final3.log` |
| 위 명령 `TZ=Asia/Seoul` | 재사용(동일 근거) | 통과, exit 0 | 6 | `/tmp/w-n10p-rust-kst-final3.log` |
| 위 명령 `TZ=America/New_York` | 재사용(동일 근거) | 통과, exit 0 | 6 | `/tmp/w-n10p-rust-et-final3.log` |
| 위 명령 `TZ=Pacific/Kiritimati` | 재사용(동일 근거) | 통과, exit 0 | 6 | `/tmp/w-n10p-rust-utc14-final3.log` |
| `N10P_OUTPUT_DIR=/tmp/mtd-w-n10p-lean scripts/n10p_reproduce_lean_ondata.sh` | 재사용(`b643d3d1`; 재현기/fixture 불변) | 통과, exit 0 | 4 observations | `/tmp/w-n10p-lean-final3.log` |
| 재현기 내부 `docker compose --env-file /dev/null -p w-n10p-lean ... run --rm --no-deps n10p-lean-fixture` | 재사용(동일 근거) | 통과, exit 0 | 4 observations | `/tmp/w-n10p-lean-engine-final3.log` |
| `bash /tmp/w-n10p-verify-measurement.sh` (파일 안에 quick 옵션·보호 count capacity/checkpoint digest·invalid option·Rust example 전체 명령 보존) | 새 실행 | 통과, exit 0 | 6 scenarios | `/tmp/w-n10p-measurement-final4.log` |
| `bash /tmp/w-n10p-verify-static.sh` (파일 안에 fmt/shell/Python/diff/clean 전체 명령 보존) | 새 실행 | 통과, exit 0 | 5 checks/12 files | `/tmp/w-n10p-static-final4.log` |
| 독립 mapping/소유 범위 검토 | 재사용(`154e600a`; 이후 measurement script만 변경) | 통과, exit 0 | 4 checks | `/tmp/w-n10p-independent-review.log` |
| `validate-all.sh --full` / 통합 전체 TZ | 이월 | 미확인 | 해당 없음 | 없음 — 이 브랜치는 production에 연결되지 않은 준비 전용이며 기준 `6d374245` 통합 full 결과도 확인되지 않았다. 통합 담당이 최종 후보에서 회수한다. |

4개 TZ는 `b643d3d1`에서 동일하게 각 6건 통과했으며, 최종 `8338f478`과 관련 resolver·fixture 소스가 같아 재사용했다. 최종 focused 성공 검사는 모두 선택 수가 0보다 크다. 중간에 정적 검사의 EOF whitespace 실패(`/tmp/w-n10p-static.log`, exit 2)와 Rust example 최초 컴파일 실패(`/tmp/w-n10p-rust-utc-final.log`, requested 6/executed 0/exit 101)가 있었고 수정 뒤 성공 로그를 확보했다. 최종 하네스·정적 검사는 `8338f478`에서 실행했다.

## digest와 실제 관측

- 공급자 60m 원본: `7797d6f464b808280f08e2186d9b1caed75b13eefba78746846e91d25cb59055`
- mapping revision JSON: `cf27ccc760e72b55b8d1b3e9f1e473d49cff4648c2287fd3187ab9bc08ec3ae1`
- primary CSV: `508ece6abe091e6b1fcb1993aec0652cb96a376401d77d859524b003795dc63f`
- auxiliary CSV: `5b7e550f93d518f58cd78efac674350cb6aa9f0cbb35bdb97c827ad4bf952b7f`
- LEAN algorithm fixture: `fce7d281f97435c45bb96a4300f2ee6d58a77eb767c354b9e908d828efb6c5db`
- LEAN observations CSV: `49dbdac43d9e039f68533a113d21b3cc07b8a05ba391f4a236fc8431e3742874`
- 출력 파일: `/tmp/mtd-w-n10p-lean/n10p_observations.csv`, `/tmp/mtd-w-n10p-lean/n10p_digests.txt`.

관측은 primary `09:00→09:00`, `09:05→09:05`; auxiliary `09:00→09:05`, `09:05→09:10`이다. 각 행의 Time/EndTime/최초 Slice 시각과 고유 OHLCV·volume을 재현기가 검사한다.

## 커밋과 보류

- `1da8c43a3f9fce75252af2dca82aa0f36d048bc0` — N10 착수 게이트 리졸버와 LEAN 픽스처 준비
- `8338f478983c45e5a26b16dd6c971d23faaefe22` — N10 합성 계측 하네스 보강

보류·미확인:

- production 상위 dispatch 및 기존 `candle_expectations`/`series_fetch` 연결은 소유 범위 밖이다.
- synthetic calendar proof를 production calendar proof로 승격하지 않았다. 다른 날짜·단축장·NXT·UN·미장은 `native_mapping_unverified`다.
- LEAN primary/auxiliary 시각 규약 정렬과 generator 변경은 production N10 범위로 보류했다.
- ①은 하네스만 준비했다. 이번 증거는 quick 2점과 고정 Rust 1점이며 32 entrypoint/200 symbol 전체 matrix, production schema binding, 실제 workspace 복구 및 수치·상한·retention·재배송 책임 동결은 미실행이다.
- N16-C1·N2·N14-E·N9 인수 manifest와 통합 full 검증은 통합 담당의 후속이다.
- push, main 통합, 배포는 하지 않았다. 이 보고서는 `docs/jobs/**` 정책에 따라 커밋하지 않았다.

공통 기록 제안: W-N10P 준비 산출물 SHA와 native60 제한 범위, 실제 LEAN에서 확인한 primary-start/auxiliary-end 불일치, production 정렬 및 측정·수치 동결 잔여를 통합 담당이 CHANGELOG/review-notes/backlog에 실제 상태대로 취합한다.

## W-N10P-b — LEAN 시간대 직접 관측과 pull 금지 보강

- 대상: 브랜치 `w-n10p`, 기준 `8338f478983c45e5a26b16dd6c971d23faaefe22`, 최종 커밋 `d7bc4f220212f2e8c1ba6226616768f97e2bbc27`.
- fixture 알고리즘이 실제 `OnData` 관측마다 엔진 `self.TimeZone.Id`를 출력하고, 재현기가 4행 모두 `America/New_York`인지 기대값과 대조한다. 기존 primary `09:00→09:00`, auxiliary `09:00→09:05`, 모든 행의 `Time == EndTime`, OHLCV 기대는 그대로 유지했다.
- 초기 LEAN 데이터 복사용 `docker run`에도 `--pull=never`를 추가해 Compose 경로와 같은 pull 금지 계약을 적용했다.
- 새 관측 CSV SHA-256은 `405a95b9d96d3ac5b12b2a5de9d65f7c9288a4a8b68cf09949a47df8c9a46385`이다. 이전 SHA-256 `49dbdac43d9e039f68533a113d21b3cc07b8a05ba391f4a236fc8431e3742874`와 다른 이유는 기존 10개 관측 필드 뒤에 `algorithm_timezone_id` 열과 각 행의 실제 엔진 값 `America/New_York`를 추가했기 때문이다. 기존 digest 대상 파일과 `sha256sum` 계산 방식은 바꾸지 않았다.

| 검사·범위 | 처리 상태 | 결과 | 선택 수 | 대상·근거·원로그 |
|---|---|---:|---:|---|
| `N10P_OUTPUT_DIR=/tmp/mtd-w-n10p-lean-b scripts/n10p_reproduce_lean_ondata.sh` | 새 실행 | 통과, exit 0 | 4 observations | 최종 커밋과 동일한 두 변경 파일; `/tmp/w-n10p-b-lean.log` |
| W-N10P-b 정적 검사(`bash -n`, Python compile, diff check, 두 계약 문자열, 4행/시간대/Time-EndTime fixture 판정) | 새 실행 | 통과, exit 0 | 7 checks | `d7bc4f22`; `/tmp/w-n10p-b-static.log` |
| `git diff --exit-code 8338f478... -- apps/open-trading-api/tools/n10p_native60_resolver` | 새 실행(재사용 근거 확인) | 통과, exit 0 | 1 path | resolver 변경 없음; `/tmp/w-n10p-b-rust-reuse.log` |
| Rust resolver 4TZ 각 6건 | 재사용 | 통과, exit 0 | 4×6 | 소스 SHA `b643d3d1eadd09eda14326a0a7f838bfd4c80324`, 현 resolver와 diff 없음; `/tmp/w-n10p-rust-{utc,kst,et,utc14}-final3.log` |
| `validate-all.sh --full` / 통합 전체 TZ | 이월 | 미확인 | 해당 없음 | 소규모 준비 브랜치의 최종 통합 담당이 통합 후보에서 회수 |

실제 LEAN 출력은 `/tmp/mtd-w-n10p-lean-b`에 있으며 이미지 digest는 기존 pin을 유지했다. 운영 컨테이너·운영 Redis·`.env`·네트워크를 사용하지 않았고 push·main 통합·배포는 하지 않았다. production 시간 규약 정렬, 전체 통합 검사와 기존 W-N10P 보류 항목은 이번 추가 범위에서도 미확인이다.

Astra 독립 검수: 최종 diff는 지정 두 파일에 한정되며 엔진 출력·실행 fixture SHA와 제출 소스가 일치한다. 저장된 실제 stdout으로 최종 parser를 실행해 정상 입력 exit 0, 시간대 오염·0행 입력 각각 기대 exit 1을 확인했다. 새 CSV의 마지막 열만 제거해 기존 10열을 같은 CSV 방식으로 직렬화하면 이전 observations SHA-256이 정확히 재현된다. 5개 확인 통과, 검수 자체 exit 0; 원로그 `/tmp/w-n10p-b-independent-review.log`. 이는 기술 검수 결과이며 Claude의 최종 판정을 대신하지 않는다.
