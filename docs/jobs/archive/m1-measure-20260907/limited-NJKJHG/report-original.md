# M1-A 원장 계측 제한 관측 보고 — limited-NJKJHG

- 수행: 2026-09-07 22:42 ~ 2026-09-08 02:44 KST
- 착수 기준 HEAD: `ee208f1b716f17918d255283fd15de9cf4399e99`
- 요약 시점 shared-worktree HEAD: `4bd57d991f153ee71f50b753ef6565e77f16f440`
- 완료 등급: **M1-A 제한 관측 보고 완료 / 전체 계측 미완료**
- synthetic 기여 판정: **미확정**
- 2026-09-07 08:56 사고 인과/OOM 판정: **미확정**

## 착수 게이트와 동시 HEAD 변경

착수 직전 `git rev-parse HEAD`가 재실행 지시의 기준인 `ee208f1b…`와 exact로 일치했고,
tracked worktree/index는 clean이었다. 정본 표식 `558de4c6…`부터의 차이는 기존 M1 계측
도구와 N13 프런트/E2E/기록뿐이었고 운영 `data_integrity_ledger.rs`, `candle_wal.rs`,
`candle_due.rs`, `watch_bot/cycle.rs`에는 차이가 없었다. 열린 계획 검색에서도 이번
archive-only 계측 도구/보고 쓰기와 충돌하는 작업은 없었다. r2 SHA-256은
`43e92f2b9f667d3b2ad12ba8470adc830529690b98a691db60768eaecfcbe83d`로 일치했다.

측정 도중 다른 작업이 `7882da75`와 `4bd57d99` 두 backlog 커밋으로 shared HEAD를
이동했다. 측정의 기준과 source/binary SHA는 이미 고정되어 있었으므로 checkout이나
재기동으로 원시 자료를 버리지 않았다. `environment.json`/`summary.json`에는 착수 HEAD와
요약 시점 HEAD를 분리했다. 이 두 커밋은 M1 운영 코드가 아니라 문서 변경이다.

## 구현 정정

- build만 `MemoryHigh=3,221,225,472`, `MemoryMax=4,294,967,296`, swap 0,
  `CPUQuota=400%`, `CARGO_BUILD_JOBS=4`, revision당 wall 3,600초, 세 build 총 5,400초로
  분리했다. run/trace는 2GiB/1 CPU/swap0을 유지했다.
- source revision을 정확히 `f2e052f8…`, `7b211023…`, `2c62fccb…`로 고정했고 actual
  worktree HEAD는 도구/보고 revision으로만 기록했다.
- 4시간 전체 예산을 preflight 시각부터 계산하고 각 child 시작 때 남은 wall을 다시
  제한했다. 100/500MB single을 먼저 수행한 뒤 seq/2-writer 순서로 실행했다.
- process별 100/500MB reset 사본은 종료 뒤에만 제거하고 child result, phase, guard,
  proc/cgroup 원시는 남겼다. 그렇지 않으면 최대 342개 사본이 12GiB 한도를 넘으므로
  기각했다.
- recovery fixture가 canonical reader가 요구하는 immutable `<wal>.coordinate` descriptor를
  쓰도록 archive-only helper를 고쳤다. 최초 개발 런의 ENOENT를 1MB smoke와 신규 Rust
  회귀, 공식 100MB recovery-applied/pending 각 3회 성공으로 닫았다.
- summary가 3개 repetition 행을 3개 cell로 잘못 세던 문제를 cell key별 3회 완주로
  고쳤고, final proc/cgroup와 guard 결과를 별도 소형 JSONL로 만든다. trace는 별도
  `strace -f -c` child로 구현했으나 이번 공식 run에서는 전체 예산 소진으로 실행되지
  않았다.

## 격리와 안전

preflight readback은 256MiB probe에 대해 다음과 일치했다.

```text
memory.max=268435456
memory.high=201326592
memory.swap.max=0
cpu.max=100000 100000
pids.max=64
PROC_IFACES=lo,
PROC_ROUTE_ROWS=0
```

large child argv는 `unshare -Unm --propagation unchanged -- …`이며 각 measurement
readback은 `memory.max=2147483648`, `memory.high=1610612736`, swap0,
`cpu.max=100000 100000`, `pids.max=128`, `/proc/net/dev=lo`, route data row0이었다.
500MB child의 관측 peak는 최대 1,611,137,024B, high 이벤트 최대 11,917회였지만
`max=0`, `oom=0`, `oom_kill=0`이었다. 따라서 timeout을 OOM으로 부르지 않는다.

