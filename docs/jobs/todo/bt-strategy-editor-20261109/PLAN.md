# BT-01 백테스트 전략 편집기 — 계획 정본

## 정본화 보정 (총괄 Claude, 2026-11-09 11:5x)

- 요청 모드 **plan-and-implement**(사용자 11/06 「전략 편집기는 백테스트가 가진다 — 구현 11/07」, `.team/decisions.md:212`). 계획 상태 **정본** — Astra 기술 검토 `.team/reviews/RV-PLAN-BT-STRAT-EDITOR/REPORT.md` 조건부 승인(C1·C2·C3, 비차단 N1~N3, 추가 사용자 결정 없음)을 아래와 같이 반영한다. 아래 본문(초안 `ad7a4e0e`)과 충돌하면 이 절이 우선한다.
- **구현 허가**: W1(백테스트 쪽)·W2·W3 즉시(Sol, worktree bt-strat-editor). W4·W5 는 W3 고정 뒤 같은 브랜치에서 이어서. W1 WTS 쪽·W6 은 W1 공통 묶음과 W3 순수 모듈이 커밋으로 고정된 뒤 별도 WTS worktree 로 발주. W7 묶음 인수는 총괄. 정식 검수는 Sol 구현분 → Sonnet(교차). 통합·push·개인 환경 반영은 별도 판정(반영은 11/05 상시 승인 범위: 검수·범위 검사 통과 시).
- **§1.3·W1 계약 충돌 종결(검토 §2 채택)**: 「공동 문서 대상별 정책 + 동일 사본」 **한 가지 방식으로 고정**한다. W1 완료 기준의 「전체 동일 또는 총괄 예외」 문구는 폐기 — 양 저장소 `contracts/strategy` 전체 경로·해시 동일이 완료 기준이다. 공통 semantics 에 ① 교환 문서 구조·정규화·왕복 규칙은 공통 ② U26/D38(400일 창 실제 적격 봉 수)은 **WTS 실행 정책**, 백테스트에 적용하지 않음 ③ 백테스트 Rust/LEAN 의 현행 240 실행 제한은 별도 대상 정책으로 보존하되 편집기 저장·내보내기의 전역 상한이 아님(문법상 유효한 일봉 265 전략은 편집기에서 보존·내보내고 현행 백테스트 실행은 거부 가능) ④ F06 은 대상별 명시 fixture 로 나눠 같은 묶음에 싣고 소비자가 자기 대상 fixture 를 선택, F12 표시 문구는 대상별 기대값 명시(거래 의미 단언 유지), manifest 는 양쪽에서 같은 전체 묶음을 해시. 근거: WTS `semantics.md:13·:103·:121`, `review-notes.md:70`(SW-P17-F3 B1 기각 종결), `CHANGELOG.md:37`, 백테스트 `R/graph_runtime/model.rs:242·:278`.
- **C1(W1)**: 소유 파일·검사에 fixture 직접 소비자를 추가한다 — 백테스트 `R/backtest_api.rs:1536·:1545·:1562`, `L/tests/test_param_resolution_u4.py:23·:41·:54`(F06 240 수용·241 거부), `R/backtester/u8_tests.rs:90·:105`(F12 reason 문자열); WTS 쪽은 `R/graph_runtime/u11_wts_tests.rs:20·:25·:29`(265/266). manifest 검사 + **바뀐 F06/F12 소비 사례만** 검증. 기대값 삭제·240/241 가드 완화로 같게 만들지 않는다. 종료 = 양 사본 전체 경로·해시 동일 + 각 실행 정책 보존 증명.
- **C2(W3)**: 단일 저장 잠금의 writer 목록에 기존 `/api/strategies/build`(`G/strategies.go:80`, `:531~:543` 의 `os.WriteFile` 직접 교체)를 포함한다. 생성 응답 형식 유지, 같은 경로/엄격 문서 검사·원자 저장·저장 잠금·충돌 규칙 적용, 명시 교체 의사/현재 해시 없는 생성 요청은 기존 ID 를 덮지 않음. **기존 ID 의 build 충돌 1사례**를 저장 시험에 포함. 생성 기능 재설계·새 권한 모델 없음.
- **C3(W6)**: 수신 조건에 명문화 — 「조회 실패/fallback 으로 얻은 부분 목록은 원격 교체에 쓰지 않음」「수용량(50개) 초과는 기존 항목을 지우지 않고 신규 가져오기 실패」「새로고침은 보존 상태 확인」. import 저장은 서버 현재 목록에 대한 단건 추가/명시 교체를 원자 처리하는 작은 helper(또는 동등한 충돌 검사), 기존 전체 동기화 writer(`WF/src/lib/builder/storage.ts:40·:101·:114·:165`, `G/workspace_state.go:62~:80·:194`)가 이를 우회하지 않게. 반례 2건(**50개+추가**, **GET 실패 후 import**)에서 기존 ID/내용 보존·저장 성공 오표시 없음 확인. 목록 정책 확장·DB·데이터 이관 없음.
- **N1(W2)**: Rust 검사의 공유 경계는 `prepare_risk_strategy`(`R/backtest_api.rs:671`·`:1678`, raw/saved/grid 가 `:484·:549·:596` 에서 사용)로 고정. checker 전용 축약 경로 금지.
- **N2(W3)**: 생성물은 빌드 전 포함 — 로컬 `sync-frontend-shared.mjs` 실행 후 generated 사본도 고정 후보에 포함하고 strategy 원본/생성물 동일성 확인(`docker-compose.yml:72`·`BF/Dockerfile:17` 은 앱 폴더만 build context). 컨테이너 안 sync 전제 금지. WTS 도 동일(sync target 만 WF).
- **N3(W5)**: typed params 는 check 와 run 에 같은 값으로 전달. 자동 엔진 선택은 같은 gateway 라우팅 함수(`G/backtest.go:89~:105`)를 이용하거나 양 target 결과 중 실제 선택 결과를 사용. UI 독립 추측표 금지. 저장 ID/YAML 동일성 1쌍은 기존 계획 검사에 결합.
- 이 보정은 제품 범위를 넓히지 않는다. 사용자 결정 4건(편집기 위치·공용·Docker 배포·자료 직접 다운로드)은 그대로이며 재질문하지 않는다.

---


작성: 2026-11-09 / Codx(Sol), 작업 ID BT-STRAT-EDITOR-PLAN.

## 0. 요청·권한·기준

