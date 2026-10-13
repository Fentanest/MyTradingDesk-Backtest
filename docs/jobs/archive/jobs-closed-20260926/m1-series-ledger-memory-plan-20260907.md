# M1 — 코어 메모리 사고(2026-09-07 08:56, RSS 4.6 GB·OOM) 원인 계측과 series-date-ledger 저장 방식 수리 (정본 v3, 2026-09-07 11:4x — 반박 r1·r2 로 M1-A 이견 0)

> **상태**: 계획 게이트 발동(사용자 2026-09-07 10:5x "결정사항 - 가" — N13 1단계 SOL 종료 직후 M1 계측을 다음 잡으로 발주). **정본**(2026-09-07 11:4x). r1·r2(`docs/jobs/archive/m1-rebuttal-20260907/r{1,2}.md`)로 **M1-A(계측) 이견 0**(Claude 가 r2 §2~§8 을 §7 이하로 채택). M1-B(저장 방식)는 M1-A 결과 뒤 기술 판정. 초안 v1·v2 는 같은 디렉터리 `draft-v{1,2}.md`.
> 소유: N1/N7-D 후속(원장 소유자). 모델 역할: 반박=아스트라 · 코딩=SOL · 검수=아스트라. 기준 HEAD(초안 시점): `fb678b006365f4a8fa042840f5e0fd3148e218ad`.

> **재기준화 — 2026-09-09 (Claude). 근거: `docs/jobs/archive/jobs-status-20260909/`.**
>
> - **현행 기준 HEAD: `dfdde870829a38f72a7a1ae77d27f3b6be3fa3d4`.** 초안 시점 `fb678b00` 이후 원장 표면 `data_integrity_ledger.rs` 는 **1,280 행이 바뀌었다**(compose 포함 2 파일 +1,201/−85 — N14-A 달력 resolver 편입과 아레나 설정). 본문의 `파일:줄` 인용은 착수 시 재확인한다.
>
> **「M1-B」라는 이름이 두 가지 일을 가리키고 있었다 — 여기서 갈라 놓는다.**
>
> | 이름 | 무엇 | 상태 |
> |---|---|---|
> | **M1-A 계측** | 원장 재작성 비용의 원인 계측 | 도구 구현·수리 완료(`ece939cd`·`51300145`·`8a27296c`). 자체 최종 판정은 **등급 3 도구 검증 실패**(필수 114 칸 중 성공 14·검열 1·미실행 99). **전 행렬 성공이 아니다.** 4 차 전량 재실행은 이후 운영 관측 판정이 기각했으므로 잔여로 세지 않는다 |
> | **M1-B(메모리 설정)** — 9/9 배포됨 | glibc 아레나 잔류 제한(`MALLOC_ARENA_MAX=2`) | 구현·독립 검수·설정 배포 **완료**(`7b944cb6`, compose 반영). **증상 완화이며 운영 효과는 아직 미측정** — 9/10 KST 04:55~09:05 관측 결과 대기 |
> | **M1-B(저장 방식) → M2 로 승격** | 원장을 WAL 적용마다 통째로 읽고·파싱·정렬·재기록하는 구조의 수리 | **미구현.** 2026-09-09 에 별도 정본 `m2-series-ledger-incremental-store-20260909.md` 로 분리했다. **아레나 설정 배포는 이 수리를 대신하지 않는다** |
>
> | 그 밖의 M1 잔여 | 소유 | 상태 |
> |---|---|---|
> | 9/10 운영 갱신 창 관측 인수 | **M1(여기)** | 예약·인수 절차는 정본(`archive/m1b-20260909/next-window-acceptance.md`). 09:05 이후 실제 표본·작업량·실패·공백을 대조해야 닫힌다. 설정 ON·timer 설치·격리 82.5% 감소만으로 운영 개선을 선언할 수 없다 |
> | 잔여 projection tmp 정리 | **M1(여기)** | 자동 정리 금지. inode·소유·완결성 확인 → 격리 → 보존/삭제를 사람이 판단한다. 아레나 설정으로 해결되지 않았다 |
> | `raw_response` 상주 기여량 계측 | **M1(여기)** | 미측정. 계측 전에 실제 누수로 확정해 쓰지 않는다 |

## 0. 한 줄
`data/core-engine/candle-ingestion/series-date-ledger.json`(519,172,472 B)을 WAL 적용마다 전역 락 아래 통째로 읽고·파싱·정렬·재기록하는 구조(`data_integrity_ledger.rs:1995 apply_wal_rows`)가 08:56 사고의 1순위 후보다(확정 아님). **M1-A 계측으로 원인을 확정**한 뒤 **M1-B 저장 방식 수리**를 별도 판정한다. 재부팅 직전 완료되지 않은 452 MB tmp 와 이전 134 MB tmp 가 관찰됐다(원인·주체는 미확정).

## 1. 사용자 결정
- 발주 시점 = (가): N13 1단계 SOL 종료 직후 M1-A 계측 잡. (2026-09-07 10:5x)

## 2. r2 부록 A (원문)

## 부록 A. M1 별도 정본 초안 골격 — series-date ledger 전체 갱신 비용

이 부록은 **N1/N7-D 후속 계측·설계 골격**이다. 운영 519MB 파일의 이관·삭제·복구 실행 지시가 아니다. r1 §15.2의 원인 분리를 유지한다. v2의 “원장 분할·증분 갱신”을 계측 전에 유일한 해법으로 확정하지 않는다.

### A-1. 목적·기준·범위

- 목적: WAL 적용 시 전체 원장 read/parse/sort/write가 CPU·peak memory·worker 정지에 주는 영향을 측정하고, **durable coverage의 의미를 바꾸지 않고** 갱신 비용을 제한한다.
- 기준: 발행 시 full HEAD 고정. 비교본은 운영 상당 `7b211023`, 역사 cache 도입 `f2e052f8`, M1 후보. build profile/fixture SHA/시계/종목·봉 수/동시 잡 수를 고정한다. 현재 HEAD는 fb678b00이지만 N13 뒤 발행한다면 새 차이 게이트를 통과한다.
- 소유자: `R/data_integrity_ledger.rs`의 series-date projection·기존 reconcile, `R/candle_wal.rs`의 commit/recovery/APPLIED, 필요한 최소 reader·계측 fixture. N1 market-calendar/provider raw의 의미를 바꾸지 않는다.
- 사실: 원장 519,172,472B, tmp 452,801,817B, 전역 락 아래 동기 read/parse/sort/write. 미확정: 당시 RSS 4GB·CPU100%·재기동의 주원인, retained leak, OOM kill. 중단 시 kernel 증거가 없으면 “불명”으로 남긴다.

### A-2. M1-A 계측만 하는 독립 완료 단위

1. `git archive` 격리 사본과 무계좌 synthetic 원장을 쓴다. 100MB/500MB는 **생성 후 실제 byte 수와 SHA**로 고정한다. 운영 원장 전체를 heap에 올려 부하를 재현하지 않는다. HTTP/WS/주문/키움을 deny transport로 두고 전송 시도 수도 측정한다.
2. 큰 fixture는 메모리/CPU/실행 시간을 제한한 자식 프로세스에서 단발로 먼저 측정한다. 상한 도달도 결과로 기록하고 제한을 조용히 올리지 않는다. cgroup 등 격리 수단이 없으면 큰 실험은 실행하지 않고 작은 fixture의 단계별 계측까지 보고한다. 상한·timeout은 발행자가 실행 전 수치표로 고정한다.
3. WAL 단발/연속 N회(초기 제안 N=20)/같은 좌표·다른 좌표 2 writer를 구분한다. 역사 읽기 1/2잡·50/100/200·J/NX/UN·폐장/08:50~09:05/세션 전환은 별도 대조군으로, 한 번에 모두 바꾸지 않는다. 원장 write·history re-read/cache·forming·delta를 fixture 또는 계측 seam으로 분리한다. 권위 검증을 생략하는 운영 toggle은 만들지 않는다.
4. 락 대기/read/parse/mutate/sort/write/fsync의 wall·thread CPU·allocation peak, 전체 VmRSS/VmHWM/PSS/Anonymous, `/proc/PID/io`, cgroup memory.current/stat/events/pressure를 같은 시간축에 기록한다. file cache와 anonymous를 구분한다. 기존 cycle_metrics의 store_history/forming/decision_risk/persistence/total을 사용하며 진행 중 회차는 latest에 아직 없다는 한계를 남긴다. 새 고빈도 UI poller는 추가하지 않는다.
5. 결과표는 cold/warm p50/p95, cycle miss, CSV opens/bytes, 원장 read/write bytes·횟수, tmp 증가, delta replay/compact, resident/pinned/transient/RSS/PSS/HWM을 포함한다. p95의 합을 total p95로 쓰지 않는다. strace는 별도 실행하여 계측 오버헤드를 성능 비교에 섞지 않는다.

**M1-A 완료 기준:** 모든 대조군의 fixture/build/제한/원시 로그/집계 재현 명령을 갖추고 원장 경로가 지배적인지, 보조 요인인지, 아직 미확정인지 구분한다. OOM 미재현이어도 정확한 기여도 표는 성과지만 “사고 원인 확정·수리 완료”라고 하지 않는다. 기존 통합 테스트 통과만으로 이 단계를 완료하지 않는다.

### A-3. M1-B 저장 방식을 정하기 전에 고정할 불변 조건

> **canonical CSV rename이 유일한 commit point**다. 현행 proof→synced CSV→PREPARE→rename+dir fsync→COMMIT→series projection→APPLIED의 redo 계약을 보존한다. APPLIED는 최적화이지 원본/evidence 검증 생략 허가가 아니다. 원장 갱신 실패로 이미 commit한 CSV를 미commit으로 오보고하지 않고 pending projection을 재시작 후 다시 적용한다. 별도 coverage authority를 만들지 않는다.

> 후보는 coordinate별 shard+원자적 manifest, bounded 증분 로그+checkpoint 등에서 계측 뒤 하나를 고른다. 거대한 JSON 상주 cache, write 비동기 실행 후 결과 무시, fsync 삭제, 무제한 queue로 메모리를 옮기는 안은 기각한다. 단일 writer 소유권·같은 좌표 순서·다른 좌표 lost update 방지·reader snapshot generation과 내용 hash를 정의한다. 상태/proof/last_error의 논리 투영은 구 정본과 일치해야 한다.

> 구 monolithic schema를 읽는 reader→검증된 offline migration→새 writer 순서, 실패 시 구 원장 보존, 재개 가능한 migration checkpoint, 실행 중 writer와의 배타성, disk 부족·고아 tmp 처리, rollback 원본을 정의한다. migration도 bounded reader/분할로 수행하며 최초 이관만 전체 heap 사용을 허용하는 예외를 두지 않는다. 정상·실패 경로 모두 구/신 이중 writer를 만들지 않는다.

> 재시작은 기존 P0 **O(WAL coordinates)** 계약을 유지한다. O(전체 series) 탐색을 되살리지 않는다. F1/F3의 파일/WAL/계약 세대와 정합하며 F2 cutover artifact 형식 변경은 포함하지 않는다. 저장 payload 크기 외에 queue/pin/transient/allocator까지 포함한 peak 상한을 선언한다.

**M1-B 정량 완료 기준은 M1-A 뒤에 수치로 고정한다.** resident/transient 상한, 락 대기/commit p95, 한 좌표 변경당 read/write bytes, 무관한 원장 크기 100→500MB 때의 증가량, steady-state tmp/queue 상한을 정한다. hot commit마다 전체 재parse/rewrite하지 않는 것을 I/O 카운터로 검증한다. compaction의 전체 순회가 필요하면 빈도·용량·시간 예산을 별도 표로 공개하고 일반 commit 비용에 숨기지 않는다.

### A-4. 완료 테스트와 실행 명령 골격

| 종류 | 현재 존재 여부 | 고정할 검증 |
|---|---|---|
| `cargo test --locked candle_wal::tests -- --test-threads=1` | 현존 WAL suite | PREPARE/rename/COMMIT/projection/APPLIED 각 경계 crash·idempotent recovery, 격리, 기존 CSV/evidence 검사 유지 |
| `cargo test --locked data_integrity_ledger::tests -- --test-threads=1` | 현존 원장 suite | last-good 보존, failure 기록, 구 증명 의미, reconcile/WAL projection 정합 |
| `python3 scripts/test-core-startup-recovery.py` | 현존 | 기동 시 실제 CSV opens가 WAL 좌표에 한정되는 P0 계약 |
| `m1_ledger_*` Rust 테스트군 | **신규** | 구/신 논리 투영 일치, 같은/다른 좌표 2 writer, reader 세대, crash 전 경계, disk/permission failure, migration 중단/재개/rollback, lost update 없음 |
| synthetic 부하 runner | **신규** | M1-A의 제한 프로세스/fixture hash/build/전 지표를 출력하는 CLI. 구현 지시 전 경로·인자·case 수·수치표를 확정. 없는 스크립트를 통과했다고 쓰지 않음 |
| `scripts/validate-all.sh --full`·`scripts/tz-matrix-test.sh all --strict` | 현존 | 최종 통합. 위 부하 계측·migration/장애 주입을 대체하지 않음 |

Rust 명령의 실행 디렉터리는 `A/core-engine-rust`, scripts 명령은 저장소 루트다. 신규 fixture는 SOL이 작성하고 Astra가 실측을 대조하며 Claude가 계측 결론·저장 방식·수치 상한을 하나의 별도 정본에 합친다. **M1-A 완료만으로 M1-B를 자동 착수하지 않는다.** 기술 방식과 상한이 미확정이기 때문이며 같은 작업의 권한을 다시 묻는 취지가 아니다.

### A-5. 명시 제외

운영 519MB 원장의 삭제/제자리 편집/무제한 parse, 기존 tmp 일괄 삭제·원인 미확정 복원, 전체 series 재수집, 브로커/키움/실주문·운영 스트레스, N9-12/7b·N10, F4 cache cap만으로 원장 사고가 해결됐다는 판정을 제외한다. backlog 등록은 Claude가 별도 허용 범위에서 수행하며 이번 r2는 추적 backlog를 수정하지 않는다.


## 3. r3 M1 절 (원문)


## 4. 운영 원장 실측 (Claude, root 경유, 2026-09-07 11:2x — 아스트라가 권한 거부로 못 본 수치)
- 파일 519,172,472 B(pretty JSON). 최상위: `schema_version=1 · reconciled_at=2026-09-05T09:24:47Z · window 20260806~20260905 · scan_complete=true · stats · series[]`.
- **series S = 56,784**(compact 직렬화 합 408,435,707 B; 레코드 p50 2,639 B · p90 12,273 B · max 1,603,533 B). **date entries D = 744,830**(series 당 평균 13.1 · 중앙 4 · 최대 3,942; date entry p50 587 B).
- 구성(series 수): equity_us D/W/M 12,104/12,094/12,008 · equity_kr D 5,376 · W 5,293 · 1m 4,921 · M 4,880 · 나머지 소수. date entries: equity_us D 451,698 · equity_kr D 106,439 · equity_kr 1m 97,405 · equity_us W 49,190 …
- 상태: retry 232,703 · complete 227,024 · partial 283,209 · terminal 1,894. **trading_date 범위 20110103 ~ 20260904, 3,953개 날짜** — window(31일)와 무관하게 과거 날짜가 쌓여 있음 → r1 R3(31일은 상한이 아님) **실측 확인**.
- stats: files_discovered 92,321 · entries_written 558,549(9/5 reconcile 시) → 현재 D 744,830 = 이틀 사이 +186k(추정: WAL 적용분).
- 잔여 tmp: 134,066,679 B(09-06 05:04) · 452,801,817 B(09-07 09:01, 재부팅 직전) — 정본 mtime 09:04. 처리 규약은 §5(r1 §5) 채택.

## 4-1. r1 §0.1 쟁점 R1~R11 — 전부 채택(정본 반영 방식은 각 R 의 "정본에 넣을 조치" 그대로)

## 5. 반박 r1 채택 본문 (§1~§9 원문, 번호 유지)

기준 해시 게이트 명령 · M1-A 의 완료 기준(무엇을 재면 원인이 "확정"인가 — RSS/PSS·rchar·락 대기·회차 시간의 동시 기록, 100/500 MB 합성 원장) · 운영 원장 519 MB 를 이 호스트에서 그대로 스트레스하지 않는 방법 · M1-B 후보(증분 갱신·분할·mmap/스트리밍·reader-first 전환)의 판정 기준 · 명시 제외(실주문 0·키움 0·N13 표면 불가침) · SOL 예외.

## 1. 소스 근거와 원인 분해

다음은 이번 HEAD에서 실제 읽은 코드의 결론이다. 아래 명령은 재현 가능한 증거이며 부하 실행이 아니다.

```bash
sed -n '1,32p' apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs
sed -n '1991,2128p' apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs
sed -n '2177,2210p' apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs
sed -n '215,289p' apps/open-trading-api/core-engine-rust/src/candle_wal.rs
sed -n '311,440p' apps/open-trading-api/core-engine-rust/src/candle_wal.rs
sed -n '173,214p' apps/open-trading-api/core-engine-rust/src/candle_due.rs
sed -n '308,339p' apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs
```

