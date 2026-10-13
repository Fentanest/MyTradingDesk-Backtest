# Alpha Vantage API 명세 — 실적 발표 transcript 중심

> **결론 (2026-09-01)**: 이 프로젝트는 Alpha Vantage를 실적 발표 transcript와
> 재무·뉴스 보강에만 사용한다. OHLCV·기술지표 공급자 선택지는 캔들스토어 원칙과
> 무료 25회/일 예산을 침해하므로 제거했다. 일일 리셋 시각을 특정 자정으로 간주하는
> 구현과 서버 잔여량처럼 보이는 표시는 공식 근거가 없어 기각했다.
>
> **근거 범위**: Gemini 공식 문서 조사(2026-09-01)를 Claude가 검증한 결과와
> `demo` 키 응답 스키마 실측을 정본 계획서에 확정한 뒤 옮겼다. 아래에서 공식 문서로
> 확인하지 못한 내용은 반드시 **확인불가** 또는 **커뮤니티 통설**로 구분한다.

## 1. 프로젝트 적용 범위

| 표면 | 상태 | 프로젝트 판단 |
| --- | --- | --- |
| `EARNINGS_CALL_TRANSCRIPT` | 사용 | 주 용도. 분기 실적 발표 발화와 발화별 sentiment를 읽는다. |
| 회사 재무·뉴스 API | 유지 | 가격이 아닌 연구 보강 경로로 유지한다. |
| `TIME_SERIES_*`·기술지표 | 공급자 선택에서 제거 | 외부 가격 이력을 직접 읽지 않고 향후 데스크 캔들스토어를 따른다. |

런타임의 현재 transcript 호출자는
[`advanced_market_data.py`](../../apps/tradingagents/tradingagents/dataflows/advanced_market_data.py)이며,
키는 `ALPHA_VANTAGE_API_KEY`로 주입한다. API 키 값은 URL·로그·원장에 기록하지 않는다.

## 2. 공통 요청 계약