- 상위 요청 모드: `plan-and-implement`(11/06 사용자 「구현 11/07」, `.team/decisions.md:212`). **이번 배정은 계획서 작성·자기 브랜치 커밋까지만**이다. 제품 구현 허가: 이번 세션에는 없음. 계획 상태: 초안, Astra 기술 검토·총괄 정본화 대기. 이 문서는 구현·검수 통과·반영 승인을 만들지 않는다.
- 작업서: `/home/better0101/projects/mytradingdesk/.team/briefs/BT-STRAT-EDITOR-PLAN-sol.md`. 백테스트 작업 공간: `/home/better0101/projects/mytradingdesk/mytradingdesk-backtest-wt/bt-strat-editor`, 브랜치 `bt-strat-editor`, 기준 `0b2a70ed`. WTS 대조 소스: `/home/better0101/projects/mytradingdesk/mytradingdesk`, HEAD `ac81ac5dcee116f7eba9bdbd5d10a3d379b571dc`.
- 시작 시 백테스트 staged/unstaged/untracked 변경 없음, 기존 PLAN-draft.md 없음. WTS에는 다른 작업의 `docs/agent-dispatch-runbook.md`, `docs/backlog.md` 변경과 `PROGRESS-2026-10-15.md`가 있었다. WTS는 읽기만 했으며 이 변경을 포함·수정하지 않는다. WTS git 상태 조회는 일부 data 디렉터리 권한 경고가 있었으므로 운영 자료 전체를 확인했다는 뜻이 아니다.
- 새 세션 인계·장부·결정의 관련 현황을 읽었다. BT-01과 WTS-CARRY4·NXT 조사·배포 준비 작업이 열려 있다. WTS 구현 발주 전 총괄이 공용 nav·API·스타일·계약 파일 소유권과 현재 기준을 다시 고정한다. 이번 작성자는 `.team`을 편집하지 않는다.
- 고정 결정: 전략 작성·편집 화면은 **백테스트 한 곳**. WTS는 YAML 가져오기·실행만. 국장·미장은 같은 편집기와 같은 검증·실행 흐름에 입력만 달리한다. 배포 형태는 오픈소스 Docker 이미지이며 개인 호스트 주소를 새 제품 링크에 박지 않는다. 수집 재개·데이터 이관·실주문·push·개인 환경 반영은 이번 작업 밖이다.
- 적용 규칙: PROJECT_RULES.md 2026-11-09, docs/project-contracts.md의 제품 역할·국장/미장 공용·규칙 13~19, contracts/strategy/semantics.md 1.2, `.agents/skills/mtd-frontend-design/SKILL.md`. 기존 ds 토큰·셸·900/600px 분기를 사용한다. 과도한 테스트·미래 대비 추상화 금지.

## 1. 조사 결과와 근거

이 문서의 현재 동작 설명은 소스 읽기와 프로그램 비교 결과다. 제품 실행 시험·개인 환경 화면 열람·전/후 캡처를 수행하지 않았다. 경로 약어: `O=apps/open-trading-api`, `WF=WTS:O/strategy_builder/frontend/src`, `BF=백테스트:O/backtester/frontend/src`, `G=O/api-gateway-go/handlers`, `R=O/core-engine-rust/src`, `P=O/backtester`. WTS/백테스트 접두어가 없는 G/R/P는 백테스트 저장소다. 아래 목록은 실제 파일이며 새 파일은 뒤에서 `(신규)`로 구별한다.

### 1.1 화면·라이브러리·시험 현황

| 영역 | WTS 현황·근거 | 백테스트 대응·판정 |
|---|---|---|
| 작성 진입점 | WF/app/builder/page.tsx:1 → BuilderWorkspacePage. WF/lib/app-flavor.ts:20, WF의 generated nav가 참조하는 **원본** O/frontend-shared/src/nav/services.ts:86,210에 builder 진입점 | O/strategy_builder/frontend 디렉터리 자체가 현재 없음(작업서의 「board 없음」보다 넓은 부재). 실제 앱은 BF/app/backtest/page.tsx, BF/components/layout/BacktesterShell.tsx:20의 메뉴이며 편집기 없음 |
| 작성 화면 | WF/components/board/builder 아래 11파일(부록 A). BuilderWorkspacePage.tsx:56~65의 평가 시점·지표·진입·보유 중·청산·위험·정보 7단계, BuilderDialog, 7개 editor 및 model | 이관 대상. BoardShell·WTS 전역 레일은 이관하지 않고 BacktesterShell 사용 |
| 조건·보조 계열 | ConditionBuilder.tsx:922~997에 대상/주기/확정봉 참조와 param 표시. primitiveRecommendations.ts·indicatorGuides.ts의 추천을 사용 | 시장 전용 복제 없이 옮김. 보조 계열은 저장되는 scope와 실제 실행 시 자료 가용성을 구분 |
| 그래프 | WF/lib/builder/algorithmGraph.ts:449,566에서 단계 상태를 graph로 만들고 보존. types/builder.ts:333의 kind·edge branch, yamlImporter/Serializer가 graph를 읽고 씀 | 기존 7단계 화면에 자유 node/edge 편집 화면이 있다고 판단하지 않는다. **노드·연결·프리미티브 편집 UI는 추가 구현 필요** |
| 상태·매개변수 | WF/hooks/useStrategyBuilder.ts의 reducer, types/builder.ts·types/file.ts, lib/builder/resolveParamRef.ts 및 param 시험 | raw YAML/정의의 typed 값을 정본으로 사용. BF/lib/api/strategies.ts:24~64의 숫자 전용 normalizeParamMap/getStrategy 요약을 편집 원본으로 사용하면 select/options 등이 유실될 수 있음 |
| 문서 왕복 | WF/lib/builder/yamlImporter.ts·yamlSerializer.ts·yamlNormalization.ts·riskValidation.ts, lib/builder 전체 34파일(부록 A) | 백테스트에 동일 파일 없음. 현 WTS 사본을 기준으로 이관하되 WTS 전용 일봉 기간 정책을 백테스트에 강제하지 않음 |
| 프리셋·YAML 보기 | BuilderWorkspacePage.tsx:116~130 → files/templates 목록/상세. PreviewPanel은 문자열 렌더·직접 편집·복사·다운로드 UI | 백테스트 BF/lib/api/files.ts의 listTemplates/getTemplate 대응. **PreviewPanel은 신호 실행 API가 아님** |
| 저장 | WF/hooks/useLocalStrategies.ts → lib/builder/storage.ts:1~151 → WF/lib/api/workspace-state.ts:31~45. 실제 volume API+localStorage 캐시(이름만 local) | 백테스트 G/workspace_state.go:33~40은 backtester/stocks만 등록, 옛 builder 경로 제거. WTS storage.ts를 그대로 옮기면 잘못된 API와 저장 실패 숨김까지 복사됨 |
| 실행 연결 | 백테스트 BF/lib/api/backtest.ts:19~66, BF/app/backtest/page.tsx:836~975가 id/YAML 실행, 시장·세션·종목·기간·비용 등을 수집 | 이 실행 흐름을 재사용. 편집기가 별도 실행기·자료 loader를 만들지 않음 |
| WTS 실제 소비자 | WF/hooks/useStrategyExecutor.ts:80~145가 서버 전략+volume의 builder_state를 병합, :189 이후 executeStrategy. WF/components/board/watch-bot/WatchBotJobForm.tsx:540~609,680~709가 기존 job builder_state 복원·일봉 기간 검증·신호 미리보기 | 가져오기·저장·기존 job 및 미리보기 소비를 유지해야 함. UI 작성 폴더와 함께 lib/builder 전체를 삭제하면 소비자가 깨짐 |

### 1.2 API·서비스 의존

| 기존 경로 | 실제 처리와 이관 판단 |
|---|---|
| GET /api/files/templates, /templates/:id | 양 저장소 G/files.go:29~123에서 template 목록/원문. 백테스트 프리셋 공급자로 재사용 |
| WTS GET/POST /api/workspace/strategy-builder/custom-strategies | WTS G/workspace_state.go:48~89. DataRoot/strategy-builder/state/custom-strategies/<user>/<mode>.json에 StoredStrategy 목록. WTS 가져온 전략과 기존 job용 호환 읽기·저장은 유지하되 새 작성 UI의 저장소로 사용하지 않음 |
| WTS /api/workspace/strategy-builder/execute-stocks | WTS G/workspace_state.go:92. 실행 종목 상태이며 작성 기능 제거와 무관하게 필요한 소비자는 유지 |
| WTS POST /api/strategies/execute | WF/lib/api/strategies.ts:83 이후 및 WatchBotJobForm의 executeStrategy. 서버 id 또는 로컬 builder_state 사용. 워치봇·신호 미리보기 경로 유지. 백테스트 편집기 mount에서 호출하지 않음 |
| POST /api/files/validate | G/files.go:227~265 → :345~382의 validateYAMLWithRust → Rust /api/strategy/validate(main.rs:903). parser::validate만으로 실행 지원을 보증할 수 없음(아래 §3) |
| POST /api/files/import | G/files.go:155~225. 검사 후 DataRoot/shared/strategies/<storage_id>.kis.yaml로 임시 파일 rename. 현재 동일 ID는 조용히 교체될 수 있고 template shadow도 점검 필요. 편집기 정식 저장은 §4의 안전한 단일 파일 저장 경로 추가 |
| GET /api/strategies, /:id/yaml 및 files/export/:id | G/strategies.go:27,255,462의 shared/strategies + template 조회, BF/lib/api/strategies.ts의 YAML 원문 조회. 편집기 목록/열기/실행에 재사용. 요약 JSON을 원문 대신 쓰지 않음 |
| POST /api/strategies/build | G/strategies.go:520~548의 원격 생성 응답 저장. 새 편집기는 YAML로 저장하므로 이 자연어/DSL 생성 경로를 편집 저장용으로 재사용하지 않음 |
| POST /api/backtest/run | BF/lib/api/backtest.ts → G/backtest.go의 engine 선택·Rust/LEAN 실행. 시장·세션·주기·유효 params와 실제 데이터 가드를 유지 |