| 근거 | 확인된 동작과 계측/설계상의 함의 |
|---|---|
| `R/data_integrity_ledger.rs:49,1162,2001` | reconcile와 WAL projection이 같은 **프로세스 내부** `std::sync::Mutex`를 사용한다. 여러 프로세스 writer 배타성을 보장하는 OS lock은 아니다. 락 경합과 tokio worker 점유를 별도로 잰다. |
| `:2010` | `fs::read` 전체 원문 + `serde_json::from_slice` 역직렬화가 parse 구간에서 공존한다. 원문 bytes는 match arm 뒤 해제되므로 모든 단계에서 `원문+객체+출력 전체`가 동시 상주한다고 합산하면 잘못이다. |
| `:2030~2124` | 한 series 찾기도 선형 탐색, dates 추가/교체 뒤 날짜 정렬 및 전체 series 정렬. error가 있으면 그 series의 기존 dates 전부 retry로 바꾸고 일부 날짜만 들어와도 다른 날짜를 삭제하지 않는다. |
| `:2073~2125` | 입력 rows의 날짜는 전체 범위. `window_start/end` 필터·prune·`reconciled_at`·`stats` 갱신·ReconcileLimits 재검사 없음. 날짜 교체와 신규 날짜 누적을 구분해야 한다. |
| `:2197~2208` | `serde_json::to_writer_pretty(&mut file, value)` → newline → file sync → rename → parent sync. **BufWriter가 없고 전체 JSON String 생성도 없다.** serialize wall과 write syscall CPU를 나누기 위해 실제 read/write 호출·바이트를 센다. Buffered writer는 보조 실험이 가능하지만 전량 갱신 해결로 판정하지 않는다. |
| `R/candle_wal.rs:233~248,281` | 호출자는 CSV body String·checked rows·입력 rows를 보유할 수 있다. provenance 검증 비용과 CSV transient를 원장 heap에 귀속하지 않는다. rename 뒤 projection `?`가 실패하면 이미 바뀐 CSV인데 호출 결과는 Err다. A-3의 원하는 실패 계약이 이미 구현됐다고 쓰지 않는다. |
| `:385~414` | APPLIED여도 canonical read/SHA/row/proof 검증을 수행한다. APPLIED가 없으면 projection redo한다. 원장 포맷 전환/손상과 APPLIED의 연결을 따로 정의해야 한다. |
| `R/candle_due.rs:177~210` | `BufReader`로 날짜 배열을 건너뛰지만 파일 전량을 스캔하고 eligibility Vec를 만든다. 날짜 heap 절감은 있어도 read bytes는 O(B). caller는 `candle_store.rs:3552`, `us_candle_store.rs:4037`. |
| `R/data_integrity_ledger.rs:312~338` | monolith **존재**만으로 full-store bootstrap scan을 건너뛴다. 새 포맷 도입 때 구 파일을 치웠는데 이 검사를 안 바꾸면 재시작 전수 reconcile을 다시 연다. |

소비자 탐색은 추적된 실행 파일 확장자 전체에서 했다:

```bash
git grep -n -E 'series-date-ledger|SeriesDateLedger|listing_validity_hash|apply_wal_rows' \
  -- '*.rs' '*.go' '*.py' '*.ts' '*.tsx' '*.js' '*.sh'
```

실제 결과: production 직접 파일 소비는 `data_integrity_ledger.rs`와 `candle_due.rs`, projection caller는 `candle_wal.rs`, eligibility caller는 국·미장 candle store다. 나머지 일치는 이 파일들의 타입·fixture다. M1-B에서는 이 최소 목록을 고정하고 같은 repo-wide 검색을 재실행한다. 신규 일치를 wildcard 예외로 넘기지 않는다.

비교 revision도 해소했다:

```text
git rev-parse '7b211023^{commit}' 'f2e052f8^{commit}'
7b21102318bf5dc9c9d84a6ef9ccd8dd99b07a2f
f2e052f8967adeb0e541414bec1764cb6587b791

git rev-parse 7b211023:apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs \
  f2e052f8:apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs \
  HEAD:apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs
0d53d6fcd97bf0ce0970498346cb846478ff20c5
0d53d6fcd97bf0ce0970498346cb846478ff20c5
0d53d6fcd97bf0ce0970498346cb846478ff20c5
```

원장 구현 blob은 셋이 같다. `git diff --stat 7b211023..fb678b... -- apps/open-trading-api/core-engine-rust`는 8파일, +780/-130이며 역사 cache·WAL generation 등의 차이가 있다. 따라서 비교 필요성은 전체 프로세스/역사 경로에 있고, 같은 원장 blob이라는 사실만으로 전체 성능도 같다고 처리하지 않는다.

## 2. 운영 원장 구조·추세·성장식

### 2.1 실측한 것과 접근이 막힌 것

아래 read-only 명령으로 파일 셋을 각각 조사했다. basename만 출력하고 계좌·proof 본문은 출력하지 않는다.

```python
from pathlib import Path
from datetime import datetime, timezone
for p in sorted(Path('data/core-engine/candle-ingestion').glob('*series-date-ledger*')):
    s = p.stat()
    print(p.name, s.st_size, s.st_ino, oct(s.st_mode & 0o777), s.st_uid, s.st_gid,
          datetime.fromtimestamp(s.st_mtime, timezone.utc).isoformat())
    try:
        with p.open('rb') as f:
            print(f.read(1100).decode('utf-8', 'replace'))
    except PermissionError as e:
        print(type(e).__name__, str(e))
```

| 파일 | bytes | inode | mtime UTC |
|---|---:|---:|---|
| `series-date-ledger.json` | 519,172,472 | 7349104 | 2026-09-07T00:04:06.873959+00:00 |
| `.series-date-ledger.json.1788638644970638056.tmp` | 134,066,679 | 7344177 | 2026-09-05T20:04:41.075335+00:00 |
| `.series-date-ledger.json.1788739147698955780.tmp` | 452,801,817 | 7349860 | 2026-09-07T00:01:12.812320+00:00 |

**파일 3개 모두 mode 0640 / uid=gid=65534이며 본문 open은 PermissionError였다.** 제한된 소유자 read 시도 `sudo -n -u nobody head -c 1800 .../series-date-ledger.json`도 `no new privileges`로 거부됐다. 이후 권한·컨테이너 설정 변경이나 다른 경로를 통한 우회는 하지 않았다. 따라서 본문 수치를 이번 실측으로 보고할 근거는 없다.

위 표는 이전 N13 r2 §5.5와 일치한다. **두 시점에서 크기가 같았다**는 사실만 확인하며 증가율0의 장기 증거는 아니다. tmp는 미완성인 다른 세대이므로 `134→452→519 MB`를 성장 시계열로 사용하지 않는다.

| 항목 | 이번 라운드의 확도 |
|---|---|
| 519,172,472 B = 495.121452 MiB | stat 재확인. MB는10진, MiB는2진 |
| 56,784 | 지시서의 입력값. `len(series)`인지 `sum(len(dates))`인지 본문에서 미검증. 아래 산술은 **S=56,784를 가정** |
| 상위 키 | Rust 타입은 `schema_version,reconciled_at,window_start,window_end,scan_complete,stats,series`. 실제 파일의 키 집합은 미확인 |
| `reconciled_at`·window 값·stats·dates 수/범위/상태분포 | 본문 권한으로 미취득. mtime으로 대체하지 않음 |
| 증가 구조 | WAL이 날짜를 추가/교체하며 prune하지 않음은 코드에서 확인 |
| 실제 일별 증가율 | 비교 가능한 완전 snapshot 시계열이 없어 미확정 |

### 2.2 SOL에 전달할 bounded inventory 명세 — 신규 명령, 이번 미실행

M1-A 신규 runner `scripts/m1-ledger-bench.py`의 `inventory`는 읽을 권한이 있는 **한 세대**를 한 번만 읽는다. 권한 변경을 구현하지 않는다. 운영 측에서 기존 권한으로 아래 읽기 전용 inventory를 실행해 집계 JSON을 전달하는 방법도 가능하다. 원문 복사 요구가 아니다. 권한이 해결되지 않아도 schema-only synthetic 계측은 진행하되, 대표성/운영 성장 예측은 `unverified`로 둔다.

```bash
python3 scripts/m1-ledger-bench.py inventory \
  --ledger /home/better0101/projects/mytradingdesk/data/core-engine/candle-ingestion/series-date-ledger.json \
  --read-only --max-input-bytes 600000000 --max-record-bytes 8388608 \
  --max-rss-bytes 268435456 --timeout-seconds 120 --io-rate-bytes 16777216 \
  --output "$M1_RUN/inventory.json"
```

구현 계약:

1. O_NOFOLLOW로 일반 파일을 한 번 open한다. fd의 dev/inode/size/mtime_ns/ctime_ns를 전후 대조하고 마지막에 path도 같은 세대인지 확인한다. 중간 rename이면 fd 결과를 해당 구세대의 결과로만 저장하고 `current=false`로 표시한다. 제자리 쓰기 감지 시 결과를 채택하지 않는다. 자동 재독을 반복하지 않는다.
2. 입력 chunk64KiB, 한 series record8MiB, metadata64KiB 상한. JSON tokenizer/serde visitor로 상위 object와 series 배열을 순차 처리한다. **`json.load`/`from_reader<SeriesDateLedger>`/전체 `Value` 금지**. 문자열 escape, 중첩, EOF, 배열 뒤 metadata, 중복/미지 키를 검사한다. 줄바꿈이나 단순 `{` 개수로 record 경계를 추정하지 않는다.
3. 한 series와 제한된 집계 counter만 보유한다. S, D, 날짜 최솟값/최댓값, window 앞/뒤 entry 수, series당 dates min/p50/p95/max, asset/market/venue/timeframe별 S/D/원문 bytes, state/proof_kind 분포, 빈 proof/null/error 개수, metadata 스칼라를 수집한다. 임의 symbol·proof 문자열·error 본문은 출력하지 않는다. 집계 종류 수에도 상한4096을 두며 초과 시 중단한다.
4. `stats.entries_written`과 실제 D, `stats.series_scanned`와 실제 S는 별도 열이다. 중복 store_ref/trading_date도 검사한다. 정렬된 경우 이전 값 대조, 비정렬이면 제한된 외부 정렬로 넘어갈 필요성을 보고한다. 최초 inventory에서 무제한 set/전수 정렬을 시작하지 않는다. p50/p95는 dates 개수의 bounded histogram으로 구하며 record cap에서 가능한 값 범위를 넘으면 실패시킨다.
5. SHA-256은 같은 원문 stream에서 계산한다. 논리 digest는 길이 구분된 canonical field encoding을 좌표/날짜 순으로 흘려 만들고 원문 SHA와 구분한다. estimated/actual bytes를 섞지 않는다. /proc sampler는 해당 조사 프로세스만 측정한다.
6. cap/권한/미지 schema/중간 절단은 비0 종료, 사유와 읽은 bytes를 남긴다. 부분 집계를 완전 snapshot으로 보고하지 않는다. 조사 때문에 운영 writer를 정지하지 않는다.

### 2.3 성장 모델 — 31일을 저장량 상한으로 삼지 않는다

기호: B=직렬화 bytes, S=series 수, D=모든 dates entry 수, g=asset/market/venue/timeframe 층, a_g=series 고정부 평균 bytes, b_g=date 평균 bytes, H=상위 metadata/구분 bytes. 평균은 inventory의 **원문 byte 귀속**으로 계산하고 escape 길이와 pretty indentation을 포함한다. state/proof별 크기 차이는 b_g의 하위 분포로 관리한다.

```text
B(t) = H(t) + Σg [a_g(t) S_g(t) + b_g(t) D_g(t)] + ε(t)
D_c(t+1) = | dates_c(t) ∪ projected_dates_c(t+1) |  # 현행 WAL 성공 경로
ΔD_c = | projected_dates_c − dates_c |             # 동일 날짜 redo/교체는 보통0
ΔB ≈ ΔH + Σg [a_g ΔS_g + b_g ΔD_g + D_g Δb_g + S_g Δa_g]
```

error 갱신은 D가 같아도 last_error_class/proof_kind 길이를 바꿀 수 있다. 신규 series의 eligibility는 비어 있을 수 있어 전체 평균 하나만 외삽하면 틀린다. 과거 CSV 전량이 commit rows로 들어오면 window 이전 D/W/M/Y 날짜도 한꺼번에 늘 수 있다. `reconciled_at`과 window는 **초기 reconcile metadata**이며 WAL 적용 시각이나 retention watermark가 아니다. stats도 같은 이유로 낡을 수 있다.

향후 T의 조건부 예측은 승인된 운영 universe를 실제 변경하지 않고 다음 식으로 낸다.

```text
ΔD_g(T) = Σc∈g | new_bucket_dates_c(T) ∪ backfill_dates_c(T) − existing_dates_c |
B_hat(T) = B0 + Σg [a_g ΔS_g(T) + b_g ΔD_g(T)] + metadata/error/proof 길이 증가분
```

분봉도 이 원장은 **거래일당 entry**다. 통상 D/분봉은 새 거래일당1, W는 공식 주 bucket, M은 월, Y는 년이다. 휴일/상장기간은 검증된 N1/N2 calendar로 계산하고252영업일을 실적으로 쓰지 않는다. N1 cohort500/2,000/6,000/전량은 조건부 미래 표에만 사용하며 운용 확대는 하지 않는다.

이번 Python 계산 결과:

```text
519172472 / 56784 = 9142.935897435897 B/series  # S 가정값. B/date가 아니다
tmp 합계 = 134066679 + 452801817 = 586868496 B
가정: 56,784 series 모두에500 B/date가1일씩 추가 → 28,392,000 B = 27.076721 MiB
같은20일 → 541.534424 MiB, 252일 → 6823.333740 MiB
```

마지막 예시는 민감도 산술이며 실제 성장 예측값이 아니다. W/M/Y도 매일 늘어난다고 가정한 과대조건을 포함한다. 정본 예측 표는 실측 S_g/D_g/b_g와 비교 가능한 완전 snapshot2개 이상으로 교체한다. `growth_B_per_day=(B2−B1)/(t2−t1)`은 schema/format/universe/window 조건이 같을 때만 쓰고 WAL tx 수·신규 date 수를 함께 적는다. 이번에는 근거가 없어 MB/day나 고갈일을 만들지 않는다.

메모리 예측은 파일 크기 배율과 동일시하지 않는다. 100/500MB에서 `P(B)=α+βB`를 구한다면 같은 shape/완주/allocator 조건으로 제한하고 추가 작은 크기에서 잔차를 확인한다. 상한 도달한 censored 값을 fit하지 않는다. 한 회차 commit 수k일 때 현행 논리 write량은 대략 `Σj=1..k B_j`이며 동일 date redo에도 전량 비용이 남는다.

## 3. M1-A 실행 명세

### 3.1 격리·자원·산출물

M1-A는 계측만 한다. SOL은 `git archive` 격리 소스에만 seam/fixture를 구현한다. 현재 worktree의 N13 파일은 변경하지 않는다. 후속 산출물은 runner 원문, revision별 적용 patch/SHA, fixture/build manifest, case JSONL, proc/cgroup log, summary, 실패 사유이며 `docs/jobs/archive/m1-measure-<날짜>/`에 둔다. 이번 r1에서는 만들지 않는다.

```bash
M1_RUN=$(mktemp -d /tmp/m1-measure.XXXXXX)
M1_REV=fb678b006365f4a8fa042840f5e0fd3148e218ad  # 실제 발주에서는 그 지시서의 고정 HEAD
mkdir "$M1_RUN/source"
git archive "$M1_REV" | tar -x -C "$M1_RUN/source"
# 7b211023/full SHA, f2e052f8/full SHA도 각각 별도 archive. checkout하지 않는다.
```

다음 CLI/child/matrix는 **신규 구현 명세**다. 현존하거나 통과했다고 주장하지 않는다. runner는 명시 subcommand가 없으면 실행하지 않는다.

| subcommand | 고정 책임 |
|---|---|
| `inventory` | §2.2 한 번의 읽기 전용 집계 |
| `generate --output DIR --sizes 100000000,500000000 --seed 20260907 --shape series-scale` | §3.2 생성. 기존 output 거부, 1MB smoke 별도 |
| `build --source DIR --output DIR --profile release` | offline 단일 job, cargo JSON에서 executable 포착, source/patch/compiler/lock/binary SHA 기록 |
| `run --binary FILE --fixtures DIR --output DIR --matrix ledger-v1 --repetitions 3 --warm-cycles 20 --limits m1-a-v1` | 아래 사례 직렬 실행. history-v1/joint-v1도 선택 가능 |
| `trace --binary FILE --fixtures DIR --output DIR --case wal-single --size 100000000 --limits m1-a-v1` | 별도 syscall 계측, timing 비교에서 제외 |
| `summarize --input DIR --output FILE` | 원시 JSONL 집계. 사례 부족/unknown을 정상0으로 바꾸지 않음 |

**실험 안전 한계 제안값**이다. 성능 합격값이나 N13 F4 예산이 아니며 Claude가 발주 전에 이 표를 채택한다.

| 처리 | memory.max / memory.high / swap.max | CPU / pids | wall 상한 |
|---|---|---|---|
| 1MB smoke / inventory | 256MiB / 192MiB / 0 | 1 CPU / 64 | smoke30초, inventory120초 |
| generator | 256MiB / 192MiB / 0 | 1 CPU / 64 | 각180초 |
| 100/500MB child: 모든 writer/reader/mock 포함 | 2GiB / 1.5GiB / 0 | 1 CPU / 128 | 단발180초, cold1+warm20 연속 사례1800초 |
| offline build: 측정 밖 | 4GiB / 3GiB / 0 | cargo jobs1, CPUQuota100% / 128 | revision당1800초 |

실험 child는 한 번에1개. child 내부2 writer/2 jobs는 경합 fixture이며 agent 병렬이 아니다. 부모 collector는 별도256MiB 이하. 데이터/로그12GiB, build24GiB, 매 사례 시작 전 disk 여유8GiB 이상. MemAvailable8GiB 미만이면 대형 사례를 시작하지 않는다. 총 run wall4시간 상한, 도달 시 미실행 사례를 열거해 후속 실행으로 넘긴다. 상한 자동 인상 금지. 100MB 단발이 cap/timeout이면 같은 lane의500MB/연속 실행을 시작하지 않는다.

