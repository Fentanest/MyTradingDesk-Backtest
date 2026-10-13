# W-E 구현 보고 — 2026-09-21

초기 인계 당시 상태(후속 W-E-b/W-E-c에서 해소): **미완료 (`ownership_confirmation_pending`)**. 공유 `w-e` worktree에 구현 담당이 인지하지 못한 커밋 `3585f2e2`가 2026-09-21 03:25:58 KST에 생성된 사실을 확인해 제품 쓰기와 검사를 중단했다. reset·clean은 하지 않았다.

## 소스와 변경 상태

| 항목 | 값 |
|---|---|
| 기준 | `6d374245283d1080e00c04155e8d660989515eb3` |
| 출처 미확인 커밋 | `3585f2e2e62a97c1648362cfe4d4c5c028b79ea6` — `N14 E0 배치 계측 하네스 추가` |
| Sol 작성 커밋 | `25910826728f4652eee19674690e303296622c78` — `N14 E0 격리 계측 하네스를 추가한다` |
| clean harness digest | `e294da472140831c33292217876152000475a17b7aee073b039790c5059fadeb` |
| 미커밋 handler digest | `04487be36bec97dc0b26ae3050cc6c8e02ffbe393f2ef947097e47e9d63354bc` (`+36/-4`, 응답 직렬화 O(n²) 제거와 concurrency gate 시도) |

Rust batch 소비자는 착수하지 않았다. `series_fetch.rs`만으로 primary/auxiliary/self-series의 여러 종목 회차 공유를 호출부에 연결할 수 없으며 `watch_bot/evaluation.rs`와 runtime context 호출 계약의 최소 소유 확대 여부가 확인 대기 중이다. 전역 시간 버킷 캐시는 만들지 않았다.

## 계측 환경과 결과

격리 Redis `mtd-test-redis-w-e`를 `127.0.0.1:6420`, DB 15로 새로 생성했다. 운영 Redis·운영 컨테이너에는 접근하지 않았다. 소유 확인 전 다른 작업 가능성을 배제할 수 없어 컨테이너 제거는 보류했다.

load gate의 직접 관측은 각각 03:21:24 KST `5.18`, 03:21:54 `4.44`, 03:27:08 `3.52`였고 `validate-all.sh` 동시 실행이 없었으나 별도 원로그가 없어 미확인으로 둔다. `/tmp/w-e-e0-readiness.log`에는 03:26:39 `3.13`, validate-all 없음, 격리 Redis PONG이 있으나 이 로그의 작성 provenance는 미확인이다.

아래 1잡 표도 **표본 관측이며 정책 근거로는 미확인**이다. cold phase가 phase당 client/app을 한 번만 만들어 첫 iteration만 unprimed이고 뒤 19회는 warm이므로 cold 20+ 요건을 충족하지 않는다. hop은 실제 요청 카운터가 아니라 `ceil(200/batch)` 계산값이다.

| batch | 혼합 cold p95 / p99 ms | 예상 hop | CPU user/system ms | RSS bytes | response bytes | 누락 |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 232.764 / 240.087 | 200 | 4618.103 / 629.291 | 17,903,616 | 2,094,548 | 0 |
| 25 | 138.852 / 140.429 | 8 | 3842.711 / 213.845 | 24,498,176 | 2,056,532 | 0 |
| 50 | 141.512 / 143.644 | 4 | 3557.443 / 360.861 | 24,752,128 | 2,055,740 | 0 |
| 100 | 144.079 / 144.454 | 2 | 3061.154 / 556.006 | 26,038,272 | 2,055,344 | 0 |
| 200 | 130.892 / 137.679 | 1 | 2770.563 / 498.892 | 26,320,896 | 2,055,146 | 0 |

2잡은 batch 1 cold에서 40회 중 28회, 이후 모든 batch/phase에서 40회 중 40회가 실패했다. 하네스가 실패 사유를 기록하지 않아 이 구간의 p95/p99·CPU/RSS는 정책 근거로 사용할 수 없다. 1잡도 위 cold 혼합과 계산 hop 때문에 정책 근거로 쓸 수 없다. 초기 계측은 HTTP 200만 성공으로 세어 code status 실패를 놓쳤으므로 무효다. 순수 계측도 뒤의 하네스 revision으로 대체되어 재실행이 필요하다.

## 검사 증거

