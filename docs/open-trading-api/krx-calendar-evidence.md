# 거래소 달력 원천 — KRX N1 §D-1''-c · US N14-A

소유자: Codx · 검증일: 2026-09-06. `scripts/krx_calendar.py`는 기존 NXT archiver 안에서 KRX 입력만 수집한다. 원장은 Rust의 `market-ledger.json` 하나다. 장중 N2/N6은 `basis=rule_projected`를 허용하며, 과거 봉 확정과 C gate는 유지한다.

| 원천 | 조회/근거 | 적용 |
|---|---|---|
| KRX 공식 휴장일 | POST `https://open.krx.co.kr/contents/COM/GenerateOTP.jspx` → POST `https://open.krx.co.kr/contents/OPN/99/OPN99000001.jspx`; `search_bas_yy`, `gridTp=KRX`, 검증된 `pagePath` | `block1` 평일 휴장일. 임시공휴일·근로자의 날·연말 휴장일 포함. 주말은 규정으로 별도 판정 |
| 유가증권시장 업무규정 제5조 | POST `https://rule.krx.co.kr/out/regulation/regulationViewPop.do`, `bookid=330002296`, `noformyn=N` | 2026-08-19 시행판. 검증 원문과 제5조 텍스트 해시 결속 |
| 코스닥시장 업무규정 제5조 | 같은 endpoint, `bookid=210223407` | 2026-07-02 시행판. 양 시장 원문이 유효한 2026-08-19 이후에만 공동 KRX 투영 |
| 거래시간 공지 제목 | POST `https://data.krx.co.kr/contents/MDC/COMS/board/MDCCOMS010_S1D1.cmd`; `curPage=1,pageSize=20,mktId=ALL,condTp=1,titleContn=매매거래시간,boardId=MDCINFO004` | raw 보관 및 제목 변경 경보. 파생상품 공지도 포함하고 37건 중 첫 20건이므로 주식시장 공지 전체의 완전성을 주장하지 않음 |
| 관공서 공휴일 | 기존 N1 `holiday_coverage`의 KASI 월력요항·법령 raw | 2026-12-31까지. 이번 작업에서 재조회하지 않음 |

검증본 raw SHA-256:

| 파일 | SHA-256 |
|---|---|
| 2025 휴장일, 19행 | `c90dcd0f9fd59498f239bbed32f63a300d64f25f9e03020f26a15c40cf017fa8` |
| 2026 휴장일, 17행 | `89ccce131de8d0c4baa6a30d62b7d2e8e3bdc872c71a21d7d81d4b667330d384` |
| 2027 휴장일, 16행 | `2f66d968b9063f5827da0f361159d1c87d9e281c810e8c321ebad2039e111e1b` |
| 유가증권시장 규정 HTML | `f4459f6482d95459c96cba64f8e9c07f7afa59c9adb3c4c155689430fda1664a` |
| 코스닥시장 규정 HTML | `f4f73f3352189a565876a4c41b6acf3be21c71e1aecf74d53ac58a438cbf4f6f` |
| 공지 제목 raw | `2439285335673a97d00d66437121483023c084c28cf1fde8d3dbd1fbad85f4f2` |

raw는 `data/nxt-archiver/calendar-raw/<SHA>.json`, 조회 manifest는 같은 루트의 `calendar-proofs/<manifest_id>.json`에 보존한다. `.json` 확장자는 기존 raw 주소 규약이며 HTML/OTP 바이트를 JSON으로 변환하지 않는다. manifest 자체도 raw에 보존해 투영 proof가 request/response와 manifest를 검증한다. 패키지는 KRX manifest raw를 보관하고, 운영 반입 시 calendar-proofs에 복원한다. `request_hash`는 **POST method+URL+의미 있는 form**의 정규 JSON 해시다. 일회용 `code`/`_csrf` 및 쿠키를 뺀 재현 질의 식별자이며 wire request 해시가 아니다. 제공받은 원문은 `origin`에 Claude 검증본 오프라인 반입임을 명시한다. 실수집은 OTP 원문도 보존한다.

기존 `calendar-evidence.json`의 KRX unavailable placeholder만 검증된 catalog로 한 번 승격한다. 운영자 공지는 보존하며, 이후 실패한 수집 상태를 패키지 성공본으로 덮어쓰지 않는다. 야간 NXT walk마다 연도별 휴장일·제목 목록을 다시 조회하고, 기존 30초 감시가 catalog 변경과 새 수기 공지에 따라 투영을 재계산한다. 연도별 실패는 그 연도를, 제목 목록 실패·규정/공휴일 raw 누락은 적용 날짜를 `unverified`로 둔다. 수신 후 스키마 검증에서 탈락한 응답 raw도 manifest 또는 orphan raw로 남는다. 응답 수신 전 네트워크·HTTP 오류는 원문을 확보했다고 표시하지 않는다.

