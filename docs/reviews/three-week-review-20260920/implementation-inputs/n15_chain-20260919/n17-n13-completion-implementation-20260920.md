# N17 Phase B + N13 4a/4b/Phase 5 구현 보고 — Codx, 2026-09-20

작업 공간은 `/home/<user>/projects/mytradingdesk-worktrees/n15_chain-20260919`, 기준 HEAD는 `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`다. 상속받은 N13 Stage3 staged 52파일(+4,269/-521)은 index를 포함해 수정하지 않았다. 아래 변경은 기존 unstaged N15 B/C/E/F 후보 위에 추가한 별도 제품 diff다. 실 브로커·실주문·외부 호출, 배포, 전체 repository 검사, commit/stage는 수행하지 않았다.

## N17 Phase B

- ①+② writer authority/ingress fence: `ls-market-feed`에 안정 inode의 OS lock, 명시적 `authority-init`, exact UID/GID 확인, fsync+rename+directory fsync 원장, 단조 token, Redis root/active token fence와 원자 publish Lua를 추가했다. ACK 전 pending frame, retired token, Redis epoch 소실, commit-unknown 재시도를 모두 fail-closed로 처리한다. trade tick·1m candle 현재 bar는 같은 authority receipt를 사용하고 writer 교체 시 이전 OHLCV/volume을 새 bar에 물려주지 않는다. quiesce는 lock을 획득한 owner만 root/active를 제거한다.
- ③ provider finality: N16의 닫힌 `forming|provisional|final|unknown` enum을 Rust→Go→frontend에 전달한다. 벽시계나 display finality로 provider finality를 `final`로 승격하지 않는다. cache authority 만료는 OHLCV/source/captured-at를 보존하면서 provider finality만 unknown으로 내린다.
- ④ typed W/M/Y seed: provider fixture가 없는 W/M/Y는 schema 1 `unsupported_period_seed / provider_fixture_unavailable / provider_finality=unknown`을 반환한다. D/1m은 별도 seed를 발명하지 않는다. 기존 N17 absolute-deadline cache 동작을 보존했고, N15 view/include_today가 추가된 cache key fixture도 실제 key와 맞췄다.

## N13 Phase 4a

- ingestion ledger schema 3에 `index_date_advance_markers`와 `promotion_markers`를 추가했다. 최신 완료 `consumer_store_miss` index_kr D/W/M series만 확인된 KRX 거래일과 proof에 따라 새 request generation으로 전진하며, 과거 완료를 성공으로 재사용하지 않는다.
- 날짜 전진 marker와 cloned requests를 한 원장 write로 지속화한다. 화면 조회와 독립적으로 promoter loop가 확인된 날짜를 전진시키고 worker를 깨운다.
- 장 마감 promotion 성공 뒤 durable marker를 먼저 기록한 다음 sidecar를 기록한다. sidecar 손실 시 durable marker에서 복구한다. 기존 16:20 finalization과 날짜 전진은 별도 전이로 유지한다.
- Y provider support는 확인되지 않아 생성하지 않았다.

## N13 Phase 4b

- 공식 명세로 고정된 YS3(KOSPI), YK3(KOSDAQ), NYS(NXT), UYS(통합)와 정확한 key shape를 코드/fixture로 만들었다. KRX는 6자리, NXT는 `N+6자리+공백3`, 통합은 `U+6자리+공백3`이다.
- 별도 Redis 좌표 `md:auction-indication:{venue}:{symbol}`, topic `md:auctiontick:{venue}:{symbol}`와 schema 1 DTO field normalization을 정의했다. 예상가/예상량은 전용 `yeprice/yevolume`만 사용하고 H1_/HA_/NH1/UH1 누적량을 재사용하지 않는다.
- 활성화 시간·구독 생애주기 정책은 공식 사실이 닫히지 않아 이 TR들을 runtime `SubscriptionsFor`에 넣지 않았다. typed 상태는 `unavailable/provider_activation_policy_unverified`다. 따라서 실제 Redis writer, Go SSE/poll, UI positive 표시를 활성화하지 않았고 t1101/t8450/t1906 REST 우회도 추가하지 않았다.

## N13 Phase 5

