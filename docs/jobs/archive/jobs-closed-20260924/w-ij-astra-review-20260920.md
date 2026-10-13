
## W-IJ-c 변경점 한정 재검수 (대상 `678c2501..62923c3e`, 2026-09-21)

- 배경: 당신의 W-IJ-b 검수(`task-mua208gj-yg6q64`) 차단 2 — (1) `projection_display.go:387` 닫힌 축 종가 조회가 `requireDate=""`로 W-B 날짜 정책 우회(9/18 15:31 KST 저장 9/17 종가·당일 피드 → 전날 종가 선택), (2) `pricingRevision` 갱신이 projection 응답 수신뿐이라 설정 저장→포트폴리오 재계산 경로 없음. Claude 판정 차단 채택 → Sol W-IJ-c 커밋 `62923c3e`(종가 날짜와 설정 재평가 연결).
- Sol 보고: `docs/jobs/todo/w-ij-implementation-report-20260920.md` 「W-IJ-c」 절. 원로그 `/tmp/w-ij-c-*.log`(첫 줄 SHA; 초기 실패 실행 일부 원로그 미보존을 보고서에 명시 — 그 항목은 최종 로그로만 판정).
- 확인할 것: (1) 닫힌 축 종가 선택이 W-B `lastKnownDailyClosePolicy`(eligible·requireDate)를 **재사용**(복제·재정의 없음)하고 날짜 불일치면 feed_snapshot→holding_snapshot으로 내려가는지; 위 fixture의 projection HTTP 반례(`source=feed_snapshot·70,900`)와 확정 종가(당일 날짜) `daily_close` 반례 존재·통과. `^TestN14B` 회귀 무변경. (2) 설정 저장→열린 PortfolioPanel로 revision 전달 경로가 실제 현행 구조(스토어/컨텍스트/이벤트)를 타는지, 만료 전 설정 저장 1회 → 재계산 정확히 1회·그 외 0 반례; 새 전역 상태 발명 최소화. (3) W-IJ-b에서 확정된 달력·스케줄러·서버 J 계약 불변. (4) E2E 재사용 근거(소스 diff가 E2E 대상 밖) 또는 재실행 결과·캡처 실제 열람. (5) Go 4TZ(UTC·Asia/Seoul·America/New_York·Pacific/Kiritimati) 10×4, 프런트 684, tsc·ESLint exit·로그 첫 줄 SHA. (6) 커밋 범위·`git diff --check`·docs/jobs 미포함·worktree clean.
- 출력: 항목별 차단/비차단/권고/미확인 + 파일:행·명령·exit, 통합(2차) 가능 여부. 서명 Astra.

## W-IJ-d 변경점 한정 재검수 (대상 `62923c3e..fdb56927`, 2026-09-21)

- 배경: 당신의 W-IJ-c 검수(`task-mua3h134-us4epg`) 차단 1 — 설정 저장 1회가 projection 요청 2회(계좌별 revision vs batch 집계 revision, E2E echo 은폐). Claude 채택 → Sol W-IJ-d 커밋 `fdb56927`(설정 저장과 배치 리비전 역할 분리, E2E echo 제거·실제 SHA-256 집계 revision 적용).
- 확인할 것: (1) 저장 통지와 batch revision의 역할 분리 방식 — 통지가 재계산 트리거 1회만 만들고 응답의 집계 revision 채택이 재요청을 만들지 않는지(identity 구성 확인), 저장 2회 연속·응답 지연·만료와 저장 동시 발생에서 요청 수 상한과 마지막 응답 채택. 당신의 이전 독립 재현 스크립트(실제 publisher·subscriber·scheduler·revision 채택 함수 + batch 해시 규칙 합성)를 새 코드로 다시 실행해 `added == 1`을 확인. (2) 서버 계약 변경이 있으면 additive·기존 소비자 무영향(`^TestN14I` 4TZ). (3) E2E fixture가 실제 계좌별/집계 revision 차이를 반영하는지(echo 잔존 0), desktop/mobile 2건 실제 실행·캡처 열람. (4) W-IJ-b/c 확정 계약(달력·스케줄러·서버 J·종가 날짜 정책) 불변. (5) 관련 단위 14·전체 685·tsc·ESLint 로그 첫 줄 SHA·exit. (6) 커밋 범위·`git diff --check`·docs/jobs 미포함·clean.
- 출력: 항목별 차단/비차단/권고/미확인 + 파일:행·명령·exit, 2차 통합 가능 여부. 서명 Astra.
