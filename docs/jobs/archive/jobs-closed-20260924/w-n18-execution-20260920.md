# W-N18 실행 지시 — 이월 검사 회수·F 정본화 게이트 기록 · 2026-09-20 (최종 통합 단계)

- 정본: 계획 v1.3 §4 W-N18·§6, N18 정본 §1(2026-09-20 부분 해제 반영)·§11. 실행자: 통합 담당 Sol(회수 검사), 기록 Claude. 착수 조건: 모든 제품 묶음(W-B~W-N18S) 커밋 뒤 최종 통합 후보에서.
- 회수 검사(§6): `validate-all --full` 1회로 회수되는 것 — `TestN6CalendarProjectionReplacesWeekendOnlyAuthority`, Rust 개별 4, `tz-matrix gateway/engine --strict`(full의 `all --strict`에 포함). full로 회수되지 않는 것 — **브라우저 E2E**(N14 B/I/J desktop+mobile, N15 신규 화면, N18 mobile trace, N2 폼, N7S9 UI 패널, N13 Stage3 1440/900/600/390·양 테마·상태 `playwright.n13.config.ts`): 실제 실행·실제 열람, **장치별 출력 디렉터리 분리(덮어쓰기 금지)**, network counter 0 유지 확인.
- N18-F 기록: 9/19 조사로 KIS·Kiwoom 코드값 공식 확인, LS `OrdPtnCode` 미확인 → N18 §1.2 게이트 "부분 해제"(2026-09-20 기록 완료). 배선은 W-N18S에서, LS는 차단 유지, 감독 실주문 조건은 「미정」 유지.
- 보고: 검사별 처리 상태(새 실행/재사용/이월 회수/적용 대상 아님)와 결과(통과/실패/미확인/실행 불가), 선택 건수·exit·로그 경로. 0건 선택·중도 종료를 통과로 쓰지 않는다.
- 커밋: 검사 산출물만(있다면), push는 Claude 판정 뒤 통합 담당이. **`docs/jobs/**` 커밋 금지(`git add -f` 금지).**

- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.
