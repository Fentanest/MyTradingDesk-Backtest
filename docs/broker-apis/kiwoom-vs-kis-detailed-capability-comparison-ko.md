# Kiwoom vs KIS 세부 기능 비교서

> 📌 **통합 안내:** 본 문서는 2026-08-28 부로 최신 라이브 크롤링 메타데이터가 반영된 **[4대 증권사 OpenAPI 종합 정밀 비교서](./4-broker-detailed-comparison-ko.md)**로 통합 및 고도화되었습니다. 상세 비교 및 최신 스펙은 통합 정본 문서를 참조하십시오.

동결 영문판: [Kiwoom vs KIS Detailed Capability Comparison](./kiwoom-vs-kis-detailed-capability-comparison.md) (2026-06-04 동결; 현행 비교 정본은 위 4사 문서)

## 범위와 집계 기준

이 비교서는 실제로 점검한 로컬 산출물을 기준으로 만들었습니다.

| 브로커 | 기준 소스 |
| --- | --- |
| Kiwoom | `키움 REST API 문서.xlsx`, `../kiwoom/kiwoom-rest-api`, `../kiwoom/KiwoomRestApi.Net`, 공식 웹 가이드와 라이브 메타데이터 엔드포인트 (`/guide/apiguide`, `/intro/serviceInfo`, `/m/guide/index`, `/guide/getApiInfoListAjax`, `/errorcode/getErrorCodeListAjax`) |
| KIS | `../open-trading-api-original/README.md`, `examples_llm`, `examples_user`, `kis_auth.py`, builder/backtester/MCP 관련 문서 |

집계상 주의점:

- Kiwoom은 공식 워크북에서 세기가 쉽습니다.
- Kiwoom은 이제 워크북 개수를 다시 확인해 주는 Ajax 기반 라이브 가이드 표면도 함께 갖습니다.
- KIS는 샘플 트리에서 세기가 쉽습니다.
- 따라서 이 비교는 기능 관점에서는 정확하지만, 순수 개수는 서로 다른 성격의 소스에서 나온 수치입니다.

## 1. 핵심 요약

가장 짧고 정확한 요약은 아래와 같습니다.

- Kiwoom은 국내시장 중심 API이며, 버킷형 구조와 강한 국내주식/순위/조건검색/금현물 지원이 특징입니다.
- KIS는 더 넓은 멀티자산 API 계열이며, 해외/채권/선물옵션/연금/재무/기업행위 쪽 폭이 훨씬 큽니다.
- Kiwoom의 주요 동작 선택자는 `api-id`입니다.
- KIS의 주요 동작 선택자는 URL 경로와 `tr_id`의 조합입니다.
- 두 브로커 모두 실시간, 연속조회, 모의 환경을 지원하지만 표현 방식은 상당히 다릅니다.
- Kiwoom 공식 포털은 여기에 더해 IP 허용목록, 계좌 등록, 1회성 시크릿 다운로드, WebSocket `LOGIN` / `PING` 세션 처리 같은 운영 제약도 더 명시적으로 드러냅니다.

## 2. 표면 개수 비교

### 2.1 Kiwoom 점검 표면

| 표면 | 개수 |
| --- | ---: |
| HTTP 동작 수 | 184 |
| WebSocket 동작 수 | 23 |
| 실시간 시세 피드 수 | 19 |
| 조건검색 WebSocket 호출 수 | 4 |

### 2.2 KIS 점검 표면

| 표면 | REST | WebSocket | 합계 |
| --- | ---: | ---: | ---: |
| Auth | 1 | 1 | 2 |
| Domestic stock | 130 | 25 | 155 |
| Domestic bond | 15 | 3 | 18 |
| Domestic futures/options | 23 | 20 | 43 |
| ELW | 21 | 3 | 24 |
| ETF/ETN | 5 | 1 | 6 |
| Overseas stock | 46 | 4 | 50 |
| Overseas futures/options | 31 | 4 | 35 |
| **합계** | **272** | **61** | **333** |

## 3. 아키텍처와 프로토콜 비교