실제 환경에서는 cgroup controllers에 cpu/io/memory/pids 등이 있고 systemd-run/strace/timeout/prlimit/unshare가 있었다. MemAvailable=56,256,140kB, /tmp 여유373,778,059,264B였다. 그러나 **위임받은 cgroup을 생성·제한할 수 있는지는 미검증**이다. 기존 서비스나 부모 cgroup 제한을 변경하지 않는다.

runner는 user transient service로 아래 수치를 설정하고, child를 대기시킨 상태에서 unit의 ControlGroup과 `memory.max/high/swap.max,cpu.max,pids.max`를 readback한 뒤 시작 신호를 보낸다. 설정 불일치면 시작하지 않는다.

```bash
systemd-run --user --wait --pipe --collect --service-type=exec \
  --unit="m1-<unique-case-id>" \
  -p MemoryMax=2147483648 -p MemoryHigh=1610612736 -p MemorySwapMax=0 \
  -p CPUQuota=100% -p TasksMax=128 -p RuntimeMaxSec=180 \
  <격리된 runner-child 및 인자>
```

외부 통신은 접속 실패에 맡기지 않는다. child는 새 network namespace, 외부 interface/route0, 필요한 loopback mock만 둔다. 이 설정이 불가능하면 대형/통합 사례는 실행하지 않는다. env는 PATH, offline toolchain 경로, TZ=UTC, M1/N913 fixture 변수의 허용목록만 넘기고 DATA_ROOT는 새 synthetic root로 고정한다. symlink/운영 root, .env 로드, EngineState::new, 실제 auth/updater/supervisor, 운영 URL을 거부한다. provider/order transport는 deny stub으로 시도수를 세며 **요청 시도만 있어도 실패**다. loopback mock 횟수는 `fixture_requests`로 분리한다.

cgroup이 불가능하면 RLIMIT_AS512MiB/CPU20초, timeout30초로 **1MB 순수 파일 사례만** 수행하고 대형은 미실행으로 보고한다. RLIMIT_AS는 RSS/page cache 제한의 대체물이 아니다. SIGKILL/137만으로 OOM을 단정하지 않고 `memory.events` 전후 차와 종료 이유를 저장한다. child 종료 후 unit이 수거되기 전에 cgroup 마지막 값이 보존되도록 runner 대기/수거 순서를 구현한다.

### 3.2 100/500MB synthetic 생성

크기는 **100,000,000 / 500,000,000 bytes**다. 같은2 series를 업데이트 대상으로 선두에 고정하고 무관한 series 수만 늘린다. 각 series는12 거래일, ASCII 가상 symbol `M1S00000000`, 고정 길이 SHA, 같은 eligibility를 갖는다. 마지막 완전한1 series와 고정 footer만큼 target 초과를 허용하고 실제 bytes/SHA를 manifest에 고정한다. 큰 padding 문자열/공백, 운영 JSON 복제, 실계좌를 가린 복사본은 금지한다.

SOL이 runner에 옮길 생성기 핵심은 다음과 같다. 이번에는 파일을 생성하지 않았다. 한 series만 보유하고 SHA도 stream으로 구한다. stats는 실제 생성량으로 후치한다.

```python
import hashlib, json
from pathlib import Path

DATES = ['20260817','20260818','20260819','20260820','20260821','20260824',
         '20260825','20260826','20260827','20260828','20260831','20260901']
def h(s): return hashlib.sha256(s.encode('ascii')).hexdigest()
def series(i):
    symbol = f'M1S{i:08d}'
    dates = []
    for j, day in enumerate(DATES):
        # 배경 entry는 schema/용량 fixture일 뿐 거래 증거로 사용하지 않는다.
        dates.append(dict(trading_date=day, state='partial', expected=True,
            attempt_count=j % 3, next_retry_at=None, last_error_class=None,
            proof_id=h(f'm1-proof:{i}:{day}'), request_hash=h(f'm1-request:{i}'),
            calendar_proof_id=h(f'm1-calendar:{day}'), observed_rows=1,
            observed_rows_hash=h(f'm1-row:{i}:{day}'), proof_kind='legacy_unattributed'))
    return dict(asset='equity_kr', market='kr', venue='krx', symbol=symbol, timeframe='D',
        eligibility=dict(listing_start_date='20260817', listing_start_proof='synthetic',
            listing_end_date=None, listing_end_proof='synthetic',
            eligibility_start_date='20260817', eligibility_start_proof='synthetic',
            eligibility_end_date=None, eligibility_end_proof='synthetic'),
        store_ref=f'candle-store/krx/D/{symbol}.csv', dates=dates)

def generate(path, target):
    path = Path(path)
    n = 0
    with path.open('xb', buffering=65536) as f:
        f.write(b'{\n  "schema_version": 1,\n  "reconciled_at": "2026-09-01T00:00:00+00:00",\n'
                b'  "window_start": "20260802",\n  "window_end": "20260901",\n'
                b'  "scan_complete": true,\n  "series": [\n')
        while f.tell() < target or n < 2:
            if n: f.write(b',\n')
            body = json.dumps(series(n), ensure_ascii=True, indent=2)
            f.write(('\n'.join('    ' + line for line in body.splitlines())).encode('ascii'))
            n += 1
        stats = dict(files_discovered=n, series_scanned=n, bytes_read=0, entries_written=12*n,
            limits=dict(max_series=100000, max_bytes=8589934592,
                        max_entries=1000000, max_wall_seconds=600))
        f.write(b'\n  ],\n  "stats": ')
        f.write(json.dumps(stats, separators=(',', ':')).encode('ascii'))
        f.write(b'\n}\n')
    with path.open('rb') as f: digest = hashlib.file_digest(f, 'sha256').hexdigest()
    return dict(bytes=path.stat().st_size, sha256=digest, series=n, dates=12*n,
                target_bytes=target, seed=20260907, shape='series-scale')
```

manifest에는 generator SHA/schema/shape/field 최대길이/S/D/분포/실제 bytes/SHA/생성 RSS/HWM/seed/대상 coordinate를 적는다. SHA를 미리 만들어 쓰지 않는다. 작은 fixture는 Rust `SeriesDateLedger` roundtrip, stream inventory의 S/D/size 일치로 형식 호환을 확인한다. 큰 생성본 검사에 전체 heap parse를 쓰지 않는다. JSON metadata 순서는 의미와 무관하지만 첫 Rust write에서 순서/공백이 바뀌므로 cold/warm의 pre/post bytes를 각각 남긴다.

배경 partial entry의 SHA 문자열은 유효 공급자 증거가 아니다. 실제 commit/recovery하는 **대상2좌표**는 현존 `candle_wal::tests::proof_rows`와 `candle_provenance::attribute_with` 방식으로 고정 raw/ProviderProof/EndProof::TrContN/row_content_hash/proof_id/row_hash를 만들고 verify를 통과시킨다. 31개 D row의 범위는2026-08-02~09-01, 시각은 UTC 자정, 종료 ts=1788220800이며 proof 요청 범위도 이 기간에 맞춘다. helper의 현존9/1~9/5 상수를 그대로 복사하지 않는다. 반복은 마지막 동일 날짜 가격만 교대로 바꾸며 proof/hash 생성은 계측 밖이다. cold에서 날짜가 추가될 수 있고 warm은 동일 날짜 교체임을 기록한다.

추가 shape는1MB 기능검사 후 주 matrix가 완주했을 때100/500MB의 projection-single/wal-single만 각3회 측정한다.

- `date-scale`: S 고정, dates 증가. 한 record8MiB 초과는 cap으로 중단한다.
- `skew`: dates90%를 series1%에 집중해 평균만 좋은 shard 설계를 검출한다.
- 실제 분포가 확보되면 별도 `observed-shape`를 추가한다. schema-only 결과를 운영 대표값으로 올리지 않는다.

### 3.3 계측 지점과 로그

`Instant`/CLOCK_MONOTONIC을 공통 축으로 사용한다. event 필드는 `run_id,revision,binary_sha,fixture_sha,case,iteration,pid,tid,coordinate_id,phase,start_ns,end_ns,status`. 동기 projection은 같은 tid의 thread CPU, 전체는 process CPU를 잰다. await를 건너 다른 thread CPU를 빼지 않는다. 겹치는 writer wall의 합을 process 시간이라고 하지 않는다.

```text
queue_wait → coordinate_lock_wait → CSV/proof/validation/preparation
→ canonical_rename+dir_fsync → COMMIT_fsync
→ series_lock_wait → ledger_read → ledger_parse → series_lookup
→ calendar_read_parse → dates_group/mutate → dates_sort → series_sort
→ json_encode_and_write → file_fsync → ledger_rename → dir_fsync
→ projection_drop → settled_fsync → APPLIED_fsync → caller_return
```

현행 serializer는 write와 교차 실행된다. 둘의 wall을 가짜로 배타 분해하지 않는다. Writer wrapper의 write 시간/bytes/calls는 `json_encode_and_write`의 내수로 기록한다. thread CPU의 user/system을 얻지 못하면 unknown으로 두고 총 CPU와 구분한다. CountingReader/Writer는 bytes나 buffering을 바꾸지 않는다. 작은 같은 fixture로 seam on/off 비용을 따로 측정한다.

외부 sampler는50ms마다 `/proc/PID/status`(VmRSS/VmHWM/RssAnon/RssFile), `smaps_rollup`(Pss/Pss_Anon/Pss_File/Anonymous 중 존재 필드), `/proc/PID/io`(rchar/wchar/syscr/syscw/read_bytes/write_bytes), cgroup memory.current/peak/stat/events, memory/io/cpu pressure와 cpu.stat을 수집한다. 모든 실험 자식은 같은 cgroup에 둔다. PID가 사라지기 전 마지막 표본, wait4 rusage를 저장한다. 로그128MiB/case 상한 초과는 계측 누락으로 실패 처리한다. collector I/O는 대상 process에 더하지 않는다.

logical bytes=wrapper, syscall=proc/strace, block I/O=read_bytes/write_bytes, page cache=memory.stat file, heap=allocator로 구분한다. warm rchar가 크고 read_bytes0이면 page cache에서 읽은 것이다. tmp size/생성/rename/unlink, queue 깊이/bytes도 센다.

**allocator 함정**: `R/watch_bot/cycle/metrics_fixture.rs:18~37`에 이미 test 전용 global allocator가 있다. ALLOCATED_BYTES는 누적 alloc/realloc 요청량이며 dealloc에서 줄지 않고 실패 할당도 구분하지 않는다. 이를 resident/peak라고 부르면 안 된다. 제2 `#[global_allocator]` 추가도 불가하다. **격리 archive에서만** 기존 한 allocator를 공통 counter로 바꾸어 성공 alloc/alloc_zeroed, 성공 realloc의 new-old, dealloc을 전 생존기간에 걸쳐 센다. 계측 시작 때 live=0으로 초기화한 뒤 기존 allocation을 해제해 underflow시키지 않는다. allocator 내부 로그/재할당 금지, 실패 alloc/realloc/기존 영역 해제의 작은 회귀를 둔다. N13 본체 수정은 아니다.

`live_peak-live_idle`, drop 후 live, 누적 할당량/횟수, RSS/PSS/HWM은 각각 열을 둔다. peak 시점을 맞추고 pin/queue/input rows 보유를 명시한다. N13 F4의 합산256MiB/단일64MiB는 cache 설계 예산으로만 인용하며 M1 프로세스 한도와 동일시하지 않는다.

### 3.4 사례·명령

`ledger-v1`: revision3 × 크기2 × 아래12사례 = **72 cells**, 각각 독립 process3회. 1MB smoke는 모든 사례1회씩 선행한다. clone/reset은 측정 밖이며 운영 디렉터리를 mount하지 않는다. 연속 사례는 process내 cold1+warm20. cold는 새 process/빈 app cache의 의미, disk cold를 주장하지 않는다. 호스트 page cache를 떨어뜨리지 않는다.

| case | 반복 내 동작 |
|---|---|
| projection-single | 실제 apply_wal_rows1회 |
| projection-seq | 같은1좌표 cold1+warm20 |
| projection-two-same | 같은 좌표2 writer, barrier 시작, 각각21회 |
| projection-two-different | 다른 좌표2 writer, barrier 시작, 각각21회 |
| wal-single | 실제 proof/CSV/PREPARE/rename/COMMIT/projection/APPLIED1회 |
| wal-seq | 같은 좌표 cold1+warm20 |
| wal-two-same | production file_lock→recover/merge/commit으로2 writer 각각21회 |
| wal-two-different | 다른 좌표2 writer 각각21회. CSV는 병행, series lock은 경합 |
| eligibility-kr | listing_validity_hash(root,"kr") cold1+warm20 |
| eligibility-us | 같은 "us". KR fixture에서도 전체 파일을 읽는 대조 |
| recovery-applied | 준비 단계에서 APPLIED 완료. 측정은recover_all1회, canonical/evidence 검증 유지, projection0회 |
| recovery-pending | COMMIT까지 준비, APPLIED 없음. recover_all1회에 projection1회, 두 번째 복구는 동일 결과 |

저수준 commit을 caller lock 없이 같은 좌표에서 병렬 호출하는 것은 정상 경합 검증이 아니다. 실제 thread2개/barrier로 중첩을 보장한다. current-thread tokio에서 동기함수를 join한 것만으로 경합을 측정했다고 하지 않는다. 같은 좌표 순서/최종 가격, 다른 좌표의 양쪽 date 보존을 assert한다.

`history-v1`: 1MB ledger 고정, WAL0회, 실제 history loader/forming/evaluation/delta 경로를 offline fixture로 호출한다. 기존 `n913_baseline_capture`는 현재 시각 의존/1job/loopback mock이므로 그대로는 요구조건을 충족하지 않는다. archive 전용 clock/rows/session seam을 사용한다.

- 기본6사례:50/100/200 symbols ×1/2 jobs, UN, 폐장.
- 축 추가2사례:100 symbols·1job·폐장의 J/NX. UN은 위와 중복하지 않는다.
- 시간 추가2사례:100 symbols·1job·UN의 opening/transition.
- 합계10사례 ×3revision, 각각3process, cold1+warm20. history rows120개/좌표, 가격/날짜/delta 입력/mock 지연 고정.
- 폐장=2026-09-07T20:10:00+09:00. opening=같은 날08:50/09:00/09:05, transition=15:19:59/15:20:00/15:30:00을 반복하고 시각별 결과를 분리한다. fixture의 날짜·창은 현행 계약 JSON과 synthetic calendar에서 만든다. production 시간표를 새로 정의하지 않는다. US/DST는 별도 기능 회귀로 검사한다.

`joint-v1`:100 symbols·2jobs·UN·opening의 history-only를 기준으로, 동일 입력/deadline에 각각 (1)100MB WAL-seq (2)500MB WAL-seq (3)500MB eligibility-seq만 추가한다. 기준 포함4사례 ×3revision ×3process, cold1+warm20. 별 lane의 원장 작업과 실제 평가를 같은 monotonic 축에 맞춘다. 여러 요인을 한꺼번에 바꾸지 않는다. history-only가 무관한 대형 원장을 읽지 않는지 counter로 확인한다.

```bash
python3 scripts/m1-ledger-bench.py generate --output "$M1_RUN/fixtures" \
  --sizes 100000000,500000000 --seed 20260907 --shape series-scale
python3 scripts/m1-ledger-bench.py build --source "$M1_RUN/source" \
  --output "$M1_RUN/build" --profile release
python3 scripts/m1-ledger-bench.py run --binary "$M1_TEST_BIN" \
  --fixtures "$M1_RUN/fixtures" --output "$M1_RUN/ledger" \
  --matrix ledger-v1 --repetitions 3 --warm-cycles 20 --limits m1-a-v1
python3 scripts/m1-ledger-bench.py summarize --input "$M1_RUN/ledger" \
  --output "$M1_RUN/ledger-summary.json"
```

build 내부는 아래로 고정한다. cargo executable JSON을 읽고 `--list`로 child 이름을 확인한다. 모호한 glob/낡은 target 사용 금지.

```bash
cd "$M1_RUN/source/apps/open-trading-api/core-engine-rust"
CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$M1_RUN/target" \
  cargo test --offline --locked --release --no-run --message-format=json
"$M1_TEST_BIN" --exact data_integrity_ledger::m1_bench::m1_projection_child \
  --ignored --nocapture --test-threads=1
```

`M1_TEST_BIN`은 build manifest의 실제 executable에서 설정한다. `M1_CHILD_CONFIG` 절대경로만 자식에 전달하고 모든 사례/좌표/phase 설정을 그 JSON에서 읽는다. binary/config/fixture SHA를 함께 묶는다. 비교 revision에 같은 seam을 적용할 수 없으면 의미 차이를 보고하고 서로 다른 처리로 같은 조건인 척하지 않는다. 0 tests는 실패다.

`trace` subcommand는 별도 run으로 `strace -f -c -e trace=read,write,readv,writev,pread64,pwrite64,openat,close,fsync,fdatasync,rename,renameat,renameat2,unlink,unlinkat`를 쓴다. 필요 fd/path 추적은 synthetic만 대상으로 buffer 출력 최소화. strace/계측 오버헤드를 성능 본표에 섞지 않는다.

## 4. 판정식 — 실험의 주원인과 과거 사고를 구분한다

아래는 결과를 보기 전에 Claude가 채택할 **판정 기준 제안**이다. 이번 실측 성능값이 아니다.

### 4.1 집계