- F1: 기존 `HistoricalReadSnapshot`의 calendar/contract/axis/range/WAL proof와 거래 BUY 결손 차단 경계를 보존했다. raw legacy `CandleStore` 소비자 전체를 proof-bearing API로 바꾸는 작업은 이번 시간 경계 안에서 완료하지 못했으며 아래 blocker로 남긴다.
- F3: cache proof에 canonical candle file의 dev/inode/length/mtime/ctime identity를 추가했다. warm hit는 metadata만 확인하고 전체 CSV를 다시 hash/read하지 않는다. 제자리 변경, atomic replace, recovery conflict는 loader 재진입 또는 오류가 된다.
- F2: NXT cutover를 schema 3으로 올리고 `candle_slot_contract_sha256` 64자리 값을 필수화했다. Rust/Go reader는 현재 실제 contract hash와 일치해야 ready이며 schema 2는 보존되지만 `nxt_calendar_unready`다. publisher는 양 reader가 보고한 동일 hash를 schema 3 payload에 기록한다.
- F4: historical cache에 채택 설계값 high=268,435,456B, low=214,748,364B, 단일 admission=67,108,864B를 적용했다. Vec capacity×48과 key/proof bookkeeping을 charge하고 단조 access LRU, eviction/oversized bypass/retained byte 계측을 추가했다. 이는 운영 최적값이나 프로세스 RSS 상한이 아니다.

## 집중 검사

| 명령 | 결과 |
|---|---|
| `cargo test --locked provider_finality::tests` | 3 passed, 0 failed |
| `cargo test --locked 'n13_' -- --test-threads=1 --nocapture` | 16 passed, 0 failed; U9 2건, F3/F4 2건 포함 |
| `cargo test --locked 'n13_f' -- --test-threads=1 --nocapture` | 최종 F3/F4 재검사 2 passed, 0 failed |
| `go test ./...` (`ls-market-feed`) | PASS, 약 8.3초 |
| `go test ./... -run '^TestN13U10'` (`ls-market-feed`) | PASS |
| `python3 scripts/tests/test_nxt_calendar.py` | 35 passed |
| Go `TestCalendarDualReadSparseV1WriterAndCutover` | PASS |
| Go overseas provenance/stale + calendar focused 3건 | 3 passed, 0 failed |
| frontend `tsc --noEmit` | PASS; dependency symlink는 검사 동안만 재사용하고 제거 |

Redis authority의 실제 Lua 통합 검사는 로컬에 `redis-server`가 없고 `REDIS_TEST_URL`도 없어 기존 optional integration case가 실행되지 않았다. 단위검사는 실제 Redis가 없을 때 skip되는 사실을 숨기지 않는다. 브라우저 검사는 이번 후속의 positive U10 feed가 활성화되지 않아 실행하지 않았다.

## 남은 차단/한계

1. U10 provider activation 시간, ACK/reject/reconnect 생애주기와 종료 시 폐기 정책이 공식 사실로 닫히지 않았다. 현재는 의도적으로 구독 0, typed unavailable이다.
2. W/M/Y provider fixture와 Y finalization support가 없어 typed unsupported/unavailable이다.
3. F1의 모든 거래 소비자를 proof-bearing wrapper로 전환하고 preview allowlist를 재귀 검사하는 작업은 남아 있다.
4. F4 budget은 현재 proven historical cache에 적용됐다. legacy display/trading `CandleStore`와의 단일 shared allocation budget, pinned Arc 계수, 50/100/200종목×1/2잡 RSS 부하 하네스와 R_limit 확정은 남아 있다. R_limit을 발명하지 않았다.
5. schema 3 cutover는 제품 reader/publisher만 준비했다. offline 재발행·운영 ready 확인·rollback은 배포 작업이며 실행하지 않았다.

## 추가 제품 파일

- N17: `ls-market-feed/writer_authority.go`, `writer_authority_test.go`, `redisbus.go`, `candles.go`, `wsmanager.go`, `config.go`, `main.go`, Docker/compose/README/env; Rust `provider_finality.rs`, `ls_overseas_chart.rs`; Go overseas/daily/minute handlers; frontend overseas decoder와 US desk consumer.
- N13 4a/5: `candle_ingestion.rs`, `historical_reader.rs`, Rust/Go `calendar_contract`, `scripts/nxt_calendar.py`, `scripts/tests/test_nxt_calendar.py`.
- N13 4b fail-closed 계약: `ls-market-feed/auction_indication.go`, `auction_indication_test.go`.

이 보고서는 `docs/jobs/todo/**` ignore 정책 때문에 `git status`에 표시되지 않지만 위 경로에 생성했다.

종료 시 diff는 상속 staged 52파일(+4,269/-521)과 분리해, unstaged tracked 53파일(+4,001/-823), untracked 제품/test 8파일 1,572줄이다. `git diff --check`와 `git diff --cached --check`는 모두 통과했다.
