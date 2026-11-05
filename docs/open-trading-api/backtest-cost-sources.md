# 백테스트 비용 기본표 출처

`apps/open-trading-api/backtester/lean_backend/backtest_cost_defaults.json` 의 출처 id → 원문 주소·확인일. 런타임 파일에는 외부 주소를 두지 않는다(아키텍처 계약 `tests/architecture/historical_source_boundary.py` 가 런타임 파일의 `sec.gov` 문자열을 막는다).

증권사 수수료 확인일 2026-10-21 은 WTS 저장소의 수수료·제세금 정본(2026-10-21 사용자 제공, 근거 PDF 출처 번호 K·T·L·H)과 그 비용 계약(2026-10-19 verified)의 값과 확인일을 그대로 옮긴 것이다(두 프로젝트는 파일을 공유하지 않는다). 법령·규제 원문 확인일 2026-10-22 는 이 표를 만들 때 직접 열람한 날이다.

## 공통 비용 입력

같은 JSON의 `market_profiles`를 Rust `backtester/costs.rs`와 Python `lean_backend/costs.py`가 읽는다. 사용자 요율 검증 → 증권사 선택 → 프로필의 상품별 수수료 축 조회 → 체결일 비용 기간 확인 순서로 해석한다. 기간표 검증과 구간 선택은 양 시장에 같은 함수를 사용하며, 기존 요율·기간·절사/올림 규칙은 유지한다.

| 시장 입력 | 통화 | 기본 수수료 축 | 상품별 대체 축 | 매도 비용 입력 |
|---|---|---|---|---|
| `kr` | KRW | `kr_stock`의 venue 값 | ETF·ETN은 `kr_etf_etn` | 증권거래세·농특세 기간표 또는 명시 요율 |
| `us` | USD | `us` | 없음 | SEC·TAF 기간표와 마스터 상품 분류; 거래세는 0만 허용 |

통화는 Python 실행 설정에 입력하며, Rust 규제 비용 계산은 기존 원장 `scale` 입력을 사용한다. `resolve_kr_costs`는 기존 Python 호출자를 위한 입력 어댑터이고, 계산은 `resolve_costs`만 수행한다. 비용 해석 지원이 실행 엔진 지원을 뜻하지는 않는다. LEAN의 US/NXT/통합 거부와 gateway의 기존 엔진 선택은 유지한다. LEAN 미장 체결·슬리피지·생성 모델은 별도 확인이 필요하다.

