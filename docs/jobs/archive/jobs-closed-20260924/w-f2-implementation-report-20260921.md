# W-F2 구현 보고 — NXT 달력 schema 3 재발행·rollback 집합 검증

- 작업 역할: Codex Sol 구현·자체 검사. Astra 검수는 이번 잡에서 요청하지 않음.
- 기준: `96265dc8c4627742f5d98af53239dcea15c4a66a`
- 작업 공간: `/home/better0101/projects/mytradingdesk/.worktrees/w-f2`, 브랜치 `w-f2`
- 제출 커밋: `24613a408eb75e2e5553ae0cd0b13cb334cb1f14`
- 커밋 메시지: `검증: NXT 컷오버 재발행과 롤백 재현을 고정한다`
- 상태: worktree clean, push·main 통합·배포 미실행

## 구현 범위

제품 publisher·reader·계약은 바꾸지 않고 다음 검증 파일만 추가했다.

- `scripts/verify-nxt-cutover-rollback.sh`: `/tmp` 격리 루트에서 현재 revision과 rollback revision을 각각 `git archive`로 고정하고 dry-run, schema 3 재발행, 현재 양 reader ready, 구 reader 거부, 구 publisher schema 2 재발행, 구 양 reader ready 복귀를 순서대로 실행한다.
- `scripts/tests/nxt_cutover_fixture.py`: 동일 raw walk·candidate·market ledger와 revision별 readiness를 만들고 산출물 schema·reader revision·계약 해시를 검사한다.
- `scripts/tests/nxt_cutover_go_reader_test.go.in`: archive된 Go reader의 실제 `calendarReaderReadiness`를 외부 하네스로 호출한다.
- `scripts/tests/nxt_cutover_rust_reader.rs`: archive된 Rust `calendar_contract.rs`의 실제 `readiness`를 임시 bin에서 호출한다. reader 소스 자체는 수정하지 않는다.

범위 판단: W-F2는 writer→`nxt-cutover.json`→Rust/Go reader 계약과 rollback 절차의 고정이 소유 범위다. 다른 묶음 소유의 제품 코드·공통 문서는 수정하지 않았다. 운영 `data/shared/market-calendar`, Redis 6379, 운영 컨테이너, 브로커·주문 경로는 접근하거나 쓰지 않았다.

## 자체 검사

모든 최종 증거는 커밋 `24613a40`을 대상으로 새로 실행했다. 커밋 전 예비 실행은 구현 오류를 찾기 위한 탐색으로만 사용했고, 같은 범위를 아래 최종 로그로 전부 다시 실행해 결과를 재사용하지 않았다.

| 검사·명령 | 처리 상태 | 선택 수 | 결과·exit | 원로그 |
|---|---:|---:|---:|---|
| `bash -n` + Python 메모리 compile + `gofmt -d` + `rustfmt --check --config skip_children=true` + `git diff --check HEAD^ HEAD` | 새 실행 | 5 | 통과·0 | `/tmp/w-f2-static.log` |
| `GOCACHE=/tmp/mtd-w-f2-go-cache go test ./handlers -run '^TestCalendarDualRead' -count=1 -v` | 새 실행 | 1 | 1 passed·0 | `/tmp/w-f2-go-calendar-dual-read.log` |
| `CARGO_TARGET_DIR=/tmp/mtd-w-f2-target cargo test calendar_contract -- --nocapture` | 새 실행 | 5 | 5 passed, 0 failed, 1228 filtered·0 | `/tmp/w-f2-rust-calendar-contract.log` |
| `PYTHONDONTWRITEBYTECODE=1 python3 -m unittest -v scripts.tests.test_nxt_calendar` | 새 실행 | 35 | 35 passed·0 | `/tmp/w-f2-python-nxt-calendar.log` |
| `W_F2_KEEP_TMP=1 CARGO_TARGET_DIR=/tmp/mtd-w-f2-target GOCACHE=/tmp/mtd-w-f2-go-cache bash scripts/verify-nxt-cutover-rollback.sh` | 새 실행 | 상위 단계 6 | 전 단계 통과·0 | `/tmp/w-f2-cutover-rollback.log` |

Rust 관련 테스트의 기존 unused/dead-code warning과 외부 하네스가 전체 모듈 중 일부 API만 호출해 생긴 dead-code warning이 있었으나 선택 5건과 하네스 호출은 모두 통과했다. `shellcheck`는 환경에 설치되어 있지 않아 실행하지 않았고, 필수 검사로 판정하지 않았다.

사용자 지시대로 전체 스위트, `scripts/validate-all.sh --full`, 전체 TZ matrix는 실행하지 않았다. 이번 변경은 시간 판정이나 제품 코드를 바꾸지 않는 검증 스크립트·하네스 추가이며, 지시서의 Go/Rust/NXT 오프라인·rollback 범위를 모두 실행했다.

## schema 3 격리 재발행 결과

