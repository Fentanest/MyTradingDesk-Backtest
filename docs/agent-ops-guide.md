# 에이전트 운영 도구 — 설치·증거 기록·묶음 검수

## 적용과 전제

프로젝트 루트에 ZIP 내용을 그대로 합쳐 덮어쓴다. 제품 코드·기존 의존성·배포 스크립트·전역 설정·API 키는 포함하지 않는다. Python 3.10+·git이 필요하며 Codex 발주에는 기존 Node·공식 Claude용 Codex 플러그인이 필요하다. Python 추가 패키지는 설치하지 않는다.

```bash
python3 -m unittest discover -s tests/agent_ops -v
python3 scripts/agent_ops.py doctor
python3 scripts/codex_direct.py doctor
```

`doctor`는 로컬 설정과 설치된 companion 계약을 확인하며 모델 잡을 발주하지 않는다.

## 어떤 파일이 실제로 실행되는가

| 파일 | 기능 |
|---|---|
| `scripts/agent_ops.py` | 원문 추출·계획 해시·테스트 영수증·누적 상태·조건 판정·묶음 검수 발주/회수 |
| `scripts/codex_direct.py` | 설치된 companion 직접 실행·실제 모델/cwd/sandbox 확인·발주 예약·중복 방지 |
| `scripts/gemini_research.py` | Gemini Hydrogen(`gemini-4-hydrogen-high`) 명시·셸 허용·전경 실행·결과/오류 영속 보관 |
| `docs/agent-ops-config.json` | 모델 매핑, 5개/800줄 초기 상한, 고위험 경로·줄 수 제외 목록 |

프로그램은 원문·해시·개수·검사 영수증·누적 상태를 기록한다. 정식 검수자가 전체 요구사항·소스·증거를 직접 대조한다. shell 문자열을 eval하지 않는다. 자동 Stop hook·daemon은 설치하지 않는다.

총괄이 묶음을 맡긴 부총괄 Neon이 구현자를 지시하고 검수한다. 구현은 DeepSeek이 주력이고 병렬 작업에는 Sonnet도 참여한다. 어려운 작업과 같은 지적을 5회 고쳐도 해결되지 않은 작업은 Neon이 직접 수정하고 별도 Neon(`neon-review-<작업>`)이 검수한다(2026-12-16 사용자 지시로 Opus 검수 대리 금지). 계획 기술 검토와 5회 규칙의 마지막 원인·설계 검토는 계획 검토 Neon이 맡는다. [PROJECT_RULES.md 「에이전트 배정·검수」](../PROJECT_RULES.md)

## 1. 조사와 입력표

정본 계획에 있는 요구사항을 Gemini가 작은 항목으로 나누고, 각 항목에 실제 코드 범위와 관련 검사 입력을 연결한다. `docs/agent-ops-examples/task.example.json`을 형식으로 사용하되 경로·SHA·완료 기준은 실제 값으로 채운다. 샘플을 통과 증거로 사용하지 않는다. 승인 계획 파일의 SHA는 셸에서 계산할 수 있으며 비밀 파일을 읽지 않는다.

```bash
python3 scripts/gemini_research.py --prompt-file "$PROMPT_FILE" --task-id "$TASK_ID"
```

이 보조 실행기는 `gemini-4-hydrogen-high`만 호출한다. 실제 한도 초과가 확인되면 `gemini-3.8-flash-high`는 런북 §0 표의 Gemini 값(model 만 교체) 또는 §3 의 직접 `agy` 호출로 다시 부른다. 자동 전환 기능은 없다.

입력 JSON은 기존 gitignored `docs/jobs/todo`에 둔다. `approved_plan`은 승인 원문의 정확한 범위·파일 해시다. `requirements`에는 원문에서 도출된 완료 기준과 실제 파일 범위를 넣는다. 구현자의 ‘완료했다’ 보고만 증거로 쓰지 않는다. 정식 검수자가 요구사항 전체 포함 여부도 직접 확인한다. `area`는 같은 묶음에서 유지하는 기능 식별값이며 모델/폴더 이름이 아니다.

`tests[].input_paths`는 검사에 관계된 코드·테스트·설정·fixture·의존성 계약을 포함한다. 프로그램은 입력 목록 자체의 완전성을 증명하지 못하므로 Gemini/구현자와 정식 검수자가 의존 관계를 확인해야 한다. 검사 실행기·기대값·필터 변경도 목록에서 누락하지 않는다.

## 2. 국소 검사와 증거 기록

```bash
python3 scripts/agent_ops.py run-test --task "$TASK_JSON" --id unit-search --kind unit -- \
  python3 -m unittest tests.test_search
python3 scripts/agent_ops.py check --task "$TASK_JSON"
```

