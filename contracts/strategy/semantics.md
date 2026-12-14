# 전략 YAML 의미 정본 1.2

상태: SPLIT-P6-U0 정본 동결 후보. 이 문서는 **목표 계약**이며 실행 구현 완료 또는 교차 대조 통과를 뜻하지 않는다. 현재 상태는 아래 고정 소스의 직접 소비 경로를 읽은 결과다. U1~U11 구현과 정식 검수는 별도다.

1.2(SPL-S0, 2026-10-10): 보호 청산(`risk.trailing_stop` 확장·`risk.profit_protect`)·`risk.regime_guard` 재정의·`risk.max_daily_buys_per_symbol`·상태 범위/쓰기 방식 제한·전략 지문을 아래 「SPL 1.2」 절에 고정한다. 이 절도 목표 계약이며 S1~S6 구현·검수 전이다. 1.1 문서 읽기 규칙은 `legacy_normalization`.

세 실행 경로는 WTS 코어 해석기(워치봇·미리보기), 캔들 Rust 재생, LEAN이다. U32에 따라 다단계 매매·임의 그래프는 Rust 재생 전용이고 LEAN은 명시 거부한다. LEAN이 받는 전략은 Rust 재생과 **신호·진입/청산 시점·수량이 같아야 한다**. U11은 이 교집합의 동일 결과와 승인된 거부를 검사한다. 이를 양 엔진 전체 범위의 동등성으로 확대하지 않는다.

정본 구성: `kis-strategy.schema.json`, 이 문서, `fixtures/`, `manifest.json`. 교환 문서의 구조·정규화·왕복 규칙은 공통이며 두 저장소의 전체 사본은 같은 바이트여야 한다. 실행 대상별 정책·fixture도 같은 묶음에 포함한다. 문서 YAML 왕복은 정규화 후 의미 tree 비교이며 주석·공백·키 순서의 바이트 복원이 아니다. 정본 사본 자체의 SHA-256 비교와 전략 YAML의 의미 왕복을 구분한다. manifest는 자신을 해시 목록에 넣지 않는다(자기 해시 재귀 제외). planned fixture에 아직 없는 파일 경로를 필수 파일로 기록하지 않는다.

## 원문 봉·계산 시각 (2026-11-09 공동 결정)

**원문 봉과 표시 추정값:** 거래량 0을 포함하는 정상 공급자 봉은 원문 값과 출처를 유지하고 확보한 시계열로 사용한다. 달력 미확인, 완전성·proof·내부 receipt 부족만으로 시계열 평가를 중단하지 않는다. partial/failed/expired에서도 이미 받은 정상 행은 저장·공식 `bars`·계산에 사용하며 실패/진행 사실을 함께 전달한다. 실패를 완주나 verified로 꾸미지 않는다. 실제 자료 개수가 부족한 계산은 확보 N봉으로 미준비를 표시한다. 표시 전용 `-` 추정값·자체 오늘 표시 객체는 공식 계산이나 저장에 넣지 않는다. 실제 조회 실패, 필요한 가격 부재, 주문 안전·자금/보유 원장 불일치는 별도의 사실로 다룬다.

**계산 시각과 거래일:** 원문 봉의 날짜 라벨은 보존하고 아래 표의 사용 가능 시각과 구분한다. 분봉은 절대 epoch 종료 시각, 일봉은 그 거래일의 기존 비달력 세션 종료 규약(국장 UTC 날짜+16h, 미장 ET 16:00), 주·월·년 공급자 봉은 기간 마지막 날의 일봉 사용 시각에 사용 가능하다. 다음 기간 시작까지 미루는 이동은 제거한다. 현재 진행 중 기간봉은 closed로 쓰지 않고 forming으로만 노출한다. 거래일은 시장 존 날짜 라벨이며 UTC 자정 날짜 표현을 현지 절대 시각으로 변환해 전날로 밀지 않는다. 달력 confirmed·다음 공식 거래일·20:10 수신 대기는 자료 사용 허가 조건이 아니다. 시계형 리스크는 같은 사용 가능 시각을 받고 기존 일일 매수/리스크 정책은 유지한다.

| 입력/소비자 | 라벨·버킷 해석 | 사용 가능 시각·판정 |
|---|---|---|
| 분봉 | 분봉은 절대 epoch; 기존 공급자 시작/종료 라벨 변환을 유지 | 봉의 절대 epoch 종료 시각에 사용 가능 |
| 일봉 | UTC 자정 값은 거래일의 날짜 라벨이며 실제 현지 자정으로 바꾸지 않음 | 그 거래일의 **기존 비달력 세션 종료 규약**: 현행 fallback 국장 UTC 날짜+16h, 미장 ET 16:00. 달력 특별 종료 시각은 사용하지 않음 |
| 주·월·년 공급자 봉 | 기존 라벨로 구한 기간의 마지막 날짜 라벨; `bucket_end`는 「그 기간의 마지막 날짜 라벨의 세션 종료」로 해석 | **기간 마지막 날의 일봉 사용 시각**에 사용 가능. 다음 기간 시작까지 미루는 `visible_at` 이동 제거 |
| 현재 진행 중 기간봉 | 요청 `as_of`가 위 기간 종료 전인 버킷 | closed 값으로 쓰지 않고 forming 값으로만 노출. 과거 시점 평가 자료 선택은 C2 적용 |
| 리스크·일일 매수 제한의 거래일 | 봉 날짜 라벨을 해당 시장 존으로 해석한 날짜 | 분봉은 절대 epoch의 시장 존 날짜, 일봉 계열은 그 시장의 날짜 라벨을 사용. UTC 자정 날짜 표현을 ET 절대 시각으로 변환해 전날로 밀지 않음. 시계형 리스크는 위 사용 가능 시각으로 계산 |

## 승인과 근거 표기

U26/D38은 WTS 실행 정책으로, 400일 창의 실제 적격 봉 수로 일봉 이동평균 준비 여부를 판정한다. 백테스트 Rust/LEAN도 고정 240 상한 없이 유효한 양의 정수 기간(>=1) 사전 검증과 실행 시 실제 확보 봉 수(프리롤 포함) 기준 판정으로 WTS와 통일한다. 유효한 일봉 265 문서도 보존한다. U31은 캔들스틱 66종 모두 Rust 코어·재생 및 LEAN 생성 지원(U10A~E): LEAN 17744(a2537513) 원본 57종 + U38 별칭 6종·프로젝트 규칙 3종, U32는 Rust 전용 범위·교집합 동일 결과, U33은 두 백테스트의 저장 하위 행 기반 forming 평가·부재 안내와 재현 불가 실시간 사건/PIT 입력 시작 전 거부, U34는 확장 위험 관리에 동일 워치봇 작업 정책, U35는 해외 지수 월봉→Y의 소비 합성 예외다. 원 계획 §11의 왕복·param·지표·조건·세션·봉 의미 보존을 이 결정과 함께 적용한다.

아래 파일:줄은 고정 소스의 근거 위치다. `C`=기준 `1c86a5887e6a635698ae25967dac2acd5892db73`, `W`=기준 `c0fed0905ca6d6c4548cfa14b7c77d41c5a84792`. 근거에만 소스 경로 약어를 쓴다: `R`=`apps/open-trading-api/core-engine-rust/src/`, `P`=`apps/open-trading-api/backtester/`, `F`=`apps/open-trading-api/strategy_builder/frontend/src/`, `G`=`apps/open-trading-api/api-gateway-go/handlers/`. C/W 공통 parser·interpreter 위치는 `C/W`로 적되 W model의 240 검사 뒤 위치는 C보다 48줄 뒤다.

승인 위치: `split-candle-backtest-plan-20261004.md:37`(U26), `:42`~`:46`(U31~U35), `:200`~`:207`(§11). 기술 검토: `astra-p6-matrix.md` §3~§8(특히 §5의 행렬 정정, §6 E-A, §7 fixture/허용오차, §8 단위). 해당 승인 문서는 이 정본의 제품 입력이 아니다.

## 처리 상태와 오류

목표 표에서 `지원(예정)`은 담당 단위가 구현·검증해야 하는 의미, `명시 거부(CODE)`는 실행 시작 전 경로와 고정 사유 코드가 있는 오류, `비실행 보존`은 실행에 사용하지 않지만 왕복에서 보존할 정보다. 현재 표의 유실·무음 false·다른 계산은 결함을 뜻하며 비실행 보존으로 위장하지 않는다. 문법으로 표현 가능하다는 이유만으로 실행 지원을 주장하지 않는다. U0은 오류 문자열 계약을 고정할 뿐 기존 코드가 이미 이 문자열을 반환한다고 주장하지 않는다.

| 사유 코드(문자열 정본) | 시작 전 거부 조건 | 담당 |
|---|---|---|
| `SCHEMA_VERSION_UNSUPPORTED` | 알려지지 않은 문서 version | U1 |
| `EXECUTION_TYPE_MISMATCH` | 정본 boolean 실행 필드에 boolean 이외 타입 입력(문자열 no/on 등 포함), 그리고 매핑이어야 할 위험 블록(`risk.stop_loss`·`take_profit`·`trailing_stop`·`break_even`·`time_stop`·`entry_window`·`profit_protect`·`regime_guard`)에 null 아닌 비매핑 값(`EXECUTION_TYPE_MISMATCH: risk.<블록>: expected mapping`, SPL-S7b); 경로 포함 명시 거부, YAML 1.1 bool 변환 없음 | U1 / SPL-S7b |
| `UNKNOWN_EXECUTION_KEY` | 세 경로가 읽지 않는 진짜 미지 실행 키. 알려진 indicator_output 별칭·select/options 정의는 제외; key 전체 경로 필수 | U1/U2/U7/U8 |
| `OUTPUT_ALIAS_CONFLICT` | 동일 조건의 indicator_output과 output이 모두 있고 값이 다름. 두 원문 값과 입력 경로를 오류에 보존 | U1/U2 |
| `PARAM_UNDEFINED` / `PARAM_TYPE_MISMATCH` / `PARAM_REFERENCE_INVALID` | 미정의·타입 불일치·허용되지 않은 참조 문법/위치 | U4 |
| `REFERENCE_AMBIGUOUS` / `REFERENCE_UNKNOWN` | alias 충돌/중복 또는 해석할 수 없는 참조 | U1/U2 |
| `RHS_AMBIGUOUS` / `RHS_MISSING` | compare_to와 value 동시 지정 / 비교 RHS 누락 | U2 |
| `OPERATOR_UNSUPPORTED` / `OPERATOR_BETWEEN_UNRESOLVED` | 미지 operator / (과거 코드, 1.2 확장 이후 between은 지원되어 더는 내지 않는다) | U2 |
| `COMPARE_OPERATION_INVALID` / `COMPARE_DIV_ZERO` | 네 scalar 연산 외 값 / div의 scalar=0 | U2 |
| `INDICATOR_UNSUPPORTED` / `OUTPUT_UNSUPPORTED` | 해석할 수 없는 지표 종류/출력. NaN 계열 성공 금지 | U2/U4 |
| `INDICATOR_PARAMETER_INVALID` | U36A/B 지표의 최종 매개변수 오류: LEAN 생성자 조건·기존 checked 요구량 위반을 입력 경로·사유와 함께 백테스트/워치봇 활성화 전에 거부; 유효 입력의 봉 부족 missing은 유지 | U36 |
| `DAILY_MA_PERIOD_EXCEEDED` | 최종 override 뒤 유효 1d 이동평균 period가 확보 봉 수 초과(백테스트 프리롤 / WTS 400일 창 적격 봉 수; 고정 상한 없음) | U4 |
| WTS 대상: 「기간은 1 이상의 정수여야 합니다」 / 「기간 미확인」 | WTS 최종 override 뒤 유효 1d 이동평균 기간이 양의 정수가 아니거나 해석 불가 | U26/D38 |
| WTS 대상: 일봉 이평 실제 확보 봉 수(WTS) | 저장/활성화 시 기간 검사; 실행 시 400일 창의 적격 봉 수 검사, 부족 시 보류 | 별개 저장소, 이 U26 계약 대상 아님 | 별개 저장소, 이 U26 계약 대상 아님 | WTS accecb0e·6b27c6e1:R/graph_runtime/model.rs; main.rs; watch_bot/history.rs·decision.rs |
| WTS 대상: 일봉 이동평균 기간·실제 확보 봉 수 검사(U26/D38) | 기간 사전 검사 유지; 실행 시 적격 봉 수로 판정, 부족 시 보류 | 별개 저장소, 이 계약 대상 아님 | 별개 저장소, 이 계약 대상 아님 | WTS accecb0e·6b27c6e1:R/graph_runtime/model.rs; watch_bot/history.rs |
| `LEAN_TRADING_UNSUPPORTED` / `LEAN_ACTION_SIZING_UNSUPPORTED` | trading / 조건별 action·sizing 필드(Rust 전용) | U6 |
| `STATE_SEMANTICS_UNRESOLVED` | WTS에 정의되지 않은 상태 key/모드 의미: Rust 재생 시작 전 경로 포함 거부. **1.2: `scope: strategy`(전략·변수)와 생략·`overwrite`·`stamp_once` 이외 `write_mode`는 빌더 가져오기·워치봇 저장/활성화·Rust 재생·LEAN 모두 경로 포함 거부**(live 수용 폐지) | U7 / SPL S1~S3 |
| `RISK_LEGACY_KEY_REMOVED` | 1.2에서 삭제된 최상위 risk 키 `risk.adaptive_exit`, `risk.regime_guard.inhibit_exit_when_bull`, `risk.regime_guard.overheat_rsi`(enabled 값 무관, 자동 변환 금지). 모든 경로 | SPL S1~S3 |
| `RISK_FIELD_INVALID` | 1.2 보호 필드 값·교차 오류: `trailing_stop.bull_percent`인데 `regime_guard.enabled`가 true 아님, `profit_protect.protect_profit_pct >= activation_profit_pct`, 켜진 `profit_protect`/`regime_guard`의 필수 필드 누락·범위 위반. 기존 수 필드(`stop_loss`·`take_profit`·`trailing_stop`·`break_even`의 `percent`, `max_position_size`)의 타입·범위 오류도 같은 코드(SPL-S7b). 모든 경로 | SPL S1~S3 / SPL-S7b |
| `LEAN_PROTECT_LEDGER_UNSUPPORTED` | 1.2 신규 의미(`trailing_stop.activation_profit_pct`/`bull_percent`, 켜진 `profit_protect`·`regime_guard`, `max_daily_buys_per_symbol`)를 쓰는 전략의 LEAN 실행. LEAN 수용 검사 중 가장 먼저, Rust 재생 안내 | SPL S2 |
| `LEAN_GRAPH_UNSUPPORTED` / `LEAN_STATE_UNSUPPORTED` | 임의 graph / 실행 state(Rust 전용). U3 단순 표식만 예외 | U3/U7 |
| `LEAN_MARKET_CONTEXT_UNSUPPORTED` | 요청 market=us 또는 venue=nxt/unified 또는 session=NX/UN(공백·대소문자 정규화): 기존 gateway 자동 Rust 보호 집합; 명시 LEAN·직접 LEAN 진입 모두 작업 생성 전 거부, Rust 재생 안내 | U3 |
| `HISTORICAL_EVENT_UNSUPPORTED` | quote_tick/order_fill/position_closed 또는 event 피연산자 | U7 |
| `HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE` | 펀더멘털 조건에 검증된 당시 시점 snapshot 없음 | U5 |
| `LEAN_RISK_POLICY_UNSUPPORTED` | 동일 결과를 증명하지 못한 활성 확장 리스크/작업 정책 | U8 |
| `RISK_POLICY_UNRESOLVED` | 작업 정책 충돌·값/우선순위가 아직 고정되지 않은 조합 | U8 |
| `SERIES_TARGET_UNSUPPORTED` / `SERIES_INPUT_UNAVAILABLE` | ndx 등 미지원 target / 계열 원천·coverage 미확보 | U9 |
| `YEAR_MONTHS_DUPLICATE` / `YEAR_PRICE_INVALID` | 해외 지수 Y의 실제 중복 키/가격 파싱 같은 계산 의미 검증 | U9 |
| `PATTERN_RULE_VERSION_UNPINNED` | 원본이 있는 57종은 LEAN 17744(a2537513) 기본 CandleSettings·규칙·예열·신호로 고정하여 해소. U38 별칭 6종·프로젝트 규칙 3종도 아래 고정 규칙으로 해소 | U10A~E / U38 |

오류는 입력 경로와 사유 코드·설명을 함께 내보낸다. 미지원·불명 입력을 조용히 버리거나 false/0/NaN/0거래 성공으로 바꾸지 않는다. missing·미준비는 별도 상태로 유지한다. 실행 전에 확인할 수 있는 지원 능력·입력 오류를 봉 루프 안으로 미루지 않는다.

## 정규화와 의미

다음 이름은 schema의 `x-normalization`과 동일하다. JSON Schema는 구조를 선언하며 치환기·실행기가 아니다.

