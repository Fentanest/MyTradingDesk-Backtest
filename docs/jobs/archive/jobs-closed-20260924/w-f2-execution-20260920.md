# W-F2 실행 지시 — NXT 달력 cutover schema 3 재발행·rollback 집합 검증 · 2026-09-20

- 정본: 계획 v1.3 §4 W-F2(Astra 차단 3 정정: 대상은 `nxt-cutover.json` schema 3), N13 단계 5, `docs/deployment-runbook.md` NXT 게이트. 구현 허가 있음(검증·fixture·테스트 범위). 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: W-F1 커밋 뒤 clean(기준 HEAD 기록).
- 경로 기준: publisher `scripts/nxt_calendar.py`(schema 3 발행, :534 부근)·`scripts/nxt-calendar-cutover.py`; reader Rust `apps/open-trading-api/core-engine-rust/src/calendar_contract.rs`(:393 부근 `candle_slot_contract_sha256`)·Go `apps/open-trading-api/api-gateway-go/handlers/calendar_contract.go`(:415 부근); 계약 `apps/open-trading-api/contracts/candle-slot-contract.json`.

## 할 일
1. **격리 데이터 루트**에서 `nxt-calendar-cutover.py` 쓰기 없는 검증 → `--write` 재발행으로 양 reader의 `candle_slot_contract_sha256` 일치·ready 확인(`TestCalendarDualReadSparseV1WriterAndCutover` 재사용 + Rust `calendar_contract` 반례). **운영 `data/shared/market-calendar`는 읽기만, 쓰지 않는다.**
2. **rollback 집합 명시·재현**: 구 reader revision(9/13 배포 `3d863803` 이미지: `git archive 3d863803`으로 스크립트·계약·reader 소스 고정 사본)·구 publisher·구 contract·raw 입력을 격리 사본에 고정. (a) 구 reader가 schema 3을 거부하는 반례, (b) 구 publisher 산출물로 재발행하면 구 reader가 ready로 복귀하는 재현. 현행 publisher에 구 schema 선택 경로가 없으므로 rollback은 구 publisher 사본으로만 가능함을 보고에 기록.
3. 위 절차를 테스트/스크립트로 고정(예: `tests/`의 통합 테스트 또는 `scripts/verify-nxt-cutover-rollback.sh`), 배포 런북 NXT 게이트에서 참조할 수 있게 명령·입력·기대 결과를 보고에 적는다. 운영 cutover·배포는 이 작업 밖(별도 승인).

## 검증
Go `TestCalendarDualRead*`, Rust `calendar_contract` 테스트, 격리 재발행 exit 0, rollback 재현 2건의 exit·산출물 SHA. 0건 선택은 실패.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-f2-implementation-report-20260920.md`. 테스트·스크립트 파일만 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).**

- **병렬 실행 공간·기준(2026-09-21 11:0x Claude 지정, 사용자 「구현 몰아서, 검수 한 방에」 지시 반영)**: 기준은 통합 2차 브랜치 끝 `96265dc8`(main 7669acdd + w-r04·w-n10p·w-ij·w-a1-4(w-e+w-a1)·w-n7s9-2(w-d)·w-n18s + 통합 수리 2). W-N18S가 `calendar_contract.rs/go`·`candle-slot-contract.json`을, 다른 묶음이 `historical_reader.rs`를 이미 바꿨으므로 그 위에서 작업해야 충돌이 없다. `git worktree add .worktrees/<브랜치> -b <브랜치> 96265dc8`. 통합 2차 full이 아직 검증 중이므로 추가 수리 커밋이 붙을 수 있으나 `96265dc8`은 그 조상이므로 나중 병합에 지장이 없다. **검수는 이 잡에서 요청하지 않는다** — 구현·자체 검사·보고까지 완료하고, Astra 검수는 Claude가 나중에 한 번에 모아 발주한다. 따라서 보고서에 자체 검사 결과와 미확인을 빠짐없이 적는다.