위 단위 검사 명령은 예시다. 실제 프로젝트 진입점은 verification-guide.md와 후보 소스에서 확인한다. `--kind unit/browser`는 실행 로그에서 실제 양수 테스트 건수를 확인하며, 현재 파서는 unittest·pytest/Playwright·Node TAP·Go JSON·Rust cargo·Vitest의 지원되는 요약 형식을 해석한다. 알 수 없는 출력/0건은 통과시키지 않는다. build/static은 실제 종료 코드·입력 불변·로그 존재로 기록하고 테스트 수행으로 표시하지 않는다. 기존 검사 출력을 지원하려면 파서를 근거 있게 확장하고 도구 단위 테스트를 먼저 추가한다.

영수증·키 없는 원장·예약은 `<git-common-dir>/agent-ops`에 저장된다. HEAD가 같아도 실제 입력 바이트가 달라지면 검사가 무효다. 반대로 같은 바이트를 보존 커밋으로 저장했다는 이유만으로 무효화하지 않는다. 검사 환경·외부 입력 변화가 있는 결과는 목록 해시만 보고 재사용하지 않는다.

`check`는 외부 API 없이 승인 계획 해시·원문 범위·검사 영수증·소스 동일성·누적 상한·고위험 표시를 확인한다. `continue_accumulating`, `collect_evidence`, `repair_or_run_required_tests`, `review_required`로 상태를 반환한다. 로컬 증거 기록은 요구사항의 의미상 충족 판정이나 정식 검수 통과가 아니다. 원문 누락·검사 누락/변경은 보충하며, 정식 검수자가 전체 요구사항·소스·증거를 직접 대조한다.

## 3. 영역 전환·검수 시점

```bash
python3 scripts/agent_ops.py boundary --batch "$BATCH" --event area \
  --next-description "다음 승인 작업의 기능·입출력·의존 관계"
python3 scripts/agent_ops.py boundary --batch "$BATCH" --event final
python3 scripts/agent_ops.py status
```

5개/800줄과 고위험 경로·최종 단계는 일반 코드가 적용한다. `boundary --event area`는 호출자가 실제 기능 영역 전환으로 판단한 경우에 사용하며 묶음 검수를 요구한다. 같은 영역의 후속 작업에는 호출하지 않는다. 미확인 범위는 누적 허가로 만들지 않는다. 명백한 generated/vendor는 줄 수에서만 제외하고, 불확실한 포맷 전용 변경은 포함한다. 고위험 경로 목록은 보수적 신호이지 모든 고위험 변경을 완전하게 찾아내는 보증이 아니다. 실제 공유 계약·주문·금액·파일/데이터·권한 영향은 추가로 표시한다.

## 4. 후보 고정과 정식 검수

구현 결과를 검수할 때는 보존용 커밋으로 후보를 고정하고 지시한 Neon에게 전달한다. Neon이 직접 수정한 후보는 별도 Paseo Neon 세션(`neon-review-<작업>`)이 고정 후보의 별도 worktree에서 검수한다(Opus 검수 대리 금지). Neon이 한도에 걸려도 Opus로 대리하지 않으며, 한도 동안 총괄이 직접 챙기고 Neon 복귀 즉시 Neon이 이어받는다. 통합 직전에는 총괄이 직접 감사한다.

Paseo를 쓸 수 없을 때 `dispatch-review`·`check --dispatch`·`codex_direct.py`의 `review` 역할은 같은 `review_assignment`를 사용한다.

| 요청 | 대체 경로 동작 |
|---|---|
| `--review-kind plan` | Astra(`gpt-6.2-astra`)에 계획 기술 검토를 발주한다. |
| `--review-kind result` (기본), 구현자 결과 | `NEON_REVIEW_BY_ORCHESTRATOR`를 반환한다. 지시한 Neon을 띄울 수 없으므로 총괄이 검수한다. |
| `result`, Neon 직접 수정분 | 옛 선택기 코드 `PASEO_OPUS_REVIEWER_REQUIRED`를 반환한다. 현행 정책상 Opus 대리 없이 별도 Neon(`neon-review-<작업>`) 검수가 필요하다. |
| `result`, 같은 지적을 구현자가 5회 이상 고쳐도 해결되지 않음 | `FIVE_FIX_RULE_NEON_DIRECT_FIX`를 반환한다. Neon 직접 수정과 별도 Neon(`neon-review-<작업>`) 검수로 이어진다. |
| `--review-kind design` | Neon 직접 수정과 별도 Neon 검수 후에도 미해결인 근거를 총괄에게 보고한 뒤 계획 검토 Neon(`neon-plan-<작업>`)에 원인·설계 검토를 맡긴다(옛 선택기 Astra 대응). |