- `legacy_builder_decoration_normalization` — **legacy builder 장식 key 제거**: 분리 전 `da968dec`/`1c86a588` 생성기의 비소비 키만 kind별로 제거한다. trigger: `strategy`; indicator: `display_name`; condition: `stage left_indicator_output right_indicator_output`; action: `stage`; state: `scope`; risk: `stop_loss take_profit trailing_stop time_stop entry_window adaptive_exit regime_guard`. YAML·BuilderState Rust 경로, Python file normalization, 빌더 importer에서 버전에 무관하게 허용 키 검사 전에 적용한다. 다른 kind에 놓인 키·진짜 미지 키는 계속 거부한다. **옛 `left/right_indicator_output`은 실행 별칭이 아니다**: 분리 전 graph interpreter는 alias 캐시(지표 노드의 output)만 읽었다. 이를 `left/right_output`으로 바꾸면 새 override가 생기므로 제거하며 정본 output은 그대로 보존한다. Python은 임의 graph를 실행하지 않는다. state node의 scope는 장식이며 strategy.state/변수의 실제 scope, 최상위 risk 정책은 보존한다. U7-F1의 캔들 3키 규칙은 별도로 유지한다.
- `legacy_candlestick_decoration_normalization` — **legacy 캔들 장식 key 제거**: 이전 빌더 `algorithmGraph.ts`의 `buildConditionNode` 캔들 분기가 생성한 비소비 장식 `is_candlestick`, `candlestick_alias`, `candlestick_signal` 세 key만 `kind=condition`의 data에서 제거한 뒤 kind별 허용 key를 검사한다. Rust YAML parser·WTS `build_plan_from_builder_state`, Python file normalization, 빌더 importer에 동일 적용한다. 문서 `strategy.graph.nodes[].data`와 저장 `builder_state.algorithm.graph.nodes[].data` 모두 대상이며 문서 버전에 무관하다. 값은 실행에 사용하지 않고 정본 operand/expression·연결·상태·판정 의미는 보존한다. 다른 미지 key와 kind 불일치 key는 계속 경로 포함 `UNKNOWN_EXECUTION_KEY`다. 실행 허용 표를 넓히거나 누락된 캔들 실행 배선을 만들어 주는 규칙이 아니다.
- `legacy_normalization`: 문서 최상위 version `1.0`·`1.1`·누락을 명시 마이그레이션 후 `1.2`로 검사한다. `1.1`은 version만 바꿔 읽고 나머지 전부 1.2 규칙(옛 risk 키 거부·scope/write_mode 제한·보호 필드 검사)을 적용하며 자동 변환하지 않는다. `1.0`은 기존 1.0→1.1 규칙 뒤 같은 처리. 저장은 `1.2`; `strategy.version`은 내부 버전이므로 원값을 보존한다. unknown version은 거부한다. legacy scalar param 정의는 `{default: 원값}`으로 감싸 타입을 검사한다. legacy 입력이라도 모호한 두 RHS는 거부하고 원문을 지우지 않는다.
- `legacy_risk_key_rejection`: legacy_normalization 직후·구조/타입 검사 전에 최상위 `risk.adaptive_exit`, `risk.regime_guard.inhibit_exit_when_bull`, `risk.regime_guard.overheat_rsi`를 이 순서로 찾아 첫 존재 경로로 `RISK_LEGACY_KEY_REMOVED`. enabled=false여도 오류이며 1.2 필드로 옮기지 않는다. `break_even`은 변환하지 않고 기존 의미 유지. graph risk 노드 data의 장식 키 제거(위 legacy_builder_decoration_normalization)와 별개다.
- `indicator_output_normalization`: entry/trading/exit 조건의 알려진 legacy `indicator_output`→`output`. 키 존재로 판단한다. 하나만 있으면 그 값을 `output`으로 보존, 둘 다 있고 값이 정확히 같으면 `output` 하나로 축약, 다르면 `OUTPUT_ALIAS_CONFLICT`로 명시 오류. 출력 기본값 적용 **전**에 정규화하며 현재 importer의 truthy 우선순위로 충돌을 감추지 않는다. 서로 다른 원문을 무음 삭제하지 않는다. 출력 문자열의 대소문자를 임의로 바꾸거나 새 출력 종류를 만들지 않는다; 지표별 출력 검사는 U2/U4의 기존 의미를 따르고 미지원 출력은 `OUTPUT_UNSUPPORTED`.
- `timeframe_normalization`: 세 경로의 정본 이름은 `context`, `Nm`(양의 정수 분), `1d`, `1w`, **`1mo`**, `1y`. `context`는 **실행 base 주기**이며 1d 상수가 아니다. 조건·graph·watch_bot은 같은 이름을 전달하고 유효 scope의 context를 실제 실행 base에 해석한다. 분 접미사 `m`과 월 `mo`를 구별한다. 정본 이름은 대소문자 구분; `1M`을 신설하거나 소문자화해 `1m`으로 실행하지 않는다. 현 Rust/LEAN의 각기 다른 별칭 수용은 동일 정본 이름 사용을 증명한 것이 아니며 U1/U9에서 전달·해석을 맞춘다.
- `default_normalization`: metadata.description=`""`, author=`"user"`, tags=`[]`, category=`"custom"`, params=`{}`, indicators/candlesticks=`[]`; entry/trading.logic=`AND`, exit.logic=`OR`, conditions=`[]`; **빈 그룹은 false**. 필수 metadata.name·strategy.id를 임의로 파일명에서 채우지 않는다. 지표 params의 알고리즘 기본값은 U2/U4가 고정하며 U0에서 새 값을 만들지 않는다. 날짜·strategy.version·state 초기값은 자동 생성하지 않는다.
- `operator_normalization`: 앞뒤 공백 제거·소문자화 후 아래 표를 적용한다. schema enum은 정규화 후 값이다. between·rising·falling은 별칭 없이 그대로 지원한다(아래 「조건 표현력 5축」). scalar의 compare_operation 생략은 scalar가 있을 때만 `mul`; RHS의 직전·현재값 모두 같은 scalar 연산을 적용한다.
- `indicator_id_normalization`: max/max./highest→maximum, min/min./lowest→minimum. 다른 이름은 manifest 노출 목록과 실제 소비자의 allowlist로 검사한다. 지표 id의 `$param`은 치환 뒤 이 검사를 받는다.
- `alias_normalization`: 누락 alias만 정규화된 id와 선언 순서의 ordinal로 `{id}_{ordinal}` 생성(동일 id별 1부터). 명시 alias는 보존하고 생성 alias와의 충돌도 오류. legacy id 참조는 해당 id 선언이 유일할 때만 함께 고친다. 복수 선언 참조는 `REFERENCE_AMBIGUOUS`. 참조를 고치지 않고 alias만 바꾸는 왕복은 실패다.
- `param_resolution`: 정확히 `$p`/`$params.p` 전체 문자열만 참조. 이름은 `[A-Za-z_][A-Za-z0-9_]*`. 앞뒤 공백이 붙은 `$` 문자열·부분 문자열 보간은 허용하지 않는다. 정의 default보다 요청 override가 우선한다. raw YAML/saved ID/grid의 **최종 typed plan과 effective params**가 같아야 한다. schema의 allowed_locations에서만 dict/list 재귀 치환하며 metadata/ui/name/note·편집 정보는 비치환 원문 보존. expression은 기존 표현식 언어의 param 참조만 사용하며 문자열 템플릿 언어를 추가하지 않는다. scope enum/offset 같은 참조는 치환 뒤 해당 타입을 다시 검사한다. boolean·숫자·숫자 문자열은 자동 동치가 아니다. 미정의·null·NaN을 유효 숫자로 실행하지 않는다. `type: select`와 `options[{value,label}]`는 기존 선택 정의로 보존한다. label은 비실행 표시이며 선택 value·default·override는 문자열/숫자/boolean 등 실제 typed param 의미와 타입을 유지한다. select를 number로 강제 변환하지 않는다. **목록 밖 override는 기존 빌더→Rust 경로처럼 허용**한다(U4 원문 확인). options는 표시 선택지이며 타입 검사·소비자 지원 검사는 그대로 적용한다. 숫자 문자열/boolean을 number로 바꾸지 않는다.

| 정규 operator | 수용 별칭 | 실행 의미 |
|---|---|---|
| greater_than | greater_than, >, gt | lhs > rhs |
| less_than | less_than, <, lt | lhs < rhs |
| greater_equal | greater_equal, >=, gte | lhs >= rhs |
| less_equal | less_equal, <=, lte | lhs <= rhs |
| equal | equal, equals, == | `abs(lhs-rhs) < 1e-9` |
| not_equal | not_equal, != | 위 equal의 부정(유한·준비값 한정) |
| cross_above | cross_above, crosses_above, crossover, indicator_cross_above | 직전 lhs<=rhs 및 현재 lhs>rhs |
| cross_below | cross_below, crosses_below, crossunder, indicator_cross_below | 직전 lhs>=rhs 및 현재 lhs<rhs |
| breaks | breaks | 현 LEAN 분기의 lhs>rhs 의미. cross로 재해석 금지 |

예열/교차: 현재·직전 두 피연산자가 모두 유효해야 교차를 평가한다. 첫 유효 봉은 false이며 이전값을 0으로 만들어 교차하지 않는다. pattern은 LEAN 고정 규칙의 lookback·readiness·신호 부호가 같아야 한다. 부족한 예열을 더 잘라내어 일치시키지 않는다.

## 필드별 현재 상태

이 표는 선언뿐 아니라 실행 호출을 함께 읽은 상태다. `기본 지원`도 수치 동등성을 검증한 실적은 아니다.

| 필드 묶음 | 현재 WTS 코어 | 현재 Rust 재생 | 현재 LEAN | 근거 |
|---|---|---|---|---|
| version·metadata·id/category | 읽음, name/category 기본값 빈 문자열; 날짜 유실 | 같은 parser | name/id 필수, category custom; 미래 version도 숫자/점이면 수용 | C/W:R/parser.rs:18~67; C:P/kis_backtest/file/schema.py:16~36,138~175,321~345 |
| strategy.version/builder_mode/param_groups·ui | 일부 AST 보존; ui 유실 | 동일 | typed 모델에서 유실; graph raw 검사 별도 | C/W:R/parser.rs:39~67; C:P/kis_backtest/file/schema.py:136~166; C:F/lib/builder/yamlSerializer.ts:175~220,294~303 |
| indicators.id/alias/params/name/output | alias 누락=id; name/output 유실; 조건 output 역수집 | 동일 | alias 누락=id_ordinal; id param 미치환; name/output 읽음 | C:R/graph_runtime/model.rs:661~669,1226~1237; C/W:R/parser.rs:70~79; C:P/kis_backtest/file/schema.py:26~36,189~218; core/converters.py:107~113 |
| 조건 indicator_output/output | 직접 typed parser는 indicator_output 유실(기존 결함) | 동일; macd_bull_divergence_3m의 청산 bear가 value 기본 출력으로 유실 | 직접 typed parser도 유실, converter는 output or value. 빌더 importer는 별칭을 읽음(실행 경로와 구분) | U1/U2 수리; C/W:R/parser.rs:173~198; C:P/kis_backtest/file/schema.py:39~58; core/converters.py:388; C:F/lib/builder/yamlImporter.ts:544~577; C:P/templates_experimental/macd_bull_divergence_3m.kis.yaml:74~87; C:R/indicator_map.rs:478~490 |
| params select/options | params 객체 보존, default→override; options를 직접 계산하지 않는 것은 오계산 증거 아님 | 동일 | params dict 보존; 빌더 importer는 select를 number로 분류·options 유실(왕복 결함, U1/U4). Go/API는 type/default/options 읽고 전달 | C/W:R/parser.rs:52~54; C:R/graph_runtime/model.rs:526~545; C:P/kis_backtest/file/schema.py:159~162; C:F/lib/builder/yamlImporter.ts:159~171; W:G/strategies.go:183~223,408~417 |
| 주기 context/1mo·custom 보조 지표 | Rust context=base, 월=1mo | 동일 | generator는 1mo 사용; custom 보조 지표는 주 봉 계산에 묶여 아직 명시 거부하는 현재 가드(영구 제외 승인 아님) | U1/U9; C:R/graph_runtime/model.rs:216~227; C:P/kis_backtest/codegen/generator.py:317~319,344,368~385; C:F/types/builder.ts:108~122; yamlImporter.ts:477~501 |
| params·scope·state 초기값 | 일부 param 오류, interpreter 미정의 Null·비재귀 | raw API override 누락 | recursive resolver, id 치환 누락 | C:R/graph_runtime/interpreter.rs:183~194; backtest_api.rs:340,472; C:P/kis_backtest/core/param_resolver.py:64~87 |
| compare_to/value·operator | RHS compare_to 우선; 숫자 비교 7개, unknown=false | 동일 + legacy fallback | value 우선; equals 거부; between가 >로 떨어짐 | C:R/graph_runtime/model.rs:1111; interpreter.rs:1067~1087; strategy.rs:694~712; C:P/kis_backtest/core/converters.py:405~418; codegen/generator.py:3133~3144 |
| compare_scalar/operation | 필드 유실 | 필드 유실 | 일반 비교만 네 연산; 교차는 scalar 누락 | C/W:R/parser.rs:173~198; C:P/kis_backtest/codegen/generator.py:3071~3085,3120~3129,3233~3246 |
| OHLC·price/volume·session·fund/event | OHLC 지원; price/volume 불일치; session/fund/event 문법 있음 | fund snapshot 문법은 있으나 historical 원천 별도; live trigger 거부 | price/volume 읽음; session/fund는 generator alias 오류 | C:R/graph_runtime/model.rs:658,825~836; interpreter.rs:656~724; backtester/portfolio.rs:338~339,406; backtest_api.rs:168~170; C:P/kis_backtest/codegen/generator.py:709~735 |
| candlesticks·candlestick/signal | typed 선언·공용 조건 배선, 66종 지원(원본 57·별칭 6·프로젝트 3) | 동일; graph·실제 legacy 경로 지원 | registry 66종; scope 전달, 원본·별칭 클래스 및 프로젝트 사용자 지표 생성 | U10A~D; C/W:R/candlestick.rs 및 candlestick/{two_bar,three_bar,multi_bar}.rs; C:P/kis_backtest/core/converters.py; codegen/generator.py |
| trading/action/sizing·state/graph | stage 합성·graph 실행 있음 | graph→engine 직접 실행, live trigger는 거부; forming은 저장된 하위 행 집계 또는 노드 값 없음 | trading/graph/action/sizing raw 명시 거부, state 단독 typed 유실 | C:R/graph_runtime/model.rs:1014~1060,1356~1419,1962~2003; backtest_api.rs:335~352,881~886; C:P/lean_backend/service.py:340~363,783~789 |
| 일봉 이평 대상별 정책 | 400일 창 실제 적격 봉 수 | 양의 정수 사전 검증 + 확보 프리롤 봉 수 | 양의 정수 사전 검증 + 확보 프리롤 봉 수 | W:R/graph_runtime/model.rs:244~287; main.rs:708; watch_bot/decision.rs:232 |
| 기본 risk·position_sizing | 네 기본 risk·fixed_cash 읽음 | 동일 | 네 risk·fixed_cash 읽음; max_position_size 선언만, 소비 미확인 | C/W:R/parser.rs:202~243; C:R/graph_runtime/model.rs:608~631,1833; C:P/kis_backtest/file/schema.py:67~128; codegen/generator.py:3324~3365 |
| 확장 risk·watch_bot | 코어 AST 확장 risk/watch_bot 유실. job 정책은 별도 존재 | AST 유실, 워치봇 job과 연결 안 됨 | AST 유실; Go defaults 요약은 실행 증거 아님 | C/W:R/parser.rs:18~24,202~210; C:G/strategy_compat.go:282~305,379~405; W:R/watch_bot/evaluation.rs:1839~1966 |
| 해외 지수 Y/benchmark | cache Y 명시 오류; ndx benchmark 거부 | 월→Y 보조 함수만 있음; 일반 해외 aux loader 미배선 | beta/alpha base Y는 거부; 일반 self Y 전체 거부는 아님 | W:R/history_cache/mod.rs:101~105; ls_rest.rs:2153~2163; C:R/backtest_api.rs:895~965; series_fetch.rs:4412~4451; C:P/kis_backtest/codegen/generator.py:113~120,145~150 |

## 필드별 목표 처리

아래 각 행의 세 경로 처리가 정본이다. 비실행 필드와 실행 필드를 한 객체라는 이유로 같이 버리지 않는다. 사유 코드는 위 표의 문자열을 그대로 쓴다.