### 1.3 계약 사본 비교 — 일치 전제 불성립

프로그램으로 양 저장소 contracts/strategy의 모든 일반 파일 상대 경로 합집합과 SHA-256을 비교했다. **38파일 중 34파일 일치, 4파일 불일치**, 누락 파일 없음. 스키마 자체는 일치한다. 아래는 현재 확인된 사실이며 이 초안에서 사본을 수정하지 않았다.

| 파일 | 백테스트 SHA-256 | WTS SHA-256 | diff 의미 |
|---|---|---|---|
| kis-strategy.schema.json | 8b0d2bc1d650f6d6f038ce18720a7808772ec797c0ab448d0718665bb5d11772 | 동일 | 문서 구조 동일 |
| semantics.md | 952360602dba5f44d3dd13c4ef93954267e5b0787528fafc58849ed3354d8ff1 | 8ae9d2749095d9271f4273b7e09cc7c83754cc41d6ceefa88a71d6e4d0fafc29 | WTS는 U26/D38 일봉 이평을 400일 창의 실제 확보 봉 수로 판정하며 저장 시 고정 240 상한 제거. WTS 문서에는 이 항목 독립 관리 명시. 백테스트 문서에는 사본 동일·240 제한 잔존 |
| fixtures/F06-daily-ma-limit.kis.yaml | dc4c0bf7a591d3aac47c42128da9ccb9cf1f34cd65b5f7a2c9a2161e99b9ceab | d7aa5731b241785ff4ea02033bf218c17134f8293dfaa75dc8c496c81d7b5a2d | 위 일봉 기간 정책에 따른 fixture 차이 |
| fixtures/F12-risk-policy.json | 8d775dfc06433549c255f05f6b5b43eadd2245fdfd4e14da12564c530c758255 | 1970d85e26478524363910df7cc628c7a094f303b134df5e6efffa68232e48b0 | graph 진입/청산 이유의 사용자 문구 차이 |
| manifest.json | 98b3fdcd146bba3d6cbd11acb9b8ac221420a71ce749fe5ceb9375b81fab80b4 | cac5b502be874579707c4e7507b4e6d8e55180dfa71161d3d09fb777f67da98a | 해당 문서/fixture 해시 차이 |

**W1에서 총괄이 기존 U26/D38 승인 이력을 대조하고 계약 충돌을 먼저 종결한다.** 제안은 양 실행 대상의 실제 다른 정책을 공동 문서의 대상별 절·fixture로 명시하여 공통 교환 문서 계약과 대상별 실행 수용 검사를 구분하고, 정리한 전체 사본·manifest는 다시 동일하게 유지하는 것이다. WTS의 승인된 기간 정책을 되돌리거나 백테스트 정책을 임의 확대하지 않는다. 미해소 중 공통 문법·편집기 껍데기 독립 작업은 가능하나 일봉 한도 공용 검사와 그 결과 표시는 확정하지 않는다. 스키마 동일만으로 계약 전체 동일이라고 보고하지 않는다. 시장별 분기가 아니라 실행 대상별 정책 차이다.

## 2. 이관 방식과 소유 구조

**결정 제안: WTS의 검증된 문서·조건 편집 코드를 백테스트로 옮기고 호스트 의존 부분만 교체한다. 전면 재작성하지 않는다.** 이유: 이미 1.2 risk·param·scope·graph 정규화와 관련 시험이 있어 재작성은 실행 의미 유실 위험이 크다. 화면을 두 곳에 유지하는 단순 복제도 최종 결과로 인정하지 않는다.

- 백테스트 소유: BF/app/strategies/page.tsx(신규), BF/components/strategy-editor/(신규), BF/hooks/useStrategyBuilder.ts(이관), BF/lib/strategy-editor/(신규, 편집 전용 graph 조작·추천·프리셋 모델), 편집 전용 상태/화면 스타일. 실제 공개 경로는 compose basePath를 더한 **/backtest/strategies**. Next Link에는 앱 내부 경로 /strategies만 준다.
- 문서 공용 후보: 백테스트 O/frontend-shared/src/strategy/에 importer·serializer·normalization·타입·param/risk/scope의 순수 함수를 둔다. WTS도 가져온 문서를 읽고 실행 상태로 변환하므로 이 부분은 양쪽에 실제 소비자가 있다. @/lib/api·React hook·host UI를 공용 모듈에서 import하지 않게 상대 참조로 정리한다. constants.ts의 strategy-timeframes, types/file·builder 등 전이 의존도 함께 소유 범위를 고정한다.
- 이미 양 저장소의 frontend-shared는 별도 사본이다. 새 패키지 레지스트리·서브모듈·런타임 연결을 추가하지 않는다. 정본 순수 문서 파일을 백테스트에 두고 고정 커밋의 같은 파일을 WTS 소유 단위에 이식한다. 이것은 가져오기 소비자를 위한 배포 사본이며 편집기 화면 복제가 아니다. 양 사본의 대상 파일 해시·허용된 대상별 어댑터 차이를 검수한다.
- BF/src/generated/frontend-shared는 O/scripts/sync-frontend-shared.mjs 생성물이다. 원본만 고치고 기존 동기화로 만들며 generated를 수작업 편집하지 않는다. 기존 Dockerfile은 앱 폴더 build context에서 빌드한다. 공용 원본을 런타임 sibling import하지 말고 빌드 전 생성물에 포함하여 기존 standalone 포장을 유지한다. js-yaml 및 타입은 WTS와 동일한 의존성을 백테스트 package/lock에 추가한다. 별도 graph UI 프레임워크는 추가하지 않는다.
- WTS lib/builder 경로 중 가져오기·워치봇·미리보기에서 쓰는 것은 얇은 re-export/어댑터로 남길 수 있다. 편집 전용 presets/recommendations/useStrategyBuilder/board/builder 화면은 제거한다. 이전 경로 호환을 빌미로 작성 화면을 남기지 않는다.
- BF BacktesterShell의 메뉴·모바일 nav·activeHref·제목을 함께 갱신한다. 기존 공용 토큰을 사용하고 필요한 편집기 스타일만 이관한다. 글로벌 팔레트·다른 화면을 재설계하지 않는다.

## 3. 검증 단위: 문서 저장 적합성과 실행 지원을 분리

### 3.1 확인한 반례와 목표

현재 R/parser.rs:497~507은 resolve_indicator 실패를 `warnings.push(...)`로만 넣는다. G/files.go:250~262는 report.valid를 success/valid로 돌려준다. 반면 R/graph_runtime/model.rs:1305는 같은 지표를 `INDICATOR_UNSUPPORTED`로 거부한다. 따라서 **files/validate의 valid=true를 실행 가능 표시로 사용하는 설계는 금지**한다. 이는 실제 소스 경로의 반례이며 이번에 실행 재현한 결과는 아니다.

