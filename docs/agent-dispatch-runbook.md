# 에이전트 호출·복구 런북

2026-09-22 정리. 정책은 PROJECT_RULES.md 가 정본이다. 에이전트 이름 → Paseo 실행값(provider/model·모드)은 §0 표가 정본이고, `docs/agent-ops-config.json` 은 보조 실행기(`agent_ops.py`·`codex_direct.py`·`gemini_research.py`)가 읽는 모델 설정이다 — 두 곳의 같은 모델 값은 일치시킨다. 첫 호출·설치 버전/환경 변경·복구 때 읽고 확인한 같은 계약은 재사용한다. 아래 명령은 사용자 Linux 호스트에서 실행한다. 문서·파일 생성은 호스트에서의 성공 증명이 아니다.

## 0. 기본 실행 표면 — Paseo (2026-11-09 사용자 지시로 herdr 에서 전환)

사용자가 Paseo 앱에서 직접 지켜볼 수 있도록 **외부 에이전트는 모두 Paseo 에이전트(총괄의 하위 에이전트)로 띄운다.** 대상은 Codex(Sol·Astra·Terra), Claude 작업자(Sonnet, 임시 구현 Opus), Gemini(antigravity/agy)이고, Muse(OpenCode)는 사용자가 요구할 때만이다. 총괄은 사용자가 Paseo 안에서 연 **Hermes**다(2026-11-21 사용자 지시, 이전 총괄은 Claude Fable; 총괄 운영 규칙은 `~/projects/mytradingdesk/HERMES.md`). 총괄은 Paseo 가 넣어 준 에이전트 도구(`create_agent`·`send_agent_prompt` 등)나 `paseo` CLI 로 발주한다. 도구 이름의 앞머리는 실행기마다 다르다 — Claude 에서는 `mcp__paseo__*`, Hermes 에서는 이름에 `paseo` 가 든 MCP 도구다. 아래에서는 앞머리를 뺀 이름만 적는다. 헤드리스 companion `--background`·`codex exec`·`agy -p`·`nohup`, 총괄 실행기 자체의 하위 에이전트(Claude `Agent`, Hermes 자체 위임 등)로 다른 모델 몫을 대신 돌리는 방식은 기본 경로가 아니다. Paseo 를 쓸 수 없을 때(Paseo 도구 없음, daemon 장애)는 먼저 사용자에게 알린다. §2 companion 직접 호출(`scripts/codex_direct.py`)은 Claude 실행기에 깔린 Codex 플러그인을 쓰는 경로라 **Hermes 총괄에서는 검증되지 않았다** — 쓰려면 먼저 `doctor` 로 확인하고 그 이유를 기록한다. §3 `agy -p` 는 Gemini 전용 대체 경로다. **Muse 는 사용자가 호출을 요구하기 전에는 부르지 않는다**(2026-11-09 사용자 지시).

**권한 — 사용자 명시 승인(2026-10-26 「권한 차단당하지 말고」, 2026-10-28 「권한 빡빡할 필요 없다」).** 권한 질문·샌드박스 때문에 작업자가 멈추거나 빈 결과로 끝나지 않도록 아래 모드로 시작한다. 모델은 항상 명시한다.

**에이전트 표 — 이 표가 유일한 정본이다**(2026-11-09 사용자 지시). Paseo 에이전트 프로필(`list_profiles`)은 쓰지 않는다 — 비어 있어도 정상이고, 생겨도 이 표가 우선한다. 에이전트 이름(Sol·Astra·Terra·Sonnet·Opus·Fable·Gemini·Muse)은 모든 저장소에서 같은 provider/model 을 가리키고, 역할만 저장소마다 다르다. `create_agent` 에는 `provider`=`<provider>/<model>`, `settings.modeId`, `settings.thinkingOptionId` 로 그대로 옮겨 적는다.