- warm20/process,3process를 따로 표시하고 같은 조건60표본의 p50/p95도 표시한다. nearest-rank=`sorted[ceil(p*n)-1]`. cold는3값/중앙값만, p95를 내지 않는다. timeout/OOM은 censored로 앞에 표시하고 성공 표본에서 조용히 버리지 않는다.
- T_total=시작→return, T_proj=series lock 취득→projection drop, W_lock=대기. 단계 p95를 더해 total p95로 쓰지 않는다.
- miss=`finish_monotonic > scheduled_deadline`. joint fixture interval=5초, miss 수/시작 지연/실행시간을 기록하며 운영 interval과 다른 실험 조건임을 밝힌다.
- P_anon=`max(Pss_Anon)−idle_Pss_Anon`, P_live=`max(live_alloc)−idle_live`, P_cgroup=`max(memory.current)−idle`. Pss_Anon이 없으면 Anonymous/RssAnon 대체 열을 두고 같은 지표끼리만 비교한다.

### 4.2 전량 증폭·기여 판정

**H0: 전량 read/rewrite.** 한 좌표 변경 시 `read_ledger/B_before`와 `write_ledger/B_after`가 각각[0.98,1.02],100→500 비율[4,6], wrapper/trace가 일치하면 실행 경로에서 확정한다. 코드의 구조는 이미 확정됐고 실험은 도달/횟수를 확인한다. warm block read0은 H0 기각 사유가 아니다.

**합성 조건에서 CPU 지배:** 각 process의 `Σ projection CPU / Σ WAL total CPU >=0.60`이며 standalone/phase trace 양쪽에서 원장 단계에 증가분이 집중된다. 작은 write 다수의 system CPU는 포함하고 fsync 대기는 CPU에 더하지 않는다.

**합성 조건에서 메모리 지배:** peak가 원장 read/parse/mutate/write 구간에 있고, projection-only의 anonymous/live 증가가 전체 WAL peak 증가의60% 이상이며100→500에서 재현 가능한 양의 증가가 있다. live는 작은데 file cache만 큰 경우 heap 지배는 불성립이다.3회 중1회만 성립하면 불안정/보류한다. 동시 생존 allocation의 귀속이 불명확하면 비율을 억지로 만들지 않는다.

**worker 지연 주원인:** joint-with-WAL의 cycle p95가 history-only의1.20배 이상, miss율은10%p 이상 증가하고, 해당 회차의 시작 지연/정지 구간과 lock wait/동기 projection이 겹친다. eligibility-only/history-only에도 같은 현상이 있는지 제시하여 WAL에만 귀속하지 않는다.

**1순위 유지/강화:** H0 성립 + 사고 증상에 해당하는 CPU/메모리 지배 + joint 지연 대응. 모두 성립하면 “이 합성 조건에서는 원장 경로가 주원인”으로 판정한다.

**실험상 1순위 기각:**100/500 양쪽 완주,3회 모두 CPU/메모리 기여 각20% 미만, joint p95 증가10% 미만, miss 증가5%p 미만이고 다른 history/CSV/eligibility lane이60% 이상을 설명한다. 다른 규모나 과거 사고의 모든 조건까지 기각하는 것은 아니다. 중간은 보조 요인, cap/미관측/대표성 부족/지표 모순은 미확정이다.

**buffered-write 보조 실험**은100MB/1좌표/3단발로 archive에서만 허용한다. BufWriter64KiB→flush→동일 fsync/rename 순서, syscw/CPU/wall을 비교한다. 여전히 전량 I/O이므로 단독 M1-B 합격이 아니다. M1-A의 명시 허용 seam이며 운영 수정은 아니다.

### 4.3 leak·사고 판정

동일 날짜 교체 seq에서 WAL/fixture/object 성장분을 분리하고 warm5~20의 drop 후 live 경향을 잰다. `live_after20−live_after5 > max(16MiB,idle_live×0.05)`가3회 같은 방향이고 owner를 특정하면 retained 증가 후보. RSS만 높고 live가 돌아오면 allocator 보유/fragmentation 가능성을 남긴다. 이 조건이 나온 경우만 같은 상한으로40회 후속 run을 한다. leak 확정에는 생존 allocation의 소유자 설명이 필요하다.

**08:56 실제 사고 확정**에는 당시 process/cgroup/revision/진행 WAL/phase와 RSS/PSS/CPU의 시간 대응, kernel OOM 또는 oomd/exit 증거가 필요하다. 합성2GiB 제한에서 OOM한 것만으로 과거4.6GB 사고를 확정하지 않는다.

이번 실행:

```bash
journalctl -k --since '2026-09-06 23:45:00 UTC' --until '2026-09-07 00:10:00 UTC' \
  --grep='oom|Out of memory|Killed process|core-engine' --no-pager -o short-iso
```

출력은 `2026-09-07T09:01:39+09:00 ... Listening on systemd-oomd.socket ...` 한 줄이었다. OOM kill 증거는 얻지 못했다. 로그 부재는 OOM 부재 증거도 아니다. M1-A는 기여도 표와 미확정 사유까지로 종결할 수 있으나 사고 원인 확정으로 보고하지 않는다.

## 5. 잔여 tmp 두 개의 규약

**이번은 stat/read 시도뿐이며 rename/delete/복원은 없다.** 이름의 ns는134MB가2026-09-05T20:04:04.970638Z,452MB가2026-09-06T23:59:07.698956Z다. 후자의 mtime은00:01:12Z이며08:56KST=23:56Z와 같지 않다. 이름/mtime은 생성/최종 쓰기 시각 후보일 뿐 사고 process 증명이 아니다.

`write_json_durable`은 serialize/write/sync 실패 때 tmp를 남길 수 있고 rename 실패 때만 remove를 시도한다. crash/disk full/권한/복수 process 모두 후보이며 OOM 잔여물로 단정하지 않는다.

후속 M1-B의 운영 작업지시서에 넣을 순서:

1. exact basename/dev/inode/size/mtime/ctime/uid/gid/mode, bounded stream SHA와 JSON 완결성을 manifest에 남긴다. wildcard 삭제 금지. 읽기 권한이 없으면 보존하고 해당 항목을 보고한다.
2. service/host/process writer owner를 확정하고 전체 writer quiesce와 OS 단일 소유 lock을 확보한다. lsof/fuser만, 일정 시간 크기 불변만으로 배타성을 증명하지 않는다. 다른 권한의 process가 안 보일 수 있다.
3. canonical/WAL/evidence 정합을 먼저 확인한다. 이 tmp는 PREPARE가 지목한 CSV tmp가 아니라 **series projection tmp**라 tx/new_sha에 묶여 있지 않다. 완전 JSON/최신 mtime이어도 자동 승격하지 않는다. 복구는 canonical CSV+WAL redo이며 tmp는 진단 자료다.
4. 확인한 두 inode만 같은 filesystem의 `candle-ingestion/quarantine/m1-<run-id>/`로 고유 rename하고 양쪽 dir fsync. 직전 stat 변경은 그 파일 중단. cross-device면 copy-delete로 임의 전환하지 않는다. symlink/owner 미상/활성 writer가 있으면 격리도 하지 않는다.
5. 격리는 disk를 해제하지 않는다.586,868,496B를 이관 공간 계산에 계속 포함한다. 삭제는 별도 명시 대상/보존 판정이 있는 cleanup 작업에서만 한다. 이번에는 삭제 권한/보존 기간을 추정하지 않는다.
6. 새 writer/compactor/migrator tmp에는 format/generation/owner/tx 식별을 둔다. 정상 error는 자기 tmp만 닫고, 미공개이면 RAII 정리한다. publish 후 dir fsync 실패는 durability 불명이며 새 canonical을 지우지 않는다. 시작 시 전체 tmp 탐색은 O(WAL)을 깨므로 별도 bounded GC로 둔다.

## 6. M1-B 네 후보의 판정

“증분·분할·mmap/streaming·reader-first”를 배타적인 저장 엔진4개로 취급하는 데 반대한다.4번은 공통 전환 축이며1/2/3 모두에 필요하다.

| 후보 | 채택 조건 | 기각/제한 조건 |
|---|---|---|
| B1 증분 log+checkpoint | bounded framing/checksum, tx/좌표 순서, index/segment 상한, tail replay 상한, checkpoint publish/GC 내구성, 변경량 의존 I/O | 무한 append/전체 log startup replay/전 원장 상주 index/APPLIED 선행/압축 비용 은폐는 기각. 기존 WAL이 redo 근거, 새 log는 N1 projection의 저장 표현 |
| B2 coordinate shard+manifest | 좌표 hash key, immutable generation, 지역 manifest/영속 tree로 root 갱신량 제한. 최대 shard의 date-scale/skew도 합격 | 매 commit 전체 manifest rewrite면 재발. 거대1좌표가 상한을 넘으면 date partition/index 필요. inode/metadata I/O도 예산화 |
| B3 mmap/streaming monolith | bounded visitor/serializer는 migration/import/checkpoint에 활용. mmap의 file PSS/fault/dirty page까지 측정 | mmap→일반 serde Vec면 heap 존속. streaming 전량 rewrite는 O(B) hot I/O가 남아 단독 저장 해법으로 기각 |
| B4 reader-first dual-read | reader/writer/bootstrap 전수 목록, old/new dual-read→검증 migration→new writer, rollback/generation 보장 | 단독 저장 방식으로 채택 불가. dual-write/매 read 전량 검증을 정당화하지 않음 |

비교 순서는 B2/B1의 동일 baseline 계측, B3은 유계 변환 보조, B4는 공통 필수로 권고한다. 이번에 B1/B2를 선택하지 않는다. 새 DB/의존성을 추가하려면 후보 근거/offline 조달/장애·backup·format 계약을 Claude에 반환하고 범위를 먼저 고정한다.

M1-A 뒤 Claude가 수치를 채택하여 고정할 표다. 빈칸 그대로 M1-B를 발주하지 않는다.

| 항목 | 고정할 수치/판정 |
|---|---|
| peak | `R_idle+B_cache+Q_peak+T_peak+allocator_margin+R_other <= R_limit`, 공유 중복 없음, pin/예약 포함. R_limit은 실측 후 채택하며 F4 256MiB를 대입하지 않음 |
| 한 좌표 hot 갱신 | read<=R_coord_cap, write<=W_coord_cap, 동일 변경량에서 `X_500<=X_100+C_fixed`. C_fixed는 index 깊이 등 근거 포함. 무관한 전체 series scan/write0을 trace로 확인 |
| latency/lock | commit p95/series lock p95의 ms 한계. matched baseline 개선율도 보이되 느린 기준 이하만으로 합격시키지 않음 |
| queue/tmp | active writer 수, 대기 수/bytes, pin 세대 수/bytes, tmp bytes/최대 세대. 도달 시 backpressure/기한, 무한 retry 금지 |
| checkpoint/compaction | log bytes/record/age trigger hard cap, 1회 I/O/peak/wall/CPU, foreground 우선순위/배타성, disk 여유. 평균에 숨기지 않고 발생 회차 따로 표시 |
| startup | WAL0/1/3에서 무관 CSV open0, projection도 필요한 shard/index 외 read0. 전체 series 이관/전체 log replay를 startup에 넣지 않음 |
| disk/rollback | `free>=new_generation_upper+active_log_upper+max_tmp+rollback_extra+reserve`. 기존 원장/세대의 실제 점유 포함. 불충족 시 미commit 작업 거부·last-good 보존 |

수치/측정이 없는 항목은 완료가 아니다. 기능/proof/coverage 불변식을 풀어 숫자를 맞춘 후보는 모두 탈락한다.

## 7. A-3 불변식과 reader-first 순서

### 7.1 반드시 보존할 계약

1. **CSV rename이 유일 논리 commit point**, 이어지는 parent fsync가 durable 경계다. proof→CSV sync→PREPARE sync→rename+dir sync→COMMIT sync→projection sync→settled/APPLIED를 유지한다. rename 이후 실패를 미commit으로 보고하지 않는다.
2. M1-B 결과를 `NotCommitted(error)` / `Committed{rows,projection:Applied|Pending{tx_id,reason}}` 상당으로 명문화한다. 현행 `Result<usize>`를 소비하는 caller 전체를 열거하며 성공 coverage는Applied 뒤다. pending을 성공 coverage나 무조건 재fetch로 바꾸지 않는다. M1-A는 관측만 한다.
3. recover_file의 projection I/O 실패도 상위 isolate로 흐르고 isolate도 projection을 부른다. ENOSPC/EIO와 canonical/proof 손상을 모두 recovery_conflict로 만들면 회복을 막는다. M1-B는 storage-unavailable/pending과 evidence-conflict를 분리한다. APPLIED를 먼저 써서 우회하지 않는다.
4. 논리 등가 대상은 모든 identity/eligibility/store_ref와 dates의 state/expected/attempt_count/next_retry_at/last_error_class/proof_id/request_hash/calendar_proof_id/observed_rows/hash/proof_kind다. 순서만 정규화한다. error 갱신, 입력에 없는 잔존 날짜, 빈 eligibility도 임의 보정하지 않는다. unknown schema/중복 key는 migration 중단.
5. D/W/M/Y는 UTC 날짜, 분봉은 시장 zone. 같은 날짜 redo에서 attempt를 늘리지 않는다. NXT/calendar_key legacy 계약/provider raw/CSV hash/no_trade/partial 의미를 M1에서 바꾸지 않는다. 기존 의미 결함은 별도 소유 계획에 보고한다.
6. 단일 process writer 소유를 OS lock으로 보장하고 같은 좌표는 기존 file lock을 따른다. reconcile/import가 옛 snapshot으로 새 WAL을 덮지 않는다. lock 순서는 `store ownership→coordinate→projection/manifest publication`, 역순으로 CSV lock을 기다리는 reconcile 금지. reader는 불변 세대를 읽는다.
7. snapshot은 generation/root hash/schema/필요 contract identity를 갖는다. 같은 generation의 다른 내용, 혼합 세대, reader 보유 shard의 조기GC 금지. pin은 예산에 포함. hash는 길이 구분/domain을 정의하고 순환 참조를 만들지 않는다. 매 read 전체 hash를 다시 계산하지 않는다.
8. 새 원장도 N1 projection 하나다. WAL/CSV/evidence가 redo 근거이며 APPLIED는 검증 생략이나 유실 projection 복구 증명이 아니다. 새 manifest 손상 때 구 monolith로 조용히 fallback하여 stale coverage를 반환하지 않고 unavailable로 둔다.

### 7.2 전환 절차

| 순서 | 작업·공개 상태 | 실패 시 |
|---|---|---|
| 0 | reader/writer/backup/bootstrap 목록, format ID/root marker, old/new checksum, ownership lock, cutover generation G 고정 | 누락/미지 schema면 중단 |
| 1 | **READ={old,new},WRITE=old**를 모든 reader에 배치. listing_validity_hash와 bootstrap 검사도 포함 | 미지원 reader가 있으면 writer 전환 금지 |
| 2 | 전체 writer quiesce, OS 소유 lock. old CSV/WAL/projection의 pending을 old 방식으로 유한 예산 내 정리, epoch G fingerprint 고정 | old redo도 cap이면 bounded importer+pending redo 별도 설계를 Claude에 반환 |
| 3 | 비공개 new generation으로 bounded import. source fingerprint/완전 record offset/출력 segment SHA/완료 범위를 checkpoint fsync | 변경·절단·용량·권한 오류면 old active 유지. 완전 record 경계/같은 generation 검증 후 재개 |
| 4 | 같은 old snapshot의 stream 논리 digest와 new digest/S/D/상태/eligibility hash 비교 | 불일치면 미공개. 실패 candidate만 자기 세대 단위 격리 |
| 5 | new root/manifest sync→active marker atomic 전환+dir sync→**WRITE=new**. old writer 재개 금지, old 원장은 읽기 전용 rollback 보존 | publish 전 old, publish 후 sync 실패는 상태 불명으로 재독/복구. 양쪽에 쓰지 않음 |
| 6 | restart는 new active marker/유계 metadata와 필요한 WAL 좌표만 읽고 redo | marker/shard 손상은 unavailable. old 파일 존재만으로 ready 선언 금지 |
| 7 | 모든 pin/rollback 조건이 끝난 old 세대만 별도 GC. N13 F1/F3와 CSV commit generation 유지 | 미확인 pin을 해제된 것으로 보지 않음 |

**구 writer downgrade 함정:** 현재 apply_wal_rows에는 strict schema 거부가 없다. new 데이터를 old path에 두고 구 writer가 거부할 것이라 기대하지 않는다. 새 형식은 별도 namespace+active marker, 단계1의 old-writer 호환판에도 new-active write 거부를 둔다. 더 오래된 바이너리는 운영 절차의 owner/버전 확인으로 기동 금지한다.

**APPLIED와 rollback:** G 이전 projection 전부를 migration이 포함했음을 검증하고 G 이후 WAL tx와 새 세대의 durable 대응을 남긴다. 새 writer가 한 번이라도 CSV commit한 뒤 old snapshot만 복원하면 APPLIED된 새 tx가 old projection에서 빠진다. rollback은 quiesce→최신 new의 bounded reverse-export→논리 검증→old reader artifact 전환으로 한다. 또는 G 이후 모든 tx를 보존하고 APPLIED와 무관하게 canonical/proof 검증 후 old projection에 재투영하는 전용 절차가 필요하다. replay 범위를 잃었으면 rollback 불가, forward recovery로 전환한다. 일반 startup에 전체 WAL 강제 재투영을 넣지 않는다.

초기 reconcile API는 현재 전체 `SeriesDateLedger` Vec를 반환한다. 저장 방식만 바꾸고 caller가 그 Vec를 계속 요구하면 peak가 남는다. 필요한 최소 API/caller 변경을 명시하고 last-good/실패 기록을 보존한다. 최초 이관만 무제한 heap을 허용하지 않는다.

