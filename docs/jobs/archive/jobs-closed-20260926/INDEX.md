# jobs-closed-20260926 — todo 종결 문서 보관

- 보관일 2026-09-26, Claude(Opus 5.5). 캠페인 정본 `docs/jobs/todo/todo-closeout-campaign-20260924.md` §A·§F.
- 분류: Gemini 3.1 Pro 1차 분류 → Claude 대조(살아 있는 정본·잔여 실행서·작업 JSON 이 참조하거나 트랙이 열린 문서는 todo 에 유지).
- 파일별 sha256·원래 위치·종결 사유: `MANIFEST.json`. 유지한 문서와 사유: 같은 파일 `kept_in_todo`.
- `broker-api-survey-20260919/`(공개 API 명세 사본 753개, 33MB)는 git 에 넣지 않고 로컬에만 보존한다.

| 항목 | 종결 사유 |
|---|---|
| 3주 검수 반영 계획 v1.2와 검토·교차검증 기록 10건 | W-* 통합 1~4차로 종결(캠페인 §A 25) |
| N4 ETF 과세 차단 게이트 정본·증거 | 과표기준가 자료 미확보로 종결, backlog 이월(§A 16) |
| N9 피드 관측성 | 운영 조건 재정의로 종결(§A 17) |
| N14 E/F 인수서, N15 B 잔여 실행서 | 잔여 실행서 v4 로 대체(§A 11·12) |
| STOP5 ruff 기준선 | 구현·통합 완료 |
| 9/21 사용자 결정 대기 | 캠페인 §E 결정표로 흡수 |
| W-N17R·W-N9I 증거, M2 9/12 입력 | 해당 실행 종결 |
| 9/19 증권사 API 조사 | 결론은 review-notes·backlog·docs/broker-apis 로 이관 |

## 2026-09-26 저녁 2차 추가 — Claude(Opus 5.5)

사용자 「todo 에서 완료한 문서 정리」. 1차 정리 뒤 종결 조건이 새로 충족된 문서만 옮겼다(main 반영 커밋·검수 배치 상태·backlog 기록을 프로그램으로 대조). 파일별 sha256·원래 위치·사유는 `MANIFEST.json` 의 `closed_batch: "2026-09-26 저녁"` 항목, 계속 남긴 문서의 사유는 `kept_in_todo`.

| 항목 | 종결 사유 |
|---|---|
| INC-20260926 WAL receipt 장애 작업지시서 | 60b4bf8c 운영 배포로 종결(ready·18/18 redo), 후속은 backlog |
| OPS 잡건(OPS-1~5) | 전부 main 반영, OPS-5-TOSS Astra 통과 |
| C6 계획과 발주·검토 지시서 | C6-3·C6-4a/4b·C6-5 전부 main 반영·검수 통과 |
| M1 메모리 계획·고아 tmp 삭제 기록 | 유지 사유(tmp 8개) 해소, M1-A' 는 backlog 보류 |
| STOP5-1 미사용 라우트 단계1과 검토 지시서 | 단계1 main 반영·배포, observe 는 9/25 사용자 결정(라우트 유지)으로 불필요 |
