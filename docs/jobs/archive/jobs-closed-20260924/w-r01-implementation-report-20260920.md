# W-R01 구현 보고 — 통합 회귀 해소 · 2026-09-20

## 대상과 기준

- 기준 소스: `main` `a386bf7dde9ab18b99891486be52b40ab788e4dd`
- 작업 시작 상태: 추적·비추적 변경 0건. Git 상태 조회 때 운영 데이터 디렉터리의 권한 경고가 있었으나 해당 디렉터리는 읽거나 수정하지 않았다.
- 구현 범위: `w-r01-execution-20260920.md`의 8개 변경만 수행했다. 제품 캐시 키·만료 의미, `DurableReplace` 제품 경로, `docker-compose.yml`, LS 명세 현행본, 디자인 토큰 값은 바꾸지 않았다.

## 변경 내역

1. **T-R01-1/2 — N17 캐시 키 테스트 정합화**
   - `market_overseas_chart_absolute_test.go`의 직접 키 조립 두 곳에 제품과 같은 `view=""`, `includeToday="true"` 인자를 추가했다.
   - `now >= deadline` 만료와 경계 시각 반례는 그대로 유지했다.
2. **T-R01-3 — 실제 stale 응답 golden과 양 소비자 assert**
   - 등록된 Go 핸들러가 출력한 exact bytes로 `n17-expired-overseas.json`을 갱신했다.
   - `persistence_coverage`의 unavailable 값과 null 필드, `provider_finality="unknown"`, `provider_captured_at=null`을 Go와 TypeScript 양쪽에서 검증한다.
3. **T-R01-4 — LS 명세 계보 갱신**
   - N4 ETF fixture와 LS observation fixture의 LS 원본 SHA-256을 현행 `85c55d8586263636ce346172afa58757912be47b0c33b77c35f01e14d41d11b1`로 갱신했다.
   - `$[11].trs[0].resExample`가 `t1901`이고 구 SHA 원본과 JSON 동일함을 재검증해 fixture `source_note`와 브리핑에 남겼다.
   - `sor-routing-delta-briefing-20260904-ko.md`의 9월 4일 옛 해시는 보존하고 9월 19일 변경 문장만 추가했다.
4. **T-R01-5 — Compose exact mount 기대 집합**
   - api-gateway의 `last-known-quotes:ro`, ls-market-feed의 `last-known-quotes:rw`와 `ls-feed-authority:rw` 세 mount만 실제 compose와 같은 경로·권한으로 추가했다. compose 파일은 바꾸지 않았다.
5. **T-R01-6 — preview 선행 계약의 현행 조회 경로 반영**
   - 제거된 `fetch_feed_minute_candles` 기대를 삭제하고 `load_symbol_name_map`, `candle_store::read_for_timeframe`, `fetch_candles_for_session`이 guard 뒤에 있다는 검사는 유지했다.
6. **T-R01-7 — 디자인 토큰 fallback 제거**
   - `DeskFeaturePanels.tsx`의 두 `var(--ds-warning, #d97706)`을 `var(--ds-warning)`으로 바꿨다. 토큰 값이나 디자인 구조는 바꾸지 않았다.
7. **T-N1-a — 원장 cap/last-good 계약 갱신**
   - 정적 계약을 `DurableReplace::new(&series_ledger_path(root))` → entry cap 검사 → `publication.commit()` 순서로 갱신했다.
   - 고정 W 봉 fixture로 entry cap과 byte cap을 각각 초과시켜 `Err`, 기존 원장 bytes 불변, `.series-date-ledger.json.*.tmp` 잔존 0개를 확인하는 Rust 단위 테스트 2건을 추가했다.
8. **T-N1-b — M2 repo-wide 최소 허용목록**
   - `scripts/test-m2-ledger-gates.py`를 `owner M2: isolated gate harness copy/export destination; no product ledger access`로 명시하고 exact owner 수를 15로 갱신했다. wildcard는 추가하지 않았다.

## 검증 결과

최종 후보 대상은 위 11개 추적 파일과 이 보고서다. 원시 로그는 `/tmp/w-r01-*.log`에 있으며 자격증명·계좌 식별값은 기록하지 않았다.

