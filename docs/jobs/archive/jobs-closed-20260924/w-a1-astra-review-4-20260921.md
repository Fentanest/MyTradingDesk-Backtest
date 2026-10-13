# W-A1 ④ Astra 검수 보고서 사본 (task-muabaoq6-4k4egj, gpt-6-astra, 2026-09-21) — /tmp/mtd-astra-a1-4-review/report.md 를 Claude가 보존

종합 판정: 차단 4건 — W-A1 ④ 미통과. 4차 통합 및 W-N15 착수 보류 의견.

검수 Astra. 대상 `w-a1-4`, `/home/better0101/projects/mytradingdesk/.worktrees/w-a1-4`, 기준 `f2d2dac480eb19a0ece40a52607b80c291fb7665`, 최종 `967d15a4aaa77f2eacc3aed4e89b3913b7d9a7be`. 기준 부모 `4c463a01`·`9d87c4a7`, 추가 커밋 `867e3990`·`967d15a4`를 대조했다. 결과는 Claude 감사·최종 판정에 전달하는 검수 의견이다.

PROJECT_RULES.md·AGENTS.md·계약 v0.6·④ 실행 지시/범위 결정·Sol 보고서 ④를 읽고 mtd-trading-contract-review 및 mtd-scoped-verification을 적용했다. 관련 열린 W-E·W-N15 지시를 대조했다. worktree의 docs/jobs 사본은 없으므로 사용자 지정 주 작업 공간의 정본을 읽었다.

**차단 B1 — 신규: 다른 owner의 저장 실패가 정상 봉을 차단한다.**

- `n16_writer_receipt_adapter.rs:524–535`는 explicit_failures를 만들 때 failure.owner_id와 owners 표의 일치만 확인한다. 실제 소비 봉의 owner_id와 일치시키지 않는다. `ReceiptFailureWindow:183`에는 owner_id 자체가 없어 후속 소비자도 복구할 수 없다. runtime sink는 exchange/axis/TR도 빈 값으로 넘겨 같은 symbol의 넓은 범위를 선택한다.
- `evidence_state:319–323`의 봉별 판정은 owner를 정확히 구분하지만, 새 실패 sidecar가 이를 우회한다. `series_fetch.rs:473` → `watch_bot/evaluation.rs:1374,1407`에서 이 sidecar를 차단 근거로 쓴다.
- 재현: 기존 실제 publisher fixture `retired_old_new_success`의 옛 owner flush outcome만 `authority_unavailable`로 바꾼 합성 파생본(길이/digest 갱신)을 /tmp에 만들었다. 새 owner의 동일 버킷 정상 봉은 `ReceiptBacked`인데 `has_store_failure_through`는 true. 계약 v0.4 N1/§S1의 “다른 owner 봉 영향 0” 위반이다. 도달 가능한 순서는 옛 owner 저장 실패 → owner 교체 → 새 owner accepted flush다.
- 기대 동작 assertion 실패, exit 101. `/tmp/mtd-astra-a1-4-review/counterexamples.log`의 `astra_foreign_owner_failure_must_not_block_new_owner`.
- 수리 인계: 실패의 owner/sink 신원을 보존하고 각 소비 봉에 결합한 뒤 그 봉이 요구 입력에 포함되는지 검사할 것. 단순 최신 owner 필터는 과거 요구창의 다른 정상 owner까지 지우므로 전체 창의 봉별 결합이 필요하다.

**차단 B2 — 신규: 요구창 대신 한 시각만 검사하며 보조 입력에는 실패 정보가 전달되지 않는다.**