| 에이전트 | `provider`(provider/model) | `modeId` | `thinkingOptionId` | 이 프로젝트의 역할 |
|---|---|---|---|---|
| Sol | `codex/gpt-6.2-sol` | `full-access` | `high` | 구현 주력, 정식 검수 기본(Sonnet·Opus 구현분) |
| Astra | `codex/gpt-6.2-astra` | `full-access` | `high` | 계획 검토(`!계획!`·`!계획만!`), 같은 오류 3회 수정 실패 검수. 구현하지 않음 |
| Terra | `codex/gpt-6.1-terra` | `full-access` | `high` | Gemini 두 모델 모두 한도 초과 시 조사 대체, 실제 화면 재순회·버그 재현 |
| Sonnet | `claude/claude-sonnet-5-5` | `bypassPermissions` | (기본) | 구현자, Sol 구현분 정식 검수(대척점 교차) |
| Opus | `claude/claude-opus-5-5` | `bypassPermissions` | (기본) | 같은 작업 3회 이상 실패 시 임시 구현 |
| Fable | `claude/claude-fable-5-2` | `auto` | (기본) | 자문(총괄이 필요할 때만 부른다, 조언만). 2026-11-21 이전에는 총괄이었다. Paseo 내장 목록에 없는 모델이라 `~/.paseo/config.json` 의 추가 모델 등록이 필요하다(전역 설정 — 사용자에게 요청) |
| Gemini | `antigravity/gemini-4-argon-high` | `full-access` | — | 조사·원문 수집·시각 검토. 한도 초과 확인 시 `antigravity/gemini-3.8-flash-high` 로 재호출 |
| Muse | `opencode/opencode-go/muse-spark-1.3-contributor` | `build` | (기본) | **사용자가 호출을 요구하기 전에는 부르지 않는다.** 요구받으면 그 일만 맡기고 정식 검수·구현 기본 배정을 대신하지 않음 |

- 모드 대응: Codex `full-access` 는 기존 `--dangerously-bypass-approvals-and-sandbox`, Claude `bypassPermissions` 는 `--dangerously-skip-permissions`, antigravity `full-access` 는 agy `--dangerously-skip-permissions` 와 같은 취지다.
- 에이전트 제목은 `<에이전트>-<작업>`(예: `sol-<작업>`, `astra-plan-<작업>`, `sol-review-<작업>`, `sonnet-review-<작업>`)으로 해 구현 세션과 검수 세션을 구분한다. 같은 모델이라도 구현·검수는 별도 에이전트다.
- 총괄 자신은 사용자가 Paseo 앱에서 Hermes 로 띄운다(2026-11-20 safetyreport 에서 관측된 실행값은 `hermes/openai-codex:gpt-6.2-astra` — 총괄의 모델은 사용자가 정하고 총괄이 스스로 바꾸지 않는다). 다른 에이전트가 총괄을 대신 맡지 않는다 — 「총괄 부재 시 Astra 대리 총괄」 규정은 2026-11-21 사용자 결정으로 폐기했다. 총괄이 없으면 작업자는 하던 일의 보고서까지만 쓰고 기다린다.
- Sol·Astra 는 2026-11-21 사용자 결정으로 `codex/gpt-6.2-sol`·`codex/gpt-6.2-astra` 로 올렸다(이전 `gpt-6.1-sol`·`gpt-6-astra`). **새로 띄우는 작업자부터** 적용한다 — 이미 있는 6.1 세션을 `paseo send` 로 다시 열면 그 세션의 모델(6.1)로 이어지므로, 장부에 실제 모델을 적고 필요하면 새 작업자로 넘긴다. Terra 는 6.2 가 목록에 없어 `gpt-6.1-terra` 그대로다. 모델 이름을 바꿀 때는 이 표, `docs/agent-ops-config.json`, `AGENTS.md`·`PROJECT_RULES.md`, `tests/agent_ops` 를 함께 고친다.
- CLI 로 띄울 때: `paseo run --no-wait --title <제목> --provider <provider/model> --mode <modeId> [--thinking high] --workspace <workspaceId> --label role=<역할> --label job=<작업> '<첫 지시>'`. `--cwd` 만 주면 사이드바에 새 프로젝트가 생기므로 반드시 `--workspace` 를 쓴다. 에이전트 안에서 CLI 를 부를 때 `PASEO_AGENT_ID`·`PASEO_AGENT_CWD` 환경 변수가 넘어가 새 작업자가 총괄의 하위 항목으로 숨는 경우가 있었다(Claude 총괄에서 확인) — 사이드바 최상위에 보이지 않으면 `env -u PASEO_AGENT_ID -u PASEO_AGENT_CWD paseo run …` 으로 띄운다.
- `paseo send <agentId> --no-wait --behavior steer --prompt …` — `--behavior steer` 를 빼면 기본값(interrupt)이 받는 쪽의 하던 일을 끊는다(2026-11-13 총괄 자신의 실행이 끊겨 「사용자 중단」으로 보인 사례).

