# 체결통보 전달 계약 (F2-1)

> BT-P4 범위 정정 (2026-10-25 Codx): WTS 체결통보의 보존 계약이다. 캔들 저장소에는 주문·체결통보·LS feed·Redis 경로가 없으므로 아래 전환·롤백 절차를 실행하지 않는다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

피드가 LS·KIS 주문 키의 체결통보를 Redis에 게시하고, 게이트웨이가 코어에 내부 SSE로 전달한다. 이 문서는 피드 게시자와 코어 소비자가 같은 필드와 실패 의미를 사용하기 위한 계약이다. 대상 provider는 `ls`, `kis`뿐이다.

## Redis

| 키 | 종류 | 내용 |
|---|---|---|
| `md:fill:{provider}` | Pub/Sub 채널 | 통보 한 건의 JSON 원문을 `PUBLISH` |
| `md:fill:{provider}:recent` | LIST | 같은 JSON을 오래된 순서로 `RPUSH`, `LTRIM -1000 -1`로 최대 1,000건 유지. TTL 없음 |
| `md:fill:status:{provider}` | HASH | 피드가 5초마다 갱신하고 TTL 20초를 설정 |

통보 JSON은 `{"provider":"ls","tr_cd":"SC1","recv_ts":1790208000000,"seq":1,"session_id":"feed-session-1","body":{...}}` 형식이다. `tr_cd`는 LS `SC1`·`AS1`, KIS `H0STCNI0`·`H0GSCNI0` 중 하나다. `recv_ts`는 **숫자 Unix 밀리초**, `seq`는 세션 안에서 증가하는 정수, `session_id`는 재연결 때 달라지는 세션 식별자다. LS `body`는 원문 컬럼 맵이다. KIS `body`는 피드가 복호화한 평문 브로커 컬럼(예: `ACNT_NO`, `ODER_NO`, `CNTG_YN`, `CNTG_QTY`, `CNTG_UNPR`)과 `raw_body`(평문 `^` 레코드)를 함께 담는다. 피드는 정규화 필드를 만들지 않는다. 코어 GatewaySource가 소켓 경로의 `kis_ws::decode_notice_fields`와 같은 컬럼→`Notice` 파서를 사용해 `data.is_fill`·주문·계좌·수량·가격·접수/거절 의미를 정규화한다. 게시자·중계자·소비자는 계좌번호 등 민감한 body를 로그에 남기지 않는다.

상태 HASH 필드는 `session_state`, `registered_at`, `last_notice_at`, `gap_since`, `session_id`, `registrations`다. `session_state=registered`일 때만 등록 완료로 본다. 세 시각 필드는 **십진 Unix 밀리초 문자열**이며 아직 발생하지 않은 시각은 `"0"`이다. `registrations`는 등록된 TR의 **JSON 배열 문자열**(예: `["SC1","AS1"]`)이다. 코어가 이전 쉼표 구분 문자열을 읽는 것은 하위 호환이며 피드의 게시 형식이 아니다. 피드 정지나 Redis 축출로 HASH가 없으면 등록 완료로 간주하지 않는다.

## 내부 SSE

`GET /internal/fills/stream?provider=ls|kis`는 api-gateway의 루트 경로다. `/api` 그룹과 web-gateway nginx에 등록하지 않는다. 코어는 `API_GATEWAY_INTERNAL_URL`로 api-gateway에 직접 접속한다.

게이트웨이는 Redis 구독 확인을 마친 뒤 `recent`의 마지막 200건을 오래된 순서로 재생하고, 그 사이에 들어온 실시간 메시지를 이어서 보낸다. 같은 `(session_id, seq)`의 최근 4,096개 키를 한 SSE 접속 안에서 중복 제거한다. 이 창보다 오래된 항목·재접속·Redis 축출에는 영속 중복 제거를 약속하지 않는다. 원장의 기존 체결 ID 중복 방지가 최종 방어다. 잘못된 통보·다른 provider 통보는 버린다.

