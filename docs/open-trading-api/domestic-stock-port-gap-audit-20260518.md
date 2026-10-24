# 국내주식 포팅/연동 누락 감사 노트

> BT-P4 범위 정정 (2026-10-25 Codx): 2026-05-18 포팅 감사의 고정 이력이다. 현재 경로·제품 범위가 아니며 삭제된 예제/주문 표면은 복구 대상이 아니다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

기준일: 2026-05-18  
기준 범위:
- KIS 레퍼런스: `tr_registry.json`
- Go 게이트웨이 생성 라우트: `api-gateway-go/handlers/generated_domestic_stock*.go`
- 실제 서비스 연동 흔적: `strategy_builder/frontend/src/**`, `api-gateway-go/handlers/*.go` 비생성 파일

## 해석 기준

- `레지스트리 등록`: KIS 예제/메타데이터에 존재
- `게이트웨이 프록시`: Go 게이트웨이에 생성 라우트가 있음
- `대시보드 연동`: 현재 전략 빌더/실시간 보드/커스텀 market handler에서 실제 사용

## 요약

- `domestic_stock` + `go-gateway` 기준 레지스트리 항목: `126`
- 이 중 생성 라우트가 있는 항목: `124`
- 현재 전략 빌더/커스텀 핸들러에 실제 연동된 항목: `13`
- 즉, `게이트웨이에는 들어왔지만 대시보드에는 아직 안 쓰는 항목`이 매우 많음

핵심 결론:
- 이번에 찾은 `inquire-investor-time-by-market`는 “아예 포팅이 안 된 모듈”이라기보다, `Go 게이트웨이 생성 프록시까지는 들어와 있지만 실시간 보드/커스텀 집계 경로에 아직 연결되지 않은 모듈`에 가깝다.
- 현재 병목은 “KIS → Go 프록시 부재”보다 “프록시 이후 커스텀 집계/프런트 노출 부재” 쪽이 더 크다.

## 현재 실제로 노출/연동된 domestic_stock 경로

- `inquire_price`
- `inquire_asking_price_exp_ccn`
- `investor_trade_by_stock_daily`
- `investor_trend_estimate`
- `news_title`
- `mktfunds`
- `intstock_multprice`
- `inquire_daily_itemchartprice`
- `disparity`
- `fluctuation`
- `inquire_balance`
- `inquire_daily_ccld`
- `inquire_psbl_order`

## 미연동 항목 분포

- `시세분석`: 24
- `기본시세`: 17
- `순위분석`: 17
- `종목정보`: 14
- `주문/계좌`: 14
- `업종/기타`: 10
- `미분류`: 16
- `ELW시세`: 1

## 우선순위 A: 트레이딩 앱 완성도에 직접 영향

### 1. 투자자/수급

- `inquire_investor`
  - 주식현재가 투자자
  - 종목 단위 현재 투자자 합산
- `inquire_investor_time_by_market`
  - 시장별 투자자매매동향(시세)
  - 장중 시계열에 `투자신탁/사모펀드/기금` 등 세부 항목 존재
  - 단, `종목별`이 아니라 `시장/업종별`
- `inquire_investor_daily_by_market`
  - 시장별 투자자매매동향(일별)
- `foreign_institution_total`
  - 국내기관_외국인 매매종목가집계
  - 장중 가집계 성격
- `frgnmem_pchs_trend`
  - 종목별 외국계 순매수추이

### 2. 회원사/프로그램/체결강도

- `frgnmem_trade_trend`
  - 회원사 실시간 매매동향(틱)
- `inquire_member`
  - 주식현재가 회원사
- `inquire_member_daily`
  - 회원사 종목매매동향
- `program_trade_by_stock`
  - 종목별 프로그램매매추이(체결)
- `program_trade_by_stock_daily`
  - 종목별 프로그램매매추이(일별)
- `volume_power`
  - 체결강도 상위