**권한 범위 — 최대 허용(2026-10-31 사용자 지시 「권한은 최대한 허락하는 쪽으로 모두 맞추고」).** 위 모드로 띄운 작업자는 작업서의 일을 끝내는 데 필요한 명령을 질문 없이 실행한다.
- 허용: 자기 worktree·작업 브랜치의 파일 쓰기와 커밋(총괄 대리 커밋이 기본이 아니다), 네트워크, 작업 공간 안 패키지·도구 설치, docker·`sudo`, 운영 데이터·로그·컨테이너 상태 읽기, 시험용 일회용 서비스·컨테이너 기동과 정리, 작업서가 지정한 운영 단계(출고·재적재·스냅샷·기기 시험 등)의 실행.
- 남기는 금지(되돌릴 수 없거나 바깥에 영향이 가는 것만): 비밀값·토큰 출력·전송, 실주문·실결제·주문 API, 사용자 승인 없는 원격 push·출고·스토어 업로드, 운영 데이터 삭제·수동 수정(작업서가 지정한 운영 단계 제외), 다른 작업의 worktree 쓰기, 전역 설정(`~/.claude`·`~/.codex`·`~/.paseo`·셸 rc 등) 변경, 여러 에이전트가 함께 쓰는 공용 서비스(adb 서버·운영 Redis·Paseo daemon 등) 재시작.
- 지킨 여부는 작업서의 사후 검사(`git status --short`, `find <경로> -newer <marker>`, 운영 기록)로 확인한다.

### 절차

총괄은 Paseo 에이전트로 실행 중이어야 한다(`PASEO_AGENT_ID` 가 있고 Paseo 에이전트 도구가 보임). 아니면 바깥에서 사용자의 Paseo 세션을 조작하지 말고 Paseo 안에서 다시 열어 달라고 요청한다. 도구 문법의 정본은 Paseo 도구 설명과 `paseo --help` 다. 총괄 실행기가 바뀐 뒤 처음에는 작업자 한 명으로 발주·알림 회수·권한 응답이 실제로 되는지 확인하고, 확인하지 않은 경로를 확인됐다고 적지 않는다.

1. 작업 공간: 총괄이 작업 worktree 를 준비한 뒤(`git worktree add`, §1) `create_workspace(isolation="local", path=<WT 절대경로>, projectId=<총괄 작업 공간의 projectId>, title=<작업>)` 로 그 디렉터리를 Paseo 작업 공간으로 등록하고 `workspaceId` 를 받는다. **`projectId` 는 반드시 넘긴다** — 총괄 자신의 작업 공간 `projectId`(`list_workspaces` 에서 총괄 cwd 행)를 쓴다. 생략하면 Paseo 가 worktree 마다 새 프로젝트를 만들어 사이드바에 mytradingdesk 아래가 아닌 별도 항목으로 나타난다(2026-11-09 사용자 지적). 이미 등록된 경로는 `list_workspaces` 로 찾아 재사용한다. Paseo 관리 worktree(`isolation="worktree"`)로 브랜치를 새로 만들지 않는다 — 브랜치·worktree 는 이 프로젝트 규칙대로 총괄이 만든다.
2. 기동: `create_agent(title="sol-<작업>", provider="codex/gpt-6.2-sol", settings={modeId:"full-access", thinkingOptionId:"high"}, workspaceId=<id>, initialPrompt="작업서 <경로> 를 읽고 수행하라. 결과는 <결과경로> 에 쓰고, 끝나면 그 경로와 한 줄 요약만 답하라.", notifyOnFinish=true)`. 반환된 agentId 를 작업 기록·`.team/ledger.md` 에 남긴다.
3. 대기·완료: `notifyOnFinish` 알림(완료·오류·권한 요청)을 받는다. 지시서에는 총괄의 전체 에이전트 ID 로 보내는 완료 알림도 함께 적는다(알림 하나에만 기대지 않는다). 짧은 폴링 대신 알림을 기다리고, 필요할 때 `get_agent_status`·`get_agent_activity` 로 상태와 마지막 응답을 본다. 셸에서는 `paseo wait <agentId>`·`paseo logs <agentId>` 를 쓸 수 있다.
4. 후속: 같은 작업의 후속은 같은 agentId 로 `send_agent_prompt` 해 세션을 잇는다. 다른 작업·다른 worktree 는 새 에이전트.