- `series_fetch.rs:473–479`는 `bucket_from <= required_end <= bucket_to`만 비교한다. 실제 `required_end`는 `series_fetch/freshness.rs:98–105`의 마지막 settled 슬롯 `s.ts`, 즉 봉의 시작 시각이다. `watch_bot/evaluation.rs:1165–1178`에서 signal timeframe으로 계산한다.
- 재현: 마지막 확정 5분봉 `[1758326400,1758326700)`의 내부 1분 슬롯 `1758326520`에 StoreFailure를 두면 차단값 false. 생산자 `writer_receipt.go:622–623,640`는 실제 failure의 from/to를 해당 분 bucket 하나로 기록하므로 정상적으로 도달한다. OHLCV가 남아 있고 틱 하나만 미반영된 경우 기존 finite/grid/freshness 검사로 잡히지 않는다.
- 1분봉 SMA/RSI/offset처럼 요구창에 포함된 과거 봉의 실패도 최신 timestamp와 다르면 누락한다. 반대로 entry별 요구와 무관하게 primary 마지막 봉 오류를 `candle_source_error`로 승격한다. N16 §7-3/§7-4는 각 판단이 요구하는 N/offset/창과의 겹침을 요구한다.
- 보조 self 시계열은 `series_fetch.rs:2991–2995`에서 `into_checked_bars`로 내려가는데 이 함수 `:446–470`는 실패/receipt 정보를 버리고 OHLCV만 반환한다. primary가 일봉이고 보조가 분봉인 경우 `evaluation.rs:1407`의 intraday_signal 조건도 false다. 따라서 보조 요구창의 명시 실패는 현재 연결로 검증할 수 없다.
- 5분봉 반례 assertion 실패, exit 101. `counterexamples.log`의 `astra_failure_inside_five_minute_input_must_block`. 보조 경로는 정적 호출 분석이며 전체 평가 E2E를 수행했다고 주장하지 않는다.
- 수리 인계: 원천 1분 슬롯과 실제 entry/지표 N·offset·주기별 요구창의 겹침을 primary/보조 경로에서 판정하고, 창 밖 실패 및 receipt 미확인은 기존 계산을 막지 않을 것. 5분봉 내부 실패·SMA 과거 입력·offset 창 밖 실패·일봉 primary+분봉 auxiliary 반례를 추가할 것.

**차단 B3 — 신규 배선 누락: 런타임이 인수 cursor를 보존하지 않는다.**

- `series_fetch.rs:1045–1046`은 `consume_runtime_writer_receipt(now, None, &evidence)`를 매번 호출하고 반환 cursor를 저장하지 않는다.
- adapter의 `:505–507`은 previous=None이면 transition_ok=true로 처리한다. 같은 epoch revision 역행 방어 및 epoch 체인 검증 자체는 존재하지만 실제 런타임에서는 적용되지 않는다. 이는 계약 §G/v0.6의 마지막 인수 epoch/revision 유지·단조 비교 요구와 다르다.
- 재현: 이전 cursor revision=11을 전달하면 revision=10 fixture가 `AuthorityUnverified`; 실제 호출과 같은 None이면 같은 fixture가 `ReceiptBacked`. assertion 실패, exit 101. `counterexamples.log`의 `astra_runtime_none_cursor_readopts_regressed_snapshot`.
- 수리 인계: consumer 생존 기간 동안 인수 cursor를 유지해 다음 snapshot에 전달하고, 역행 파일 반복 읽기 및 chain 단절/재기준을 runtime 연결 검사로 확인할 것. consumer 최초 시작 시 None 허용은 유지한다.

**차단 B4 — 신규: 최신 봉 외의 receipt 식별자를 Rust 소비 단계에서 버린다.**

- `series_fetch.rs:1005`의 newest_ts 조건 안에서만 WriterReceiptBarState를 만든다. 나머지 봉은 `:984–991`에서 OHLCV Candle로 바뀌고 `:1058`에서 추가되며 owner_id/flush_seq/origin은 소실된다.
- 파일 snapshot을 한 번 읽는 최적화와 모든 봉의 식별자 보존은 별개다. 현재 sidecar 길이는 입력 봉 수가 아니라 최대 1이다. N15에 필요한 과거 슬롯별 연결점과 C1의 owner별 실패 결합에 충분하지 않다.
- 실제 소스의 변환 루프를 수정 없이 /tmp harness에 추출했다. 식별자 있는 이전 봉 + legacy 최신 봉 2개 입력에서 OHLCV 2개·식별자 0개 출력. 최신 봉이 legacy이므로 이 반례는 runtime 공유 파일 reader를 호출하지 않는다. `preservation.log`, 선택 1, assertion 실패, exit 101. 최신 봉에도 식별자가 있으면 조건상 그 1개만 보존되는 것은 정적 분석으로 확인했다.
- 수리 인계: 모든 소비 봉의 optional 식별자를 유지하고 한 번 읽은 snapshot으로 봉별 판정할 것. 실제 HTTP 왕복에도 2개 이상 봉·owner 교체·legacy 혼합을 넣어 전수 보존을 검증할 것.

