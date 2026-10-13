# 반박 원문 대조 조사 A
## docs/jobs/archive/m2-rebuttal-20260909/r1.md (1~589행)
- 채택 조항:
  - §1 D3 / 123행 ㆍ n1_data_ledger_contracts.py:75,77... 무손실/last-good 계약으로 대체하되 테스트 자체를 삭제해서 통과시키지 않는다 ㆍ T-N1-a (W-R01) ㆍ 이미 반영 ㆍ 계획 §3.1 T-N1-a와 W-R01에 "cap 초과 방지 옛 원장 불변을 실제 단위 테스트로 고정" 명시됨.
- 기각 대안:
  - 테스트 삭제로 통과시키기 (계획에서 기각 유지)
## docs/jobs/archive/m2-rebuttal-20260909/r2.md (1~425행)
- 관련 없음

## docs/jobs/archive/m2-rebuttal-20260909/r3.md (1~297행)
- 관련 없음

## docs/jobs/archive/m2-rebuttal-20260909/r4.md (1~291행)
- 관련 없음
## docs/jobs/archive/n13-rebuttal-20260907/r1.md (1~602행)
- 채택 조항:
  - §1.1 / 23행 ㆍ "schema 2 토스 partial" ㆍ T-U1 (W-IJ) ㆍ 이미 반영 ㆍ 계획 §3.2 W-IJ에 반영됨.
  - §2 / 95행 ㆍ "D2 한쪽 적격이면 그 쪽으로 계산" ㆍ T-U3 (W-IJ) ㆍ 이미 반영 ㆍ 계획 §3.2 W-IJ.
  - §3 / 118행 ㆍ "native_currency_totals 추가" ㆍ T-U8 (W-IJ) ㆍ 이미 반영 ㆍ 계획 §3.2 W-IJ.
  - §9 / 207행 ㆍ "날짜 전진 책임을 기존 적재기에 둔다" ㆍ T-U9 (W-B) ㆍ 이미 반영 ㆍ 계획 §3.1 W-B.
  - §11 / 263행 ㆍ "거래 평가용 캐시 항목은 candles와 검증 증명 함께" ㆍ T-F1 (W-F1) ㆍ 이미 반영 ㆍ 계획 §3.3 W-F1.
- 기각 대안:
  - USD 현금 0으로 처리 (계획에서 기각 유지)

## docs/jobs/archive/n13-rebuttal-20260907/r2.md (1~586행)
- 채택 조항:
  - §3.1 / 99행 ㆍ "유효 응답의 USD 행 부재는 ... partial 유지" ㆍ T-U1 (W-IJ) ㆍ 이미 반영.
  - §3.14 / 211행 ㆍ "B=256MiB, 단일 항목 64MiB" ㆍ T-F4 (W-F4) ㆍ 이미 반영 ㆍ 계획 §3.3 W-F4.
- 기각 대안:
  - 정상 응답인데 USD 행이 없으면 USD=0 (계획에서 기각 유지)

## docs/jobs/archive/n13-rebuttal-20260907/r3.md (1~481행)
- 채택 조항:
  - §3 / 129행 ㆍ "U1: 미확정0 금지, 계좌별 durable triplet" ㆍ T-U1 (W-IJ) ㆍ 이미 반영.
  - §3 / 138행 ㆍ "U10: 명세 확인 전용 LS 채널과 Redis->Go SSE/poll" ㆍ T-U10 (W-B) ㆍ 이미 반영.
- 기각 대안:
  - 없음

## docs/jobs/archive/n14-rebuttal-20260907/r1.md (1~525행)
- 채택 조항:
  - §5 / 241행 ㆍ "첫 창 ET 금요일20:10, 둘째 창의 요일/시각" ㆍ T-D (W-D) ㆍ 추가 필요 ㆍ 계획서에 명시적 시간 부족할 수 있음.
  - §6 / 256행 ㆍ "legacy display와 거래용 checked 경로의 구분" ㆍ T-E (W-E) ㆍ 추가 필요 ㆍ 계획서에 legacy와 checked 구분이 모호함.
- 기각 대안:
  - 미장 ConfirmedClosed 신설 (계획에서 기각됨)
