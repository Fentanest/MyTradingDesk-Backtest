# AX-1 코어 응답 계약 — v5.1

AX-2·AX-3 소비용 구현 계약. 기준 계획 `.sol-logs/AX-1/approved-plan.md` v5.1, 기준 소스 `48c1f7d6`. 제품 계약 개정(AX-C), 게이트웨이·프런트 구현은 별도 작업이다. 작성: Codx.

## 협상과 호출

기존 `/api/ls/overseas/candles/:symbol`의 `forming=ax_after_extension_v1`와 실제 `listing_exchange=NAS|NYS|AMS`를 사용한다. D/W/M/Y만 지원하며 분봉·desk minute view에는 붙이지 않는다. 응답 `session_forming.contract`와 `capability`가 모두 `ax_after_extension_v1`일 때만 AX 필드를 소비한다. 구 core의 unknown-token UC unavailable 응답은 확장 없음이다. `uc2_v1`·`uc4_renew_v1`·토큰 없는 요청의 기존 의미와 응답 경로는 유지된다.

AX는 애프터 표시용 협상이다. D의 주간·프리·정규 표시에는 기존 UC 협상을 사용한다. AX 요청 자체가 closed/unknown/애프터 외 세션이면 확장을 만들지 않는다. AX 응답을 기존 UC 형성 객체로 해석해서는 안 된다.

| 요청 | AX 추가 조회 | 응답 |
|---|---|---|
| 최초 / periodic / reconnect / session_transition | 해당 기간 g3204 **D** raw 범위 작업 1회 + 같은 날짜 g3203 prefix 작업 1회 | 공식 본문 뒤 `session_forming` 부착 |
| `forming=ax_after_extension_renew_v1` | 0회; base cache miss여도 0회 | `base_unchanged=true`, symbol, period, session_forming. **candles 필드 없음**; 소비자는 기존 공식 배열 보존 |
| 설정·달력·요청 부적격 | AX 조회 0회 | regular + 사유 |

기간 조회 시작일은 달력이 확인한 첫 거래일, D는 당일이다. 각 작업은 최대 4페이지·12초이며 최초 호출도 기존 chart validation lane 안에서 실행한다. 물리 페이지·재시도는 기존 TR별 0.2/s·burst 4·대기 2초 계수를 그대로 받는다. 키 풀의 키 개수는 이 예산을 늘리지 않는다. 공식 과거 본문을 위한 기존 차트 조회는 AX 추가 작업과 별개다. 서버는 원응답 기반 관측·가격을 메모리에 보존하여 renewal에서 재사용한다. 재시작 시 관측을 공급자로부터 다시 완주해야 한다.

### 요청 울타리와 공유 관측

AX 소비자는 화면 인스턴스별 고유 `forming_client_id`를 최초·주기 조회·renewal에 보낸다(1~128자의 ASCII 영숫자·`-`·`_`). 같은 종목·주기라도 탭별로 다른 ID를 사용한다. 서버는 같은 클라이언트의 **공급자 조회 요청끼리만** 세대를 비교하여 늦은 성공·실패를 `superseded_response`로 거부한다. renewal은 읽기 전용이며 조회 울타리를 올리거나 캐시를 덮어쓰지 않는다. 다른 탭의 발행·완료는 현재 탭의 응답을 거부하지 않는다. 공유 캐시에는 더 최신 조회 세대만 반영해 역순 완료가 최신 관측을 덮지 않게 한다.

ID가 없거나 형식이 잘못되면 서버 전역 요청 울타리를 적용하지 않고 요청별 응답을 반환한다. 공유 캐시의 단조 갱신은 유지한다. AX-2는 ID를 전달하고 AX-3는 화면 identity와 로컬 요청 순서로 늦은 응답을 거부한다. **조회와 renewal에 하나의 응답 세대 최댓값을 쓰지 않는다**: renewal 도착만으로 진행 중인 조회를 버리지 않고, 조회 적용 전의 관측을 담은 늦은 renewal이 새 조회 관측을 덮지 않도록 `evidence_generation`도 비교한다. 세션·달력 경계는 두 요청 모두 완료 시 재검증한다.

## 설정: 운영 기본값은 확장 꺼짐

`data_root/shared/ax-after-extension.json`을 읽기만 한다. 파일 없음·파싱 실패는 빈 설정이다. AX-0b 이후 Claude가 증거와 함께 주입한다. 구현은 활성화 값을 제공하지 않는다.

```json
{"basis": [], "supply_end": []}
```

