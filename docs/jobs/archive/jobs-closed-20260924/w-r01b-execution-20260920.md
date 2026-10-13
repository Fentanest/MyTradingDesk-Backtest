# W-R01b 실행 지시 — 브로커 API 명세 인덱스 허용목록 정합화(전체 검사 게이트) · 2026-09-20

- 배경: `bash scripts/validate-all.sh --full`이 「브로커 API 명세 인덱스」(`scripts/verify-api-spec-index.py --check`)에서 멈춘다. 9/19 조사 커밋(d2b51ebb)이 `docs/broker-apis/` 최상위에 4개 파일을 추가했는데 검사기의 고정 허용목록(`EXPECTED_FILES`·`CLASSIFIED_FILES`·`ROW_CONTRACTS`)에 없다: `broker-api-changes-20260919-ko.md`, `toss_asyncapi.json`, `kiwoom-rest-api-spec.json`, `한국투자증권_오픈API_전체문서_20260909_030000.xlsx`. 구현 허가 있음(계획 v1.3 §6 최종 게이트). 실행자 Sol, 검수 Astra, 판정 Claude. 기준 HEAD 452196b1, clean.
- 원칙(검사기 헤더): 허용목록은 파일 단위 명시이며 glob·와일드카드로 자기 생성하지 않는다. 검사 완화 금지.

## 바꿀 것
1. **정본으로 남길 두 파일을 허용목록·분류·행 계약에 추가**: `toss_asyncapi.json`(`### Toss`, README 23행 기존 행과 원본 URL `https://openapi.tossinvest.com/openapi-docs/latest/asyncapi.json`), `broker-api-changes-20260919-ko.md`(README 63행이 속한 절 — `awk`로 확인 — 에 맞춰 분류·행 계약 추가). `attachments/` 하위는 검사 대상 밖이면 그대로 둔다(대상이면 `attachments/MANIFEST.md`를 인덱스 항목으로 명시).
2. **대체된 두 파일은 최상위에서 `attachments/`로 이동**(정본 큐레이션 유지): `한국투자증권_오픈API_전체문서_20260909_030000.xlsx` → `docs/broker-apis/attachments/kis/`(9/9 사본, 9/19 dirdiff의 구 비교 기준), `kiwoom-rest-api-spec.json` → `docs/broker-apis/attachments/kiwoom/kiwoom-rest-api-spec-20260911.json`(9/11 Gemini 산출, 출처 URL 미기록 — MANIFEST에 "출처 미기록·대체됨" 명시). `git mv`로 옮기고 `attachments/MANIFEST.md`에 행(크기·SHA-256·설명)을 추가한다. `broker-api-changes-20260919-ko.md`·README에서 두 파일을 가리키는 경로가 있으면 갱신.
3. `docs/broker-apis/README.md`가 검사기 행 계약과 일치하도록 필요한 최소 수정(최종 대조 열 등).

## 바꾸지 말 것
검사기의 파일 단위 허용 원칙, 다른 brokers 행, 명세 본문, `docs/reviews`.

## 검증
- `.venv-tests/bin/python scripts/verify-api-spec-index.py --check` exit 0.
- `bash scripts/validate-all.sh --full`을 한 번 실행해 인덱스 단계를 넘어 다음 단계(context-service 인덱스·캔들스토어·env 계약·Rust·Go·TS·discovery·strict TZ)까지의 결과를 기록한다. 범위 밖 실패는 그대로 보고(수정 금지).

## 완료·보고·커밋
보고 `docs/jobs/todo/w-r01b-implementation-report-20260920.md`(단계별 결과 표). 검사기·README·MANIFEST·이동 파일만 한국어 커밋. `docs/jobs/**` 커밋 금지(`git add -f` 금지). push 금지.
