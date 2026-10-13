# 반박 원문·미열람 정본 절 대조 조사 — Gemini (읽기 전용)

- 담당: Gemini (`gemini-3.1-pro-high`). 총괄·판정: Claude. 저장소: /home/better0101/projects/mytradingdesk (HEAD d2a94b20). 제품 코드·문서 수정 금지, 테스트·빌드·git 쓰기 금지. `.env`·`data/` 읽기 금지.
- 목적: 정본화된 계획 `docs/jobs/todo/three-week-remediation-plan-20260920.md`(v1.2)가 **읽지 않은 원문**과 충돌하거나 빠뜨린 조항이 있는지 찾는 것. 계획을 요약하지 말고, 계획의 각 작업 묶음(W-…)·추적 ID(T-…)와 아래 원문을 대조해 「추가해야 할 조항 / 충돌 / 이미 반영됨」만 보고한다.

## 읽을 원문 (전부 전문)

1. 반박 라운드 원문: `docs/jobs/archive/{m1,m2,n10,n13,n14,n17,n18,n4etf,n7s9}-rebuttal-*/r*.md` 전부(약 30개)와 `docs/jobs/archive/n13-rebuttal-20260907/delta-u11-u12-r1.md`, `delta-u11-u12-r2.md`. draft-*·canon-*·gemini-*·u11-raw는 읽지 않는다.
2. 정본에서 앞선 조사가 읽지 않은 절: N14 `todo/n14-calendar-liveness-ingest-plan-20260907.md` §2·§7.1; N2 `todo/n2-session-engine-plan-20260904.md` §11 후반·§11-1·§11-2; N13 `todo/n13-desk-portfolio-ui-and-n7f-followups-20260907.md` §9·§10·§11.x; N10 `todo/n10-bar-selection-plan-20260905.md` 260~620행; N16 `todo/n16-intraday-minute-cache-plan-20260909.md` §7-1~7-4·§8-1~8-4·§9; N17 `todo/n17-todaybar-authority-phase-b-20260909.md` §2·§5·§6·§7; N15 `todo/n15-us-session-candles-plan-20260908.md` F-2~F-6·C-3; N18 `todo/n18-krx-aftermarket-20260909.md` §1·§2·§4~§8; N1 `todo/n1-data-integrity-ingest-plan-20260904.md` §D 중반·§E·§F; N7 `todo/n7-candle-store-ingest-plan-20260905.md` §2~§8·§12; N9 `todo/n9-feed-observability-plan-20260904.md` N9-1~9·12~13; M2 `todo/m2-series-ledger-incremental-store-20260909.md` §3·§3-A·§5·§6-1·§6-2·§6-4·§7; M1 `todo/m1-series-ledger-memory-plan-20260907.md` §1~§4·§6~§10; N4 `todo/n4-etf-tax-expansion-20260909.md` §0·§1·§3·§4·§5-4.
3. 대조 기준: `docs/jobs/todo/three-week-remediation-plan-20260920.md` 전문.

## 보고 형식

`python3 docs/jobs/todo/broker-api-survey-20260919/tools.py write docs/jobs/todo/three-week-remediation-plan-20260920-rebuttal-crosscheck-gemini.md '...'`로 파일을 만들고 `append`로 절 단위로 이어 쓴다(아래 실행 규칙). 각 항목: 원문 경로·절/행 → 짧은 인용 → 계획의 어느 T/W와 관련 → 판정(추가 필요 / 충돌 / 이미 반영 / 무관) → 근거. 마지막에 「추가 필요」와 「충돌」만 모은 요약표와, 읽지 못한 파일 목록을 적는다. 추측은 「추정」으로 표시한다. 완료 보고는 표준 출력에도 요약을 낸다. 서명 Gemini.

## 실행 규칙 (어기면 세션이 끝난다)

비대화 모드에서 동작하는 명령은 `cat head tail sed grep rg find ls wc cut sort uniq tr python3 git`뿐이며 **모든 명령은 한 줄**이어야 한다. `>` `>>` `|` `&&` `||` `;` `-exec` `$( )`·히어독·여러 줄 `python3 -c`·`printf`·`sha256sum`·`mkdir`·`date`·`echo`·전용 파일 편집·URL 읽기·웹 검색 도구는 쓰지 않는다. 파일 쓰기는 `python3 docs/jobs/todo/broker-api-survey-20260919/tools.py write <경로> '<한 줄 텍스트, 줄바꿈은 \n>'`과 `append`만 쓴다. 텍스트 안의 작은따옴표는 '로 적는다. 긴 파일은 `sed -n '1,200p' 파일`처럼 범위로 나눠 읽는다.