`basis`는 **전역 값 하나**를 담는 배열이다. 항목은 `max_relative_difference`(비율), `evidence_link`이며 종목·거래일 키는 없다. 빈 배열은 꺼짐, 둘 이상의 항목·빈 증거·잘못된 수치는 부적격이다. 검사식은 C/H/L 각각 `abs(g3204 - g3203_regular) / abs(g3203_regular) <= max_relative_difference`. 이 설정 하나가 여러 종목과 이후 거래일에 적용되지만, **각 종목·거래일의 정규 창 별도 완주·양수 가격·상대 차이 검사**가 매번 적격성을 제한한다. 호가 단위 조건은 없다. 허용치 실측 적절성·분할 탐지 가능성은 AX-0b 판정 책임이다.

`supply_end` 항목: `provider="LS"`, `tr="g3203"`, `boundary_new_york`(정확한 `HH:MM`), `evidence_link`. 공급자·TR별 한 시각이며 날짜별 항목은 없다. 서버가 권위 거래일을 붙이고 `America/New_York` 시간대 변환으로 DST를 계산하여 응답에 날짜 붙은 뉴욕·서울 RFC3339를 제공한다. 중복·증거 누락·잘못된 시각·존재하지 않거나 중복되는 현지 시각은 거부한다. 예를 들어 증거로 확정한 값이 `18:00`이라면 여름과 겨울의 서울 시각은 각각 다음 날 07:00과 08:00이다. 이는 형식 설명이며 운영 기본값이 아니다.

**경계만 미설정**이면 V51-2의 일반 6분/30초 규칙으로 동작하며 임의 시각을 보충하지 않는다. 가격 허용 범위가 없으면 `after_ext_basis_unverified`로 꺼지고 AX 추가 조회는 0회다. 과거 종목·날짜별 설정은 새 스키마에서 거부된다.

설정 해시 `config_hash`는 관측 `identity_key`와 분리한다. 서버는 동일 관측의 원래 g3204 D 응답·가격 행을 준 g3203 완주 응답·최신 완주 응답을 메모리에 보존한다. 설정 변경 시 이 원문과 원래 완료 시각으로 상대 차이·prefix·공급 종료를 재판정한다. renewal은 조회와 관측 시각 갱신을 하지 않는다. 설정 해제·잘못된 값·재판정 부적격은 표시를 끄되 이 원문을 삭제하지 않으며, 허용되는 설정을 복원하면 유효 수명 안에서 재판정한다. 경계를 늦추거나 제거하면 기존 `supply_ended`를 그대로 승계하지 않고 새 경계까지의 완주와 일반 수명을 다시 적용한다. 경계를 앞당기면 원문 행을 새 창으로 다시 잘라낸다. 설정 변경으로 관측 수명 자체가 연장되지는 않는다.

## 필드

모든 epoch 필드는 UTC **초**, generation은 JS 정수 범위 안의 서버 단조 증가값이다. `forming_bar.time`만 거래일/기간 첫 거래일의 **UTC 자정 날짜 라벨**이다.

