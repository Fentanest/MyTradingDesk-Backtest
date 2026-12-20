# open-trading-api — Upstream Sync 원장

> BT-P4 범위 정정 (2026-10-25 Codx): 과거 upstream 선별 반영 이력이다. 2026-10-22 사용자 결정으로 공개 예제·legacy·MCP·stocks_info·scaffold와 보존 영역 규칙을 제거했다. 아래 옛 보존 정책·경로를 현재 복원/동기화 지시로 쓰지 않는다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

- **Upstream**: https://github.com/koreainvestment/open-trading-api.git
- **로컬 원본 클론**: `../mytradingdesk-refer/open-trading-api`
- **우리 포크 위치**: `apps/open-trading-api`
- **포크 성격**: KIS 원본 포팅 + Go API gateway + Rust core engine + LS/키움/토스 멀티브로커 + LEAN backtester

---

## Sync #1 — `ed54bb0` 이후 선별 패치 (상태: 완료 `a14c02ff`, 2026-08-31)

- **기준 upstream**: `ed54bb0a72c0b8f1e2779566e301af9d9d086fd3` (`fix: MCP 모의투자 기본값 적용`)
- **검토 상한**: `b4e6249714418aa57833d1cbbbced39cbcc5b125`
- **계획 정본/사실 기반**: `docs/jobs/todo/refactoring-master-plan-20260830.md` Track 5 / `docs/jobs/todo/broker-portal-recon-20260831.md`
- **방식**: 포크 구조가 upstream과 크게 달라 3-way 전체 병합 대신 7개 커밋을 파일별로 심사·이식했다.

### upstream 커밋 판정

| SHA | 판정 | 근거 |
| --- | --- | --- |
| `899ada7a93573221e1ca5091d7dbc7827ea5b26a` | 수용·이식 | KIS Trading MCP `env_dv` allowlist, 고정 runner + JSON 인자 전달로 source injection 차단. 로컬 기본값도 안전한 `demo`로 동기화 |
| `2302615aec0826fc4af2e2bdab26201eeda59931` | 수용·이식 | SSE/HTTP access token 필수화, FastMCP state await 호환 반영 |
| `cfa30eff000135d875b6a0f8757a8e2c5904b22e` | 기각 | KIS Code Assistant의 NPM 배포 포장 전용. 로컬은 Docker/Python vendoring이며 npm 공개 패키지 소유·릴리즈 표면을 추가하지 않음 |
| `b70c1f80b1db0a4eab70eaccb2431e7a631cbae9` | 수용 | 해외주식 `ord_dvsn` 설명의 미국 매도 모의 TR 정정 |
| `885dd4e2f5c37e4f7e23dd63c15555a9967bc7bc` | 수용·이식 | 미국 매도 모의 TR `VTTT1006U`→`VTTT1001U`; examples/MCP catalog/registry/runtime selector 동기화 |
| `b093e42ba32d1df5f5ddad7a71cb715cbc800832` | 수용·이식 | Windows stdio venv 경로(`.venv\\Scripts\\python.exe`)와 async state 호환 |
| `b4e6249714418aa57833d1cbbbced39cbcc5b125` | 파일별 선별 | 아래 21파일 심사표 기준 7파일 이식, 14파일 기각 |

### `b4e6249` 21파일 적용성 심사표