운영 원장·CSV·tmp·`.env`·auth·endpoint·main server·compose/container/deploy는 읽거나
바꾸지 않았다. 브로커/키움/실주문/외부 network/download는 0이고 transport attempts와
fixture requests도 0이다. Docker는 건드리지 않았다.

## fixture

| shape/target | actual bytes | S / D | SHA-256 |
|---|---:|---:|---|
| series 1MB | 1,008,642 | 116 / 1,392 | `628d6a4c7a7f1dc2d9b28ee7c6b243fd8f6ff5e0dbeff1c13141b399ebf6b435` |
| series 100MB | 100,001,836 | 11,505 / 138,060 | `43c523d7cd0a20ccbd1ca9185d19ab221a08ecb622d52a3b911d9cb1339481a9` |
| series 500MB | 500,007,676 | 57,525 / 690,300 | `9e70fd2871bb892ef3efc84a5bfff898694f32411609eaeef4550755e35b79ce` |
| summary-shape | 536,140,266 | 56,784 / 744,830 | `75a0b9e45b31f9f5581d64fae79eb6c25d15384d93b8c7bb03813d15663056e2` |

series fixture는 12 dates/series의 schema-only shape이고 summary fixture는 S/D와 정본
multiplicity만 맞춘 합성이다. 실제 proof/error 문자열 분포나 운영 대표값이 아니다.
manifest에는 compact record p50/p90/max가 없어 record 분포 판정도 미확정이다.

## build와 사전 validation

세 build의 공통 Cargo.lock SHA는
`99657a0f851d940960d3a7f563f667172118215fc8ec32416c82a0d4366e1a47`, archive patch SHA는
`1eb7528205309da78ff519822cc9cc2b739909a5caf5e41e3f0121813443bae3`, helper SHA는
`1c67484cce7dbced9c0a4472d4741471581587386f227b7fb47979656aa90124`다. compiler는
`rustc 1.95.0 (59807616e 2026-04-14)`, cargo는
`cargo 1.95.0 (f2d3ce0bd 2026-03-21)`이다.

| source revision | build wall | executable SHA-256 | 결과 |
|---|---:|---|---|
| `f2e052f8967adeb0e541414bec1764cb6587b791` | 421.089s | `67984c9acff686760573fd28b57233829bf8223eedee5dac22ff375067061759` | success |
| `7b21102318bf5dc9c9d84a6ef9ccd8dd99b07a2f` | 430.409s | `39557ceac85180af6795ac7754c484c0bb3c946a9510fd0a7bba895570c7a351` | success |
| `2c62fccb503930d9ccddbf12be1a43ca801df7a5` | 415.335s | `94d952a9d6ae79b7dff4b04e73f62a291a26db2917db73e2ee34f0c78a8d8063` | success |

각 archive binary에서 WAL 13, ledger 6, eligibility 1+1, `m1_bench_` 3 tests가 모두
통과했다. Python 도구 검증은 build 전 공식 validate에서 11개가 통과했고, 최종 변경을
포함한 로컬 suite는 13개가 통과했다. 0-test 성공은 없다.

## 114-cell 원장

| cell 판정 | 개수 | 사유 |
|---|---:|---|
| success (3 process 모두) | 14 | f2의 100MB 12사례 + 500MB projection/wal single 2사례 |
| censored | 1 | f2 500MB projection-seq: r0 success, r1 전체 예산에 맞춘 1,458초 timeout, r2 not_run |
| not_run | 57 | `budget_exhausted`: f2의 이후 9 + 7b/2c ledger 각24 |
| not_run | 42 | `archive_seam_case_unavailable`: history 10 + joint 4, 세 revision |
| 합계 | **114** | success 14 / censored 1 / not_run 99 |

계획 process run 342개로 환산하면 success 43, censored 1, not_run 298이다. raw
`case-status.jsonl`은 whole-cell not_run을 `planned_process_runs=3`인 한 행으로 보존하므로
물리 행 수는 success43/censored1/not_run100, 총144행이다. trace 세 건은 별도이며 모두
`not_run:budget_exhausted`다.

## 가능한 제한 관측

| f2 case / size | 3-process median total | logical read median | logical write median | allocator live / peak median |
|---|---:|---:|---:|---:|
| projection-single 100MB | 14.047s | 100,001,836B | 100,011,643B | 100,043,253 / 284,590,266B |
| wal-single 100MB | 14.120s | 100,001,836B | 100,011,643B | 100,043,487 / 284,610,510B |
| projection-single 500MB | 69.801s | 500,007,676B | 500,017,483B | 500,049,093 / 1,416,889,386B |
| wal-single 500MB | 69.910s | 500,007,676B | 500,017,483B | 500,049,327 / 1,416,909,630B |
| projection-seq 100MB | 297.412s | 2,100,234,696B | 2,100,244,503B | 100,077,190 / 284,640,921B |
| wal-seq 100MB | 294.937s | 2,100,234,696B | 2,100,244,503B | 100,077,424 / 284,661,165B |