- `pbar_tratio`
  - 매물대/거래비중

### 3. 관심종목/조건검색

- `intstock_grouplist`
  - 관심종목 그룹조회
- `top_interest_stock`
  - 관심종목등록 상위
- `psearch_title`
  - 종목조건검색 목록조회
- `psearch_result`
  - 종목조건검색조회

### 4. 시간외/이벤트성 시세

- `overtime_volume`
  - 시간외거래량순위
- `overtime_fluctuation`
  - 시간외등락률순위
- `capture_uplowprice`
  - 상하한가 포착

### 5. 종목정보/펀더멘털

- `estimate_perform`
  - 종목추정실적
- `finance_balance_sheet`
  - 대차대조표
- `finance_income_statement`
  - 손익계산서
- `finance_profit_ratio`
  - 수익성비율

## `inquire-investor-time-by-market` 관련 주의사항

- 이 모듈은 레포에 이미 생성 프록시가 있음
- 하지만 파라미터 체계가 종목코드가 아니라 `시장구분 + 업종구분`
- 레거시 포스트맨 설명 기준:
  - `FID_INPUT_ISCD`: `KSP`, `KSQ`, `K2I`, `999`, `ETF`, `ELW`, `ETN` 등
  - `FID_INPUT_ISCD_2`: 위 시장구분에 따라 업종/상품 코드 체계가 달라짐
- 따라서 현재 종목 상세 카드에 그대로 연결하면 “하이닉스 수급”이 아니라 “코스피/업종/상품군 수급”을 종목 수급처럼 오해시킬 위험이 있음

## 현재 수급 UI와 직접 연결되는 해석 포인트

- `investor_trend_estimate`
  - 종목별 장중 추정
  - `외국인수량(가집계)`, `기관수량(가집계)`, `합산수량(가집계)`만 제공
  - 장중 `기금` 단독 필드는 없음
- 따라서 종목 카드에서 장중 `기금`을 단독으로 그리려면:
  - 별도 종목 장중 API가 더 있는지 추가 확인하거나
  - 시장/업종 레벨 API를 병행하되 UI에서 “종목별 아님”을 명시해야 함

## 추천 연동 순서

1. `inquire_investor`
   - 종목 현재 투자자 합산을 메인 수급 카드에 보강
2. `frgnmem_trade_trend` + `inquire_member`
   - 회원사/외국계 실시간 흐름 패널 추가
3. `program_trade_by_stock` + `program_trade_by_stock_daily`
   - 프로그램 매매 패널 추가
4. `pbar_tratio`
   - 상세 차트 하단 가격대별 거래비중/매물대 추가
5. `psearch_title` + `psearch_result`
   - 조건검색 기반 동적 워치리스트/알림
6. `estimate_perform` + `finance_*`
   - 종목 개요/펀더멘털 탭 확장

## 메모

- 현재 서비스는 “프록시 부재”보다 “프록시 이후 커스텀 집계와 프런트 노출 부족”이 더 큰 갭이다.
- 즉 다음 단계의 핵심은 생성된 KIS 프록시를 버리는 것이 아니라, 필요한 경로를 `market_live.go` 같은 집계 핸들러와 `strategy_builder` UI에 전략적으로 묶는 작업이다.

## `.env` 외 추가 요구사항 기준 분류

아래 분류는 “새 비밀값이 더 필요한가?”가 아니라, “실제 서비스 화면에 붙일 때 `.env` 외에 무엇이 더 필요한가?” 기준이다.

