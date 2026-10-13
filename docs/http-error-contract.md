# HTTP 오류 응답 계약

Track 12 1단계는 HTTP 비-2xx 응답만 `{"code","message","details"}`로 맞춘다. 세 필드는 항상
존재하고 `message`는 비어 있지 않아야 한다. `details`는 이행 전 응답의 진단 필드·FastAPI validation
목록을 보존하며 값이 없으면 `null`이다. 실행 fixture 정본은
`apps/open-trading-api/contracts/http-error-contract.json`이다.

| HTTP | 표준 `code` |
|---:|---|
| 400 | `invalid_request` |
| 401 | `unauthorized` |
| 403 | `forbidden` |
| 404 | `not_found` |
| 405 | `method_not_allowed` |
| 409 | `conflict` |
| 422 | `validation_error` |
| 429 | `rate_limited` |
| 500 | `internal_error` |
| 502 | `upstream_error` |
| 503 | `service_unavailable` |
| 504 | `upstream_timeout` |

| 서비스 | 이행 전 대표 형태 | 1단계 처리 |
|---|---|---|
| api-gateway | `{status:"error",message}`, Fiber error, text | 표준 envelope; 명시 broker raw만 보존 |
| core-engine | `{status,message}`, `{success:false,message}`, `{error}` | 표준 envelope; `/api/ls/*` 502만 broker 전달로 보존 |
| context-service | FastAPI `detail` 문자열/객체/목록, maintenance 409 | exception adapter로 표준화 |
| tradingagents-web | FastAPI `detail`, unhandled 500 | exception adapter로 표준화 |
| lean-backtester | FastAPI `detail`, `{success:false,message}` | exception adapter로 표준화 |
| ls-coordinator | `{error}` 400/403/422, readiness 503 | net/http 경계에서 표준화 |
| ls-market-feed | reconnect `{status,error}`, readiness 503 | net/http 경계에서 표준화 |
| market-screener | readiness `{status,redis}` 503 | net/http 경계에서 표준화 |

제외 표면은 watch-bot HTTP 200 in-band `{status,message}`, 명시적인 브로커 원응답 pass-through,
core-engine `/api/ls/*`의 HTTP 502 broker 전달, R4.2 unreadable workspace와 R4.3 write failure다.
마지막 둘은 저장 실패를 성공으로 강등하지 않는 기존 fail-closed 동작과 200 in-band 응답을 함께
보존한다.

프론트 공용 파서는 표준 `message`를 우선하고, 이행 호환으로 문자열/객체 `detail`, `error`, 표준
`details` 안의 `error_code`·`rsp_cd`·`msg_cd`·`rt_cd`를 읽는다. 정본 입력은
`frontend-shared/src/api/client-core.ts`이며 sync script가 두 Next 앱의 generated mirror를 갱신한다.
주문 UX의 broker-code 분기는 `strategy_builder/frontend/src/lib/api/mutation-error.ts`가 같은 정규화
결과를 소비한다.