| 검사 | 처리/결과 | 선택·exit | 원로그 |
|---|---|---:|---|
| E0 순수 변환 | 새 실행/대체됨 | 1 / 0 | `/tmp/w-e-e0-pure.log` |
| E0 최초 수송 | 새 실행/무효(HTTP status만 검사) | 1 / 0 | `/tmp/w-e-e0-transport-before.log` |
| E0 교정 수송 | 새 실행/표본만 관측(cold 혼합·hop 계산값, 2잡 실패) | 1 / 0 | `/tmp/w-e-e0-transport-corrected.log` |
| 최초 harness compile | 출처 미확인/실패(기본 Go cache read-only) | 1 / 1 | `/tmp/w-e-e0-harness-compile.log` |
| harness compile retry | 출처 미확인/통과 | 1 / 0 | `/tmp/w-e-e0-harness-compile-retry.log` |
| readiness | 출처 미확인/관측 | load/process/redis / 0 | `/tmp/w-e-e0-readiness.log` |
| 별도 transport | 출처 미확인/통과 보고 | 1 / 0 | `/tmp/w-e-e0-transport.log` |
| 동시 writer 조사 | 읽기 전용/통과 | 5 / 0 | `/tmp/w-e-fresh-root-concurrent-writer.log` |
| Sol handoff | 출처 미확인 | 1 / 0 | `/tmp/w-e-fresh-sol-handoff.log` |

각 로그 첫 줄에는 대상 SHA, 명령, 선택 수, exit가 있다. 교정 로그는 미커밋 handler를 포함하므로 source SHA256도 기록했다. `go test ./handlers ./marketdata`, Rust `n14_e_`, cargo 관련 검사, `git diff --check`, 최종 `validate-all --full`은 미실행이다.

## 정책과 F cap

정책 초기값은 **미제안**이다. 이유는 2잡 수송 계측 실패 원인이 미분류이고, 단일 종목 writer cap 1,560봉 표본의 최신 순수 계측이 아직 없으며, exact-code 최소 envelope floor와 실제 concurrency enforcement가 최종 증거로 닫히지 않았기 때문이다. 따라서 compose에 `MARKET_CANDLE_BATCH_POLICY_JSON` 활성값·placeholder·주석을 추가하지 않았고 미설정 503을 유지한다.

F cap도 **미제안**이다. Rust batch 소비자와 동일 fixture 재측정이 없으므로 Go/Rust/env/UI cap을 변경할 근거가 없다. 현행 `max_codes ≤ 200`만 유지한다.

## 재개 조건

`3585f2e2`의 작성 소유와 현재 handler 미커밋 변경의 인수 여부를 확정한 뒤, 하네스에 실제 hop과 실패 reason을 기록하고 cold/warm 20+ 및 2잡을 다시 측정해야 한다. 그 결과로 정책 후보를 제안한 뒤 Rust 소비자 구현, 같은 fixture 재측정, F cap 제안 순서로 진행한다.

## W-E-b — 단독 작성자 인계 후 완료

앞 절은 당시 중단 상태의 기록으로 보존한다. 이후 사용자 지시로 `3585f2e2`와 `25910826`을 모두 W-E 산출물로 인수했고, 단독 작성자로 하네스 결함 수정과 Rust 소비자 연결을 계속했다.

### 구현과 커밋

| 단계 | 커밋 | 내용 |
|---|---|---|
| 하네스 교정 | `6da131f1270e4e95b2a8facfeb9f6924e5db6faa` | cold iteration별 app/client 재생성·client pool Close, 실제 HTTP attempt/pipeline 호출, 실패 reason, concurrency gate와 O(n) 응답 cap 산정 |
| E 소비자·평가 연결 | `bad1a9c98c6e187f473183351b3e79ecec81280d` | POST batch-only Rust 소비자, bytes cap-before-deserialize, chunk/cycle deadline, typed status/provenance, J/NX/UN 축, 평가 회차 공유 |
| 경계 검사 | `a3cc0451e4b80bbdfda67735be0a02c78151bafa` | 404/413 fallback 금지·chunk timeout 취소·응답 cap 검사 |
| 누적 cap·공유 검사 | `59308e006374c2ee8157ce575707b16dfb676c4f` | Content-Length 없는 다중 chunk 누적 cap, cycle deadline, batch 공유와 checked status 전달 검사 |
| 실제 auxiliary 공유 검사 | `b4120c809837be65743b476e665e7b75d1e14e75` | prefetched 회차 결과를 runtime auxiliary context가 추가 HTTP 없이 소비하고 typed 오류를 유지하는 통합 검사 |