| upstream 파일 | 로컬 | 판정 | 근거 |
| --- | --- | --- | --- |
| `backtester/README.md` | 실존 | 기각 | 로컬은 `lean_backend` + 단일 8080 진입 구조라 upstream `backend.main` 기동 문구가 성립하지 않음 |
| `backtester/backend/main.py` | 부재 | 기각 | 로컬 대응 런타임은 `lean_backend/app.py`; upstream 2줄 bind 문맥을 그대로 이식할 수 없음 |
| `backtester/backend/routes/backtest.py` | 부재 | 기각 | 로컬 job/service 구조로 대체됨 |
| `backtester/frontend/package.json` | 실존 | **이식** | 로컬 개발/standalone 실행을 `127.0.0.1`에 bind. Docker production은 별도 `HOSTNAME=0.0.0.0` + compose loopback publish 계약 유지 |
| `backtester/frontend/src/app/backtest/page.tsx` | 실존 | 기각 | upstream의 구 backend 시작 안내 블록이 로컬 UI에 없음 |
| `backtester/kis_backtest/codegen/generator.py` | 실존 | **이식·적응** | 이름·설명·symbols를 Python literal로 렌더링하고 날짜를 선파싱; 포크의 확장 지표 alias는 schema 단계 source-boundary 검증을 추가 |
| `backtester/kis_backtest/core/schema.py` | 실존 | **이식·적응** | strategy ID와 코드젠 alias/reference 검증 반영 |
| `backtester/kis_backtest/file/schema.py` | 실존 | **이식** | strategy ID allowlist 반영 |
| `backtester/kis_backtest/lean/project_manager.py` | 실존 | **이식** | run ID·projects root containment·symlink/중복 방어 전부 반영 |
| `backtester/kis_mcp/tools/backtest.py` | 실존 | 기각 | upstream의 직접 `LeanProjectManager.create_project` 호출이 로컬에는 없고 gateway request 작성기로 대체됨 |
| `backtester/scripts/setup_lean_data.sh` | 부재 | 기각 | 로컬 데이터 준비/컨테이너 구조에 없는 스크립트 |
| `backtester/start.sh` | 실존 | 기각 | 로컬은 frontend만 띄우며 backend는 Docker `lean-backtester`; upstream backend bind hunk가 없음 |
| `strategy_builder/README.md` | 실존 | 기각 | upstream Python backend/custom strategy storage 구조가 로컬에 없음 |
| `strategy_builder/backend/main.py` | 부재 | 기각 | Go/Rust gateway로 대체 |
| `strategy_builder/backend/routers/strategy.py` | 부재 | 기각 | Go/Rust gateway로 대체 |
| `strategy_builder/frontend/package.json` | 실존 | **이식** | 로컬 개발/standalone 실행 loopback bind 적용; Docker production 계약은 별도 유지 |
| `strategy_builder/start.sh` | 실존 | 기각 | 로컬 frontend 전용 스크립트라 upstream Python backend hunk가 없음 |
| `strategy_builder/strategy_core/dsl/codegen.py` | 부재 | 기각 | 로컬 builder는 해당 Python 생성 경로를 운영하지 않음 |
| `strategy_builder/strategy_core/dsl/parser.py` | 실존 | **이식** | parse 후 남은 token 거부 |
| `strategy_builder/strategy_core/executor.py` | 부재 | 기각 | 로컬 실행기는 Go/Rust/LEAN 서비스 경계로 대체 |
| `strategy_builder/strategy_core/storage.py` | 부재 | 기각 | 위 Python 생성 전략 저장 경로 자체가 없으므로 새 표면을 만들지 않음 |

### TR registry와 codegen

- `examples_llm/overseas_stock/order/{order,chk_order}.py`, MCP catalog, 참조 examples/legacy 설명을 `VTTT1001U`로 동기화했다.
- `tr_registry.overrides.yaml`의 `overseas_stock.order.routing.tr_id_matrix.us.sell.paper`를 `VTTT1001U`로 명시하고 `tools/build_tr_registry.py --pretty`로 334개 원장을 재생성했다.
- 런타임 `order_trid.go`의 위험한 `"V" + real[1:]` 추론을 제거하고 실전/모의 TR pair를 명시했다.
- TS/Rust/OpenAPI/Go codegen을 전부 실행했다. 현 generator가 기존 포크의 수동 보강/포맷을 되감는 비관련 14파일 diff를 만들어 Track 9 scoped-diff 원칙에 따라 산출물은 HEAD로 복구했고, **최종 generated diff는 0파일**이다. OpenAPI는 포크가 출력 경로를 삭제 유지하므로 `.pytest_cache/phase2-openapi.yaml`에 검증 생성했다.

### 검증

