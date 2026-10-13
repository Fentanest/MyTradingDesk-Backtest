# W-R01b 구현 보고 — 브로커 API 명세 인덱스 허용목록 정합화 · 2026-09-20

## 대상·범위

- 기준: `main` / `452196b164f91c435ea28de99e98975dad8a1a34`
- 지시서: `docs/jobs/todo/w-r01b-execution-20260920.md` (SHA-256 `a94a46f54214fc1d116be848ed454aa3b68c7c340d948a4fecbcc664c8a0996d`)
- 수행 범위: 지시서 항목 1~3
- 제외: 다른 브로커 명세 본문, `docs/reviews`, env 계약 수리, push·배포

## 구현 결과

1. `toss_asyncapi.json`과 `broker-api-changes-20260919-ko.md`를 `EXPECTED_FILES`·`CLASSIFIED_FILES`·`ROW_CONTRACTS`의 명시적 파일 단위 허용목록에 추가했다. glob·와일드카드나 현행 디렉터리에서의 자기 생성은 추가하지 않았다. 9/19에 이미 갱신된 README 대조일과 Toss OpenAPI 1.2.17 스냅샷에 맞게 검사기의 고정 버전·SHA-256 계약도 정합화했다.
2. KIS 9/9 전체 문서 사본을 `attachments/kis/`로, Kiwoom 9/11 JSON을 `attachments/kiwoom/kiwoom-rest-api-spec-20260911.json`으로 `git mv`했다. `attachments/MANIFEST.md`에 두 파일의 크기·SHA-256·용도를 추가했고, Kiwoom 파일은 `출처 미기록·대체됨`을 명시했다. `attachments/`는 검사기의 `BROKER_ROOT.iterdir()` 중 최상위 일반 파일만 선택하는 대상 밖이므로 MANIFEST를 최상위 파일 허용목록에 추가하지 않았다.
3. README의 `broker-api-changes-20260919-ko.md` 행에 4개 브로커 원본 포털 URL을 명시해 행 계약과 일치시켰다. 9/11 Kiwoom 파일의 원래 최상위 파일명과 새 보관 경로 대응은 MANIFEST에 남겨, 변경 명세의 당시 작업트리 파일명 서술은 유지했다.

## 검증 결과

| 검사·명령·옵션·범위 | 처리 상태 | 대상 소스·관련 입력/환경·재사용 근거 | 결과·종료 코드·핵심 출력 |
|---|---|---|---|
| `.venv-tests/bin/python scripts/verify-api-spec-index.py --check` | 새 실행(최종 후보 재실행) | 검사기, `docs/broker-apis/README.md`, 최상위 파일 집합, 로컬 Markdown 링크 | **통과**, exit 0. `broker API 명세 인덱스 통과: 23 files (Toss 3, Kiwoom 3, LS증권 4, KIS 3, 비교 문서 6, 브로커 외 표면 3)` |
| `bash scripts/validate-all.sh --full` | 새 실행 | 상기 구현 후보. 실행 후 변경은 MANIFEST의 역사적 파일명 설명 보완과 변경 명세 원문 복원뿐이며 env 입력·검사기에 영향 없음 | **실패**, exit 1. 저장소 계약 `273 passed`, 후속 Python `305 passed`, N18 `failures: []`, 브로커 인덱스 23 files 통과, context-service 31 routes 통과, 캔들스토어 단계 완료 후 `Track 6 env 계약`에서 `.env.example 키 수 불일치: expected=152, actual=155`로 중단 |

### 전체 게이트 실패 조사

- 관찰: 루트 `.env`는 152개, `.env.example`은 155개이며 example에만 `LS_FEED_AUTHORITY_DATA_DIR`, `LS_FEED_AUTHORITY_UID`, `LS_FEED_AUTHORITY_GID` 3개가 있다.
- 확정 원인: 기준 코드의 `scripts/verify-env-contracts.py`가 두 루트 파일을 각각 152개이자 동일 순서로 고정했지만, 기준 커밋 이전 `ff51c969`에서 `.env.example`에 위 3개가 추가된 후 검사기와 로컬 `.env`가 갱신되지 않았다.
- 판정: W-R01b 항목 1~3과 직접 연결되지 않은 기존 env 계약 불일치다. 지시서의 범위 밖 실패 수정 금지와 커밋 파일 허용 범위에 따라 수정하지 않았다.
- 미실행/미확인: `set -e` 중단으로 Track 9 생성물 드리프트, strict 시간대 행렬, shell 4종, Rust/Clippy, Go, TypeScript, E2E discovery 등 이후 단계는 이 실행에서 미실행·미확인이다.

## 커밋·배포

- `docs/jobs/**`는 커밋에 포함하지 않는다.
- push·배포는 수행하지 않는다.
- 커밋: `ed9d00a94663bc3462d353588135ffa64267eb06`
- 커밋 메시지: `브로커 API 명세 인덱스 허용목록을 정합화한다`
