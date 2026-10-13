# N14-A 휴장 달력 인수 fixture

소유: Codx. 외부 요청 없이 보존 원문과 synthetic 저장본을 재생한다.
`reader-parity.json`의 18개 입력·기대 entry는 Go/Rust가 함께 읽는다. 기대값에는
state/basis/source, 기존 CalendarProof 직렬화의 SHA-256, 모든 참조 배열,
holiday metadata가 포함된다. 실행 중 기대값을 현재 resolver 출력으로 만들지 않는다.
파일별 `changes`의 null은 raw 유실을 뜻한다.

## 정본 §12.3 A 문구별 인수 대응

Rust 이름은 `cargo test ... n14_a_`, Go 이름은 `go test ... -run '^TestN14A'`에서
선택된다. 아래 개수는 해당 검증의 입력/하위 시나리오 수다. 같은 상위 테스트를
여러 문구에 대응시키더라도 상위 테스트 수를 중복 합산하지 않는다.

| 정본 문구 | 테스트 이름 | 기대 개수·판정 |
|---|---|---|
| 보존 원본 4개 재생 | `n14_a_four_preserved_raw_lengths_hashes_and_parsers` | 4개 length/SHA/파서 결과 직접 assert; KRX 2개는 실제 Python owner parser도 실행 |
| 전일 | `n14_a_finnhub_raw_replay_closes_labor_day_and_records_early_close_only` | 2026-09-07 confirmed_closed 1개 |
| 단축 | 위 테스트 | 2026-11-27 early_close/13:00, after_close=null 1개 |
| 주말 | `n14_a_weekend_coverage_freshness_and_nxt_axis_are_independent` | 2026-09-12 부재=unverified 1개 |
| 연도 범위 | 위 테스트 + 원본 재생 | 범위 밖 2028-01-03=unverified 1개; observed_years=[2023..2027], coverage_years=[] |
| unverified | `n14_a_http_wire_known_unknown_invalid_and_reader_error` | 정상 부재 200-unverified 1개, HTTP JSON 전체 필드 비교 |
| positive 대 명시 closed 대 규정 투영 순서 불변 | `n14_a_conflict_resolver_is_order_invariant_and_rule_immune` | positive/dual-zero/Finnhub/rule 4! = 24순열, 3개 confirmed proof의 모든 ref 배열 동일; early metadata 전후 2순서 |
| NXT 축 독립 | `n14_a_weekend_coverage_freshness_and_nxt_axis_are_independent` | 동일 날짜 KRX/NXT 상이한 결과 2개 + NXT 부재 1개 |
| 한투 2페이지 terminal | `TestN14AKISCampaignTwoPagesLoopCrashAndLegacyClaim/two-pages` | 2 CTCA송신, 2행, 1 완결 manifest |
| 한투 loop | 같은 테스트 `/loop` | 2송신 뒤 repeated_cursor 중단 |
| 한투 crash | 같은 테스트 `/crash-and-old-claim` | 기존1+재개1=2 예산 승계, 두 ambiguous 송신 뒤 추가송신0 |
| 한투 구 claim | 같은 테스트 `/crash-and-old-claim` | 당일 재송신0, 구 revision 이력 보존 |
| 새·구 reader | `n14_a_readers_share_twenty_saved_ledger_and_writer_cases` + `TestN14AReaderParity` | 동일 fixture 20개씩(P5-e: LS 단독 0행·LS 양성 충돌 추가); v1/metadata 없는 v2/현행 v2 포함 |
| writer revision 게이트 | 위 parity의 `old_writer_rejects_holiday`·`old_writer_keeps_open` + `n14_a_reader_rejects_raw_axis_time_tampering_and_writer_downgrade` | old writer 2경우 + Rust 발행 미달 거절/현행 허용 2경우 |
| metadata 기록·슬롯 불변 | `n14_a_metadata_preserves_all_four_us_session_slots` | 기존 증명된 시간표에 metadata만 추가; daytime480/premarket330/regular390/after240 슬롯 및 전체 결과 동일 |
| 조회 API state/basis/coverage/refresh_status | `n14_a_http_wire_known_unknown_invalid_and_reader_error` | known200/unverified200/invalid400/reader-error503의 전체 JSON 4경우 |
| NXT 투영·원장 wire 일치 | `n14_a_nxt_python_projection_matches_writer_for_551_dates_and_all_bases` | Python 원문 재생→실제 Rust writer의 551일 항목·키 집합 전량 일치, open370/closed181/boundary3, 실제 Rust 5상태 basis 대조 |
| 구 후보 재생·schema drift | `scripts/tests/test_nxt_calendar.py`의 `test_candidate_basis_*`, `test_projection_*`, `test_cutover_*` | basis 누락만 메모리 복원; 틀린/null basis·proof/state·새 키 거부; 날짜/키 진단; 최종 atomic mock으로 cutover 발행0 |
| 배포 후 최종 cutover 게이트 | 아래 운영 명령(Claude 실행) | `--write` 성공 뒤 두 reader의 `nxt_calendar.status=ready`; 단위 테스트로 운영 ready 확인을 대체하지 않음 |

## P1 수리 추가 경계