- `KIS_TOKEN_DIR=/tmp/mytradingdesk-phase2-kis-tokens python -m pytest -q` (`backtester`): **296 passed** (181.99s)
- `python -m pytest -q` (`strategy_builder`): **12 passed**
- `python -m pytest -q tests/test_api_executor_security.py` (`MCP/Kis Trading MCP`): **8 passed**
- `GOCACHE=/tmp/mytradingdesk-phase2-go-cache go test ./...` (`api-gateway-go`): 전체 package 통과
- `bash scripts/validate-all.sh --baseline`: 저장소 계약 199, 백테스터 296, Rust 699 passed·1 ignored, clippy 기준선 증가 0, Go 4모듈, Ruff 0, TypeScript 3패키지, Playwright 96 discovery, frontend 245를 포함해 exit 0
- broker/키움 API 호출: **0건**

### 결과 포크 커밋

- `a14c02ff` — `보안: open-trading-api 선별 패치 반영`

---

## Sync #2 — `2077773` → `f098dc7` (2026-12-21)

- **기준**: 포크 `2077773` 이후 upstream `f098dc7`까지 8개 커밋
- **범위 기준**: BT-P4 현재 저장소(공개 예제 `examples_llm`·`examples_user`·`legacy`·`MCP`·`stocks_info` 제거 상태). 제거된 디렉터리는 복원하지 않는다.

### upstream 커밋 판정

| SHA | 판정 | 근거 |
| --- | --- | --- |
| `cd63cae` | 기각 | `README.md` 신규 서비스 안내 문구 추가. BT-P4 범위 외 문서 표면(예제·MCP) 기준으로 해당없음 |
| `f89a8cc` | 기각 | `MCP/Kis Trading MCP/tools/base.py` 주문 API `CANO` TypeError 수정. BT에는 MCP가 없어 해당없음 |
| `3a9be59` | 조정수용 | `backtester/kis_auth.py` 실전/모의 토큰 파일 분리(`_last_svr`·`_token_path(svr)`·`save_token/read_token(svr)`), 단 로컬 보안 계약 유지: import 시 파일시스템 side effect 없음(`_ensure_token_file(path)` 저장 시점 생성·읽기 실패는 `None`), `yaml.safe_load` 유지, `svr`·`_last_svr` 모두 `None`인 기존 호출은 `token_tmp` 하위호환. `kis_backtest/client.py`·`lean/project_manager.py`·`lean/executor.py`의 UTF-8 인코딩 명시(`write_text`/`read_text`/`subprocess.run`의 `encoding="utf-8"`, `errors="replace"`) 반영. `stocks_info/`는 BT-P4 부재로 기각, `examples_llm`·`examples_user`·`MCP`·`backend/routes`·`examples/expert_strategies`도 각각 부재/제거 범위라 제외 |
| `4a51f91` | 기각 | `ccnl_nxt` `H0NXCNT0` 컬럼은 upstream이 `H0NXASP0` 호가로 덮어쓴 버그. BT에는 KIS WS 파서·예제가 없어 해당없음 |
| `605df1c` | 기각 | 해외주식 예제/WS 파서 응답 바디 필드 수정이나 `examples_llm`·`examples_user` 부재로 해당없음 |
| `74b0a08` | 기각 | 국내 종목 예제/WS 파서 응답 바디 필드 수정이나 `examples_llm`·`examples_user` 부재로 해당없음 |
| `b0a0d33` | 조정수용 | 실시간 구독 해제 `tr_type` 안내 `"0"`→`"2"` 교정. `examples_llm`·`examples_user`·`MCP`는 BT-P4 부재로 제외하고 `apps/open-trading-api/examples.md:34`의 `'0'` 해제 오기재를 `'2'`로 교정 |
| `f098dc7` | 기각 | 종목마스터정보 헤더 `info_type` 설명 추가. `stocks_info` 부재(제거 범위)로 해당없음 |

### 범위 확인

- `lightweight-charts`: BT `apps/open-trading-api/backtester/frontend/package.json`은 이미 `"^5.4.0"` 적용 상태이므로 무수정.
- 기타 브로커 refer 6종(`KiwoomRestApi.Net`, `kiwoom-rest-api`, `Kiwoom-REST-API`, `tossinvest-cli`, `finnhub-go`, `krsec`): BT에는 키움·토스 어댑터가 없으며 Finnhub는 `/api/v1/stock/market-holiday`만 직접 HTTP 호출하므로 무수정.