single wrapper의 read 500/100 비율은 4.99998496, write 비율은 4.99959273,
실제 fixture byte 비율로 정규화한 write 비율은 0.99992155다. 명목/실제 byte 문턱과
0.98~1.02, 4~6배 조건은 wrapper 관측에서 만족한다. total wall 500/100은 약
4.969배이고 allocator peak는 약 4.979배다. 500MB projection-seq r0은 1,472.458초에
성공했고 r1은 1,463.830초 wall에서 전체 budget timeout으로 censored되었다.

그러나 transient service의 PID namespace가 바깥 collector와 달라 measurement child의
`/proc/PID/status`, `smaps_rollup`, `/proc/PID/io`는 PID 외 필드를 읽지 못했다. aggregate에
필드가 있는 96행은 같은 namespace에서 돈 작은 fallback validation 표본이며 measurement
표본이 아니다. sampler를 측정 cgroup 안으로 옮겨 부하를 오염시키는 임의 우회는 하지
않았다. cgroup total은 유효하지만 phase별 process/thread CPU와 RSS/PSS 귀속은 없다.

## 고정 판정식 적용

| 판정 | 결과 | 근거 |
|---|---|---|
| H0 전량 I/O | **unknown** | logical wrapper 문턱은 만족하지만 별도 trace가 budget 소진으로 없음 |
| 합성 CPU 지배 | **unknown** | phase별 process/thread CPU 없음; 3 revision matched run도 없음 |
| 합성 memory 지배 | **unknown** | measurement RSS/PSS/anonymous가 없고 matched 3 revision도 없음 |
| worker 지연 주원인 | **unknown** | history/joint archive seam 미구현 |
| retained 증가 후보 | **unknown** | warm5→20 matched 후속 없음 |
| 최종 지배/보조/기각 | **미확정** | 완주·trace·귀속 지표 조건 미충족; 누락값 보간/외삽 없음 |

따라서 M1-B 방식이나 운영 상한을 선택할 근거가 아직 없다. 다음 실행에는 부모와 같은
PID namespace에서 측정 child `/proc`를 읽는 **별도 collector cgroup**, 실제 history/joint
archive seam, trace를 위한 별도 고정 예산이 필요하다. 상한을 자동으로 높이거나 운영
원장을 쓰는 것은 대안으로 제안하지 않는다. 08:56 사고는 당시 revision/process/cgroup/
kernel·oomd 상관 증거가 없으므로 계속 미확정이다.

## 검증과 재현

```text
python3 -m unittest discover -s scripts/m1-ledger-bench -p 'test_*.py'
# Ran 13 tests — OK
python3 -m py_compile scripts/m1-ledger-bench.py scripts/m1-ledger-bench/*.py  # exit 0
python3 -m ruff check scripts/m1-ledger-bench.py scripts/m1-ledger-bench      # exit 0
rustfmt --edition 2021 --check scripts/m1-ledger-bench/m1_bench.rs           # exit 0
git diff --check                                                              # exit 0
git diff --name-only -- apps/open-trading-api/core-engine-rust                # empty
```

`scripts/validate-all.sh`, `scripts/tz-matrix-test.sh`,
`scripts/test-core-startup-recovery.py`는 전문을 읽었다. full/strict는 운영 candle-store 검사,
Docker 안의 dependency install, 실제 main loopback server를 포함해 M1-A의 무네트워크·
무운영데이터 범위를 넘으므로 실행하지 않았다. 이를 M1-B 최종 검증 통과로 주장하지 않는다.

원시 source/fixture/binary와 50ms 자료는 `/tmp/m1-measure.NJKJHG/`에 3.9GiB로 보존했다.
중단된 개발 런 `/tmp/m1-measure.aFSqfH/` 3.7GiB도 wrapper 지연/fixture ENOENT 증거 때문에
그대로 보존했다. 공식 요약 재현 명령은 다음이고 `created_at`만 제외한 두 결과는 동일했다.

```bash
python3 scripts/m1-ledger-bench.py summarize --input /tmp/m1-measure.NJKJHG \
  --output /tmp/m1-measure.NJKJHG/summary-rerun.json --criteria m1-a-v2
```

배포는 없으며 M1-A 종료는 M1-B 착수 지시가 아니다.
