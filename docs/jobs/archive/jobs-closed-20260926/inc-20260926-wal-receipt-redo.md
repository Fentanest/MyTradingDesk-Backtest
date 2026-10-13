# INC-20260926 — 캔들 WAL COMMIT 뒤 원장 receipt 누락 → 기동 준비 불가 (작업지시서)

- 상태: plan-and-implement (근거: M2 정본 `docs/jobs/todo/m2-series-ledger-incremental-store-20260909.md` §6-2 「접근한 shard·receipt 결함 → canonical·evidence 로 안전한 제한 redo 가 가능한 경우만 pending 복구」 — 승인 범위의 구현 누락 수리. 사용자 2026-09-26 배포 승인 뒤 발생한 운영 장애.)
- 기준: main `d70149bf` (운영 배포 리비전).
- 금지: 운영 데이터·컨테이너·Redis 변경, WAL wire format 변경, push·통합·배포.

## 1. 사실 (2026-09-26 운영 실측, 읽기 전용)

1. 17:06 재기동한 core-engine `/health/ready` 503 — `series_ledger.ready=false`, "candle WAL startup recovery failed: M2 new WAL projection pending: 18 coordinates; read-only, no redo/ACK … MissingOrStaleReceipt". 게이트웨이 준비도 전파로 unhealthy. 캔들 읽기 자체는 동작.
2. 18 좌표(us/D FEZ 05:00, us/1m COST·FLEX·INTC·NFLX 05:30, us/D FEP·FEPI·FER·FERA·FERAU·FERG·FESC·FESM·FET·FETH·FEUS·FEUZ·FEX 09:00 KST)의 WAL 마지막 tx 가 PREPARE·COMMIT 뒤 APPLIED 없음. 직전 리비전 3d10538e 가 운영 중 기록.
3. 표본 3개: canonical CSV sha256 == WAL 마지막 PREPARE new_sha. 좌표 봉투 projection_receipt 는 **이전 tx** 를 가리킴(예: 15fe… receipt tx 05:00:07 성공분, WAL 마지막 tx 09:00:24; NFLX receipt 9/25 05:30, WAL 9/26 05:30). 즉 COMMIT 뒤 `series_ledger_store::writer::apply_wal_rows` 가 실패.
4. 같은 좌표가 05:00 에는 반영 성공, 09:00 에는 실패 → 결정적 데이터 결함보다 **일시적 실패**(동시 갱신·임시 메모리 예산·lease 경합 등) 가능성. 당시 컨테이너 로그는 교체로 소실.
5. ACTIVE `metadata_generation=1`, epoch `bc9ee6c4…`, migration `m2p-20260923-operational`.
6. `candle_wal.rs` `commit_new`(616~701): COMMIT 후 `apply_wal_rows` 오류를 `?` 로 반환 — 재시도·기록 없음. `ensure_new_wal_ready` 는 pending 이면 같은 좌표 새 PREPARE 거절. 기동 `recover_all` → `inspect_new_wal`(1614~1660) 은 읽기 전용 관측만.
7. 3d10538e..d70149bf 사이 candle_wal·series_ledger_store·candle_store·state 변경 없음. serde_json float_roundtrip 은 projection digest 경로에 f64 없음 → 원인 아님(Luna 조사).

## 2. 요구사항