## 8. 검증 명령과 완료물

다음은 **미래 SOL 검증**, 이번 미실행이다. archive/offline/synthetic에서 수행하며 M1-A seam 검증, M1-B 저장 검증, 최종 통합을 구분한다.

```bash
cd "$M1_RUN/source/apps/open-trading-api/core-engine-rust"
CARGO_NET_OFFLINE=true cargo test --offline --locked candle_wal::tests -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked data_integrity_ledger::tests -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked scheduled_candidates_do_not_hide_holiday_boundaries -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked cold_boundary_covers_every_member_independently_of_the_daily_slice -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked m1_ledger_ -- --test-threads=1
```

`candle_due.rs`에는 현재 직접 test가 아니라 `#[cfg(test)] fixtures`가 있으므로 `cargo test candle_due::`의 0개 통과를 검증으로 세지 않는다. 위 두 현존 consumer 회귀와 신규 m1_ledger reader 테스트를 사용한다. 추가 함정: `candle_due::fixtures::write_ledgers`(:259~302)는 `{"series":[identity,eligibility]}`만 쓰고 top-level schema/stats/dates를 생략한다. 새 reader의 완전 스키마 검사가 기존 N7 테스트를 깨뜨리면 **fixture를 정식 스키마로 갱신**한다. production reader의 검사를 느슨하게 만들어 맞추지 않는다. 이 helper는 series-date-ledger 경로를 덮어쓰므로 대형 fixture 생성 뒤 setup에서 호출하지 않으며, setup 종료 후 fixture SHA/bytes 재확인을 필수로 한다.

신규 `m1_ledger_*` 필수: 전field old/new 등가, 같은 날짜 redo, error 후 부분 갱신, unknown schema/중복, 같은/다른 좌표 writer, reconcile 경합, multiprocess owner 거부, reader pin 중 publish/GC, PREPARE/rename/COMMIT/projection/settled/APPLIED별 kill, file/dir fsync 실패, short-write/ENOSPC/EACCES, log tail/중간 손상, manifest/shard 불일치, migration 중단/재개/입력 교체, 전환 전후 kill, 새 commit 후 rollback, startup 전량scan0, cap 때 last-good 보존. 기존6단계 crash만으로 새 manifest/GC를 검증했다고 하지 않는다.

현존 `scripts/test-core-startup-recovery.py`는 순수 recover child 외에 **실제 main server를 띄워 loopback HTTP readiness를 읽는다.** cargo test --no-run도 offline/locked 인자를 명시하지 않는다. 그대로 통신0 유닛이라고 부르지 않는다. M1-A는 순수 child 부분을 archive runner에 옮겨 CSV10,000/WAL좌표0,1,3/readonly opens0,1,3/unrelated0을 먼저 검증한다. M1-B 최종은 외부 경로 없는 network namespace/synthetic DATA_ROOT/deny transport/CARGO_NET_OFFLINE=true에서 main까지 검증하고 다른 listener/worker 시도를 기록한다.

```bash
# namespace/deny transport가 준비된 격리 repo root에서
CARGO_NET_OFFLINE=true python3 scripts/test-core-startup-recovery.py
./scripts/validate-all.sh --full
./scripts/tz-matrix-test.sh all --strict
```

full/strict의 실제 내용이 네트워크/fixture 제한과 양립하는지 먼저 읽는다. 접속 필요 check는 임의 활성화하지 않고 미실행 사유/대체 로컬 검증을 남긴다. 생성물 직접 수정 금지. M1-B가 날짜를 재encode하므로 strict TZ를 생략하지 않는다.

M1-A 완료 보고에는 계획/실행/성공/censored/미실행 cell 수, full SHA/binary/compiler/profile/patch SHA, fixture bytes/S/D/SHA, 제한 설정/readback,3반복 원시 로그/집계 명령, phase/CPU/heap/PSS/I/O/lock/cycle miss/CSV opens/queue/tmp/delta 표, transport attempts0, 사고 미확정 부분을 넣는다. delta replay/compact가 발생하지 않은 사례는 `not_exercised`로 적고0회 성공 검증으로 세지 않는다. M1-A 완료는 M1-B 자동 착수나 운영 수리 완료가 아니다.

## 9. 명시 제외와 SOL 예외

제외: N13 U1~U10/F1~F4 production 변경, 프론트/DTO/주문 인증/보호청산/브로커TR 변경, N9-12/7b·N10·운영 universe 확대, 실주문·키움·LS/KIS 등 실제 전송, 외부 네트워크, 운영519MB 원장의 스트레스/전량 heap parse/편집/삭제, 잔여tmp 자동 복원/일괄 삭제, 운영CSV 손수정, 전체series 재수집, N1 calendar/provider raw/cutover 형식 변경, compose/env/image/latest/배포 변경. M1-B의 최소 candle_due reader/원장 bootstrap/WAL 결과·세대 변경은 정본에 범위를 명시한 뒤 수행하며 N13 기능을 편승 구현하지 않는다.

| SOL 예외 | 계획 안의 대응 / Claude에게 반환할 것 |
|---|---|
| 발주HEAD 불일치 | 즉시 중단·경로/계약 차이 보고. HEAD가 같고 다른 표면 N13 dirty만 있으면 보존하며 archive 작업 가능 |
| 본문 permission denied | chmod/sudo 설정/컨테나 변경으로 우회하지 않음. metadata와 bounded inventory 전달, schema-only 계측 지속·대표성 미확인 |
| 56,784 단위 또는 S/D 차이 | 실측 우선, 계수 재계산. 과거 입력을 같은 의미로 조용히 바꾸지 않음 |
| cgroup/namespace/events 불가 | 1MB 순수파일만, large/joint 미실행. 제한 완화 금지 |
| offline dependency/toolchain 없음 | download 금지, 부족한 crate/tool/버전 보고, 가능한 읽기/작은 검증까지 수행 |
| 역사 revision seam 적용 실패 | 앵커/의미 차이 보고, 비슷한 다른 처리로 비교 완료를 만들지 않음 |
| global allocator 충돌 | archive의 기존 하나로 통합. live 계측 불가면 unknown, PSS를 heap으로 위장하지 않음 |
| 100MB cap/timeout 또는 host 여유 부족 | 종료 로그 보존, 같은 lane500MB/연속 중단. 미완료 결과 보간 금지 |
| synthetic raw/proof 검사 실패 | 현존 attribute/verify helper로 고침. skip toggle/가짜 complete 금지 |
| 동기 join이라 경합 없음 | barrier+2thread 중첩/대기 측정. production lock 제거 금지 |
| stale metadata/window 밖 dates | 기록·보존. retention/prune을 편승 변경하지 않음 |
| tmp owner/활성 writer 미상 | exact inode 보고·보존. 시각/크기만으로 삭제/승격 금지 |
| rename 뒤 오류/projection 실패 | CSV commit와 pending 분리. 증거 손상과 용량/권한 오류 구분 |
| migration source 변경/unknown/중복/record cap | last-good 유지·후보 미공개. 안전한 checkpoint 재개조건 없으면 보고 |
| old 방식 초기 redo도 예산 초과 | bounded import+pending redo 설계를 반박으로 반환 |
| old writer가 new-active 접근 | owner/version gate로 거부, dual-write 금지 |
| 새 commit 뒤 old snapshot rollback | reverse-export/replay 미명세면 중단. 데이터 유실 예와 forward recovery 제시 |
| 기존 coverage/eligibility/hash 의미 결함 | 재현·영향을 별도 소유 계획으로 보고, 저장 최적화로 의미를 바꾸지 않음 |
| 기존 write_ledgers fixture의 불완전 스키마 | test factory를 정식 old/new fixture로 갱신. production 검증 완화 금지, 대형 fixture 덮어쓰기 여부를 SHA로 검출 |
| N13 F3의 WAL/reader와 겹침 | Claude에게 순서/정본 조정 요청, 최신 generation 변경 보존 |
| 계측이 원장 주원인을 지지하지 않음 | 결과 채택·후보 순위 하향, 다른 lane 근거와 후속 검증 제시 |
| 검증 실패/0 tests/미실행 | 그대로 기록. 성공으로 바꾸지 않으며 수리·재시험 범위를 구체화 |

Claude가 이 수정 문안을 항목별 채택한다. **운영 본문 미검증, M1-A 자원/판정표, post-commit 결과, migration/rollback/APPLIED 결합**을 비워 둔 채 이견0으로 만들지 않는다. 현재 결론은 전량 갱신의 구조 근거는 확인됐고 사고 인과는 미확정이며, SOL 계측과 후속 저장 방식 판정의 경계를 구체화했다는 것이다.


## 6. (r2 로 닫힘 — 기록용)
- r1 이 지적한 빈칸: M1-A 자원/판정표의 수치 확정(§4 실측으로 채움 — r2 에서 대조), post-commit 결과·migration/rollback/APPLIED 결합(§7), 운영 본문 미검증 항목(이제 §4 로 해소).
- 기준 해시 게이트 명령·첫 SOL(M1-A) 발주 지시서 완성 문안·착수 표식 `M1_STAGE_A_READY`.


---
## 7. 반박 r2 채택 본문 (§2~§8 원문 — §5 와 충돌하면 §7 이 우선)

M1_STAGE_A_READY: r2-adopted
M1_BASE_HEAD: 558de4c63bd26ca3f1ec7be8dd2689c0953a9ac7
M1_R2_SHA256: 43e92f2b9f667d3b2ad12ba8470adc830529690b98a691db60768eaecfcbe83d

> (위 세 줄 = §10 착수 게이트 표식, Claude 2026-09-07 12:5x. 기준 HEAD 는 N13 1단계 커밋 558de4c6.)
> (Claude 2026-09-07 11:4x — M1-A 첫 SOL 발주 표식. 발주 시점은 사용자 결정 (가): N13 1단계 SOL 종료 직후. 코드 변경은 계측 도구 신설·archive 사본에 한정, 운영 코드·원장·배포 무변경.)

### 7.2 실측치로 확정할 수 있는 성장식과 확정할 수 없는 계수

#### 7.2.1 입력의 출처·단위

v2 §4는 **Claude가 root 경유로 집계하여 전달한 운영 관측**이다. 이번 agent의 운영 본문 실측이라고 쓰지 않는다. 원문 snapshot SHA/집계 프로그램/전체 histogram은 제공되지 않았다. 이 요약을 합성 입력의 기준으로 채택하되 완전한 운영 분포를 복원했다고 주장하지 않는다.

| 항목 | 채택값 / 함의 |
|---|---|
| pretty JSON B₀ | 519,172,472 B = 495.121452 MiB |
| S₀ / D₀ | 56,784 series / 744,830 date entries; D/S = **13.116899127** |
| compact series 직렬화 합 C₀ | 408,435,707 B; top-level까지 포함한 compact 파일 크기는 아님 |
| compact series record p50 / p90 / max | 2,639 / 12,273 / 1,603,533 B; max = 1.529248238 MiB |
| series당 dates 중앙 / 최대 | 4 / 3,942. 균등 12일 fixture만으로 긴 꼬리를 대표할 수 없음 |
| date entry p50 | 587 B. **평균·pretty 평균·최대가 아님** |
| 날짜 범위 / distinct | 20110103~20260904 / 3,953. 20260806~20260905 window가 retention 상한이 아님 |
| state 합 | retry 232,703 + complete 227,024 + partial 283,209 + terminal 1,894 = **744,830** |
| 알려진 S 층 | US D/W/M = 12,104/12,094/12,008; KR D/W/1m/M = 5,376/5,293/4,921/4,880; 합 56,676, 미분해 나머지 **108** |
| 과거 stats / 현재 D 차 | 744,830 − 558,549 = **186,281** (+33.350879%/과거 entries_written) |
| 잔여 tmp 합 | 134,066,679 + 452,801,817 = **586,868,496 B**; 정본 포함 기존 논리 bytes **1,106,040,968 B** |

`entries_written`은 9/5 reconcile 통계이고 WAL이 갱신하지 않는다. 현재 D와의 차이는 **누적 순증 추정치**이며 정확히 48시간의 동일 schema/snapshot 차이라는 증거는 없다. WAL만의 귀속, 날짜당 생성률, 용량 고갈일은 미확정이다. 날짜 3,953개는 기존 자료의 distinct 개수이지 미래 거래일 calendar가 아니다.

#### 7.2.2 확정 산술·조건부 표

정확한 식은 r1 §2.3을 유지한다.

```text
B(t) = H(t) + Σg [a_g(t) S_g(t) + b_g(t) D_g(t)] + ε(t)
ΔD_c = |incoming_dates_c − existing_dates_c|      # 성공 WAL projection
ΔB ≈ ΔH + Σg [a_g ΔS_g + b_g ΔD_g + S_g Δa_g + D_g Δb_g]
B₀/S₀ = 9,142.935897436 B/series
C₀/S₀ = 7,192.795629050 B/series
B₀/D₀ = 697.034856276 B/date（series 고정부까지 나눈 상각값）
C₀/D₀ = 548.360977673 B/date（같은 한계）
B₀−C₀ = 110,736,765 B; B₀/C₀ = 1.271124104
```

마지막 차이/배율에는 pretty 공백뿐 아니라 top-level/구분자 차이가 포함된다. 모든 date에 일괄 1.271124104를 곱하는 변환계수로 쓰지 않는다. **587×744,830=437,215,210 B가 compact series 전체 합보다 28,779,503 B 크다.** 따라서 `b=587`을 compact 평균으로 놓고 양의 series 고정부 a를 역산하는 안은 산술상 기각한다. 평균 a/b는 snapshot의 원문 byte 귀속 집계가 있어야 식별된다.

아래는 실제 성장 예측이 아닌 **고정된 민감도 입력**이다. 첫 열은 신규 date 수, 587열은 중앙 크기로 치환한 가상 추가량, 697.034856열은 현재 고정부 배분까지 유지하는 가상 추가량이다. 두 열은 신뢰구간/하한·상한이 아니다. 실제 평균은 이 구간 밖일 수 있다.

| 조건 | 가상 ΔD | 587×ΔD B | (B₀/D₀)×ΔD B, 반올림 |
|---|---:|---:|---:|
| 모든 기존 series에 새 bucket 하나 | 56,784 | 33,332,208 | 39,580,427 |
| 과거 stats 차이와 같은 추가분 | 186,281 | 109,346,947 | 129,844,350 |
| 알려진 D/1m 축 22,401개에 새 날짜 하나 | 22,401 | 13,149,387 | 15,614,278 |
| 위 축에 새 날짜 20개 | 448,020 | 262,987,740 | 312,285,556 |
| 위 축에 새 날짜 252개 | 5,645,052 | 3,313,645,524 | 3,934,798,009 |

22,401 = US D 12,104 + KR D 5,376 + KR 1m 4,921. W/M/Y 및 미분해 108 series는 포함하지 않는다. 분봉도 거래일당 entry 하나이며 분 개수로 곱하지 않는다. 20/252는 민감도 입력일 뿐 거래일 실적·미래 calendar가 아니다. 모든 S가 매일 늘어난다는 가정도 실제 성장률에 쓰지 않는다.

정확히 이틀이라고 **추가 가정**하면 93,140.5 entries/day, 중앙치 치환 54,673,473.5 B/day, 상각치 치환 64,922,175.031 B/day다. 문서·대시보드에서 이 값을 `measured_daily_growth`로 표시하지 않는다. 운영 계수 확정은 동등한 완전 snapshot 둘 이상의 집계가 추가될 때의 후속이며, 이를 얻기 위해 이번 SOL이 운영 파일을 다시 읽을 필요는 없다.

현행 전량 갱신의 수량 비용은 동일 B 조건에서 더 명확하다. WAL 1회 원장 논리 read+write는 약 **1,038,344,944 B**, warm20의 write만 **10,383,449,440 B**, cold1+warm20의 write만 **10,902,621,912 B**다. 서로 다른 두 writer가 각각21회면 write 약21.805 GB다. disk 동시 점유량과 누적 I/O는 구분한다. 실제 비교에서는 매 회 pre/post B를 사용한다.

### 7.3 M1-A 자원표·shape·실행 예산 확정

#### 7.3.1 자원 제한 `m1-a-v2`

아래는 **사전 실험 상한**으로 채택할 숫자다. 실측 성능 합격선·운영 적정 메모리·B→heap 추정치가 아니다. 500MB가 한도에서 끝나지 않아도 한도를 높이지 않는다.

| 처리 | memory.max / memory.high / memory.swap.max, bytes | CPU / pids | wall |
|---|---|---|---|
| 1MB smoke | 268,435,456 / 201,326,592 / 0 | 1 CPU / 64 | 30초/case |
| generator·synthetic inventory | 268,435,456 / 201,326,592 / 0 | 1 CPU / 64 | 180초/파일; inventory120초 |
| 측정 child, 내부 writer·history job·mock 전체 | 2,147,483,648 / 1,610,612,736 / 0 | 1 CPU / 128 | 단발180초; cold1+warm20 사례1,800초 |
| offline build | 4,294,967,296 / 3,221,225,472 / 0 | cargo jobs1 / CPU1 / pids128 | 1,800초/revision |
| 부모 collector | 268,435,456 / 201,326,592 / 0 | CPU1 / pids64 | 전체 예산 이내 |

`cpu.max`는 100,000/100,000μs 또는 동등한 quota/period=1, `pids.max`와 memory 수치는 child 시작 전에 실제 cgroup 파일로 대조한다. 실험 process group은 한 번에 하나이며 내부2 writer는 경합 실험이다. CPU quota throttling·memory.high pressure는 별도 열로 남겨 운영 지연으로 외삽하지 않는다.

