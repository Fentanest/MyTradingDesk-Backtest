# W-F4 구현 보고 — legacy CandleStore 합산 예산·계측 — 2026-09-21

## 결론

- 기준 `96265dc8c4627742f5d98af53239dcea15c4a66a`에서 전용 worktree `/home/better0101/projects/mytradingdesk/.worktrees/w-f4`, 브랜치 `w-f4`로 구현했다.
- 제품·테스트·하네스 커밋은 `e7499b894940363aad63adbe521dee1354d627f0` — `기능: 캔들 캐시 예산을 합산하고 계측한다` 한 건이다.
- legacy `CandleStore`와 `HistoricalCandleCache`가 하나의 `SharedCandleBudget`을 사용한다. 설계값은 `B=268435456B`, low `214748364B`, 단일 allocation admission `67108864B`다.
- budget이 resident allocation의 유일한 strong `Arc`를 소유하고 캐시는 weak index, 소비자는 pin을 가진다. 같은 allocation의 여러 pin은 한 번만 과금하며, 축출 뒤 남은 pin은 마지막 해제까지 계속 과금된다. 확보 불가는 `CacheBudgetError::{EntryTooLarge, CapacityUnavailable}`로 반환한다.
- historical entry의 required range, F3 물리 파일 generation, content SHA, 달력·계약·F2 cutover generation proof는 유지했다. F2 cutover 파일 세대가 생기거나 바뀌면 F1/F3 proof-bearing cache를 다시 읽는 통합 회귀를 추가했다.
- 저장 형식·proof 의미·F1 preview allowlist·운영 데이터는 바꾸지 않았다. 운영 Redis/컨테이너/브로커/주문은 접촉하지 않았다.
- push, main 통합, 배포, Astra 검수는 요청대로 수행하지 않았다.

## 변경 경로

| 경로 | 내용 |
|---|---|
| `src/candle_cache_budget.rs` | 합산 B/low/단일 항목 상한, 전역 LRU, unique allocation 과금, pin 생명주기, typed rejection, `n13_f4_` 회귀 |
| `src/candle.rs` | legacy `CandleStore`를 weak index + pinned `Arc`로 전환하고 합산 예산에 연결 |
| `src/historical_reader.rs` | 기존 F3 proof/generation entry를 보존하면서 payload를 합산 예산 allocation으로 전환; F2→F1/F3 invalidation 회귀 추가 |
| `src/state.rs` | 실제 `EngineState`의 legacy/historical cache에 같은 budget instance 주입 |
| `main.rs`, `series_fetch.rs`, `watch_bot/evaluation.rs`, `store_routes.rs`, `ls_overseas_chart.rs`, `backtester/data_loader.rs` | pin을 기존 mutable `Vec` 소비 계약으로 명시 변환하고 cache admission 실패를 경고/오류로 보존; held-correlation은 계산 동안 pin 유지 |
| `tools/fixtures/n13_f4_fixture.json` | 16,384 bars/symbol 고정 입력 명세 |
| `tools/n13_f4_harness.rs`, `Cargo.toml` | 동일 release build에서 50/100/200×1/2잡, cold1+warm20 및 RSS/allocator/합산 cache 계측 |

## 계측 입력·정의

- build revision: `e7499b894940363aad63adbe521dee1354d627f0`
- fixture SHA-256: `63078ee015bd45b87c2f17fe1aed5fbb6d733e338438b07566273503700c6967`
- 각 case는 새 프로세스이며 같은 `/tmp/mtd-w-f4-target/release/n13-f4-harness`를 사용했다.
- 종목당 16,384봉, 짝수 symbol은 legacy `CandleStore`, 홀수 symbol은 historical shared-budget resident로 넣었다. 외부 I/O·Redis·브로커 경로는 없다.
- `R_idle`: fixture admission 전 `/proc/self/status` `VmRSS`.
- `T_peak`: 두 barrier 사이 동시에 살아 있는 job별 transient `Vec` capacity×`size_of::<Candle>()`; 표는 동시 총량을 J로 올림 나눈 job당 값이다.
- `J`: 동시 job thread 수.
- `A_margin`: warm20 뒤 glibc `mallinfo2().fordblks`로 읽은 allocator free arena bytes.
- `R_other`: warm20 뒤 `/proc/self/status`의 `RssFile + RssShmem`; 격리 하네스의 비-anonymous resident 측정치이며 운영 background 작업량이 아니다.
- warm p50/p95는 case별 20개 wall 표본의 nearest-rank 값이다.