`watch_bot.rs`, compose 활성값, 운영 Redis/컨테이너, 실브로커·실주문은 건드리지 않았다. `watch_bot/evaluation.rs`는 지시서의 확대 소유 범위에서만 수정했다. `marketdata/client.go`의 `Close`는 cold cell 사이 Redis pool 누수를 없애기 위한 범위 결정 (a)의 최소 연결 변경이다.

### 교정 계측

> W-E-c 정정: 아래 pre 표는 **소스 미확인·참고**다. `/tmp/w-e-b-transport-pre.log`의 HEAD는 `25910826`이지만 실제 출력에는 그 커밋에 없는 하네스 필드가 있고 미커밋 소스 digest가 없다. 정책 및 성능 근거는 소스가 식별된 post만 사용하며 pre/post 개선율을 산출하지 않는다.

격리 대상은 `mtd-test-redis-w-e`, `127.0.0.1:6420/15`이며 fixture는 200 codes × 50 bars다. cold는 iteration 20회마다 새 Fiber app과 Redis client를 만들고 닫는다. package-global feed-axis cache는 재생성하지 않으므로 여기서 cold는 연결/app cold를 뜻한다. CPU user/system은 각 cell의 누적 CPU 시간 차이이고 RSS는 cell 종료 시 프로세스 RSS로 peak가 아니다. bytes는 job-cycle당 평균 응답 bytes, `http_attempts`와 `pipeline_calls`는 cell 전체 실제 횟수다.

| jobs | batch | phase | p95 / p99 ms | HTTP / pipeline | CPU user / system ms | RSS bytes | bytes/job | missing | failure reasons |
|---:|---:|---|---:|---:|---:|---:|---:|---:|---|
|1|1|cold|207.657 / 209.865|4000 / 4000|4545.751 / 546.059|18,784,256|2,094,548|0|{}|
|1|1|warm|207.608 / 208.400|4000 / 4000|5722.701 / 619.386|21,700,608|2,094,548|0|{}|
|1|25|cold|136.314 / 148.206|160 / 160|3979.700 / 207.555|24,256,512|2,056,532|0|{}|
|1|25|warm|135.440 / 135.555|160 / 160|3829.644 / 225.008|24,731,648|2,056,532|0|{}|
|1|50|cold|139.373 / 142.820|80 / 80|3712.674 / 312.819|25,333,760|2,055,740|0|{}|
|1|50|warm|132.459 / 141.735|80 / 80|3569.643 / 395.969|23,642,112|2,055,740|0|{}|
|1|100|cold|139.790 / 146.964|40 / 40|3219.896 / 578.142|24,174,592|2,055,344|0|{}|
|1|100|warm|135.040 / 138.137|40 / 40|3144.079 / 538.471|25,444,352|2,055,344|0|{}|
|1|200|cold|131.342 / 137.970|20 / 20|2858.803 / 545.838|27,746,304|2,055,146|0|{}|
|1|200|warm|128.373 / 129.347|20 / 20|2763.597 / 476.226|28,880,896|2,055,146|0|{}|
|2|1|cold|264.278 / 265.560|8000 / 8000|11636.077 / 1518.108|27,463,680|2,094,548|0|{}|
|2|1|warm|235.532 / 240.796|8000 / 8000|11700.670 / 1137.597|30,224,384|2,094,548|0|{}|
|2|25|cold|152.691 / 159.501|320 / 320|7985.207 / 578.712|35,500,032|2,056,532|0|{}|
|2|25|warm|159.015 / 160.934|320 / 320|8083.124 / 637.105|30,253,056|2,056,532|0|{}|
|2|50|cold|157.677 / 159.263|160 / 160|7410.370 / 862.011|34,377,728|2,055,740|0|{}|
|2|50|warm|156.854 / 160.387|160 / 160|6835.141 / 1012.395|32,124,928|2,055,740|0|{}|
|2|100|cold|150.885 / 157.910|80 / 80|6280.726 / 880.725|34,840,576|2,055,344|0|{}|
|2|100|warm|160.831 / 166.678|80 / 80|6290.832 / 949.286|32,092,160|2,055,344|0|{}|
|2|200|cold|150.590 / 151.155|40 / 40|5740.086 / 832.742|36,421,632|2,055,146|0|{}|
|2|200|warm|144.015 / 151.874|40 / 40|5796.601 / 838.767|46,276,608|2,055,146|0|{}|

