# N14-B0 마지막 시세 영속 저장 계측 보고

## 결론

제품 영속 저장을 켜지 않은 테스트 전용 후보에서 전종목·전축·체결/호가를 전개하면
**123,660키**, 체크포인트 한 벌 **122,124,466 B**, checkpoint+journal+tmp 동시
논리 **366,373,398 B**·실할당 **366,387,200 B**였다. 전량 복구 5회는 p50
**3.705초**, max **3.955초**, 프로세스 최대 RSS max **423,682,048 B**였다. 1초
coalesce 타이머 뒤 전량을 한 번에
journal fsync한 writer 내구 지연은 p95 **1.152초**, max **1.154초**였다.

따라서 정본의 초기 1초는 **flush 예약 주기**로는 유지할 수 있지만 **내구 완료 max
1초**로 쓰면 이번 최악 전량-dirty 자극에서 실패한다. 제품 단계 후보 합격값은 p95
1.25초/max 1.5초로 분리한다. 이 보고서는 숫자와 후보 상수만 낸다. 제품 schema,
writer/reader, mount, compose, Redis, 응답 계약은 변경하거나 활성화하지 않았다.

## 여섯 계측 항목

| 항목 | 조건 | 실측 | 판정 |
|---|---|---:|---|
| 키 cardinality | KR 4,306 × 3축 × 2종 + US 12,228 × 4세션 × 2종 | **123,660** | trade 61,830 + orderbook 61,830 |
| 체결 레코드 bytes | 최대 필드폭, 비압축 compact JSON, 61,830건 | p50 **760** / p95 **806** / max **808 B** | 4 KiB record cap 안 |
| 호가 레코드 bytes | 최대 10단, 비압축 compact JSON, 61,830건 | p50 **1,182** / p95 **1,325** / max **1,327 B** | 4 KiB record cap 안 |
| 동시 디스크 | 전량 checkpoint + 전량 journal + 새 checkpoint.tmp | 논리 **366,373,398 B**; ext4 실할당 **366,387,200 B** (349.41 MiB) | 1 GiB directory cap 안 |
| restore | 새 Go child 5회, 파일 decode→5튜플 map 전량 적재 | p50 **3.705 s** / p95=max **3.955 s** | 5초 합격값 안 |
| restore RSS | Linux `ru_maxrss`를 bytes로 환산, 위 5회 | p50 **413,372,416 B** / max **423,682,048 B** (404.05 MiB) | 512 MiB 합격값 안 |
| writer 지연 | 123,660키×2 update→키별 coalesce, 1초 tick, 122,124,466 B journal fsync | p50 **1.136 s** / p95 **1.152 s** / max **1.154 s** | 제안 p95 1.25초/max 1.5초 안; 내구 max 1초 주장은 실패 |

키 세부 전개는 다음과 같다.

| 시장·종류 | 키 수 |
|---|---:|
| KR trade — krx/nxt/unified | 12,918 |
| KR orderbook — krx/nxt/unified | 12,918 |
| US trade — daytime/premarket/regular/after | 48,912 |
| US orderbook — daytime/premarket/regular/after | 48,912 |

restore 원시 표본은 elapsed µs
`[3641379,3650179,3704545,3824011,3954615]`, process max RSS bytes
`[409595904,412459008,413372416,417501184,423682048]`다. 각 child는
`GOMAXPROCS=1`이며 프로세스 시작은 격리했지만 OS page cache를 drop하지 않았으므로
**호스트 재부팅 cold-cache 수치로 확대하지 않는다.** 이 단계의 복구 판정은 동일 ext4에서의
프로세스 재기동 수치다.

## 정본에 넣을 후보 상수·합격값

| 이름 | 후보값 | 이번 실측 대비·적용 규칙 |
|---|---:|---|
| `LAST_QUOTE_MAX_KEYS` | **200,000** | 123,660의 1.62배. 초과 키는 무제한 map에 넣지 않고 bounded 오류+durable lag 표시 |
| `LAST_QUOTE_MAX_RECORD_BYTES` | **4,096 B** | max 1,327B의 3.09배. 초과 record는 해당 키만 거부하고 watermark를 전진시키지 않음 |
| `LAST_QUOTE_MAX_DIR_BYTES` | **1,073,741,824 B (1 GiB)** | 실할당 동시 366,387,200B의 2.93배. last-good 삭제로 공간을 맞추지 않음 |
| `LAST_QUOTE_MAX_DIRTY_PAYLOAD_BYTES` | **268,435,456 B (256 MiB)** | 전량 journal 122,124,466B의 2.20배. key cap과 독립 적용 |
| `LAST_QUOTE_FLUSH_INTERVAL` | **1 s** | 예약 주기. 이것만으로 내구 지연 1초를 주장하지 않음 |
| `LAST_QUOTE_DURABLE_LAG_P95` | **≤ 1.25 s** | 이번 1.152초 대비 8.5% 여유 |
| `LAST_QUOTE_DURABLE_LAG_MAX` | **≤ 1.50 s** | 이번 1.154초 대비 30.0% 여유 |
| `LAST_QUOTE_RESTORE_MAX` | **≤ 5 s** | 이번 max 3.955초 대비 26.4% 여유, 현행 123,660키 fixture 기준 |
| `LAST_QUOTE_RESTORE_MAX_RSS` | **≤ 536,870,912 B (512 MiB)** | 이번 max 423,682,048B 대비 26.7% 여유, 현행 fixture 기준 |
| `LAST_QUOTE_HEALTHY_CRASH_LOSS_MAX` | **≤ 1.50 s** | 마지막 성공 fsync watermark 이후 정상 디스크·갑작스런 프로세스 종료에 한정 |