| 결함 | 테스트 이름 | 기대 개수·판정 |
|---|---|---|
| P1-1 KR incomplete | `n14_a_kr_incomplete_is_diagnostic_and_confirmed_conflicts_keep_all_proofs` | 완결2+incomplete1→closed/proof2; 유효 open 추가→conflict/proof3 |
| P1-2 남은 증거 재검증 | 양 reader parity 18개 | pure/open conflict/dual-zero/3-way/early/구 저장본/원본 유실/union hash 변조/남은 manifest counter 변조·소수초 UTC·비정규 UTC offset |
| P1-3 I/O | `n14_a_snapshot_io_distinguishes_absence_permissions_and_invalid_last_good` | 정상 부재 None; directory/manifest/raw EACCES 3개; read failure; invalid-new/valid-old |
| P1-3 iterator | `n14_a_snapshot_iterator_failure_is_reader_error` | 실제 production iteration seam의 EIO 주입 1개→Err |
| P1-3 Go I/O | `TestN14AReaderPropagatesRawPermissionError` | raw/manifest EACCES 2개→Err |
| P1-3 last-good | `n14_a_invalid_new_snapshot_retains_last_good_and_reports_failed_refresh` | invalid 새 원본 뒤 valid old 유지·failed_last_good |
| P1-4 OAuth 업무 예산 분리 | `TestN14AKISAuthenticationDoesNotSpendBusinessBudget` | OAuth401/invalid-token/missing-config/missing-credentials 4경우; 업무0·당일 auth 중단·OAuth 별도 관측 |
| P1-4 retry identity | `TestN14AKISRetriesPreservePageIdentityAndDurableCount` | 첫 페이지/후속 페이지 2경우; HTTP 수신자가 선기록 SentCount 확인, query/header 동일 |
| P1-4 one-send | `TestN14AKISOneSendRedirectTransportAndBeforeSendFailure` | 307/308/transport/claim-failure 4경우; 최초 raw/status/복수 header, 송신1/1/1/0 |
| P1-4 OAuth deadline | `TestN14AKISOAuthDeadlinePreventsBusinessSend` | OAuth backoff 취소, 업무0·hook0·typed auth error |
| P1-4 기존 auth 경계 | `TestN14AKISSingleSendPreservesRedirectAndAuthWaitIsCancelable` | 307 + singleflight waiter 취소/backoff 취소/만료 token 거절 |
| 비퇴행 | `TestN14AFinnhubCollectsOncePerEasternDateWithoutPersistingSecret`·`TestN14AFinnhubRejectsWholeInvalidSnapshotsAndRedirects`·`TestN14AFinnhubSizeCapAndMissingCredentialStayProviderLocal`·`TestN14AHolidayProofRejectsAxisTimeAndRawTampering` | ET claim/비밀 비보존/5종 schema 오류/redirect/1MiB/비밀 부재/축·시각·raw 변조 |

집중 실행 기대값: **Rust 상위 14개, Go 상위 12개, Python 35개**, 필수 skip 0.
Go 명령의 `marketdata/pricing/portfolio`는 의도된 기존 명령의 package 허용목록이며
해당 이름군의 실제 테스트는 `handlers`에 있다. package별 0 selected를 성공 수에 넣지 않는다.

```bash
(cd apps/open-trading-api/core-engine-rust && CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 cargo test --offline --locked n14_a_ -- --test-threads=1 --nocapture)
(cd apps/open-trading-api/api-gateway-go && GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local go test -p 1 ./marketdata ./handlers ./pricing ./portfolio -run '^TestN14A' -count=1 -v)
scripts/validate-all.sh --full
scripts/tz-matrix-test.sh all --strict
```

배포 담당자가 실제 readiness JSON을 캡처한 뒤 실행한다. N14-A 수정 2차의
구현·검증 세션에서는 운영 배포와 cutover 실행을 하지 않는다.

```bash
sudo -n python3 scripts/nxt-calendar-cutover.py --data-root data --rust-readiness <rust-json> --go-readiness <go-json> --watermark 20260905 --contract apps/open-trading-api/contracts/candle-slot-contract.json --write
# 이어서 두 reader readiness의 nxt_calendar.status == "ready"를 확인한다.
```

## CAL-0e 재조회 회차 fixture

`cal0e-requery-rounds.json`은 게이트웨이 `TestCAL0eRoundMixingAndCrashBoundaries`가 실제
재조회 writer(가짜 KIS·LS 응답, 고정 시각)로 만든 미장 provider-cache 바이트 6경우다
(첫 시도 두 0행, KIS 0행+LS 500, 한 공급자만 교체된 회차, 다음 온전한 회차의 두 0행,
두 번째 history 저장 뒤 pointer 교체 전 중단, 재기동 복구). Go 테스트가 바이트 일치를
확인하고, Rust `cal0e_gateway_round_fixture_reconciles_through_core`가 같은 파일로 core
reconcile 상태를 확인한다. 서로 다른 `requery_round`의 정상 0행은 휴장이 아니다.
재생성: `CAL0E_WRITE_FIXTURE=1 go test ./handlers -run TestCAL0eRoundMixingAndCrashBoundaries`.