| 주제 | Kiwoom | KIS | 실무적 의미 |
| --- | --- | --- | --- |
| 경로 철학 | 거친 버킷형 경로 | 기능 의미가 살아 있는 경로군 | KIS는 URL만 봐도 라우팅하기 쉬움 |
| 동작 선택자 | `api-id` 헤더 | 경로 + `tr_id` 헤더 | 브로커별 request builder가 달라야 함 |
| 조회 메서드 스타일 | 워크북상 거의 전부 `POST` | 조회는 주로 `GET`, 쓰기는 `POST` | 공용 클라이언트가 단일 verb 전제를 두면 안 됨 |
| 연속조회 | `cont-yn`, `next-key` | `tr_cont` 헤더와 재귀 follow-up | 페이지네이션 추상화는 브로커별이어야 함 |
| 성공 신호 | `return_code`, `return_msg` | `rt_cd`, `msg_cd`, `msg1` | 정규화된 오류 엔벨로프가 필수 |
| 인증 엔드포인트 | `/oauth2/token`, `/oauth2/revoke` | `/oauth2/tokenP`, `/oauth2/Approval` | KIS는 WS approval-key가 별도임 |
| 자격증명 발급 워크플로 | 공식 포털에서 IP 허용목록, 계좌 등록, 1회성 App Secret 다운로드 요구 | app key/app secret, approval key 개념은 있지만 점검한 로컬 저장소는 포털 워크플로 중심이 아님 | 시크릿 수명주기와 초기 자동화 절차가 꽤 다름 |
| 모의 환경 명명 | `is_mock`, `mockapi` | `vps`, `vops`, paper app key | 환경 매핑 용어가 다름 |
| WS payload 모델 | 공통 `REG/REMOVE` 봉투 | `tr_type`, `approval_key`, raw/realtime/system 프레임 | KIS WS 클라이언트가 운영적으로 더 무거움 |
| WS 세션 제어 | 공식 시작하기 문서에 connect 후 `LOGIN`, 수신 `PING` echo가 명시됨 | approval key 핸드셰이크와 별도 realtime/system frame 처리 | 공용 WS 런타임은 브로커별 상태기계를 가져야 함 |
| 기계 판독 가능한 가이드 메타데이터 | 공식 포털이 `apiInfo/commonHeader/apiTrIo`, `jobDevDomain`을 Ajax로 노출 | 점검한 로컬 세트는 라이브 가이드 메타데이터보다 샘플 트리 중심 | Kiwoom 문서는 포털에서 직접 수집 가능한 반면 KIS 샘플은 성격이 다름 |
| 중앙 오류코드 카탈로그 | `/errorcode/getErrorCodeListAjax`의 공식 33건 목록 존재 | 점검한 KIS 로컬 샘플 세트에서는 단일 중앙 카탈로그가 드러나지 않음 | 오류 정규화와 운영 가이드 방식이 달라질 수 있음 |
| 암호화 통보 | 점검한 Kiwoom 소스에서는 부각되지 않음 | 명시적인 AES-CBC 복호화 경로 존재 | KIS는 key/IV 수명주기 처리가 필요 |

## 4. 상세 기능 매트릭스