디스크 오류 중에는 1.5초 유실 상한을 주장하지 않는다. 합격 계약은 **성공한 fsync까지만
watermark를 전진**시키고, 실패 뒤 dirty key/bytes cap 안에서 지연을 명시하다 cap에 닿으면
bounded 실패하는 것이다. 즉 오류를 성공으로 보고하거나 무제한 큐로 바꾸는 구현은 이 후보값과
무관하게 불합격이다.

`MAX_KEYS`와 `MAX_RECORD_BYTES`를 단순 곱한 모든 레코드가 동시에 4 KiB라는 가정은 이번
fixture 분포가 아니므로, directory cap은 실제 파일 bytes를 별도로 계수한다. catalog나 record
schema가 바뀌면 세 cap을 독립적으로 다시 계측해야 한다. 200,000키에서 restore 시간/RSS가
자동으로 5초/512MiB를 만족한다고 확대 해석하지 않는다.

## fixture와 재현 규약

입력 profile은 기준 HEAD `7084a130b7539ad2fef6b40c37c589ec006c687c`에서 다음 catalog를
읽어 고정했다. 러너는 운영 data 파일을 다시 읽지 않고 아래 count/분포와 seed를 소스에 박아
동일 입력을 재생한다.

| catalog | SHA-256 | 고정 profile |
|---|---|---|
| `data/shared/catalog/kr/symbols.json` | `a6dc0ee8e2e21bf7f9c9949c639ff02c39e90a665c7241139be13c04c79b248b` | 4,306; KOSPI 2,483/KOSDAQ 1,823; code 6자 |
| `data/shared/catalog/us/symbols.json` | `0a9a64c17e832b93dda7da989b88882fd197fc97408c5c1596a0d52fb29a7ea4` | 12,228; AMS 4,580/NAS 5,234/NYS 2,414; ticker 길이 1:21, 2:278, 3:2,775, 4:8,634, 5:520 |

- seed: `20260908`
- symbol 생성: KR은 6자리 순번, US는 길이 bucket별 seed-offset base-26 대문자. 시장 count는
  위 profile과 정확히 일치시킨다.
- 값 fixture: `docs/broker-apis/ls-sec-openapi-tr-field-spec-ko.md`의 S3_/US3/GSC 및
  UH1/GSH 필드폭을 따라 체결 가격·수량과 10단 가격·잔량을 최대 자릿수로 채운다.
- candidate record: 5튜플, 원 market, `observed_at`, `durable_at`, 현행 정규화 필드 모양의
  payload를 가진 **테스트 전용 compact JSONL**. 압축하지 않는다. 제품 schema 확정이 아니다.
- 순서: catalog → 축 → `trade,orderbook`; 각 JSON 뒤 LF를 붙인다.
- 전개 JSONL SHA-256: **`f286ffa0d187fdd03c2595590e472150afe32b763aec612cde5bd24d45f49b26`**.
- runner SHA-256: feed `8cc9271ae86501e1a5a1eed8ec1d3bcfa564dcb8aeace571921dc7c0fb27f1b0`,
  gateway `64bad2204b5df42796cba3ae2948b69c46edb1baefa566ec1b03d9dd77cb95ec`.
- 외부·브로커·키움·Redis 호출: **0**. 파일은 `testing.TempDir` 아래에서만 만들며 자동 제거한다.

출력은 각 테스트가 한 줄 `N14B0_METRIC <json>`으로 낸다. 공통 schema는
`n14-b0-measurement-v1`이고 `measurement`는 다음 셋이다.

| measurement | 필수 출력 |
|---|---|
| `cardinality_record_bytes` | fixture seed/digest/source digest, 시장·종류별 key 수, kind별 count/p50/p95/max bytes |
| `writer_flush_latency` | key/update/coalesced 수, interval, update/flush/fsync µs, journal bytes, latency p50/p95/max |
| `concurrent_disk_restore` | 세 파일의 논리/`st_blocks*512` 실할당 bytes와 합계, restore raw samples+통계, process max RSS raw samples+통계 |

두 러너는 독립 구현이지만 전개 digest를 서로 대조해 동일 fixture가 아니면 restore 테스트가
실패한다. percentile은 nearest-rank이며 5회 restore의 p95는 max와 같다. writer는 record를
update 경계에서 미리 직렬화한 dirty map을 가정한다. 제품 writer가 flush 경계에서 직렬화하거나
다른 codec/compression을 쓰면 writer 지연·record/disk bytes를 다시 재야 한다.