- 기동 확인: Codex 는 `~/.codex/sessions/<날짜>/` rollout 의 turn_context 로 model·cwd·sandbox 를 확인해 기록한다. Claude·antigravity·OpenCode 는 `get_agent_status` 의 provider·model·cwd 로 확인한다.
- 대기 판정: idle·완료 알림은 입력 대기일 뿐이다. 결과 파일·diff·검사 출력으로 완료를 판정한다. 응답이 늦다고 같은 프롬프트를 바로 다시 보내지 말고 `get_agent_status`/`get_agent_activity` 부터 본다.
- 질문·멈춤 감시: 권한 요청 알림이 오거나 상태가 입력 대기·질문에서 멈추면 `list_pending_permissions` 로 내용을 읽고(이 프로젝트 작업자의 것만), 작업서 범위 안이면 `respond_to_permission` 또는 `send_agent_prompt` 로 답하고, 밖이면 사용자에게 묻는다. Codex 질문(kind=question)의 응답은 `{"behavior":"allow","updatedInput":{"answers":{"Question 1":"<답 문자열>"}}}` 처럼 질문의 header 를 키로 쓴다(2026-11-09 확인: 질문 id 키·객체 값은 거부됨). 감시 스크립트는 `~/projects/mytradingdesk/.team/tools/mtd-permit-watch.sh`. 결과를 기다리는 동안 작업자의 질문·권한 대기를 방치하지 않는다.
- 정식 검수: 검수자 에이전트에 고정 후보·검수 worktree(별도 작업 공간)·정식 결과 경로를 지정해 한 번 발주하고 결과 파일을 회수한다. companion 잡 ID 기반 `dispatch-review`/`finish-review`는 Paseo 를 못 쓸 때만.
- 끊긴 작업자: 완료 알림 없이 `closed` 로 바뀔 수 있다. 작업 폴더의 미커밋 변경은 남는다. 먼저 같은 agentId 에 `paseo send` 로 이어 보내고(닫힌 작업자도 같은 맥락으로 다시 열린다), 안 되면 같은 작업 공간에 새 작업자(`<이름>-r2`)를 띄워 미커밋 파일 목록·이미 내린 결정·남은 일을 넘긴다. 실행기 끊김은 실패 회차로 세지 않는다.
- 예약 발주: 지금 발주할 수 없는 일은 `~/projects/mytradingdesk/.team/dispatch-queue/` 에 조건·대상·지시문을 넣어 둔다(감시기가 조건이 풀리면 보낸다, 그 폴더 `README.md`).
- 정리: 결과를 회수해 보고한 뒤 **자기가 만든 에이전트만** 곧바로 `archive_agent` 로 정리한다(2026-11-09 사용자 지시). 결과 회수 전 같은 작업의 후속 프롬프트는 같은 에이전트로 보낸다. 다른 에이전트·작업 공간·Paseo daemon 은 건드리지 않는다.
- 검사 실행 주의: `validate-all`처럼 rustc 를 크게 돌리는 검사는 좁은 터미널에서 진단 출력 ICE 가 관측됐다 — 터미널에 붙이지 않은 배경 실행(`setsid … </dev/null`)과 `COLUMNS=200 CARGO_TERM_WIDTH=200`로 돌린다.