| 필드(또는 묶음)·의미 | WTS 코어 | Rust 재생 | LEAN | 담당·근거 |
|---|---|---|---|---|
| version: 문서 계약 1.2; legacy_normalization(1.0·1.1→1.2) | 지원(예정) | 지원(예정) | 지원(예정) | U1; C/W:R/parser.rs:19; C:P/kis_backtest/file/schema.py:321~345 |
| metadata.name/description/author/tags/created_at/updated_at 및 부가 key: 표시·작성 이력 | 비실행 보존 | 비실행 보존 | 비실행 보존 | U1; C/W:R/parser.rs:26~35; C:P/kis_backtest/file/schema.py:16~23; saver.py:64~72 |
| strategy.id: 안전 식별자 1~64자; category: 분류; strategy.version: 내부 버전 | 지원(예정); category/version 비실행 보존 | 동일 | 동일 | U1; C/W:R/parser.rs:41~45; C:P/kis_backtest/file/schema.py:138~175 |
| builder_mode: stage_builder/algorithm_graph 의미·진입점 선택 | 지원(예정) | 지원(예정) | 지원(예정): 단순 stage만; algorithm_graph=명시 거부(LEAN_GRAPH_UNSUPPORTED) | U1/U3/U7; C:R/graph_runtime/model.rs:1962~1979; C:F/lib/builder/yamlSerializer.ts:143~162 |
| param_groups(list id/title/description 또는 map title/description)·params의 title/label/description/runtime_input/group·options[].label: 편집 표시 | 비실행 보존 | 비실행 보존 | 비실행 보존 | U1; C/W:R/parser.rs:52; C:F/types/builder.ts:463~485 |
| params 이름/default/type(기존 select 포함)/min/max/step·options[].value: typed 입력 정의와 선택 default/override; label 비실행 표시, 목록 밖 override 허용(기존 빌더→Rust); 타입·소비자 검증 유지 | 지원(예정) | 지원(예정) | 지원(예정) | U1/U4; C:R/graph_runtime/model.rs:526~545; C:P/kis_backtest/core/param_resolver.py:64~87; W:G/strategies.go:183~223,408~417 |
| indicators.id/alias/params: 지표 계산과 참조; 일봉 기간 양의 정수 검증·확보 봉 수 판정 | 지원(예정) | 지원(예정) | 지원(예정) | U1/U2/U4; C:R/graph_runtime/model.rs:1213~1298; W:R/graph_runtime/model.rs:244~287 |
| indicators.name: 표시 이름 | 비실행 보존 | 비실행 보존 | 비실행 보존 | U1; C/W:R/parser.rs:70~79; C:P/kis_backtest/file/schema.py:30 |
| indicators.output, condition.output/compare_output 및 indicator_output_normalization: 다중 출력 선택; 조건 override > 해당 지표 기본 output > value | 지원(예정) | 지원(예정) | 지원(예정) | U1/U2; C:F/lib/builder/yamlImporter.ts:544~577; C:R/graph_runtime/model.rs:1234~1237; C:P/kis_backtest/file/schema.py:32,45~46 |
| indicators.benchmark_target: beta/alpha, auto 종목별 snapshot·명시 지수 | 지원(예정); ndx 명시 거부(SERIES_TARGET_UNSUPPORTED) | 동일 | 동일 | U9; C/W:R/parser.rs:79; C:R/graph_runtime/model.rs:300~316; C:P/kis_backtest/codegen/generator.py:101~150 |
| indicators[].series_target/series_timeframe 직접 필드: 현 YAML 선언 아님 | 명시 거부(UNKNOWN_EXECUTION_KEY) | 동일 | 동일 | U1/U9; C/W:R/parser.rs:70~79; C:P/kis_backtest/file/schema.py:26~36 |
| entry/exit.logic·conditions: AND/OR, 빈 그룹=false; stage 전체 경로 | 지원(예정) | 지원(예정) | 지원(예정) | U1/U2/U3; C/W:R/parser.rs:165~170; C:P/kis_backtest/core/schema.py:205~213 |
| 조건 indicator: alias/OHLC, price=close, volume=봉 거래량; change 예약어 신설 없음 | 지원(예정) | 지원(예정) | 지원(예정) | U2; C:R/graph_runtime/model.rs:658~669; C:P/kis_backtest/core/schema.py:67 |
| 조건 operator·compare_to/value: 정규화된 비교, RHS 한 개, alias 또는 typed 상수 | 지원(예정); between 지원(compare_low/compare_high) | 동일 | 동일 | U2; C:R/graph_runtime/model.rs:1111~1123; interpreter.rs:1067~1087; C:P/kis_backtest/core/converters.py:405~418 |
| 조건 compare_scalar/compare_operation: 단일 RHS(value 또는 compare_to)에 mul/div/add/sub, 일반·교차 동일; scalar만으로 RHS를 대신하지 않음; operation 단독·잘못된 연산 및 div=0 오류 | 지원(예정) | 지원(예정) | 지원(예정) | U2; C:P/kis_backtest/codegen/generator.py:3071~3085,3120~3129 |
| candlesticks[].id/alias, 조건 candlestick/signal: bullish>0/bearish<0/detected!=0; 기본 detected | **66종 지원** | **66종 지원** | **66종 생성 지원** | U10A~E/U31/U38; LEAN 17744(a2537513) 기본 설정. rising_three_methods·falling_three_methods는 모두 RiseFallThreeMethods의 ±1을 반환하며 조건 signal로 방향 선택. F07 fixture에서 신호·첫 준비 봉 및 묶음별 YAML 생성식 bool 대조; 실제 LEAN 엔진 실행은 별도 U11 |
| 조건 series_target/series_timeframe: self·타 종목·국내/해외 지수와 base/aux; context=실행 base, 월=1mo; 지표 scope 조건에서 역수집 | 지원(예정), 미지원 target/미확보 계열 명시 거부 | 동일 | 지원(예정): **완성봉 보조 계열의 등록 custom 지표도 계산하는 U9 구현 의무**. 구현·확정 전만 임시 명시 오류(INDICATOR_UNSUPPORTED); 아래 종결 조건 충족 뒤 수용 | U9; C:R/graph_runtime/model.rs:936~964,1288~1298; C:P/kis_backtest/codegen/generator.py:344~384 |
| candle_reference/candle_offset_bars: last_closed=최신 가시 확정봉, closed_offset=N개 이전 확정봉(N>=1); 형성봉은 별도 | 지원(예정): 실시간 forming 포함 | 저장된 하위 행으로 과거 forming 집계; 부재는 노드 값 없음+안내; closed 혼합 참조 허용 | 동일 | U9/U33; C:R/graph_runtime/interpreter.rs:727~744; backtest_api.rs:881~886; C:F/lib/builder/yamlSerializer.ts:332~334 |
| session.open/high/low/close/volume/value/turnover/change_pct: 선택 세션의 현재까지 누적, value/turnover=Σclose×volume 근사, change_pct=첫 시가 대비 | 지원(예정): 실시간 유지 | 지원(예정): 완성봉 누적만 | 지원(예정): 완성봉 누적만 | U5; C:R/graph_runtime/expression.rs:1051~1080; interpreter.rs:670~674; C:F/components/board/builder/editors/ConditionBuilder.tsx:110~116 |
| fund.*: 당시 가시성이 검증된 시점 snapshot만, 최신 fund를 과거로 복제 금지 | 지원(예정): 실시간 유지 | 명시 거부(HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE): 당시 snapshot 없으면; 완성봉 시점 증거 있을 때만 지원(예정) | 동일 | U5/U33; C:R/backtester/portfolio.rs:338~339,406; graph_runtime/interpreter.rs:659~669 |
| event.*·quote_tick/order_fill/position_closed: 실시간 원인·체결/종료 사건 | 지원(예정): 기존 실시간 유지 | 명시 거부(HISTORICAL_EVENT_UNSUPPORTED) | 동일 | U7/U33; C:R/graph_runtime/model.rs:18~38,841~861; backtest_api.rs:168~170 |
| trading·조건 action/sizing_basis/sizing_value: 진입 이후 scale_in/scale_out와 수량 변환 | 지원(예정) | 지원(예정): Rust 전용 | 명시 거부(LEAN_TRADING_UNSUPPORTED / LEAN_ACTION_SIZING_UNSUPPORTED) | U6/U32; C:R/graph_runtime/model.rs:972~1060,1356~1419; C:P/lean_backend/service.py:340~363 |
| position_sizing.basis/value/fixed_cash: 전략 기본 진입 크기, fixed_cash 최우선 | 지원(예정) | 지원(예정) | 지원(예정): 전략 기본값은 조건별 sizing 거부와 구분 | U8; C/W:R/parser.rs:214~233; C:P/kis_backtest/file/schema.py:67~82 |
| state.scope·variables.id/name/value_type/initial_value/scope: 실행 상태 초기화·저장 범위(1.2: scope는 per_symbol만, strategy는 STATE_SEMANTICS_UNRESOLVED) | 지원(예정) | 지원(예정) | 명시 거부(LEAN_STATE_UNSUPPORTED); 문서 로드/저장은 보존 | U1/U7; C/W:R/parser.rs:83~101; C:R/graph_runtime/model.rs:548~564 |
| graph.entry_trigger/entrypoints(id/trigger)·nodes(id/kind/data)·edges(source/target/branch): 실행 진입점·연결·분기 | 지원(예정) | 지원(예정): 완성봉/검증된 세션 경계만; live 사건 거부 | 명시 거부(LEAN_GRAPH_UNSUPPORTED); 아래 U3 표식만 지원(예정) | U3/U7; C/W:R/parser.rs:105~162; C:R/graph_runtime/model.rs:1581~1730 |
| graph node title/subtitle/description/position(x/y), edge id/label, ui.canvas(x/y/zoom/positions)·ui 부가 객체 | 비실행 보존(참조 ID는 삭제 금지) | 동일 | 동일(임의 graph 실행은 별도 거부) | U1; C/W:R/parser.rs:117~162; C:F/types/builder.ts:349~353,495~514 |
| risk.stop_loss/take_profit/break_even.enabled/percent/basis: 기본 위험 관리(기존 의미) | 지원(예정) | 지원(예정) | 지원(예정) | U8; C/W:R/parser.rs:202~243; C:R/graph_runtime/interpreter.rs:1384~1457 |
| risk.trailing_stop.enabled/percent(/basis 비실행): 1.2 보호 모듈 고점 추적 청산(「SPL 1.2」) | 지원(예정) | 지원(예정) | 신규 필드 없으면 지원(예정): S6(U11) 실제 LEAN 실행으로 같은 추적 증명, 못 하면 LEAN_RISK_POLICY_UNSUPPORTED | SPL S1/S3/S4a/S6 |
| risk.trailing_stop.bull_percent/activation_profit_pct, risk.profit_protect.enabled/activation_profit_pct/protect_profit_pct: 강세장 폭·작동 수익률·수익 보호(「SPL 1.2」) | 지원(예정) | 지원(예정) | 명시 거부(LEAN_PROTECT_LEDGER_UNSUPPORTED) | SPL S1/S3/S4a |
| risk.max_daily_buys_per_symbol: 종목별 하루 매수 횟수(「SPL 1.2」) | 지원(예정) | 지원(예정) | 명시 거부(LEAN_PROTECT_LEDGER_UNSUPPORTED) | SPL S1/S4a |
| risk.max_position_size: 0~1의 equity 비율 cap; 금액·현금·비율 sizing 이후 상한 | 지원(예정) | 지원(예정) | 지원(예정) | U8; C:P/kis_backtest/file/schema.py:102; core/converters.py:531; codegen/generator.py:3324~3365(현 미소비) |
| risk.time_stop.enabled/force_exit_at_hhmm: 선택 시장·세션 벽시각 강제 청산 | 지원(예정): job 정책과 연결 | 지원(예정): 같은 job 값·우선순위 | 명시 거부(LEAN_RISK_POLICY_UNSUPPORTED): U8 동일 결과 증명 후만 지원 | U8/U34; C:F/lib/builder/yamlSerializer.ts:264~269; W:R/watch_bot/evaluation.rs:1843~1850,1931~1966 |
| risk.entry_window.enabled/allow_entry_after_hhmm/allow_entry_before_hhmm/allow_overnight: 신규 진입창·익일 보유 | 지원(예정) | 지원(예정): 같은 job 값·우선순위 | 위와 동일 | U8/U34; C:F/lib/builder/yamlSerializer.ts:271~278; W:R/watch_bot/helpers.rs:119~142 |
| risk.adaptive_exit(1.1 키 전체): 1.2 삭제 | 명시 거부(RISK_LEGACY_KEY_REMOVED) | 동일 | 동일 | SPL S0; 1.1 근거 C:F/lib/builder/yamlSerializer.ts:279~285 |
| risk.regime_guard.enabled/bull_floor/regime_lookback/rsi_period/trend_period/bull_sell_fraction: 1.2 재정의 강세장 판정·일반 매도 비율(「SPL 1.2」); 옛 inhibit_exit_when_bull/overheat_rsi는 RISK_LEGACY_KEY_REMOVED | 지원(예정) | 지원(예정) | 명시 거부(LEAN_PROTECT_LEDGER_UNSUPPORTED) | SPL S1/S3/S4a; 1.1 근거 C:F/lib/builder/yamlSerializer.ts:286~292 |
| watch_bot.signal_timeframe/time_window의 네 시각·overnight 키/execution_costs의 commission_rate_pct/tax_rate_pct/slippage_rate_pct: job 기본 후보 | 지원(예정): 요청 job에 적용된 값 사용 | 지원(예정): 같은 effective policy 입력 | 지원(예정): 교집합; 미구현 활성 정책 명시 거부(LEAN_RISK_POLICY_UNSUPPORTED) | U1/U8; C:G/strategy_compat.go:87~104,282~305,379~405; W:R/watch_bot/model.rs:398~420 |
| watch_bot.note | 비실행 보존 | 비실행 보존 | 비실행 보존 | U1; C:G/strategy_compat.go:92,297 |
| 해외 지수 Y: 받은 월봉의 소비 합성(저장 승격 없음) | 지원(예정): 캐시 | 지원(예정): 일반 aux와 benchmark 둘 다 | 지원(예정): 일반 aux와 benchmark 둘 다 | U9/U35; W:R/history_cache/mod.rs:101~105; C:R/series_fetch.rs:4412~4451; C:P/kis_backtest/codegen/generator.py:113~120 |

## 그래프 data와 실행 정책의 세부 의미

schema의 node_data는 현재 모델·interpreter가 사용하는 필드를 명시한다. 알 수 없는 data key 또는 kind와 맞지 않는 key는 U7에서 `UNKNOWN_EXECUTION_KEY`; 미지원 expression·연결도 경로 포함 명시 오류다. 모든 graph data는 WTS/Rust 지원 예정(U7; 리스크 U8, 계열 U9), LEAN은 `LEAN_GRAPH_UNSUPPORTED`이며 U3 표식만 예외다.

| data 필드 묶음 | 의미·단위·기본값 | 근거 |
|---|---|---|
| trigger/open/close | 평가 원인, session_open/session_close 벽시각 override; 기본 bar_close; 역사 live-only 세 종류 거부 | C:R/graph_runtime/model.rs:18~38,1619~1633; interpreter.rs:1145~1170,1298~1342 |
| alias/indicator_id/params/output/benchmark_target/series_target/series_timeframe | 지표 참조·계열; output=value, target=self, timeframe=실행 base; params typed 검사 | C:R/graph_runtime/model.rs:233~252,1645~1673; interpreter.rs:314~335 |
| mode/expression/operator/compare_scalar/compare_operation/logic/condition_count | condition/expression/logic_group; 기존 식 문법; logic AND/OR; condition_count는 합성 그룹 개수(실행 의미 보존) | C:R/graph_runtime/model.rs:1676~1685; interpreter.rs:991~1064,1628~1664 |
| left/right의 type/value/price_field/indicator_alias/output/fundamental_field/session_field/event_field/series_target/series_timeframe | 양 피연산자·출력·scope. value typed 상수; price OHLC; 세션/fund/event 제한은 일반 조건과 동일. 출력 선택 key는 삭제하지 않음 | C:R/graph_runtime/model.rs:786~916,936~965,1111~1123; interpreter.rs:646~724,970~1054 |
| flow/position_states/position_state/bars | if/gate/parallel/merge/trading_window/cooldown/loop; position 상태 게이트; bars=진입 뒤 경과 봉수(폴링 횟수 아님) | C:R/graph_runtime/model.rs:1687~1697; interpreter.rs:1492~1531 |
| action/size_mode/size_value/sizing_basis/sizing_value | buy/sell/set_state/scale_in/scale_out; quantity=정수 주수, fraction=첫 진입 episode 수량 비율(0.3=30%), holding_fraction=현재 보유 비율, full=전체 | C:R/graph_runtime/model.rs:1014~1060,1699~1709; interpreter.rs:111~135,2033~2148 |
| state_action/variable/write_expression/write_mode/state | read/write, 변수 key·기존 표현식; stamp_once의 중복 갱신 억제; legacy state 문자열도 보존. scope·재시작 초기화/업데이트·액션 순서는 U7 F10에서 고정 전 추정 지원 금지 | C:R/graph_runtime/model.rs:1711~1729; interpreter.rs:1725~1748 |
| rule/anchor/max_bars/after/before | 위험 규칙; avg_entry/first_entry/episode_peak(peak 별칭) 기준가; max_bars는 보유 봉수 time_stop, after/before는 time_window_guard. YAML risk.time_stop의 HH:MM 강제청산과 별개 | C:R/graph_runtime/interpreter.rs:1355~1490 |

U3의 LEAN 수용 예외는 entry/exit만 있는 stage_builder가 저장한 **bar_close trigger node·entrypoints·빈 edges**로 한정한다. state/trading/action/sizing 또는 실행 그래프가 없고 동일 stage plan/신호/risk를 재구성할 수 있어야 한다. graph 전체를 UI라고 제거하지 않는다. marker를 지운 후 대조한 trace가 다르거나 알 수 없는 data가 있으면 `LEAN_GRAPH_UNSUPPORTED`. session 경계 trigger는 실제 선택 세션 달력 문맥을 재현할 수 있을 때 Rust만 실행하고 재현 불가 live 사건과 혼동하지 않는다.

조건 sizing_value는 fixed_quantity=주수, entry_quantity_pct/holding_quantity_pct/available_cash_pct=퍼센트(30=30%); graph size_value의 ratio(0.3=30%)와 구분한다. 전략 position_sizing의 fixed_cash는 금액, fixed_qty는 주수, equity_pct/cash_pct/risk_pct는 퍼센트다. strategy_default는 전략 기본 sizing에 따른다. fixed_quantity의 현 합성은 round 후 1주 이상이며 U6에서 action intent·현금 부족·scale 순서를 함께 고정한다. 참조 없는 sizing이나 알 수 없는 basis를 full로 조용히 바꾸지 않는다.

기본 risk percent는 퍼센트(5=5%). stop_loss basis는 entry_pct(기본: 기준 진입가 손실) 또는 equity_pct(현재 수량의 미실현 손실/총자본)이며 나머지 기본 risk에는 basis 실행 효과가 없다. take_profit은 기준가 상승, trailing_stop은 1.2부터 보호 모듈의 완성봉 종가 고점 추적 청산(「SPL 1.2」, 기존 그래프 risk 노드 `rule: trailing_stop`은 별개·기존 의미), break_even은 고점이 활성 percent를 넘은 뒤 기준가로 복귀한 청산이다. max_position_size는 **0~1 비율**(0.3=30%); percent 필드와 혼동하지 않는다.

U34 정책: **요청에 확정된 작업 정책이 우선**이고 YAML watch_bot/risk 값은 작업 기본값 후보로 사용한다. 누락과 false/0를 구분한다. U8은 같은 effective 정책 snapshot(값·출처·우선순위)을 WTS/Rust에 주입해야 한다. 시각은 선택 시장·세션 문맥; 진입창은 after<=현재<=before(끝점 포함), allow_overnight=false일 때 force_exit 시각 도달 조건을 적용한다. WTS의 보호 청산 처리와 일반 order decision, auto_sell·pending·자금/수량 게이트 순서를 함께 대조한다. 현 W 소스의 보호-only 경로에서는 protective reason이 FORCE_SELL보다 앞서며, 이를 모든 상황의 임의 전역 우선순위로 일반화하지 않는다. 근거: W:R/watch_bot/helpers.rs:119~142; decision.rs:96~162; evaluation.rs:1839~1966. (1.2: 최상위 adaptive_exit 삭제·regime_guard 재정의는 「SPL 1.2」가 우선한다. 아래 adaptive_guard 지표 이야기는 지표 계산에만 해당.) adaptive/regime의 현 runtime 지표 fallback 값도 W:R/watch_bot/helpers.rs:389~400의 12/1/20/14/10/40/2.5/4.5/72를 그대로 원문 대조하며 **이 값을 YAML risk 기본값으로 새로 선언하지 않는다**. 여러 위험 규칙의 동일 봉 충돌·YAML defaults 투영의 아직 미정인 부분은 U8 F12에서 정책 원문과 확정한다. 확정 전 `RISK_POLICY_UNRESOLVED`; LEAN 동등성 미증명 규칙은 `LEAN_RISK_POLICY_UNSUPPORTED`다. U0에서 실행 우선순위를 새로 설계하지 않는다.

### U7 상태 정본 (WTS c0fed090 원문 대조)

- node_data의 `x-kind-keys`가 kind별 키 표다. Rust parser/직접 model, Python file model, 빌더 normalization은 같은 표를 검사한다. `mode`의 trigger/indicator/action 값은 기존 빌더 저장본의 종류 표식으로 보존한다(실행 분기는 kind); `param_group`은 기존 Rust parser.validate_graph_nodes가 지표 노드의 param_groups 참조 검증에 읽는 키이므로 indicator에만 허용한다. 계산 params를 덮어쓰는 기능은 아니다.
- 캔들스틱 graph는 `indicator_id: candle_<정본 pattern id>` 지표 노드와 `left_type: indicator`, `left_indicator_alias`, `left_output: value`, `right_type: value`, `right_value: 0` 조건이다. bullish/ bearish/detected는 각각 greater_than/less_than/not_equal. 계산·예열은 U10 담당이며 U7은 새 패턴 실행기를 만들지 않는다. 미소비 `is_candlestick/candlestick_alias/candlestick_signal`은 생성하지 않는다.
- 사용자 상태는 WatchBotStockRuntime.graph_state의 종목별 map이다. scope 생략/per_symbol만 지원. `strategy` 공유 scope는 WTS에 저장소·종목 사이 갱신 순서·재시작 복원 규칙이 없어 `STATE_SEMANTICS_UNRESOLVED: strategy.state.scope` 또는 해당 변수 scope 경로로 시작 전 거부한다. **1.2부터 WTS live(빌더 가져오기·워치봇 저장/활성화)도 같은 거부**를 적용한다(이전 「live 유지」 폐지, SPL R2). 저장 칸은 (작업, 종목)이라 두 작업이 같은 종목에서 같은 변수 이름을 써도 섞이지 않는다.
- YAML 변수의 실행 key는 name이고 id는 편집 식별자다. 초기값 누락과 명시 null은 모두 미설정 Null이며 value_type과 무관하게 보존한다(옛 빌더의 number 초기값 null 포함). 비-null 초기값은 선언 타입 검사를 유지하고 초기값은 기존 key를 덮지 않는다. value_type은 초기 typed 입력 검사(U4)이며 갱신식을 해당 타입으로 강제 변환하지 않는다. WTS에는 갱신 후 타입 불변식이 없다. 빈/중복 name과 미지 value_type은 재생에서 STATE_SEMANTICS_UNRESOLVED. explicit typed null 초기값은 기존 U4 타입 검사 범위를 유지하며, stamp_once의 미기록 초기 상태는 initial_value 생략으로 표현한다.
- WTS 프로세스 재시작은 workspace의 종목 row를 역직렬화하여 복원한다. stop/start 또한 사용자 graph_state를 일괄 초기화하지 않는다. 사용자 변수의 세션/거래일 자동 reset은 원문에 없으며 재생에서도 추가하지 않는다. 새 재생 run은 새 종목 row에서 초기화한다. position의 내장 entry_time/가격/수량 초기화와 사용자 변수 생명주기를 구분한다.
- action ID 오름차순으로 set_state를 먼저 최대 8 pass 평가한다. 각 pass의 조건은 pass 시작 상태를 보고, write 값은 앞 action의 patch를 포함한다. action 아래 edges 저장 순서의 BFS로 state write를 수집하며 뒤 write가 같은 key를 덮는다. loop도 state 순회에서 따라가되 visited로 재방문 확장을 끝내며 risk 노드 뒤는 순회하지 않는다. 이 기존 순서를 새 topological 실행 의미로 바꾸지 않는다.
- 위 immediate patch 이후 buy/sell 조건을 평가한다. 주문 뒤 state patch는 체결 성공 시 내장 상태 동기화 후 적용한다. WTS는 매수 immediate 일반 patch를 candle health/실시간 가격 freshness 조건으로 보호한다(재생은 검증된 완성봉); 이 live 가드는 그대로다.
- state_action=write는 write_expression, read는 직접 쓰지 않는다. legacy state 문자열은 variable에 문자열을 쓰며 state_action=write가 있으면 write_expression이 우선한다. read와 legacy state가 함께 있으면 기존 legacy write가 실행된다. write_mode 생략과 `overwrite`(1.2, 같은 뜻)는 매 평가 쓰기, stamp_once는 null/미정의일 때만 쓰기이고 false/0/빈 문자열은 이미 기록된 값이다. 명시 null 쓰기가 stamp를 해제한다. 다른 명시 write_mode/state_action은 WTS에 별도 동작 정의가 없어 STATE_SEMANTICS_UNRESOLVED로 거부한다(1.2: 재생뿐 아니라 모든 경로).

원문: W:R/graph_runtime/model.rs collect_strategy_state_defaults; state.rs seed_graph_state_defaults/apply_graph_state_updates; interpreter.rs node_state_write_value/collect_action_state_updates/evaluate_graph_plan_with_prepared_cache_internal; watch_bot/model.rs graph_state; persistence.rs load_encoded_workspace_user_dir; manager_api.rs start_job; evaluation.rs immediate/post-fill 적용. F10은 초기 state→set_state→같은 봉 조건 분기→체결 후 patch, 다음 거래일 stamp 유지·row 저장/복원 및 WTS/재생 trace를 고정한다. LEAN U3 graph/state 거부는 유지한다.

## 봉·계열·해외 지수 Y

