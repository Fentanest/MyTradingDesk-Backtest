# UC-2 미장 차트 관측 계약 (Codx)

승인: `uc-us-chart-overhaul-plan-20260927.md` v3 D1/D4/D6/G1/G2/G3/G5. 표시 전용이며 캔들스토어·원장 증명·주문 입력을 만들지 않는다. 정규/애프터 D는 기존 g3204/quote_seed, W/M/Y는 기존 공급자 봉을 유지한다.

## 응답

아래 D opt-in과 관측 객체 이름은 공동 표시 계약의 보관 명세다. 이 백테스트 저장소의 현재 조회에 새 필드나 화면 배선을 추가하지 않으며, 실제 봉 차트 화면은 WTS 소유다.

`completion`·달력 증거·API 권한 구간은 관측 진단이다. complete 여부·첫 체결 위치·달력 확정·API 완주는 받은 봉이나 빈 시간축 표시의 허가 조건이 아니다. 정상 0행과 공급자·파싱 실패를 구분하고 실패를 완주로 표시하지 않는다.

- D opt-in: `forming=uc2_v1`, 실제 `listing_exchange=NAS|NYS|AMS`. `session_forming.contract=uc2_session_forming_v1`; Go가 같은 `gateway_contract`와 서버 `served_at`을 확인·추가한다. 이전 N15 후보 토큰은 비활성이다. identity·활성 세션·거래일·nullable forming_bar·상태/사유·가격 기준·창·개수·API 세대·데이터 기준시각·관측 시각·만료를 한 객체로 교체한다.
- 프리/주간 `completion`은 네 조건과 `reached_start/end`, `first_trade_ts`, `window_start/end`, `api_authority_before`, `request_generation`, `completed_at`을 담는다. `pagination_complete`는 공급자 종료 신호가 필요하다. 종료된 명시 범위 조회의 요청 하한은 거래 행이 없어도 관측 범위의 하한이며 완전성 보증이 아니다. 파싱 실패·비정상 OHLCV·상충 중복은 별도 진단/행 격리로 남기고 정상 수신 봉 전체를 가리지 않는다.
- `data_as_of`/`provider_as_of=null`, 사유 `provider_asof_unknown`. `observed_at`/`completed_at`은 조회 완료·취득 시각이며 거래 시각이 아니다. `verified_no_trade_count=0`.
- 보관된 1m `chart_observation` 및 `desk_chart.api_observation` 진단 형식은 `uc2_api_observation_v1`이다. `sessions[]`는 기존 세션 입력의 전 세션 창(daytime/premarket/regular/after)을 각각 판정한다. D용 활성 세션 집계와 구별하며 세션 전환 때 지난 세션 배열을 삭제하지 않는다. 아직 시작되지 않은 창은 `complete=false`다. 저장본 병합 전 API 응답만 판정에 쓴다. 원천 1m가 없는 다른 N분 응답은 이 계약을 발명하지 않는다(UC-5는 이 1m 계약을 소비한다).
- 정책 공백은 같은 identity의 `last_observed_prefix`만 보존하며 값·창 끝·기준시각·취득시각을 갱신하지 않는다. 세션 변경/휴장/오류·파싱 실패는 이전 값이 신규 정상 봉이 되지 못한다. 공백 밖 탐지 불가능한 공급 누락은 관측 집계에 포함될 수 있다.

## 시간·캐시·소켓

API/소켓 분할은 **첫 페이지 요청 시각의 분 내림**이다. 페이지가 다음 분에 끝나도 경계를 옮기지 않는다. API 닫힌 분은 소켓으로 수정하지 않는다. 경계 이후 1m는 소켓 단독 부분 수신 표시(`socket_partial`)이며 API 값으로 시드·거래량 합산하지 않는다. 이전 요청 세대, 이전 세션, 역행 분, 동일 프레임 중복을 거부한다. 공급자 미확정 D의 기존 정규 틱 계약은 유지한다.

캐시 세대는 core/Go `v10uc2`. D F는 core 본문 캐시에 넣지 않고 매 응답에 부착한다. Go와 두 프런트 캐시는 서버 만료를 넘기지 못한다. 브라우저는 monotonic 경과시간으로 수명을 소비한다. 만료는 현재 권위·완전성 진단을 갱신하고 이미 받은 봉을 지우는 근거로 쓰지 않는다. 별도 주기 폴을 신설하지 않는다. 재접속/세션 전환은 `validation=reconnect|session_transition`을 전달하고 모든 차트 캐시를 우회해 재완주한다. 늦은 결과는 요청 순서와 identity로 거부한다.

## 호출 예산·후속 소유

차트는 기존 coordinator의 브로커 조회 한도를 사용한다. 별도 차트 토큰 예산·환경 설정·예산 소진 거부는 제거한다. 검증 문맥의 egress `max_physical_attempts=1`과 기존 공급자 실패·재시도 처리는 유지한다. 재접속·요청 세대·시각·선택 세션의 의미는 유지하며, 진단 실패가 이미 받은 정상 봉을 가리지 않는다.

- UC-3: 최초 API 응답을 추가 호출 없이 대조에 재사용한다. 교정 intent/journal은 이 작업에 없다. 재수집은 기존 background ingestion 예산을 사용한다. 저장본 전용 행은 `store_only_unresolved`로 유지한다.
- UC-4: 기존 60초 폴을 교체할 때 `validation=periodic`을 사용한다. 꼬리 검증 범위가 이전 prefix와 이어질 때만 경계를 전진해야 한다. 이 작업은 주기 점검·journal을 구현하지 않는다.
- UC-5: 국장·미장 분봉·일봉에서 세션/요청 범위의 무거래 자리를 `-`로 표시한다. 첫 체결 전과 세션 전체 무거래도 포함하며 달력 확정·API 완주를 요구하지 않는다. 빈 자리는 표시 전용이고 추정 OHLCV·저장·공식 지표·전략·백테스트 입력을 만들지 않는다. N분봉은 실제 행만 집계하며 전체 빈 버킷에는 값이 없다. 봉 차트의 `-` 화면 인수는 WTS 소유이며 이 저장소에는 봉 차트 소비자가 없다. 새 표시 슬롯 응답을 추가하지 않는다. today 조회는 달력이 없거나 Unknown·KnownClosed여도 받은 행을 기존 라벨로 집계해 반환하며 달력 기대/증명 필드는 비워 두고 진단을 유지한다. 이 문서 개정은 WTS 화면 검증 완료를 뜻하지 않는다.

실제 LS 호출/운영 표본 측정은 수행하지 않는다. g3203 비압축 500행 상한의 실측과 g3204 확장세션 포함 여부는 기존 미확인으로 남는다.