이전 2잡 실패는 당시 하네스가 reason을 버렸으므로 소급 분류할 원자료가 없다. 교정 하네스의 동일 matrix에서는 600 job-cycle 모두 성공했고 reason 분포는 `{}`였다. deterministic 반례는 HTTP 503 `batch_concurrency_exhausted`와 transport timeout을 서로 다른 reason으로 기록하고 실제 reader 호출을 hop으로 센다.

최종 커밋 재측정(`/tmp/w-e-b-transport-post.log`)도 20 cells·600 job-cycle 전부 성공했다. post p99 범위는 cold 129.795–263.449 ms, warm 135.897–237.565 ms였고 모든 cell에서 HTTP attempt=실제 pipeline call, missing=0, failure reason=`{}`였다. 04:02:22 gate의 load 7.36 때문에 대기한 뒤 04:08:51 load 4.93·validate-all 없음에서 측정을 시작했다.

최종 Go handler→Redis 재측정의 2잡 cold 비교는 다음과 같다. `hop`은 cell 전체 실제 pipeline 호출이며 job-cycle당으로는 각각 200/8/4/2/1이다. Rust-only 검사 커밋이 뒤에 추가됐지만 Go handler·Redis 하네스 소스는 동일하므로 이 결과를 재사용한다.

| batch | pre p95/p99 ms (소스 미확인·참고) | post p95/p99 ms | post hop | post CPU user/system ms | post RSS bytes | bytes/job | 실패 reason | load 1m |
|---:|---:|---:|---:|---:|---:|---:|---|---:|
|1|264.278/265.560|251.126/263.449|8000|11640.070/1456.694|25,821,184|2,094,548|{}|4.93|
|25|152.691/159.501|150.482/158.575|320|7734.736/519.941|36,679,680|2,056,532|{}|4.93|
|50|157.677/159.263|156.036/159.810|160|7154.624/724.430|34,426,880|2,055,740|{}|4.93|
|100|150.885/157.910|150.637/151.578|80|6417.673/928.783|36,302,848|2,055,344|{}|4.93|
|200|150.590/151.155|146.395/148.855|40|5762.944/862.765|44,322,816|2,055,146|{}|4.93|

### 정책 초기값과 F cap 제안

채택 대기 후보는 `revision=n14-e0-w-e-b1`, `max_codes=200`, `max_bars=1560`, `max_body_bytes=65536`, `max_response_bytes=67108864`, `timeout_ms=5000`, `concurrency=2`다. 200-code/50-bar 응답은 약 2.06 MB이고 단일 1,560-bar 표본은 314,941 bytes다. 소스가 식별된 post p99 최대 263.449 ms에 비해 5 s는 약 18.98배인 후보이며, 이 비율 자체가 최대 조합 성능 보증은 아니다. 이 값은 보고 제안이며 compose에는 활성값·placeholder·주석을 넣지 않아 미설정 503을 유지한다.

F cap은 기존 universe 기본값 50과 hard ceiling 200을 그대로 유지하고, Rust batch가 한 회차의 같은 종목 결과를 공유한 뒤 최대 200개씩 chunk하도록 제안한다. 새로운 universe 기본값이나 200 초과 확대는 제안하지 않는다. `max_bars ≤ 1560`, 응답 64 MiB, chunk 5 s, cycle 15 s도 모두 제안일 뿐이며 compose/UI 활성값은 바꾸지 않았다.

수송 matrix는 code당 50 bars이고, 1,560 bars는 단일 code 순수 직렬화 표본뿐이다. 따라서 이 결과는 200 codes × 1,560 bars의 latency나 전량 수용을 증명하지 않는다. 64 MiB cap을 넘는 조합은 exact-code별 `limit_exceeded`로 축소되는 계약이며 F 제안은 이 제한을 전제로 한 보수적 hard cap이다. pre/post 모두 Go handler→Redis pipeline 하네스 측정으로 Rust 전체 평가 cycle latency 측정은 아니다.

### 검사와 남은 한계