## docs/jobs/archive/n14-rebuttal-20260907/r2.md (1~622행)
- 채택 조항:
  - §0.1 / 14행 ㆍ "적용용 override와 기록용 metadata 분리" ㆍ T-A (W-A) ㆍ 이미 반영.
  - §0.1 / 23행 ㆍ "현재가 열만 당일 등락색으로 교체" ㆍ T-J (W-IJ) ㆍ 이미 반영.
  - §0.1 / 26행 ㆍ "legacy/checked 구분" ㆍ T-E (W-E) ㆍ 이미 반영.
  - §0.1 / 28행 ㆍ "Go/Rust/env/UI cap" ㆍ T-F (W-F) ㆍ 이미 반영.
  - §0.1 / 31행 ㆍ "소비 기반 완료와 N10 고유 gate 구별" ㆍ T-H (W-H) ㆍ 이미 반영.
  - §0.1 / 32행 ㆍ "M1-B 실제 배정 여부" ㆍ T-O (W-O) ㆍ 이미 반영.
  - §0.1 / 33행 ㆍ "포함/제외 목록 반영" ㆍ T-X (W-X) ㆍ 이미 반영.
- 추가 필요:
  - S1, A1, A2, A4, A5, A6, B1, B2, I1, C1, D1, E2, G1, G2, V1 조항들.

## docs/jobs/archive/n14-rebuttal-20260907/r3.md (1~518행)
- 채택 조항:
  - §0.1 / 11행 ㆍ "N7/N9/N13/N1/M1 digest 5개 일치" ㆍ T-S1 (W-N7S9) ㆍ 이미 반영.
  - §0.1 / 13행 ㆍ "유효 증거 선별·최종 conflict unverified" ㆍ T-A (W-A) ㆍ 이미 반영.
  - §0.1 / 22행 ㆍ "Go bounded range·Rust deserialize 전 byte cap" ㆍ T-E (W-E) ㆍ 이미 반영.
  - §0.1 / 23행 ㆍ "동일 config identity·Toss 주입" ㆍ T-G (W-G) ㆍ 이미 반영.
- 추가 필요:
  - A1, A4, A5, A6, B2, I2, C1, D1, G2 조항들.

## docs/jobs/archive/n14-rebuttal-20260907/r4.md (1~356행)
- 채택 조항:
  - A1, A4, A5, A6, B2, I2, C1, D1, G2 조항들 ㆍ 추가 반영 됨.
- 추가 필요:
  - A5-R4a, A5-R4b 새 반례.

## docs/jobs/archive/n14-rebuttal-20260907/r5.md (1~294행)
- 채택 조항:
  - A5-R4a, A5-R4b ㆍ 이미 반영. 이견 0 달성.
- 추가 필요:
  - 없음.

## docs/jobs/archive/n13-rebuttal-20260907/delta-u11-u12-r1.md (1~453행)
- 채택 조항:
  - §1 / 13행 ㆍ "U11 당일·선택 축·전체 창" ㆍ T-U11 (W-IJ/W-B) ㆍ 부분 반영.
  - §1 / 15행 ㆍ "U12 행 밀도·모바일" ㆍ T-U12 (W-B/W-N2) ㆍ 이미 반영.
- 추가 필요:
  - U11 실제 운영 응답 실측, U12 요약 띠의 통화 분리, 원본 매입금액과 수량x평단 차이 결정.

## docs/jobs/archive/n13-rebuttal-20260907/delta-u11-u12-r2.md (1~396행)
- 채택 조항:
  - §1 / 14행 ㆍ "U11 실제 3m 삼축 날짜 혼입" ㆍ T-U11 ㆍ 이미 반영.
  - §1 / 15행 ㆍ "U11 날짜·슬롯·전체 표시 창" ㆍ T-U11 ㆍ 이미 반영.
  - §1 / 16행 ㆍ "U11 원천 정규화·overlay·캐시·예외·회귀" ㆍ T-U11 ㆍ 이미 반영.
  - §1 / 17행 ㆍ "U12 밀도·모바일·통화 분리·결손" ㆍ T-U12 ㆍ 이미 반영.
- 추가 필요:
  - U12 행·세전 합계·세후 분모 (사용자 결정 A/B). 

## 추가 필요 및 충돌 요약표
- 추가 필요 사항:
  - N14 T-D (둘째 창의 요일/시각 명시 부족)
  - N14 T-E (legacy display와 checked 경로의 구분 모호)
  - N13 T-U12 (사용자 결정 A/B 필요 - 행/합계 산식 기준)
- 충돌 사항:
  - 없음.

Gemini