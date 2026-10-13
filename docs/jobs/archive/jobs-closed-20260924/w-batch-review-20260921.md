# 통합 검수 지시 — W-F2 · W-F4 · W-N15 · W-N7S9-O 일괄 (2026-09-21)

- 요청 모드: plan-and-implement(구현 허가 있음). **이 잡은 검수 전용이다 — 제품 코드·테스트·설정 수정, 커밋, push, 배포 금지.**
- 역할: 검수 Astra(`gpt-6-astra`). 판정은 Claude. 수리가 필요하면 Claude가 별도 Sol 잡으로 발주한다.
- 사용자 지시 근거: 「가능하면 문서내용의 구현부터 몰아서 다 하고 검수는 한 방에 하자」(2026-09-21). 네 브랜치를 한 잡에서 함께 본다.
- 공통 규칙 `PROJECT_RULES.md` 전문을 먼저 읽는다.

## 1. 검수 대상 — 고정 SHA

| 브랜치 | 검수 SHA | 분기 base | worktree 절대경로 | 범위 |
|---|---|---|---|---|
| w-f2 | 24613a40 | 96265dc8 | /home/better0101/projects/mytradingdesk/.worktrees/w-f2 | NXT 컷오버 스키마 3 · 롤백 검증 스크립트 |
| w-f4 | e7499b89 | 96265dc8 | /home/better0101/projects/mytradingdesk/.worktrees/w-f4 | 캔들 캐시 예산 · N13-F4 하네스 |
| w-n15 | 89338476 | e36ced32 | /home/better0101/projects/mytradingdesk/.worktrees/w-n15 | W-N15-d 지표 결손 수정 · 미장 세션 봉 E2E |
| w-n7s9-o | 5126371d | 96265dc8 | /home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-o | N7S9 §9-O 관측 계약 테스트 보강 |

기준 해시 게이트: 각 worktree 의 `git rev-parse HEAD` 가 위 SHA 와 같은지 먼저 확인하고 로그에 적는다. 다르면 그 브랜치 검수를 중단하고 보고한다.

## 2. 작업 공간 — 매우 중요

- **주 저장소 `/home/better0101/projects/mytradingdesk` 는 지금 다른 잡이 detached HEAD 로 전체 검증을 실행 중이다. 이 잡은 주 저장소에서 어떤 git 상태 변경도 하지 않는다** — checkout, reset, clean, stash, worktree add/remove, 브랜치 이동 금지. 읽기(`git log`, `git show`, `git diff`)만 허용한다.
- 검수 실행은 위 네 worktree 안에서 **읽기와 빌드 산출물 생성까지만** 한다. 소스 파일 수정·커밋·브랜치 변경 금지. 되돌릴 수 없는 정리(`git clean`, `rm -rf` 소스) 금지.
- 임시 fixture·보고·캡처는 `/tmp/batch-review-*` 에만 만든다.
- 네 worktree 는 서로 다른 빌드 디렉터리를 이미 갖는다. 포트가 필요하면 w-f2=6411, w-f4=6412, w-n15=6413, w-n7s9-o=6414 를 쓴다.

## 3. 금지 사항 (예외 없음)

- `.env` 를 읽거나 수정하거나 출력하지 않는다.
- `docs/jobs/**` 는 gitignored 다. 절대 커밋하지 않으며 `git add -f` 를 쓰지 않는다.
- 운영 Redis(`mytradingdesk-redis-1`, 6379)에 쓰지 않는다. `FLUSHDB` 금지. Redis 가 필요하면 잡 전용 `redis:7-alpine` 컨테이너를 위 포트로 띄우고 사용 뒤 제거한다.
- 실주문 금지. **키움은 실계좌다 — 코드 추측도 실주문 테스트도 금지.**
- push·배포 금지.
- 주 저장소의 미커밋 문서 변경(`CLAUDE.md`, `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/deployment-runbook.md`, `docs/review-notes.md`)은 Claude 소유다. 건드리지 않는다.

## 4. 브랜치별 검수 초점

### 4.1 w-f2 — NXT 컷오버 스키마 3
- 스키마 버전 상승이 **추가형**인지. 구 소비자 fixture 가 깨지지 않는지.
- 롤백 스크립트가 실제로 롤백을 검증하는지, 0건 선택으로 통과하지 않는지.
- 국장 거래소 선택 계약(정규장/NXT/통합)이 일봉 계열에서 유지되는지.