| 검사 | 결과 | 증거 |
|---|---|---|
| load gate (pre) | 03:45:10 KST load 3.92, validate-all 없음 | `/tmp/w-e-b-load-gate.log` |
| 교정 수송 matrix (pre) | 소스 미확인·참고; 출력은 20 cells·600 cycles·failure 0 | `/tmp/w-e-b-transport-pre.log` |
| 최종 수송 matrix | 20 cells PASS, 600 cycles, failure 0 | `/tmp/w-e-b-transport-post.log` |
| Go N14E | 8 selected, 7 PASS + Redis 미설정 transport 1 SKIP | `/tmp/w-e-b-go-final.log` |
| Rust series_fetch 관련 최종 HEAD | 34 PASS | `/tmp/w-e-b-rust-series-final-head.log` |
| Rust N14 E 경계 | 8 PASS | `/tmp/w-e-b-rust-n14-final.log` |
| Go handler 전체 | PASS (ignored archive fixture 공급 후) | `/tmp/w-e-b-go-handlers-final.log` |
| Rust 전체 series_fetch 첫 실행 | 44 PASS, 9 FAIL | `/tmp/w-e-b-rust-series.log` |
| N17 실패 단독 재현 | 1 FAIL (`closed_no_row` 기대 200, 실제 503) | `/tmp/w-e-b-rust-n17-isolated.log` |
| git diff check | PASS | `/tmp/w-e-b-diff-check.log` |
| Redis 제거 확인 | 이름 필터 결과 없음 | `/tmp/w-e-b-redis-cleanup.log` |

전체 `series_fetch::` 실패 중 첫 N17 503은 `freshness::load_proven`이 빈 fixture root에서 `historical_authority_unavailable`을 내며 store route가 503을 반환하는 현 통합 소스의 fixture/proof 불일치로 분석했고 단독 재현했다. 별도 baseline checkout 실행은 하지 않았으므로 baseline 재현이라고 쓰지 않는다. 뒤 7건은 그 테스트의 전역 mutex poison 연쇄다. 나머지 1건은 batch typed `empty`로 바뀐 기대를 수정한 뒤 최종 관련 34건이 통과했다. 전체 `validate-all --full`과 통합 후보 검사는 통합 단계로 이월한다. `/tmp/w-e-b-go-focused.log`는 첫 줄의 미지원 negative-lookahead 명령 표기가 실제 실행과 달라 증거에서 제외하며 `/tmp/w-e-b-go-final.log`가 이를 대체한다.

격리 Redis 컨테이너 `mtd-test-redis-w-e`는 최종 계측 뒤 제거했고 이름 필터 재조회가 빈 결과임을 확인했다.


## W-E-c — 새 batch 수송 4TZ·계측 보완

상태: **W-E-c 요청 범위 완료·정책 미채택·최종 통합 검사는 이월**. 대상 `w-e`, 시작 HEAD `b4120c809837be65743b476e665e7b75d1e14e75`, clean 확인. 제품·fixture 단독 작성자는 명시 지정 `gpt-5.6-sol` 구현 잡이며, 상위 잡은 원문·커밋 대조와 이 보고서/JSON 유지보수만 수행한다. 최초 읽기 전용 하위 잡은 제품 쓰기 없이 중단한 뒤 모델을 명시한 fresh 구현 잡으로 인계했다.

### 기존 보고 정정과 근거

- **pre는 소스 미확인·참고**: 원로그 HEAD `25910826`과 추가 계측 필드가 일치하지 않고 미커밋 digest가 없어 정책 근거에서 제외한다. pre 숫자는 원기록으로 보존한다. post `a3cc0451` → W-E-c 시작 HEAD의 handler·reader·client·하네스 diff는 0이다. post 20 cells·600 job-cycles·누락 0만 기존 성능 근거로 재사용한다. cold는 iteration마다 app/client 재생성이며 Redis 데이터·전역 axis cache cold가 아니다. 기존 RSS는 종료 시 RSS이며 peak가 아니다.
- **display wrapper 정정**: 기준 `6d374245`부터 해당 Rust display `unwrap_or_default` 오류 흡수 wrapper는 없다. 기준 checked 함수 안의 JSON rows 배열에 대한 `unwrap_or_default`와 혼동하면 안 된다. W-E가 display wrapper를 삭제했거나 그 보존 검사를 통과했다는 주장은 하지 않는다. Go legacy GET은 유지됐다. 근거 `/tmp/w-e-c-evidence-corrections.log`.
- **N17 503 대조(코드 변경·새 실행 없음)**: W-E의 `series_fetch/n17_tests.rs`는 `7df66273^`와 동일하고, `integ-1`의 확인 시점 HEAD는 `7df6627360417618de8c8d0c60448e86c6b1711c`다. 해당 커밋은 HTTP helper에 시장 달력과 `005930`의 D/W/1m 과거 봉을 쓰고, 정상 이력 봉 1개가 더해진 기대를 정확히 확인한다. W-E의 빈 root → `HistoricalAuthorityProof::capture` 필수 market ledger 없음 → `freshness::load_proven` 오류 → store route 503 경로를 직접 보완하는 수정이다. N17 fixture·reader·proof loader·route는 W-E 기준 `6d374245`와 같으므로 W-E 신규 회귀로 볼 코드 근거가 없다. **코드 대조상 기존 결함의 해소에 대응**하며 `7df66273`을 W-E로 가져오지 않았다. `/tmp/integ-1c-n17-repair-suite-final.log`에서 13 PASS 출력은 확인했지만 첫 줄이 수리 전 `6d374245`이고 미커밋 digest·명령·exit가 없어 고정 커밋 실행 증거로 재사용하지 않는다. 최종 통합 후보의 N17 실행 결과는 별도 회수 대상이다. 근거 `/tmp/w-e-c-n17-compare.log`.
- **정책은 후보·미채택 유지**: Claude 결정에 따라 compose 활성값·placeholder·주석 추가 없이 미설정 503을 유지한다. 최대 조합 측정 결과가 나와도 이 작업에서 정책 활성화로 전환하지 않는다.