세 중단 경로는 새 발주를 예약하거나 companion을 호출하기 전에 종료 코드 2를 반환한다. `--same-blocker-fixes`(기본 0)는 같은 지적이 구현자 수정 뒤에도 남은 회차다. Neon이 직접 고친 결과는 회차를 함께 전달해도 별도 Neon 검수 경로를 따른다. 총괄이 마지막 단계에 도달했음을 확인하고 `design`을 명시한다. 직접 요청 JSON에는 `review_kind`, `same_blocker_fixes`, `implemented_by`(모델 문자열 또는 배열)를 쓴다. 구현자 표기의 설명 접미사를 허용하며 동일 모델의 자기 검토와 서로 다른 검수자가 필요한 혼합 묶음을 거부한다.

묶음의 계획·설계 검토를 발주할 때는 고정 후보의 별도 worktree를 준비한다. 다음 명령은 5회 규칙의 마지막 단계가 확인된 경우에 사용한다.

```bash
git worktree add --detach "$REVIEW_WORKTREE" "$CANDIDATE_COMMIT"
python3 scripts/agent_ops.py dispatch-review --batch "$BATCH" \
  --review-worktree "$REVIEW_WORKTREE" --review-kind design --same-blocker-fixes 5
```

실행기는 고정 후보와 worktree를 확인하고 승인 요구사항·검사 증거·배정 정보를 검토 공간에 복사한 뒤 Astra를 호출한다. 준비된 worktree를 쓰는 `check --dispatch`에도 동일한 두 옵션을 지정할 수 있다. 계획만 작업은 구현 기록용 `check`를 거치지 않고 `review_kind=plan`으로 직접 발주한다. `request_mode=plan-only`는 계획 검토 종류를 자동으로 선택하지 않는다. 직접 설계 검토 요청에는 [요청 JSON 예시](agent-ops-examples/design-review.example.json)를 사용한다.

```bash
python3 scripts/codex_direct.py result "$JOB"
python3 scripts/agent_ops.py finish-review --batch "$BATCH" --job "$JOB"
```

검토자는 프롬프트에 지정된 경로에 결과 JSON을 쓴다. `finish-review`는 후보·검토 키·근거·차단·필수 누락을 확인하고 해당 검토의 결과를 기록한다. Astra의 계획·설계 검토 통과 뒤에도 구현 결과는 검수 대기 상태로 남는다. 통합 직전 감사와 배포 승인은 별도 절차를 따른다.

A+B 검수 중 C가 추가되면 A+B만 통과로 기록하고 C는 남긴다. 동일 소스·요구사항·묶음은 중복 발주하지 않는다. 발주 응답 유실·예약 중단·취소 실패는 자동 만료/재실행하지 않으며 native 상태·실제 프로세스·기존 diff를 먼저 대조한다. 제출 후 복구에는 원장을 백업하고 확인한 기존 잡을 연결하거나, 실제 미발주/종료가 확인된 예약만 정정한다. 미확정 예약을 지워 무조건 새 잡을 띄우는 명령은 제공하지 않는다.

## 5. 일반 Codex 구현·순수 조사 호출

`docs/agent-ops-examples/dispatch.example.json`의 필드를 실제 승인 작업으로 채운다. 역할과 실행 유형을 따로 지정한다. `implementation`은 Sol(`gpt-6.2-sol`)에 발주하며 구현 허가와 linked worktree가 필요하다. `hard_implementation`은 `HARD_WORK_IS_NEON_DIRECT_FIX`로 종료하며 Neon 직접 수정과 별도 Neon(`neon-review-<작업>`) 검수에 맡긴다. `verification`은 격리 검토 worktree가 필요하다. `research` 역할의 Terra는 `fallback_reason=gemini_quota_exceeded`(Hydrogen·3.8 Flash 모두 한도 초과)와 실제 실패 증거 참조가 있어야 한다.

```bash
python3 scripts/codex_direct.py --repo "$WORKTREE" dispatch --request "$REQUEST_JSON"
```

새 잡 발주와 초기 실행값 검증까지만 수행하며, 실제 장기 작업의 완료는 기존 하네스의 완료 알림·상태/결과 회수로 관리한다. 사용자에게 나중에 이 ChatGPT가 알아서 전달한다고 약속하는 기능은 아니다.

## 적용 범위·검증 한계

이 패키지는 실제 companion 호출 경로를 제공한다. 오프라인 모의 테스트는 사용자 호스트의 plugin/agy 권한·가용성·처리 속도를 증명하지 않는다. 승인된 소스·요구사항·비식별 증거만 전달하고, 신규 high-risk 검수·기존 CI·실계좌·배포 보호는 유지한다.

운영 효과는 잘못 통과한 요구사항·조기/늦은 검수·작업당 상위 모델 사용량·재작업으로 측정한다.

공식 companion 근거(2026-09-22 확인):
- https://github.com/openai/codex-plugin-cc/blob/main/plugins/codex/agents/codex-rescue.md
- https://github.com/openai/codex-plugin-cc/blob/main/plugins/codex/scripts/codex-companion.mjs