검사 결과를 다음 둘로 나눈다. 문서의 잘못된 구조·필드·타입은 저장 전 차단하고, 유효한 문서의 특정 실행 대상 제한은 해당 실행만 차단하며 원문을 보존한다. 미지원 지표를 NaN/0거래 성공으로 바꾸지 않는다.

| 검증 단계 | 수행·우선순위 | UI/행동 |
|---|---|---|
| 문서 검사 | 스키마 1.2 + 기존 정규화 + 의미 검사. version → 삭제 risk key → 구조/타입·미지 실행 key·param·참조 → risk 교차값 → state 의미 순서 유지(semantics.md:244~266). JSON Schema 자체가 치환/실행기는 아님 | 저장·적용·정식 내보내기 전 첫 오류의 code/path/message 표시. 해당 조건/노드로 이동. 실패하면 마지막 정상 문서/서버 저장본 보존 |
| 실행 지원 검사 | 동일 YAML과 최종 params, base timeframe, market/session/venue, effective job policy로 대상별 지원 확인. Rust replay는 build_plan_from_strategy + historical_replay_unsupported_reason. LEAN은 validate_lean_document·collect_lean_unsupported_strategy_features와 기존 실제 생성 경로의 수용 가드를 공유 | 실행 대상에 따라 실행 허용/불가/설정 필요를 별도 표시. graph·state·보호 원장 정책의 LEAN 거부, historical forming/event/PIT 거부 등을 경로와 함께 설명. 문법이 유효한 WTS 전용 전략은 저장/내보내기 허용하되 백테스트 실행은 차단 |
| 실제 입력 검사 | 기간·종목·달력·세션·봉 확정·coverage·예열·보조 자료·비용은 기존 실행 경로가 권위 | 저장 시 실행 자료 확보를 주장하지 않음. 검사에 종목/기간이 없으면 「실행 조건을 선택해 주세요」. 실수집·브로커 호출을 검사에 붙이지 않음 |
| WTS 수용 | 편집기에서 공통 문서·정적 지원 힌트만 제공. **실제 수용은 WTS 가져오기·job 저장/활성화의 기존 검사가 권위** | WTS 서버에 연결되지 않은 상태에서 「WTS 실행 가능」으로 단정하지 않음. 파일과 실행 설정으로 확인하도록 안내. 별도 설치 간 자동 연결 요구 없음 |

### 3.2 최소 API 보완안(W2)

- 기존 POST /api/files/validate의 multipart 계약을 보존하고 선택적 `validation_mode=document|execution`, `target=rust|lean`, `context`(JSON: params 및 실행 입력) 모드를 추가한다. 편집기는 명시 모드만 사용한다. 기존 legacy 응답을 엄격 검사 성공으로 간주하지 않는다.
- 명시 모드 응답에 `document {valid, first_error?}`, `execution {target,status,first_error?}`, `source_hash`, `context_hash`를 추가한다. error는 code/path/message. 기존 success/data.valid/errors/warnings는 기존 호출자와 호환시킨다. `status`는 supported/unsupported/needs_context/unavailable이며 timeout은 지원 성공이 아니다. 전체 정적 문제 목록을 새로 만들지 않고 정본 첫 오류 순서를 유지한다.
- gateway에서 별도 문법 검사기를 복제하지 않는다. Rust의 엄격 문서 검사와 plan 작성 함수를 부작용 없는 내부 검사 핸들러(신규 `/api/strategy/check`)로 노출하고, LEAN은 기존 Python 수용 함수·생성 준비 가드를 부작용 없는 내부 검사 핸들러(신규, 경로는 `/api/strategy/check`로 맞춤)로 감싼다. gateway가 해당 서비스만 호출한다. WTS 외부 서버·브로커·수집기 호출 없음. job 생성·캔들 fetch·계좌/주문 접근 없음.
- JSON Schema 구조 검사와 기존 parser의 추가 의미 검사가 모두 적용되어야 한다. 기존 parser가 스키마의 일부만 검사하면 빠진 항목만 보완한다. 정본 schema를 입력으로 쓰는 기존 검증 도구/의존 사용 가능성을 구현 시작 시 확인하며, 서버에 없는 범용 프레임워크를 선제 도입하지 않는다. 구조 타입 오류를 경로별 실행 거부로 숨기지 않는다.
- 문서 저장 서버도 이 엄격 문서 검사 함수를 호출한다. frontend importer만으로 저장을 허용하지 않는다. 지원 검사는 동일 함수를 실제 실행 시작 경로도 사용하게 연결하여 중복 표를 만들지 않는다. 기존 오류의 code/path가 없다면 해당 검사 지점에서 구조화하고 문자열 전체를 프론트에서 추측 파싱하지 않는다.
- 입력 편집/params/시장/세션 변경 시 결과 무효화. 이전 요청의 늦은 응답은 source/context hash와 request sequence로 버린다. 실행 누름 시 현재 입력으로 재확인하고 실제 실행 서버 가드도 유지한다. 단순 mount에서 자동 실행 API를 호출하지 않는다.
- 사용자 주표시는 「저장할 수 있습니다」, 「이 조건은 과거 데이터로 시험할 수 없습니다」, 「조건의 지표를 바꿔 주세요」 등 행동 언어. 코드·경로는 펼치는 오류 상세에서만 제공한다. 내부 검증 단계명을 일반 배지로 노출하지 않는다.

## 4. 편집·저장·실행의 제품 범위

### 4.1 화면과 편집

1. /strategies에서 내 전략 목록·새 전략·프리셋으로 시작·YAML 가져오기를 제공한다. 프리셋 원본은 읽기 전용, 변경은 새 ID의 내 전략으로 저장한다. 상단 주요 행동은 저장·백테스트·내보내기. 저장 여부와 수정 중 표시를 분리한다.
2. 기존 평가 시점/지표/진입/보유 중/청산/리스크/정보 편집기를 이관한다. 조건 AND/OR, 비교·교차·우변 scalar의 사칙 연산, 가격/거래량/지표/보조 계열을 조합한다. 지표 부족 시 primitiveRecommendations의 결정적 추천을 재사용한다. 새 AI 서비스는 붙이지 않는다.
3. **노드 편집을 별도로 완성**한다: 기존 graph kind(trigger/indicator/condition/state/action/risk/flow), node 추가·삭제·data 편집, edge 출발/도착·default/true/false/loop 연결, entrypoint 선택, state 변수 편집. 노드 목록+선택 노드 속성+연결 목록으로 구성하여 키보드로도 모든 연결을 조작한다. 처음부터 드래그 캔버스·자동 레이아웃·새 그래프 라이브러리를 만들지 않는다. 노드 배치는 기존 position/ui 값을 읽고 보존한다.
4. if는 조건의 true/false 분기, and/or/not·비교·수학은 기존 expression 문법과 허용 필드로 구성한다. 새 YAML node kind/연산자를 발명하지 않는다. 파생 계열도 기존 지표·expression이 표현하는 범위에서 조합한다. 명명한 새 사용자 지표 실행 엔진을 추가하지 않는다. stage→graph 전환은 명시하고, 임의 graph를 stage로 되돌리며 연결·상태를 버리지 않는다(손실 없는 변환이 불가능하면 graph 모드를 유지).
5. param 정의(타입·default·label·group·select/options·min/max/step) 추가/수정과 허용 위치의 `$name`/`$params.name` 참조를 제공한다. runtime override는 정의 원문을 변경하지 않는다. 미정의·타입 불일치는 오류, select의 목록 밖 typed override 허용 계약 유지. BF 숫자 전용 요약기를 원본 저장에 쓰지 않는다.
6. 보조 계열: 대상·timeframe·확정봉/offset·출력 선택을 한 모델로 편집한다. `context`/1mo 정규화와 output 별칭 규칙 유지. 시장은 이 계열의 데이터 입력이며 시장별 새 편집기 없음. 실시간 forming/event/fund 전략을 가져올 수 있으나 과거 실행 수용 여부를 구별한다.
7. risk 1.2: stop_loss/take_profit/break_even/trailing_stop, bull_percent/activation_profit_pct, profit_protect, regime_guard, max_daily_buys_per_symbol, 기존 sizing/time_stop/entry_window 정책을 보존·편집한다. 삭제된 adaptive_exit/옛 regime key는 자동 삭제/변환하지 않고 정본 오류로 안내한다. WTS pruneLegacyRisk 경로를 무조건 이식하지 않는다. 켜진 regime 필수값에 임의 기본값을 넣어 통과시키지 않는다.
8. YAML 직접 보기·수정·적용, 파일 내보내기·클립보드 복사를 제공한다. schema 허용 비실행 metadata/ui/param 표시 정보·graph 위치를 왕복 보존한다. 주석·공백·키 순서 바이트 복구는 보장 범위가 아니며 정규화 후 의미 tree를 비교한다. 편집 UI가 표현하지 못하는 유효 필드를 버리고 저장하지 않는다(raw 문서 보존+해당 필드 제한 안내). 적용 실패 시 입력과 직전 유효 상태를 유지한다.

