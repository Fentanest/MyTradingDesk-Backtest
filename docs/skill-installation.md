# 프로젝트 스킬 설치·유지보수

2026-09-12 Codx. 사용자가 승인한 에이전트 지침 정리와 프로젝트 스킬 도입을 반영했다. 설치 파일의 메타데이터 버전은 1.0.0이다.

## 출처와 프로젝트 변경

비교 자료는 로컬 worklazytools의 공통/역할/호출 문서와 `.agents/skills`의 디버깅·검증·Playwright·React·UI·디자인 절차다. 비교 당시 최신 자료는 미커밋 작업트리에 있었으므로 upstream 커밋 버전이라고 표시하지 않는다.
이 저장소의 7종은 승인된 요구와 기존 코드·검사 진입점에 맞춰 작성한 프로젝트 전용 문서다. 외부 Vercel/Anthropic/OpenAI 스킬의 원본 설치본이라고 표방하지 않으며 그 가이드·스크립트·벤더 파일을 복사하지 않았다. 설치에 패키지 다운로드·전역 설정·hooks·MCP·브라우저 실행을 추가하지 않았다.

- 검증·디버깅은 worklazytools의 범위 한정·결과 재사용·가설 검증 방향을 반영하고 다언어 소비자·운영 입력·배포 게이트를 연결했다.
- 브라우저는 별도 CLI 래퍼 대신 저장소의 기존 Playwright runner와 N13 후보 소스/격리 설정을 안내한다.
- React는 이 저장소의 Next.js·공용 미러·실시간 구독 구조를 사용한다. worklazytools의 Next.js 제외 문구를 이식하지 않았다.
- UI·디자인은 기존 공용 토큰과 시장·세션·상태별 검토를 기준으로 작성했다.
- 거래 계약 점검은 새로 작성했다. 기존 공통 정책·계약 원본·모듈 헤더·검사로 안내하며 새 시장 시간표나 정책 사본을 만들지 않는다.

## 배치와 담당

| `.agents/skills/` 경로 | 기본 담당 | `.claude/skills/` 동일 사본 |
|---|---|---|
| mtd-scoped-verification/SKILL.md | Claude 선정·감사·판정, Sol 실행, Astra 검수, Gemini 증거 | 있음 |
| mtd-systematic-debugging/SKILL.md | Sol | 없음 |
| mtd-browser-verification/SKILL.md | Sol·Astra·브라우저 환경이 있는 Gemini | 없음 |
| mtd-react-next-review/SKILL.md | Sol·Astra | 없음 |
| mtd-ui-review/SKILL.md | Gemini | 없음 |
| mtd-frontend-design/SKILL.md | Claude 설계·Sol 구현 | 있음 |
| mtd-trading-contract-review/SKILL.md | Astra·Sol·Gemini 명세 근거 | 없음 |

공통 정책은 [PROJECT_RULES.md](../PROJECT_RULES.md), 검사 경로는 [verification-guide.md](verification-guide.md), 운영 절차는 [deployment-runbook.md](deployment-runbook.md)를 참조한다. 두 설치 루트의 깊이가 같아 SKILL.md의 상대 링크도 동일하게 동작한다.

## 갱신·인식 확인

스킬을 갱신하면 관련 작업의 예시에서 범위·권한·검사 선정이 적절한지 검토하고 두 사본을 함께 수정한다. 이름·description·메타데이터, 상대 참조, 두 사본의 바이트 일치와 `git diff --check`를 확인한다. 설치된 skill-creator가 있으면 그 `scripts/quick_validate.py <스킬 디렉터리>`도 실행한다. 프로젝트 스킬 자체를 확인하려고 제품 전체 검사를 돌리지 않는다.

현재 작업에서 파일 배치와 정적 검증은 수행했다. 작성 세션의 자동 스킬 목록에는 신규 7종이 아직 나타나지 않았으며, Claude·Gemini의 자동 인식과 실제 업무 실행은 미확인이다. 새 세션에서 각 도구가 제공하는 스킬 목록을 확인한다. 파일을 직접 읽은 사실과 런타임 자동 발견을 혼동하지 않는다. 인식 부재를 이유로 임의 전역 경로 설치나 설정 변경을 하지 않는다.

검증 결과·기존 변경 보존 근거는 [검토 기록](review-notes.md)에 남긴다. 설치 파일과 이 문서는 Git으로 버전 관리한다.
