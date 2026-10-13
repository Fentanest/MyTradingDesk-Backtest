# W-N10P 실행 지시 — N10 착수 게이트 산출물 준비(②③ 먼저) · 2026-09-20

- 정본: 계획 v1.3 §4 W-N10P(조건부), N10 정본(`docs/jobs/todo/`의 n10 계획서 — 실행 전 `rg --files docs/jobs/todo | rg n10`으로 확정). 구현 허가 있음(준비 산출물·fixture·resolver 범위, production 구현 아님). 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: 주 작업 공간 full 검증 종료 뒤(별도 worktree 가능, 브랜치 `w-n10p`).
- 항목: ② native60 mapping resolver/revision(`ProviderNative(60m)` dispatch; 회귀: 시작/끝·coverage·경매·결손행, 마지막 bucket 15:00), ③ 실제 LEAN Slice/OnData fixture(image digest·CSV digest·TZ·label/Time/EndTime). ①(계측·상한/retention/재배송 동결표)은 측정 하네스만 만들고 수치 동결은 Claude/Astra, ④ 인수 manifest(N16-C1·N2·N14-E·N9 SHA)는 선행 묶음 종료 뒤 Claude가 채운다.
- 보존: production 구현은 4개 모두 통과 뒤 별도 정본. LEAN 제거 금지(백테스터=LEAN 래퍼).

## 검증
Rust `n10p_` resolver 회귀(4 TZ 동일 결과), fixture 재현 스크립트 exit 0·digest 기록.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-n10p-implementation-report-20260920.md`. 산출물·테스트만 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).**

- **병렬 실행 공간(2026-09-21 지정, Claude)**: `git worktree add .worktrees/w-n10p -b w-n10p 6d374245`(통합 1차 후보; main ff 예정). 다른 worktree·주 작업 공간 수정 금지. 소유: 신규 `n10p_*` resolver·테스트·fixture·재현 스크립트만; 기존 후보 브랜치 소유 파일(W-D `candle_store.rs`·`us_candle_store.rs`·`ls_coordinator.rs`, W-A1 receipt, W-IJ pricing, W-R04 watch, W-N18S `session*.rs`·세션 계약)은 수정 금지 — 필요한 연결이 있으면 보고에 적고 보류. 자원 분리: `CARGO_TARGET_DIR=/tmp/mtd-w-n10p-target`, LEAN fixture는 별도 Compose 프로젝트명/출력 디렉터리(`/tmp/mtd-w-n10p-lean`), 운영 컨테이너·운영 Redis 금지. 원로그 `/tmp/w-n10p-*.log`(첫 줄 SHA·명령·선택 수·exit).

## 추가 항목 W-N10P-b — 검수 권고 2건 반영 (브랜치 `w-n10p`, `8338f478` 위 별도 커밋, 소규모)

- 배경(Astra `task-mua2htpq-6vaspp` 검수 → Claude 판정: 준비 범위 **통과**, 권고 2건 반영): (1) 재현기 `scripts/n10p_reproduce_lean_ondata.sh:46`의 algorithm timezone `America/New_York`가 고정 문자열 — 엔진에서 `TimeZone.Id`를 직접 관측·출력해 fixture 기대값과 대조. (2) 재현기 12행의 초기 데이터 복사용 `docker run`에 `--pull=never` 부재(Compose는 `pull_policy: never`) — 전체 재현 경로에서 pull 금지 보장.
- 바꿀 것: 위 2건만. LEAN 관측 fixture의 기존 기대값(primary 09:00→09:00, auxiliary 09:00→09:05, Time==EndTime)·digest 계산 방식은 바꾸지 않되, TimeZone.Id 관측 추가로 관측 fixture 내용이 바뀌면 새 SHA-256을 보고에 기록하고 이전 SHA와의 차이 사유(추가 필드)를 적는다.
- 검증: 재현 스크립트 1회 실제 실행(exit 0, 관측 4행+TimeZone.Id), 정적 검사. 원로그 `/tmp/w-n10p-b-*.log`(첫 줄 SHA·명령·선택 수·exit). Rust 4TZ는 resolver 미변경이면 재사용(근거: `git diff --exit-code` 결과 기록).
- 보고·커밋: 보고서 「W-N10P-b」 절, 브랜치 `w-n10p` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지, `.env` 금지, 운영 컨테이너·Redis 금지.
