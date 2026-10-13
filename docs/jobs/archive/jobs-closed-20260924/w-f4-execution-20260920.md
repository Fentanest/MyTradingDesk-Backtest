# W-F4 실행 지시 — legacy CandleStore를 historical 예산에 합산·계측 · 2026-09-20

- 정본: 계획 v1.3 §4 W-F4, N13 단계 5, `archive/n13-rebuttal-20260907/r1.md` §16.2. 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: W-F2 커밋 뒤 clean(기준 HEAD 기록).
- 경로 기준: `apps/open-trading-api/core-engine-rust/src/candle.rs`(:48-63 legacy `CandleStore`), historical 예산 코드(`historical_reader.rs`·관련 `*_budget*`), 하네스는 `apps/open-trading-api/core-engine-rust/benches/` 또는 `tools/` 중 기존 관례.

## 바꿀 것
1. legacy `CandleStore`를 historical 예산과 **합산**(B=256MiB 설계값): pinned `Arc` 참조 과금·해제, 공유 allocation 중복 계수 금지.
2. 계측 하네스: 50/100/200종목 × 1/2잡, cold1+warm20, 고정 fixture·동일 build. 결과표 `R_idle/T_peak/J/A_margin/R_other`(측정치). **`R_limit`은 발명하지 않는다** — 별도 표로 Claude/Astra가 정본화.
3. F3 proof·generation 보존, F2→F1/F3 invalidation 통합 회귀를 마지막에 1회.

## 바꾸지 말 것
저장 형식, proof 의미, F1 allowlist, 운영 데이터.

## 검증
Rust `n13_f4_`(합산·중복 계수 0·해제 후 예산 복귀·상한 초과 시 typed 거부), 하네스 결과 JSON(입력 fixture SHA·build revision 포함), 통합 회귀 PASS.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-f4-implementation-report-20260920.md`(결과표 포함). 제품·테스트·하네스 파일만 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).**

- **병렬 실행 공간·기준(2026-09-21 11:0x Claude 지정, 사용자 「구현 몰아서, 검수 한 방에」 지시 반영)**: 기준은 통합 2차 브랜치 끝 `96265dc8`(main 7669acdd + w-r04·w-n10p·w-ij·w-a1-4(w-e+w-a1)·w-n7s9-2(w-d)·w-n18s + 통합 수리 2). W-N18S가 `calendar_contract.rs/go`·`candle-slot-contract.json`을, 다른 묶음이 `historical_reader.rs`를 이미 바꿨으므로 그 위에서 작업해야 충돌이 없다. `git worktree add .worktrees/<브랜치> -b <브랜치> 96265dc8`. 통합 2차 full이 아직 검증 중이므로 추가 수리 커밋이 붙을 수 있으나 `96265dc8`은 그 조상이므로 나중 병합에 지장이 없다. **검수는 이 잡에서 요청하지 않는다** — 구현·자체 검사·보고까지 완료하고, Astra 검수는 Claude가 나중에 한 번에 모아 발주한다. 따라서 보고서에 자체 검사 결과와 미확인을 빠짐없이 적는다.