U33: **현재 forming과 과거 평가:** 현재 수신한 공급자 forming 값의 사용과 과거 각 시점의 forming 재생을 구별한다. 과거 forming은 그 시점까지 저장된 하위 주기 행이 있으면 그것으로 집계하고, 없으면 해당 노드만 값 없음(None/NaN)으로 두고 부재 횟수를 안내한다. 이전 closed 값이나 미래 최종값으로 대체하지 않고 실행 전체를 거부하지 않는다. 같은 계열의 forming/closed 참조를 함께 허용하며 참조 종류에 따라 값을 선택한다. 새 intrabar 복원기·스냅샷 저장 기능은 만들지 않는다. 표의 C2는 이 과거 forming 선택 규칙을 뜻한다. quote_tick·order_fill·position_closed/event.*는 과거 원천이 없으므로 시작 전 거부한다. fund는 당시 snapshot의 출처·가시 시각이 증명되지 않으면 시작 전 거부하며 WTS 실시간 기능은 유지한다. auxiliary 봉의 timestamp·offset·readiness를 맞추고 완성 시점 이전 값이나 최신 snapshot을 과거에 앞당겨 쓰지 않는다. 선택 세션과 시장 존·거래일 key·동일 OHLCV·비용·초기자본·정규화 params를 교차 대조 입력으로 고정한다. session 누적의 과거 교차값 복제 문제는 U5 F11에서 수리·고정하며 현 구현을 이미 동등하다고 기록하지 않는다.

대상별 일봉 이동평균 정책: 종류는 `sma, ema, dema, tema, hma, kama, alma, lwma, trima, t3, zlema, wma, frama, vidya`다. **백테스트 Rust/LEAN과 WTS 모두** 고정 240 상한 없이, 지표 유효 timeframe=1d인 이동평균의 최종 resolved(`$params.*` 치환·기본값 포함) period가 1 이상의 정수가 아니면 사전 거부한다. 실행 시에는 실제 확보 봉 수(백테스트는 동적 프리롤, WTS는 400일 창 적격 봉 수)보다 크면 「봉 부족(확보 N봉)」으로 판정한다. 15m base의 aux 1d=241·265도 기간 검증은 통과한다. 실제 예열·결손·coverage는 실행 입력 검사다.

**WTS 실행 정책 상세(U26/D38):** 지표 노드의 유효 timeframe이 `1d`이면 최종 override·기본값 해석 뒤 기간이 1 이상의 정수인지 저장/활성화·실행 전에 검사한다. 실행 전 실제 봉 수를 알 수 없는 저장 시점에는 원값을 보존하고 「실행 시 확보 봉 수로 판정」으로 안내한다. 실행 시에는 해당 계열의 400일 창이 실제로 준 적격 봉 수 N으로 판정한다. 형성 중·표시 전용 봉을 제외하고 세션·연속성 검사를 거친 수량을 사용하며, period>N이면 고정 상한 오류 대신 「봉 부족(확보 N봉)」으로 보류한다. N=0도 「봉 부족(확보 0봉)」이고 수량 좌표 미확인은 「확보 봉 수 미확인」으로 구분한다.

WTS F06의 기본 기간 265는 265봉 확보 시 수량 검사를 통과하고, override 266은 265봉 확보 시 보류한다. 15m base의 aux 1d도 그 보조 계열의 실제 봉 수로 검사한다. 15m 자체·주/月에는 이 일봉 수량 제한을 전파하지 않으며, 기간을 임의로 잘라 저장하지 않는다. 실제 예열·결손·coverage 검사는 그대로 유지한다. 워치봇(W)·빌더·Rust 실행의 검사를 제거하지 않고 기준을 실제 확보 봉 수로 맞춘다.

F06은 `F06-daily-ma-limit.backtest.kis.yaml`(241·265 수용, 0·음수·소수 거부)과 `F06-daily-ma-limit.wts.kis.yaml`(265/266 실제 봉 수)로 구분한다. F12는 `F12-risk-policy.backtest.json`과 `F12-risk-policy.wts.json`의 대상별 표시 reason 기대값을 선택하며, 방향·수량·시점·위험 오류 단언은 유지한다. manifest는 대상과 관계없이 전체 묶음을 해시한다.

`YEAR_SOURCE_UNVERIFIED`·`YEAR_MONTHS_INCOMPLETE` 등은 달력/coverage 전면 거부를 삭제하고, 공급자 Y 원문이 있으면 그대로 사용한다. 기존 허용된 해외 지수 월봉→Y 계산이 남는 경우 실제 중복 키/가격 파싱 같은 계산 의미 검증만 남기며 다른 정상 원문 봉 전체를 폐기하지 않는다. **합성 Y를 저장 봉으로 쌓지 않으며 일반 D→W/M/Y 합성 금지는 유지한다.** 함수 존재만으로 실제 auxiliary 지원을 주장하지 않는다. ndx 신규 공급자는 범위 밖이며 일반 target과 benchmark 각각 `SERIES_TARGET_UNSUPPORTED`다.

## 고정 비교 허용오차 — Astra §7.4

다음 표는 구현 비교 실행 **전에** manifest에도 고정한다. **결과를 본 뒤 넓혀 통과시키지 않는다.** 규칙 변경이 필요하면 기존 판정을 실패로 보존하고 별도 승인·새 버전으로 재검사한다.

| 비교 대상 | 고정 기준 |
|---|---|
| 필드·정규화 id·operator·param type·세션·주기·봉 timestamp·신호 boolean·action 순서·정수 수량·오류 종류 | 정확히 동일(허용오차 0) |
| 지표/OHLC·비율의 유한 실수 중간값 | `abs(a-b) <= 1e-9 + 1e-9 * max(abs(a),abs(b))` |
| 체결가·금액 | 동일 tick/통화 규칙 적용 후 최소 가격/통화 단위의 정수로 정확히 동일. 반올림 전 현금/fee/PnL 계산 진단은 절대 `1e-6` 이하, 상대허용 없음 |
| missing/NaN/미준비 | 상태와 시작·종료 봉이 정확히 동일. missing을 0으로 치환해 비교 금지 |
| equal 조건 실행 의미 | 현 Rust를 기준으로 `abs(lhs-rhs) < 1e-9`로 고정, 양쪽 동일 구현. 위 비교기의 rtol을 매매 조건에 적용하지 않음 |

수치가 오차 안이어도 bool·주문 intent가 다르면 실패다. 수익률/거래횟수 총계만 비교하지 않는다. 입력 봉→지표값→조건→action→상태/수량에서 처음 갈리는 시점을 남긴다. 첫 유효 봉·정확한 경계값 fixture가 필요하며 warmup을 임의로 잘라 일치시키지 않는다. 실주문 없이 동일 plan/interpreter와 mock action intent를 비교한다. LEAN 실제 실행은 U11의 승인된 격리 검사에서 수행하며 U0은 실행하지 않는다.

왕복 비교는 Rust typed AST·Python file model·빌더 import/export 각각의 load→save→load와 상호 경로를 포함한다. graph ID는 연결 동등성을 검사하며 무작정 삭제하지 않는다. 기본 검사에서는 timestamp 갱신을 끄고 실제 저장 갱신 검사에서는 updated_at만 정해진 정책에 따라 바꾼다(created_at 유지). raw export의 no-op 원문 전달은 별도다. F01~F14는 fixture **종류**이며 14건 실행 실적이 아니다. F01 YAML 한 개만 작성되었고 상태는 planned(왕복 실행 미실시), 나머지 내용은 담당 단위가 추가한다.

## 미확정 — 담당 단위에서 확정 전 명시 오류

| 항목 | 담당·종결 증거 | 확정 전 처리 |
|---|---|---|
| ~~between 두 경계 표현·포함 여부~~ | 확정(「조건 표현력 5축」 축2) | 해소: compare_low/compare_high, 양끝 포함 |
| 지표별 default/type/output·조건 output override 실제 배열 | U2/U4/F04; 기존 국소 수치 입력 재사용 | 미지원 종류/출력/타입 명시 오류; 이름 같음만으로 동일 판정 금지 |
| param scope 중첩·state 초기값 typed 해석·재시작 범위 | U4/U7/F03/F10; schema allowed_locations 안에서만 | PARAM_TYPE_MISMATCH/PARAM_REFERENCE_INVALID; 미정 state 실행 거부 |
| session의 직전 누적값·펀더멘털 당시 snapshot 가시성 | U5/F11 | 과거 원천 없으면 HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE; live 보존 |
| 확장 위험 관리 effective policy·겹친 청산 우선순위·LEAN 동등성 | U8/F12; 고정 W job 원문 대조. 1.2 보호 청산·강세장·하루 매수의 우선순위·의미는 「SPL 1.2」에서 고정(F15~F18) | RISK_POLICY_UNRESOLVED / LEAN_RISK_POLICY_UNSUPPORTED; 1.2 신규 의미의 LEAN은 LEAN_PROTECT_LEDGER_UNSUPPORTED |
| LEAN 완성봉 보조 계열 custom 지표 계산 | U9/F13 및 U11; 등록 지표를 해당 계열 확정봉으로 계산하고 timestamp·offset·readiness·출력/신호의 Rust 동일성을 증명한 뒤 임시 오류 종결 | 구현·확정 전 INDICATOR_UNSUPPORTED; 현재 generator 가드를 영구 지원 제외로 고정하지 않음 |
| 해외 Y 라벨·실제 두 계열 로더 연결 | U9/F13/F14; E-A 의미 그대로 | YEAR_MONTHS_DUPLICATE / YEAR_PRICE_INVALID / SERIES_INPUT_UNAVAILABLE |
| 캔들스틱 66종 고정 규칙·lookback | U10A~E/F07: 원본 57종·별칭 6종·프로젝트 3종 지원 | PATTERN_RULE_VERSION_UNPINNED 해소. U10E 구현 검증과 정식 검수는 구분; 실제 LEAN 엔진 검증은 U11 |

## SPL 1.2 — 보호 청산·종목별 하루 매수·전략 몫 장부 (SPL-S0, 2026-10-10)

정본 계획: `docs/jobs/todo/strategy-protect-ledger-plan-20261010.md` v4.1 §3·§4(S0), 검토 `split-review/astra-spl-plan-r1~r3.md`. 이 절은 목표 계약이며 S1(캔들 Rust)·S2(LEAN·빌더·Go)·S3(WTS 이식)·S4a/S4b(WTS 워치봇)·S6(대조) 구현·검수 전이다. 아래 원문 위치 약어: `W`=WTS `2f66f220`(split-wts 병합 예정), `C`=캔들 `6260a44a`; `R`·`G`·`F`는 위 「승인과 근거 표기」와 같다.

### 용어·범위

- **전략 몫** = (워치봇 작업, 종목) 장부(W:R/watch_bot/model.rs `strategy_qty`·`strategy_cost_amount`·`strategy_avg_entry_price` 등). 백테스트 Rust 재생은 (실행, 종목). 작업 = 전략 실행 단위이며 다른 작업의 같은 종목 장부와 섞이지 않는다.
- **보호 모듈** = 최상위 `risk.trailing_stop`·`risk.profit_protect`·`risk.regime_guard`를 처리하는 공용 함수(정본 S1 캔들 Rust, S3 가 WTS 로 같은 사본). 그래프 risk 노드(`rule: trailing_stop/break_even/…`)와 최상위 `stop_loss`·`take_profit`·`break_even`·`time_stop`은 기존 의미 그대로이며 보호 모듈이 아니다.
- 보호 상태는 `trailing_stop.enabled` 또는 `profit_protect.enabled`일 때만 유지한다(둘 다 꺼지면 아래 보호 필드는 없음/거짓). 강세장 판정은 `regime_guard.enabled`일 때만 계산한다.
- 기존 실시간 보호(WTS 보호 손절가·보호 익절가·강제 청산 시각·B2 증권사 스톱)와 기존 `strategy_peak_price`(실시간 현재가 고점, 그래프 `highest_since_entry`)는 변경하지 않는다. 보호 모듈은 이것들과 별도 필드를 쓴다.

### 1.1 문서 읽기 규칙

1. version `1.0`·`1.1`·누락 → 1.2 로 읽는다(`legacy_normalization`). 1.1 은 version 만 바꾼다. 저장은 1.2.
2. `legacy_risk_key_rejection`: `risk.adaptive_exit` → `risk.regime_guard.inhibit_exit_when_bull` → `risk.regime_guard.overheat_rsi` 순으로 첫 존재 경로를 `RISK_LEGACY_KEY_REMOVED`(enabled 값 무관). 자동 변환·삭제 없음.
3. 구조·타입 검사(schema 1.2) → 4. 교차 검사(`RISK_FIELD_INVALID`, `STATE_SEMANTICS_UNRESOLVED`) → 5. 경로별 수용 검사(LEAN 은 `LEAN_PROTECT_LEDGER_UNSUPPORTED`를 기존 LEAN 거부보다 먼저). 오류는 이 순서의 첫 오류 하나를 경로와 함께 낸다(단계 안 순서는 아래 「검사 순서·첫 오류」). schema 의 `if/then`(bull_percent↔regime_guard, 켜진 블록의 필수 필드)과 신규 필드의 타입·범위(`minimum` 등)는 교차 검사를 표현한 것이며 보고 코드·경로는 아래 표를 따른다. 거부 문서는 봉 루프에 들어가지 않는다.
4. `break_even`은 변환하지 않고 기존 의미. 1.1 의 `trailing_stop {enabled, percent}`는 그대로 1.2 보호 모듈 고점 추적 청산으로 읽는다(신규 필드 없음 → LEAN 거부 대상 아님).

### 검사 순서·첫 오류 (SPL-S0-F3)

Rust·Python·빌더는 한 문서에 오류가 여럿이어도 **같은 첫 오류 하나**(코드 + 경로)를 낸다. 단계는 아래 순서이며, 한 단계에서 오류가 나면 거기서 멈춘다.

1. version: 알 수 없는 version → 기존 `SCHEMA_VERSION_UNSUPPORTED`. `1.0`·`1.1`·누락은 1.2 로 읽는다.
2. 옛 risk 키 → `RISK_LEGACY_KEY_REMOVED`. 경로 순서는 위 2(`risk.adaptive_exit` → `risk.regime_guard.inhibit_exit_when_bull` → `risk.regime_guard.overheat_rsi`)를 따른다.
3. 기존 U1 정규화·구조 검사(`UNKNOWN_EXECUTION_KEY`·operator·param 등). 코드와 단계 안 순서는 기존 그대로이며, 이번에 바꾸지 않는다. 위험 블록 검사는 블록 순서 `stop_loss` → `take_profit` → `trailing_stop` → `break_even` → `time_stop` → `entry_window` → `profit_protect` → `regime_guard` 로 하며, 블록마다 먼저 매핑 여부(null 아닌 비매핑 → `EXECUTION_TYPE_MISMATCH: risk.<블록>: expected mapping`, SPL-S7b), 그다음 미지 키, 그다음 boolean 필드를 본다.
4. `RISK_FIELD_INVALID` — 아래 검사를 이 순서로 하고, 처음 실패한 경로를 낸다.
   0. 기존 수 필드(SPL-S7b): `stop_loss.percent` → `take_profit.percent` → `trailing_stop.percent` → `break_even.percent`(각 수 ≥ 0) → `max_position_size`(수 0~1). `basis`·`*_hhmm` 등 그 밖의 기존 필드 형식은 이 단계 대상이 아니다(기존 동작 유지).
   1. `trailing_stop.bull_percent` 타입·범위(수 ≥ 0)
   2. `trailing_stop.activation_profit_pct` 타입·범위(수 ≥ 0)
   3. `trailing_stop.bull_percent` 교차: 값이 있는데 `regime_guard.enabled` ≠ true
   4. `profit_protect.activation_profit_pct`: 켜졌는데 없음, 그다음 값이 있으면 수 > 0
   5. `profit_protect.protect_profit_pct`: 켜졌는데 없음, 그다음 값이 있으면 수 ≥ 0 이고 (activation 이 있으면) < activation
   6. `regime_guard.bull_floor`(수 0~100) → `regime_lookback` → `rsi_period` → `trend_period`(각 정수 ≥ 1): 필드마다 켜졌는데 없거나, 값이 있는데 범위 밖이면 실패
   7. `regime_guard.bull_sell_fraction`: 수, 0 < f ≤ 1
   8. `max_daily_buys_per_symbol`: 정수 ≥ 1
   - 값 검사는 블록의 `enabled` 와 무관하게 값이 있으면 한다. 누락 오류는 `enabled: true` 일 때만 낸다. `null` 은 누락이다.
   - 「수」 = 유한 실수, 불리언 제외. 「정수」 = 소수부가 0 인 수, 불리언 제외. `5` 와 `5.0` 은 모두 정수다(빌더 JS 가 둘을 구분할 수 없고, JCS 숫자 규칙과도 같다).
5. `STATE_SEMANTICS_UNRESOLVED`: `strategy.state.scope` → `strategy.state.variables[i].scope`(i 오름차순) → `strategy.graph.nodes[i].data.write_mode`(i 오름차순).
6. 경로별 수용: LEAN 은 `LEAN_PROTECT_LEDGER_UNSUPPORTED`(위 「LEAN」의 경로 순서)를 먼저 보고, 그다음 기존 LEAN 거부를 기존 순서로 본다. 다른 경로는 기존 수용 검사를 그대로 쓴다.

4·5 단계의 순서는 S2 구현(Python `kis_backtest/file/normalization.py` `validate_risk_fields`·`validate_state_semantics`, 빌더 `lib/builder/yamlNormalization.ts` `riskFieldError`·`stateSemanticsError`)과 같다. S1(Rust)은 이 순서를 따른다.

### 새 risk 필드

| 경로 | 타입·범위 | 의미 | 오류 |
|---|---|---|---|
| `risk.trailing_stop.percent` | 수 ≥ 0 | 추적 폭(%) | 타입·범위 → `RISK_FIELD_INVALID: risk.trailing_stop.percent`(기존 필드, 4단계 0 — SPL-S7b) |
| `risk.trailing_stop.bull_percent` | 수 ≥ 0, 선택 | 강세장 봉의 추적 폭 | 타입·범위, `regime_guard.enabled`≠true → `RISK_FIELD_INVALID: risk.trailing_stop.bull_percent` |
| `risk.trailing_stop.activation_profit_pct` | 수 ≥ 0, 선택 | 작동 수익률. 없으면 진입 뒤 첫 완성봉 처리부터 작동 | 타입·범위 → `RISK_FIELD_INVALID: risk.trailing_stop.activation_profit_pct` |
| `risk.profit_protect.{enabled, activation_profit_pct, protect_profit_pct}` | activation > 0, protect ≥ 0, 켜지면 둘 다 필수 | 수익 보호(체결가 보장 아님) | 타입·범위·protect ≥ activation → `RISK_FIELD_INVALID: risk.profit_protect.<필드>`(비교 위반은 `protect_profit_pct`); 누락 → `RISK_FIELD_INVALID: risk.profit_protect.<필드>` |
| `risk.regime_guard.{enabled, bull_floor, regime_lookback, rsi_period, trend_period, bull_sell_fraction?}` | floor 0~100, 세 기간 정수 ≥ 1, 0 < f ≤ 1. 켜지면 f 외 넷 필수, **기본값 없음** | 강세장 판정·일반 매도 비율 | 누락·타입·범위 → `RISK_FIELD_INVALID: risk.regime_guard.<필드>` |
| `risk.max_daily_buys_per_symbol` | 정수 ≥ 1, 생략 = 제한 없음 | 종목별 하루 매수 횟수 | 타입·범위 → `RISK_FIELD_INVALID: risk.max_daily_buys_per_symbol` |

WTS 작업 설정 `max_daily_entry_orders`(W:R/watch_bot/portfolio_risk.rs:360~409)는 삭제 대상이다(S4b). B2 `use_broker_stop` + `bull_sell_fraction` 결합은 작업 활성 저장·명시 시작·재시작 재검증에서 허용한다(B-OS2 N17).

### 평가 봉·완성 판정·보호 커서

**완성봉·보호 커서:** `Bar.state/settlement_at/current_bar`와 기본/보조계열·벤치마크 가시성은 위 표를 따른다. `Closed` 일괄 변경, 달력 미확인 오류·`i64::MAX` 대기로 자료를 막지 않는다. 보호 원장은 달력 expected 목록 대신 실제 수신 봉의 (라벨, 종료 시각)을 사용해 `apply_history`·`entry_cursor`·readiness를 구성한다. 마지막 수신 봉 종료 ≤ through로 readiness를 판단하고, 영속 커서는 마지막 처리 봉 라벨이라 재시작 뒤 다음 실제 봉부터 처리한다. 보유 변경 뒤 초기화도 같은 실제 봉 목록과 변경 시각을 사용하고 진입 전 봉을 보유 중 봉으로 처리하지 않는다. 수신한 거래량 0 봉을 「처리 봉 없음」으로 삭제하거나 건너뛰지 않는다. 미확보 구간이나 표시 추정값을 가격이 관측된 봉으로 보호 상태에 반영하지 않는다. 필요한 기준 가격 부재·실제 조회 실패 때는 커서를 보존하고 사실을 남긴다. 체결과 봉 종료가 같은 시각이면 봉 처리 뒤 체결 반영이며, 기존 사건 순서·중복 처리 방지·고점/래치·수량/손익 산식·실손실 방지는 유지한다.