## 1. 실행 유형과 worktree

| 유형 | 모델·용도 | 실제 권한 |
|---|---|---|
| 조사/순수 원문 대조 | Gemini(argon, 한도 초과 시 3.8 Flash), 둘 다 한도 초과 시 조사 대체 Terra, 순수 계획 판독 Astra | 원문 읽기·검색·허용 조사 스크립트. 제품 수정 없음 |
| 격리 검수 재현 | Sol·Sonnet 검수(구현자 대척점), 3회 수정 실패 시 Astra | 검수 worktree의 임시 빌드·테스트·보고 쓰기. 제품 원본·커밋·push·배포 금지 |
| 구현 | Sol·Sonnet, 3회 실패 시 Opus | 승인된 자기 구현 worktree의 제품 수정·국소 검사·보존 커밋 |

쓰기 sandbox와 제품 구현 허가는 별개다. 검수에 필요한 쓰기를 막아 증거가 0개인 상태를 정상 검수로 만들지 않는다. 반대로 `--write`를 주고 ‘수정하지 마’라는 프롬프트만으로 운영·다른 worktree까지 보호됐다고 주장하지 않는다.

발주·상태·결과·취소의 cwd는 **해당 작업의 worktree**로 고정한다. 주 저장소로 무조건 복귀하지 않는다. `git rev-parse --show-toplevel`, `git worktree list --porcelain`, 대상 HEAD·dirty·소유 범위를 확인한다. 구현·검수는 별도 공간이고 검수 후보는 고정한다.

worktree를 사용할 때 실제 호스트의 trusted 프로젝트 설정, linked gitdir, 필요한 임시/의존성 캐시 쓰기 경로를 확인한다. 상위 프로젝트 신뢰가 하위 worktree에 자동 적용됐다고 가정하지 않는다. `.codex/config.toml` 같은 gitignored 설정은 확인된 필요한 사본만 전달한다. 권한 오류는 실제 mount·설정·로그로 진단하며 전역 sandbox 해제·무제한 writable_roots로 고치지 않는다. 제품 원본·다른 worktree를 쓰기 가능 범위에 넣지 않는다.

필요한 의존성 준비는 지정 준비 담당이 실제 lock·설치 상태를 확인한 후 수행한다. 매 호출 무조건 재설치하지 않으며, 병렬 작업이 변경 가능한 node_modules·fixture를 공유하지 않는다. 준비 미완료를 테스트 통과로 바꾸지 않는다.

## 2. Codex — 공식 플러그인 companion 직접 호출(Paseo 대체 경로, Claude 실행기 전용)

이 절은 Claude 실행기에 깔린 플러그인에 기대는 경로다. Hermes 총괄에서는 검증되지 않았으므로 Paseo 가 살아 있으면 쓰지 않는다. 기존 **공식 Claude용 Codex 플러그인**을 유지한다. `Agent(codex:codex-rescue)`를 거치는 LLM 포워더 대신 그 플러그인의 `scripts/codex-companion.mjs`를 직접 부른다. 별도 Codex API·`nohup codex exec`·다른 하네스로 바꾸지 않는다.

호출 전에 실제 설치 디렉터리의 `agents/codex-rescue.md`와 companion 옵션을 확인한다. 이 문서는 옵션 의미의 참고이며 ‘모델 미지정 기본값’·포워더 호출·검토 시 무조건 쓰기 제거 같은 일반 동작을 이번 명시적 정책보다 우선하지 않는다. 정확한 역할 모델·worktree·실행 유형·fresh/resume 선택·프롬프트를 확정한다.

권장 발주는 이 묶음에 포함된 `scripts/codex_direct.py`다. 설치 레지스트리 또는 현재 plugin root를 찾고 설치본의 지시/스크립트 해시를 기록한다. 여러 설치본이 있으면 실제 사용 중인 하나를 `--plugin-root`로 명시하며 버전 번호를 추정해 선택하지 않는다.