| 필드 | 의미 |
|---|---|
| `identity_key` | 종목·상장 거래소·주기·거래일·달력/슬롯 권위에 결합한 관측 해시(설정 제외) |
| `config_hash` | 이번 판정에 사용한 설정 해시. 관측 identity와 별개이며 설정 변경 시 소켓 상한과 표시 적격성을 다시 적용 |
| `request_generation` | 서버 요청 발행 순서. 조회와 renewal의 소비 순서는 아래 요청 울타리 규칙을 적용 |
| `discard_previous` | AX 응답 envelope는 통째 교체; socket tail은 아래 별도 규칙 |
| `state`, `notice_key` | 아래 4종 표시·안내 상태 |
| `query_outcome` / `reason` | 최신 조회 판정. 완주 rows/no_rows, waiting_first_minute, incomplete, supply_paused, supply_ended와 적격성/철회 사유 |
| `period`, `trading_date`, `period_bucket_start` | 서버 권위의 D/W/M/Y, 거래일, 월요일/월초/연초 버킷 시작 날짜 |
| `forming_bar` | 유효한 API 확장 OHLCV, 없으면 null. **공식 candles를 수정하지 않는다** |
| `display` | `SessionDisplayCandle`, kind=`after_extended_regular`; writer admission 거부 타입 |
| `regular_base`, `regular_daily`, `regular_revision` | 같은 raw g3204 D 응답의 기간/당일 기준과 revision. W/M/Y는 공급자 기간봉·저장 D와 섞지 않는다 |
| `evidence_generation` | 마지막 완주 prefix 세대. renewal/실패는 바꾸지 않는다 |
| `after_observation_asof` | 마지막 완주 prefix의 서버 완료 시각. renewal·실패·소켓은 연장하지 않는다 |
| `as_of`, `valid_until` | 이번 응답 시각과 최대 30초 권위 수명(달력 경계로 제한) |
| `observation_valid_until` | 일반 관측 기준+360초(끝점 포함), 공급 종료 확인 상태에서는 달력 애프터 종료. 세션 종료는 끝점 제외 |
| `api_authority_before` | 마지막 완주 쿼리의 요청 분/실효 공급 끝 중 이른 시각. 빈 완주도 갱신 가능 |
| `socket_absorb_before` | 마지막 **행 있는** 완주가 대체하는 소켓의 배타적 끝. 요청 분·실효 공급 끝·실제 마지막 API 분+60초 중 최소. 빈 완주는 이동하지 않음 |
| `socket_start_inclusive` | 이 관측으로 시작할 수 있는 소켓 체결의 하한. 최초 빈 완주는 요청 경계, 행 있으면 마지막 API 분 끝 |
| `socket_end_exclusive` | 확인된 공급 경계와 달력 애프터 끝 중 이른 시각; 경계 미확정이면 달력 끝 |
| `socket_eligible` | 새 LS 소켓 체결 수신 가능. 경계 뒤에는 false |
| `socket_preserve` | 기존 소켓 가격 확장 유지 가능. 관측 만료/철회 시 false; 공급 종료 확인 후에는 세션 끝까지 true 가능 |
| `supply_end_boundary`, `effective_supply_end`, `supply_ended` | 설정의 확인된 공급 경계(null 가능), 달력과 결합한 실효 끝, 종료까지 prefix 완주했는지 |
| `session_end`, `last_trade_minute` | 달력 애프터 끝, 실제 마지막 API 거래 분. 관측 완료 시각과 다르다 |
| `notice_params` | 칸 이름, boundary/last의 날짜 붙은 `*_new_york`, `*_seoul` RFC3339. DST 고정 오프셋 금지 |
| `volume_policy` | 항상 `provider_daily_only` |
| `verified_no_trade_count`, `data_as_of` | 0, null. 빈 완주는 무체결 증명이 아니며 공급자 기준시각은 미보고 |

부적격·identity 철회 응답은 축약 envelope이며 `forming_bar/display=null`, `socket_eligible=false`다. 생략된 보존 필드는 false/null로 해석하고 이전 필드를 병합하지 않는다. 만료는 `valid_until`에 도달할 때 철회한다. 일반 관측은 `now - after_observation_asof > 360`일 때 철회한다.

## 네 가지 상태와 안내

| state | notice_key | 배지 / 의미 |
|---|---|---|
| `after_extended` | `after_included` | 애프터 포함 |
| `after_supply_ended` | `after_supply_ended` | 애프터 {경계}까지 반영 |
| `after_retained` | `after_feed_missing_retained` | 애프터 시세 안 들어옴 |
| `regular` | `after_not_applied` | 애프터 반영 안 됨 |

문구는 v5.1 V51-3를 따른다. `cell`은 D 오늘 칸 / W 이번 주 칸 / M 이번 달 칸 / Y 올해 칸이다. 경계는 서버의 두 dated 값을 같은 문구에 사용한다. 확인 종료 문구는 **LS 분봉 공급 범위**만 설명한다. 빈 완주·첫 분 대기는 `reason`으로 구분하여 애프터 관측 없음/애프터 대기를 표현할 수 있다.

`notice_key=after_not_applied`만으로 공급 미확인 문구를 선택하면 안 된다. **기능 꺼짐(설정 없음·부적격) 사유에서는 공급 미확인 문구를 띄우지 않는다.** 실제 표시 차단 구현은 AX-3 범위다.

