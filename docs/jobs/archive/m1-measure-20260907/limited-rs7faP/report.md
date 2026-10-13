# M1-A 제한 관측 보고 — limited-rs7faP

- 수행일: 2026-09-07 (KST)
- actual full HEAD: `36a2a89f116cd582cc69eeff839a8b98530632cd`
- 완료 등급: **M1-A 제한 관측 보고 완료 / 전체 계측 미완료**
- synthetic 기여 판정: **미확정**
- 2026-09-07 08:56 사고 인과/OOM 판정: **미확정**

## 착수 게이트와 범위

정본 표식의 `M1_BASE_HEAD=558de4c63bd26ca3f1ec7be8dd2689c0953a9ac7`와 actual
HEAD가 달라 원래 기준 해시 gate는 불일치한다. 최신 사용자 지시가 이 차이를 명시 승인했다.
`git diff --name-status 558de4c6..36a2a89f`를 실측한 결과 `0214d556`의 M1 계측 도구와
`69069bd7`·`36a2a89f`의 N13 프런트/E2E/기록 파일뿐이었다. 운영 Rust
`data_integrity_ledger.rs`·`candle_wal.rs` 및 F3/M1 운영 표면과 겹치지 않아 actual HEAD를
계측 revision으로 사용했다. 착수 전 tracked worktree와 index는 clean이었다.

열린 `docs/jobs/todo`를 `rg --files`와 M1/F3/원장 키워드로 검사했다. N13 정본은 M1 운영
수리를 제외하고 F3를 후속 단계로 둔다. 이번 쓰기는 계측 도구와 새 보존 보고뿐이므로
상반된 지시가 없었고 N13 F3/M1 운영 표면은 수정하지 않았다.

운영 원장·CSV·tmp·`.env`·auth·endpoint·main/compose/container/deploy를 읽거나 바꾸지
않았다. 브로커/키움/실주문/외부 network/download는 0이고 배포하지 않았다.

## 격리 probe와 호스트 제약

권위 probe는 `/proc/net/dev`의 interface가 `lo` 하나이고 `/proc/net/route` 데이터 행이
0개인지를 검사한다. preflight 결과 `large_experiments_allowed=true`이며 cgroup readback은
다음과 일치했다.

```text
memory.max=268435456 (preflight/generator)
memory.high=201326592
memory.swap.max=0
cpu.max=100000 100000
pids.max=64
PROC_IFACES=lo,
PROC_ROUTE_ROWS=0
```

실행 argv는 `unshare -Unm --propagation unchanged -- <worker>`다. user service 안에서는
내부 uid/gid가 65534이고 uid_map/gid_map은 빈 값이지만, 외부 uid 1000 소유 파일 생성과
test executable 실행은 가능했다. cargo/rustup은 HOME을 설정하지 않고 설치된 offline
`CARGO_HOME`·`RUSTUP_HOME` 절대경로를 명시해야 실행됐다.

요구 문안의 `unshare -Unm --mount-proc`는 이 호스트에서 `mount /proc failed: Operation
not permitted`, 새 `mount -t sysfs sysfs /sys`도 AppArmor EACCES였다. root mapping과
map-current uid_map write도 user service 안에서 EPERM이었다. 제한/호스트 설정을 올리지
않았다. 상속된 `/sys/class/net`에는 호스트 장치가 보이므로 `sysfs_authoritative=false`로
보조 증거만 기록했다. 이는 `/proc` 권위 판정과 모순되지 않는다.

## fixture

| shape/target | actual bytes | S / D | SHA-256 |
|---|---:|---:|---|
| series 1MB | 1,008,642 | 116 / 1,392 | `628d6a4c7a7f1dc2d9b28ee7c6b243fd8f6ff5e0dbeff1c13141b399ebf6b435` |
| series 100MB | 100,001,836 | 11,505 / 138,060 | `43c523d7cd0a20ccbd1ca9185d19ab221a08ecb622d52a3b911d9cb1339481a9` |
| series 500MB | 500,007,676 | 57,525 / 690,300 | `9e70fd2871bb892ef3efc84a5bfff898694f32411609eaeef4550755e35b79ce` |
| summary-shape | 536,140,266 | 56,784 / 744,830 | `75a0b9e45b31f9f5581d64fae79eb6c25d15384d93b8c7bb03813d15663056e2` |

series fixture는 12 dates/series인 schema-only shape다. summary shape는 정본의 S/D와
date multiplicity를 맞추지만 실제 proof/error 문자열 분포가 아니므로 운영 대표성은 제한된다.
모든 생성기는 256MiB cgroup 안에서 성공했고 최대 `ru_maxrss`는 38,180KiB였다.