- **운영자 보호 추적 재기준**(S4b, 작업 화면): 공급원이 끝내 줄 수 없는 구간만 운영자가 사유와 함께 커서를 확보 가능한 첫 봉 직전으로 옮긴다. 장부에 `{from_cursor_ts, to_cursor_ts, reason, operator, at}`을 남긴다. 고점·활성·L·래치는 그대로 두고 건너뛴 구간 봉은 처리하지 않는다.

### 사건 순서

체결(체결 시각)과 봉 완성(`settled_at`)을 시각순으로 적용한다. 주기마다 새 체결을 시각순으로 하나씩: **그 체결 시각 이전에 확정된 밀린 봉을 시각순 처리 → 그 체결 반영**을 체결마다 반복하고, 마지막에 남은 밀린 봉을 처리한다. 체결 시각 = 봉 확정 시각이면 봉 처리가 먼저이고 체결은 다음 봉 소속이다. 예: 체결 A → 봉 완성 → 추가 매수 B 이면 중간 봉은 B 이전 평단으로 평가. 백테스트 Rust 재생과 하네스 A 는 「봉 t 처리 → 봉 t 의 주문 → 봉 t 종가로 체결(시각 = 봉 t `settled_at`, 봉 t+1 소속)」로 같은 규칙이다.

**체결 시각 원천(SPL-S0-F5, 총괄 판정 2026-10-10):** ① 실시간 체결 통보에 실린 체결 시각을 우선한다. ② 개별 체결 시각이 없는 보충 체결(REST 주문 이력 `GatewayOrderHistoryOrder` 누적값 — 주문 날짜만 있음, W:R/watch_bot/gateway_types.rs:125~152; 토스는 REST 전용)은 **core 수신 시각**을 체결 시각으로 쓴다. 이것은 정밀도 저하다: 실제 체결이 더 앞선 봉 안이었어도 그 사이 완성봉은 체결 전 장부 상태로 처리된다. 진입 체결이면 보호 고점·활성 반영이 늦어지고(매도를 앞당기지 않음), 추가 매수면 그 사이 봉의 활성 판정이 이전 평단 기준이 되며, 매도면 그 사이 봉은 이전 수량으로 처리되지만 래치 집행 수량은 자기 대기 SELL 을 빼므로 추가 매도는 생기지 않는다. 새 필드·표시는 두지 않는다. ③ 백테스트 Rust 재생·하네스 A·B 의 가짜 증권사는 봉 종가 체결(시각 = 그 봉 `settled_at`)이라 해당 없다.

### 평단·매입원가 (S0 고정 a)

세 경로(WTS 장부·캔들 Rust 재생·하네스 A) 공통. 근거: W:R/watch_bot/ledger.rs:78~86(가상 체결 수수료 **반올림**), :103(매도 원가 `(avg×q).round()`), W:R/watch_bot/reconcile.rs:411~425(실체결은 증권사 보고 fee·tax 를 원가에 포함), C:R/backtester/portfolio.rs:76~83(KRW 수수료 **절사**, US 무절사)·:590~606(원가 = 체결금액+수수료, f64 누적)·`cost_basis_sold = position_cost × q/Q`(f64).

| 항목 | 규칙 |
|---|---|
| 장부 단위 | 통화 최소 장부 단위 정수: KRW 1원, USD 0.0001달러(W:R/watch_bot/market.rs:23~33 scale 1·10,000) |
| 매수 원가 | 체결금액(체결가×수량) + 매수 수수료 + 매수 시 세금(있을 때). **수수료 포함**(C2) |
| 수수료·세금 값 | 실제 증권사 체결 = 증권사 보고 금액 그대로. 엔진 계산(가상 실행·하네스 A 가짜 증권사·Rust 재생) = `floor(체결금액 × 요율)` — 장부 단위 **절사**, 수수료·세금 각각 |
| 남은 매입원가 C·수량 Q | 정수. 추가 매수: C ← C + 매수 원가, Q ← Q + q |
| 부분 매도 q 주 | 빼는 원가 = `round_half_up(C × q / Q)`(정수 유리수 계산, .5 올림), C ← C − 그 값. 매도 수수료·세금은 실현손익에만 |
| 평단 | **표시 통화** 실수 = C / (Q × scale)(KRW scale 1 → C/Q, §7.4 유한 실수 허용오차). Q = 0 이면 없음. 수량 0 때 초기화 범위는 아래 「수량 0 초기화·래치 종결」 |
| 체결가 | 이 규칙 밖(슬리피지·틱 모델은 경로별 기존 그대로). F15~F17 은 슬리피지 0·체결가 = 종가 |

### 가격 단위·경계 변환 (S0 고정 a 보충, SPL-S0-F1)

보호 모듈은 한 단위 방식만 쓴다: **가격은 표시 통화, 금액은 장부 정수.**

| 값 | 단위 |
|---|---|
| `BarInput.close`, `on_fill` 의 `fill_price`, `peak`(protect_peak), `trail_line`, `protect_line`, `exit_level` L, 평단, 강세장 EMA, 하네스 A 추적의 `close`·`protect.*` 가격·`after.avg`·`after.protect_peak` | **표시 통화 실수**(KRW 원, USD 달러) |
| C(남은 매입원가), 체결금액, 수수료·세금, 실현손익, 하네스 A 추적의 `after.cost` | **장부 단위 정수**(KRW 1원, USD 0.0001달러) |
| scale | KRW 1, USD 10,000(W:R/watch_bot/market.rs:23~33) |

- 장부 → 표시: 평단 = C / (Q × scale). WTS 기존 `strategy_avg_entry_price = to_display(C) / Q`(W:R/watch_bot/reconcile.rs:426~427, W:R/watch_bot/ledger.rs:85~86, `to_display(v) = v / scale`, W:R/watch_bot/market.rs:46~48)와 같은 값이다.
- 표시 → 장부(체결): 장부 체결가 = `to_ledger(체결가)` = round(체결가 × scale)(W:R/watch_bot/market.rs:39~44), 체결금액 = 장부 체결가 × q(정수), 엔진 계산 수수료·세금 = floor(체결금액 × 요율)(장부 단위 절사 → USD 는 0.0001달러 미만 절사). 보호 모듈에 넘기는 `fill_price` = `to_display(장부 체결가)`.
  - WTS: 실체결 `fill.price` 는 이미 장부 단위(W:R/watch_bot/reconcile.rs:411~413) → `fill_price = to_display(fill.price)`. 봉 종가는 표시 통화 그대로 `close`.
  - 캔들 Rust 재생: 기존 체결가·`position_cost` 는 표시 통화 f64(C:R/backtester/portfolio.rs:592~606, :684 `cost_basis_sold`). S1 은 C 를 위 규칙의 장부 정수로 쌓고, 보호 모듈에는 `to_display(to_ledger(체결가))` 와 표시 통화 종가를 넘긴다(두 경로가 같은 반올림 체결가를 쓰게 함).
- 비교는 항상 표시 통화끼리다: `protect_peak ≥ 평단×(1+a/100)`, `close ≤ L`. 장부 단위 값(C, C/Q)을 가격과 직접 비교하지 않는다. 반환·추적에서 가격을 장부 단위로 되돌리지 않는다.
- 예(USD, 수수료 0): $100 × 10주 매수 → 장부 체결가 1,000,000, C = 10,000,000, Q = 10, 평단 = 10,000,000 / (10 × 10,000) = **$100**. 활성 +10% 기준 = **$110**(동치 장부값 1,100,000/주). 종가 $111 ≥ $110 → 활성. `C/Q = 1,000,000` 을 가격으로 쓰지 않는다. 수수료 절사 예: 요율 0.00025, $100.1234 × 3주 → 체결금액 3,003,702, 수수료 floor(750.9255) = 750(= $0.0750).
- F15~F17 은 전부 KRW(scale 1)라 표시 = 장부이며 기대값은 이 절로 바뀌지 않는다.

### 보호 고점·활성·청산선 L·래치

완성봉 t 처리(전략 몫 수량 > 0 일 때)는 다음 순서다. 평단은 봉 t 처리 시점(봉 t 소속 체결 반영 전) 값.

1. `protect_peak` ← max(protect_peak, close_t). 진입 체결 때 `protect_peak` = 진입 체결가(그 체결이 속한 봉의 처리부터 종가 반영). 추가 매수 체결가는 고점에 넣지 않는다. 부분 매도 뒤 유지.
2. `trail_armed`(해제 없음): activation 없으면 참, 있으면 protect_peak ≥ 평단×(1+a/100) 을 처음 만족한 봉에서 참.
3. `protect_armed`(해제 없음): protect_peak ≥ 평단×(1+activation/100) 을 처음 만족한 봉에서 참, 그 순간 `protect_line` = 그 시점 평단×(1+protect/100) **고정**(이후 추가 매수로 평단이 바뀌어도 불변, C3).
4. `trail_line_t` = protect_peak×(1−w_t/100), w_t = (강세장_t 이고 bull_percent 있음) ? bull_percent : percent. trail_armed 일 때만.
5. `exit_level` L: 이전 L(없으면 −∞)에서 시작해 trail_line_t → protect_line(활성인 것만) 순서로 **엄격히 큰 값만** L 을 올린다. `exit_level_source` = 마지막으로 L 을 올린 선(`TRAIL`|`PROTECT`), 동률이면 이전 출처 유지. **L 은 어떤 사건에도 내려가지 않는다**(강세장 폭 확대·추가 매수 포함, 수량 0 초기화에서만 없어짐).
6. L 이 있고 close_t ≤ L 이면 `protect_exit_latched` = 참, 사유 = 출처 TRAIL→`PROTECT_TRAIL`, PROTECT→`PROTECT_PROFIT`, 래치 봉 시각 기록. 래치는 **전략 몫 수량 0 이고 이 전략 몫의 미체결·결과 불명 intent 가 없을 때까지** 유지(가격 반등·수량 0 초기화로 해제 안 함, 해제는 아래 「수량 0 초기화·래치 종결」의 `settle_latch` 만). 강세장 비율·`auto_sell`(C6)과 무관하게 남은 전량.

영속 필드(전략 몫): `protect_cursor_ts`·`protect_gap`·`protect_peak`·`trail_armed`·`protect_armed`·`protect_line`·`exit_level`·`exit_level_source`·`protect_exit_latched`(+사유·래치 봉 시각). 수량 0 때 무엇을 지우는지는 아래 절.

래치 집행(WTS, S4a): ① 최초 = 래치를 만든 같은 주기의 본 평가 패스에서 다른 판단보다 먼저 SELL(신호 라벨 = 사유, 봉 시각 = 래치 봉). ② 이후 주기 = 선행 보호 패스(`protection_only`)에서도 후보. ③ 수량 = 전략 몫 수량 − **이 전략의 그 종목 대기 SELL 수량**(작업 intent 에서 방향별 계산); 대기 BUY 가 있으면 기다림. ④ 중복 방지 = 이 전략 몫의 보호 SELL intent 가 미종료면 새로 내지 않고, 종료(일부 체결·취소·거절·만료)면 남은 수량으로 다시 냄(`행동:봉시각` 키 대신). ⑤ 현재가 신선성은 기존 보호 패스 조건, 전송 직전 재검사(W:R/watch_bot/evaluation.rs:3052) 대상에 `PROTECT_TRAIL`·`PROTECT_PROFIT` 추가. B2 스톱이 걸려 있으면 모든 SELL 은 스톱 **취소 확인 뒤에만** 전송(실패·불명이면 참조 유지·SELL 보류·다음 주기 재시도). 확정 계좌 불일치 종목은 래치 집행도 보류(아래 「계좌 불일치」, 증권사 스톱 유지).

### 수량 0 초기화·래치 종결 (SPL-S0-F1)

두 동작을 분리한다.

- **수량 0 초기화**(포지션·원가): 전략 몫 수량을 0 으로 만드는 체결 반영(`on_fill` 의 `qty_after = 0`)에서 C = 0·평단 없음, `protect_gap`·`protect_peak`·`trail_armed`·`protect_armed`·`protect_line`·`exit_level`·`exit_level_source` 를 지운다. `protect_cursor_ts` 와 **래치 3필드(`protect_exit_latched`·사유·래치 봉 시각)는 지우지 않는다.**
- **래치 종결**: 래치 3필드는 「전략 몫 수량 = 0 **그리고** 이 전략 몫의 미해결 intent 수 = 0」일 때만 `settle_latch` 가 지운다. 미해결 intent = 이 전략 몫(작업, 종목)의 미종료(접수 대기·접수·부분 체결 미종료) intent + 결과 불명 intent, 방향(BUY/SELL) 무관. **이 수를 세어 넘기는 것은 호출자 책임**이며, 호출자는 이 전략 몫의 체결 반영 뒤와 intent 종료(전량 체결·취소·거절·만료·결과 확정) 뒤마다 `settle_latch` 를 부른다(그 갱신과 같은 영속 단위). 보호 모듈은 intent 를 직접 보지 않는다.
- **체결이 아닌 수량 변경**(SPL-S0-F6, S4a 검수 N1): 운영자 소유 승인·조정(W:R/watch_bot/ownership.rs:1630 `admit_ownership_symbol`)처럼 `on_fill` 없이 전략 몫 수량이 바뀌는 경우도 같은 규칙을 따른다.
  - 수량이 0 이 되면 위 「수량 0 초기화」(원가·보호 위치 필드)를 적용한다. 래치 3필드는 `settle_latch` 종결 조건대로 처리한다.
  - 0 → 양수가 되거나, 체결 없이 생겨 보호 상태가 없는 보유는 **그 시점부터 새로 추적**한다. 커서 = 그 시점 달력상 마지막 완성 기대 칸 라벨, `protect_peak` = 그 칸 종가(거래 없음 칸이면 그 앞 마지막 거래 봉 종가, 얻지 못하면 누락 보류), `trail_armed`·`protect_armed` = 거짓, `protect_line`·L 은 없음. 평단은 장부 C/Q 그대로다. 과거 봉을 소급 처리하지 않는다 — 매수 전 고점이 들어가 매도를 앞당기는 일을 막기 위함이다.
  - 양수 → 다른 양수 조정(0 을 거치지 않음)은 보호 상태(커서·`protect_peak`·`trail_armed`·`protect_armed`·`protect_line`·L·출처·래치 3필드)를 그대로 둔다 — 체결 가격이 없으므로 `protect_peak` 도 갱신하지 않으며, 평단은 기존 소유 조정 규칙대로 장부 C/Q 를 따른다(총괄 판정 2026-10-10).
- **래치 중 매수 금지**(총괄 판정 2026-10-10, SPL-S0-F1 Q-F1-2): 래치가 켜진 동안(수량과 무관, `settle_latch` 해제 전까지) 그 전략 몫의 새 BUY 주문(진입·scale_in 모두)은 제출하지 않는다 — 매수 신호는 기록하되 주문 없음이며, 제출하지 않았으므로 하루 매수 예약·확정도 생기지 않는다. 래치 이전에 이미 제출된 BUY 는 기존 규칙대로 결과를 기다린 뒤(래치 집행 ③ 대기 BUY) 체결된 남은 수량을 보호 SELL 한다.
- 계약 대조(같은 `latched = true, Q = 0`):
  - **(가) 미해결 intent ≥ 1**(예: 보호 SELL 결과 불명, 래치 이전에 제출된 대기 BUY): 수량 0 초기화는 적용(C·평단·peak·활성·선·L 없음), 래치·사유·래치 봉 시각은 **유지**. Q = 0 이라 `on_bar` 는 상태를 바꾸지 않는다. 이후 지연 체결·대사로 Q > 0 이 되면(그 BUY 반영 = 진입 체결, peak = 체결가) 래치가 남아 있으므로 래치 집행 규칙(③ 수량·④ 중복 방지)으로 그 수량 전부를 보호 SELL 한다. 해제는 다시 (나)가 될 때.
  - **(나) 미해결 intent = 0**: `settle_latch` 가 래치 3필드를 지운다. 다음 진입은 새 보유이며 보호 상태는 처음부터다.
  - 래치가 없거나 Q > 0 이면 `settle_latch` 는 아무것도 바꾸지 않는다.
- Rust 재생·하네스 A 는 즉시 전량 체결이라 체결 반영 뒤 미해결 intent 가 항상 0 → 수량 0 이 되는 체결과 같은 시점에 (나)로 종결된다(F15~F17 기대값 불변). (가)의 실제 생명주기는 하네스 B(S4a)가 확인한다.

### 계좌 불일치 (계획 §3.6, C8)

① 불일치 확정 조건은 기존 그대로다 — 같은 계좌 범위 작업 소유 합계 > 증권사 잔고(부족)인 종목에서 서로 다른 폴링 관측 2회·확인 창·체결/대사 안정 뒤 `confirmed`(W:R/watch_bot/ownership.rs:1213~1292); 판정 알고리즘·설정을 바꾸지 않는다. ② 확정된 종목은 **그 작업·그 종목의 신규 자동 주문 전부** — BUY(진입·scale_in), SELL(사유 무관), 보호 청산 래치 집행 — 를 보류하고 사유를 표시한다(래치·신호·보호 상태는 유지, 이미 걸린 B2 증권사 스톱은 그대로). ③ 같은 작업의 **다른 종목은 계속** 판단·주문한다(지금은 `confirmed_ownership_mismatch` 가 작업 안 어느 종목이든 확정이면 작업 전체 신규 BUY 를 막고 SELL 은 막지 않음, W:R/watch_bot/ownership.rs:1380~1386·W:R/watch_bot/evaluation.rs:2035~2050 — S4a 가 종목 단위로 바꾼다). ④ 계좌 범위 불명/불일치(provider·profile·account scope)의 기존 BUY·SELL 전체 차단(W:R/watch_bot/evaluation.rs:2409~2420)은 그대로 유지한다. ⑤ 잔고가 다시 맞으면(부족 해소 → 기존 `clear` 전이, W:R/watch_bot/ownership.rs:1288~1292) 보류는 기존처럼 자동 해제된다. ⑥ 부족분을 특정 전략 몫에 떠넘기지 않는다(장부 수량을 잔고에 맞춰 깎거나 배분하지 않음, 공동 보유면 기존 `allocation_ambiguous`); 장부 합보다 많은 증권사 잔고는 불일치가 아니며 「수동 보유」로 표시만 하고 어느 전략 몫에도 넣지 않는다. 하네스 B 의 「계좌 불일치」 기대값은 이 ①~⑥ 이다.

### 강세장 판정·예열 (S0 고정 b)

원문: C/W:R/indicators.rs:50~63(EMA), :66~102(RSI Wilder), :1155~1174(`rolling_rsi_extreme`), :1176~1193(`rsi_regime_bull`), :1511~1527(adaptive bull_mode). 1.2 강세장은 adaptive bull_mode 식에서 **고가 창(lookback·offset) 준비 조건만 뺀** 새 공용 함수이며 지표 쪽은 변경하지 않는다.

| 항목 | 고정값(0부터 센 봉 번호 i, 신호 주기 완성봉 종가 계열) |
|---|---|
| 입력 계열 | 공급된 완성봉 종가 계열의 첫 봉부터(포지션·진입과 무관, 형성봉 제외). 재귀 계산이라 값은 계열 시작점에 의존 — 교차 대조는 같은 봉 계열을 준다 |
| EMA(T) | 첫 유효 i = T−1, 시드 = 처음 T 종가 SMA, 이후 k = 2/(T+1), EMA_i = close_i·k + EMA_{i−1}·(1−k) |
| RSI(p) | 첫 유효 i = p. 처음 p 개 차이로 평균(d ≥ 0 → 이익, d < 0 → 손실), 이후 Wilder: avg = (avg·(p−1)+값)/p. avg_loss = 0 이면 100(평평한 계열도 100) |
| 최근 L 봉 RSI 최저 | 첫 유효 i = p+L−1(창 안 RSI 전부 유효) |
| 준비 | i ≥ max(p+L−1, T−1). 예열 봉 수 = max(p+L−1, T−1), 첫 준비 봉(1부터) = max(p+L, T) |
| 강세장_i | 준비 && min(RSI[i−L+1..i]) ≥ bull_floor && close_i ≥ EMA_i. 미준비 = 강세장 아님 |
| 예 | p=2, L=2, T=3 → 첫 준비 i=3(F15·F17). p=14, L=10, T=20(adaptive fallback 값) → i=23 |