### 4.2 저장소와 API(W3)

- **저장 정본은 백테스트의 DataRoot/shared/strategies/<safe_strategy_id>.kis.yaml**. 현재 gateway/코어/목록·원문 조회가 사용하는 경로다. 별도 DB·WTS workspace 전체 목록 저장·localStorage 정본을 추가하지 않는다. 문서 자체에 ui/graph 편집 정보가 포함되므로 두 저장본의 동기화 문제를 만들지 않는다.
- 새 PUT /api/strategies/:id/yaml: `{yaml_content, expected_sha256}`. 새 저장은 expected_sha256=null(없을 때만 생성), 기존 편집은 열 때 받은 해시 필수. ID/문서 ID 일치, 안전 ID, template namespace/실제 경로 경계, 엄격 문서 검사를 확인한 뒤 같은 디렉터리 temp+rename. 검사-교체 구간은 단일 저장 잠금 아래 처리하여 hash 확인 뒤 경쟁 덮어쓰기 방지. 실패하면 원본 보존. 기존 id 충돌/편집 경합은 409, 새 이름으로 저장 또는 다시 불러오기를 제시한다.
- GET /api/strategies/:id/yaml에 source_sha256·readonly/template 정보를 부가한다. 목록은 기존 GET /api/strategies 사용. 저장 성공은 실제 write와 재조회 동일성을 확인한 서버 응답 후에만 표시. 메모리나 캐시에만 남은 상태를 「저장됨」으로 표시하지 않는다. 문서 검사 불가·디스크 실패·전송 실패는 미저장 상태를 유지한다.
- 기존 files/import를 통한 우회 저장도 같은 엄격 문서 검사·경로 안전·충돌 정책 helper를 사용하게 정리한다. 기존 import 성공 envelope/ID 형식은 보존한다. 기존 동일 ID 교체가 필요한 호출자는 명시적 교체 옵션과 현재 해시를 보내도록 함께 갱신한다. 실패·충돌을 성공 응답으로 숨기지 않는다.
- 편집기 파일 가져오기는 우선 메모리에서 열고 검사하며 **가져오기만으로 서버 파일을 쓰지 않는다**. 사용자가 저장할 때 PUT한다. 프리셋/기존 YAML을 읽는 것만으로 저장 요청하지 않는다. 새 삭제 API나 휴지통 기능은 이번에 추가하지 않는다.
- 로딩·저장 중·빈 목록·불러오기 실패·파일 오류·네트워크 단절·재시도 후 복구를 설계한다. 실패 시 작성 중 내용 유지. dirty 상태에서 다른 전략/화면으로 이동하면 기존 dialog 패턴으로 저장/계속 편집/이동을 선택한다. 자동 재시도 저장·자동 병합은 만들지 않는다.

### 4.3 바로 백테스트(W5)

- 편집기의 「백테스트」는 현재 문서 검사 후 기존 /backtest 화면으로 현재 YAML snapshot을 전달하고 종목·시장·세션·기간·주기·비용 설정을 이어가게 한다. 별도 페이지 복제나 별도 결과 화면을 만들지 않는다. 버튼은 바로 실행 흐름에 연결되지만 설정 확인 전 mount/URL 진입만으로 job을 생성하지 않는다.
- 동일 origin sessionStorage의 버전 있는 단일 handoff(문서 YAML·source hash·표시 이름)를 사용하고 URL에는 표식만 넣는다. 현재 미저장 문서도 가능하며 「저장하지 않은 전략」을 표시한다. 수신 후 소비·정리하고 오래된 payload·해시 불일치·누락이면 선택 화면에서 설명한다. API 키·계좌/운영 비밀을 담지 않는다. 별도 서버 draft 저장 API를 만들지 않는다.
- 기존 runCustomBacktest의 yaml_content와 실행 입력을 사용한다. param override 지원을 typed 값으로 연결하며 기존 숫자 전용 전략 설정 표시를 제한적으로 보완한다. 저장 id 실행도 같은 YAML/params일 때 같은 실행 경로·거부가 나야 한다. engine 자동 라우팅은 G/backtest.go:89~의 현행 로직을 사용하고 graph나 risk를 지워 LEAN으로 강제하지 않는다.
- 입력이 모이면 §3 지원 검사 결과로 실행 가능 여부를 보여주고 현재 snapshot으로 실행한다. 요청 params·시장/세션·종목 변경 시 결과를 재사용하지 않는다. 결과·오류·최근 실행 열람은 기존 컴포넌트를 사용한다. 화면용 무거래 봉은 전략 입력에 넣지 않는다.

### 4.4 레이아웃·접근성

기존 BacktesterShell의 단일 main 스크롤을 유지한다. 데스크톱은 전략 목록/편집 본문/접을 수 있는 YAML·검사 상세, 모바일은 목록→편집 본문과 접는 상세로 순차 사용한다. 모바일 내비 항목 증가로 글자·터치 영역을 압축하지 않도록 기존 항목 노출을 점검한다. 900/600px 분기·공용 ds 토큰을 사용한다. 폼 label·오류 aria-live·첫 오류 이동·dialog 초점 복귀·키보드 node/edge 조작을 포함한다. 새 전역 테마나 WTS 레일을 가져오지 않는다.

## 5. WTS 진입점별 처리와 수신 절차(W6)

