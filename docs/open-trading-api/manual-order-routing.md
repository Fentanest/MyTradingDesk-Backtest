# 수동 주문 확인과 LS 거래소 계약

> BT-P4 범위 정정 (2026-10-25 Codx): WTS 수동 주문의 보존 계약이다. 캔들 저장소는 주문 라우트·전송 코드를 제거했으며 아래 UX·API·Redis projection을 제공하지 않는다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

> 과거 봉은 C와 confirmed 증거를 요구한다. 실시간 주문은 N1의 규정 투영을 N2의 basis와 함께 소비한다. 규정 투영은 봉 확정·N7 due의 증거가 아니다.

Go `BrokerCapabilities.RoutingMode`가 `sor_supported | explicit_exchange | account_level`의 정본이다. 국장 LS 선택기는 조회 탭과 독립이며, 주문 capability가 허용한 거래소만 선택한다.

| 경로 | 역할 |
| --- | --- |
| `GET /api/markets/realtime/order-session?market=kr|us` | N1 달력 증거와 N2 세션 선언을 투영한 거래일·phase·확인 범위 |
| `GET /api/domestic-stock/order/capability?market=kr&stock_code=005930&action=BUY` | 브로커·프로필·종목·side/intent·거래일·phase별 허용 거래소, 기본값, 주문유형, revision |
| `GET /api/domestic-stock/order/nxt-membership` | t9945 양 시장 완결 snapshot, 취득 시각, 로컬 생성 revision, 원문 SHA-256/참조 |
| `POST /api/domestic-stock/order/preview` | 주문을 보내지 않고 거래소·주문유형·가격을 해석 |
| `POST /api/domestic-stock/order/execute` | LS는 필수 revision을 같은 resolver로 재검증한 뒤 신규 주문 |
| `POST /api/domestic-stock/order/cancel` | LS 정정은 원주문 fresh 조회와 필수 revision 검증 후 전송 |

preview 입력은 `operation=new|modify`, `market`, `stock_code`, `action`, `quantity`, `price`, `order_type`이다. 신규는 `requested_venue`, 정정은 `order_no`·`org_no`를 사용한다. 정정 요청의 `requested_venue`·`venue` 필드는 금지한다. 실행 브로커·프로필은 캡처한 `X-Execution-Broker`·`X-Execution-Profile` 헤더로 고정한다.

LS 신규의 빈 거래소·SOR·미상값, revision 누락/불일치는 HTTP 400이다. dry-run도 같은 resolver를 통과하지만 주문 transport를 호출하지 않는다. 정정은 캐시를 사용하지 않고 t0425의 모든 연속 페이지에서 원주문을 찾으며 누락·중복·종목/side 불일치를 거부한다. `CSPAT00701/00801`에 거래소 필드를 추가하지 않는다.

t9945는 KSP/KSD 모두 성공하고 연속조회가 끝나며 `nxt_chk`가 0/1일 때만 공개한다. 두 조회 전후의 알려진 시장 거래일이 같아야 한다. KRX 규정 원문이 없어도 독립적으로 알려진 NXT 날짜는 유효하다. 거래일·revision은 로컬 생성 메타데이터이며 LS 원문 필드가 아니다. 역사적 캔들 로스터를 주문 편입 판정에 사용하지 않는다. 현재일과 snapshot 날짜가 다르거나 종목의 편입을 모르면 NXT와 기본값을 제공하지 않는다.

LS 국내 capability의 달력 Unknown은 BUY·scale-in을 막는다. SELL·scale-out·익절·손절·강제청산은 독립적으로 열린 거래소가 입증되면 진행한다. KnownClosed와 허용 거래소 0개는 양쪽을 막는다. KRX 시간외 종가/단일가는 같은 요청 거래소의 `81/82`로 해석하며 NXT 연속 주문은 `00/03`이다. 장전종가 `61`을 별도 선택하는 UI는 없으며 해당 사용자 주문유형을 임의 생성하지 않는다.

확인 UI는 입력 스냅샷 → capability/preview → 확인 또는 생략 → 재검증 → 동일 스냅샷 전송 순서다. 브라우저에는 시장 시각 상수를 추가하지 않는다. 저장키는 `desk-order-confirm:v1:{market}:{confirmation_scope_id}`이며, KR `nxt_pre_open`·US `premarket_open` 경계에서 서버가 범위를 바꾼다. US 시장 거래일의 야간 변경과 확인 범위는 별개다. 브로커 왕복 변경·거래소/주문유형 무효는 기록을 삭제하며 시장가·Unknown·저장소 손상·hydration 미완료에서는 생략하지 않는다. dry-run은 확인과 생략 기록을 사용하지 않는다. 설정의 **주문 확인창 다시 켜기**로 즉시 해제한다.

모바일 확인은 기존 주문 티켓의 단계로 표시한다. 세 번째 history 표식이 부모 종목 화면을 닫는 동작을 피하고, 뒤로가기는 확인을 취소한다. 정정 확인은 preview 이후에 표시하고 취소 확인은 항상 유지한다.

이력은 `orgordno`·`hogagb`·`exchname`을 보존한다. `requested_venue`, `echoed_mbr_no`, `accepted_venue`, `order_venue`, `executed_venue`를 구분하며, 회원번호 echo를 접수/체결 거래소로 승격하지 않는다. 낙관적 행은 **요청 거래소**로 표시한다.

워치봇에는 확인 UI와 생략 정책을 적용하지 않는다. LS의 `J→KRX`, `NX→NXT`는 고정이며 `UN`은 `fixed_venue` 또는 `best_explicit`과 `fallback_venue`가 필요하다. 각 slice/replacement가 capability → 허용 거래소 선택 → preview → revision 전송을 반복한다. 고정 거래소가 불허되면 변경하지 않고 차단한다. best는 허용 0개 차단, 1개 즉시 선택, 2개 fresh 호가 비교 후 허용된 fallback 순서이며 기존 N4 수수료 파라미터를 공유한다.

국내 예약 생성·정정취소·조회 3경로는 비-KIS 요청을 생성 핸들러 전에 차단한다. KIS·키움·토스의 기존 라우팅 정책은 유지한다. KIS 수동 preview는 Rust의 기존 순수 resolver를 호출하며, 키움 preview는 기존 Redis 세션 resolver를 사용한다.

N1의 `rule_projected_open/closed`는 보존된 규정 유효판·공휴일 원문·공지에서 계산하며 현재 지평은 **2026-12-31**이다. 지평 밖 또는 근거가 없는 축은 unverified다. KRX 규정 GET이 응답하지 않아 해당 규정 투영은 미검증으로 유지한다. 확인창과 패널에는 **규정 기준**을 표시한다. 새 공지의 원문이 불완전하면 그 축의 투영을 미검증으로 바꾸며, 과거 확정값으로 승격될 때 예측과 값이 다르면 불일치 증거를 보존한다.

특수일에 프리마켓 창이 생략되면 이를 복원하지 않는다. 접수 전용 경계가 입증되지 않은 틈은 차단하며, 확인 범위 경계도 없으면 그날 확인 생략을 제공하지 않는다. US의 미검증 달력은 시계만으로 열리지 않지만, 공유 시계의 주문 경계가 바뀌면 진행 중 preview revision은 무효화된다.