| 구분 | id | 원문 | 확인일 | 확인 내용 |
|---|---|---|---|---|
| 키움증권 | K1 | https://www.kiwoom.com/h/help/fee/VHelpStockFeeView | 2026-10-21 | 국내 KRX 0.015%·NXT 0.0145% (WTS 계약 kiwoom.kr.* verified 2026-10-19, ETF·ETN 0.015% 포함) |
| 키움증권 | K3 | https://www.kiwoom.com/h/help/fee/VHelpFoFeeView | 2026-10-21 | 미국 일반 온라인 0.25% |
| 토스증권 | T1 | https://corp.tossinvest.com/ko/business?tab=commission | 2026-10-21 | 국내 KRX 0.015%·NXT 0.014%, 미국 0.10% (WTS 계약 verified 2026-10-19) |
| 토스증권 | T2 | https://corp.tossinvest.com/en/post?category=52&id=17106&type=notice | 2026-10-21 | 미국 표준 0.10% 2025-12-01 시행. 10달러 이하 무료는 조건부라 기본값에 넣지 않음 |
| LS증권 | L1 | https://www.ls-sec.co.kr/guide/commission/GUCommissionOnline.jsp?front_menu_no=334&left_menu_no=321&parent_menu_no=333 | 2026-10-21 | 국내 KRX 0.015%·NXT 0.014% (WTS 계약 verified 2026-10-19) |
| LS증권 | L3 | https://www.ls-sec.co.kr/global/commissioninfo/GBCommissioninfo.jsp?left_menu_no=480&front_menu_no=679&parent_menu_no=481 | 2026-10-21 | 미국 온라인 기본 0.25% |
| 한국투자증권 뱅키스 | H1 | https://www.truefriend.com/main/customer/guide/_static/TF04ae010000.jsp | 2026-10-21 | 온라인 뱅키스 KRX 0.0140527%·NXT 0.0130527% (WTS 계약 kis.kr.* verified 2026-10-19, ETF·ETN KRX 0.0146527%) |
| 한국투자증권 뱅키스 | H3 | https://m.truefriend.com/main/bond/research/_static/TF03ca050000.jsp | 2026-10-21 | 미국 일반 온라인 0.25% |
| 한국투자증권 영업점 관리 계좌 | H1 | https://www.truefriend.com/main/customer/guide/_static/TF04ae010000.jsp | 2026-10-21 | 영업점 관리 계좌 KRX 0.147%·NXT 0.146% |
| 한국투자증권 영업점 관리 계좌 | H3 | https://m.truefriend.com/main/bond/research/_static/TF03ca050000.jsp | 2026-10-21 | 미국 일반 온라인 0.25% — 계좌 유형 구분 없음(총괄 판정 10/22) |
| 국장 세금 | SITR | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=<법령일련번호>&efYd=<시행일>&type=XML (사람용 https://www.law.go.kr/LSW/lsInfoP.do?lsiSeq=<법령일련번호>) | 2026-10-22 | 증권거래세법 시행령 제5조(탄력세율)·제2조(양도의 시기)·부칙 — 시행본 MST 53099(2001.1.1)·83149(2008.2.22)·143327(2013.8.29)·191570(2017.4.1)·208731(2019.6.3)·225167(2021.1.1)·247529(2023.1.1)·269487(2025.2.28)·282431(2026.1.1). 사람용: https://www.law.go.kr/LSW/lsInfoP.do?lsiSeq=<MST> |
| 국장 세금 | SITL | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=239245&efYd=20220701&type=XML | 2026-10-22 | 증권거래세법 제2조(과세대상)·제5조(양도의 시기: 매매거래가 확정되는 때)·제8조(세율). 제2조 시행본 16744(2001)·90465(2009)·109443(2011)·178141(2015) |
| 국장 세금 | NTT | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=285905&efYd=20260512&type=XML | 2026-10-22 | 농어촌특별세법 제5조①표 5호 1만분의 15 — 시행본 9974(2001)·66479(2005, 표 이미지 열람)·82365(2008, 표 이미지 열람)·104037(2011 「유가증권시장」)·247461(2023)·285905(2026) |
| 국장 세금 | NTTSR | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=143305&efYd=20130829&type=XML | 2026-10-22 | 농어촌특별세법 시행령 제5조①: 「대통령령으로 정하는 증권시장」= 유가증권시장 |
| 국장 세금 | KRX-RULE7 | https://rule.krx.co.kr/out/regulation/regulationViewPop.do (bookid=330002296) | 2026-10-22 | 유가증권시장 업무규정 제7조①3호 보통거래 = 체결일부터 3일째 결제, ② 휴장일 제외(제1항 개정 2011.12.28 이후 개정 없음) |
| 국장 세금 | KRX-HOLIDAY | https://open.krx.co.kr/contents/MKD/01/0110/01100305/MKD01100305.jsp | 2026-10-22 | KRX 휴장일 2019~2026(연말휴장일 2019-12-31·2020-12-31·2022-12-30·2023-12-29·2024-12-31·2025-12-31) |
| 미장 매도 비용 | SEC-2010-29 | https://www.sec.gov/news/press/2010/2010-29.htm | 2026-10-22 | $16.90, 2010-04-01~ (명령 https://www.sec.gov/rules/other/2010/34-61605.pdf) |
| 미장 매도 비용 | SEC-2010-255 | https://www.sec.gov/news/press/2010/2010-255.htm | 2026-10-22 | $16.90 → $19.20, 2011-01-21 |
| 미장 매도 비용 | SEC-2012-15 | https://www.sec.gov/news/press/2012/2012-15.htm | 2026-10-22 | $19.20 → $18.00, 2012-02-21 (34-66202) |
| 미장 매도 비용 | SEC-2012-35 | https://www.sec.gov/news/press/2012/2012-35.htm | 2026-10-22 | $22.40, 2012-04-01 (34-66495) |
| 미장 매도 비용 | SEC-2013-74 | https://www.sec.gov/news/press/2013/2013-74.htm | 2026-10-22 | $22.40 → $17.40, 2013-05-25 (34-69449) |
| 미장 매도 비용 | SEC-2014-30 | https://www.sec.gov/News/PressRelease/Detail/PressRelease/1370540783933 | 2026-10-22 | $22.10, 2014-03-18 (34-71550); 2014-42 https://www.sec.gov/News/PressRelease/Detail/PressRelease/1370540866923: $17.40 through 2014-03-17 |
| 미장 매도 비용 | SEC-2015-8 | https://www.sec.gov/news/pressrelease/2015-8.html | 2026-10-22 | $22.10 through 2015-02-13, $18.40 from 2015-02-14 (34-74057) |
| 미장 매도 비용 | SEC-2016-2 | https://www.sec.gov/news/pressrelease/2016-2.html | 2026-10-22 | $18.40 through 2016-02-15, $21.80 from 2016-02-16 (34-76848) |
| 미장 매도 비용 | SEC-2017-111 | https://www.sec.gov/news/press-release/2017-111 | 2026-10-22 | $21.80 through 2017-07-03, $23.10 from 2017-07-04 (34-80816) |
| 미장 매도 비용 | SEC-2018-67 | https://www.sec.gov/news/press-release/2018-67 | 2026-10-22 | $23.10 through 2018-05-21, $13.00 from 2018-05-22 (34-83057) |
| 미장 매도 비용 | SEC-2019-30 | https://www.sec.gov/news/press-release/2019-30 | 2026-10-22 | $13.00 through 2019-04-15, $20.70 from 2019-04-16 |
| 미장 매도 비용 | SEC-2020-7 | https://www.sec.gov/news/press-release/2020-7 | 2026-10-22 | $20.70 through 2020-02-17, $22.10 from 2020-02-18 (34-87918) |
| 미장 매도 비용 | SEC-2021-8 | https://www.sec.gov/news/press-release/2021-8 | 2026-10-22 | $22.10 through 2021-02-24, $5.10 from 2021-02-25 (34-90932) |
| 미장 매도 비용 | SEC-2022-60 | https://www.sec.gov/news/press-release/2022-60 | 2026-10-22 | $5.10 through 2022-05-13, $22.90 from 2022-05-14 (34-94644) |
| 미장 매도 비용 | SEC-2023-15 | https://www.sec.gov/newsroom/press-releases/2023-15 | 2026-10-22 | $22.90 through 2023-02-26, $8.00 from 2023-02-27 (34-96724); 2023-41 FY2023 유지 |
| 미장 매도 비용 | SEC-ADV | https://www.sec.gov/rules-regulations/fee-rate-advisories | 2026-10-22 | 2024-2 $27.80 2024-05-22(34-99973), 2025-2 $0.00 2025-05-14, 2026-2 $20.60 2026-04-04(34-104909) |
| 미장 매도 비용 | SEC-T2 | https://www.sec.gov/files/rules/final/2017/34-80295.pdf | 2026-10-22 | T+3 → T+2, compliance date 2017-09-05 |
| 미장 매도 비용 | SEC-RULE31 | https://www.sec.gov/files/rules/final/34-49928.htm | 2026-10-22 | Rule 31(a)(3)(i) charge date = settlement date |
| 미장 매도 비용 | SEC-T1 | https://www.sec.gov/newsroom/press-releases/2023-29 | 2026-10-22 | T+2 → T+1, compliance date 2024-05-28 |
| 미장 매도 비용 | FINRA-S1 | https://www.finra.org/rules-guidance/rulebooks/corporate-organization/section-1-member-regulatory-fees (판본 본문 https://www.finra.org/rev/<판본 id>) | 2026-10-22 | 판본 524521·524526 $0.000075/$3.75(2010-11~2011-06), 524531 $0.000090/$4.50, 524536 $0.000095/$4.75, 524541~1207221 $0.000119/$5.95(2012-07~2021), 1207251 $0.000130/$6.49, 1803996·1803986 $0.000145/$7.27, 1880951 $0.000166/$8.30, 2009531 $0.000195/$9.79, 2009541 $0.00, 2009881 $0.000195/$9.79(2027~28), 2010041 $0.000232/$11.61(2029), 2013361 $0.000240/$12.05(2030), 2013386 $0.000249/$12.50(2031~) |
| 미장 매도 비용 | FINRA-FAQ | https://www.finra.org/rules-guidance/guidance/faqs/trading-activity-fee | 2026-10-22 | A100.8 TAF 는 trade date 기준 |
| 미장 매도 비용 | NYSE-2010-13 | https://web.archive.org/web/20100208104805/http://www.nyse.com/about/newsevents/1176373643795.html · https://web.archive.org/web/20110128073908/http://www.nyse.com/about/newsevents/1176373643795.html · https://web.archive.org/web/20121214220228/http://www.nyx.com/en/holidays-and-hours/nyse · https://web.archive.org/web/20140110101741/http://www.nyx.com/en/holidays-and-hours/nyse | 2026-10-22 | NYSE·NYX 공식 휴장 안내(웹 보관본) 2010~2014 |
| 미장 매도 비용 | NYSE-ICE | https://ir.theice.com/press/news-details/2013/NYSE-Euronext-Announces-2015-Holiday-Calendar-and-Early-Closings/default.aspx · …/2014/NYSE-Group-2016-Holiday-Calendar-and-Early-Closings/ · …/2016/NYSE-Group-Announces-2017-Holiday-and-Early-Closings-Calendar/ · …/2016/NYSE-Group-announces-2018-and-2019-holiday-and-early-closings-calendar/ · …/2018/NYSE-Group-Announces-2019-2020-and-2021-Holiday-and-Early-Closings-Calendar/ · …/2019/NYSE-Group-Announces-2020-2021-and-2022-Holiday-and-Early-Closings-Calendar/ · …/2021/NYSE-Group-Announces-2022-2023-and-2024-Holiday-and-Early-Closings-Calendar/ · …/2022/NYSE-Group-Announces-2023-2024-and-2025-Holiday-and-Early-Closings-Calendar/ | 2026-10-22 | ICE 공식 휴장 달력 2014~2025 |
| 미장 매도 비용 | NYSE-UNSCHED | https://ir.theice.com/press/news-details/2018/New-York-Stock-Exchange-to-Honor-President-George-H-W-Bush/default.aspx · https://s2.q4cdn.com/154085107/files/doc_news/archive/a7f83a79-27c4-48df-b39f-c4579fffd99a.pdf · https://www.sec.gov/news/press/2012/2012-219.htm | 2026-10-22 | 2018-12-05 휴장, 2012-10-29·30 Sandy 휴장(10-29 는 보도 재게재만 확인 — 경계 계산에는 영향 없음) |
| 미장 매도 비용 | NYSE-2026 | https://www.nyse.com/markets/hours-calendars | 2026-10-22 | 2026-04-03 Good Friday 휴장 |

## 체결일 경계 환산

- 국장: 결제일 기준 시행일 E → 첫 체결일 = E 이후 첫 KRX 영업일의 2영업일 전(T+2, 휴장일 제외). 2019-06-03→2019-05-30, 2021-01-01→2020-12-29, 2023-01-01→2022-12-28, 2024-01-01→2023-12-27, 2025-01-01→2024-12-27, 2026-01-01→2025-12-29. KRX 휴장일 원문(KRX-HOLIDAY)으로 계산.
- 미장 SEC: charge date(결제일) E → 첫 체결일. T+3(~2017-09-01 체결), T+2(2017-09-05~), T+1(2024-05-28~), NYSE 휴장 제외: 2010-04-01→2010-03-29, 2011-01-21→2011-01-18, 2012-02-21→2012-02-15, 2012-04-01→2012-03-28, 2013-05-25→2013-05-22, 2014-03-18→2014-03-13, 2015-02-14→2015-02-11, 2016-02-16→2016-02-10, 2017-07-04→2017-06-29, 2018-05-22→2018-05-18, 2019-04-16→2019-04-12, 2020-02-18→2020-02-13, 2021-02-25→2021-02-23, 2022-05-14→2022-05-12, 2023-02-27→2023-02-23, 2024-05-22→2024-05-20, 2025-05-14→2025-05-13, 2026-04-04→2026-04-02.
- 원문이 없어 넣지 않은 것: 코스피 2001-07-01 이전(액면가 이하 주권 0% 규정이 2001-07-01 삭제 시행), 코스닥 2011-01-01 이전(농특세법 「증권거래소」 문언과 2005 거래소 통합 간주 규정 사이 해석 원문 없음, 2011 개정이유는 「명확히 규정」), 미장 2010-11-01 이전 체결(TAF 판본 시작, 데이터는 2011-01-03 부터), 코넥스·ELW 등 다른 상품, 증권사별 과거 수수료.
- ETF·ETN 수수료(결정 12·총괄 판정 10/22): 증권사가 ETF 요율을 따로 공시하면 그 요율(한투 뱅키스 0.0146527%, 키움은 공시값=주식 요율), 없으면 같은 증권사 주식 약정 요율(토스·LS 0.015%, 한투 영업점 0.147%).
- 미장 상품·SEC 적용 상태(결정 12): KIS 미국 마스터 구분코드 001·005=ETF, 002·006=ETN, 주식(Security type 2·구분코드 공백)=STOCK, 그 밖(003 ETC·004 Others·카탈로그 없음)=OTHER. 주식·ETF 적용, ETN·OTHER 미확인 → 자동 면제 없이 비용을 붙이고 「예상 비용」 표시. 채권 ETF 도 ETF(적용).
- 센트·원 처리: 국장 수수료·증권거래세·농특세 각각 원 미만 절사(공식 건별 절사 원문 없음, 기존 두 엔진 규칙 유지). SEC·TAF 는 센트 올림, SEC 최소 0.01달러(최소값은 K3·L3·T1, 올림 방향 원문 없음).