| 대상 | 판정 | 최종 동작·보존 경계 |
|---|---|---|
| app/builder/page.tsx → BuilderWorkspacePage | **가져오기 전용으로 축소** | 기존 /builder 주소를 「전략 가져오기」 화면으로 교체. YAML 파일/붙여넣기·검사 결과·가져온 전략 목록·실행 화면 연결만. 조건/노드/risk/param **정의** 편집 버튼 없음 |
| board/builder/BuilderWorkspacePage·editors·BuilderDialog | **작성 UI 제거/백테스트 이관** | import 페이지는 WTS의 기존 dialog/UI 부품 활용. BuilderDialog 자체는 이관한 백테스트 편집기의 dialog가 되며 WTS에 편집기를 남기는 근거가 아님 |
| O/frontend-shared/src/nav/services.ts의 builder 서비스/메뉴·앱 경로, lib/app-flavor.ts·관련 title/description | **가져오기 전용으로 축소** | /trading/builder 및 /builder flavor 진입이 가져오기 화면으로 도달. 이름·설명에서 전략 작성 제거. BF 편집기 링크는 기존 구성 방식으로 외부 URL을 주입하며 개인 IP 하드코딩·URL 미설정 추정 없음 |
| 생성된 nav/services.ts·ServiceSwitcher | **생성 경로로 갱신** | 원본을 수정하고 WTS sync 사용, generated 직접 수정 금지. 별도 builder UI 서비스/flavor를 당장 삭제해 공개 라우트를 깨지 않음 |
| yamlImporter/yamlNormalization·순수 문서 타입·필요한 serializer/runtimeSupport/movingAverageValidation | **유지(가져오기·실행 소비)** | 라이브 기간 정책과 §1.3 정리 결과 유지. 사용처 단위로 제거 여부 판정 |
| storage/useLocalStrategies·workspace custom-strategies API | **유지(가져온 전략·기존 저장본 소비)** | 기존 volume·localStorage·job의 builder_state를 삭제/이관 실행하지 않음. import만 단일 문서 append/update, 전체 저장본을 빈 목록으로 덮지 않음. 사용자 확인 없이 기존 같은 ID를 교체하지 않음 |
| useStrategyExecutor·WatchBotJobForm·watch-bot-strategy 및 신호 미리보기 | **유지(실행 전용)** | 기존 job 복원·typed 실행 파라미터 override·종목/세션·위험 실행 설정 유지. 정의 편집과 실행값 입력은 구분. 실계좌 시험 없이 mock 신호·job 저장 요청 확인 |
| presets/새 전략/복제 후 정의 편집·useStrategyBuilder·graph 작성 전용 코드 | **제거** | 편집은 백테스트에서 수행하고 다시 YAML 가져오기. 실행에 필요한 기본 서버 전략·template 목록을 함께 삭제하지 않음 |

수신 검증은 백테스트 W4 산출의 stage/graph/param+보조계열/risk 1.2 대표 YAML을 고정해서 수행한다. 파일/클립보드 → WTS yamlImporter → 공통 정규화 의미 tree → volume StoredStrategy → 새로고침 → useStrategyExecutor 목록 → WatchBotJobForm 선택 → mock preview/저장 요청의 builder_state 및 params를 대조한다. 기존 server id 전략과 기존 job builder_state 복원도 한 표본 확인한다. 지원 불가일 때 고정 code/path를 표시하고 job 활성화가 발생하지 않는지 확인한다. WTS 읽기와 저장·활성화 권위를 우회하지 않는다. 실제 계좌·주문 API는 호출하지 않는다.

## 6. 구현 단위·순서·검사·완료 기준

아래는 후속 발주안이다. 각 단위의 담당·절대 worktree·브랜치·기준 SHA·소유 파일·임시 경로/포트·통합 담당은 총괄이 별도 작업서로 고정한다. 기본 구현 Sol, 독립 Sonnet 배정은 총괄 판정. Sol 구현분의 정식 결과 검수는 별도 Sonnet. 계획 기술 검토는 Astra. 작성자가 자기 구현분의 정식 검수를 하지 않는다.

| 단위/저장소 | 변경 파일 범위 | 필요한 국소 검사·실제 전/후 사진 | 완료 기준 |
|---|---|---|---|
| **W1 계약 정리/양 저장소 별도 커밋** | contracts/strategy의 4차이 및 승인 이력에 따른 최소 관련 문서/fixture·manifest, tests/architecture/strategy_manifest_contracts.py | 현재 바이트·승인 근거 대조, 해당 manifest 검사. 화면 변경 없으므로 사진 대상 아님 | 고정 240/WTS 실제 봉 수·F12 문구 차이의 정본 판정, 양 사본 전체 해시 동일 또는 총괄이 명시한 대상별 예외 계약. 자동 WTS 덮어쓰기 없음 |
| **W2 엄격 문서·실행 지원/백테스트** | G/files.go·해당 검사, R/main.rs·parser/graph_runtime/model.rs·backtest_api.rs의 검사 추출 범위, P/lean_backend/strategy_support.py·API route 및 해당 시험, BF/lib/api/files.ts·types/file.ts | 문서 첫 오류 순서 1표본, 구조 오류 1, 미지원 지표의 legacy warning 반례→명시 target 거부 1, graph/risk의 LEAN 거부와 Rust 수용 대표 1, 바뀐 입력 늦은 응답/검사 서비스 실패 1. 해당 Rust/Go/Python/FE 시험만. API 단위라 사진 대상 아님(표시는 W4) | 저장 적합성·target 지원·미확인이 별도 응답, 실행과 같은 함수/최종 params 사용, 검사로 job/자료 fetch가 생기지 않음 |
| **W3 문서 이관·저장/백테스트** | O/frontend-shared/src/strategy/(신규), BF/lib/strategy-editor·types 및 deps/lock/test script, G/strategies.go·files.go·안전 저장 helper(신규), BF/lib/api/strategies.ts | 이관된 importer/serializer/param/risk 핵심 기존 시험 재사용, 안전 ID·template 보호·동일 ID/해시 충돌·저장 오류와 atomic 보존을 Go 임시 DataRoot에서 검사. tsconfig·동기화·frontend build. 화면 없음 | 한 YAML 저장 정본, 엄격 검사 후 저장, 원문 의미 보존·재조회, 캐시만 저장 성공 금지, import 우회도 동일 보호 |
| **W4 편집 UI/백테스트** | BF/app/strategies/page.tsx, components/strategy-editor/, hooks/useStrategyBuilder.ts, lib/strategy-editor/, BacktesterShell.tsx, globals.css의 국소 스타일, tests/e2e/specs/strategy-editor.spec.ts(신규) | 기존 이관 단위 시험 중 바뀐 의미만, TS/build. Playwright desktop 1흐름(조건+node/edge+param+aux+risk→저장→재열기→YAML), mobile 1흐름(폼/연결/오류/복사·내보내기). **전: 편집기 없는 백테스트 메뉴·현재 WTS 7단계 화면. 후: BF 편집기 desktop/mobile·오류·저장 실패·노드 연결** | 조건·노드·보조/파생 계열·risk·param을 실제 UI로 구성, 프리셋/가져오기/파일·클립보드 내보내기, 오류·미저장·네트워크 상태와 접근성 완료 |
| **W5 실행 연결/백테스트** | BF/app/backtest/page.tsx·lib/api/backtest.ts·types/backtest.ts의 handoff/typed params 부분, 전략 편집기 CTA, 국소 handoff helper/시험(신규), 기존 backtester E2E의 영향 부분 | handoff 원문/hash·소비·누락, typed params를 run 요청에서 대조. 저장 id와 동일 YAML 수용 1쌍, 대표 historical 거부 1. 기존 offline 브라우저에서 market 입력만 kr/us 변경하여 동일 흐름 확인. **전: 현재 선택·파일 실행. 후: 편집→설정→mock 결과/오류와 원문 동일성** | mount 실행 없음, 최신 YAML과 실행 params만 전송, 기존 라우팅·자료 가드·결과 열람 보존 |
| **W6 WTS 가져오기·작성 제거/WTS** | WF/app/builder/page.tsx·import 전용 컴포넌트(신규), 기존 board/builder 작성 파일 제거, hooks/useStrategyExecutor/useLocalStrategies·lib/builder/storage·공통 문서 어댑터 필요한 범위, O/frontend-shared/src/strategy·nav/services.ts 및 app-flavor, 관련 API helper/workspace 상태·시험, 기존 builder/watch-bot E2E | import→volume 재조회→executor→mock preview/job payload 1흐름, 기존 job 복원 1표본, 정의 편집 진입 없음. WTS 대상 파일 Node 시험·tsc/build·관련 E2E만. **전: 기존 builder/nav. 후: 가져오기 화면·메뉴·워치봇 적용/오류** | WTS 작성 UI 0개, 기존 파일·job 유지, BF 산출 YAML 수신·실행 설정·미리보기 보존, 같은 문서 순수 모듈 동일성 |
| **W7 묶음 인수/양 저장소 각 후보** | 소스 변경 없이 요구사항표·증거·검수 보고, 필요한 범위 문서·구조 안내 갱신은 지정 통합 담당 | W1~W6 유효 검사 재사용, 두 후보 YAML 교환 및 실제 브라우저 사진 대조. 필요한 최종 변경 패키지 빌드/영향 E2E만 수행 | 전체 요구사항과 제외 범위·누적 diff·직접 소비자 대조, Sonnet 교차 검수·Claude 최종 판정 회수. 이 문서는 반영을 실행하지 않음 |