공통 한계: 총 wall **14,400초**, data+fixture+raw log **12GiB**, build 산출물 **24GiB**, case 시작 시 filesystem 여유 **8GiB 이상** 및 MemAvailable **8GiB 이상**, 로그 **128MiB/case**, sampler **50ms**. 생성기는 chunk64KiB, series record8MiB, metadata64KiB, 집계 종류4,096개, 입력600,000,000B 상한이다. 실측 최대 compact record에 대한 8MiB의 여유는 **5.2313배**지만 pretty/역직렬화 heap 배율을 보장하지 않는다. 더 큰 record는 중단·보고한다.

소스/fixture 복제와 build도 전체 예산에 포함하며 measurement timing에서는 제외한다. 한 번에 현재 case reset 사본만 유지하고 자기 사본만 정리한다. 원시 로그·manifest·실패 근거를 공간 때문에 조용히 버리지 않는다. quota를 파일시스템에서 강제할 수 없으면 매 쓰기/생성 전 논리 bytes 예산과 실제 free를 검사하고 중단한다. allocation·page cache 계측은 고정 cgroup 안에서 시행한다.

이번 read-only 환경 관측: `MemAvailable: 55049396 kB`, `/sys/fs/cgroup/cgroup.controllers`에 cpu/io/memory/pids 존재. **제한 위임·새 namespace 사용 가능성은 검증하지 않았다.** 후속 runner는 대기 중인 child의 제한 readback과 network namespace의 외부 interface/route0을 검사한 후 start barrier를 연다. 부모나 운영 서비스의 cgroup/env를 바꾸지 않는다.

격리 불가 시 수치가 이미 정해진 fallback: offline source/manifest 검증과 **1MB 순수 파일 smoke만**, RLIMIT_AS536,870,912 B, RLIMIT_CPU20초, wall30초. socket 사용을 구조적으로 하지 않는 child만 허용하고 가능하면 socket/connect syscall도 차단한다. 작은 파일이라고 main 서버·history mock을 켜지 않는다. large/history/joint/build 중 자원 격리를 요구하는 작업은 `not_run:isolation_unavailable`; 의존성 download·권한 설정 변경으로 우회하지 않는다.

100MB 단발이 memory/timeout/measurement-cap이면 같은 revision·shape·lane의 500MB와 연속/경합으로 확대하지 않는다. 독립적인 작은 lane까지 모두 폐기하지 않는다. cgroup `memory.events` 차이·pressure·exit reason을 보존하고 SIGKILL/137만으로 OOM이라고 하지 않는다. 정상 종료 때 child를 짧은 종료 barrier에 유지해 최종 stats를 읽고, 강제 종료 시에도 cgroup을 최종 read 전 수거하지 않도록 guardian/수거 순서를 설계한다. `--collect` 자동 수거로 증거를 잃으면 memory 판정은 unknown이다.

#### 7.3.2 합성 shape 고정

**주 비교 `series-scale-v2`**: r1의 정상 SeriesDateLedger 생성기를 기반으로 목표 **1,000,000(smoke)/100,000,000/500,000,000 B**, seed20260907, 대상2좌표 고정, 배경 series당12 dates. target 이상 처음 완전 series+footer까지 허용하고 실제 bytes/S/D/SHA를 고정한다. 100/500의 10,937/54,687 S 또는143,465/717,324 D는 운영 B 비례 산술일 뿐 생성기의 기대 count로 assert하지 않는다. 100→500 비교에서 대상 입력은 동일하고 무관한 series만 늘린다.

**분포 보충 `summary-shape-v2`**: 운영 요약에 맞춘 결정적 합성이고 원본 복원이 아니다. 아래 multiplicity를 사용하면 S/D/중앙 dates/최대 dates가 정확히 맞는다.

| dates/series | series 수 |
|---:|---:|
| 4 | 28,393 |
| 20 | 22,712 |
| 30 | 2,942 |
| 31 | 2,736 |
| 3,942 | 1 |
| 합 | **56,784 series / 744,830 dates** |

이 multiplicity는 관측 histogram이라는 뜻이 아니다. 마지막 3,942 꼬리를 가진 series 하나를 포함해 streaming/record cap과 미래 shard 편향을 검사한다. 날짜는 정렬된 3,953개의 합성 date pool을 사용한다. 생성법은 2011-01-03부터의 월~금 civil dates에서 마지막 경계2026-09-04를 제외한 앞3,952개 + 경계일 하나다. 실제 거래 calendar로 쓰지 않는다. 각 series의 시작 offset을 누적 entry 수 mod3,953로 정하고 필요한 날짜를 순환 선택한 뒤 내부 정렬한다. 전체 entry 수가 pool보다 커 전체3,953개를 덮는다. 원문처럼 31일 window 밖 날짜를 보존한다.

배경 상태는 결정적인 전역 entry 순번으로 §2.1의 네 상태 수를 정확히 배정하되, background는 형식/용량 fixture이며 공급자 검증 근거로 소비하지 않는다. 알려진 S층과 나머지108의 구체 시장·venue 조합은 미완전하므로 이 shape는 우선 **S/D/날짜/상태 요약 적합**으로 한정한다. 미상 108을 실제 자산으로 지어내지 않는다. complete라는 fixture 문자열만으로 실제 coverage 성공을 만들지 않는다.

실제 WAL target2좌표는 위 배경 중 선택한 날짜에 r1의 `proof_rows/attribute_with` 방식의 raw/proof/row hash를 따로 만들어 검증한다. 계측 전 준비로 target 상태/bytes가 변하면 manifest를 **배경 생성 후 / target 준비 후**로 나누고 후자를 측정 입력으로 해시한다. 필수 input dates31개의 UTC 자정 범위·end ts=1788220800·요청 범위 일치는 r1대로 검사한다. 상태 합/S/D가 달라진 만큼을 명시하며 원본 요약 일치를 거짓으로 유지하지 않는다.

compact record p50/p90/max와 date p50는 **비교 출력 열**로 둔다. 정보가 부족한 평균·proof/error 문자열 분포를 padding으로 맞추지 않는다. 2,639/12,273/1,603,533/587 B와의 편차 및 실제 pretty B를 보고한다. 이 full shape는 byte target을 억지로 맞추지 않으며 생성600MB cap이면 `censored:fixture_size_cap`; 생성되지 않은 완전 S/D를 달성했다고 하지 않는다. 주 series-scale 비교는 계속 유효하되 대표성은 제한된다.

`date-scale`·`skew` 보충은 r1대로 주 실험 뒤 현재 revision에서만 100/500MB projection-single/wal-single 각3회. record cap8MiB에서 중단한다. 긴 문자열 padding·운영 원본/마스킹 복사본·무한 set·전체 JSON heap 생성은 금지한다. JSON tokenizer는 escape/중복 키/절단/배열 뒤 stats도 처리하며 작은 Rust roundtrip과 streaming inventory로 먼저 검증한다.


> **Claude 조정(2026-09-07 17:4x, 두 번째 제한 관측 뒤)**: 빌드는 **측정 대상이 아니다**. SOL 이 2 GiB 로 빌드해 OOM(1,014초)·비교 리비전 2개는 1,820초 timeout 으로 실행 파일을 못 만들었다. §7.3 의 build 상한(memory_max 4 GiB)은 **유효**하며, 추가로 **build 전용 한도: CPUQuota=400%·`CARGO_BUILD_JOBS=4`·wall 3600초·MemoryHigh 3 GiB·MemoryMax 4 GiB** 로 실행한다(3.33 GB 도달은 상한 이탈이 아니라 정상 범위). 측정 자식(run/trace)의 2 GiB·1 CPU·swap 0 한도는 그대로. 빌드 산출물은 SHA 로 고정해 세 리비전(36a2a89f 소스 = f2e052f8 / 7b211023 / 2c62fccb) 모두 만든 뒤 매트릭스를 돌린다. 예산 총 4시간 중 빌드에 최대 90분 허용.

### 7.4 계측·판정식 확정 `m1-a-v2`

#### 7.4.1 계측과 통계

r1 §3.3 phase/event/proc/cgroup 명세를 유지한다. **락 대기와 보유, 원문 bytes와 객체 live, serialize+write와 fsync, CSV/proof와 projection, process CPU와 thread CPU**를 분리한다. allocator는 기존 `metrics_fixture.rs`의 한 global allocator를 archive에서만 확장한다. 성공 alloc/realloc/dealloc의 live counter를 전체 생존기간 추적하고 시작 시 0으로 덮지 않는다. 여러 thread counter는 원자적으로 갱신하고 underflow/실패 realloc/alloc_zeroed도 작은 회귀로 검사한다. 제2 allocator 추가 금지.

phase 경계·50ms proc sampling·thread CPU·logical read/write bytes/calls·temp/queue/pin·CSV open/bytes·delta replay/compact를 기록한다. strace는 별도 실행이다. 위상 p95 합은 total p95가 아니다. `json_encode_and_write` 안의 Writer write 시간은 내수이며 중복 합산하지 않는다.

warm20×3process=60표본의 nearest-rank p50=정렬30번째, p95=57번째; process별20표본 p95=19번째도 별도 표시한다. cold3값은 원값/중앙값만. 2 writer는 writer별/공유 critical path를 함께 보이며 겹친 두 duration 합을 total로 쓰지 않는다. 실패/censored 표본은 분모/현황에서 사라지지 않는다. 3process 모두 완주하지 않으면 완주 조건의 지배/기각 판정을 내리지 않는다.

#### 7.4.2 결과를 보기 전에 고정하는 문턱

| 판정 | 확정 수식 / 적용 조건 |
|---|---|
| H0 전량 I/O | 1좌표 변경 시 logical read/B_before와 write/B_after 각각 **0.98~1.02**, 같은 shape 500/100의 양 각각 **4~6배**. 실제 B비를 정규화한 비율도0.98~1.02. byte wrapper와 별도 trace 차이는≤2%; 새 call/누락은 설명. warm block read0은 기각 근거 아님 |
| 명목 byte 문턱 | 정확히100MB 입력이면 read98~102MB, 500MB면490~510MB. 실제 fixture 초과분/pretty 변환은 실제 B로 다시 계산 |
| 합성 CPU 지배 | **3process 각각** `Σprojection CPU / ΣWAL total CPU ≥0.60`, 증가분 phase가 원장에 귀속. 실패·분모0이면 unknown |
| 합성 memory 지배 | 같은 binary/shape/size의 projection-only anonymous 및 live 증가가 WAL 증가의 **≥0.60**, peak phase가 원장 구간, 500>100의 양의 증가가 **3회 모두**. PSS/live의 귀속 모순 또는 peak 동시성 미확인 시 unknown |
| worker 지연 주원인 | joint interval **5초**, 3process 각각 matched history-only 대비 cycle p95 **≥1.20배**, miss율 **≥10%p** 증가 및 projection/lock과 정지 시간 중첩. 60회 합계라면 +6 miss에 해당. eligibility-only도 함께 제시 |
| 1순위 강화 | H0 + 위 CPU 또는 memory 지배 + joint 대응. 판정 문자열은 **“이 합성 조건에서 원장 경로 주원인”** |
| 실험상 1순위 기각 | 100/500 모두3회 완주, CPU·memory 비중 각각 **<0.20**, joint p95 증가 **<10%**, miss 증가 **<5%p**, 다른 lane이 **≥0.60** 설명. 60회에서 <5%p는 +2회 이하. 과거 사고 전체 기각 아님 |
| 중간/제한 | 0.20~0.60 또는 일부 기준만 설명하면 보조/혼합 원인. cap·격리 실패·대표성 부족·원시 지표 누락은 **미확정** |
| retained 증가 후보 | 동일 날짜 warm5→20의 drop 후 live 증가 **>max(16,777,216 B, idle_live×0.05)**, 3회 같은 방향, fixture/WAL/queue 성장을 제외. 해당 경우만 같은 상한 warm40 후속1 cell×3회; owner 없으면 leak 확정 금지 |

idle/peak는 같은 실행 구간 지표로 비교한다. `P_anon=max(Pss_Anon)−idle`, `P_live=max(live)−idle`, cgroup peak 증가를 따로 둔다. Pss_Anon 없는 환경은 RssAnon/Anonymous 대체 열을 쓰고 PSS인 척하지 않는다. 별도 실행 peak 비율은 matched control의 기여 추정이며 additive heap 분해를 증명하지 않는다. 도구 오버헤드는 1MB seam on/off, 각3회로 보고하고 중앙 total/CPU가5% 넘게 달라지면 timing 판정에 오버헤드 한계를 붙여 보류한다. 빼기 보정으로 임의 합격시키지 않는다.

**08:56 사고 인과/OOM kill은 여전히 미확정.** 당시 프로세스/cgroup/revision/WAL phase/시간대응과 kernel 또는 oomd 증거가 있어야 한다. r1의 journal 조회는 socket 시작1줄만 얻었다. 이번에는 과거 운영 로그를 추가 수집하지 않았으며 synthetic 2GiB OOM을 운영4.6GB 사고 증명으로 쓰지 않는다.

M1-B 운영 R_limit·latency/lock ms·hot coord I/O cap·compaction 수치는 M1-A 결과 뒤 정한다. 이들은 이번 snapshot으로 식별 불가하며 **후속 발주 전 필수 기술 출력**이지 M1-A 착수 빈칸이 아니다. r1 §6의 후보 B1/B2 선택도 그대로 유지한다.

### 7.5 r1 §7 post-commit 계약의 교체 문안

#### 7.5.1 결과를 한 Boolean/Result<usize>로 축약하지 않는다

**CSV rename은 유일한 논리 commit point, CSV parent fsync는 내구성 확인 경계**다. M1-B는 caller 끝까지 다음 상태를 보존한다. 아래는 결과 의미 명세이며 M1-A에서 production 타입을 바꾸라는 지시가 아니다.

```text
NotCommitted { phase, reason, retry_class }
CommitUnknown { tx_id, coordinate, expected_new_sha, phase, reason }
Committed {
  tx_id, coordinate, new_sha, rows,
  csv_durability: Durable | Unconfirmed,
  wal_commit: Durable | Pending,
  projection: Durable { ledger_epoch, coordinate_receipt } | Pending { reason },
  settled: Durable | Pending { reason },
  applied_ack: Durable | Pending { reason },
  cleanup: Done | Pending { reason }
}
```

| 오류 경계 | 반환·행동 |
|---|---|
| rename 전 실패, canonical old 확인 | NotCommitted. 이미 PREPARE가 있으면 기존 abort/recovery 절차로 정리하기 전 다음 tx를 겹치지 않음 |
| rename 오류이며 실제 파일 세대 확인도 실패 | CommitUnknown. 임의 NotCommitted·fetch 재시도 금지, 해당 좌표 admission을 보류하고 canonical/PREPARE를 확인 |
| rename 성공, CSV dir fsync 실패 | Committed/csv_durability=Unconfirmed. 현재 보이는 CSV를 지우지 않고 projection/APPLIED 선행 금지. crash 뒤 old/new SHA+PREPARE로 판정 |
| CSV durable, COMMIT append/sync 실패 | Committed/wal_commit=Pending. PREPARE+canonical 증거로 COMMIT redo; 부분 append는 framing 검증 후 복구 |
| COMMIT durable, projection 실패 | Committed/projection=Pending. canonical/proof 보존, 성공 coverage 불가. 동일 tx의 로컬 projection 재시도, 공급자 재fetch로 대체 금지 |
| projection durable, settled/APPLIED 실패 | projection 완료와 ACK pending을 구분. 다음 recovery가 canonical/proof와 receipt 확인 후 빠진 settled/APPLIED를 재기록; projection 재실행은 idempotent |
| 최종 staging unlink/dir sync 실패 | Committed/cleanup=Pending. canonical commit·coverage를 미commit으로 되돌리지 않음. 자기 staging만 후속 정리 |

`APPLIED` WAL record와 `projection Durable`은 동의어가 아니다. coverage는 CSV durable+증거 유효+durable COMMIT+active projection receipt+durable APPLIED가 모두 맞을 때만 성공이다. cleanup pending은 이 조건을 무효화하지 않는다. CSV rename 때의 N13/F3 reader generation 알림은 계속 즉시 발행한다. projection pending 중 구 coverage/cache를 새 CSV의 complete 증명으로 재사용하지 않는다.

`settled.json`은 이번 repo-wide 검색에서 writer만 발견됐다. 별도 coverage 정본으로 승격하지 않는다. 신규 계약에서는 recovery도 committed tuple로 settled를 idempotent 재생성한 후 APPLIED를 기록한다. 기존 settled가 다르면 mismatch를 보고하고 덮지 않는다. 이 파일로 CSV를 추측 복원하지 않는다.

직접 caller 최소 변경 표면은 `candle_wal::{commit,merge,recover_coordinate,recover_all,is_committed}`, `candle_store::{write_candles,merge_write}`, `us_candle_store::merge_write`, `candle_ingestion::{merge_write,stage_page_and_commit}` 및 이 반환을 소비하는 job/progress/error 경계다. **5개 직접 merge 호출만 바꾸고 완료라고 하지 않는다.** Result를 `?`/`Ok(n)`으로 축약하는 상위 호출을 재귀 추적해 pending을 유지한다. `stage_page_and_commit`의 staging cleanup도 명시 포함한다. M1-B 정본은 이 최소 후속 표면을 허용목록에 넣고 새 호출 검색을 재실행한다.

#### 7.5.2 복구·격리·순서