## 측정 환경

| 항목 | 값 |
|---|---|
| 시각 | 2026-09-08 12:39 KST |
| host/kernel | `better0101-Standard-PC-Q35-ICH9-2009`, Linux `7.0.0-31-generic`, x86_64 KVM |
| CPU | AMD EPYC 7352, online 16 vCPU; Go parent writer는 단일 goroutine, restore child `GOMAXPROCS=1` |
| memory | MemTotal 65,770,636 kB; 계측 전 MemAvailable 52,446,812 kB |
| Go | `go1.22.2 linux/amd64`; 두 module 선언 go 1.22.x |
| scratch FS | `/tmp` = ext4, `rw,nosuid,nodev,relatime` |
| build/network | `GOCACHE=/tmp/n14b0-go-cache`, `GOPROXY=off`, `GOSUMDB=off`, `GOTOOLCHAIN=local`, package `-p 1` |

## 네 단계 검증 기록

### 작업 중 — 변경 표면

요청문 그대로의 첫 feed 명령은 샌드박스 기본 Go cache가 read-only라 테스트 선택 전에 실패했다.

```text
$ (cd apps/open-trading-api/ls-market-feed && go test ./... -run '^TestN14B0' -count=1 -v)
open /home/better0101/.cache/go-build/...: read-only file system
```

동일 필터에 허용된 `/tmp` cache와 offline 변수를 지정해 재실행했다.

```text
$ (cd apps/open-trading-api/ls-market-feed && GOCACHE=/tmp/n14b0-go-cache GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local go test -p 1 ./... -run '^TestN14B0' -count=1 -v)
TestN14B0KeyCardinalityAndRecordBytes PASS
TestN14B0WriterFlushLatency PASS
PASS; 2 top-level tests, 0 skipped, ok 4.580s

$ (cd apps/open-trading-api/api-gateway-go && GOCACHE=/tmp/n14b0-go-cache GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local go test -p 1 ./marketdata -run '^TestN14B0' -count=1 -v)
TestN14B0ConcurrentDiskAndRestore PASS
PASS; 1 top-level test, 0 skipped, ok 21.029s
```

필수 테스트 수는 feed 2, marketdata 1이며 0 selected·필수 skip은 없었다.

### 커밋 직전 — 전체 검사 한 번

```text
$ scripts/validate-all.sh --full
repository contracts 265 passed
backtester/contracts 305 passed
broker/context API index PASS
candle-store recursive integrity PASS
env contracts PASS
generated drift explicit allowlist diff 0
embedded strict TZ: 11 suites × 4 zones PASS
shell contracts 4/4 PASS
Rust: 921 passed, 0 failed, 2 ignored
P0 startup WAL: 0/1/3 coordinates -> exact 0/1/3 CSV opens; readiness 200
Clippy: actual 181, allowed 181, 신규·증가 0
Go: all four modules PASS (marketdata 21.403s, ls-market-feed 5.898s)
Ruff: actual 0, allowed 0
TypeScript 3 packages PASS; E2E discovery PASS
strategy_builder frontend: 303 passed, 0 failed, 0 skipped
✅ validate-all full: 모든 검증 통과

$ scripts/tz-matrix-test.sh all --strict
feed/gateway/screener/context/agents/backtester/keepalive/nxt-calendar/
engine/context-full/agents-full × UTC/Asia-Seoul/America-New_York/Pacific-Kiritimati
✅ 11 suites × 4 zones all passed; skip/uniform failure/flaky 0
```

`validate-all --full`과 독립 strict TZ는 각각 **한 번** 실행했다. 원본 로그는
`/tmp/n14b0-validate-all.log`, `/tmp/n14b0-tz-matrix.log`에 있으며 커밋 산출물은 아니다.

### 검수 — 다음 잡

전체 검사는 다시 돌리지 않는다. 위 세 `N14B0_METRIC`을 같은 명령으로 표본 대조하고,
fixture digest·5튜플 유일성·cap 경계·page-cache/cold-start 한계를 반례로 검수한다.

### 배포 게이트

**해당 없음.** N14-B0는 계측 전용이며 배포·compose 수정·mount 추가·영속 저장 활성화를 하지 않는다.
따라서 NXT cutover를 포함한 배포 게이트 명령도 실행하지 않는다.

## 변경·비변경 경계

신규 파일은 feed 계측 테스트, gateway restore 계측 테스트, 이 보고서뿐이고 공통 규칙에 따라
`CHANGELOG.md`에 Codx 기록 한 줄을 추가했다. 서비스 구조·동작은 바뀌지 않아 구조도에는 새
서비스 항목을 만들지 않았다. 운영 Redis, broker API, 주문, 키움, compose, 컨테이너, mount,
`include_stale`, snapshot DTO, 프런트에는 접근하거나 변경하지 않았다. checkpoint/journal/tmp는
모두 테스트 임시 파일이며 영속 산출물이 아니다.
