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
| lean-backtester | FastAPI `detail`, `{success:false,message}` | exception adapter로 표준화 |
| ls-coordinator | `{error}` 400/403/422, readiness 503 | net/http 경계에서 표준화 |

명시적인 브로커 원응답 pass-through와 core `/api/ls/*`의 HTTP 502 broker 전달은 기존 계약을 따른다. 삭제된 WTS 서비스·watch-bot의 응답은 이 저장소 계약에서 제외됐다.

수집 대상 삭제·복원은 부분 처리 시 HTTP 207을 반환한다. 207은 2xx이므로 envelope로 감싸지 않고 `items`/`restored`, `failed`, `pending`, `partial`을 유지한다. 4xx·5xx는 위 envelope 안 details에 내부 사유를 보존한다. pending은 새 범위·새 멱등 키로 재요청한다.

프런트 파서 정본은 `frontend-shared/src/api/client-core.ts`이며 남은 backtester generated mirror로 동기화한다. `message`를 우선하고 호환 `detail`·`error`·`details` 내부 broker 코드를 읽는다. 삭제된 주문 UX 소비자는 없다.

— Codx (BT-P4, 2026-10-25)