- 격리 산출물 루트: `/tmp/mtd-w-f2-cutover-rollback.VJcGdu`
- 격리 raw walk: 4 entries, watermark `20250307`, walk ID `e5661127da18223a4718d69c3b6837324ca1aefc9418d5f39c755bcad2a75da8`
- raw 집합 SHA-256: `a9570abb5337524c84b4d57756a5fcc4c1322541bdd4383fe82a5541d17e2c12`
- 현재 계약 SHA-256: `64d3e1f27a4754bc3b5a0b3ec217e65a5364b4b10b7f794ebfcf1e17b9a5847c`
- 쓰기 없는 검증: `written=false`, exit 0, 실행 뒤 `nxt-cutover.json` 부재 확인
- `--write` 재발행: schema 3, Rust/Go reader revision 모두 `24613a408eb75e2e5553ae0cd0b13cb334cb1f14`, 계약 SHA 일치
- schema 3 산출물: `/tmp/mtd-w-f2-cutover-rollback.VJcGdu/nxt-cutover-schema3.json`
- schema 3 산출물 SHA-256: `cf9d93b9e241b8dd6602eeef1785d6115b511f4ee2d8898e12fb7b4ab5abfda3`
- 현재 Go reader: `nxt_calendar.status=ready`, 계약 SHA 일치
- 현재 Rust reader: `nxt_calendar.status=ready`, 계약 SHA 일치

## rollback 집합과 재현 결과

rollback revision은 `3d863803ee5844f33bc58e376ad8b797769cccaa` 전체를 `git archive`로 `/tmp/mtd-w-f2-cutover-rollback.VJcGdu/rollback-3d863803`에 고정했다. archive SHA-256은 `2ced44fe89cc5ceb36c5de905ada47dec2c1c96f221aab3a13b1f95f0837e530`이다.

| rollback 구성 | SHA-256 |
|---|---|
| 구 publisher `scripts/nxt-calendar-cutover.py` | `b0bda10854a30ea5eb847b23c588f08cbc56a9d2efe40c997fc3b38e68c9695a` |
| 구 Rust reader `calendar_contract.rs` | `ff9309266a282f3f48b7c86cf4d212e35acd8bd43f36c4714f25cef9c8f7a222` |
| 구 Go reader `calendar_contract.go` | `be1d7a337e9dddd24c3f5d904680200c8bd2b99d04050fa35317bd7c4440f76a` |
| 구 `candle-slot-contract.json` | `68537dcf76a687cb9b77d5f0ea083440716a5b2c05eca71566c0a556b3d23ffd` |
| 격리 raw 집합 | `a9570abb5337524c84b4d57756a5fcc4c1322541bdd4383fe82a5541d17e2c12` |

재현 1: schema 3 파일을 그대로 둔 상태에서 구 Go와 Rust reader를 각각 실제 readiness 함수로 호출했다. 두 reader 모두 자체 계약 해시는 구 계약 해시로 건강했지만 `nxt_calendar.status=unavailable`, `reason=nxt_calendar_unready`로 schema 3을 거부했다. exit 0은 “거부가 기대값과 일치”한 하네스 판정이다.

재현 2: 같은 candidate·ledger·raw를 구 archive의 publisher와 구 contract, 구 revision readiness로 `--write` 재발행했다. 산출물은 schema 2이며 `candle_slot_contract_sha256` 필드가 없고 reader revision은 양쪽 모두 `3d863803...`이다. 이후 구 Go·Rust reader가 모두 `nxt_calendar.status=ready`, watermark `20250307`로 복귀했다.

- rollback schema 2 산출물: `/tmp/mtd-w-f2-cutover-rollback.VJcGdu/nxt-cutover-schema2-rollback.json`
- rollback schema 2 산출물 SHA-256: `7ab2548372787fb22a95c3f734fbe3bbb33b0a8dcab4ecea31039399cdff3d5b`
- 현행 publisher의 `cutover_payload`는 schema 3을 고정 발행하며 구 schema 선택 옵션이 없다. 따라서 구 reader rollback에는 고정한 `3d863803` publisher·contract 집합으로 재발행해야 한다.

## 배포 런북에서 참조할 재현 명령

```bash
W_F2_KEEP_TMP=1 \
CARGO_TARGET_DIR=/tmp/mtd-w-f2-target \
GOCACHE=/tmp/mtd-w-f2-go-cache \
bash scripts/verify-nxt-cutover-rollback.sh
```

입력은 현재 Git HEAD, 저장소에 존재하는 `3d863803` Git 객체, archive된 revision별 publisher·reader·contract, 스크립트가 `/tmp`에 만드는 동일 raw·candidate·ledger다. 운영 data root는 입력으로 받지 않는다. 기대 결과는 `W_F2_CHECK ... PASS` 6줄, 마지막 `W_F2_ROLLBACK_SET`, `W_F2_SUMMARY ... checks=6`, exit 0이다. 이 오프라인 명령은 rollback 집합 검증용이며 실제 배포 런북의 운영 readiness 수집·기존 승인 C 유지 재결속·재수집 게이트를 대신하지 않는다.

## 미확인·이월

- 운영 `data/shared/market-calendar`는 쓰지 않았고 이번 작업에서는 읽지도 않았다. 실제 운영 C·파일·readiness는 미확인이다.
- 운영 cutover, 이미지/컨테이너 revision 대조, 운영 readiness 재수집, 배포는 별도 승인 범위라 미실행이다.
- push와 main 통합은 금지 지시에 따라 미실행이다.
- 전체 회귀·`validate-all`·전체 TZ matrix는 사용자 한도·명시 범위에 따라 미실행이며 통합 후보 단계로 이월한다.
- Astra 검수와 Claude 최종 판정은 사용자 지시대로 후속 일괄 검수에 남겼다.