```bash
python3 scripts/codex_direct.py --repo "$WORKTREE" doctor
python3 scripts/codex_direct.py --repo "$WORKTREE" dispatch --request "$REQUEST_JSON"
python3 scripts/codex_direct.py --repo "$WORKTREE" status "$JOB"
python3 scripts/codex_direct.py --repo "$WORKTREE" result "$JOB"
python3 scripts/codex_direct.py --repo "$WORKTREE" cancel "$JOB"
```

직접 호출의 실제 형태(값은 확인된 경로를 사용):

```bash
(cd "$WORKTREE" && node "$PLUGIN_ROOT/scripts/codex-companion.mjs" task \
  --cwd "$WORKTREE" --background --fresh --model "$MODEL" \
  --prompt-file "$PROMPT_FILE" --write --json < /dev/null)
```

순수 읽기 조사에는 `--write`를 빼고, 격리 재현 검수·구현에는 넣는다. `--prompt-file`은 설치본 지원을 확인한 뒤 사용한다. 미지원 버전은 파일 본문을 **단일 argv**로 전달하는 방식으로 해당 호출부만 조정한다. 셸 문자열 재평가·`eval`로 프롬프트를 전달하지 않는다. 백틱·`$()`·따옴표 자체를 내용에서 삭제할 필요는 없고 데이터가 셸 코드로 해석되지 않게 한다.

새 잡은 `--fresh`를 명시한다. 정상 후속을 재개할 경우에는 같은 작업·모델·worktree의 실제 이전 thread ID와 최신 지시서·diff·완료 범위를 확인한 후 설치본의 `--resume-last` 조건에 맞춰 직접 호출한다. 다른 작업이 가장 최근 스레드라면 재개하지 않는다. 제공된 자동 발주기는 오연결 방지를 위해 신규 잡만 발주한다. 실행 중인 잡을 두고 별도 새 잡을 만들지 않는다.

### 발주 직후 모델·디렉터리·권한 확인

검사 기준은 MyTradingDesk의 구체적인 방식으로 통일한다. 잡의 `request.model`·`workspaceRoot`·`write`와 실제 Codex rollout의 **`turn_context.model`·cwd·sandbox_policy**를 대조한다. 잡의 Claude `sessionId`와 Codex `threadId`를 혼동하지 않는다. `MODEL_MISMATCH`, `CWD_MISMATCH`, `WRITE_MISMATCH`, 실제 세션 확인 불가는 해당 잡 취소·보류 사유다. 다른 모델의 결과를 기다렸다가 뒤늦게 발견하지 않는다.

제공 실행기는 설치 플러그인의 `lib/state.mjs`에서 실제 jobs 경로를 얻고 지정 thread만 확인한다. 기존 `~/.claude/scripts/mtd-codex-model-check.sh`가 있으면 추가 확인용으로 사용할 수 있으나 그 파일 존재를 필수 전제로 삼지 않는다. 주 저장소 경로를 정답으로 고정했던 검사는 worktree 경로를 기대값으로 바꾼 뒤에만 사용한다. 글로벌 경로·기본 모델·쓰기 기본값을 추정하지 않는다.

발주 예약은 실제 호출 전 저장하고 잡 ID·실제 실행값은 직후 보존한다. 응답을 잃어 발주 여부가 불명확한 경우 자동 재시도하지 않는다. 같은 worktree의 살아 있는 잡과 미확정 예약을 먼저 확인한다. 원인이 확인된 실패도 취소·종료·diff 보존 뒤에만 재발주한다.

## 3. Gemini — argon 우선·한도 초과 시 3.8 Flash, 셸 허용, 결과 회수(Paseo 대체 경로는 `agy -p`)