| reason | 문구 규칙 |
|---|---|
| `after_ext_fetch_failed`, `after_ext_budget_exhausted` | 각각 분봉 조회 실패·조회 예산 소진. 확장을 못 만들었거나 관측 수명이 만료되어 `regular`이면 V51-3 4번째 상태 「애프터 반영 안 됨」 및 「LS증권에서 애프터마켓 가격을 제대로 받지 못해서…」 안내. 유효 관측을 보존하는 `after_retained`이면 「애프터 시세 안 들어옴」 안내. 실패·renewal은 관측 수명을 연장하지 않음 |
| `after_ext_observation_missing` | 재시작·캐시 없음으로 보존 관측이 없음. 조회 없이 원인을 명시하며 공급 장애로 추정하지 않음 |
| `after_ext_basis_unverified`, `after_ext_supply_config_invalid` | 설정 없음·미확정·기준 부적격. 「LS증권에서 애프터마켓 가격을 제대로 받지 못해서…」 및 공급 장애 배지 억제 |
| `after_ext_regular_seed_only`, `after_ext_regular_unavailable`, `after_ext_period_incomplete` | 확장 기준 데이터 부적격. 공급 미확인 문구 억제, 필요한 경우 확장 불가 사유만 설명 |
| `after_ext_calendar_unavailable`, `calendar_unknown`, `session_not_eligible`, `unsupported_forming_request`, `listing_exchange_required` | 달력·세션·요청 부적격. 공급 미확인 문구 억제 |
| `identity_changed`, `after_session_ended`, `response_expired`, `superseded_response` | 철회·폐기. 공급 장애로 설명하지 않음 |
| `after_complete_no_rows`, `after_waiting_first_minute` | 각각 애프터 관측 없음·애프터 대기. 공급 장애나 무체결 확정으로 설명하지 않음 |
| `after_incomplete`, `after_supply_paused` | 실제 조회 판정과 유효 보존 표시 여부에 따라 V51-3 갱신 실패·공급 미확인 안내 적용 |
| 기타/알 수 없는 사유 | 공급 장애로 추정하지 않고 일반 확장 불가 표시 |

서버의 4상태는 API 기준 표시 상태다. **빈 완주 뒤 LS 소켓으로 시작한 확장**은 AX-3가 `socket_preserve`, `query_outcome`, `supply_ended`와 실제 보유 tail을 보고 같은 네 상태·안내 키로 결정한다. API 행 없음은 유효 소켓 tail을 지우라는 뜻이 아니다. 공급 종료 후 `socket_eligible=false`라도 `socket_preserve=true`이면 이미 받은 경계 전 tail을 보존할 수 있다. 일반 실패 후 수명 만료·복원 실패에는 확장도 공급 종료 보존 안내도 표시하지 않는다.

## 합성과 철회

D: O/V는 선택된 공급자 D revision, H/L은 정규+애프터 extrema, C는 마지막 애프터 가격이다. W/M/Y: 같은 g3204 D raw 응답의 기간 첫 O, 전체 H/L, 마지막 C, **기간 D V의 합**. API·소켓 애프터 V를 더하지 않는다. 달력이 확인한 이전 거래일 중 한 행이라도 없거나 범위 미달이면 `after_ext_period_incomplete`. 이전 날짜의 AX 표시 증분을 다시 입력하지 않는다.

AX-3는 원래 regular_base + API 가격 + 보유 LS socket 가격에서 매번 다시 합성한다. identity가 같고 `socket_preserve=true`일 때만 tail 재사용한다. 합성 revision은 `identity_key + regular_revision + evidence_generation + socket_absorb_before`다. 새 API rows가 오면 실제 체결시각 `< socket_absorb_before`만 흡수; 같은 시각은 남긴다. 빈 완주는 tail과 기존 API 가격을 유지한다. 수명 만료 뒤 빈 완주는 과거 API 가격을 되살리지 않는다. 중복·역순·재전송 tick 처리와 실제 소켓 결합은 AX-3 범위이며 서버는 소켓 데이터를 받지 않는다.

실제 체결시각은 `socket_start_inclusive <= timestamp < socket_end_exclusive` 안이어야 한다. 수신시각으로 판정하지 않는다. 공급 경계 미확정 분기에서도 관측/응답 수명은 동일하다. 응답 권위가 끊기면 즉시 정규로 복귀하며 renewal은 새 응답 권위만 부여한다. 철회 우선순위는 identity 변경 > 달력 세션 끝 > 응답 만료 > 공급 종료 보존이다. 차트 지표도 같은 표시 상태를 따르며 RS·전략·워치봇·백테스트는 AX를 사용하지 않는다.

캐시는 capability/contract, listing_exchange, symbol, period, identity, 표시 상태(종료 보존 포함), 요청 세대를 구분해야 한다. 게이트웨이는 validity를 연장하지 않고 AX renewal의 envelope-only 응답을 공식 배열 캐시와 혼동하지 않아야 한다.