**비차단 확인 및 증거 재사용**

| 항목 | 확인 결과 |
|---|---|
| 계약 digest | 실제 schema SHA-256 `0d9764263652fe07389ec520495172ea65637095b7231b7c4e1d80d2de83ffee` = Rust 상수. envelope contract 불일치는 OldProducer, 호출부는 state=None/실패 목록 없음으로 처리해 긍정 권위를 발행하지 않는다. 이 상태를 단독 계산 차단으로 사용하지 않는다. |
| 2계층·마운트 | adapter :15–18,232–235,435–456은 공개 envelope/body 두 파일만 읽는다. Compose 변경은 core 공개 하위 ro(:571), feed 공개 하위 rw(:793) 두 줄이다. core에 private ledger/authority 디렉터리 마운트 없음. feed의 기존 private rw는 생산자 전용으로 유지된다. |
| 봉별 adapter 판정 | owner/4축 존재·bound·epoch, owner_id+flush_seq+bucket+sink+OHLCV+origin 결합, 5상태·stage×outcome·failure 우선순위·boot/truncation 반례가 기존 9 tests에 있다. 새 실패 sidecar/실제 배선의 위 차단 문제와 구분한다. |
| heartbeat | 계약 §F는 30초 발행, 120초 이상 현재 권위 만료다. 사용자 표현 “30s 만료”와 달리 30s 만료로 판정하면 계약과 충돌한다. 생산자 주기30, adapter MAX_AGE_SECONDS120, stale에도 과거 accepted 보존. 새 30/119/120초 경계 검사 통과. |
| first_at/last_at | Rust는 revision 구간으로 불확실성을 판정하며 first_at/last_at 보존·만료는 생산자 책임. Go `ContinuousLossKeepsRecentTail`·`ContinuousLossExpiresFromLastAt` 2/2를 새 실행해 exit0 확인. |
| 시간대·fixture | adapter 4TZ 원로그는 9×4=36 통과/exit0. adapter는 :490 DateTime<Utc>, fixture now는 명시 Z. 정적 검사에서 fixture 시각 필드176개 모두 Z, SHA256SUMS104개 일치. adapter 코드가 867e3990 이후 바뀌지 않아 재사용 가능. |
| Go 필드·수송 | MinuteBar :361–364, minuteOutCandle :40–42, aggregateFeedBars :237에 additive. batch의 기존 typed Bars 수송이 보존한다. 1m 초과 합성봉은 기존 구조처럼 개별 flush 식별자를 내보내지 않는다. POST·cap·deadline·W-E prefetch 제어는 diff상 불변. Rust 전 봉 보존은 B4로 미완료. |
| Rust 회귀 | 최종 SHA의 n14_e_ 11/11 및 series_fetch::tests 34/34 원로그/exit0 확인. 후자는 명시 fixture-e0 policy 사용. 이번 발견의 요구창/owner 반례는 기존 테스트에 없다. |
| HTTP 왕복 | `n14_e_candle_batch_test.go:33–38`은 net.Listen(127.0.0.1:0)+Fiber Listener, Rust :562–594는 기존 batch HTTP client. 최종 원로그에는 실제 127.0.0.1:40977 listener 및 Go1+Rust1 pass/exit0. 재사용. 한 봉 metadata 수송 확인이며 receipt 파일과 결합한 다봉 종단 검사는 아니다. |
| 변경 범위 | git diff --name-only f2d2dac4..967d15a4 = 지정 7파일. 금지 파일/allocator/epoch/fence/W-N17R/Redis 저장 기존 필드/session/pricing 무변경. evaluation.rs는 12줄 추가이지만 최소 줄수만으로 B2 계약 충족이 되지는 않는다. docs/jobs 미포함. diff --check exit0, 최종 status clean. |

원로그 재사용 시 `/tmp/w-a1-4-batch.log`, `feed.log`, `feed-race.log`, `gateway.log`, `series-fetch.log`, `writer-authority.log`는 폐기 SHA(75644d5e/6e88bfa9/88ab67c5)이므로 사용하지 않았다. 현 보고서가 지정한 rust-*/go-*·http-roundtrip·static 로그의 첫 줄 SHA를 대조했다. 867e3990 뒤 변경은 series_fetch의 HTTP test 및 Go handler test뿐이므로 adapter/feed/compose 증거의 관련 소스는 동일하다.