첫 호출은 **`--model gemini-4-argon-high`**를 명시한다. 실제 한도 초과가 로그·상태로 확인되면 **`gemini-3.8-flash-high`**로 같은 작업을 다시 호출한다(2026-11-09 사용자 지시). 3.8 Flash 도 한도 초과면 Terra 로 대체한다. `--mode plan`, 그 밖의 모델 선택, 모델 생략을 쓰지 않는다(이력: 2026-10-31 3.8 Flash → argon, 2026-10-03 3.1 Pro → 3.8 Flash). 기존 agy·구독 연결을 유지한다. 구 gemini CLI나 별도 API 과금으로 조용히 바꾸지 않는다.

```bash
agy --add-dir "$WORKTREE" --model gemini-4-argon-high \
  --print-timeout 15m --log-file "$JOB_DIR/gemini.log" \
  -p "$(cat "$PROMPT_FILE")" < /dev/null \
  > "$JOB_DIR/gemini-out.md" 2> "$JOB_DIR/gemini-err.log"
```

호스트의 duration·옵션 지원은 설치본으로 확인한다. 모든 작업의 시간을 15분으로 고정하라는 뜻이 아니다. 간단한 외부 실행 형태를 쓸 때도 모델은 빠뜨리지 않는다.

```bash
(cd "$WORKTREE" && nohup timeout "$SECONDS_LIMIT" \
  agy --model gemini-4-argon-high -p "$(cat "$PROMPT_FILE")" \
  < /dev/null > "$JOB_DIR/gemini.log" 2>&1 &)
```

외부 관리자는 해당 PID·최종 결과를 회수해야 하며, 이 셸 예시가 총괄 실행기의 완료 알림까지 자동 설치하는 것은 아니다. 가능한 `scripts/gemini_research.py`를 전경 또는 하네스의 알림 연결 실행으로 사용한다. 로그는 작업별 영속 공간에 두고 `/tmp`만을 유일 보관소로 쓰지 않는다.

### 내부 배경 작업 문제의 해결

기존 장애의 본질은 ‘모든 비동기 실행 금지’가 아니라 **결과를 받기 전에 턴이 끝나 후속 단계가 끊기는 것**이다.

- Gemini 내부에서 반환값이 필요한 셸/도구 호출은 전경으로 수행하거나 같은 턴에서 명시적으로 wait·결과 조회를 끝낸다. 완료 전에 출력만 약속하고 종료하지 않는다.
- 외부 실행기가 agy 프로세스를 비동기로 관리하는 것은 허용한다. 다만 종료/로그/결과 파일을 확인한 뒤에만 다음 단계를 호출한다. 단순 PID 생존이나 로그 정체는 성공 증명이 아니다.
- 수집 → 부족한 자료 재수집은 **외부의 명시적인 순차 단계**로 연결한다. 첫 agy 호출의 실제 결과를 저장하고 결과를 확인한 후, 필요 항목과 기존 증거 경로를 다음 agy 호출에 전달한다. 인쇄 모드의 가상의 ‘다음 턴’에 의존하지 않는다.
- 결과가 완결됐는데 agy가 유휴 상태로 남는 경우는 실제 최종 산출물을 확인한 뒤 소유한 실행만 종료한다. 출력 0바이트·타임아웃·부분 출력은 미확인이다. 회수되지 않은 내부 배경 작업을 완료로 간주하지 않는다.

셸·git 읽기·검색·조사 스크립트는 허용한다. 과거 ‘셸 전면 금지’·특정 allowlist 개수·일괄 짧은 인자 제한은 폐기한다. 비밀값·실주문·운영 데이터/서비스 변경·다른 작업트리 변경 금지는 유지한다. 실제 환경 거부는 stderr·현재 설정·해당 대화 로그로 진단하고, 고칠 수 있는 원인을 고친 뒤 **같은 Gemini 모델**로 재실행한다. 한도 초과가 아닌 오류를 3.8 Flash·Terra 전환으로 처리하지 않는다.

## 4. 증거 기록과 정식 검수 발주

정식 검수자가 전체 요구사항·소스·검사 증거를 직접 대조한다. 도구 입력·예외 처리는 `docs/agent-ops-guide.md`를 따른다.