ENOSPC/EACCES/EIO/timeout은 증거 불일치로 단정할 수 없다. storage-unavailable/pending과 canonical SHA·proof·WAL framing conflict를 typed error로 구분한다. **I/O만의 오류에 recovery-conflict marker를 쓰지 않는다.** evidence conflict는 해당 좌표만 격리하되, 오류 원장을 쓰지 못한 사실도 별도 보존하고 다른 좌표 복구를 계속한다. 현재 `isolate()?`가 전체 루프까지 멈출 수 있는 경로를 수리 대상에 포함한다.

단일 writer owner OS lock → coordinate lock → projection publication 순서를 고정한다. 같은 좌표는 pending terminalization 전 다음 PREPARE를 허용하지 않는다. 현재 recover_file은 마지막 PREPARE 상태만 보므로 새 tx로 이전 pending 근거를 덮는 안은 기각한다. 다른 좌표는 저장소 가용 범위에서 진행한다. queue는 bounded·backpressure이며 무한 background retry나 성공으로 결과 무시는 금지한다. 재시도 횟수/queue bytes/기한의 **M1-B 운영 숫자는 계측 뒤 정본에 고정**한다.

기존 보존 필드·일봉 UTC/분봉 시장 존·입력에 없는 날짜·error 이후 부분 갱신·attempt/no_trade/calendar/provider raw 의미는 r1 §7.1 그대로다. 초기 reconcile이 전체 Vec를 반환하는 API와 caller도 유계 writer/summary로 바꾸는 최소 범위에 포함한다. 달력 또는 실패 의미를 저장 방식 변경에 편승해 고치지 않는다.

### 7.6 migration / APPLIED / rollback 최종 문안

#### 7.6.1 format·receipt·readiness

새 포맷은 별도 namespace와 **원자적 active marker**로 선택한다. marker에는 format/schema, ledger_epoch, root publication generation, root digest, contract identity와 migration snapshot 식별을 둔다. old 파일 존재만으로 readiness를 선언하지 않는다. old/new dual-read는 명시적으로 선택된 형식을 읽는 호환 기능이며 new 손상 시 stale old를 자동 반환하는 fallback이 아니다.

APPLIED에는 지금 tx_id만 있으므로 포맷별 projection 대응이 추가로 필요하다. 이를 N1 projection 내부의 bounded receipt/index로 둔다. key=coordinate, value는 최신 tx_id/new_sha/논리 projection digest/ledger_epoch를 결합한다. CSV/evidence가 authority이고 receipt는 APPLIED 최적화를 검증하는 저장 표현이다. migration으로 포함한 구 APPLIED는 snapshot digest 및 필요한 WAL 좌표의 CSV/proof 검증으로 seed한다. **과거에 APPLIED였다는 이유만으로 누락된 date를 정당화하지 않는다.**

`ledger_epoch`는 이관/rollback의 의미 있는 전환 세대이고, 일반 commit마다 변하는 root generation과 구분한다. 새 root가 다른 좌표의 receipt를 그대로 포함할 수 있어야 한다. 전역 root generation과 APPLIED generation이 같아야 한다는 단순 비교로 매 commit 뒤 모든 좌표를 재투영하지 않는다. root digest는 receipt 자체를 포함하되 receipt가 그 root digest를 다시 참조하는 순환 hash는 만들지 않는다. domain/길이 구분 canonical encoding과 immutable tree의 포함 관계를 검증한다.

일반 startup은 bounded active/root metadata+WAL 좌표만 본다. APPLIED여도 기존 canonical SHA/row/proof 검증을 수행한다. current receipt가 맞으면 projection skip; receipt가 없고 해당 WAL/canonical로 안전하게 재생성 가능하면 그 좌표만 redo한다. active manifest/접근한 shard 손상은 unavailable이고 old fallback·전량 bootstrap 금지. 무관 shard 전체 scrub은 별도 offline/maintenance 작업이다. O(WAL) startup이 전체 저장소 무손상을 증명한다고 주장하지 않는다.

#### 7.6.2 reader-first와 bounded migration

| 단계 | 실행/공개 상태 | 중단·재개·실패 계약 |
|---|---|---|
| M0 | 모든 reader/backup/bootstrap에 READ={old,new}, WRITE=old 호환판. old writer에도 new-active 거부와 owner lock 적용 | 미지원 reader/더 오래된 바이너리는 version/start gate로 차단. 구 writer가 unknown schema를 알아서 거부한다고 기대하지 않음 |
| M1 | 전체 writer quiesce+OS ownership, active old/CSV/WAL/proof fingerprint와 cutover 경계 G 기록 | 서비스가 계속 쓰는 동안 offset migration 금지. inode/SHA/schema/계약 변경 시 checkpoint 재사용 금지 |
| M2 | **old monolith 먼저 전량 rewrite하지 않고**, immutable old snapshot을 record cap 내 bounded importer로 비공개 new에 복사 | source dev/inode/size/time/SHA·완전 record offset·완료 range·segment SHA를 checkpoint fsync. old를 변경하거나 삭제하지 않음 |
| M3 | old→new 순서 정규화 전field 논리 digest/S/D/상태/eligibility 비교 | unknown schema/키 중복/coordinate·date 중복/잘못된 날짜/절단/record cap이면 후보 미공개. 비정렬 입력은 bounded external sort, 무제한 set 금지 |
| M4 | 고정한 WAL 좌표만 canonical/evidence 검증. 미완료/receipt 누락을 **private new**에 idempotent redo하여 recovered new 생성 | old APPLIED 여부와 무관하게 필요한 증거를 확인. old redo가2GiB를 넘는 문제를 이 순서로 피함. 실패면 active old 보존, writer 재개 여부는 old 복구 가능성에 따라 별도 판단 |
| M5 | imported digest와 redo 후 digest를 분리 기록. redo 변화는 tx/좌표별 expected delta와 대조. new data/root sync 후 active marker rename+dir sync | publish 전 실패는 old active. rename 뒤 sync 실패는 activation 불명으로 writer 둘 다 정지, marker 재독/내구성 복구. mtime으로 active 선택 금지 |
| M6 | new active 확정 후 부족한 COMMIT/settled/APPLIED를 terminalize, receipt 일치 확인 후 WRITE=new 시작 | private new에 썼다는 이유로 M5 전 APPLIED를 old WAL에 미리 붙이지 않음. startup은 migration 상태를 감지해 일관된 활성 세대에서 마무리 |
| M7 | old는 rollback용 불변 snapshot으로 보존. pin/rollback 만료가 확인된 특정 세대만 별도 GC | unknown pin·소유자 미상 tmp·다른 run 산출물을 삭제하지 않음 |

이 순서는 r1의 “old 방식 pending 정리도 cap이면 새 설계를 반환” 빈칸의 기본 해법을 고정한다. 구현 방식 B1/B2에 따른 checkpoint/segment 구조와 I/O 상한은 M1-B 정본에서 수치화한다. old imported 논리 digest와 redo 후 new digest가 달라지는 것은 정상일 수 있으므로 두 상태를 직접 같다고 assert하지 않는다. unknown old 필드의 조용한 제거도 금지한다. redo가 읽는 market-calendar/contract/raw proof도 G에서 고정한 immutable 입력과 digest에 결합한다. calendar 생산자가 따로 있어도 migration 중 새 값을 섞지 않는다. 고정 입력을 사용할 수 없거나 바뀐 경우 pending candidate를 publish하지 않고 해당 경계를 다시 설정한다.

#### 7.6.3 rollback은 한 경로로 고정

**기본 rollback은 최신 상태의 bounded reverse-export**다. “old snapshot 복원 또는 전체 WAL replay 중 SOL이 선택”이라는 분기를 없앤다. G 이후 새 writer가 CSV를 한 번이라도 commit했다면 보존 old snapshot만 활성화할 수 없다.

1. writer quiesce/ownership을 유지하고 활성 new의 최신 snapshot을 고정한다. pending WAL을 new 쪽에서 유계 복구하여 export 기준을 고정한다. canonical/proof 읽기가 불가능하면 rollback을 진행하지 않는다.
2. 현재 new 전체를 streaming으로 **별도의 새 old-format 파일**에 reverse-export한다. 구 원본을 덮지 않는다. 모든 논리 필드와 최신 pending/terminal 상태의 의미가 표현 가능해야 한다. 크기가 커서 옛 writer의 운영 상한으로 감당할 수 없다면 downgrade하지 않는다.
3. new snapshot과 export의 전field 논리 digest/S/D/상태/eligibility를 비교하고 CSV/WAL receipt 대응을 검증한다. files/root/dir sync 후 old-active marker를 원자적으로 publish하고 rollback을 이해하는 호환판 reader/writer만 시작한다.
4. 이 시점의 APPLIED는 최신 projection이 export에 포함됐다는 검증 하에서만 유지한다. 과거 snapshot의 APPLIED만 신뢰하거나 모든 APPLIED를 지워 일반 startup에서 전체 WAL을 재투영하는 안은 기각한다.
5. latest new 손상·표현 불가·reverse-export cap·검증 실패면 **rollback 불가, forward recovery**다. 원인/미충족 조건/사용 가능한 검증 snapshot을 보고한다. replay 경로는 최신 canonical이 중간 tx의 new_sha와 달라질 수 있어 단순 과거 tx 순회로 대체하지 않는다. 별도 검증된 재구성 계획 없이 시도하지 않는다.

**M1-B 후보 채택 조건에 reverse-export roundtrip과 새 commit 후 rollback 회귀를 추가**한다. 구간별 kill/ENOSPC/dir fsync 실패 시 마지막 active generation과 불명 상태를 판별하는 회귀도 포함한다. rollback이 가능한 최초 reader 호환판과 최저 바이너리 버전을 manifest에 기록한다.

#### 7.6.4 tmp와 공간

r1 §5의 exact inode inventory→전체 writer 배타→canonical/WAL 증거 확인→같은 filesystem quarantine→별도 보존/삭제 판정을 유지한다. 이번 두 tmp는 tx-bound CSV tmp가 아니므로 완전 JSON/최신 mtime만으로 승격하지 않는다. quarantine은 공간을 해제하지 않는다.

운영 기존 논리 점유 **1,106,040,968B**를 기록하되 실제 block 점유·hardlink/reflink 차이를 따로 잰다. `free_now ≥ new_generation_upper + active_log_upper + max_inflight_tmp + reverse_export_upper + reserve`를 M1-B 발주 전에 수치화한다. 기존 old/tmp는 이미 free_now를 줄인 사용량이므로 우변에 재차 더하지 않는다. total capacity 표에는 old/tmp도 포함한다. B1/B2가 아직 미정인데 new_generation 상한을519MB라고 단정하지 않는다. 각 write 전 admission/backpressure와 failed candidate 자기 세대 정리 규약은 필수다.

## 9. 항목별 최종 판정표 (r2 §7)

아래 “이견 0”은 **이 문안 기준 아스트라 측 판정**이며 Claude 채택 후 양측 판정이 된다.

| 항목 | 최종 판정 | 정본에 넣을 완결 문안 |
|---|---|---|
| R1 사고/실험 원인 분리 | 이견 0 | 합성 기여 판정과08:56 OOM 사건 판정을 분리. 제목도 사용자 사고 호칭임을 명시 |
| R2 S/D 및 레코드 | 이견 0 | Claude 집계 S56,784/D744,830 채택; 원문 SHA·histogram 미제공 한계 명시 |
| R3 성장식/window | 이견 0 | 31일 retention 아님. 587은 중앙값,186,281은 stats 차이. §2 숫자는 관측/산술/가정을 구분 |
| R4 모든 reader/bootstrap | 이견 0 | candle_due/국·미장 소비자/존재 검사 및 receipt readiness 포함 |
| R5 serialize/heap | 이견 0 | streaming serializer+unbuffered File. 누적 syscall/heap/CSV 별도 귀속 |
| R6 post-commit | 이견 0 | §5 durable/unconfirmed/pending/ACK/cleanup과 상위 caller까지 보존 |
| R7 저장 후보 | 이견 0 | B1/B2는 M1-A 후 기술 선택; streaming/mmap 보조, reader-first 공통. M1-A 착수 장애 아님 |
| R8 tmp | 이견 0 | exact inode 보존·quarantine·별도 삭제. 운영 실행은 이번/첫 SOL 제외 |
| R9 allocator | 이견 0 | archive의 기존 한 allocator에 live/peak. 전 생존기간 counter, 실패 할당과 overhead 검증 |
| R10 startup/main | 이견 0 | 첫 SOL은 순수 P0 child; 실제 main 서버/P0 전체 스크립트는 별도 허용 환경의 M1-B 검증 |
| R11 불완전 fixture | 이견 0 | archive factory를 정식 schema로, production reader 완화 금지. setup 전후 SHA |
| M1-A 자원/판정/shape | 이견 0 | §3~4의 숫자와 fallback·censored 정책 고정. 12일 균등 외 summary/tail 검사 |
| migration/APPLIED/rollback | 이견 0 | §6 private import+pending redo 후 publish, bounded receipt, 최신 reverse-export 기본, forward recovery 실패 경로 |
| M1-B 운영 상한·엔진 | **후속 기술 판정 필요** | M1-A 이후 수치/후보/예외 예산을 정본화하기 전 M1-B 착수 금지; 지금 사용자 선택을 요구하지 않음 |
| 발주 시점·N13 | 이견 0 | 이미 (가) 결정. N13 1단계 종료 후 actual HEAD 발행, 프론트 차이만으로 중단하지 않음 |
| 사용자 결정 필요 | **현재 없음** | 상한 확대·운영 작업 등 이번 범위 밖 새 선택이 실제 필요해지면 측정 증거/대안을 함께 별도 제시 |

Claude 채택용 문장: **“r2 §2~§8을 채택한다. M1-A에 관한 Claude/Codex 이견은 0이며, 정본의 발주 HEAD와 r2 digest를 고정한다. M1-A 계측만 SOL에 발주한다. M1-B 방식·운영 예산·이관 실행은 계측 결과와 Astra 검수 후 별도 정본화한다.”** 이 문장과 아래 표식은 Claude가 계획에 실제 반영해야 효력이 있다.

## 10. 첫 SOL 발주 지시서 — M1-A 계측만 (r2 §8, 그대로 발주)

### 10.1 과업·선독·착수 게이트

**담당 모델 gpt-5.6-sol. 파일 수정이 필요한 구현 작업이지만 운영 코드 수리는 아니다.** 신규 계측 도구를 만들고, 고정 revision의 git archive 사본에 계측 seam을 적용해 synthetic 원장 비용을 측정한다. PROJECT_RULES.md 전문을 첫 행동으로 읽고 AGENTS.md 모델 역할 분담, 채택 정본, 이 r2, r1 §1/§3.3/§3.4/§8을 읽는다. 계측 지점 모듈 헤더와 N1/N7-D·N13 F1/F3/F4 소유 계약을 대조한다.

발행자는 N13 1단계 종료 확인 뒤 정본에 정확히 다음 세 **독립 행**을 둔다: `M1_STAGE_A_READY: r2-adopted`, `M1_BASE_HEAD: <실제40자리SHA>`, `M1_R2_SHA256: <이r2의64자리SHA256>`. 이번 반박 기준 SHA는 문서 상단에 있으며, 발행 시 프론트 commit이 얹혔다면 diff를 검토해 새 full SHA로 발행한다. 아래 gate는 값을 정본에서 읽으므로 SOL이 임의 최신 HEAD를 채택하지 않는다. placeholder가 남아 있으면 실패한다. r2 파일에 표식 문자가 있다는 것만으로 통과하지 않는다.

```bash
M1_PLAN=docs/jobs/todo/m1-series-ledger-memory-plan-20260907.md
python3 - "$M1_PLAN" <<'PY'
import hashlib, pathlib, re, subprocess, sys
p = pathlib.Path(sys.argv[1]).read_text()
assert re.findall(r'^M1_STAGE_A_READY: (.+)$', p, re.M) == ['r2-adopted']
heads = re.findall(r'^M1_BASE_HEAD: ([0-9a-f]{40})$', p, re.M)
digests = re.findall(r'^M1_R2_SHA256: ([0-9a-f]{64})$', p, re.M)
assert len(heads) == len(digests) == 1
head = subprocess.check_output(['git','rev-parse','HEAD'], text=True).strip()
assert head == heads[0], (heads[0], head)
report = pathlib.Path('docs/jobs/archive/m1-rebuttal-20260907/r2.md')
assert hashlib.sha256(report.read_bytes()).hexdigest() == digests[0]
print('M1_STAGE_A_GATE_OK', head)
PY
git status --porcelain=v1 -uno
rg --files --hidden --no-ignore docs/jobs/todo
rg -n 'M1|data_integrity_ledger|candle_wal|m1-ledger-bench|F3' docs/jobs/todo --glob '*.md'
```

gate에 실패하면 원인/실제 SHA/충돌 표면을 보고한다. 같은 HEAD의 타 표면 dirty는 건드리지 않고 archive 실험 가능하다. Rust/계측 신규 경로와 겹친 dirty가 있으면 덮지 말고 영향 보고한다. 운영 파일·.env를 읽어 input으로 삼지 않는다. 이 지시는 M1-A만이며 §5~6 production 구현은 금지다.

### 10.2 쓰기 허용목록·산출물

저장소 추적 코드 변경은 **신설 `scripts/m1-ledger-bench.py`**와 **신설 `scripts/m1-ledger-bench/`의 명시적 계측 지원 파일**만 허용한다. 지원 파일은 generator/runner 설정·revision별 archive patch·오프라인 child/작은 도구 회귀에 한정하고 추가 파일 목록을 보고한다. 임의 wildcard로 production 코드를 옮겨 수정하지 않는다. 기존 Rust/프론트/생성물/공유 script 수정 금지. `git archive`로 얻은 `/tmp/m1-measure.*` 사본의 계측 patch는 허용하되 patch 원문/SHA/목적을 남긴다.