## 부하 gate

| KST 시각 | 1분 load | validate-all | 판정 |
|---|---:|---|---|
| 2026-09-21 11:22:17 | 16.70 | 없음 | 대기 시작 |
| 11:27:37 | 10.22 | 없음 | 계속 대기 |
| 11:33:15 | 6.59 | 없음 | 계속 대기 |
| 11:38:57 | 9.25 | 없음 | 계속 대기 |
| 11:44:10 | 13.78 | 없음 | 계속 대기 |
| 11:49:18 | 7.34 | 없음 | 계속 대기 |
| 11:54:27 | 5.86 | 없음 | gate 해소 |

총 30분 기다렸다. 각 실제 case 직전 재확인값은 모두 load `5.43`, `validate-all=false`였다.

## 계측 결과 — 요구 분해값

단위는 모두 bytes다. 각 case 측정 시각은 `2026-09-21T11:54:52+09:00`이다.

| 종목×잡 | load / validate-all | R_idle | T_peak/job | J | A_margin | R_other |
|---|---|---:|---:|---:|---:|---:|
| 50×1 | 5.43 / false | 2,248,704 | 786,432 | 1 | 899,536 | 2,269,184 |
| 50×2 | 5.43 / false | 2,281,472 | 786,432 | 2 | 1,687,536 | 2,301,952 |
| 100×1 | 5.43 / false | 2,297,856 | 786,432 | 1 | 893,696 | 2,314,240 |
| 100×2 | 5.43 / false | 2,293,760 | 786,432 | 2 | 1,686,000 | 2,314,240 |
| 200×1 | 5.43 / false | 2,301,952 | 786,432 | 1 | 873,312 | 2,322,432 |
| 200×2 | 5.43 / false | 2,252,800 | 786,432 | 2 | 1,665,600 | 2,269,184 |

## 계측 결과 — 관찰 보조값

| 종목×잡 | cache charged | pinned-evicted 종료값 | VmHWM | cold1 ns | warm p50 ns | warm p95 ns | warm hit | eviction/rejection |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| 50×1 | 39,338,975 | 0 | 42,762,240 | 23,814,045 | 154,286 | 525,589 | 1,000 | 0/0 |
| 50×2 | 39,338,975 | 0 | 43,593,728 | 20,924,046 | 278,189 | 738,605 | 2,000 | 0/0 |
| 100×1 | 78,677,950 | 0 | 82,350,080 | 39,860,494 | 196,298 | 592,110 | 2,000 | 0/0 |
| 100×2 | 78,677,950 | 0 | 83,148,800 | 36,060,485 | 265,799 | 742,734 | 4,000 | 0/0 |
| 200×1 | 157,355,900 | 0 | 161,419,264 | 72,592,746 | 225,068 | 592,650 | 4,000 | 0/0 |
| 200×2 | 157,355,900 | 0 | 162,172,928 | 72,919,577 | 368,383 | 683,433 | 8,000 | 0/0 |

2잡도 같은 resident allocation을 pin하므로 cache charged가 1잡 대비 늘지 않았다. 모든 case가 B 아래라 하네스 case 자체의 eviction/rejection은 0이며, cap 경합·pin 잔류·typed rejection은 아래 `n13_f4_` 단위 회귀에서 별도로 확인했다.

## R_limit 정본화 대상 — 발명하지 않음

| 항목 | 이번 결과 | 후속 |
|---|---|---|
| `R_limit` | **값 없음 / `null`** | 위 `R_idle/T_peak/J/A_margin/R_other`, 실제 서비스의 `R_other`, 운영 cgroup 정책을 Claude/Astra가 별도 표로 정본화해야 함 |

`B=256MiB`는 합산 cache 설계 예산이지 전체 프로세스 RSS 상한이 아니다. 이번 격리 하네스 수치로 운영 `R_limit`을 대신하거나 계산하지 않았다.

## 자체 검사