## build·validate·run 결과

최신 사용자 override에 따라 **build를 포함한 모든 child**에 memory.max=2,147,483,648,
memory.high=1,610,612,736, swap.max=0, CPU 1, jobs 1을 적용했다. Cargo lock SHA는 세
revision 모두 `99657a0f851d940960d3a7f563f667172118215fc8ec32416c82a0d4366e1a47`, archive patch
SHA는 `1eb7528205309da78ff519822cc9cc2b739909a5caf5e41e3f0121813443bae3`, helper SHA는
`7b03695839fe0208f6eb135f21a3611946ce146a0a7ac1b7130e5b8a20f485be`다.

| revision | wall | 결과 | 마지막 관측 |
|---|---:|---|---|
| `36a2a89f…` | 1,014.16s | `censored:memory_limit`; systemd `oom-kill`; binary 없음 | current≈1.671GB, peak≈1.672GB, high=279,015; cgroup 수거 전 counter에는 oom=0 |
| `7b211023…` | 1,820.01s | `censored:timeout`; binary 없음 | high pressure 아래 rustc 미완료 |
| `f2e052f8…` | 1,820.04s | `censored:timeout`; binary 없음 | high pressure 아래 rustc 미완료 |

그 전에 정본의 4GiB build 설정으로 시작한 시도는 사용자 최신 2GiB 제한과 충돌해 즉시
중단·기각했다. 마지막 raw는 current=3,333,824,512B, peak=3,334,213,632B,
memory.high events=27,485, oom=0이었다. 이 target/binary는 정상 결과로 채택하지 않았다.

세 revision 모두 archive patch/source/compiler 입력까지 검증했으나 test executable이
생기지 않았다. 따라서 각 validate의 Python 도구 검증은 성공했고 archive WAL/ledger/
eligibility/`m1_bench_` suite는 `not_run:build_not_available`이다. ledger/history/joint의
필수 114 cells(342 process runs)는 모두 같은 이유로 not_run이고 trace 세 건도
`not_run:build_not_available`이다. phase/CPU/heap/RSS/PSS/HWM/I/O/lock/cycle miss/tmp/
queue/pin/delta 측정값은 실행 가능한 binary가 없어 **unknown**이며 0으로 간주하지 않는다.
transport attempts와 fixture requests는 0이다.

## 판정식

| 판정 | 결과 | 근거 |
|---|---|---|
| H0 전량 I/O | unknown | 100/500MB projection/WAL child·trace 없음 |
| 합성 CPU 지배 | unknown | 3 process phase/total CPU 없음 |
| 합성 memory 지배 | unknown | matched PSS/live peak 없음 |
| worker 지연 주원인 | unknown | joint 표본 없음 |
| retained 증가 후보 | unknown | warm5→20 표본 없음 |
| 최종 지배/보조/기각 | **미확정** | 완주 조건 미충족; 누락값 보간·외삽 없음 |

2GiB 하에서 release test build가 완주 가능한 별도 toolchain/link 설정 또는 정본이 승인한
더 작은 build 표면이 다음 선행조건이다. 메모리 제한을 올리거나 운영 원장을 쓰는 것은
대안이 아니다.

## 검증과 재현

```text
python3 -m unittest discover -s scripts/m1-ledger-bench -p 'test_*.py' -v
# Ran 9 tests — OK
python3 -m py_compile scripts/m1-ledger-bench.py scripts/m1-ledger-bench/*.py  # exit 0
ruff check scripts/m1-ledger-bench.py scripts/m1-ledger-bench                # exit 0
rustfmt --edition 2021 --check scripts/m1-ledger-bench/m1_bench.rs           # exit 0
git diff --check                                                              # exit 0
```

정본 §10.3의 preflight→generate(series+summary)→build×3→validate×3→ledger/history/
joint×3(repetitions=3 계획)→trace×3→summarize 순으로 호출했다. 원시 대형 source/fixture/
target와 50ms proc/cgroup log는 `/tmp/m1-measure.rs7faP/`에 있다. 보존본에는 manifest,
case status, patch, guard 결과/마지막 cgroup 표본을 둔다.

```bash
python3 scripts/m1-ledger-bench.py summarize --input /tmp/m1-measure.rs7faP \
  --output /tmp/m1-measure.rs7faP/summary-rerun.json --criteria m1-a-v2
```

두 summary에서 `created_at`만 제거한 JSON은 `cmp` exit 0으로 동일했고, 둘 다 planned
114/status 114 not_run/transport 0/판정 unknown을 냈다.