| 분류 | 대표 모듈 | `.env` 외 추가 필요사항 | 판단 |
| --- | --- | --- | --- |
| A. 인증만 있으면 바로 붙기 쉬움 | `inquire_investor`, `foreign_institution_total`, `program_trade_by_stock`, `program_trade_by_stock_daily`, `volume_power`, `capture_uplowprice`, `estimate_perform`, `finance_*` | 거의 없음 | 바로 연동 후보 |
| B. 정적 코드표/상수 필요 | `pbar_tratio`, `inquire_index_price`, `inquire_index_timeprice`, `inquire_investor_time_by_market`, `inquire_investor_daily_by_market`, 해외 지수 계열 | 업종코드, 지수코드, 화면분류코드 같은 상수 | 연동 가능하지만 코드표 정리 필요 |
| C. UI용 라벨/해석 매핑 필요 | `inquire_member`, `inquire_member_daily`, `frgnmem_trade_trend`, `frgnmem_pchs_trend` | 회원사 코드표, 외국계 창구 라벨 매핑 | API 호출은 가능해도 그대로는 읽기 어려움 |
| D. HTS/MTS 사용자 저장 상태 필요 | `intstock_grouplist`, `psearch_title`, `psearch_result` | HTS ID, 저장된 관심그룹, 저장된 조건검색식, `seq` | 키만으로는 부족 |
| E. 운영상 해석 규칙 필요 | `investor_trend_estimate`, `inquire_investor_time_by_market`, `foreign_institution_total` | 수량/대금/시장단위/종목단위 구분 규칙 | 잘못 붙이면 화면 의미가 틀어짐 |

## 모듈별 실무 메모

### A. `.env`만으로 바로 붙기 쉬운 그룹

| 모듈 | 메모 |
| --- | --- |
| `inquire_investor` | 종목 단위 현재 투자자 합산. 별도 코드표 없이 바로 카드화 가능 |
| `foreign_institution_total` | 장중 가집계 성격. 종목 랭킹/히트맵에 적합 |
| `program_trade_by_stock` | 프로그램 수급 체결 흐름. 트레이딩 앱 체감 가치 높음 |
| `program_trade_by_stock_daily` | 일별 프로그램 추이. 상세 패널에 적합 |
| `volume_power` | 체결강도 상위 랭킹. 즉시 활용 가능 |
| `capture_uplowprice` | 상하한가 포착. 시장 알림 카드에 적합 |
| `estimate_perform` | 추정실적. 종목 개요 패널에 적합 |
| `finance_balance_sheet`, `finance_income_statement`, `finance_profit_ratio` 등 | 재무 탭 확장용 |

### B. 정적 코드표/상수가 필요한 그룹

| 모듈 | 필요한 상수/코드 | 메모 |
| --- | --- | --- |
| `pbar_tratio` | `FID_COND_SCR_DIV_CODE=20113` 같은 화면코드 | 매물대/거래비중 화면용 |
| `inquire_index_price` | `U/0001`, `U/1001`, `U/2001` 등 | 코스피/코스닥/코스피200 |
| `inquire_index_timeprice` | `60/0001/U` 등 | 국내 지수 분봉 |
| `inquire_investor_time_by_market` | `KSP`, `KSQ`, 업종코드 | 종목별이 아니라 시장/업종별 |
| `inquire_investor_daily_by_market` | 시장코드 + 업종코드 + 날짜 | 장중이 아니라 일별 시장 수급 |
| 해외 지수 계열 | `SPX`, `.DJI`, `NDX` 같은 심볼 | 해외 지수 마스터 기준 관리 필요 |

### C. 라벨 매핑이 필요한 그룹

| 모듈 | 추가 필요 | 메모 |
| --- | --- | --- |
| `inquire_member` | 회원사 코드 → 한글명 매핑 | 숫자/약어만 보이면 UX가 약함 |
| `inquire_member_daily` | 회원사 코드표 | 종목별 창구 흐름 가독성 개선 필요 |
| `frgnmem_trade_trend` | 외국계 창구 라벨 | 틱 단위지만 화면 해석층이 필요 |
| `frgnmem_pchs_trend` | 회원사/전체 코드 해석 | `99999` 같은 상수도 함께 정리 필요 |

### D. HTS 저장 상태가 필요한 그룹

