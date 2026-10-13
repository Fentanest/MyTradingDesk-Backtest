# N7S9 §9-L/R/H 구현 완료 기록 — 2026-09-20

## 기준과 범위

- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- 실행 계약: `n7s9-lrh-execution-20260920.md` (`4898962c67d2f9598eedc3b24d7d591e865961054eb69d4439ffe2ba62d1ded7`)
- 기존 M2/N1-B3 구현 위에 L/R/H를 연결했다.
- 기존 index tree와 staged N13 후보를 변경하지 않았다.
- 커밋·push·배포·실브로커·실주문·운영 WRITE=new·전체 검사는 실행하지 않았다.

## §9-L 전 기대 좌표 증거 목록

- 동결 manifest hash/count와 exact coordinate ID를 사용한다.
- owner/filter를 엄격히 검사하고, materialized snapshot 전체에 안정적인 cursor와 HMAC을 결속했다.
- snapshot은 fresh 5초, absolute 60초 보존이며 페이지 1MiB, deep bucket 256/series 8, O+L 합계 64MiB 상한을 적용한다.
- M2 read view, 50ms lock budget, WAL/receipt/CSV/proof/calendar join과 retry revision descriptor를 포함한다.
- 강한 legacy certification, minute/no_trade, 임의 E-CTL binding, 지원되지 않는 historical target은 typed unverified/blocked로 남겼다.

## §9-R 수동 좌표 재시도

- Rust에 16MiB/10,000건/pending 256/record 16KiB 상한의 atomic durable journal을 추가했다.
- idempotency, 재기동 뒤 `outcome_unknown`, 고정 operation lookup, manual retry intent와 digest 결속을 구현했다.
- KR/US native `UPDATE_RUNNING`을 재검사하고 attempt reset을 금지했다.
- KR relative-now full-history 재수집은 사전에 `requires_rebase`로 거부한다.
- Go 경로는 coordinate_ref 전용 challenge, strict body, fsync intent, 고정 Rust POST와 operation digest recovery를 사용한다.

## §9-H 차트 persistence metadata

- KR history/minute/today 및 US chart 네 Rust/Go/TS 표면에 `persistence_coverage`를 pass-through했다.
- 권위가 없거나 빈 경우는 typed unavailable/empty로 표현하고 양성 coverage를 합성하지 않는다.
- TS decoder/API는 future extras를 보존하고 malformed identity를 거부한다.

## 집중 검사

- Rust `cargo test --offline --locked n7s9_lrh_ -- --nocapture`: 7/7 PASS, 1057 filtered out.
- Go `go test ./handlers -run '^TestN7S9LRH' -count=1 -v`: 4/4 PASS.
- TS `node --import tsx --test src/lib/api/n7s9-lrh.test.ts`: 3/3 PASS.
- 첫 Rust 실행은 coordinate ID 길이를 70으로 잘못 기대한 테스트 1건이 실패했다. `coord1:` 7자와 SHA-256 64자의 실제 계약 71로 테스트와 Go 검증을 고친 뒤 최종 통과했다.
- 첫 TS 실행은 작업 사본에 `tsx`/`node_modules`가 없어 제품 테스트 전에 module resolution으로 실패했다. primary의 기존 설치를 임시 symlink로 사용해 지정 3건을 통과시킨 뒤 symlink를 제거했다.
- Rust에는 기존/후속 unused 경고가 있었고 실패는 없었다.

## 남은 차단

- E-CTL request ID와 campaign coordinate 사이에는 bucket/venue까지 포함한 권위 mapping이 없다.
- M2 logical date에는 row source와 date별 transaction 권위가 아직 없다.
- legacy old writer 혼재나 임의 positive binding은 허용하지 않는다.
- N16/N17이 소유한 authority가 없는 경우 H는 unavailable을 유지한다.

