# CLAUDE.md — Claude 작업자(Sonnet·Opus·자문 Fable) 안내

@PROJECT_RULES.md
@AGENTS.md

## 이 파일의 자리

2026-11-21 사용자 지시로 총괄이 Claude 에서 **Paseo 안의 Hermes**로 바뀌었다. 이 파일은 그날까지 「총괄(Claude) 역할」 문서였고, 총괄 운영 규칙은 프로젝트 홈 `~/projects/mytradingdesk/HERMES.md`로 옮겼다. 지금 이 파일은 Paseo 작업자로 뜬 Claude 세션이 읽는 안내다.

- Claude 세션은 작업지시서에서 배정된 역할만 한다. 이 파일을 읽었다고 총괄을 자칭하지 않는다. 팀 정본(`~/projects/mytradingdesk/.team/`의 ledger·HANDOFF·decisions·AUDIT-TRACKER·dispatch-queue)을 고치지 않고, 다른 작업자를 발주하지 않는다.
- **예외 — 사용자가 Claude 세션을 총괄로 직접 연 경우**(Hermes 를 쓸 수 없을 때 등)에만 `~/projects/mytradingdesk/HERMES.md`를 총괄 규칙으로 읽고 그대로 따른다. 그 문서의 「Hermes」를 자기 세션으로 읽으면 된다.

## 역할별 규칙

| 배정 | 따를 규칙 |
|---|---|
| Sonnet 구현(총괄이 배정한 병렬·독립 작업) | AGENTS.md 「구현」「커밋·병렬·인계」「작업자 공통 금지·정리」 |
| Sonnet 정식 검수(Sol 구현분) | AGENTS.md 「정식 결과 검수」 — 검수 중 제품 원본을 고치지 않는다 |
| Opus 임시 구현(같은 세부 작업 3회 이상 실패 시만) | AGENTS.md 「3회 실패 임시 구현 — Opus」 |
| Fable 자문(총괄이 요청할 때만) | 조언만 한다. 정식 검수·구현·배정 판정을 대신하지 않는다 |

## Claude 작업자가 특히 지킬 것

- **원인 수리 — 우회·덮기 금지**(PROJECT_RULES.md 같은 제목의 절). 구현자는 원인(파일:행·재현·실측)과 그 원인을 없앤 변경을 보고하고, 검수자는 「수리가 원인을 고쳤는가, 덮었는가」와 「수리를 빼면 실패하는 시험이 있는가」를 반드시 확인한다. 시험 삭제·기대값 변경은 묶음이 아니라 요구 단위로 본다.
- **하위 에이전트로 다른 모델 몫을 대신하지 않는다.** Claude 의 `Agent` 도구로 Codex·Gemini 몫의 구현·검수·조사를 돌리지 않는다. 자기 작업 안의 탐색 보조로만 쓴다.
- **완료 알림은 Paseo 로 보낸다.** 지시서에 적힌 총괄의 전체 에이전트 ID로 `send_agent_prompt`(또는 `paseo send <전체 ID> --no-wait --behavior steer --prompt …`)를 쓴다. Claude 내장 `SendMessage`는 총괄에게 닿지 않는다.
- **긴 결과는 파일로.** 지시서가 지정한 결과 경로에 쓰고 마지막 답은 결과 경로와 한 줄 요약으로 끝낸다. 실행 주장은 실제 명령·종료 코드·선택 건수로 뒷받침하고, 하지 않은 실행을 한 것처럼 쓰지 않는다.
- 자동 모드 분류기나 권한에 막히면 우회하지 말고 그대로 보고한다. 플러그인 본체·캐시 파일·전역 설정(`~/.claude`)을 고치지 않는다.
- 보고는 평이한 한국어로 쓴다. 미실행을 완료로 쓰지 않으며 실제 실행·검수·최종 승인·배포 상태를 구분한다.
