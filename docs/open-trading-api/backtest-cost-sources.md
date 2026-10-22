# 백테스트 비용 기본표 출처

`apps/open-trading-api/backtester/lean_backend/backtest_cost_defaults.json` 의 출처 id → 원문 주소·확인일. 런타임 파일에는 외부 주소를 두지 않는다(아키텍처 계약 `tests/architecture/historical_source_boundary.py` 가 런타임 파일의 `sec.gov` 문자열을 막는다).

증권사 수수료 확인일 2026-10-21 은 WTS 저장소의 수수료·제세금 정본(2026-10-21 사용자 제공, 근거 PDF 출처 번호 K·T·L·H)과 그 비용 계약(2026-10-19 verified)의 값과 확인일을 그대로 옮긴 것이다(두 프로젝트는 파일을 공유하지 않는다). 법령·규제 원문 확인일 2026-10-22 는 이 표를 만들 때 직접 열람한 날이다.

| 구분 | id | 원문 | 확인일 | 확인 내용 |
|---|---|---|---|---|
| 키움증권 | K1 | https://www.kiwoom.com/h/help/fee/VHelpStockFeeView | 2026-10-21 | 국내 KRX 0.015%·NXT 0.0145% (WTS 계약 kiwoom.kr.* verified 2026-10-19, ETF·ETN 0.015% 포함) |
| 키움증권 | K3 | https://www.kiwoom.com/h/help/fee/VHelpFoFeeView | 2026-10-21 | 미국 일반 온라인 0.25% |
| 토스증권 | T1 | https://corp.tossinvest.com/ko/business?tab=commission | 2026-10-21 | 국내 KRX 0.015%·NXT 0.014%, 미국 0.10% (WTS 계약 verified 2026-10-19). ETF·ETN 수수료는 WTS 계약 미확인 → 기본값 없음 |
| 토스증권 | T2 | https://corp.tossinvest.com/en/post?category=52&id=17106&type=notice | 2026-10-21 | 미국 표준 0.10% 2025-12-01 시행. 10달러 이하 무료는 조건부라 기본값에 넣지 않음 |
| LS증권 | L1 | https://www.ls-sec.co.kr/guide/commission/GUCommissionOnline.jsp?front_menu_no=334&left_menu_no=321&parent_menu_no=333 | 2026-10-21 | 국내 KRX 0.015%·NXT 0.014% (WTS 계약 verified 2026-10-19). ETF·ETN 수수료는 WTS 계약 미확인 → 기본값 없음 |
| LS증권 | L3 | https://www.ls-sec.co.kr/global/commissioninfo/GBCommissioninfo.jsp?left_menu_no=480&front_menu_no=679&parent_menu_no=481 | 2026-10-21 | 미국 온라인 기본 0.25% |
| 한국투자증권 뱅키스 | H1 | https://www.truefriend.com/main/customer/guide/_static/TF04ae010000.jsp | 2026-10-21 | 온라인 뱅키스 KRX 0.0140527%·NXT 0.0130527% (WTS 계약 kis.kr.* verified 2026-10-19, ETF·ETN KRX 0.0146527%) |
| 한국투자증권 뱅키스 | H3 | https://m.truefriend.com/main/bond/research/_static/TF03ca050000.jsp | 2026-10-21 | 미국 일반 온라인 0.25% |
| 한국투자증권 영업점 관리 계좌 | H1 | https://www.truefriend.com/main/customer/guide/_static/TF04ae010000.jsp | 2026-10-21 | 영업점 관리 계좌 KRX 0.147%·NXT 0.146%. ETF·ETN·미국 요율은 이 계좌 유형 원문 미확인 → 기본값 없음 |
| 국장 세금 | SITR | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=<법령일련번호>&efYd=<시행일>&type=XML (사람용 https://www.law.go.kr/LSW/lsInfoP.do?lsiSeq=<법령일련번호>) | 2026-10-22 | 증권거래세법 시행령 제5조(탄력세율)·제2조(양도의 시기)·부칙 — 시행본 MST 53099(2001.1.1)·83149(2008.2.22)·143327(2013.8.29)·191570(2017.4.1)·208731(2019.6.3)·225167(2021.1.1)·247529(2023.1.1)·269487(2025.2.28)·282431(2026.1.1). 사람용: https://www.law.go.kr/LSW/lsInfoP.do?lsiSeq=<MST> |
| 국장 세금 | SITL | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=239245&efYd=20220701&type=XML | 2026-10-22 | 증권거래세법 제2조(과세대상)·제5조(양도의 시기: 매매거래가 확정되는 때)·제8조(세율). 제2조 시행본 16744(2001)·90465(2009)·109443(2011)·178141(2015) |
| 국장 세금 | NTT | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=285905&efYd=20260512&type=XML | 2026-10-22 | 농어촌특별세법 제5조①표 5호 1만분의 15 — 시행본 9974(2001)·66479(2005, 표 이미지 열람)·82365(2008, 표 이미지 열람)·104037(2011 「유가증권시장」)·247461(2023)·285905(2026) |
| 국장 세금 | NTTSR | https://www.law.go.kr/DRF/lawService.do?OC=test&target=eflaw&MST=143305&efYd=20130829&type=XML | 2026-10-22 | 농어촌특별세법 시행령 제5조①: 「대통령령으로 정하는 증권시장」= 유가증권시장 |
| 국장 세금 | KRX-RULE7 | https://rule.krx.co.kr/out/regulation/regulationViewPop.do (bookid=330002296) | 2026-10-22 | 유가증권시장 업무규정 제7조①3호 보통거래 = 체결일부터 3일째 결제, ② 휴장일 제외(제1항 개정 2011.12.28 이후 개정 없음) |
| 국장 세금 | KRX-HOLIDAY | https://open.krx.co.kr/contents/MKD/01/0110/01100305/MKD01100305.jsp | 2026-10-22 | KRX 휴장일 2019~2026(연말휴장일 2019-12-31·2020-12-31·2022-12-30·2023-12-29·2024-12-31·2025-12-31) |
| 미장 매도 비용 | SEC-ADV | https://www.sec.gov/rules-regulations/fee-rate-advisories | 2026-10-22 | 2026-2·2025-2·2024-2 advisory |
| 미장 매도 비용 | SEC-2023-15 | https://www.sec.gov/newsroom/press-releases/2023-15 | 2026-10-22 | $22.90 → $8.00, charge date 2023-02-27 |
| 미장 매도 비용 | SEC-2023-41 | https://www.sec.gov/newsroom/press-releases/2023-41 | 2026-10-22 | FY2023 $8.00 유지 |
| 미장 매도 비용 | SEC-34-99973 | https://www.sec.gov/files/rules/other/2024/34-99973.pdf | 2026-10-22 | FY2024 $27.80 |
| 미장 매도 비용 | SEC-34-104909 | https://www.sec.gov/files/rules/other/2026/34-104909.pdf | 2026-10-22 | FY2026 $20.60 |
| 미장 매도 비용 | SEC-RULE31 | https://www.sec.gov/files/rules/final/34-49928.htm | 2026-10-22 | Rule 31(a)(3)(i) charge date = settlement date |
| 미장 매도 비용 | SEC-T1 | https://www.sec.gov/newsroom/press-releases/2023-29 | 2026-10-22 | T+2 → T+1, compliance date 2024-05-28 |
| 미장 매도 비용 | NYSE-HOL | https://ir.theice.com/press/news-details/2022/NYSE-Group-Announces-2023-2024-and-2025-Holiday-and-Early-Closings-Calendar/default.aspx | 2026-10-22 | 2023~2025 휴장일(경계 2023-02-23~27·2024-05-20~22·2025-05-13~14 휴장 없음) |
| 미장 매도 비용 | NYSE-2026 | https://www.nyse.com/markets/hours-calendars | 2026-10-22 | 2026-04-03 Good Friday 휴장 |
| 미장 매도 비용 | FINRA-S1 | https://www.finra.org/rules-guidance/rulebooks/corporate-organization/section-1-member-regulatory-fees | 2026-10-22 | Schedule A Section 1 판본: 2023(1803996·1803986) $0.000145/$7.27, 2024~2025(1880951) $0.000166/$8.30, 2026.1~9(2009531) $0.000195/$9.79, 2026.10~12(2009541) $0.00, 2027~2028(2009881) $0.000195/$9.79 |
| 미장 매도 비용 | FINRA-FAQ | https://www.finra.org/rules-guidance/guidance/faqs/trading-activity-fee | 2026-10-22 | A100.8 TAF 는 trade date 기준 |

## 체결일 경계 환산

- 국장: 결제일 기준 시행일 E → 첫 체결일 = E 이후 첫 KRX 영업일의 2영업일 전(T+2, 휴장일 제외). 2019-06-03→2019-05-30, 2021-01-01→2020-12-29, 2023-01-01→2022-12-28, 2024-01-01→2023-12-27, 2025-01-01→2024-12-27, 2026-01-01→2025-12-29. KRX 휴장일 원문(KRX-HOLIDAY)으로 계산.
- 미장 SEC: charge date E → 2023-02-27→2023-02-23(T+2), 2024-05-22→2024-05-20(T+2), 2025-05-14→2025-05-13(T+1), 2026-04-04→2026-04-02(T+1, 2026-04-03 Good Friday 휴장).
- 원문이 없어 넣지 않은 것: 코스피 2001-07-01 이전(액면가 이하 주권 0% 규정이 2001-07-01 삭제 시행), 코스닥 2011-01-01 이전(농특세법 「증권거래소」 문언과 2005 거래소 통합 간주 규정 사이 해석 원문 없음, 2011 개정이유는 「명확히 규정」), SEC 2023-02-23 이전 체결, TAF 2029 이후, 코넥스·ELW 등 다른 상품, 증권사별 과거 수수료, 한투 영업점 관리 계좌의 ETF·미장 수수료, 토스·LS 의 ETF·ETN 수수료.
- 센트·원 처리: 국장 수수료·증권거래세·농특세 각각 원 미만 절사(공식 건별 절사 원문 없음, 기존 두 엔진 규칙 유지). SEC·TAF 는 센트 올림, SEC 최소 0.01달러(최소값은 K3·L3·T1, 올림 방향 원문 없음).