- **R1 원인**: `apply_wal_rows`(및 그 하위) 가 COMMIT 뒤 실패할 수 있는 오류 경로를 전수 열거하고, 사실 2~4(같은 좌표 성공 후 실패, 연속 좌표 실패, 05:00/05:30/09:00 동시 부하 시각)와 부합하는 원인을 **재현 테스트**로 확정하거나, 확정 불가면 후보·배제 근거를 보고한다.
- **R2 런타임 방지**: COMMIT 뒤 투영 실패가 좌표를 영구 pending 으로 남기지 않는다. 일시적 원인은 같은 writer permit 안에서 제한 재시도하거나 다음 접근 시 R3 redo 로 해소된다. 실패는 좌표·오류 분류를 로그·상태에 남긴다. 원인이 결정적이면 원인 자체를 고친다.
- **R3 제한 redo(M2 §6-2)**: 접근 시(`ensure_new_wal_ready`)와 기동 복구 시, 마지막 tx 가 PREPARE+COMMIT(APPLIED 없음)이고 canonical CSV sha == WAL new_sha, proof_ids 일치, provenance 검증 통과, 좌표 봉투·ACTIVE epoch 일치일 때만 canonical 행으로 투영을 다시 해 receipt(tx_id/new_sha/projection_digest/epoch) → settled → APPLIED 를 기록한다. 하나라도 불일치·잘린 tail·PREPARE-only·ABORT 경합이면 기존 fail-closed 유지. writer permit/owner lock 아래서만 쓰고, 무관 전체 shard scan 금지, 메모리 예산 준수. redo 가능 좌표를 모두 처리하면 series_ledger ready.
- **R4 멱등·경합**: redo 는 재기동 반복에 멱등이고, 동시 갱신 writer 와 경합해도 이중 receipt·역행 receipt 가 생기지 않는다. unknown activation·ACTIVE 불명 상태에서는 쓰지 않는다.
- **R5 검사**: 사실 2~3 형태 fixture(COMMIT 뒤 receipt 가 이전 tx)로 기동 redo 성공·ready, 접근 시 redo 성공, 각 불일치(sha·proof·epoch·tail·PREPARE-only·ABORT) redo 거절, 재기동 멱등, 동시 writer 경합, R1 재현 테스트. 국소: 관련 모듈 cargo test(Asia/Seoul·America/New_York·UTC 이상), clippy, rustfmt. 로그 경로·명령·선택 수·exit 를 보고.

## 3. 운영 적용(구현·검수 뒤, Claude)

운영 데이터 **복제본**(네트워크 차단)에서 새 바이너리 기동 → 18 좌표 redo·ready·CSV 불변·receipt 정합 확인 → 배포.

## 4. 실행 기록
- 2026-09-26 18:02: Astra 1차 구현 7b912090(총괄 보존 커밋, manifest 해시 7/7 일치). R1 재현 원인: hot projection 슬롯 2 포화 → GenerationBusy.
- 2026-09-26 18:2x: **Opus 정식 검수 needs_changes**(docs/jobs/todo/track-inventory-20260924/opus-review-INC-WAL-1.md): 차단 F-1 새 좌표 첫 커밋의 COMMIT 뒤 실패는 metadata 부재로 redo 거절 → 영구 pending, 차단 F-2 sha 불일치 거절 테스트가 sha 게이트를 검출 못 함(게이트 제거 변이에서 11/11 통과). 비차단 F-3~F-7.
- 2026-09-26 18:15~18:20: **운영 복제본 실측**(scratchpad/replica, --network none, 이미지 mtd-replica-core:inc-wal-7b912090, 갱신기 off): 18 중 **13 좌표 redo 성공**(us/D FE* 13, "M2 committed WAL redo settled and applied"), **5 좌표 실패** — "StorageUnavailable: market calendar proof absent for us:regular on <date>": us/1m NFLX·INTC 20260719, COST·FLEX 20260726, us/D FEZ 20110103. 준비 불가 유지.
- 사실: 운영 market-ledger.json 의 us regular 달력은 20120103~20271224 평일만(confirmed_open 3702·closed 51·unverified 11). us/1m CSV 에는 ET 기준 일요일 날짜 봉(overnight 세션, 일요일 20:00 ET 이후)이 주마다 존재(NFLX 46일 중 일요일 7개). FEZ D 첫 행 2011-01-03(legacy_unattributed). **852a72e7(M2-F1b, 9/25) 이전에는 증명 부재 날짜에 빈 calendar_proof_id 를 발행**했고, 이후에는 `calendar_proof_for`(data_integrity_ledger.rs:2718~2760) 가 StorageUnavailable 로 실패 — 이 검사가 **COMMIT 뒤** 투영에서 일어나므로 달력 범위 밖 날짜를 가진 좌표는 쓰기마다 결정적으로 영구 pending. 9/25 이후 첫 갱신들(05:00 FEZ·05:30 1m)이 이것과 일치. → 월요일 미장 1m·장기 일봉 갱신이 대량 pending 될 위험.