기존 `inventory`의 운영 ledger 인자는 첫 SOL에서 금지한다. CLI는 새 synthetic root 내부·manifest 식별이 맞는 일반 파일만 허용하고 symlink/운영 root/경로 이탈을 거부한다. 운영 요약 수치는 도구 입력 상수 또는 local JSON으로 옮기되 출처를 `claude-v2-summary`로 남긴다.

보고 산출물은 `docs/jobs/archive/m1-measure-20260907/<고유run-id>/` 아래 `environment.json`, `build-manifest.json`, `fixture-manifest.json`, `matrix-plan.json`, `case-status.jsonl`, phase/proc/cgroup JSONL, trace summary, `summary.json`, `report.md`와 재현 명령이다. 원문 source/patch와 binary SHA를 연결한다. 대형 fixture/binary는 `/tmp` run 경로와 재생성 명령으로 참조하고 git에 넣지 않는다. 위 원시 자료가 없는 요약만 제출하지 않는다.

### 10.3 도구 CLI·격리·합성·build 명령

**아래 명령은 SOL이 구현할 신규 인터페이스다. 이번 r2에서 실행하거나 통과시킨 명령이 아니다.** subcommand 없이 실행하면 사용법만 표시하고 작업하지 않는다. 모든 실행 명령은 §3 제한 profile을 요구하며, `generate/build/run/trace/validate`가 내부적으로 자원 guard를 거쳐야 한다. `preflight`는 자격 증명/운영 설정 없이 로컬 능력을 확인한다.

```bash
M1_REV=$(sed -n 's/^M1_BASE_HEAD: //p' "$M1_PLAN")
M1_RUN=$(mktemp -d /tmp/m1-measure.XXXXXX)
mkdir "$M1_RUN/source"
git archive "$M1_REV" | tar -x -C "$M1_RUN/source"
python3 scripts/m1-ledger-bench.py preflight --run-root "$M1_RUN" --limits m1-a-v2
python3 scripts/m1-ledger-bench.py generate --output "$M1_RUN/fixtures/series" \
  --sizes 1000000,100000000,500000000 --seed 20260907 --shape series-scale-v2 --limits m1-a-v2
python3 scripts/m1-ledger-bench.py generate --output "$M1_RUN/fixtures/summary" \
  --seed 20260907 --shape summary-shape-v2 --limits m1-a-v2
python3 scripts/m1-ledger-bench.py build --source "$M1_RUN/source" \
  --revision "$M1_REV" --output "$M1_RUN/build" --profile release --limits m1-a-v2
python3 scripts/m1-ledger-bench.py validate --build "$M1_RUN/build/build-manifest.json" \
  --fixtures "$M1_RUN/fixtures" --output "$M1_RUN/validation" --limits m1-a-v2
python3 scripts/m1-ledger-bench.py run --build "$M1_RUN/build/build-manifest.json" \
  --fixtures "$M1_RUN/fixtures" --output "$M1_RUN/ledger" \
  --matrix ledger-v2 --repetitions 3 --warm-cycles 20 --limits m1-a-v2
python3 scripts/m1-ledger-bench.py run --build "$M1_RUN/build/build-manifest.json" \
  --fixtures "$M1_RUN/fixtures" --output "$M1_RUN/history" \
  --matrix history-v2 --repetitions 3 --warm-cycles 20 --limits m1-a-v2
python3 scripts/m1-ledger-bench.py run --build "$M1_RUN/build/build-manifest.json" \
  --fixtures "$M1_RUN/fixtures" --output "$M1_RUN/joint" \
  --matrix joint-v2 --repetitions 3 --warm-cycles 20 --limits m1-a-v2
python3 scripts/m1-ledger-bench.py trace --build "$M1_RUN/build/build-manifest.json" \
  --fixtures "$M1_RUN/fixtures/series" --output "$M1_RUN/trace" \
  --case wal-single --size 100000000 --limits m1-a-v2
python3 scripts/m1-ledger-bench.py summarize --input "$M1_RUN" \
  --output "$M1_RUN/summary.json" --criteria m1-a-v2
```

실행 순서는 조건을 검사하는 dispatcher로 구현한다. 위 명령 블록을 실패 무시 shell 일괄 실행으로 옮기지 않는다. preflight 실패면 정해진 fallback만, smoke/100MB 실패면 확장 금지, build 실패면 해당 revision skip 사유를 기록하고 독립 가능한 local 검증을 진행한다. 기존 output 거부. manifest에 planned case와 skip/censor 사유를 먼저 기록한다.

revision 비교는 발주 SHA / `7b21102318bf5dc9c9d84a6ef9ccd8dd99b07a2f` / `f2e052f8967adeb0e541414bec1764cb6587b791` 각각 별도 git archive로, checkout/rebase하지 않는다. 위 build/run 명령을 각 revision 고유 source/build/output으로 반복하며 `--revision`에도 해당 full SHA를 전달한다. archive에는 .git이 없으므로 사본에서 HEAD를 추측하지 않는다. build는 지정 commit의 소스와 계측 전 파일 digest를 대조하고 명시 patch만 적용해 pre/post SHA를 남긴다. r1 기준 원장 blob은 셋이 같았지만 history/cache/WAL 전체는 달라 build/patch/compiler/lock SHA를 모두 기록한다. anchor가 어긋나면 함수/의미를 대조하고 같은 seam을 이식한다. 동일 의미를 구현할 수 없으면 비교 불가 사유를 남긴다.

build 내부 고정 명령은 다음이며 network namespace·4GiB build cgroup 안에서 실행한다. 설치된 offline cache만 사용한다.

```bash
cd "$M1_RUN/source/apps/open-trading-api/core-engine-rust"
CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$M1_RUN/target" \
  cargo test --offline --locked --release --no-run --message-format=json
```

cargo JSON의 실제 test executable을 선택해 `--list`에서 `data_integrity_ledger::m1_bench::m1_projection_child` 등 필요한 child 이름을 확인한다. 모호한 binary glob/0 tests는 실패. `--exact ... --ignored --nocapture --test-threads=1`로 실행하고 절대경로 `M1_CHILD_CONFIG` 하나에 case/clock/root를 전달한다. child env는 toolchain/PATH·TZ=UTC·승인된 fixture 변수 허용목록만 두고 .env/auth/실제 endpoint를 로드하지 않는다. env의 HOME/CODEX_HOME 값을 실험 변수로 재정의하지 않는다.

별도 network namespace 내 외부 interface/route0, 필요한 loopback mock만 사용한다. broker/order transport deny stub의 **전송 시도0**을 assert하고 fixture loopback count는 따로 기록한다. raw/proof 검증은 실제 구현을 사용한다. EngineState::new·실제 updater/auth/supervisor·운영 mount·프로세스 main 서버는 첫 SOL 범위 밖이다.

### 10.4 case 수·우선순위·관측 중단

r1 §3.4의 구체 입력/phase를 그대로 이식하되 profile 이름은 v2로 바꾼다. ledger12사례: projection-single/seq/two-same/two-different, wal-single/seq/two-same/two-different, eligibility-kr/us, recovery-applied/pending. cold1+warm20, 단발·recovery는 정해진 호출 수만. recovery-pending은 두 번째 recovery의 idempotence도 확인한다. **same coordinate는 실제 coordinate lock→recover/merge/commit**, barrier와2 OS thread로 경합을 만들며 current-thread join으로 대체하지 않는다.

history10사례:50/100/200 symbols×1/2 jobs UN 폐장6, 100×1 폐장 J/NX2, 100×1 UN opening/transition2. 각 history120 rows, mock 지연 고정. 폐장2026-09-07T20:10:00+09:00, opening08:50/09:00/09:05, transition15:19:59/15:20:00/15:30:00. 값은 격리 clock/contract/fixture로 공급하고 실제 현재시각을 쓰지 않는다. 시간별 결과를 합쳐 이상 구간을 숨기지 않는다.

joint4사례:100 symbols×2 jobs UN opening의 history-only 기준, 여기에100MB WAL-seq /500MB WAL-seq /500MB eligibility-seq 각각 하나만 더한다. interval5초·동일 deadline이며 공유 동기 timeline을 사용한다. history-only의 대형 ledger read0을 assert한다.

| 묶음 | 계획 cells / process runs |
|---|---:|
| ledger:3revision×2size×12 | 72 /216 |
| history:3revision×10 | 30 /90 |
| joint:3revision×4 | 12 /36 |
| 기본 비교 합 | **114 /342** |
| 현재 revision summary-shape:projection/wal single | 2 /6 |
| 현재 revision date-scale/skew×2size×2single | 8 /24 |
| 보충 포함 | **124 /372** |

별도 필수 smoke는 현재 revision 기본12+history10+joint4=26 cells 각1회, 역사 revision은 공통1MB proof/WAL/allocator/형식 호환 smoke를 각각 실행하고 manifest에 세부 case를 기록한다. on/off overhead6실행, P0 순수 child3 cells(WAL0/1/3), trace 현재100MB1실행은 성능 본표 밖이다. buffered-write64KiB 보조3실행과 retained40회 후속은 조건부/선택이며 미수행을0회 성공이라고 쓰지 않는다.

4시간 안에372 process를 반드시 완주한다고 약속하지 않는다. 순서는 preflight→도구 작은 회귀→현재 smoke→현재 projection/wal100MB single→500MB single→현재 핵심 seq/2writer→현재 history/joint→역사 revision→보충 shape→조건부 실험이다. 매 순서 전 남은 wall/disk/host 여유를 확인한다. summary fixture 전체 생성도 현재100/500 핵심 이후로 미룰 수 있다. **실제 실행 manifest가 명령 예시 순서보다 이 자원 gate를 우선한다.** 부족한 cases는 `not_run:budget_exhausted`, 상한에 부딪힌 cases는 `censored:<reason>`로 별도 열거한다.

### 10.5 검증·완료·마무리

신규 도구의 의미 있는 회귀는 small JSON escape/중복/절단/record cap, deterministic bytes/S/D/SHA, manifest 전후 변경 탐지, 운영 경로·symlink 거부, 제한 readback 불일치 시 child 미시작, timeout/cgroup 종료 기록, 실패/censored 통계 보존, allocator live underflow와 실패 realloc, 실제2writer 순서·양쪽 보존이다. script 자체를 베낀 기대값 테스트만 추가하지 않는다.

archive binary의 현존 WAL/ledger suite와 두 eligibility consumer 회귀를 **run 전에** 수행한다. 신규 `m1_bench_` filter에는 위 도구/계측 fixture 회귀를 두며0 tests는 실패다. production M1-B crash/migration suite를 지금 만들었다고 하지 않는다.

```bash
# archive Rust 디렉터리; 자원/namespace guard 안에서 실행
CARGO_NET_OFFLINE=true cargo test --offline --locked --release candle_wal::tests -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked --release data_integrity_ledger::tests -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked --release scheduled_candidates_do_not_hide_holiday_boundaries -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked --release cold_boundary_covers_every_member_independently_of_the_daily_slice -- --test-threads=1
CARGO_NET_OFFLINE=true cargo test --offline --locked --release m1_bench_ -- --test-threads=1
```

각 test 명령에도 CARGO_BUILD_JOBS=1과 같은 CARGO_TARGET_DIR를 적용한다. `test-core-startup-recovery.py` 전체는 main을 켜므로 첫 SOL에서 그대로 실행하지 않는다. 순수 recovery child만 이식해 synthetic CSV10,000/WAL좌표0,1,3에서 canonical readonly opens0,1,3, unrelated0을 검증한다. fixture clock/날짜가 새로 추가되므로 그 작은 순수 날짜 회귀를 TZ=UTC/Asia/Seoul/America/New_York/Pacific/Kiritimati에서 동일 입력으로 실행한다. 기존 full/strict 스크립트가 이번 무네트워크 범위를 넘는지 먼저 읽고, 실행하지 않은 것은 명시한다. M1-B 최종 full/strict 의무를 M1-A가 대신 완료했다고 쓰지 않는다.

완료 보고는 다음 세 등급 중 정확히 하나다.

1. **M1-A 계측 완료**: 필수114 cells가3회씩 완주하고 보충/선택 사례의 수행 여부, 모든 raw/제한/fixture/build 증거, §4 판정이 재현된다. 사고 미확정은 별도로 남을 수 있다.
2. **M1-A 제한 관측 보고 완료 / 전체 계측 미완료**: 도구 작은 검증과 가능한 실험을 끝냈지만 cap·격리·offline 의존성·4시간 예산 때문에 cases가 남음. 성공/censored/not_run 수와 다음에 필요한 조건을 명시한다. 누락값을 fit/외삽해 지배·기각으로 바꾸지 않는다.
3. **계측 도구 검증 실패**: 실패 출력·원인·수리 범위를 제출한다. 정상 계측 결과나 M1-A 완료로 보고하지 않는다.

report에는 actual full HEAD, N13 종료 근거, runner/patch/binary/compiler/lock/fixture SHA, S/D/분포와 대표성 차이, 자원 설정/readback, 전 phase/wall/CPU/heap/RSS/PSS/HWM/I/O/lock/cycle miss/tmp/queue/pin/delta, transport attempts0, 전 명령/exit/test 수를 남긴다. 재현 가능한 summarize 명령이 raw에서 같은 결과를 내야 한다. 스크립트가 없던 이번 r2의 문서 검증을 Rust 검증 통과로 인용하지 않는다.

**제외**: 운영 코드·CSV/원장/tmp 변경·운영 inventory/스트레스·실제 main 서버·원장 migration/rollback·retention/prune·브로커/키움/실주문·외부 network/download·N13 프론트/F1~F4 구현·N9-12/7b/N10·calendar/provider raw 의미 변경·생성물 직접 수정·compose/env/overlay/image/latest/컨테이너 변경·배포.

마무리는 도구/격리 산출물/한국어 보고를 제출해 Astra 검수→Claude 취합으로 넘긴다. 검증된 신규 계측 도구만 경로를 명시해 한국어 커밋할 수 있으며, 기존 타 작업 staged 파일을 포함하는 `git commit -a`/전체 index 커밋은 금지한다. 혼합 index 상태에서 안전한 선택 커밋을 보장할 수 없으면 도구 diff와 산출물을 제출하고 커밋 미실행 사유를 적는다. 기존 CHANGELOG/구조도 등 추적 문서는 이 첫 지시의 수정 허용목록 밖이므로 Claude가 통합 기록한다. **배포 없음. M1-A 종료가 M1-B 착수 지시는 아니다.**

---

## 11. M1-A 종결 판정 (Claude, 2026-09-08 04:0x)

**결과: 세 번째 실행도 계측 완료에 이르지 못했다. 등급 3 — 계측 도구 검증 실패.**

| 실행 | 결과 | 막힌 지점 |
|---|---|---|
| `limited-1eUgi8` | 제한 관측 | 격리 probe 가 이 호스트에서 EPERM |
| `limited-rs7faP` | 제한 관측 | 빌드에 측정용 2 GiB 한도를 잘못 적용 → OOM·timeout 으로 실행 파일 0개 |
| `limited-NJKJHG` | **등급 3** | 빌드 3개는 성공했으나 도구 검증 6건 실패 |

**NJKJHG 실측**: 114 cells 중 **성공 14 · censored 1 · not_run 99**. 사유 = `archive_seam_case_unavailable` 126 · `budget_exhausted` 172 · `timeout` 1. 예산 14,540초(초과 140초). 검증 실패 6건 = 현재 revision 우선순위 위반 · process identity 계수 미완 · 필수 archive seam 부재 · **성공 43건 전부 필수 `/proc` 필드 부재** · semantic validation 계약 부재 · **주입 가능한 transport 경계 없음**(deny counter 는 실제 시도를 관측하지 못해 기각).
**따라서 원장 재작성이 08:56 OOM 의 주원인인지는 여전히 `unknown` 이다.** 보간·외삽하지 않았다.

### 11.1 Claude 판정 — M1-B 는 지금 착수하지 않는다
근거가 없으므로 수리(M1-B)를 배정할 수 없다. N14 정본 §9 단계 0 의 규약대로 **M1-B 미배정을 N14 전체의 대기 사유로 삼지 않는다** — N14-A 부터 진행한다.

### 11.2 네 번째 전체 실행은 권하지 않는다
같은 설계로 세 번 4시간을 썼고 매번 다른 이유로 막혔다. 필수 114 cells·342 process·strace·3 리비전 비교를 한 예산 안에 넣는 설계 자체가 이 호스트에서 과하다. **대신 질문 하나만 답하는 축소 실험(M1-A')을 제안한다.**

- **질문**: `apply_wal_rows` 가 519 MB 원장을 통째로 읽고 쓸 때 **동시 상주 최대치(peak RSS)** 가 얼마인가. 그 값이 08:56 의 core 4.6 GB 를 설명하는가.
- **범위**: 500 MB fixture 1개 · `projection-single` 과 `wal-single` 2 사례 · 각 3회 · 1 writer. **history/joint·strace·비교 리비전·transport 계측 전부 제외.**
- **예산**: 빌드 1개(현재 revision만) + 측정 6회. 1시간 이내.
- **완료 기준**: 6회 모두 `/proc/self/status` 의 `VmHWM` 과 cgroup `memory.peak` 를 남기고, 원문 bytes·serialize 버퍼·serde 중간 객체의 동시 상주를 분리한다. 그 값이 4.6 GB 를 설명하지 못하면 **다른 원인을 찾는다**(그 자체가 유효한 결론이다).
- 도구는 NJKJHG 가 남긴 후속 수리 목록 중 **필수 `/proc` 필드 수집**만 고치면 된다. 나머지 5건은 이 축소 범위에서 발생하지 않는다.

사용자 지시가 있을 때 M1-A' 를 발주한다. 그 전까지 M1 은 **보류**다.