**권고 — 검사 보고의 단위·SKIP을 명확히 구분할 것.**

- `/tmp/w-a1-4-go-n14-e.log`는 선택9/통과7/SKIP2다. SKIP은 Redis 미설정으로 `TestN14E0TransportMeasure`, `TestN14E0MaxCombinationMeasure`가 실행되지 않은 것. 9건 통과로 인계하면 안 된다. 기존 W-E 측정 범위는 이번 수송 변경이 없어 별도 회귀 전부를 다시 요구하지 않지만, 이 로그로 두 측정 완료를 주장할 수 없다.
- go-receipt/go-authority/go-feed/go-race 로그 SELECTED=1은 패키지 성공 수다. 비 verbose 원로그에서 개별 테스트 실행 수/skip0를 확정할 수 없다. producer 무변경과 기존 검수 통과를 재사용하며, 이번 검수는 중요한 first_at/last_at 2건만 독립 재현했다.
- Rust HTTP test는 W_A1_GATEWAY_URL 미설정 시 그냥 return한다. 일반 suite의 pass를 왕복 증거로 쓰지 말고 현재처럼 전용 listener 실행 로그를 연결해야 한다. 현재 제출 전용 로그에는 실제 실행 증거가 있다.

**새 실행·재현 명령과 한계**

새 빌드/실험은 `/tmp/mtd-astra-a1-4-review`, `CARGO_TARGET_DIR=/tmp/mtd-astra-a1-4-target`, `GOCACHE=/tmp/mtd-astra-a1-4-go-cache`에서 수행했다. adapter는 대상 파일을 byte-identical 복사했고 요구창 함수·봉 변환 루프는 소스에서 그대로 추출했다. 원본 파일 SHA는 source-sha256.txt에 남겼다. 모의 DTO가 있는 국소 harness이므로 전체 제품 빌드/평가 E2E 통과를 뜻하지 않는다. 기존 바이너리 대체는 필요하지 않았다.

| 새 실행 | 명령/선택 | exit·결과·로그 |
|---|---|---|
| 국소 빌드 | cargo test --offline --manifest-path /tmp/mtd-astra-a1-4-review/harness/Cargo.toml --no-run | 0, build.log |
| adapter 표본 | 위 cargo test에 n16_writer_receipt -- --nocapture --test-threads=1 | 0, 9/9, adapter.log |
| 세 결함+heartbeat | 위 cargo test에 astra_tests -- --nocapture --test-threads=1 | 101, 3실패/1통과, counterexamples.log |
| 식별자 보존 | 위 cargo test에 astra_nonlatest -- --nocapture | 101, 1실패, preservation.log |
| Go 마커 경계 | feed 모듈에서 go test ./... -run '^TestN17WriterReceiptContinuousLoss(KeepsRecentTail|ExpiresFromLastAt)$' -count=1 -v | 0, 2/2, go-marker-boundary.log |
| 정적 범위/파일 대조 | git diff --name-only / --check, git status, SHA-256, YAML safe_load(환경 보간 없음), fixture checksum | 0, static.log |

**미확인·이월 및 진행 의견**

최종 통합 후보 validate-all.sh --full, 운영 마운트 권한/소유권·실행 readiness·배포는 이번 검수 대상에서 이월/미실행이다. 운영 공유 파일·Redis·.env는 읽지 않았고 Redis 컨테이너도 필요하지 않았다. 제품 수정·커밋·push·배포 없음. 대상 worktree는 종료 시에도 clean이다.

4차 통합: 현재 967d15a4는 보류. 네 차단을 Sol이 수리한 고정 SHA에서 변경 관련 검수 후 Claude가 최종 판정해야 한다. W-N15: 실행 지시가 W-A1 ④ Astra/Claude 통과를 착수 조건으로 두므로 현재 착수 불가 의견. 별도 receipt 소비 정책을 임의 활성화하지 않았다. 재검수는 owner 결합·실제 요구창/보조 입력·cursor 지속·다봉 식별자 보존 및 그에 따라 무효화된 검사로 한정한다.

서명: Astra