| 기능 | Kiwoom | KIS | 메모 |
| --- | --- | --- | --- |
| OAuth access token 발급 | 예 | 예 | 둘 다 client-credential 계열 인증 지원 |
| OAuth token 폐기 | 예 | 점검한 샘플 저장소에서는 부각되지 않음 | Kiwoom은 revoke API가 명시적 |
| 별도 WS approval-key 발급 | 점검 소스 기준 별도 단계 없음 | 예 | KIS는 `/oauth2/Approval` 사용 |
| 공식 포털 IP 허용목록 요구 | 예 | 점검한 로컬 샘플 저장소에서는 근거 없음 | Kiwoom 서비스 온보딩은 allowlist 중심 제약이 분명함 |
| 공식 포털 계좌 등록 단계 | 예 | 점검한 로컬 샘플 저장소에서는 근거 없음 | Kiwoom은 사용 가능한 API 자격을 포털 등록 절차와 강하게 묶음 |
| 공식 포털 1회성 시크릿 다운로드 | 예 | 점검한 로컬 샘플 저장소에서는 근거 없음 | Kiwoom 쪽이 시크릿 확보 절차가 더 빡빡함 |
| 국내 현금주식 주문 | 예 | 예 | 둘 다 매수/매도/정정/취소 지원 |
| 국내 신용주식 주문 | 예 | 예 | Kiwoom `신용주문`, KIS `order-credit` |
| 국내 예약주문 | 점검 소스에서 부각되지 않음 | 예 | KIS `order-resv*` |
| 국내주식 잔고/평가 | 예 | 예 | 둘 다 계좌 표면이 풍부함 |
| 국내 실현손익 이력 | 예 | 예 | 계좌/거래 질의에서 확인 가능 |
| 국내 주문가능수량/가능금액 | 예 | 예 | 둘 다 orderability 조회 보유 |
| 국내 현재가 | 예 | 예 | 핵심 공통 기능 |
| 국내 호가창 | 예 | 예 | 둘 다 실시간 호가 피드 보유 |
| 국내 체결 틱 | 예 | 예 | 둘 다 실시간 체결 피드 보유 |
| 국내 일/분/틱 차트 | 예 | 예 | 둘 다 차트군 보유 |
| 국내 주/월/년 차트 | 예 | 샘플 이름상 부분적, 일/시계열 강함 | Kiwoom 워크북은 주/월/년 차트를 명시 |
| 국내 투자자 수급 | 예 | 예 | 둘 다 투자자/기관 흐름 보유 |
| 국내 프로그램매매 | 예 | 예 | 양쪽 모두 존재 |
| 국내 순위/상위 리스트 | 예 | 예 | KIS 국내주식 순위군이 더 넓음 |
| 업종/지수 스냅샷 | 예 | 예 | 둘 다 시장/업종 뷰 보유 |
| 테마 조회 | 예 | 직접적 강조는 약함 | Kiwoom은 명시적 `theme` 카테고리 보유 |
| 공식 조건검색 | 예 | 점검 소스에서 정확한 등가물 없음 | KIS `psearch_*`는 있어도 같은 공식 실시간 조건검색 모델은 아님 |
| 공매도 추이 | 예 | 예 | 둘 다 공매도 관련 읽기 지원 |
| 대차거래 | 예 | 예 | Kiwoom `slb`, KIS `lendable_by_company` 등 |
| ETF/ETN | 예 | 예 | KIS는 `etfetn` 네임스페이스 사용 |
| ELW | 예 | 예 | 둘 다 ELW 시세/순위/실시간 보유 |
| 금현물 주문/잔고 | 예 | 점검한 KIS 샘플 저장소에서는 근거 없음 | 이 비교에서는 Kiwoom 우위 |
| 국내채권 | 점검한 Kiwoom 로컬 소스에서 근거 없음 | 예 | 이 비교에서는 KIS 전용 |
| 국내선물옵션 | 점검한 Kiwoom 로컬 소스에서 근거 없음 | 예 | 이 비교에서는 KIS 전용 |
| 해외주식 | 점검한 Kiwoom 로컬 소스에서 근거 없음 | 예 | 이 비교에서는 KIS 전용 |
| 해외선물옵션 | 점검한 Kiwoom 로컬 소스에서 근거 없음 | 예 | 이 비교에서는 KIS 전용 |
| 연금 계좌/주문 조회 | 점검한 Kiwoom 로컬 소스에서 근거 없음 | 예 | KIS 국내주식 trading namespace에 포함 |
| 재무제표/재무비율 | stock-info 응답의 제한적 밸류 필드 수준 | 예, `finance/*` 명시적 존재 | KIS가 훨씬 풍부 |
| 기업행위 / KSD 정보 | 점검한 Kiwoom 로컬 소스에서 근거 없음 | 예, `ksdinfo/*` | 이 비교에서는 KIS 전용 |
| 회원사/브로커 조회 | 예 | 예 | 둘 다 브로커/회원사 활동 표면 존재 |
| 시간외 전용 순위/시세 | 예 | 예 | 둘 다 시간외 시장 지원 |
| NXT 전용 지원 | 예 | 예 | Kiwoom은 `NXT`와 접미형 코드, KIS는 `*_nxt`, `*_total` |
| KRX+NXT 통합 뷰 | 부분적, 코드 접미와 `0D` 필드에서 확인 | 예, `total/integrated` 패턴 명시적 | KIS가 더 노골적이지만 Kiwoom도 NXT 인식이 있음 |
| 명시적 WebSocket `LOGIN` / `PING` 세션 흐름 | 예, 공식 시작하기 가이드에 문서화 | 다른 모델: approval key + 프레임 유형 처리 | WS 클라이언트 추상화가 하나의 공통 제어평면 계약을 가정하면 안 됨 |
| 중앙 공식 오류코드 카탈로그 | 예 | 점검한 샘플 저장소에서는 하나의 카탈로그로 드러나지 않음 | Kiwoom은 운영자가 바로 참조할 수 있는 단일 카탈로그를 줌 |
| 개발 메타데이터 도메인 노출 | 예, 라이브 가이드 메타데이터에 `jobDevDomain` 존재 | 점검한 로컬 샘플 저장소에서는 근거 없음 | 환경 계층 모델링이 대칭적이지 않음 |
| 실시간 주문 체결통보 | 예 | 예 | KIS는 암호화 통보 처리 경로가 추가됨 |

## 5. 대표 대응 예시

이 대응은 항상 1:1은 아닙니다. Kiwoom 한 호출이 KIS 여러 기능으로 쪼개지기도 하고, 반대 경우도 있습니다.