## 5. 수리 요구 (1차 수리, Claude 판정)

- **R6 사전 판정**: 투영이 결정적으로 실패할 조건(날짜별 달력 증명 결정 포함)과 hot 슬롯 확보는 PREPARE **이전**에 끝낸다. 실패하면 PREPARE·rename 없이 쓰기만 실패(캐논·WAL 불변, pending 없음). COMMIT 뒤 GenerationBusy 류 일시 실패는 같은 permit 안 제한 재시도(상한·백오프 명시) 후에도 실패하면 R3 redo 로 넘긴다. (Opus F-1: 새 좌표 첫 커밋도 영구 pending 금지 — 새 좌표 redo 경로 또는 사전 확보로 해소.)
- **R7 달력 범위 밖 날짜의 명시 표기**: 날짜 의미(ET 기준 날짜)는 바꾸지 않는다. 빈 calendar_proof_id 발행 금지(M2-F1b 의도 유지)는 지키되, 다음 두 부류는 **명시적으로 구분된 표기**(파생 해외 `DERIVATIVE_OVERSEAS_CALENDAR_UNAVAILABLE` 와 같은 방식의 고정 상수, 부류별 구분)로 투영한다: (a) 해당 시장 달력 커버리지 시작일 이전 날짜, (b) 달력이 평일만 정의하는 시장에서 ET 기준 주말 날짜에 속한 분봉(overnight 세션). 그 외 — 커버리지 안의 평일인데 증명이 없는 날짜, 달력 적재 실패 — 는 fail-closed(R6 에 따라 PREPARE 전 거절). 이 표기를 읽는 모든 소비자(증거 목록·is_committed·readiness·N7 §9-L 등)가 이를 confirmed 증명으로 오인하지 않고 파싱 오류도 내지 않음을 확인·단언한다. 기존 원장에 남은 빈 proof 항목을 일괄 재작성하지 않는다(접근한 좌표의 투영 결과로만 바뀜).
- **R8 기존 5 좌표**: R7 적용 후 R3 redo 가 이 5 좌표(1m 일요일 날짜·2011 일봉)를 통과함을 fixture 로 단언한다(운영 모양: canonical=WAL new_sha, receipt=이전 tx, 달력 범위 밖 날짜 포함).
- **R9 테스트 보강**: Opus F-2 — sha 게이트 제거 변이에서 실패하는 판별 테스트(같은 proof 공유 [A,B] 이미지와 tx2=[A] 구성). R6 사전 판정·재시도·새 좌표, R7 두 부류와 fail-closed 부류 경계, 소비자 단언. 미장 1m 좌표 redo 의 메모리 예약이 128 MiB 예산 안임을 운영 크기 근사 fixture(36k 행 1m)로 확인(Opus F-5).
- 비차단 F-4(receipt 유효·APPLIED 만 누락 시 전체 재투영 대신 종결)는 가능하면 함께, 아니면 보고서에 사유.
- 2026-09-26 18:4x: 수리 1회차 5f2cba0c(총괄 보존). 복제본 재검증: 18 중 14 redo(FEZ before_coverage 통과), us/1m 4(일요일 ET) 실패 → not_ready. 운영 us 달력에 주말 unverified 6개(20260905·06·12·13·19·20).
- 2026-09-26 19:1x: **Opus 재검수 r2 needs_changes**(opus-review-INC-WAL-1-r2.md): 차단 R2-B1 — 주말 규칙 전제 「axis 모든 항목 평일」(data_integrity_ledger.rs:2759-2770)이 운영 달력에서 거짓, 같은 일요일에 unverified 항목이 있으면 그 ID 기록 또는 실패로 갈림. F-1·F-2 해소, R7 나머지·소비자 정상. 비차단 R2-N1(새 좌표 첫 커밋 COMMIT 뒤 게시 I/O 실패 시 영구 pending, 분류 InvalidFormat) 등.

