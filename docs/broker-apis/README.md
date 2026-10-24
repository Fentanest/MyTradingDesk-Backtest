# API 명세 인덱스

이 디렉터리는 브로커 원본 대조 자료와 그 해설만 보관합니다. 한국어 문서가 유지 정본이고,
2026-06-04에 멈춘 영문 3개는 동결 이력으로만 남깁니다. 내부 서비스 표면은 아래 링크와
context-service 라우트 목록에서 찾으며, `docs/open-trading-api/`와 생성물 `openapi.yaml`은
통합·이동·수기 편집 대상이 아닙니다.

## 브로커 원본 포털

| 브로커 | 원본 포털 | 최종 대조 | 대조 결론 |
| --- | --- | --- | --- |
| Toss | [개발자 문서](https://developers.tossinvest.com/docs) · [OpenAPI JSON](https://openapi.tossinvest.com/openapi-docs/latest/openapi.json) | 2026-10-03 | OpenAPI v1.2.19 판올림(조건주문 수정 설명 보강·OAuth 400 에러 상세화), AsyncAPI 동일 ([대조 근거](./broker-api-changes-20261003-ko.md)) |
| Kiwoom | [REST API 가이드](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) | 2026-10-03 | API ID 345개 유지, 차트 6종에 `upd_rt`·`upd_stkpc_tp` 추가, `usa20590` 단위 정정, 공지 50건 및 주요 본문·첨부 전수 확보 ([대조 근거](./broker-api-changes-20261003-ko.md)) |
| LS증권 | [OpenAPI 서비스](https://openapi.ls-sec.co.kr/apiservice) | 2026-10-03 | 41개 그룹 유지, TR 364개→368개 (+4 TR 해외주식 추가), 9/28 공지 및 표본 TR 10종 해시 동일 ([대조 근거](./broker-api-changes-20261003-ko.md)) |
| KIS | [API 서비스](https://apiportal.koreainvestment.com/apiservice-summary) | 2026-10-03 | 엑셀 360시트 유지(2개 시트 셀 값 변경), 공식 GitHub 웹소켓 예제 11개 파일 보강, 공지 신규 0건 ([대조 근거](./broker-api-changes-20261003-ko.md)) |
| DB증권 | [OpenAPI 서비스](https://openapi.dbsec.co.kr/apiservice) | 2026-09-24 | 19개 그룹 166개 API 구조·필드 명세 ([정본](./dbsec-openapi-structure-and-functional-spec-ko.md)) |

### Toss

| 파일 | 상태·용도 | 원본 | 최종 대조 |
| --- | --- | --- | --- |
| [`toss-open-api-structure-and-functional-spec-ko.md`](./toss-open-api-structure-and-functional-spec-ko.md) | 유지 정본; 공식 REST 구조·스키마 해설 | [개발자 문서](https://developers.tossinvest.com/docs) | 2026-10-03 |
| [`toss_openapi.json`](./toss_openapi.json) | 원본 대조 스냅샷; v1.2.19, SHA-256 `7588debd…e295f03` | [canonical OpenAPI](https://openapi.tossinvest.com/openapi-docs/latest/openapi.json) | 2026-10-03 |
| [`toss_asyncapi.json`](./toss_asyncapi.json) | 원본 대조 스냅샷; 41,523바이트, SHA-256 `13025105…231282e` | [AsyncAPI](https://openapi.tossinvest.com/openapi-docs/latest/asyncapi.json) | 2026-10-03 |

공식 LLM 인덱스의 유효한 포인터는 [overview](https://openapi.tossinvest.com/openapi-docs/overview.md),
[Markdown API reference](https://openapi.tossinvest.com/openapi-docs/latest/api-reference/README.md),
[OpenAPI](https://openapi.tossinvest.com/openapi-docs/latest/openapi.json),
[AsyncAPI](https://openapi.tossinvest.com/openapi-docs/latest/asyncapi.json)로 흡수했습니다.

### Kiwoom

| 파일 | 상태·용도 | 원본 | 최종 대조 |
| --- | --- | --- | --- |
| [`kiwoom-rest-api-structure-and-functional-spec-ko.md`](./kiwoom-rest-api-structure-and-functional-spec-ko.md) | 유지 정본; 2026-10-03 사본과 비교한 REST·WebSocket 구조와 기능 해설 | [REST API 가이드](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) | 2026-10-03 |
| [`kiwoom-rest-api.xlsx`](./kiwoom-rest-api.xlsx) | 공식 워크북 원본; 브로커 API 코드 근거로 존치 | [REST API 가이드](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) | 2026-09-19 |
| [`kiwoom-rest-api-structure-and-functional-spec.md`](./kiwoom-rest-api-structure-and-functional-spec.md) | 동결 영문판; 현행 판단에 사용하지 않음 | [REST API 가이드](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) | 정본 2026-10-03 · 영문판 동결 2026-06-04 |

### LS증권

| 파일 | 상태·용도 | 원본 | 최종 대조 |
| --- | --- | --- | --- |
| [`ls-sec-openapi-structure-and-functional-spec-ko.md`](./ls-sec-openapi-structure-and-functional-spec-ko.md) | 유지 정본; 인증·TR·세션 구조 해설 | [OpenAPI 서비스](https://openapi.ls-sec.co.kr/apiservice) | 2026-10-03 |
| [`ls-sec-openapi-full-catalog-ko.md`](./ls-sec-openapi-full-catalog-ko.md) | 그룹·TR 전체 카탈로그 (368 TR) | [OpenAPI 서비스](https://openapi.ls-sec.co.kr/apiservice) | 2026-10-03 |
| [`ls-sec-openapi-tr-field-spec-ko.md`](./ls-sec-openapi-tr-field-spec-ko.md) | 사람이 읽는 전체 TR 필드 명세 원본 | [OpenAPI 서비스](https://openapi.ls-sec.co.kr/apiservice) | 2026-10-03 |
| [`ls-sec-openapi-tr-field-spec.json`](./ls-sec-openapi-tr-field-spec.json) | 기계 판독용 raw TR 필드 원본 | [OpenAPI 서비스](https://openapi.ls-sec.co.kr/apiservice) | 2026-10-03 |

마지막 두 LS 파일은 열린 외부 게이트와 주문·시세 구현이 참조하는 「브로커 API 원본」 근거이므로
크기와 무관하게 파일명 그대로 존치합니다.

### KIS

| 파일 | 상태·용도 | 원본 | 최종 대조 |
| --- | --- | --- | --- |
| [`kis-domestic-bond-daily-chart-api-spec-ko.md`](./kis-domestic-bond-daily-chart-api-spec-ko.md) | 장내채권 일봉 `FHKBJ773701C0` query·연속조회 정본 | [API 서비스](https://apiportal.koreainvestment.com/apiservice-summary) · [공식 사용자 예제](https://github.com/koreainvestment/open-trading-api/blob/main/examples_user/domestic_bond/domestic_bond_functions.py) | 2026-09-02 |
| [`kis-open-trading-api-original-structure-and-functional-spec-ko.md`](./kis-open-trading-api-original-structure-and-functional-spec-ko.md) | 유지 정본; KIS 원본 샘플 저장소 구조·기능 해설 | [API 서비스](https://apiportal.koreainvestment.com/apiservice-summary) | 2026-10-03 |
| [`kis-open-trading-api-original-structure-and-functional-spec.md`](./kis-open-trading-api-original-structure-and-functional-spec.md) | 동결 영문판; 현행 판단에 사용하지 않음 | [API 서비스](https://apiportal.koreainvestment.com/apiservice-summary) | 정본 2026-10-03 · 영문판 동결 2026-06-04 |


### DB증권

| 파일 | 상태·용도 | 원본 | 최종 대조 |
| --- | --- | --- | --- |
| [`dbsec-openapi-structure-and-functional-spec-ko.md`](./dbsec-openapi-structure-and-functional-spec-ko.md) | 현행 정본; 공개 API 구조·기능 | [DB증권 OpenAPI 서비스](https://openapi.dbsec.co.kr/apiservice) | 2026-09-24 |
| [`dbsec-openapi-tr-field-spec-ko.md`](./dbsec-openapi-tr-field-spec-ko.md) | API별 필드 전수표 | [DB증권 OpenAPI 서비스](https://openapi.dbsec.co.kr/apiservice) | 2026-09-24 |
| [`dbsec-openapi-tr-field-spec.json`](./dbsec-openapi-tr-field-spec.json) | 공개 API 원본 JSON 스냅샷 | [DB증권 OpenAPI 서비스](https://openapi.dbsec.co.kr/apiservice) | 2026-09-24 |

## 비교 문서

| 파일 | 상태·용도 | 원본 | 최종 대조 |
| --- | --- | --- | --- |
| [`4-broker-detailed-comparison-ko.md`](./4-broker-detailed-comparison-ko.md) | 4사 비교 유지 정본; LS SOR 오기 정정 | [Toss](https://developers.tossinvest.com/docs) · [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [LS](https://openapi.ls-sec.co.kr/apiservice) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) | 2026-09-04 |
| [`broker-api-changes-20261003-ko.md`](./broker-api-changes-20261003-ko.md) | 2026-10-03 공개 명세·공지 전수 재대조 | [Toss](https://developers.tossinvest.com/docs) · [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [LS](https://openapi.ls-sec.co.kr/apiservice) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) | 2026-10-03 |
| [`broker-api-changes-20260924-ko.md`](./broker-api-changes-20260924-ko.md) | 2026-09-24 공개 명세·공지 재대조 | [Toss](https://developers.tossinvest.com/docs) · [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [LS](https://openapi.ls-sec.co.kr/apiservice) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) | 2026-09-24 |
| [`broker-api-changes-20260919-ko.md`](./broker-api-changes-20260919-ko.md) | 2026-09-19 4개 증권사 API 변경 명세 | [Toss](https://developers.tossinvest.com/docs) · [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [LS](https://openapi.ls-sec.co.kr/apiservice) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) | 2026-09-19 |
| [`attachments/MANIFEST.md`](./attachments/MANIFEST.md) | 2026-09-19·24·10/03 수집 원본(KIS 전체 문서 엑셀, Kiwoom 명세 JSON, Toss OpenAPI/AsyncAPI, GitHub 샘플 zip, LS TR property 원본)의 URL·시각·SHA-256과 미확보 목록 | 각사 포털·GitHub | 2026-10-03 |
| [`sor-routing-delta-briefing-20260904-ko.md`](./sor-routing-delta-briefing-20260904-ko.md) | KIS·키움·LS·Toss SOR field, mock serializer, 사전 차단 델타 | [Toss](https://developers.tossinvest.com/docs) · [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [LS](https://openapi.ls-sec.co.kr/apiservice) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) + 로컬 SHA-256 | 2026-09-04 |
| [`toss-vs-kiwoom-ls-kis-comparison-ko.md`](./toss-vs-kiwoom-ls-kis-comparison-ko.md) | 통합 이전 비교 이력; 4사 정본으로 superseded | [Toss](https://developers.tossinvest.com/docs) · [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [LS](https://openapi.ls-sec.co.kr/apiservice) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) | 정본 2026-09-19 |
| [`kiwoom-vs-kis-detailed-capability-comparison-ko.md`](./kiwoom-vs-kis-detailed-capability-comparison-ko.md) | 통합 이전 비교 이력; 4사 정본으로 superseded | [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) | 정본 2026-09-19 |
| [`kiwoom-vs-kis-detailed-capability-comparison.md`](./kiwoom-vs-kis-detailed-capability-comparison.md) | 동결 영문 비교 이력; 4사 정본으로 superseded | [Kiwoom](https://openapi.kiwoom.com/guide/apiguide?dummyVal=0) · [KIS](https://apiportal.koreainvestment.com/apiservice-summary) | 정본 2026-09-19 · 영문판 동결 2026-06-04 |

## 브로커 외 표면

| 파일 | 표면·용도 | 원본 | 최종 대조 |
| --- | --- | --- | --- |
| [`alpha-vantage-api-spec-ko.md`](./alpha-vantage-api-spec-ko.md) | Alpha Vantage transcript·무료 한도·비권위 로컬 카운터 계약 | [공식 API 문서](https://www.alphavantage.co/documentation/) · [공식 FAQ](https://www.alphavantage.co/support/) | 2026-09-01 |
| [`finnhub-api-spec-ko.md`](./finnhub-api-spec-ko.md) | Finnhub 무료·유료 API와 context-service 배선 | [공식 Swagger](https://finnhub.io/static/swagger.json) | 2026-08-19 |
| [`toss-internal-web-api-reusable-structures-ko.md`](./toss-internal-web-api-reusable-structures-ko.md) | 비공식 Toss WTS read 구조; 공식 API와 분리 | [tossinvest-cli](https://github.com/JungHoonGhae/tossinvest-cli) | 2026-06-04 |

## 내부 서비스 API

| 서비스 | 명세가 사는 곳 | 범위 |
| --- | --- | --- |
| Core-Engine | [`core-engine-rust/src/main.rs`](../../apps/open-trading-api/core-engine-rust/src/main.rs) | Axum 전체 라우트 등록 정본 |
| Context-Service | [`context-service/service/app.py`](../../apps/context-service/service/app.py) · 아래 현행 목록 | FastAPI 전체 라우트 31개 |
| Gateway | [`api-gateway-go/main.go`](../../apps/open-trading-api/api-gateway-go/main.go) | Fiber 전체 등록 정본 |

BT-P2-F4에서 런타임 소비 없는 KIS registry/OpenAPI 생성 사슬을 은퇴했습니다.
Gateway 등록 정본은 위 `main.go`이며, 과거의 생성 카탈로그는 현역 경로가 아닙니다.
보존 정책: `x-runtime-market-data-policy: store-cache-ls-official-source`,
`x-kis-registry-runtime-use: explicit-manual-compatibility-only`. 일반 UI·worker·TradingAgents·
백테스트는 store/cache·LS를 사용하며 KIS 시세를 자동 보충하지 않습니다.

### Context-Service 현행 라우트 (31개)

`service/app.py`의 FastAPI decorator를 2026-09-01 HEAD 기준으로 재측정했습니다. 아래 목록은
`scripts/verify-context-api-index.py --check`가 소스와 별도로 대조합니다.

<!-- context-service-routes:start -->
| 분류 | 라우트 | 용도 |
| --- | --- | --- |
| 운영 | `POST /api/ops/source-maintenance/start` | 소스 유지보수 진입 |
| 운영 | `GET /api/ops/source-maintenance/status` | 유지보수·SEC rate gate 상태 |
| 운영 | `POST /api/ops/source-maintenance/end` | 소스 유지보수 종료 |
| 운영 | `POST /api/ops/sec/recovery-probe` | SEC 격리 복구 probe |
| 운영 | `POST /api/ops/cftc/refresh` | CFTC 명시 갱신 |
| 헬스 | `GET /health/live` | 프로세스 liveness |
| 헬스 | `GET /health/ready` | 서비스 readiness |
| 헬스 | `GET /health` | 기존 health alias |
| 헬스 | `GET /health/sources` | 시장·소스 카탈로그 |
| 헬스 | `GET /health/profiles` | 수집 profile 상태 |
| 헬스 | `GET /health/board` | 보드 진단 상태 |
| 진단 | `GET /diagnostics/credential-status` | 호출 없는 owner-sanitized 자격증명 상태 |
| 진단 | `POST /diagnostics/credentials/{credential_id}/validate` | Gateway operator 경유 고정 읽기 검증 |
| 캐시 | `GET /api/cache/instruments/{market}/{symbol}` | 종목 profile 조회 |
| 캐시 | `POST /api/cache/instruments` | 종목 profile upsert |
| 캐시 | `GET /api/cache/breakeven/{account_scope}/{market}/{symbol}` | 계좌 종목 손익분기 조회 |
| 캐시 | `POST /api/cache/breakeven` | 계좌 종목 손익분기 upsert |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/bundle` | 전체·scope bundle 조회 |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/updates` | 저장 revision 경량 poll |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/headlines` | 뉴스 panel |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/community` | 커뮤니티 panel |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/financials` | 재무 panel |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/reports` | 브로커 리포트 panel |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/official` | 공식 공시 panel |
| 컨텍스트 조회 | `GET /api/context/{market}/{ticker}/company-overview` | 기업개요 panel |
| 컨텍스트 조회 | `GET /sources/{market}/{ticker}/{source_scope}` | panel source 호환 alias |
| 컨텍스트 제어 | `POST /api/context/{market}/{ticker}/refresh` | bundle 강제 갱신 |
| 컨텍스트 제어 | `POST /api/context/{market}/{ticker}/prefetch` | 선택 scope 사전 적재 |
| NPS | `GET /api/nps/holdings` | 국민연금 보유 현황 |
| NPS | `GET /api/nps/briefing` | 국민연금 변동 briefing |
| NPS | `POST /api/nps/refresh` | 국민연금 자료 갱신 |
<!-- context-service-routes:end -->