| Kiwoom 기능 | 가장 가까운 KIS 대응 | 차이 |
| --- | --- | --- |
| `ka10001` 주식기본정보요청 | `inquire-price`, `search_stock_info`, `finance_*`, `market-cap` | KIS는 기본정보, 시세, 펀더멘털이 여러 경로로 분산됨 |
| `kt10000` 주식 매수주문 | `order_cash` | 목적은 유사하지만 파라미터 어휘가 다름 |
| `kt10006` 신용 매수주문 | `order_credit` | 목적은 비슷하고 KIS는 국내주식 trading 아래 둠 |
| `ka10079/80/81...` 차트군 | `inquire-time-itemchartprice`, `inquire-daily-itemchartprice` | KIS는 경로 의미 분해가 더 세밀함 |
| `0D` 주식호가잔량 | `asking_price_krx`, `asking_price_nxt`, `asking_price_total` | KIS는 시장 변형을 별도 실시간 함수로 분리 |
| `ka10171~ka10174` 조건검색 | `psearch_title`, `psearch_result` 정도가 인접 | 점검 소스 기준 정확한 KIS 등가물은 확인되지 않음 |
| 금현물 주문/잔고/차트 | 근거 없음 | 이 로컬 비교에서는 Kiwoom 전용 |
| Kiwoom 국내주식 전용 순위군 | KIS 국내 + 해외 순위군 | KIS가 시장 범위가 더 넓음 |

## 6. 고유 강점과 결손

### 6.1 점검한 로컬 소스 기준 Kiwoom 쪽 강점

- 공식 조건검색 워크플로
- 금현물 거래/잔고 지원
- 더 단순한 버킷형 국내 API 구조
- 공식 워크북에 드러난 조밀한 국내 오더북 필드맵
- 워크북과 맞물리는 라이브 Ajax 가이드 메타데이터
- IP 허용목록, 계좌 등록, 1회성 시크릿 다운로드 같은 명시적 포털 운영 제약
- 중앙 오류코드 카탈로그와 `LOGIN` / `PING` WebSocket 제어 흐름
- 해외가 범위 밖일 때 정규화하기 쉬운 국내주식 중심 표면

### 6.2 점검한 로컬 소스 기준 KIS 쪽 강점

- 국내채권 지원
- 국내선물옵션 지원
- 해외주식 지원
- 해외선물옵션 지원
- 연금 계좌/주문 질의
- 명시적 재무제표 및 재무비율 API
- KSD 기업행위/상장정보 API
- 별도 WebSocket approval-key 흐름
- 암호화 실시간 통보 처리
- LLM 순회에 맞춘 AI 친화적 MCP 및 예제 배치

### 6.3 공통 강점

- 강한 국내주식 계좌/주문/시세 표면
- 실시간 시세/호가/체결 피드
- 연속조회 지원
- 모의 환경
- ETF와 ELW 지원
- 투자자 수급 및 순위 데이터
- 시간외 지원

## 7. `mytradingdesk` 관점에서의 의미

둘 다 같은 실행/리포팅 계층으로 추상화하려면, 가장 깔끔한 공통 모델은 path 기반이 아니라 capability 기반이어야 합니다. 최소한 아래 축으로 정규화하는 편이 낫습니다.

| 추상화 축 | 중요한 이유 |
| --- | --- |
| `broker` | Kiwoom과 KIS는 전송 모양이 너무 다름 |
| `asset_class` | 점검한 소스 기준 KIS가 훨씬 많은 자산군을 가짐 |
| `market_scope` | `KRX`, `NXT`, 통합, 해외 거래소 |
| `transport` | HTTP 조회/쓰기 vs 실시간 WS |
| `continuation_model` | `cont-yn/next-key` vs `tr_cont` |
| `order_style` | 현금, 신용, 예약, 선물옵션, 채권 |
| `notice_encryption` | 특히 KIS에서 중요 |
| `account_product` | 주식, 선물옵션, 연금 등 |

이 프로젝트만 놓고 보면:

- 다른 국내 브로커 어댑터가 필요하면 Kiwoom이 KIS를 보완할 수 있습니다.
- 해외, 채권, 파생이 필요하면 여전히 KIS가 더 넓은 기반입니다.
- 자동 진입/청산 공통 파이프라인을 만들 때도 조건검색, 예약주문, 통보 암호화는 “보편 기능”이 아니라 브로커별 옵션 기능으로 봐야 합니다.

## 8. 결론

이 비교의 결론은 “어느 브로커가 더 좋다”가 아니라 “어느 브로커가 어떤 형태로 설계돼 있느냐”입니다.

- Kiwoom은 더 타이트하고, 워크북 중심이며, 공식 조건검색과 금현물을 포함한 국내주식 중심 자동화에 강합니다.
- KIS는 더 넓고, 코드 카탈로그 중심이며, 멀티자산 확장과 해외 범위, 주변 도구 생태계까지 고려하면 훨씬 폭이 큽니다.

`mytradingdesk` 관점의 가장 안전한 결론은 아래와 같습니다.

- KIS는 넓은 표면을 가진 주 브로커 모델로 유지하고
- Kiwoom은 다른 전송 계약을 가진 국내 어댑터로 취급하며
- 정규화는 raw endpoint 이름이 아니라 capability class 기준으로 진행하는 편이 좋습니다.