`rule_projected_open`은 공휴일 원천 지평 안에서 해당 날짜가 평일이고 관공서 공휴일·근로자의 날·KRX 공식 휴장일·검토된 휴장 공지가 아닌 경우다. 연말 대체 휴장일은 공식 목록을 사용하며 직전 평일을 추측하지 않는다. 2027 KRX raw만으로 관공서 공휴일 지평을 늘리지 않는다. 원천 walk/관측값이 확정한 뒤 투영과 다르면 기존 Rust 불일치 원장·경보를 사용한다.

시간 변경 제목만으로 `boundary_overrides`나 날짜를 만들지 않는다. 본문/시각을 공식 raw로 확보하고 사람이 검토한 뒤 기존 `krx.notices`의 `boundary` 항목에 등록해야 한다. 현 제목 endpoint를 완전한 주식시장 운영공지 수집기로 간주하지 않는 후속은 `docs/backlog.md`에 남긴다.

회귀: `python3 -m unittest discover -s scripts/tests -p test_nxt_calendar.py`; Rust `calendar_rules::tests::krx_verified_sources_open_monday_live_but_never_confirm_candles`; Go `TestN6VerifiedKrxRuleProjectionOpensMondayCapability`. `krx-rule-projection-fixture.json`은 실제 증거 catalog를 `publish_rule_projection`으로 투영한 뒤 9/6·9/7·9/24·12/31만 추려 revision을 다시 계산한 오프라인 fixture다. 기존 원문 미확보 fixture는 실패 회귀를 위해 유지한다.

## N14-A 미국 명시 휴장 관측

미장은 Gateway의 기존 `MarketCalendarService.Start → CollectDue`가 Finnhub
`GET /api/v1/stock/market-holiday?exchange=US`를 ET 수집일마다 최대 한 번 호출한다.
자격증명은 api-gateway 소유 `API_GATEWAY_CREDENTIALS_DIR/finnhub-api-key`만 수집 시점에
읽으며, 키 부재·권한 오류·transport 실패는 Finnhub 상태만 `unavailable`로 만든다. 독립
10초 context, 1 MiB 누적 상한, retry 없음, redirect 금지를 적용한다. KIS/LS 일봉 증거와
KRX 수집은 이 실패와 무관하게 계속된다.

보존 원본 fixture는 62행(2023-01-02~2027-12-24)이며 SHA-256은
`b3e6cb4e846fd717d1e11f1c2138cf83ea5bb7e702c77e3765dd1cdfa2289367`이다.
`tradingHour=""`는 명시 전일휴장, `09:30-13:00`은 단축 관측으로 정규화한다.
`postMarket="13:00:17:00"`은 비표준 값이므로 raw에만 보존한다. 단축 시각은
`holiday_observation`에 기록할 뿐 `boundary_overrides`나 슬롯/세션에 적용하지 않는다.
목록에 날짜가 없다는 사실은 개장 증거가 아니다.

Core는 provider manifest와 content-addressed raw를 다시 읽어 exchange·timezone·날짜·시간,
semantic request hash, coverage, 별도 `n14-holiday-observation-v1` proof를 검증한 뒤 기존
KIS/LS·지수·규정 증거와 한 번만 병합한다. 확정 개장과 명시 휴장이 충돌하면 새 enum 없이
`state=unverified,basis=unverified`로 내고 규정 투영으로 덮지 않는다. 기존 미장
`positive/seed_open` 및 양 공급자 zero 규칙은 유지하며 한 공급자 zero는 계속 미확정이다.
metadata를 보존하지 못하는 writer는 `n14-holiday-observation-writer-v1` gate에서 v2 발행이
거절된다.

coverage는 수록 연도 `observed_years`와 독립 검증된 완전 연도 `coverage_years`를 분리한다.
현재 Finnhub 관측은 `coverage_kind=explicit_dates_only`, `coverage_years=[]`이며 48시간 이후
refresh 상태만 stale로 표시한다. 새 snapshot 검증이 실패하면 전체를 비공개로 두고 마지막
정상본과 실패 상태를 함께 제공한다. Core `GET /api/market-calendar`는 KR에서 venue를
필수화하고 US는 `regular`만 받으며, 원본 대신 state·basis·reason·proof·observed_at·coverage·
refresh_status를 반환한다. GET은 로컬 원장과 proof만 읽고 공급자 호출을 하지 않는다.

Finnhub 원본은 개인 사용 범위에서만 다루며 API로 그대로 노출하지 않는다. 원본의 장기
보존, 파생 결과의 구독 종료 후 보존, 외부 재배포 적합성은 확인되지 않았으므로 운영 정책상
`미검증`으로 남긴다.