### 순서·공유 파일 소유

- W1 → 정책 관련 W2/W3, W2 → W3 저장 가드. W3 → W4 → W5. WTS W6은 W1의 공통 계약과 W3의 고정 순수 모듈을 받아 별도 WTS worktree에서 독립 착수 가능하나 W4/W5 실제 산출물 수신 인수 전 완료 판정은 못 한다.
- W2/W3은 G/files.go를 공유하므로 같은 담당이 순차 편집한다. W3/W4/W5는 BF package/타입·편집 상태를 공유하므로 같은 작업 공간에서 병렬 편집하지 않는다. 두 저장소 W1은 총괄 지정 소유자가 순서대로 반영한다. WTS CARRY4 작업의 runtimeSupport/전략 API·공용 nav 겹침 여부는 발주 전 고정 diff로 확인한다.
- 제품 기능 중단을 막기 위해 개인 환경에서는 **백테스트 편집기·YAML 내보내기·수신 검증이 검수된 뒤 WTS 작성 진입을 가져오기 전용으로 전환**한다. 임시 작업 브랜치의 이관 중복을 최종 완성으로 보고하지 않는다. WTS만 먼저 제거하여 작성 경로가 사라진 상태를 사용자에게 반영하지 않는다.
- 저장 데이터·공용 계약 변경은 고위험 묶음 검수 대상. 매 편집마다 검수자를 호출하지 않고 W2/W3의 검사·소스가 고정된 시점에 검수한다. 편집 UI+실행과 WTS 수신도 기능 흐름으로 묶어 5개/800줄 상한을 지킨다. 단위 이름으로 큰 변경량을 회피하지 않는다.

### 검사 실행·증거 형식

새 테스트 체계를 설치하지 않는다. 실제 package/test entry를 사용한다. 현재 BF `npm test` glob에는 hooks와 lib/api만 있으므로 새 strategy-editor 시험 경로를 추가하지 않으면 0건 누락이 생긴다. 공용 순수 모듈 시험은 기존 node --import tsx --test 방식에 명시 경로를 등록한다. WTS 시험을 복사만 해놓고 실행한 것으로 표기하지 않는다.

후속 구현에서 사용할 확인된 진입점은 다음과 같다(아래 명령은 **이번 세션 미실행**, 신규 파일은 구현 뒤 실제 이름으로 선택).

- BF package cwd에서 `npx tsc --noEmit`, `npm run build`, `node --import tsx --test <선정한 실제 시험 경로>`.
- G의 모듈 cwd에서 `go test -json ./handlers -run '<해당 실제 Test 이름>'`, R crate cwd에서 `cargo test <해당 실제 시험 필터> -- --nocapture`.
- 백테스트 기존 시험 환경의 `.venv-tests/bin/python -m pytest <해당 실제 파일>` 및 실제 manifest 검사 진입점. 임의 테스트 이름·없는 옵션을 만들지 않는다.
- tests/e2e cwd에서 `WEB_GATEWAY_URL=<격리 후보 gateway> npx playwright test specs/strategy-editor.spec.ts --project=desktop-chromium` 및 같은 spec의 mobile-chromium 프로젝트. WTS도 기존 builder.desktop/mobile·watch-bot spec의 필요한 사례만 사용. 실제 실행 전 기존 mtd-browser-verification 스킬과 support/n13-offline 전제를 적용한다. 개인 호스트를 기본 대상으로 사용하지 않는다.

가능하면 `python3 scripts/agent_ops.py run-test --task <단위 task.json> --id <검사ID> --kind unit|browser|build|static -- <실제 명령>`으로 기록한다. task input_paths에 변경 소스·직접 소비자·테스트·fixture·deps/설정·생성 원본을 넣는다. 종료 코드·실제 양수 선택 건수·입력 해시·실행 환경·로그·산출물/사진 경로를 남긴다. build/static을 테스트 건수로 꾸미지 않는다. 재사용/새 실행/미확인/실행 불가를 구분한다. 문서만 작성한 이번 작업에 제품 빌드·전체 회귀를 붙이지 않는다. 개인 환경 반영은 최신 11/04·11/05 사용자 결정에 따라 바뀐 패키지 범위 검사이며 실제 배포 이미지 출고 검사는 별도 출고 작업이다.

## 7. 요구사항별 완료 증거 매핑

| 요구사항 | 구현·직접 소비 위치 | 최소 증거와 완료 판정 |
|---|---|---|
| 편집기 위치·이관 방식 | BF app/strategies·BacktesterShell / WTS app/builder·nav/app-flavor | W4/W6 전후 사진+작성 경로 탐색, WTS는 가져오기만 |
| 조건·노드·보조/파생 계열·추천 | W4 editor + 기존 algorithmGraph/ConditionBuilder/primitiveRecommendations | UI 구성→YAML→재열기에서 같은 실행 의미, 미지원 새 표현 자동 생성 없음 |
| risk 1.2·typed param 참조 | 공통 문서 normalization/types + W4 폼 + W5 params 전송 | 기존 risk/param fixture 재사용+변경 경로, 첫 오류 순서·select/options·삭제 키 보존 거부 |
| 가져오기·프리셋·파일/클립보드 | W3 문서 모듈·W4 UI·W6 수신 | stage/graph/param+aux/risk 대표 산출 의미 tree 비교; 잘못된 YAML은 이전 상태 보존 |
| 백테스트 저장·재열기 | G strict check+PUT / BF source YAML 조회 | temp DataRoot 저장/충돌/실패, SHA 재조회·UI 미저장 표시 |
| 바로 실행·시장 공용 | W5 handoff·기존 runCustomBacktest/engine routing | kr/us 입력 표본·mock 요청 YAML/params 동일, 기존 데이터 가드 유지 |
| 문서 오류/실행 지원 분리 | W2 명시 모드 validate + Rust/LEAN 공용 검사 | 미지원 지표 warning 반례·LEAN graph 거부·설정 부족·unavailable 구별 |
| WTS 기존 워치봇·미리보기 | W6 storage/executor/WatchBotJobForm | 기존 job 복원·BF 파일 import 후 mock preview 및 job payload, 실제 주문 없음 |

## 8. 위험·미결정·종료 조건

### 총괄·Astra가 초안 검토에서 종결할 기술 쟁점

