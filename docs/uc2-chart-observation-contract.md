# UC-2 미장 차트 관측 계약 (Codx)

승인: `uc-us-chart-overhaul-plan-20260927.md` v3 D1/D4/D6/G1/G2/G3/G5. 표시 전용이며 캔들스토어·원장 증명·주문 입력을 만들지 않는다. 정규/애프터 D는 기존 g3204/quote_seed, W/M/Y는 기존 공급자 봉을 유지한다.

## 응답

- D opt-in: `forming=uc2_v1`, 실제 `listing_exchange=NAS|NYS|AMS`. `session_forming.contract=uc2_session_forming_v1`; Go가 같은 `gateway_contract`와 서버 `served_at`을 확인·추가한다. 이전 N15 후보 토큰은 비활성이다. identity·활성 세션·거래일·nullable forming_bar·상태/사유·가격 기준·창·개수·API 세대·데이터 기준시각·관측 시각·만료를 한 객체로 교체한다.
- 프리/주간 `completion`은 네 조건과 `reached_start/end`, `first_trade_ts`, `window_start/end`, `api_authority_before`, `request_generation`, `completed_at`을 담는다. `pagination_complete`는 공급자 종료 신호가 필요하다. 종료된 명시 범위 조회의 요청 하한은 거래 행이 없어도 관측 범위의 하한이며 완전성 보증이 아니다. 파싱 탈락·비정상 OHLCV·상충 중복은 관측 집계를 거부한다.
- `data_as_of`/`provider_as_of=null`, 사유 `provider_asof_unknown`. `observed_at`/`completed_at`은 조회 완료·취득 시각이며 거래 시각이 아니다. `verified_no_trade_count=0`.
- 1m 응답 `chart_observation` 및 `desk_chart.api_observation`은 `uc2_api_observation_v1`이다. `sessions[]`는 달력 스냅샷의 전 세션 창(daytime/premarket/regular/after)을 각각 판정한다. D용 활성 세션 집계와 구별하며 세션 전환 때 지난 세션 배열을 삭제하지 않는다. 아직 시작되지 않은 창은 `complete=false`다. 저장본 병합 전 API 응답만 판정에 쓴다. 원천 1m가 없는 다른 N분 응답은 이 계약을 발명하지 않는다(UC-5는 이 1m 계약을 소비한다).
- 정책 공백은 같은 identity의 `last_observed_prefix`만 보존하며 값·창 끝·기준시각·취득시각을 갱신하지 않는다. 세션 변경/휴장/오류·파싱 실패는 이전 값이 신규 정상 봉이 되지 못한다. 공백 밖 탐지 불가능한 공급 누락은 관측 집계에 포함될 수 있다.

## 시간·캐시·소켓

API/소켓 분할은 **첫 페이지 요청 시각의 분 내림**이다. 페이지가 다음 분에 끝나도 경계를 옮기지 않는다. API 닫힌 분은 소켓으로 수정하지 않는다. 경계 이후 1m는 소켓 단독 부분 수신 표시(`socket_partial`)이며 API 값으로 시드·거래량 합산하지 않는다. 이전 요청 세대, 이전 세션, 역행 분, 동일 프레임 중복을 거부한다. 공급자 미확정 D의 기존 정규 틱 계약은 유지한다.

캐시 세대는 core/Go `v10uc2`. D F는 core 본문 캐시에 넣지 않고 매 응답에 부착한다. Go와 두 프런트 캐시는 서버 만료를 넘기지 못한다. 브라우저는 monotonic 경과시간으로 수명을 소비한다. 만료는 값을 철회하며 별도 주기 폴을 신설하지 않는다. 재접속/세션 전환은 `validation=reconnect|session_transition`을 전달하고 모든 차트 캐시를 우회해 재완주한다. 늦은 결과는 요청 순서와 identity로 거부한다.

## 호출 예산·후속 소유

코어 task-local 검증 문맥 안의 g3203/g3204 매 시도는 프로세스 공용 TR별 bucket에 진입한다. 환경 설정 `US_CHART_VALIDATION_RATE=0.2`, `US_CHART_VALIDATION_BURST=2`, `US_CHART_VALIDATION_WAIT_SECONDS=2`. egress `max_physical_attempts=1`은 기존 WF 계약을 재사용한다. 페이지·동일 커서 재시도 모두 토큰을 소비한다. 마감은 `chart_validation_budget_exhausted`; 사용 가능한 과거 봉과 별개로 검증 실패를 표시한다. 최초 조회는 interactive 예산이며 다른 소비자는 자기 기존 lane을 유지한다.

- UC-3: 최초 API 응답을 추가 호출 없이 대조에 재사용한다. 교정 intent/journal은 이 작업에 없다. 재수집은 기존 background ingestion 예산이며 UC bucket 밖이다. 저장본 전용 행은 `store_only_unresolved`로 유지한다.
- UC-4: 기존 60초 폴을 교체할 때 `validation=periodic`을 사용한다. 꼬리 검증 범위가 이전 prefix와 이어질 때만 경계를 전진해야 한다. 이 작업은 주기 점검·journal을 구현하지 않는다.
- UC-5: complete인 세션의 첫 실제 체결 뒤 빈 분만 표시 추정한다. 공식 배열과 표시 배열을 분리하고 추정을 증명/저장/지표 입력으로 승격하지 않는다. N분 혼합 버킷은 실거래 OHLCV 그대로 + 추정 분 포함 표식, 전체 추정 버킷만 수평 0량이다. 해당 표시 예외 구현·제품 계약 반영은 UC-5 소유다.

실제 LS 호출/운영 표본 측정은 수행하지 않는다. g3203 비압축 500행 상한의 실측과 g3204 확장세션 포함 여부는 기존 미확인으로 남는다.