### 같은 봉 우선순위·강세장 비율 매도

① 기존 우선 청산(WTS 실시간 보호 손절가·보호 익절가, 강제 청산 시각 = `risk.time_stop.force_exit_at_hhmm`(기존 작업 정책 투영) — 사유 `FORCE_SELL`) ② 보호 청산 래치 ③ 전량 위험 청산: `stop_loss`(사유 `STOP_LOSS`)·`break_even`(사유 `BREAK_EVEN`)·`trailing_stop`(사유 `TRAILING_STOP`)·`time_stop` = 그래프 risk 규칙 `rule: time_stop` 의 보유 봉 수 `max_bars`(사유 `TIME_STOP`)·`time_window_guard`(사유 `TIME_WINDOW_GUARD`)(전량, 기존 auto_sell 의미; 총괄 판정 2026-12-13 #129 N1 B2) ④ 일반 매도(`take_profit`·exit 조건·그래프 SELL·trading scale_out — `take_profit` 은 방어·강제 청산이 아닌 전략 익절 신호이므로 ④ 유지). 한 봉에서 앞 순위가 주문을 내면 뒤 순위는 그 봉에서 주문하지 않는다(신호 기록은 남김). 그래프 risk 노드는 SELL 의 **직접 입력 간선**(`branch: true`)이고 그 술어가 참일 때만 ③이며, risk 노드 → 논리 노드 → SELL 처럼 중간 노드를 거친 배선은 ④ 일반 매도다(SPL-S7b 총괄 판정, 동작 변경 없음 — C:R/graph_runtime/interpreter.rs `risk_reasons` 분류). `risk.time_stop` 의 HH:MM 강제 청산은 ①이지 ③이 아니다 — 같은 봉에서 래치와 겹치면 사유는 `FORCE_SELL` 이다(수량은 둘 다 전량)(총괄 판정 2026-10-10, S1 검수 N3). WTS 실시간 보호 손절가·보호 익절가는 하네스 A 대상이 아니고, F15~F17 에는 ① 사례가 없다.

강세장_t 이고 `bull_sell_fraction` = f 이면 ④ 일반 매도 수량 = **min(원래 일반 매도 수량, max(1, floor(f × 남은)))**. 원래 일반 매도 수량은 그 매도가 강세장이 아닐 때 낼 수량(남은 이하)이다: exit 조건·take_profit = 남은 전량, trading scale_out·그래프 SELL = 자기 수량. 따라서 비율은 매도를 줄이기만 하고 늘리지 않는다(총괄 판정 2026-10-10, SPL-S0 Q2). ①~③(`break_even`·`trailing_stop`·`time_window_guard` 포함 — 총괄 판정 2026-10-10 S1 검수 N4, 2026-12-13 #129 N1 B2)·보호 청산에는 적용하지 않는다(C9). 기존 B2 스톱을 취소한 매도가 종결되면 증권사 체결 내역·작업 소유 원장·계좌 잔고로 잔량을 확인한다. 남은 보유량이 확인되면 원래 조건가·지정가·거래소를 유지해 그 수량으로 재부착한다. 잔량 미확인이나 재부착 실패는 손절 미부착 상태로 표시하고 신규 진입을 막는다.

### 종목별 하루 매수 횟수

- 뜻: (작업, 종목)의 **거래일**에 귀속되는, 체결이 1주 이상 난 매수 주문 수(진입·scale_in 모두). 거래일은 시장 존 날짜 라벨이며 UTC 자정 날짜 표현을 현지 절대 시각으로 변환해 전날로 밀지 않는다. 시계형 리스크는 같은 사용 가능 시각을 받고 기존 일일 매수/리스크 정책은 유지한다. Rust 재생·하네스 A의 제출 시각 = 그 봉 `settled_at`.
- 판정: 그 (작업, 종목, 오늘)의 confirmed + reserved < 한도일 때만 매수 제출. 아니면 주문 없음(`DAILY_BUY_LIMIT`). 보호 청산 래치가 켜진 전략 몫은 한도와 무관하게 매수를 제출하지 않으며(위 「래치 중 매수 금지」) 이 미제출은 예약·확정 어느 쪽에도 세지 않는다.
- 저장(S4a): 영속 intent 에 `buy_slot {date, state: reserved|confirmed|released}`, 종목 런타임에 당일 집계 칸 `daily_buys {date, confirmed_ids, reserved_ids}`(당일 + 미해결 예약만; 날이 바뀌면 확정분 비우고 이전 날 미해결 예약은 해결까지 유지). 이력 압축(완료 300건, W:R/watch_bot/ownership.rs:2067)과 무관.
- 전이: 증권사 **접수 성공** = reserved(전송 실패·접수 거절 응답 = 즉시 released). **첫 체결 증가**(체결 통보·폴링 대사, 기존 누적 수량 증분 경로) = confirmed — intent 단위라 분할 체결·중복 통보·재생·재시작에서 다시 세지 않음. 첫 체결 뒤 취소돼도 confirmed. 접수 뒤 released 는 아래 표의 「0체결 종료」증거가 있을 때만. 결과 불명·확인 경로 없음·게이트웨이 `stale: true` 응답 = 반환 안 함. 가상 실행 = 즉시 confirmed. Rust 재생·하네스 A = 매수 주문 = 즉시 전량 체결 = confirmed.
- 국장 주문 이력 조회 종료일은 UTC 가 아니라 시장 날짜(W:R/watch_bot/evaluation.rs:497~500 수정 대상, NXT 오전 포함).

### 증권사별 반환 증거 대응표 (S0 고정 d)

core 는 정규화된 `GatewayOrderHistoryOrder{order_no, stock_code, order_qty, filled_qty, unfilled_qty, order_date, cancelled, status}`(W:R/watch_bot/gateway_types.rs:125~152)만 받는다. 아래 「반환」 조건은 intent 의 증권사 주문번호와 `order_no` 가 같은 행에만 적용하며, 조건이 아니면 예약 유지다. 증권사 조회 기능 신설·정규화 확장은 하지 않는다.

| 경로 | 조회·정규화 원문 | core 가 보는 값 | 반환(0체결 종료) 조건 | 예약 유지 |
|---|---|---|---|---|
| 한투 국내 | `/api/domestic-stock/order/history?date_from&date_to` → inquire-daily-ccld `TTTC8001R`, CCLD_DVSN `00`(W:G/broker_kis.go:125~170) → `normalizedOrderHistory`(W:G/kis_normalize.go:479~571) | `filled_qty`=tot_ccld_qty, `unfilled_qty`=rmn_qty, `cancelled`=cncl_yn=="Y", `status`=`orderHistoryStatus`: cancelled·partial_cancelled·filled·partial·pending·submitted(:553~575) | `status == "cancelled"` && `filled_qty == 0`(status "cancelled"는 체결>0·잔량 0 도 포함하므로 filled_qty 검사 필수) | 거절·만료 상태 표현 없음 → 유지. **미확인**: 취소 표시(cncl_yn)가 원주문 행에 남는지 별도 취소 행(orgn_odno 연결)에만 남는지 — 확인 전에는 원주문 행 기준만 인정 |
| 한투 해외 | `/api/overseas-stock/account/inquire-ccnl`(`TTTS3035R`) → core 직접 정규화(W:R/watch_bot/gateway.rs:349~404) | `filled_qty`=ft_ccld_qty, `unfilled_qty`=nccs_qty, `status`=prcs_stat_name 원문, `cancelled`=status 에 「취소」 또는 cancel 포함 | `cancelled` && `filled_qty == 0` | 거부·만료 표현 미확인 → 유지 |
| 키움 | core 는 항상 date_from/date_to 를 보내므로 `kt00015` 거래원장(W:G/portfolio_kiwoom.go:61~66, W:G/kiwoom_domestic.go:131~171) → `kiwoomNormalizeLedgerOrders`(W:G/portfolio_kiwoom.go:175~191): 체결 거래만, `status`="체결", `unfilled_qty`=0 | 체결 행만 | **없음**(0체결 종료 행이 존재하지 않음) | 항상 유지, 화면 「반환 확인 불가」 |
| LS | `t0425`, 날짜 범위 미전달(당일 주문만)(W:G/ls_domestic.go:147~188) → `lsNormalizeOrders`(:440~480): `order_date`=오늘(kstDate) 고정 | `filled_qty`=cheqty, `unfilled_qty`=ordrem, `status`=원문 status(없으면 "open"), `cancelled`=status 에 「취소」 | intent 제출 거래일 == 조회 당일(KST) && `cancelled` && `filled_qty == 0` | 지난 날 예약은 유지 |
| 토스 | OPEN 조회 + CLOSED 조회(커서 전 페이지)를 `order_no` 로 합침(W:G/toss_domestic.go:129~175) → `tossNormalizeOrders`(:449~495) | `status` = **개별 주문 `orders[].status` 원문**(공식 OrderStatus: PENDING·PENDING_CANCEL·PENDING_REPLACE·PARTIAL_FILLED·FILLED·CANCELED·REJECTED·CANCEL_REJECTED·REPLACE_REJECTED·REPLACED), `filled_qty`=execution.filledQuantity | 개별 `status ∈ {CANCELED, REJECTED}` && `filled_qty == 0` | **조회 그룹 OPEN/CLOSED 로 판정하지 않는다** — CLOSED 그룹에는 FILLED·PARTIAL_FILLED·REPLACED·CANCEL_REJECTED·REPLACE_REJECTED 도 들어 있고(공식 `/api/v1/orders` status 파라미터 설명, `docs/broker-apis/attachments/toss/openapi-20261003.json`) 그룹은 core 로 넘어오지 않는다. REPLACED·*_REJECTED·미지 코드 → 유지 |

### 전략 지문 실행 의미 경로표 (S0 고정 c)

지문 = SHA-256(소문자 16진) of RFC 8785(JCS) 정준 JSON `{"document": 실행 의미 문서, "signal_timeframe": 작업 유효 신호 주기, "session": 작업 세션 선택}`. 실행 의미 문서 = U1 정규화(legacy_normalization·기본값·alias·indicator_output·operator·typed param) 뒤 아래 **제외 경로를 지우고**, `strategy.params.<이름>.default` 를 작업 param 덮어쓰기를 적용한 유효값으로 바꾼 문서. 객체의 null 값 키는 지운다(U7: 누락 = null). 배열 순서는 보존. 숫자는 JCS 숫자 표기(5 와 5.0 같음), 문자열·불리언·숫자 타입 구분은 유지.

| 구분 | YAML 경로 | 근거 |
|---|---|---|
| 제외 | `strategy.id` | 빌더 직렬화 문서 ID(C/W:F/lib/builder/yamlSerializer.ts:179) — 계획 §3.4 |
| 제외 | `strategy.category`, `strategy.version` | U1 비실행 보존(「필드별 목표 처리」 strategy.id 행) |
| 제외 | `metadata.*` 전부(name·description·author·tags·created_at·updated_at·부가 키) | U1 비실행 보존(metadata 행) |
| 제외 | `ui.*` 전부 | U1 비실행 보존(graph node title… ui 행) |
| 제외 | `strategy.param_groups`, `strategy.params.*.{title,label,description,runtime_input,group}`, `strategy.params.*.options[].label` | U1 비실행 보존(param_groups 행) |
| 제외 | `strategy.indicators[].name`, `strategy.indicators[].note` | U1 비실행 보존(indicators.name 행)·schema note |
| 제외 | `strategy.graph.nodes[].{title,subtitle,description,position}`, `strategy.graph.edges[].label` | U1 비실행 보존(graph node title 행) |
| 제외 | `strategy.graph.nodes[].data.param_group` | 지표 노드의 param_groups 참조 검증용 표시 키, 계산 params 를 덮지 않음(「U7 상태 정본」) |
| 제외 | `strategy.state.variables[].id` | 편집 식별자, 실행 key 는 name(「U7 상태 정본」) |
| 제외 | `watch_bot.note` | U1 비실행 보존(watch_bot.note 행) |
| 보존 | 그 밖 전부 — 특히 `strategy.graph.nodes[].id`·`kind`·`data`(나머지), `strategy.graph.edges[].{id,source,target,branch}`·`entrypoints[]`·`entry_trigger`와 **배열 순서**(action ID 순 실행·참조, W:R/graph_runtime/interpreter.rs:2100), `strategy.builder_mode`, `strategy.indicators[].{id,alias,params,output,benchmark_target}`, `strategy.candlesticks[]`, `strategy.{entry,trading,exit}`, `strategy.state.{scope,variables[].name/value_type/initial_value/scope}`, `strategy.params.*.{default(유효값),type,min,max,step,options[].value}`, `strategy.position_sizing`, `risk.*`, `watch_bot.*`(note 제외), `version` | 계획 §3.4·C7(param 값만 달라도 다른 전략) |

`strategy.graph.edges[].id`는 U1 표에서 비실행이지만 계획 §3.4 가 「간선 ID 보존」으로 정해 보존한다(보존 쪽은 지문을 더 엄격하게 만들 뿐 실행 의미를 잃지 않음).

중복 차단(S4b): 작업 저장·시작은 기존 작업공간 잠금 안에서 같은 계좌 범위의 다른 활성(켜짐·실행 중) 작업과 지문이 같고 종목이 겹치면 `STRATEGY_DUPLICATE_ACTIVE`(상대 작업·겹치는 종목 표시)로 거부. 재시작 재검증에서 둘 다 켜져 있으면 먼저 만든 작업은 그대로, 나중 작업은 켜진 채 영속 `buy_halt {reason: "DUPLICATE_STRATEGY_FINGERPRINT", since}` — BUY 판단(매수 분기·우선 진입)만 차단, 보호 청산·매도·체결 반영 계속, 보유 0 + 미체결·결과 불명 intent 0 이 되면 같은 사유로 작업을 끈다. 내용이 다른 전략은 같은 종목 허용.

### 상태 변수 범위·쓰기 방식

`strategy.state.scope`·`strategy.state.variables[].scope`는 생략 또는 `per_symbol`만. `strategy`는 빌더 가져오기·워치봇 저장/활성화·Rust 재생·LEAN 모두 `STATE_SEMANTICS_UNRESOLVED` + 해당 경로. graph state 노드 `write_mode`는 생략·`overwrite`(같은 뜻, 매 평가 쓰기)·`stamp_once`만, 그 밖은 같은 코드 + `strategy.graph.nodes[i].data.write_mode`. 저장 칸은 (작업, 종목).

### LEAN

1.2 신규 의미 = `trailing_stop.activation_profit_pct`(trailing 켜짐), `trailing_stop.bull_percent`(trailing 켜짐), 켜진 `profit_protect`, 켜진 `regime_guard`, `max_daily_buys_per_symbol` 존재. 하나라도 쓰면 LEAN 은 작업 생성 전 `LEAN_PROTECT_LEDGER_UNSUPPORTED`, 경로 = 위 나열 순서의 첫 사용 경로(`risk.trailing_stop.activation_profit_pct` → `risk.trailing_stop.bull_percent` → `risk.profit_protect` → `risk.regime_guard` → `risk.max_daily_buys_per_symbol`). 다른 LEAN 수용 검사(시장 문맥·graph·state·trading·action/sizing·확장 정책)보다 먼저 판정하고 Rust 재생을 안내한다. 근거: LEAN 은 현금 공유·총자산 사이징(C:P/kis_backtest/codegen/generator.py `_entry_quantity`)·`MarketOrder`/`OnOrderEvent` 체결 순서라 수량·횟수 동일성을 보장하지 못함(C10). 기존 LEAN 거부는 그대로이며, 신규 의미 없는 `trailing_stop{enabled, percent}`·`stop_loss` 전략은 거부 대상이 아니라 S6(U11)에서 실제 LEAN 실행으로 같은 추적을 증명하거나 증명 못 하면 `LEAN_RISK_POLICY_UNSUPPORTED`로 전환한다.

### 보호 모듈 입출력 타입 (S1 정본, S3 사본)

언어 중립 정의. 금액(C·수수료·세금)은 장부 단위 정수, 가격·선·평단은 표시 통화 실수(§7.4) — 위 「가격 단위·경계 변환」.

| 타입 | 필드 |
|---|---|
| `ProtectConfig` | `trail: {percent, bull_percent?, activation_profit_pct?}?`, `protect: {activation_profit_pct, protect_profit_pct}?`, `regime: {bull_floor, regime_lookback, rsi_period, trend_period, bull_sell_fraction?}?` (각각 enabled=true 일 때만 존재) |
| `ProtectState`(영속) | `cursor_ts?`, `gap?{from_ts, to_ts?, reason, since}`, `peak?`, `trail_armed`, `protect_armed`, `protect_line?`, `exit_level?`, `exit_level_source? (TRAIL/PROTECT)`, `latched`, `latch_reason? (PROTECT_TRAIL/PROTECT_PROFIT)`, `latch_bar_ts?` |
| `BarInput` | `ts`(라벨), `settled_at`, `close`, `bull? (true/false/not_ready, regime 있을 때)` — 강세장은 같은 모듈의 공용 함수가 종가 계열로 계산 |
| `LedgerView` | `qty`, `cost`(C, 장부 정수), `scale`(KRW 1, USD 10,000), 평단 = cost/(qty×scale) 표시 통화 |
| `on_bar(config, state, ledger, bar) → BarOutcome` | `BarOutcome {peak, trail_armed, protect_armed, trail_line?, protect_line?, exit_level?, exit_level_source?, latched, latch_reason?, bull?}` — 수량 0 이면 상태 변화 없음 |
| `on_fill(state, side, qty_after, fill_price, is_entry)` | `fill_price` = 표시 통화(`to_display(장부 체결가)`). 진입: peak = 체결가. qty_after=0: 수량 0 초기화(커서·래치 3필드는 유지, 래치 해제 안 함). 그 밖: 변화 없음 |
| `settle_latch(state, qty, unresolved_intents) → bool` | latched 이고 qty = 0 이고 unresolved_intents = 0 이면 래치 3필드를 지우고 true, 아니면 변화 없음·false. `unresolved_intents` 는 호출자가 이 전략 몫의 미종료 + 결과 불명 intent 수(방향 무관)로 넘긴다 |
| `bull_sell_qty(config, bull, remaining, original) → int` | 위 비율 식 min(original, max(1, floor(f×remaining))); 강세장 아니거나 f 없으면 original |

### 하네스 A·B 추적값

**하네스 A(공통 봉 추적, WTS 실제 판단 경로·캔들 Rust 재생)**: 외부 경계(시세·캔들 공급, 주문 제출, 체결 통보, 잔고 조회)만 가짜. 가짜 증권사는 주문 봉 종가로 즉시 전량 체결(시각 = 그 봉 `settled_at`), 수수료·세금은 위 절사 규칙으로 계산해 보고. 봉 t 마다 「보호 모듈 봉 처리 → 신호·우선순위 → 주문 → 체결」 뒤 다음 행을 남긴다(fixture `*.expected.json` 의 `trace.<종목>[]`):

| 항목 | 뜻 |
|---|---|
| `bar`·`ts`·`close` | 0부터 센 봉 번호, 라벨, 종가 |
| `bull` | regime 켜짐: true / false / "not_ready"; 꺼짐: null. `regime_inputs{rsi, rsi_min_lookback, ema}`는 손 계산 중간값(미준비는 null) |
| `protect.{peak, trail_armed, protect_armed, trail_line, protect_line, L, L_source, latched}` | 봉 처리 직후·주문 전 보호 상태(보호 꺼짐이면 null/false) |
| `signal` | 전략 원신호: ENTRY·SCALE_IN·EXIT·SCALE_OUT·null(우선순위에 밀려도 기록) |
| `order` | `{side, qty, reason}` 또는 null. reason: FORCE_SELL·PROTECT_TRAIL·PROTECT_PROFIT·STOP_LOSS·BREAK_EVEN·TRAILING_STOP·TIME_STOP(보유 봉 수)·TIME_WINDOW_GUARD·GENERAL_SELL(exit 조건·take_profit·그래프 SELL)·SCALE_OUT·ENTRY·SCALE_IN |
| `blocked` | DAILY_BUY_LIMIT 또는 null(래치 중 매수 미제출은 `order` = null 로만 남김, F15~F17 에 해당 봉 없음) |
| `after.{qty, cost, avg, protect_peak}` | 체결 반영 뒤 전략 몫 수량·남은 매입원가 C(장부 정수)·평단·보호 고점(표시 통화) |
| `daily_buys` | 한도가 있으면 그 봉 제출 거래일의 confirmed 수, 없으면 null |

비교는 §7.4 그대로(정수·사유·bool·순서 정확히, 실수 `1e-9 + 1e-9×max`, 금액 정수). 처음 갈리는 봉·항목을 보고한다.

**하네스 B(WTS 주문 생명주기, WTS 전용)**: 예약→확정/반환(위 대응표의 0체결 취소·거절·만료·결과 불명·stale), 분할 체결·중복 통보·재시작 멱등, 날 넘김(제출일 칸), 계좌 불일치(위 ①~⑥: 확정 종목의 BUY·SELL·래치 집행 보류와 사유, 같은 작업 다른 종목 계속, 범위 불명/불일치 전체 차단 유지, 잔고 일치 시 자동 해제, 부족분 무귀속·초과 잔고 수동 보유 표시), 래치+대기 주문(방향별 대기·잔량 재주문, 수량 0 에서 미해결 intent 있음 = 래치 유지·지연 체결 수량 보호 SELL / 없음 = `settle_latch` 해제, 래치 중 새 BUY 미제출), B2 취소 확인 뒤 SELL, B2+비율 결합 거부, 중복 지문 거부·재시작 `buy_halt`, 두 전략 같은 종목 장부·보호 상태 독립, 커서 보류·운영자 재기준. 기대값 = 상태 전이·영속 필드·거부 코드. 공통 추적 비교 대상 아님.

### fixture F15~F19

| ID | 파일 | 하네스 | 사례 |
|---|---|---|---|
| F15 | `fixtures/F15-protect-exit.json` + `.expected.json` | A | 추적 단독·보호 단독·둘 다(출처 전환)·예열 중+래칫·강세장 폭 확대·부분 매도 뒤 유지·추가 매수 뒤 보호선 고정(수수료 절사)·우선순위 겹침·청산선 동률 출처 유지·EMA 경계 예열(T−1 > p+L−1)·추가 매수 뒤 활성 재성립에도 보호선 고정(S0-F4) — 11 |
| F16 | `fixtures/F16-daily-buys.json` + `.expected.json` | A | 종목별 독립+한도·거래일 경계·추가 매수 — 3 |
| F17 | `fixtures/F17-bull-partial-sell.json` + `.expected.json` | A | 비율 내림·최소 1주·강세장 아님 전량·stop_loss 전량·원래 매도 수량 < f×남은(scale_out)·보호 청산 전량 — 5 |
| F18 | `fixtures/F18-scope-write-reject.json` + `.expected.json` | A(시작 전 거부) | scope 2·write_mode 2(거부·overwrite 수용)·옛 키 2·교차 검사 2 — 8 |
| F19 | `fixtures/F19-duplicate-fingerprint.json` | B 전용 | 지문 동치 관계 6·저장/시작 5·재시작 1 |

F15~F17 의 신호는 봉 거래량 표식(7 진입·9 exit·8 scale_in·6 scale_out)으로 결정적으로 만들고, 강세장은 단조 상승·제한된 하락 봉으로 판정식이 결정적으로 참/거짓이 되게 설계했다. 각 사례 `basis`에 식과 중간값이 있다. F12 의 `adaptive_exit`·`regime_guard` 사례 기대 오류는 S0-F3 에서 1.2 결과로 바꿨다: `RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit`, `RISK_LEGACY_KEY_REMOVED: risk.regime_guard.inhibit_exit_when_bull`(문서를 읽는 단계에서 거부, 경로 포함). 소비 시험(Rust `u8_tests.rs`·Python `test_risk_policy_u8.py`)은 S1/S2 가 이 값에 맞춘다. F12 `trailing_stop` 사례의 1.2 보호 모듈 사유(`PROTECT_TRAIL`) 반영도 S1 몫이다. F04(지표 참조)는 S0-F2 에서 1.2 로 고쳤다: `strategy.state.scope` 를 `strategy` → `per_symbol`, 지표 참조 목적과 무관한 옛 risk 키 `risk.adaptive_exit`·옛 `risk.regime_guard` 줄을 삭제(다른 risk 항목·지표 부분 바이트 유지). F04 의 정규화 전 원문(version `1.0`, 별칭 연산자)은 정규화 왕복 입력이라 그대로 둔다.

## 기존 전략 YAML 목표 수용/거부 표

이 표는 고정 소스의 실제 YAML 파일을 찾은 **정적 목표 분류**이며 현재 실행 성공을 측정한 표가 아니다. C 422개, W 410개; 동일 경로·동일 바이트 입력은 `C/W` 한 행으로 합친다. 저장소별 차이는 근거 열의 C/W로만 표현한다. tracked YAML/YML을 탐색하고 data/·vendor·node_modules 및 비밀 파일을 열지 않았다. metadata와 strategy 객체가 있는 예제·프리셋·builder fixture만 포함한다. infrastructure YAML은 대상 밖이고 코드 속 문자열이나 생성되지 않은 preset은 파일 목록이 아니다.

문서 1.0은 legacy_normalization 적용 후 평가한다. U2 사용자 승인으로 C 실험형 48개 입력의 긴 연산자 이름만 복원했다. W 입력은 읽기 전용이며 원래 거부 분류를 유지한다. base timeframe은 watch_bot.signal_timeframe이 있으면 그 값, 없으면 **1d**, 종목은 self 국내 주식·선택 정규 세션·default params·검증된 완성봉 공급 문맥으로 분류한다. U4는 지표에 역수집된 조건 scope까지 반영하므로 단순 period 값만으로 거부하지 않는다. 사용자 override·종목·원천 결손에 따른 거부는 위 공통 계약을 추가 적용한다. `수용(예정)`은 U1~U11 목표 구현 후 해당 입력이 수용 대상이라는 뜻이다.

기존 입력은 알려진 indicator_output_normalization과 select/options 정의 보존을 반영해 다시 분류한다. 이 두 필드를 UNKNOWN_EXECUTION_KEY로 거부하지 않는다. 다른 미지 실행 키, 미지원 operator/지표/출력·typed param 오류, U26, U32(trading/action/sizing·임의 graph의 LEAN 거부), U33(형성봉·사건·당시 snapshot 없는 fund의 두 백테스트 거부)는 그대로 적용한다. 이 표의 수용(예정)은 정적 입력 계약의 수용 목표다. 실험형 지표 수치·예열·작업 정책 동등성·실제 계열 원천은 실행 미확인이며 U2/U4/U8/U9/U11에서 확인해야 한다. 아직 확인하지 않은 결함을 정상 실행으로 뒤집지 않는다. greater_than_or_equal은 수용 별칭에 추가하지 않았다. C의 승인된 48개 원문만 greater_equal로 복원했으며 다른 입력의 긴 이름은 계속 OPERATOR_UNSUPPORTED다. snapshot·완성봉 가시성이 필요한 입력은 그 증거 없이는 위 U33 거부가 적용된다. 각 행의 근거는 고정 소스 파일:줄이다.

U2 집계: C 48개 복원으로 C/W 동일 바이트 행을 분리하여 471행이다(파일 모집단 C 422개·W 410개 불변). 세 경로 수용 목표 422행, WTS/Rust만 수용 목표·LEAN U32 거부 1행, 수정하지 않은 W 원문의 OPERATOR_UNSUPPORTED 48행이다. 이전 U0 집계는 423행=374/1/48이었다. 알려진 출력 별칭 행은 분리 뒤 440행(원래 U0의 392개 원입력), select/options는 1행이다. W 이식·전체 프리셋 실행 동등성 완료를 뜻하지 않는다.

| 실제 파일 근거(고정 소스) | WTS 코어 목표 | Rust 재생 목표 | LEAN 목표 | 분류 이유·담당 |
|---|---|---|---|---|
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/consecutive_moves.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/false_breakout.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/ma_divergence.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/momentum.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/short_term_reversal.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/sma_crossover.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/strong_close.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/trend_filter_signal.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/volatility_breakout.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/kis_backtest/file/templates/week52_high.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/consecutive_moves.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/false_breakout.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/kospi_daily_breakout_15m_scale_in.kis.yaml:1` | 수용(예정) | 수용(예정) | 명시 거부(LEAN_TRADING_UNSUPPORTED/LEAN_ACTION_SIZING_UNSUPPORTED) | U32 LEAN: LEAN_TRADING_UNSUPPORTED/LEAN_ACTION_SIZING_UNSUPPORTED; select/options typed 정의·표시 보존; U1/U4 |
| `C/W:apps/open-trading-api/backtester/templates/kospi_regime_15m_entry.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/ma_divergence.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/momentum.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/short_term_reversal.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/sma_crossover.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/strong_close.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/surge_breakout_breakeven_1m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/surge_breakout_trailing_1m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/trend_filter_signal.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/volatility_breakout.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates/week52_high.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_exit_regime_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_breakout_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/bb_volume_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_adaptive_exit_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_adaptive_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_adaptive_supercycle_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_atr_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_atr_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_atr_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_breakout_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_breakout_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_ema_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_ema_supercycle_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_ema_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_adaptive_exit_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_adaptive_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_adaptive_supercycle_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_atr_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_atr_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_atr_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_breakout_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_breakout_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_ema_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_ema_supercycle_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_ema_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_range_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_range_supercycle_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/contracting_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/contracting_supercycle_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_exit_regime_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_breakout_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_bb_volume_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_adaptive_exit_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_adaptive_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_adaptive_supercycle_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_atr_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_atr_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_atr_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_breakout_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_breakout_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_ema_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_ema_supercycle_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_ema_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_psar_supercycle_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_adaptive_exit_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_adaptive_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_adaptive_supercycle_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_atr_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_atr_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_atr_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_breakout_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_breakout_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_ema_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_ema_supercycle_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_ema_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_psar_supercycle_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_range_supercycle_trail_15m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | U2 사용자 승인: greater_than_or_equal→greater_equal 원문 의도 복원; 실행 동등성은 지정 fixture·소비자 검사 범위만 확인 |
| `W:apps/open-trading-api/backtester/templates_experimental/higher_tf_contracting_supercycle_trail_3m.kis.yaml:1` | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | 명시 거부(OPERATOR_UNSUPPORTED) | OPERATOR_UNSUPPORTED: strategy.entry.conditions[2].operator=greater_than_or_equal; OPERATOR_UNSUPPORTED: strategy.entry.conditions[3].operator=greater_than_or_equal; 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_pullback_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_ma20_stoch_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_breakout_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_exit_regime_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_psar_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_atr_psar_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_atr_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_atr_trail_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_psar_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_stack_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_ema_trail_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_psar_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_regime_pullback_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_pullback_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_exit_regime_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_compression_breakout_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_ema_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_ema_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_ema_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/higher_tf_vwap_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_pullback_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/ma20_stoch_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_atr_psar_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_atr_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_breakout_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_ema_psar_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_ema_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_psar_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_supercycle_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/opening_range_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_exit_regime_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_stack_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/orb_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/recent_extrema_absolute_band.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/recent_extrema_ratio_band.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C:apps/open-trading-api/backtester/templates_experimental/recent_high_breakout.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_adaptive_exit_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_bull_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_pullback_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/rsi_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_adaptive_exit_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_adaptive_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_adaptive_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_atr_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_atr_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_atr_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_ema_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_ema_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_ema_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_psar_supercycle_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_reclaim_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/volume_spike_supercycle_trail_3m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_exit_regime_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_compression_breakout_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_ema_atr_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_ema_atr_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_ema_atr_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_ema_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_ema_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_ema_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_psar_supercycle_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `C/W:apps/open-trading-api/backtester/templates_experimental/vwap_supercycle_trail_15m.kis.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 알려진 출력 별칭 정규화; U1/U2; 실험형 수치·예열·정책 동등성 실행 미확인; U2/U4/U8/U9/U11 |
| `W:apps/open-trading-api/strategy_builder/frontend/src/lib/builder/fixtures/scope-counterexample.yaml:1` | 수용(예정) | 수용(예정) | 수용(예정) | 완성봉·default params; U1~U5/U8/U9/U11 |

## U38 / U10E 마지막 9종 (2026-10-07)

아래 9종과 기존 57종으로 66종을 지원한다. 별칭은 LEAN 17744(a2537513)의 해당 클래스 계산·예열을 그대로 재사용한다. 방향 한정은 조건의 bullish/bearish/detected 판정 **전에** 원신호에 적용하며, 현재값·이력·scope 모두 같은 제한 신호를 쓴다.

| id | 규칙 출처·연결 | 신호(+1/−1/0) | 첫 준비 봉(1부터) |
|---|---|---|---|
| deliberation | LEAN 클래스 연결: StalledPattern | 원본 −1, 그 외 0 | 13 |
| upside_tasuki_gap | LEAN 클래스 연결(방향 한정): TasukiGap | 원본 +1만 +1, 원본 −1 또는 0은 0 | 8 |
| downside_tasuki_gap | LEAN 클래스 연결(방향 한정): TasukiGap | 원본 −1만 −1, 원본 +1 또는 0은 0 | 8 |
| side_by_side_white_lines | LEAN 클래스 연결: GapSideBySideWhite | 원본 +1/−1/0 그대로 | 8 |
| meeting_lines | LEAN 클래스 연결: Counterattack | 원본 +1/−1/0 그대로 | 12 |
| opening_marubozu | LEAN 클래스 연결: BeltHold | 원본 +1/−1/0 그대로 | 11 |
| matching_high | LEAN 원본 없음 — 프로젝트 규칙(근거: 웹 조사·MatchingLow 대칭) | 양→양, 종가 Equal 일치이면 −1, 그 외 0 | 7 |
| tweezer_top | LEAN 원본 없음 — 프로젝트 규칙(근거: 웹 조사·MatchingLow 대칭) | 양→음, 고가 Equal 일치이면 −1, 그 외 0 | 7 |
| tweezer_bottom | LEAN 원본 없음 — 프로젝트 규칙(근거: 웹 조사·MatchingLow 대칭) | 음→양, 저가 Equal 일치이면 +1, 그 외 0 | 7 |

신규 3종은 Equal = HighLow, AveragePeriod=5, Factor=0.05이다. 현재 봉을 i(0부터)라 하면 i≥6에서 `0.05 × (Σ(high−low)[i−6:i−1] / 5)`를 사용한다(슬라이스 끝 제외). 비교 두 봉 i−1·i를 평균에서 제외하고 `첫 값−Equal ≤ 둘째 값 ≤ 첫 값+Equal` 경계를 포함한다. 그 이전에는 미준비·원신호 0이다. LEAN CandleColor 그대로 close≥open은 양봉(도지 포함), close<open은 음봉이다. BodyLong·그림자·추세 필터는 추가하지 않는다.

근거: Gemini 조사 `split-review/p6/gemini/patterns.md` §5(2026-10-07), MatchingLow.cs:43–46,58–60,69–101, CandleSettings.cs:40, CandlestickPattern.cs:40–42. 웹 정의 출처는 [Matching High](https://www.candlescanner.com/candlestick-patterns/matching-high/), [Tweezer Top](https://thepatternsite.com/TweezersTop.html), [Tweezer Bottom](https://thepatternsite.com/TweezersBottom.html)이며 정량 규칙은 이 절의 승인된 프로젝트 규칙이다. F07 U10E는 9종 독립 Decimal·Rust 신호 및 첫 준비 봉, 동일 YAML 생성 코드 오프라인 trace를 비교한다. 네이티브 LEAN 클래스는 오프라인 double을 사용하므로 실제 LEAN 엔진 실행과 구분한다.

## 조건 표현력 5축 (BT #79-C1)

`entry`/`trading`/`exit` 조건에 다음 5축을 더한다. 문서·직렬화·실행은 Rust(`graph_runtime`)·Python 정규화·TS 공유 정규화가 같은 규칙을 쓴다. 이 5축은 LEAN 경로에서 지원하지 않으며 `LEAN_EXTENDED_CONDITION_UNSUPPORTED: <경로>`로 명시 거절하고 Rust 엔진으로 자동 라우팅한다.

### 축1 중첩 조건 그룹과 부정

- 그룹 `groups[]`는 스테이지 그룹(`strategy.entry|trading|exit`)을 깊이 1로 하여 최대 깊이 4까지 중첩한다. 깊이 5 이상은 `CONDITION_GROUP_DEPTH_EXCEEDED: <초과한 그룹 경로>`로 거절한다.
- 그룹과 조건에 `negate: true`를 둘 수 있다. 값은 진짜 boolean이어야 하며 아니면 `EXECUTION_TYPE_MISMATCH: <경로>.negate: expected boolean`이다.
- 평가: 그룹은 자식 조건·자식 그룹 결과를 `logic`(AND/OR)으로 합친 뒤 `negate`면 반전한다. 중첩 그룹의 `logic` 생략 기본값은 스테이지 기본값과 같다(entry/trading=AND, exit=OR).
- **3치 논리(Kleene) — 주문 안전 불변식**: 조건·그룹의 값은 `참`/`거짓`/`미정` 셋이다. NaN·비유한 피연산자, `cross_*`의 직전 봉 부재, `rising`/`falling`/`slope_bars`/`temporal`의 이력 부족, 보조 시계열·forming 봉 결측, 표현식 `null`은 **미정**이다. 그룹은 `AND`(하나라도 거짓=거짓, 아니면 미정이 있으면 미정)·`OR`(하나라도 참=참, 아니면 미정이 있으면 미정)로 합친다. `negate`는 참↔거짓만 뒤집고 **미정은 미정으로 둔다**(`NOT(미정)`≠참). 액션·간선 경계에서 미정은 `false`로 읽는다. 따라서 하위 `conditions`·`groups`가 모두 비어 입력이 없는 그룹도 미정이며 `negate: true`여도 항상 `false`다(예열 중 `NOT(RSI>70)`이나 빈 그룹의 부정으로 매수되는 사고 금지).
- `trading` 스테이지 중첩 그룹 안의 `action`(scale_in/scale_out)은 조용히 버리지 않고 `TRADING_NESTED_ACTION_UNSUPPORTED`로 거절한다.

### 축2 구간 비교 `between`

- `operator: between` + `compare_low` + `compare_high`(각각 `compare_to`와 같은 값 형식, 지표 별칭 가능, `compare_low_output`/`compare_high_output`으로 출력 선택). 양끝 포함: `low ≤ lhs ≤ high`; 세 값 중 하나라도 유한하지 않으면 거짓.
- 오류(앞에서부터 첫 오류): 경계 하나라도 없음 `BETWEEN_BOUNDS_MISSING`; `compare_to`/`value` 동반 `RHS_AMBIGUOUS`; `compare_scalar`/`compare_operation` 동반 `BETWEEN_SCALAR_UNSUPPORTED`; 두 경계가 모두 유한 숫자 리터럴이고 low>high `BETWEEN_BOUNDS_INVALID`. between이 아닌 operator에 경계 키가 있으면 `BETWEEN_BOUNDS_UNEXPECTED`.

### 축3 시간 양화사 `temporal`

- `temporal: {kind: within_bars | consecutive_bars, bars: 정수 1..2000 또는 $param}`. 기준 봉에서 `bars`개(기준 봉 포함)를 모두 평가한다(단락 평가 없음, 오류 전파). `within_bars`는 하나라도 참, `consecutive_bars`는 전부 참이면 참. 이력이 `bars`봉 미만이면 두 종류 모두 **미정**(→ 경계에서 거짓). 창 안의 값은 3치 논리로 합친다: `within_bars`=Kleene OR, `consecutive_bars`=Kleene AND. 형식 위반은 `TEMPORAL_INVALID`.
- `negate`는 `temporal` 결과를 감싼다: `NOT(within_bars(cond, n))`(미정은 반전하지 않는다). 캔들스틱 조건에도 `negate`·`temporal`을 쓸 수 있다.

### 축4 추세 `rising`/`falling`과 기울기 `slope_bars`

- `operator: rising|falling` + `lookback_bars`(정수 2..2000 또는 $param, 위반 `TREND_LOOKBACK_INVALID`). 우변을 쓰지 않으며 `compare_to`·`value`·`compare_low/high`(및 `_output`)·`compare_scalar`·`compare_operation`이 있으면 `RHS_UNEXPECTED`. `lookback_bars`를 다른 operator에 쓰면 `TREND_LOOKBACK_UNEXPECTED`.
- 기준 봉 c에서 `[c-(n-1)..c]`의 n개 값이 모두 유한하고 인접 쌍이 모두 엄격 증가(rising)/감소(falling)이면 참, 아니면 거짓(이력 부족 포함).
- `slope_bars: n`(정수 2..2000 또는 $param, 위반 `SLOPE_BARS_INVALID`, 캔들스틱 조건 금지): 좌변 시리즈를 `(x[i]-x[i-(n-1)])/(n-1)`로 바꿔 비교한다(n개 구간에 비유한 값이 있으면 NaN=거짓). 변환 결과에 모든 operator(between·rising 포함)를 적용한다.

### 축5 달력 피연산자 `weekday`

- 피연산자 `indicator`/`compare_to`/`value`/`compare_low`/`compare_high`에 `weekday`(같은 이름의 지표 별칭이 없을 때)를 쓰면 각 봉의 **거래일** ISO 요일(월=1…일=7)이다. 날짜봉은 UTC 날짜; 분봉은 세션 시간대(`Asia/Seoul` 기본) 현지 날짜이며, 미국 `daytime` 세션은 현지 20:00 이후 봉을 다음 거래일로 본다(`session.*`의 거래일 키와 같은 규칙).
- 그래프 노드 data에서는 `<side>_type: calendar` + `<side>_calendar_field: weekday`이다.

### 준비·관측 오프셋

조건이 기준 봉보다 과거를 읽는 길이는 `(temporal.bars-1) + (lookback_bars-1) + (slope_bars-1)`(+cross 1봉)이며, 데이터 준비 요구량·꼬리 계산 오프셋·관측 슬롯이 모두 이를 더한다.

### 파라미터

`strategy.{entry,trading,exit}`의 임의 깊이 `groups[].conditions[]`에서 `compare_low`·`compare_high`·`lookback_bars`·`slope_bars`·`temporal.bars`에 `$param`을 쓸 수 있다. 바인딩 뒤 `lookback_bars`·`slope_bars`는 정수 2..2000, `temporal.bars`는 정수 1..2000이 아니면 `PARAM_TYPE_MISMATCH`.

## 위험·청산 확장 S1 — ATR·R배수·보유 한도·재진입 대기·추가매수 한도 (BT #80 ↔ WTS #139, 2026-12-14)

모두 선택적 옵트인이며 기존 YAML 은 그대로 유효하다. S1 은 **스키마·파서·가져오기/내보내기만** 고정하고 실행 의미는 S2 에서 구현한다. S2 전까지 이 필드를 켠 전략은 조용히 무시되지 않고 거부된다(LEAN 명시 선택 → `LEAN_PROTECT_LEDGER_UNSUPPORTED`, 게이트웨이 자동 라우팅은 Rust, WTS 위험 정책은 unresolved 로 주문 차단).

| 필드 | 규칙 | 오류 |
|---|---|---|
| `risk.stop_loss.basis` | 기존 4값 + `atr`. 켜짐(`enabled=true`)이고 `atr` 이면 `atr_period`(정수 ≥ 1)·`atr_multiplier`(유한 > 0) 필수, `percent` 생략 허용. 그 외 basis 는 기존대로 `percent`(유한 ≥ 0) 필수 | `RISK_FIELD_INVALID: risk.stop_loss.<field>` |
| `risk.take_profit.basis` | 기존 4값 + `atr` + `r_multiple`. `atr` 은 손절과 같고, `r_multiple` 은 `r_multiple`(유한 > 0) 필수 + `risk.stop_loss.enabled=true` 필수(손절 거리가 R 기준), `percent` 불필요 | `RISK_FIELD_INVALID: risk.take_profit.<field>` (R 기준 손절 없음 = `.r_multiple`) |
| `risk.trailing_stop.basis` | 기존 4값 + `atr`. 켜짐 + `atr` 이면 `atr_period`·`atr_multiplier` 필수, `percent` 불필요. `bull_percent`·`activation_profit_pct` 는 기존 그대로 | `RISK_FIELD_INVALID: risk.trailing_stop.<field>` |
| `risk.time_stop.max_bars` | 정수 ≥ 1. 보유 N봉 뒤 청산. 값이 있으면 `force_exit_at_hhmm`(`time_stop.enabled`)와 독립으로 활성, 생략 = 미사용 | `RISK_FIELD_INVALID: risk.time_stop.max_bars` |
| `risk.time_stop.max_days` | 정수 ≥ 1. 보유 N거래일(`session_trading_date` 고유 거래일 수) 뒤 청산. 값이 있으면 `force_exit_at_hhmm`(`time_stop.enabled`)와 독립으로 활성, 생략 = 미사용 | `RISK_FIELD_INVALID: risk.time_stop.max_days` |
| `risk.reentry_cooldown` | `{enabled(기본 false), bars(정수 ≥ 1, 켜지면 필수), after: any_exit｜loss_exit(생략 = any_exit)}`. 청산 뒤 bars 봉 재진입 금지 | `RISK_FIELD_INVALID: risk.reentry_cooldown.<field>` |
| `risk.max_scale_in_count` | 정수 ≥ 1, 생략 = 제한 없음 | `RISK_FIELD_INVALID: risk.max_scale_in_count` |

- `enabled` 와 무관하게 `atr_period`·`atr_multiplier`·`r_multiple`·`percent` 가 있으면 범위를 검사한다.
- `risk.break_even` 은 변경 없음(`atr`·`r_multiple` 미허용, 오타는 `RISK_FIELD_INVALID`).
- `allow_overnight=false` 단독 거절은 그대로다.

## 포트폴리오 위험 확장 R2 — 동시 보유·일/누적 손실 한도·현금 유보·변동성 목표·ATR 위험 사이징 (BT #81 ↔ WTS #140, 2026-12-14)

모두 선택적 옵트인(D540: 생략·null = 비활성)이며 기존 YAML 은 그대로 유효하다. R2 는 **스키마·파서·가져오기/내보내기와 공용 고정자료(`fixtures/portfolio-risk-parity-v1.json`)만** 고정한다. 실행은 BT R3·WTS R5a 가 구현하며, 그 전까지 이 필드를 켠 전략은 조용히 무시되지 않고 거부된다(Rust `RISK_R2_EXECUTION_UNSUPPORTED`·`POSITION_SIZING_R2_EXECUTION_UNSUPPORTED`, LEAN 명시 선택 → `LEAN_PROTECT_LEDGER_UNSUPPORTED`, 게이트웨이 자동 라우팅은 Rust, WTS 위험 정책은 unresolved 로 주문 차단).

| 필드 | 규칙 | 오류 |
|---|---|---|
| `risk.max_open_positions` | 정수 ≥ 1 | `RISK_FIELD_INVALID: risk.max_open_positions` |
| `risk.daily_loss_limit_pct` | 유한, 0 < x ≤ 100 | `RISK_FIELD_INVALID: risk.daily_loss_limit_pct` |
| `risk.max_drawdown_limit_pct` | 유한, 0 < x ≤ 100 | `RISK_FIELD_INVALID: risk.max_drawdown_limit_pct` |
| `risk.min_cash_reserve_pct` | 유한, 0 ≤ x < 100 | `RISK_FIELD_INVALID: risk.min_cash_reserve_pct` |
| `risk.volatility_target` | `{enabled(필수), target_annual_pct(유한 > 0), lookback_bars(정수 ≥ 3), max_scale(유한 > 0)}`. `enabled=true` 면 세 값 모두 YAML 필수(무음 기본값 없음). 꺼져 있어도 값이 있으면 범위 검사 | `RISK_FIELD_INVALID: risk.volatility_target.<field>` |
| `strategy.position_sizing.basis=atr_risk` | `value`(0 < x ≤ 100, 총자산 대비 거래당 위험 %)·`atr_period`(정수 ≥ 1)·`atr_multiplier`(유한 > 0) 모두 필수. `atr_period`·`atr_multiplier` 는 `atr_risk` 에서만 허용하고 `fixed_cash` 와 함께 쓸 수 없다 | `POSITION_SIZING_INVALID: strategy.position_sizing.<field>` |

수학 규약(BT·WTS 동일, D539·D540):

- **`atr_risk`**: `qty = floor(equity × value/100 ÷ (ATR × atr_multiplier))`. ATR 은 Wilder(`indicators::atr`: TR0=H−L, 시드=앞 `atr_period`개 TR 평균, 이후 `(prev×(p−1)+TR)/p`, 확정 봉). ATR 미준비·`≤ 0`·비유한이거나 `qty == 0` 이면 신규 진입 차단(고정 수량 폴백 금지).
- **`volatility_target`**(직교 모디파이어): 기본 사이징 수량에 `qty = floor(base_qty × min(target_annual_pct / realised_annual_pct, max_scale))`. `realised_annual_pct` = 직전 확정 종가 `lookback+1`개 로그수익률의 표본표준편차(`N−1`) × √`bars_per_year` × 100. 종가 부족·분산 0·`bars_per_year` 미정(예: `1y`)·`qty == 0` 이면 신규 진입 차단. 연율화는 L10 #91 스트림 분/일(`KR J 390`·`KR NX/UN 720`·`US 정규 390`·`US 종일 960`·`US 주간거래 포함 1440`)×252 ÷ 봉 분, 일봉 252·주봉 52·월봉 12.
- **일일 손실·누적 낙폭**: 거래일은 #108 `session_trading_date`(KR 분봉 KST, US 분봉 ET 20:00 롤오버·DST 반영, 일봉은 저장 날짜). `(day_start_equity − equity)/day_start_equity×100 ≥ limit` 이면 신규 매수만 차단(보유 손절·매도 허용, D539), 다음 거래일 첫 평가에서 자동 재시드. MDD 는 매 봉 `(peak − equity)/peak×100 ≥ limit` 이면 차단하고 한도 미만으로 회복하면 재허용.
- **`min_cash_reserve_pct`**: 총자산 기준 `reserve = ceil(equity × pct/100)`, `spendable = available_cash.saturating_sub(reserve)`, 체결은 수수료 포함 `qty × unit_cost ≤ spendable`. 같은 주기 여러 종목 매수는 `planned_cash_balance` 를 선차감한다(WTS 균등 분배는 아래 N2 참조).
- **`max_open_positions`**: 미보유(`holding_qty == 0`) 신규 종목 진입만 센다. 보유 종목 `scale_in` 은 허용하고 같은 봉은 2패스(매도 → 매수)로 청산이 비운 슬롯을 즉시 회수한다(WTS 체결 전 보수 차단은 아래 N1 참조).

공용 고정자료 `fixtures/portfolio-risk-parity-v1.json` 은 위 다섯 경계(연율화 표, ATR·변동성 목표와 fail-closed, 일/누적 서킷브레이커와 거래일 경계, 현금 유보, 동시 보유)의 손 계산 기대값이다. BT R3 와 WTS R5a 는 같은 입력에서 같은 판단이 나옴을 이 파일로 검증한다.

### BT·WTS 엔진 간 의도된 차이 (BT R3 ↔ WTS R5a)

동일 전략 YAML 을 실행하더라도 백테스트(완성봉 2패스 시뮬레이션)와 WTS 워치봇(실주문 안전 우선)의 실행 구조 차이로 아래 두 경계는 의도적으로 다르게 동작하며, 같은 입력에서 체결·종목 선택 결과가 달라질 수 있다.

- **N1 (`max_open_positions` — 같은 봉/주기 매도의 슬롯 회수 시점)**:
  - **BT (`shared_cash`·`equal_rebalance` 2패스)**: 한 봉을 Pass 1(매도·청산) → 서킷브레이커 갱신 → Pass 2(매수)로 처리하므로 같은 봉 전량 청산이 비운 보유 슬롯을 즉시 Pass 2 신규 진입에 재사용한다(`fixtures/portfolio-risk-parity-v1.json`의 `max_open_positions.cases` 중 `two_pass_sell_frees_slot` = `allow`).
  - **WTS 워치봇**: 실주문은 접수가 곧 체결이 아니므로(모의·실전 동일 보수 규약) 같은 주기에 매도 주문을 접수했더라도 보유 슬롯 해제로 계산하지 않는다. 주기 시작 시점 보유 종목 수(앞 주기 접수·미체결 매수 종목 포함)와 같은 주기 신규 매수 접수 수를 합산해 보수적으로 차단하며, 매도 체결이 반영된 다음 주기부터 슬롯을 회수한다(`two_pass_sell_frees_slot` = `block`).
- **N2 (`min_cash_reserve_pct` — 다종목 동시 매수 시 가용 현금 분배)**:
  - 두 엔진 모두 총자산 기준 `reserve = ceil(equity × pct / 100)` 를 선차감해 `spendable = available_cash.saturating_sub(reserve)` 만 사용하고, 주기 종료 시 잔여 현금이 `reserve` 미만으로 내려가지 않음을 보장한다.
  - **BT (`shared_cash`)**: 같은 봉에 여러 종목 매수 신호가 동시에 나오면 `symbols` 결정적 순서대로 `spendable` 에서 수수료 포함 매수액을 순차 선차감한다(미지정 사이징은 `equity / effective_slots` 상한, `fixtures/portfolio-risk-parity-v1.json`의 `min_cash_reserve_pct.multi_symbol_same_cycle`).
  - **WTS 워치봇**: `reserve` 를 한 번 선차감한 `planned_cash_balance` 를 같은 주기의 동시 매수 후보 종목에 균등 분배한다(`planned_cash_balance / remaining_buy_candidates`).

## 전략 주문 유형 O1 — `strategy.order` 지정가·스톱·유효기간 (BT #80 ↔ WTS #139, 2026-12-14)

선택적 옵트인이다. **`strategy.order` 생략 = `type: market` = 기존 동작 그대로**(기존 전략 YAML 왕복·백테스트·워치봇 결과 변화 0건, 직렬화에서 키가 생기지 않는다).

```yaml
strategy:
  order:
    type: market | limit | stop      # 기본 market
    offset_pct: -0.5                 # 선택, 유한 -20.0..20.0 (offset_ticks 와 동시 금지)
    offset_ticks: -2                 # 선택, 정수 -500..500 (offset_pct 와 동시 금지)
    time_in_force: BAR | DAY         # 선택, 기본 BAR (limit·stop 전용)
```

| 규칙 | 오류 |
|---|---|
| 미지 키 | `UNKNOWN_EXECUTION_KEY: strategy.order.<키>` |
| 매핑이 아님 | `EXECUTION_TYPE_MISMATCH: strategy.order: expected mapping` |
| `type`(문자열, 공백·대소문자는 `limit`·`stop`·`market` 으로 정규화)이 세 값 밖 | `ORDER_FIELD_INVALID: strategy.order.type` |
| `time_in_force`(공백·대소문자는 `BAR`·`DAY` 로 정규화)가 두 값 밖 | `ORDER_FIELD_INVALID: strategy.order.time_in_force` |
| `offset_pct` 가 유한 수가 아니거나 범위 밖 | `ORDER_FIELD_INVALID: strategy.order.offset_pct` |
| `offset_ticks` 가 정수(2 와 2.0 모두 정수)가 아니거나 범위 밖 | `ORDER_FIELD_INVALID: strategy.order.offset_ticks` |
| `market`(또는 type 생략)에 `offset_pct`·`offset_ticks`·`time_in_force` 지정(무시 금지) | 지정된 첫 필드(`offset_pct` → `offset_ticks` → `time_in_force`)의 `ORDER_FIELD_INVALID` |
| `offset_pct` 와 `offset_ticks` 동시 | `ORDER_FIELD_INVALID: strategy.order.offset_ticks` |
| `stop` 에 오프셋이 없거나 0 | `ORDER_FIELD_INVALID: strategy.order.offset_pct`(틱을 적었으면 `.offset_ticks`) |

`limit` 의 오프셋 생략 = 0(신호 봉 종가 지정가). 검사 위치는 Rust `parser_normalization.rs`·Python `kis_backtest/file/normalization.py`·TS `yamlNormalization.ts` 네 곳(+스키마)이 같은 규칙이다.

### 실행

| 엔진 | `limit`·`stop` | 근거 |
|---|---|---|
| BT Rust 재생 | 지원 | 아래 체결 규칙 |
| BT LEAN | 명시 거부 `LEAN_ORDER_TYPE_UNSUPPORTED: strategy.order.type`; 게이트웨이 자동 라우팅은 Rust(`engine=lean` 을 명시하면 LEAN 이 거부) | LEAN 은 신호 봉 종가 시장가만 한다 |
| WTS 워치봇 | `limit` + `time_in_force: DAY` + `offset_pct`(틱 없음)만 허용. 오프셋(0~10 %, 생략 = 0)은 WTS 지정가의 시장가 대비 체결 허용 폭(`limit_slippage_cap_pct`)으로 매핑하며, 음수·10 초과는 `offset_pct` 로 거절한다(WTS 에는 시장가보다 유리한 쪽에 걸어 두는 대기 지정가가 없다). 일반 진입·청산 신호에만 적용하고 보호·강제 청산은 작업의 기존 주문 방식 그대로 나간다. 작업이 지정가(`order_price_type: limit`)를 이미 확정했다면 작업 허용 폭과 전략 오프셋이 같아야 하고 다르면 `offset_pct` 로 거절한다. `stop`·`BAR`(생략 포함)·`offset_ticks` 는 활성화·해석 시점에 `RISK_POLICY_UNRESOLVED: strategy.order.<type｜time_in_force｜offset_ticks>` 로 거절(침묵 시장가 폴백 금지). 보호 전용 런타임(보유분 청산)은 전략 주문 유형을 보지 않는다 | 증권사 진입 스톱·봉 단위 자동 취소 TIF·틱 오프셋이 WTS 에 없다 |

BT Rust 체결(시장가·생략은 기존 `fill_model` 경로 그대로):
- 신호 봉 종가 `C` 에서 목표가·트리거가 = `C×(1+offset_pct/100)` 또는 `C+offset_ticks×tick(C)`. 호가 단위(국장 KRX 가격대별, 미장 1달러 이상 0.01·미만 0.0001)에 **체결이 더 어려운 쪽**으로 맞춘다(지정가 매수·스톱 매도는 내림, 지정가 매도·스톱 매수는 올림). 신호 봉에서는 체결하지 않고 다음 봉부터 판정한다.
- 지정가 매수 `low ≤ 목표가` → 체결가 `min(open, 목표가)`; 지정가 매도 `high ≥ 목표가` → `max(open, 목표가)`. 스톱 매수 `high ≥ 트리거` → `max(open, 트리거)`; 스톱 매도 `low ≤ 트리거` → `min(open, 트리거)`. 지정가는 슬리피지 없이, 스톱은 트리거 뒤 시장가라 슬리피지를 적용한다.
- `BAR`: 다음 1봉에 체결되지 않으면 폐기. `DAY`: 같은 거래일 안의 다음 봉들로 이월하고 거래일이 바뀌면 폐기(일봉에서는 `BAR` 와 같다). 체결 시점에 주문 가능 창·진입 허용·보호 래치·상장폐지 당일·일일 매수 한도·진입창·보유 상태를 다시 검증한다.
- **보호 청산 우선**: 손절·추적 손절·본전·시간 청산·상장폐지 청산·보호 청산은 `strategy.order` 에 막히거나 미뤄지지 않고 기존 경로로 즉시 처리되며, 같은 봉에 발생하면 미체결 대기 주문을 취소한다. 반대 방향 신호도 대기 주문을 취소한다. 같은 방향 신호는 대기 주문을 새 목표가로 교체한다.
- `fill_model: order_book` 과의 조합은 `ORDER_TYPE_FILL_MODEL_UNSUPPORTED` 로 거부한다.