1. **계약 충돌(W1)**: 작업서의 전체 바이트 동일 요구와 현 WTS의 U26 독립 관리 문장이 충돌한다. 기본 제안은 §1.3의 공동 문서 대상별 정책+동일 사본이며, 기존 승인 근거를 확인해 총괄 정본화한다. 원문 근거 없이 240 제한을 공용 importer로 이식하지 않는다.
2. **엄격 검사 재사용(W2)**: parser::validate는 부분 검사이며 지원 경고만 낸다. 문서 오류와 target 거부가 뒤섞이지 않도록 현재 schema/normalization/plan 생성의 순서와 직접 호출자를 검수한다. 새 내부 check API는 기존 실행 검사만 추출하며 네트워크 자료 가용성까지 성공으로 포장하지 않는다. 백엔드 code/path 구조화 범위는 이 편집기가 노출하는 경로로 제한한다.
3. **왕복 유실(W3/W4)**: 원문을 UI state로 재구성할 때 ui/metadata/param·graph 정보를 잃을 수 있다. 원문 canonical tree를 보존하고 지원하는 필드만 갱신하며 모르는 허용 필드는 보존한다. 미지 **실행** key는 보존을 핑계로 실행시키지 않는다.
4. **WTS 저장 실패·기존 데이터(W6)**: 현재 storage.ts는 sync 실패를 캐시 성공처럼 반환한다. 가져오기 완료 표시는 volume 응답 확인 후로 바꾸고 기존 fallback 읽기와 구분한다. 수신 기능 수정이 기존 job/50개 목록 제한·캐시 병합으로 유실을 일으키지 않게 표본을 확인한다. 운영 데이터 이관·일괄 정리는 발주하지 않는다.
5. **문서와 현 구현 시점 차이**: semantics.md에는 오래된 「지원 예정」과 LEAN 시장 제한 서술이 남아 있다. 실제 현재 G/backtest.go, P/lean_backend, 공통 fixture를 권위로 대조하며 「계약에 써 있음」만으로 가용성을 선언하지 않는다. 이번 작업에서 엔진 지원 범위를 확대하지 않는다.

### 사용자 결정이 필요한 항목

현재 확인 범위에서 **추가로 필요한 제품 결정은 없다**. 편집기 위치·시장 공용·Docker 배포·자료 직접 다운로드는 이미 확정되어 재질문하지 않는다. 위 계약 이력 충돌은 총괄이 보관된 사용자 승인 근거로 먼저 종결한다. 근거가 끝내 모순될 때만 차이·영향·기본 제안을 붙여 해당 한 쟁점만 사용자에게 올린다. 저장 경로·재사용·노드 연결 목록 UI는 이 초안의 기술 제안이며 Astra 검토·총괄 정본화 대상이다.

### 최종 완료와 이번 제출의 차이

제품 완료는 W1~W6의 요구사항·직접 소비자·사진·유효 검사 및 W7 검수를 충족하고 백테스트 작성 1곳/WTS 가져오기·실행만 남은 상태다. 제품 코드·테스트·설정·계약을 이번에 변경하지 않았으므로 제품 동작 통과를 주장하지 않는다. 이번 제출 완료는 이 초안의 근거·범위·검증 계획·미확인을 기록하고 계획서만 자기 작업 브랜치에 보존 커밋한 상태다. push·반영·배포 없음. 다음 단계는 총괄이 고정 커밋의 계획을 Astra에 검토 발주하는 것이다.

## 부록 A. WTS 원본 파일 전수 목록(지정 builder 범위)

아래 목록은 WTS HEAD ac81ac5d의 작업 트리 파일을 프로그램으로 열거했다. 지정 두 디렉터리는 모두 읽을 수 있었다. 각 파일이 백테스트 같은 상대 경로에 없음을 확인했다. 저장소 전체에 다른 대체 구현이 없다는 증명으로 확대하지 않는다. 전이 의존으로 hooks/useStrategyBuilder.ts·useLocalStrategies.ts, types/builder.ts·file.ts, lib/markets/strategy-timeframes.ts, components/ui·file, ds 스타일·토큰을 함께 검토했다.

### WF/components/board/builder — 11파일

```text
BuilderDialog.tsx
BuilderWorkspacePage.tsx
builder-workspace-model.ts
editors/ConditionBuilder.tsx
editors/CustomStrategyList.tsx
editors/EvaluationTriggerSelector.tsx
editors/IndicatorSelector.tsx
editors/MetadataEditor.tsx
editors/PreviewPanel.tsx
editors/RiskManager.tsx
editors/index.ts
```

추가 직접 관련 시험: `WF/hooks/useStrategyBuilder.test.ts`, WTS `tests/e2e/specs/builder.desktop.spec.ts`, `builder.mobile.spec.ts`, `watch-bot.desktop.spec.ts`, `watch-bot.mobile.spec.ts`. lib/builder의 34파일 중 `.test.ts`는 실제 16파일이다. 이 숫자는 파일 수이며 실행 선택 건수가 아니다.

### WF/lib/builder — 34파일

```text
algorithmGraph.test.ts
algorithmGraph.ts
builder-workspace-model.test.ts
constants.ts
default-templates.test.ts
fixtures/scope-counterexample.yaml
graphU7.test.ts
index.ts
indicatorCatalog.test.ts
indicatorGuides.ts
movingAverageValidation.test.ts
movingAverageValidation.ts
param-ref-cases.json
param-ref-contract.test.ts
param-ref-fixture.ts
param-reference-display.test.ts
paramLabels.ts
presets.ts
primitiveRecommendations.test.ts
primitiveRecommendations.ts
resolveParamRef.ts
riskValidation.test.ts
riskValidation.ts
runtimeSupport.test.ts
runtimeSupport.ts
seriesTargetScope.test.ts
storage.ts
user-copy.test.ts
yamlDocument.test.ts
yamlImporter.test.ts
yamlImporter.ts
yamlNormalization.ts
yamlSerializer.test.ts
yamlSerializer.ts
```

## 부록 B. 직접 대조한 핵심 원문·실행 여부

| 근거 위치 | 주변 원문(짧은 발췌) | 이 초안에서 뒷받침하는 주장 |
|---|---|---|
| WTS WF/app/builder/page.tsx:1 | `import { BuilderWorkspacePage } ...` | 실제 작성 route가 페이지로 연결됨 |
| WTS WF/lib/builder/storage.ts:113~124 | `catch { persistCachedStrategies(normalized); return normalized; }` | volume 저장 실패가 캐시 반환으로 숨겨질 수 있음 |
| 백테스트 G/workspace_state.go:36~40 | `P2 ... removed the builder state routes` | 백테스트에 WTS workspace API를 그대로 호출하면 안 됨 |
| 백테스트 R/parser.rs:497~507 | `resolve_indicator(...).is_none()` 뒤 `warnings.push(format!(...))` | 파일 valid와 지표 실행 지원은 다른 판정 |
| 백테스트 R/graph_runtime/model.rs:1305~1308 | `return Err(format!("INDICATOR_UNSUPPORTED: ..."))` | plan 생성은 미지원 지표를 명시 거부 |
| 백테스트 G/files.go:201~209 | `targetPath := filepath.Join(dir, targetName)` 뒤 `os.Rename(tmpPath, targetPath)` | 기존 파일 교체·경로/충돌 보호를 저장 설계에서 확인해야 함 |
| 백테스트 BF/lib/api/strategies.ts:47~54 | `default: typeof param?.default === "number" ? param.default : 0` | 요약 응답을 typed param 편집 정본으로 사용하면 안 됨 |
| 백테스트 O/scripts/sync-frontend-shared.mjs:7~23 | `sourceDir ... frontend-shared/src`, `cpSync(sourceDir, targetDir, { recursive: true })` | 생성물을 직접 편집하지 않고 원본·동기화를 사용 |

이번 작성에서 수행한 것은 파일 열거·소스 읽기·계약 SHA/바이트 비교·계획서 구조/참조 확인·git diff 검사다. 제품 unit/browser/build 검사 0건(대상 아님), 실제 화면 확인 0건(미수행). 현재 구현/브라우저 증거로 재사용한다고 적은 결과는 없다. 미래 실행 계획의 시험 목록을 실행 실적으로 계산하지 않는다. 최종 문서 검사는 문서 자체에만 적용한다.

서명: Codx
판정: 계획 초안 완료
