# TODO 정본 16종 구현 소진 후보 — 2026-09-20

## 후보

- worktree: `/home/<user>/projects/mytradingdesk-worktrees/todo-integration-20260920`
- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- candidate tree: `4e2fa297ba1d6c4142921d37b758a7147ab2eac1`
- 제품/테스트/정본 입력: 263 files, +142,093/-1,984 (대형 공식 첨부 JSON 포함)
- primary의 staged N13 Stage3와 사용자 변경 `docs/backlog.md`는 변경하지 않았다.
- commit·push·배포·전체 검사·실브로커·실주문은 실행하지 않았다.

## 합친 구현

- N13 Stage3 기존 후보.
- N16-C1 및 N2 §1–§10. N10은 네 production gate 실패로 미착수.
- M2 G1–G5/N1-B3와 N7S9 L/R/H.
- N15 B/C/E/F, N17 ①–④, N13 4a·4b fail-closed 및 F1→F3→F2→F4 계측 범위.
- N14 A2/A3/B/C/D/E/F/G와 I/J typed blocked 경계.
- N18 A1–F의 공식 사실·parser·typed unavailable·A0 호환·offline E2E 범위.
- N16 B/D1, A1 consumer adapter, D2 비활성 prototype.

## 병합 확인

- `git diff --check`: PASS.
- Go `ls-market-feed` 전체: PASS.
- Go gateway N7S9/N18/N14/Calendar/Overseas focused: PASS.
- Rust `cargo check --offline --locked`: PASS (기존/후속 unused 경고 존재).
- frontend `npx tsc --noEmit`: PASS. 최초 통합 실행에서 N7S9 strict decoder의 unknown index narrowing 5건을 발견해 `Obj` helper로 국소 수리 후 재실행했다.
- Python calendar: 35 PASS. 외부 원천은 fixture가 의도적으로 TimeoutError를 내고 unverified를 검증했다.
- 수동 충돌 병합은 N18 aftermarket + N7S9 persistence, N14 last-known/batch/cohort + N17 authority, N2 session contract + N17/N16 cache를 모두 보존했다.

## 작업 보고서 SHA-256

- N18 A1F: `ce360a86b2c302cacc3c7d52fd3c6408b580d7a0182d543781ed760516e8ddc1`
- N7S9 L/R/H: `4906c657b59d4b90cb70edb01f23a3aa5bacde90304758a76d71476efb35d050`
- N2/N10: `d66f39b2cdbb1b5c20a59423050cfe396201e44a4e072aa8a6dfb2ca04052ed9`
- N14 product: `87f7dee8085c4e693556fc69bab82bbb2e1bd652b87d7fca13a00d7724fd314a`
- N17/N13: `34fe5ff1271e402a6a1e43f621e4677d7571bb2fe220a7b34cc2618a02a6f622`
- N16 A/B/D: `eb3dc1c6ed9388ca7e136467524c14256fee4f1e39358e21cbcc32a6109b97d5`

## 코드로 닫을 수 없는 잔여

- N9 첫 10분 socket error 0 운영 관측은 최근 EOF 81로 실패 상태다.
- N7 운영 census는 US universe 12,228, D 등록 1이며 AAPL D/W 최신일도 기준에 뒤처진다.
- M1 보호 격리 tmp 처분은 사용자 결정 전 보존한다.
- N18 감독 실주문 파라미터는 `미정`이며 실주문을 실행하지 않았다.
- N16 지수 앵커와 D2 무손실 source authority는 결정/증거가 없다.
- N10 measurement freeze, native60 resolver, 실제 LEAN fixture, 선행 SHA manifest가 없다.
- U10 provider activation/lifecycle, W/M/Y native/Y finality fixture, schema3 운영 cutover, F4 운영 RSS R_limit은 외부 사실·운영 단계다.
- N14 I의 nullable/date basis, valuation source, holding snapshot precedence, `next_revaluation_at` 계약은 정본에 없다.

이 잔여는 성공으로 바꾸거나 임의 정책을 선택하지 않았다. 다음 단계는 사용자가 별도로 시작할 결과 검수다.