| 검사·명령·cwd | 대상 소스·선택 수 | exit | 결과·로그 |
|---|---:|---:|---|
| `go test -p 1 ./handlers -run '^Test(N4ETFOfficialRawExamplesAndSourceHashes\|N17Cache(FirstHitAndEqualityKeepOneDeadline\|DelayedFailureRechecksStaleAndRetainsFacts\|StaleDeadlineEqualityIsNotServed))$' -count=1 -v` (`api-gateway-go`, 수정 전) | 상위 4건 | 1 | 예상된 기존 회귀 4건 재현. 제품 결함이 아니라 옛 키/golden/해시 불일치임을 확인. 콘솔 기록 |
| 같은 Go 명령, 기본 캐시 (`api-gateway-go`, 수정 후 1차) | 0건 | 1 | 실행 불가: 기본 `~/.cache/go-build` read-only. 통과로 판정하지 않음. `/tmp/w-r01-gateway.log` |
| `GOCACHE=/tmp/w-r01-go-cache-gateway go test ...` (`api-gateway-go`, 수정 후 2차) | 상위 4건 중 3 PASS, golden exact-byte 1 FAIL | 1 | patch 도구가 golden 끝에 붙인 LF 1바이트 확인. 실제 핸들러/기존 golden 규약대로 LF 제거. `/tmp/w-r01-gateway-retry.log` |
| `GOCACHE=/tmp/w-r01-go-cache-gateway go test ...` (`api-gateway-go`, 최종) | 상위 4/4 PASS; N4 하위 3 PASS, N17 경계 하위 2 PASS | 0 | 통과. 실제 stale 응답과 golden exact bytes 일치. `/tmp/w-r01-gateway-final.log` |
| `node --import tsx --test src/lib/api/overseas-market-cache-authority.test.ts` (`strategy_builder/frontend`) | 1/1 PASS | 0 | 통과. 새 필드 값/null 소비 규약 확인. `/tmp/w-r01-frontend-unit.log` |
| `npx tsc --noEmit` (`strategy_builder/frontend`) | TypeScript 프로젝트 1개, 오류 0 | 0 | 통과. `/tmp/w-r01-frontend-tsc.log` |
| `go test -p 1 ./... -run '^TestObservation' -count=1 -v` (`ls-market-feed`, 기본 캐시 1차) | 0건 | 1 | 실행 불가: 기본 Go cache read-only. 통과로 판정하지 않음. `/tmp/w-r01-ls-feed.log` |
| `GOCACHE=/tmp/w-r01-go-cache-ls-feed go test -p 1 ./... -run '^TestObservation' -count=1 -v` (`ls-market-feed`) | 상위 3/3 PASS | 0 | 통과. `/tmp/w-r01-ls-feed-retry.log` |
| `cargo test cap_retains_last_good_and_removes_temporary -- --nocapture` (`core-engine-rust`) | 2/2 PASS, 1137 filtered out | 0 | 통과. entry/byte cap 각각 기존 bytes 불변·임시 대체본 0개. 기존 compile warning은 남음. `/tmp/w-r01-rust-caps.log` |
| `.venv-tests/bin/python -m pytest tests/test_architecture_invariants.py -q` (저장소 root, `.env` 존재) | 184/184 PASS | 0 | 통과. 기존 6개 실패 해소, 새 실패 0. `/tmp/w-r01-architecture.log` |
| `cmp <(git show 14865fc...:ls-sec-openapi-tr-field-spec.json \| jq ...resExample...) <(jq ...resExample... 현행)` | t1901 위치 1건 | 0 | 구/현행 t1901 예시 동일, 현행 위치 `$[11].trs[0].resExample`. `/tmp/w-r01-ls-t1901-identity.log` |
| `GOCACHE=/tmp/w-r01-validate-go-cache bash scripts/validate-all.sh --full` (저장소 root) | 저장소 계약 273/273 PASS; 후속 Python 305건 선택(304 PASS, 1 FAIL) | 1 | 실패. 범위 밖 watch-bot 문서 계약 1건에서 `evaluation.rs`의 `is_new_entry_window_open(` 기대가 불일치. `/tmp/w-r01-validate-all-full.log` |
| `git diff --check` | 변경 diff 전체 | 0 | 통과. 콘솔 기록 |

`validate-all --full`은 저장소 계약 정본을 통과해 다음 Python 단계에는 도달했으나 그 단계의 범위 밖 실패에서 중단됐다. 따라서 이후 Rust·Go·TypeScript·브라우저 discovery 단계는 **미실행/미확인**이며 통과로 보고하지 않는다. full 내부 strict 전체 시간대 검사도 미도달이므로 별도 실행으로 꾸미지 않았다.

## 남은 이슈

- 범위 밖 기존 실패: `apps/open-trading-api/backtester/tests/test_intraday_document_time_window_guard_execution_surface.py::test_document_time_window_guard_execution_surface`가 `core-engine-rust/src/watch_bot/evaluation.rs`에서 `is_new_entry_window_open(`을 찾지 못한다. W-R01 8항과 수정 파일에 포함되지 않아 수리하지 않았다.
- 위 실패 때문에 최종 full의 후속 언어·브라우저 discovery·strict 시간대 단계가 미확인이다. W-R01의 직접 영향 검사와 아키텍처 184건은 모두 통과했다.
- push·배포·컨테이너 재배포는 수행하지 않았다.