### 검사·최대 조합·stage 계측

제출 커밋은 `4c463a0142f4f9b27be823fae75c03d11b8faaa4` — `N14 E 배치 계측 보완을 검증한다`다. 변경은 `marketdata/n14_e0_measure_test.go`, `watch_bot/cycle/metrics_fixture.rs`, `scripts/measure-watch-bot-cycles.py` 3개다. 최대 객체 측정 test를 추가하고, closed-day POST fixture 및 fixture 전용 정책 주입을 연결했다. 작업트리는 clean이다.

원로그는 기준 `b4120c80`과 diff SHA256 `daf98e84eb91cf2c21766ea4b9287852204ab6649273736ecc74a2ad08c82f0e`를 함께 기록한다. 최종 `b4120c80..4c463a01`의 실제 patch와 그 digest 및 `/tmp/w-e-c-reviewed-source.diff`가 일치함을 확인했다. `/tmp/w-e-c-final-source-check.log`에 고정 커밋과 4TZ 증거를 연결했다.

| TZ | Rust `n14_e_` 선택 / 결과 / exit | Go `^TestN14E` 선택 / 결과 / exit | 원로그 |
|---|---|---|---|
| UTC | 8 / 8 PASS / 0 | 9 / 7 PASS·2 SKIP / 0 | `/tmp/w-e-c-rust-UTC.log`, `/tmp/w-e-c-go-UTC.log` |
| Asia/Seoul | 8 / 8 PASS / 0 | 9 / 7 PASS·2 SKIP / 0 | `/tmp/w-e-c-rust-KST.log`, `/tmp/w-e-c-go-KST.log` |
| America/New_York | 8 / 8 PASS / 0 | 9 / 7 PASS·2 SKIP / 0 | `/tmp/w-e-c-rust-ET.log`, `/tmp/w-e-c-go-ET.log` |
| Pacific/Kiritimati | 8 / 8 PASS / 0 | 9 / 7 PASS·2 SKIP / 0 | `/tmp/w-e-c-rust-UTCplus14.log`, `/tmp/w-e-c-go-UTCplus14.log` |

실제 명령은 Rust 모듈에서 `CARGO_TARGET_DIR=/tmp/mtd-w-e-target TZ=<존> cargo test n14_e_ -- --nocapture`, Go 모듈에서 `GOCACHE=/tmp/mtd-w-e-go-cache TZ=<존> go test ./handlers ./marketdata -run '^TestN14E' -count=1 -v`다. 각 로그는 대상·명령·선택 수·exit를 첫 줄에 기록한다. **TZ별 결과 차이는 발견하지 않았고 시간대 제품 수정은 없다.**

Go의 SKIP은 기존 `TestN14E0TransportMeasure`와 새 `TestN14E0MaxCombinationMeasure`가 `REDIS_TEST_URL`을 요구하기 때문이다. 최초 4TZ에는 새 test 전이라 8선택·1 SKIP이었고, 최종에는 9선택·2 SKIP이다. SKIP을 PASS로 세지 않는다. 기존 수송 matrix는 유효 post 결과를 재사용하고, 새 최대 조합은 지정 Redis에서 별도 실행했다. 첫 Go KST 시도는 잘못된 cwd로 검사 선택 전 종료(선택 0, exit 1)했으며 `/tmp/w-e-c-go-KST-workdir-attempt.log`에 보존하고 올바른 모듈 실행으로 대체했다.