`check`는 로컬 원문·검사 증거 기록과 누적/보충/검수 필요를 반환한다. `boundary`는 영역 전환 또는 최종 단계에서 묶음을 닫는다. 검수할 때만 고정 후보의 별도 review worktree를 준비하고 `dispatch-review`를 실행한다. `--dispatch --review-worktree ...`를 주면 check가 검수 필요로 판정한 경우 같은 발주기를 호출한다. `review_assignment`에 따라 기본 Sol, `implemented_by=gpt-6.2-sol`이면 Sonnet, Sonnet·Opus 구현분이면 Sol 검수를 선택한다. `--review-kind plan` 또는 `--same-blocker-fixes 3` 이상(같은 차단이 수정 후에도 남은 회차, 기본 0)이면 Astra 를 선택한다. 두 옵션은 `check --dispatch`에도 적용된다. 구현자와 같은 모델 검수는 거부한다. Claude 비대화형 실행 수단이 없는 현재 대체 경로는 Sonnet 배정을 companion으로 넘기지 않고 예약 전에 `Paseo Sonnet 검수 필요` 오류(exit 2)로 중단한다. §0 표의 Sonnet 값으로 검수 에이전트를 띄워 발주하고 companion 모델로 바꾸지 않는다. 직접 요청 JSON의 `review_kind`·`same_blocker_fixes`·`implemented_by`도 같은 선택기를 쓰며, `request_mode` 자체로 검토 종류를 추정하지 않는다. 정식 검수 결과는 `finish-review`로 회수한다. 일반 단계에 총괄의 재승인을 끼워 넣지 않는다.

이 코드 설치는 전역 Stop hook·MCP·새 daemon을 설치하지 않는다. 구현 종료/영역 전환 단계가 해당 명령을 실제 호출해야 작동한다. 기존 플러그인의 자동 review gate가 켜져 있으면 건별 중복 검수가 발생할 수 있으므로 현재 설정을 확인해 이번 묶음 정책과 충돌하는지 기록한다. 관련 설정을 조용히 바꾸거나 CI 필수 검사와 혼동하지 않는다.



## 감시·실패·복구·완료

가능하면 하네스가 완료를 통지하는 실행을 사용한다. 일회성 종료 대기에 만료되는 감시기만 의존하지 않는다. 완료 알림이 없는 별도 `nohup`만 띄워 놓고 대화를 끝내지 않는다. 대기 루프가 필요하면 별도 스크립트와 정확한 잡 ID/PID를 사용하고 `pgrep -f`·넓은 `pkill -f`로 자기 감시기·다른 잡을 잡지 않는다.

상태 문자열·로그 갱신·프로세스·실제 결과를 함께 확인한다. 단순 running·종료 알림·로그 정체만으로 성공을 판정하지 않는다. 실행기 종료·모델 답변·검수 통과·최종 승인·배포는 다르다. 제공 코드의 `completed`는 프로세스 terminal 상태이지 검수 통과가 아니다.

오류는 한도/인증/모델 부재/권한/도구/입력/불완전 결과로 나눈다. 수정 가능한 원인이 확인된 도구 실패만 한 번 재시도하며 동일 실패를 쌓지 않는다. 이 제한은 근거 있는 추가 반박 횟수와 다르다. 실패·모델 교체 시 기존 diff·staged/unstaged·필요한 새 파일·로그·완료 범위를 보존한다. reset·clean으로 지우지 않는다.

정상 질문에는 확인된 같은 세션을 안전하게 잇고, 죽은 잡은 종료·남은 작업을 확인한 뒤 새 잡에 인계한다. 발주/예약/결과를 잃은 경우 상태부터 복구하며 자동으로 동일 작업을 새로 띄우지 않는다. 실행 도구의 내부 스키마가 바뀌면 확인된 스키마로 작은 어댑터를 고치고, 가짜 모델/경로/옵션을 쓰지 않는다.

계획만 종료는 정본화·구현 대기다. 구현 단계 종료는 해당 단계의 필수 검사·차단 해소, 최종 단계는 남은 묶음 검수·최종 통합·승인된 배포 확인까지 구분한다. 문서·운영 도구 유지보수만으로 제품 배포를 시작하지 않는다.