| SSE event | `data` JSON | 시점 |
|---|---|---|
| `notice` | 위 통보 JSON 전체(계좌 정보가 든 `body` 포함) | 재생 및 실시간 |
| `status` | 상태 HASH의 모든 필드에 `provider`·`present`를 더한 객체 | 재생 직후, 이후 HASH 내용이 바뀌면 |
| `hb` | `{"t":<Unix epoch milliseconds>}` | 5초마다 |

게이트웨이는 아래 필드의 값과 타입을 바꾸지 않고 통과시킨다. `notice`는 전체 JSON을 SSE `data`로 쓰며 JSON 직렬화 과정에서 공백은 달라질 수 있다. `status`는 HASH 필드를 문자열 그대로 넣는다.

| 입력 | 게이트웨이 검사·통과 | 코어 소비 |
|---|---|---|
| `notice.provider`, `tr_cd` | 요청 provider 일치·비어 있지 않은 TR 확인 후 원문 통과 | provider·LS SC1/AS1 또는 KIS H0STCNI0/H0GSCNI0 확인 |
| `notice.recv_ts`, `seq`, `session_id` | `recv_ts` 존재·`seq` u64·비어 있지 않은 세션 식별자 검사; 원문 통과. `(session_id,seq)`는 접속별 중복 제거 키 | `recv_ts` 숫자 i64, `seq` u64, 비어 있지 않은 `session_id`로 읽어 이벤트 메타에 보존 |
| `notice.body` | 존재 여부 검사 후 원문 통과 | LS 원문 `header/body`로 감싸거나 KIS 평문 컬럼을 공통 파서로 정규화 |
| `status` HASH 필드 | `provider`, `present` 추가; 나머지 필드 문자열 그대로 통과 | `session_state`, `registrations`로 등록 판정; 시각 필드는 전달 상태 증거 |

`present=false`는 상태 HASH 부재를 뜻한다. 상태 조회 오류에는 `error=status_read_failed`가 추가된다. 코어는 `session_state`가 `registered`가 아니거나 SSE가 끊기거나 hb가 15초 동안 오지 않으면 소스가 닫힌 것으로 처리한다. 구독 또는 재생 조회 실패 시 게이트웨이는 스트림을 종료하여 코어가 재접속·대사를 시작하게 한다.

## HMAC 인증

두 서비스의 `FILL_STREAM_SECRET_FILE`은 같은 비밀 파일 경로를 가리킨다. compose에서는 둘 다 기존 `/run/secrets/ls_coordinator_api_gateway`를 읽는다. 환경변수에는 비밀 값 자체를 싣지 않는다. 파일은 시작 때 읽으며 32바이트 미만 또는 읽기 실패면 게이트웨이는 503을 반환한다.

코어는 `X-Fill-Timestamp`에 Unix epoch **초**의 십진 문자열을 넣고, `X-Fill-Signature`에 아래 문자열의 HMAC-SHA256을 소문자 hex로 넣는다.

```text
GET\n/internal/fills/stream\nprovider=ls\n<X-Fill-Timestamp>
```

줄 사이 구분자는 한 개의 LF(`\n`)이며 마지막 LF는 없다. `method`, 경로, 인코딩을 유지한 원문 query string, 타임스탬프 순서다. `provider=kis`도 같은 방식이다. 타임스탬프가 서버 시각과 60초를 넘게 차이 나거나 서명이 틀리면 403이다. query의 바이트 순서와 인코딩을 서명 뒤 바꾸면 인증에 실패한다.

## 유실 가능 채널 + REST 대사

Redis Pub/Sub, 최근 LIST, 상태 HASH와 SSE는 내구 큐가 아니다. Redis는 저장 없이 LRU 축출될 수 있고 재접속 사이 통보가 빠질 수 있다. 200건 재생은 짧은 재접속 공백을 줄일 뿐 완전한 복구를 보장하지 않는다. 코어는 연결·상태 공백을 드러내고 기존 주문이력 REST 대사로 누락을 메운다. `seq`와 `session_id`만으로 체결 완료를 판정하지 않는다.