| 검사/대조 | 처리·결과 | 증거 |
|---|---|---|
| 4TZ Rust/Go | 새 실행·위 표와 같이 통과, Redis 필요 항목 별도 SKIP | 위 8개 로그 |
| 최대 객체 조합 | 새 실행·1선택·exit 0 | `/tmp/w-e-c-max-combination.log` |
| 평가 fixture runner | 새 실행·3선택·60회·exit 0 | `/tmp/w-e-c-evaluation-performance.log` |
| 기존 Go 수송 post | 재사용·20 cells/600 cycles·누락 0 | `/tmp/w-e-b-transport-post.log`, `/tmp/w-e-c-post-consistency.log`, `/tmp/w-e-c-scope-reuse.log` |
| 기존 Rust series 34 / Go handler 전체 | 기존 관련 source·test 불변 근거로 재사용 | `/tmp/w-e-b-rust-series-final-head.log`, `/tmp/w-e-b-go-handlers-final.log`, `/tmp/w-e-c-scope-reuse.log` |
| diff-check / rustfmt / Python runner compile | 최종 SHA에서 새 실행·각 1선택·exit 0 | `/tmp/w-e-c-diff-check.log`, `/tmp/w-e-c-rustfmt-check.log`, `/tmp/w-e-c-pycompile.log` |
| N17 fixture/권위 경로 | 새 코드 대조·실행 수리 없음 | `/tmp/w-e-c-n17-compare.log` |
| 전체 `validate-all.sh --full` | 이번 테스트/fixture 보완에서는 재실행 대상 아님; 최종 통합 후보로 이월 | 이 W-E-c 결과를 통합 후보 전체 통과로 간주하지 않음 |
| 격리 Redis 제거 | 새 실행·제거 및 이름 재조회 결과 없음 | `/tmp/w-e-c-redis-cleanup.log`, `/tmp/w-e-c-redis-absence.log` |



### 최대 조합 최종 표본

| 항목 | 결과 |
|---|---|
| 경로·표본 | 격리 Redis `127.0.0.1:6420/15` → 실제 Go handler/reader, 1잡·1요청·1 pipeline |
| 입력·수용 | 200종목 × 1,560객체 = **312,000개 전량 수용**, 200개 코드 모두 `ok` |
| 제한 상태 | `limit_exceeded=0`, 기타 비정상 status=0, HTTP 200 |
| 지연 시간 | **3,629.457 ms** — 요청 시작부터 응답 읽기·JSON 해석까지, fixture 적재 제외 |
| RSS | 시작 12,541,952 B; **관측 peak 451,330,048 B (430.42 MiB)** |
| 응답 크기 | **63,059,889 B (60.14 MiB)**, 64MiB 상한 대비 여유 **6.03%** |
| 시험 정책 | `max_codes=200`, `max_bars=1560`, 본문 64KiB, 응답 64MiB, timeout 5초, 설정 concurrency 2; 실제 요청 1개 |
| 부하 gate | 2026-09-21 04:39:16 KST, load 3.63, validate-all=false; 대기 불필요 |
| 증거 | `/tmp/w-e-c-max-combination.log`, `/tmp/w-e-c-max-load-gate.log`, selected=1·exit=0 |

용량 fixture는 정규장 09:00–15:29의 390개 시각을 4회 반복한다. 1,560개의 고유 분봉이 하루에 존재한다는 주장이 아니며, 동일 날짜 필터를 통과하는 최대 객체 수를 측정한 것이다. RSS는 적재 후 GC부터 응답 해석까지 **Go 검사 프로세스를 1ms 간격으로 관측한 peak**다. 같은 프로세스의 handler·클라이언트·응답 해석 비용을 포함하고 Redis 및 Rust 프로세스 RSS는 포함하지 않는다. 진짜 연속 peak나 운영 메모리 보증으로 사용하지 않는다.