| 검사·명령·옵션·범위 | 처리 상태 | 결과·선택 수·exit | 원로그 |
|---|---|---|---|
| `cargo test --locked n13_f4_ -- --test-threads=1 --nocapture` (`CARGO_TARGET_DIR=/tmp/mtd-w-f4-target`, offline) | 새 실행 | 통과, 5, 0 | `/tmp/w-f4-unit.log` |
| `cargo test --locked n13_f3_ -- --test-threads=1 --nocapture` | 새 실행 | 통과, 1, 0 | `/tmp/w-f4-f3.log` |
| `cargo test --locked n13_f1_ -- --test-threads=1 --nocapture` | 새 실행 | 통과, 2, 0 | `/tmp/w-f4-f1.log` |
| 짧은 이름 + `--exact` 통합 회귀 시도 | 새 실행 | **무효(0건 선택)**, exit 0을 통과로 세지 않음 | `/tmp/w-f4-integration-zero-selection.log` |
| `cargo test --locked historical_reader::tests::n13_f2_f1_f3_cutover_generation_invalidates_proof_bearing_cache -- --exact --test-threads=1 --nocapture` | 마지막 관련 회귀로 새 실행 | 통과, 1, 0 | `/tmp/w-f4-integration.log` |
| `cargo build --locked --release --bin n13-f4-harness` + `MTD_BUILD_REVISION=e7499b…` | 새 실행 | 통과, target 1, 0 | `/tmp/w-f4-build.log` |
| release harness 50/100/200×1/2, 각 cold1+warm20 | 새 실행 | 6 case 통과, 각 selected 1/exit 0 | `/tmp/w-f4-measure-50x1.log`, `…50x2.log`, `…100x1.log`, `…100x2.log`, `…200x1.log`, `…200x2.log`; 집계 `/tmp/w-f4-harness-results.json` |
| `bash scripts/validate-all.sh --full` 및 전체 Rust suite | 사용자 지시로 이월 | 미실행/미확인 | 없음 |

모든 유효 원로그 첫 줄에는 대상 SHA, 명령, 선택 수, exit를 기록했다. 0건 선택 시도도 숨기지 않고 별도 무효 로그로 남겼다.

## 미확인·한계·후속

1. 사용자 지시대로 Astra 검수는 요청하지 않았다. Claude가 이후 묶음 단위로 발주해야 한다.
2. 사용자 한도 지시로 전체 suite와 `validate-all`을 실행하지 않았다. 최종 통합 후보에서 회수해야 한다.
3. 하네스의 odd symbol historical 절반은 실제 `HistoricalCandleCache::load_required`의 파일 parse/proof capture가 아니라 그 함수가 사용하는 동일 shared-budget admission 경로를 고정 fixture로 직접 구동한다. F3 파일/proof/generation 보존은 별도 Rust 회귀로 확인했지만, 운영 CSV I/O·proof capture와 합친 RSS/지연은 미확인이다.
4. `R_other`는 격리 프로세스의 file/shmem resident일 뿐 원장 갱신·provider·실서비스 background 작업을 포함하지 않는다. 운영 `R_limit` 정본화 전 실제 서비스 계측이 별도로 필요하다.
5. 200종목 working set도 약 157.36MB로 B에 못 미쳐 성능 하네스에서는 thrash가 발생하지 않았다. 합산 축출, pin 잔류 과금, 마지막 pin 해제 복귀, typed 상한 거부는 `n13_f4_` 5건으로 확인했다.
6. push·main 통합·배포는 금지 범위라 미실행이다. 운영 데이터·Redis 6379·운영 컨테이너·실브로커·실주문은 접촉하지 않았다.

## 커밋·전달 상태

| 상태 | 값 |
|---|---|
| 기준 SHA | `96265dc8c4627742f5d98af53239dcea15c4a66a` |
| 제출 커밋 | `e7499b894940363aad63adbe521dee1354d627f0` |
| 한국어 커밋 메시지 | `기능: 캔들 캐시 예산을 합산하고 계측한다` |
| 브랜치/worktree | `w-f4` / `/home/better0101/projects/mytradingdesk/.worktrees/w-f4` |
| push/main 통합/배포 | 미실행 |
| 보고서 커밋 | `docs/jobs/**` 금지에 따라 미커밋, 주 작업 공간에만 작성 |
