# 최근 3주 코드 작업 검수 — 2026-09-20, Codx

2026-08-31~09-20의 261커밋과 별도 미커밋 통합 후보를 작업서·기존 증거·실제 연결 경로에 대조했다. **작업서 전체 완료 상태가 아니다.** 제품 코드는 수정하지 않았다. 이 기록은 기술 검수이며 Claude의 감사·최종 판정이나 배포 승인이 아니다.

기존 HEAD는 `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`, 통합 후보는 tree `4e2fa297ba1d6c4142921d37b758a7147ab2eac1`이다. 후보 worktree의 4,996개 blob과 tree가 일치한다. primary의 기존 staged N13 변경과 사용자 backlog 변경은 보존했다.

## 확인한 미이행과 회귀

| 항목 | 남은 작업 |
|---|---|
| 통합 검사 | 기존 HEAD에서 통과한 7개 검사가 후보에서 실패. N17 캐시 키/golden 3개, N4 원본 해시 1개, mount·preview 검사·색 토큰 3개 |
| N14-B | 서버 저장·API 이후 UI snapshot decoder/store/bootstrap 연결 누락 |
| N14-I/J | 정본에 있는 표시용 세후 추정·재계산 기한 미구현, 현재가 색은 여전히 매입 손익 기준 |
| N2 | 서버의 전건 세션 필수화와 UI의 quote_tick 한정 필수 검사 불일치. 빈 세션 3종의 UI 차단 누락 재현 |
| N14-D/E/F/G | 주말 큐→송신 연결, batch 계측/소비자, 키 회전 store adapter·generation bundle 미완 |
| N13 F1/F4 | raw 거래 소비자 전환·합산 cache 예산/pin 계수·부하 하네스 미완 |
| N17 | 실제 Redis 권위/원자 commit·epoch 소실 검사 2개 skipped. 현재 후보의 full/호환 배포 게이트 미완 |
| N16-A1/D2·N13-U10·N10 | adapter/prototype/공식 필드 준비와 실제 제품 연결·착수 게이트 충족을 구분해야 함 |

기존 작업 보고에서 '외부 사실·운영 단계만 남음'으로 묶은 항목 중에는 미완 구현과 계측 코드가 있다. 이번에는 수정하지 않고 [상세 검수 보고](reviews/three-week-review-20260920.md)에 요구 조항·소스 위치·재현·작업별 상태를 기록했다. 기존 완료 보고와 실패 로그도 보존했다.

## 검증 범위

독립 검사: 후보 observation 3 PASS, N15-A1 4TZ 각5 PASS, Go gateway handlers 18 PASS/4 FAIL, pricing·portfolio·marketdata 표본12 PASS. 공유 architecture 184개 중179 PASS/5 FAIL이었으며, 후속 대조에서3개는 신규 후보 회귀,2개는 Git/환경 사본 문제로 분류했다. Git 문맥 보충 뒤1개는 PASS,1개는 비밀 `.env` 미복제로 실행환경 미충족이다. 실제 Redis 권위 검사는1 PASS/2 SKIP이다.

위7개 회귀는 HEAD 대조군에서 모두 PASS다. N17의 세 실패는 키/golden 검사와 새 계약의 불일치로 확인됐으며 곧바로 런타임 캐시 버그라고 단정하지 않았다. 이번에 전체 full/strict TZ·브라우저·운영 배포·실계좌 시험을 실행하지 않았다. 모든 과거 코드 분기에 대한 새 무결함 판정이 아니다.

Gemini Flash 보충 검수는 사용자 명시 승인 후 수행했다. 화면 연결·폼 불일치는 채택하고, 제한된 입력 사본 때문에 생긴 서버 호출자/N17 문서 부재 주장은 기각했다. 원 결과와 채택/기각 근거를 상세 보고 옆에 보존했다.

## 문서 정리와 후속

N16-A0 정본/구현/검수, 관측 종결, N15-A1, N14-H **6건**을 [완료 보관 폴더](reviews/review-closed-20260920/INDEX.md)로 옮겼다. 이동 전후 원문 해시를 보존하고 부모 문서 참조를 갱신했다. 상위 N16/N15/N14와 나머지 미완 정본은 todo에 남겼다.

N4의 E2 미입증·E5 미확인은 원 발행에서 허용한 종료이고 E3/E4는 별도 후속이다. 현 후보의 N4 해시 회귀는 새로운 통합 문제로 기록했다. N18 감독 실주문 조건은 사용자 답변 '미정', M1 보호 tmp 처분도 미정으로 유지했다.

commit·push·배포·운영 데이터 변경은 없다. 상세 지시·검수 원문과 로그는 저장소 규칙대로 gitignored jobs 아래 보관하며, 이 장기 문서가 핵심 결과와 후속을 연결한다.

## 후속 main 통합

사용자 지시에 따라 위 검수 뒤 미커밋 구현 후보를 `ff51c9692c8c78100730684178aa43fcf0f9696b`로 고정해 `main`에 push했다. GitHub 기본 브랜치와 원격 HEAD를 `main`으로 바꾸고, 내포가 확인된 local·remote `dev`와 여섯 detached 작업 worktree를 정리했다. 원본 patch·untracked·jobs·refs bundle과 복원 검증은 `docs/jobs/archive/main-consolidation-20260920/INTEGRATION-RESULT.md`(저장소 밖 로컬 보관함으로 이관)에 보존했다.

통합 후보의 `validate-all --full`은 저장소 계약 단계에서 267건 통과, 6건 실패, 경고 2건으로 중단되어 이후 언어·브라우저 단계는 실행되지 않았다. 한 건은 `.env` 미복제로 인한 환경 미충족이고, 계약 실패 다섯 건 중 N1 durable write와 M2 raw owner 두 건은 앞선 검수 이후 추가 확인됐다. 요청 범위에 따라 이 실패와 미구현 항목을 수정하지 않고 그대로 기록했다.