## 6. 수리 요구 (2차 수리, Claude 판정)

- **R10 주말 규칙 재정의**: 미장 분봉의 ET 기준 주말 날짜는, 그 날짜에 **확정(confirmed_open/confirmed_closed) 항목이 없으면**(항목 없음 또는 unverified) `unavailable:us_minute_weekend_outside_weekday_calendar` 로 투영한다. 달력 전체가 평일만이어야 한다는 전제를 없앤다. unverified 항목의 proof ID 를 주말 분봉 증명으로 쓰지 않는다. 평일·커버리지·fail-closed 부류는 그대로.
- **R11 운영 모양 fixture**: 주말 unverified 항목이 섞인 달력(운영과 같은 모양: 다른 주말 unverified + 같은 일요일 unverified(빈 proof·비빈 proof 두 경우))에서 us/1m 일요일 봉 좌표 4형태가 redo·ready 되고 새 쓰기가 PREPARE 전에 거절되지 않음을 단언. 원래 전제로 되돌리는 변이에서 새 테스트가 실패해야 한다. 기존에 「주말 항목이 하나라도 있으면 규칙 꺼짐」을 정답으로 단언한 테스트는 새 규칙에 맞게 고친다.
- **R12(가능하면)**: R2-N1 — 새 좌표 첫 커밋의 COMMIT 뒤 게시 I/O 실패도 다음 접근·기동에서 redo 되게 하고 오류 분류를 저장 I/O 로 바로잡는다. 범위가 커지면 사유를 보고하고 backlog 로 둔다.
- 2026-09-26 19:42: 12bfa4ef validate-all --full 실패 — tests/architecture/n1_data_ledger_contracts.py 2건: test_m2_actual_callers_acquire_or_borrow_before_mutation(missing function: inspect_new_wal), test_m2_repo_wide_raw_access_has_exact_owners(unowned: series_ledger_store/inc_wal_tests.rs). 327 passed. → Astra 수리 3회차(계약 등록).
- 2026-09-26 19:54: 수리 3회차 a4ad1380(계약 테스트, 총괄 보존 커밋·해시 일치) Opus r4 **통과**(opus-review-INC-WAL-1-r4.md, 10 passed·변이 3종 검출). a4ad1380 validate-all --full 진행 중.
- 2026-09-26 21:04: a4ad1380 validate-all --full 실패 — cargo-clippy dead_code 기준선: 새 dead_code 2(writer.rs apply_wal_rows 테스트 전용화, HotCommit metadata_generation·projection_digest 미사용), stale 허용 2(owner.rs try_new_write, writer.rs 'epoch, metadata_generation, projection_digest'). → Astra 수리 4회차.
- 2026-09-26 21:13: 수리 4회차 60b4bf8c(총괄 보존, 해시 3/3) — writer.rs apply_wal_rows #[cfg(test)], 허용 목록 try_new_write 삭제·HotCommit symbol 정정(29→28), validation_suite_contracts 개수 갱신. 전체 검사 재실행.
- 2026-09-26 22:30: 60b4bf8c validate-all --full **통과**, Opus r5 통과(opus-review-INC-WAL-1-r5.md). main 빨리감기 60b4bf8c(push 안 함).
- 2026-09-26 22:31~22:34: **운영 배포 60b4bf8c**(check·build-only·기본·verify 모두 exit 0). core /health/ready **ready**(series_ledger ready=true), 기동 redo 18 좌표 "redo settled and applied", 대상 WAL 21개 전부 APPLIED, 컨테이너 12 healthy, OOM 없음·재시작 0, 캔들 조회 정상, compose 파일 docker-compose.yml 단독(overlay 없음), CANDLE_UPDATE_ENABLED=true·US_CANDLE_UPDATE_ENABLED=1·FEED_AUCTION_INDICATION=off, LS sc1 registered. **장애 종결.**