최초 시험은 임시 timeout 30초·concurrency 1로 실행돼 후보와 달랐다. `/tmp/w-e-c-max-combination-superseded.log` 및 부하 로그에 보존하고 근거에서 제외했다. 이를 후보와 같은 5초·2로 정정한 최종 실행 **1회**를 위 표에 채택했다. 추가 최대 부하 반복은 하지 않았다. 정책 초기값은 측정 후에도 **Claude 결정에 따라 미채택**이다.


### 평가 단계 귀속 관측

기존 runner를 한 번 실행해 50/100/200종목 각각 20회, 총 60회를 기록했다. 현재 날짜가 확인된 휴장인 기존 시나리오를 유지하고 POST batch에서 코드별 `empty`를 반환한다. 이전 날짜의 봉을 현재 날짜의 정상 응답으로 꾸미지 않는다. `batch_requests == cycles`를 검사해 정책 누락으로 HTTP 없이 끝난 결과를 정상 계측으로 세지 않는다.

| 종목 수 | 평가 / POST batch | decision_risk 평균 ms | forming_candles 평균 ms | 총 회차 평균 ms | 브로커 요청 |
|---:|---:|---:|---:|---:|---:|
| 50 | 20 / 20 | 63.909 | 0.243 | 3,960.064 | 0 |
| 100 | 20 / 20 | 103.913 | 0.484 | 6,094.463 | 0 |
| 200 | 20 / 20 | 184.032 | 0.945 | 10,110.853 | 0 |

원자료의 마이크로초 값을 1,000으로 나눈 산술평균이다. `evaluation.rs:1018`의 `DecisionRisk` guard 안에서 `:1263` batch prefetch를 호출하고, 종목별 병합은 `:1370`의 `FormingCandles`에 속한다. **decision_risk 전체가 prefetch만의 비용은 아니다.** 60회 모두 `stages.sum + remainder == logical_cycle_total`이며, 봉 병합 단계만으로 전·후 수송 비용을 비교하면 안 된다. 이 관측으로 단계 의미를 보완했으며 수치 동결·F 성능 보증은 하지 않는다. 회차 후반 저장 비용 증가도 포함한 실제 fixture 실행시간이다.

04:40:33 KST load 7.18·validate-all=false에서 5분 대기했고, 04:45:33 load 3.74·validate-all=false에서 시작했다. 증거는 `/tmp/w-e-c-evaluation-load-gate.log`, `/tmp/w-e-c-evaluation-performance.log`(runner selected=3·exit=0), `/tmp/w-e-c-evaluation-performance/summary.json`이다. 각 50/100/200 하위 로그도 첫 줄의 대상 소스·명령·선택·exit와 함께 확인한다. 상위 대조 `/tmp/w-e-c-stage-consistency.log`는 60개 회차의 단계 합계와 위 평균을 확인한다. 실행 바이너리 SHA256은 `6d355040b22af339e6b15bf69af4f71cf543649053adf9d53fd8dbb0f45c455f`다.


### 미확인·인계 및 제한 준수

- 이전 W-E 초기 2잡 실패는 당시 reason 원자료가 없어 소급 원인 미확인이다. post와 이번 성공으로 과거 실패 원인이 확정됐다고 쓰지 않는다.
- `7df66273`은 코드 대조상 N17 fixture/proof 불일치를 보완하지만, W-E-c에서 N17 수리 적용·baseline 실행·최종 통합 실행은 하지 않았다. 최종 통합 후보 N17 및 `validate-all --full`은 통합 담당에게 이월한다.
- 최대 객체 계측은 1잡·1요청의 합성 용량 표본이다. 2잡 동시 최대 부하·실시장 데이터·운영 end-to-end 메모리/지연 보증은 측정하지 않았다. 이 표본 추가를 정책 활성화 승인으로 해석하지 않는다.
- `.env` 열람·수정·출력, 운영 Redis/운영 컨테이너 접근, push, main 통합, 배포는 하지 않았다. 테스트·fixture 3개만 커밋했고 `docs/jobs/**`는 커밋하지 않았다. 주 작업 공간의 쓰기는 요청된 이 보고서와 결과 JSON 두 파일뿐이다.
- Astra 원문은 주 작업 공간 cwd에서 companion으로 조회해 `/tmp/w-e-c-astra-result.log`에 보존했다. worktree cwd의 최초 조회는 job을 찾지 못해 exit 1이었으며 `/tmp/w-e-c-astra-result-worktree-attempt.log`에 남겼다.

— Codx (구현 Sol 산출물과 원로그를 대조해 W-E-c 결과 기록; Claude 최종 판정·정책 채택 권한은 유지)