- Base URL: `https://www.alphavantage.co/query`
- 인증: HTTPS query parameter `apikey`
- 기능 선택: query parameter `function`
- 공식 문서: [Alpha Vantage API Documentation](https://www.alphavantage.co/documentation/)
- 최종 대조일: 2026-09-01

Alpha Vantage 오류와 제한 알림은 정상 데이터와 같은 JSON 표면에 섞일 수 있다. 현재
확인된 판별 키는 `Error Message`, `Note`, `Information`이다. HTTP 200만으로 성공을
판정하지 않고 이 키와 기대 스키마를 먼저 검사해야 한다. 정확한 메시지 문구와 숫자는
서비스 정책에 따라 바뀔 수 있으므로 문자열 전체 일치 판정은 사용하지 않는다.

## 3. 무료 호출 한도와 카운터 해석

| 항목 | 확인 결과 | 근거 |
| --- | --- | --- |
| 무료 일일 호출 | **25회/일** | [공식 FAQ/Support](https://www.alphavantage.co/support/), 2026-09-01 |
| 공식 리셋 시각·시간대 | **확인불가** | 공식 문서·FAQ에 특정 자정 또는 시간대가 명시되지 않음 |
| 롤링 24시간 적용 | **커뮤니티 통설, 공식 확인불가** | [Macroption 해설](https://www.macroption.com/alpha-vantage-api-limits/), 2026-09-01 |
| 분당 5회 | **과거 커뮤니티 통설, 현행 공식 확인불가** | 위 Macroption 해설 |
| 응답의 잔여 횟수 필드 | 공식 계약에서 **확인불가**; 검증 표본에는 없음 | 공식 문서와 `demo` 표본 대조, 2026-09-01 |

따라서 웹 카운터는 공급자 서버의 권위 있는 잔여량이 아니라 이 애플리케이션이 관측한
발신 원장에서 계산한다. ET 일자와 rolling 24시간 중 더 큰 사용량을 25에서 차감하고,
한도 알림을 받으면 유효 창 동안 소진 latch를 유지한다. 같은 키를 다른 프로그램에서
쓴 호출은 관측할 수 없으므로 API는 항상 `authoritative:false`를 반환해야 한다.

## 4. `EARNINGS_CALL_TRANSCRIPT`

공식 문서는 이 기능을 무료 API 키 표면에 포함하고 2010Q1부터의 이력을 설명한다.
요청은 다음 네 query parameter를 사용한다.

| 이름 | 필수 | 값·형식 |
| --- | --- | --- |
| `function` | 예 | 고정값 `EARNINGS_CALL_TRANSCRIPT` |
| `symbol` | 예 | 주식 ticker, 예: `IBM` |
| `quarter` | 예 | `YYYYQn`, 예: `2024Q1` |
| `apikey` | 예 | 사용자 API 키 |

공식 예시 응답은
[IBM 2024Q1 demo query](https://www.alphavantage.co/query?function=EARNINGS_CALL_TRANSCRIPT&symbol=IBM&quarter=2024Q1&apikey=demo)다.
Claude가 2026-09-01에 `demo` 키로 검증한 응답 스키마는 다음과 같다. 이는 스키마
검증 근거이며 Codex의 개발·테스트에서는 해당 endpoint를 호출하지 않았다.

```text
object
├── symbol: string
├── quarter: string
└── transcript: array<object>
    ├── speaker: string
    ├── title: string
    ├── content: string
    └── sentiment: string
```

`sentiment`는 표본에서 문자열이었다. 숫자로 사용할 때는 클라이언트가 명시적으로
변환하고, 누락·비수치 값은 원문 보존 후 결측으로 처리한다. `transcript`가 없거나
오류 판별 키가 있으면 정상 transcript로 간주하지 않는다.

## 5. 한도·오류 감지 계약

1. 실제 HTTP send 직전에 호출 원장을 append한다. 타임아웃·전송 실패·재시도도 이미
   발신했다면 각각 한 호출로 센다.
2. JSON object의 `Note` 또는 `Information`이 호출 빈도·한도 알림이면 소진 latch를
   기록한다. `Error Message`는 요청/인증 오류로 분류한다.
3. 오류 응답도 HTTP 200일 수 있으므로 status code 단독 성공 판정을 금지한다.
4. 공급자가 공식 reset 시각을 공개하지 않았으므로 ET 자정에 잔여량이 확정 복구된다는
   문구를 노출하지 않는다. ET 일자 값은 보수적 두 창 계산의 한 입력일 뿐이다.

## 6. 확인불가·기각 사항

- 정확한 일일 reset 시각과 기준 시간대: **공식 확인불가**.
- rolling 24시간 정책과 분당 5회: **커뮤니티 통설이며 공식 확인불가**.
- 서버가 보장하는 remaining header/body field: **공식 확인불가**.
- `Note`/`Information`의 영구적인 정확 문구: **확인불가**. 키와 의미 기반으로 판별한다.
- 외부 프로세스의 동일 키 사용량: 로컬 원장이 관측할 수 없어 권위 있는 수치로 표시하지
  않는다.

## 7. 출처

- [Alpha Vantage API Documentation](https://www.alphavantage.co/documentation/) — endpoint,
  인증, transcript 무료 제공·커버리지·요청 형식 (조회 2026-09-01)
- [Alpha Vantage FAQ/Support](https://www.alphavantage.co/support/) — 무료 25회/일
  (조회 2026-09-01)
- [EARNINGS_CALL_TRANSCRIPT demo 응답](https://www.alphavantage.co/query?function=EARNINGS_CALL_TRANSCRIPT&symbol=IBM&quarter=2024Q1&apikey=demo)
  — 응답 필드 표본 (Claude 검증 2026-09-01; Codex 재호출 0건)
- [Macroption: Alpha Vantage API limits](https://www.macroption.com/alpha-vantage-api-limits/)
  — 분당 제한·rolling 해석의 커뮤니티 자료, 공식 근거 아님 (조회 2026-09-01)
