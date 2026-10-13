# 반박 원문 대조 조사 A — Gemini (읽기 전용)

- 담당: Gemini (`gemini-3.1-pro-high`). 총괄·판정: Claude. 저장소: /home/better0101/projects/mytradingdesk. 제품 코드·문서 수정 금지, 테스트·git 쓰기 금지, `.env`·`data/` 읽기 금지.
- 목적: 정본화된 계획 `docs/jobs/todo/three-week-remediation-plan-20260920.md`(v1.2)를 먼저 전문으로 읽은 뒤, 아래 반박 원문 **14개를 하나도 빠짐없이 전문**으로 읽고 계획과 대조한다. 앞선 실행은 이 파일들을 읽지 않고 끝났으므로 이번에는 **파일마다 보고 절이 없으면 미완**이다.
- 대조 관점: 반박 라운드에서 **채택된 결론**(정본에 반영된 것)과 **채택됐지만 정본 본문에 옮겨지지 않은 조항**, **기각된 대안**을 구분한다. 계획의 작업 묶음(W-…)·추적 ID(T-…)·보류 표(§8)와 관련되는 조항만 보고한다. 계획 요약은 쓰지 않는다. 정본에 반영된 조항이 이미 계획에 있으면 「이미 반영」, 계획이 기각된 대안을 다시 채택했으면 「충돌」, 채택 조항이 계획에 없으면 「추가 필요」로 적는다.

## 읽을 파일 (순서대로, 전부)

| # | 경로 | 크기 | 행 |
|---|---|---|---|
| 1 | `docs/jobs/archive/m2-rebuttal-20260909/r1.md` | 47,485 B | 589 행 |
| 2 | `docs/jobs/archive/m2-rebuttal-20260909/r2.md` | 39,893 B | 425 행 |
| 3 | `docs/jobs/archive/m2-rebuttal-20260909/r3.md` | 31,986 B | 297 행 |
| 4 | `docs/jobs/archive/m2-rebuttal-20260909/r4.md` | 26,540 B | 291 행 |
| 5 | `docs/jobs/archive/n13-rebuttal-20260907/r1.md` | 75,402 B | 601 행 |
| 6 | `docs/jobs/archive/n13-rebuttal-20260907/r2.md` | 70,609 B | 585 행 |
| 7 | `docs/jobs/archive/n13-rebuttal-20260907/r3.md` | 60,607 B | 480 행 |
| 8 | `docs/jobs/archive/n14-rebuttal-20260907/r1.md` | 70,645 B | 524 행 |
| 9 | `docs/jobs/archive/n14-rebuttal-20260907/r2.md` | 67,825 B | 621 행 |
| 10 | `docs/jobs/archive/n14-rebuttal-20260907/r3.md` | 40,451 B | 517 행 |
| 11 | `docs/jobs/archive/n14-rebuttal-20260907/r4.md` | 33,043 B | 355 행 |
| 12 | `docs/jobs/archive/n14-rebuttal-20260907/r5.md` | 27,310 B | 293 행 |
| 13 | `docs/jobs/archive/n13-rebuttal-20260907/delta-u11-u12-r1.md` | 42,759 B | 452 행 |
| 14 | `docs/jobs/archive/n13-rebuttal-20260907/delta-u11-u12-r2.md` | 49,637 B | 395 행 |

## 보고

출력 파일: `docs/jobs/todo/three-week-remediation-plan-20260920-rebuttal-crosscheck-gemini-a.md`. 먼저 `write`로 제목을 만들고, **파일 하나를 다 읽을 때마다** `append`로 그 파일의 절을 추가한다. 절 형식: `## <경로> (읽은 행 범위)` → 채택 조항 목록(절/행·짧은 인용·관련 T/W·판정·근거) → 기각 대안 목록(계획이 그것을 다시 채택했는지). 관련 조항이 없으면 「관련 없음」이라고 쓰되 읽은 행 범위는 적는다. 마지막에 「추가 필요」「충돌」만 모은 요약표. 추측은 「추정」 표시. 표준 출력에는 요약표와 실제로 읽은 파일 수/행 수만 낸다. 서명 Gemini.

## 실행 규칙 (어기면 세션이 끝난다)

비대화 모드에서 동작하는 명령은 `cat head tail sed grep rg find ls wc cut sort uniq tr python3 git`뿐이며 **모든 명령은 한 줄**이어야 한다. `>` `>>` `|` `&&` `||` `;` `-exec` `$( )`·히어독·여러 줄 `python3 -c`·`printf`·`sha256sum`·`mkdir`·`date`·`echo`·전용 파일 편집·URL 읽기·웹 검색 도구는 쓰지 않는다. 파일 쓰기는 `python3 docs/jobs/todo/broker-api-survey-20260919/tools.py write <경로> '<한 줄, 줄바꿈은 \n>'`과 `append`만 쓴다. 텍스트 안의 작은따옴표는 '로 적는다. 큰 파일은 `sed -n '1,220p' 파일`, `sed -n '221,440p' 파일`처럼 220행씩 끝까지 읽는다. **파일 하나를 다 읽기 전에 다음 파일로 넘어가지 않는다.**
**본문 텍스트 인자 안에 `|` `` ` `` `>` `<` `$` `&` `;`를 직접 넣지 않는다**(한 줄 명령 검사에 걸려 세션이 끝난다 — A 실행이 15단계 `append`의 표 파이프 문자로 종료됐다). 표 대신 목록을 쓰고, 꼭 필요하면 `\u007c`(|), `\u0060`(`), `\u003e`(>), `\u003c`(<), `\u0024`($)로 적으면 도우미가 풀어 준다. 요약표도 목록으로 쓴다.