### 4.2 w-f4 — 캔들 캐시 예산
- 예산 한도가 실제로 강제되는지, 초과 시 조용히 잘리지 않고 관측 가능한지.
- 하네스가 제품 경로를 호출하는지 아니면 재구현인지.
- 캐시 축출이 세션 문맥을 섞지 않는지(규칙 15 — `NX/UN` 과 `J` 캐시 혼용 금지).

### 4.3 w-n15 — 미장 세션 봉·지표 결손
- 지표 결손 수정이 화면에서 **빠진 점을 이어붙이지 않는지**. `lightweight-charts` 는 whitespace 를 렌더 데이터에서 제외하므로 null 을 `{time}` 으로만 넘기면 남은 점이 직선으로 연결된다. 이번 수정이 그 경로를 실제로 끊었는지 재현으로 확인한다.
- 오늘 표시 객체가 저장되지 않는지, 공식 지표·전략·백테스트·워치봇 입력에서 제외되는지.
- 세션 인스턴스가 바뀌어도 같은 거래일의 전 세션 분봉 이력이 지워지지 않는지(규칙 16).
- E2E 가 실제로 선택되는지 건수를 남긴다.

### 4.4 w-n7s9-o — N7S9 §9-O
- 이 브랜치는 테스트 72줄 추가뿐이다. **제품 코드는 base 에 이미 있다.** 따라서 검수 질문은 하나다 — 추가된 테스트가 §9-O 계약을 실제로 고정하는가, 아니면 fixture 를 자기 자신에게 단언하는 공회전인가.
- 특히 `N7S9 all-Failed fixture satisfies contract §2.1 expectations` 안의 단언 중 fixture 리터럴을 그대로 다시 읽는 것들(`allFailedStatus.consumer_store_miss_cohort.complete` 등)은 제품 코드를 통과하지 않는다. 이 지적이 맞는지 확인하고, 제품 함수(`decodeIngestionObservability`, `observationPresentation`)를 통과하는 단언만 유효 증거로 센다.
- §9-O 다섯 항목(추가형 status v3 · 유계 summary · 요청/보존예외 목록 pagination·filter · 처리율과 캠페인 관측을 분리한 UI · Go·TS 소비자)이 base 코드에 실제로 있는지 확인한다. 없으면 차단으로 보고한다.

## 5. 이번 검사 · 이월 검사

**이번에 실행한다** (브랜치별, 선택 건수 0 이면 실패로 본다)

- w-n7s9-o: `node --import tsx --test src/lib/api/ingestion-observability.test.ts` (frontend 디렉터리), Go `go test ./... -run TestN7S9`, Rust `cargo test n7s9`.
- w-f2 · w-f4 · w-n15: 각 브랜치 diff 가 닿는 단위·경계 테스트와, 해당 브랜치가 추가한 스크립트·하네스·E2E.
- 시간대에 닿은 변경이 있으면 `scripts/tz-matrix-test.sh` 의 관련 스위트만 4개 존(UTC · Asia/Seoul · America/New_York · **Pacific/Kiritimati**)에서 돌린다. **Pacific/Honolulu 는 UTC+14 대체가 아니다.**

**최종 통합으로 이월한다**

- `bash scripts/validate-all.sh --full` — 이 명령은 gitignored fixture·venv 가 필요해 **주 저장소에서만** 완주한다. 이번 잡에서 실행하지 않는다. 3차 통합 후보에서 한 번 회수한다.

## 6. 보고 — 원시 로그 필수

브랜치마다 다음을 적는다. 로그 경로가 없는 통과 보고는 무효다.

- 검사 이름 · 실행한 명령 전문 · 대상 SHA · **선택된 테스트 건수** · exit code · 로그 절대경로 `/tmp/batch-review-<브랜치>-<검사>.log`.
- 각 로그 파일 첫 줄에 대상 SHA · 명령 · 선택 건수 · exit 를 적는다.
- 소견은 **차단 · 비차단 · 권고 · 미확인** 으로 나눈다. 요구사항과 무관한 개선을 차단으로 올리지 않는다.
- 차단 소견에는 파일·줄 위치, 도달 조건, 실패 시 사용자에게 보이는 증상을 적는다.
- 실행하지 못한 검사는 통과가 아니라 **실행 불가**로 적고 이유를 적는다.

## 7. 종료 조건

네 브랜치 모두에 대해 4절 초점 항목의 확인 결과와 5절 이번 검사의 로그가 나오면 종료한다. 수리하지 않는다. 차단이 나오면 위치와 재현만 남기고 보고한다.