| 모듈 | 필요한 상태 | 메모 |
| --- | --- | --- |
| `intstock_grouplist` | HTS 관심종목 그룹 | 사용자가 HTS에서 미리 저장해야 의미 있음 |
| `psearch_title` | 서버 저장된 조건검색식 | 사용자별 데이터 |
| `psearch_result` | `seq`, HTS ID | 조건식 결과 조회용 |

### E. 해석 규칙이 필요한 그룹

| 모듈 | 해석 포인트 | 메모 |
| --- | --- | --- |
| `investor_trend_estimate` | 수량 기준 | 대금 그래프에 그대로 섞으면 안 됨 |
| `inquire_investor_time_by_market` | 시장/업종 기준 | 종목 수급처럼 표기하면 안 됨 |
| `foreign_institution_total` | 장중 가집계 | 확정치처럼 다루면 안 됨 |

## 구현 난이도 기준 로드맵

### 1차: 바로 붙이기 좋은 것

| 우선순위 | 모듈 | 이유 | 예상 난이도 |
| --- | --- | --- | --- |
| 1 | `inquire_investor` | 현재 수급 카드 보강 효과가 즉시 큼 | 낮음 |
| 2 | `program_trade_by_stock` | 종목 상세 차트와 궁합이 좋음 | 낮음 |
| 3 | `program_trade_by_stock_daily` | 프로그램 일별 추이 보강 | 낮음 |
| 4 | `volume_power` | 체결강도 랭킹 카드 즉시 가능 | 낮음 |
| 5 | `capture_uplowprice` | 장중 탐지/알림에 바로 활용 가능 | 낮음 |

### 2차: 코드표 붙이고 넓히기

| 우선순위 | 모듈 | 이유 | 예상 난이도 |
| --- | --- | --- | --- |
| 6 | `pbar_tratio` | 상세 차트 하단에 붙이면 트레이딩 체감이 큼 | 중간 |
| 7 | `inquire_member` | 호가/체결 옆 창구 흐름으로 확장 가능 | 중간 |
| 8 | `inquire_member_daily` | 창구 누적 동향 시각화 가능 | 중간 |
| 9 | `frgnmem_trade_trend` | 틱 기반 외국계 흐름으로 확장 가능 | 중간 |

### 3차: 사용자 저장 상태 연동

| 우선순위 | 모듈 | 이유 | 예상 난이도 |
| --- | --- | --- | --- |
| 10 | `intstock_grouplist` | HTS 관심그룹 연계 | 중간 |
| 11 | `psearch_title` | 조건식 목록 연동 | 중간 |
| 12 | `psearch_result` | 동적 조건검색 결과 보드 | 중간~높음 |

### 4차: 시장/업종 단위 확장

| 우선순위 | 모듈 | 이유 | 예상 난이도 |
| --- | --- | --- | --- |
| 13 | `inquire_investor_time_by_market` | 종목 화면이 아니라 시장 대시보드에 적합 | 중간 |
| 14 | `inquire_investor_daily_by_market` | 시장 수급 히스토리용 | 중간 |
| 15 | `foreign_institution_total` 확장 사용 | 랭킹/히트맵/섹터 뷰 강화 | 중간 |

## 현재 권장 순서

추천 구현 순서는 아래와 같다.

1. `inquire_investor`
2. `program_trade_by_stock`
3. `program_trade_by_stock_daily`
4. `pbar_tratio`
5. `inquire_member`
6. `frgnmem_trade_trend`
7. `psearch_title` + `psearch_result`

## 상태 메모

- 이 문서 상단의 감사 수치는 최초 작성 시점 스냅샷이다.
- 이후 `지수 보드` 추가로 국내/해외 지수 계열 일부는 이미 화면에 연결되기 시작했다.
- 따라서 “미연동 목록”은 절대값이라기보다 `우선순위 관리용 감사 베이스라인`으로 보는 것이 맞다.
