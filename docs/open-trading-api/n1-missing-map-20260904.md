# N1 B-2 시리즈×거래일 결손 지도 (2026-09-04)

> 결론: 기준 HEAD `93a6f8b1`의 N0 전수조사를 다시 실행하지 않고, N1 이중
> 원장의 최근 31일 projection으로 `expected=true` 결손 324,634좌표/43,051
> 시리즈를 확정했다. `partial|retry` 323,008좌표/42,970시리즈만 재수집
> 후보이며, `terminal` 1,626좌표/81시리즈는 증거 보존 대상으로서 재시도하지
> 않는다. NXT 빈 D 3,365개 중 현 roster∩현 master는 0개이므로 전부 정체다.

## 기준과 입력 증거

- N1 재측정 기준은 N0 완료 `93a6f8b1`이다.
- N0 정본 보고서 SHA-256은
  `4862b96bceae32f468c326a30845cdf38e9b334965c7d68c3df094f656fe76d6`다.
  여기서 writer-quiescent 92,320파일·복구 후 518,873,253행·구조 위반 0,
  빈 파일 17,530개와 `equity/nxt/D` 3,365개를 그대로 인수했다.
- `series-date-ledger.json`은 `20260805..20260904`, `scan_complete=true`,
  92,320파일·5,036,279,944바이트·563,946항목을 상한 안에서 재조정했다.
  SHA-256은
  `fb1943c8fc5b6ab1034eeb594b09a349f398828665352d9b9d62ceff8e9d4573`다.
- `market-ledger.json`은 6,164일 중 `confirmed_open` 6,140,
  `unverified` 24이며 SHA-256은
  `ac439588f41fef46be461fe4465b33a7fe831fd548aa96f7ca67ad1707e4c6e3`다.
  `unverified`를 휴장 또는 예상 거래일로 추정하지 않았다.
- 지도 생성기는 모든 `expected=true` 좌표가 동일 시장·날짜의
  `confirmed_open` 및 같은 `calendar_proof_id`를 갖는지 검사한다. 캔들 CSV
  내용은 다시 읽지 않는다.

## 산출물

상세 좌표는 Git 제외 런타임 증거로
`core-engine:/app/data/diagnostics/candle-store/n1-missing-map-20260904.jsonl`에
보존했다. 한 줄이 `(asset, market, venue, symbol, timeframe, trading_date)` 한
좌표이며 상태·처리방침·attempt/next retry/error·provider/request/calendar
proof·관측 행 해시·상장/eligibility 근거를 포함한다.

| 항목 | 값 |
|---|---:|
| JSONL 행 | 324,634 |
| JSONL 바이트 | 330,222,952 |
| JSONL SHA-256 | `51084a110eafe30ee6315ff98970ea01b7030e6e4cdc3d8baf6230b4e143b9a0` |
| manifest SHA-256 | `24ceda8ed301789c425bd74392192890a1a8409405a577dbf00f099179098720` |

manifest는 같은 디렉터리의
`n1-missing-map-20260904.manifest.json`에 있으며 입력 해시, 원장 상한,
상태·축별 좌표/시리즈 수, NXT 정체 분할, `full_rescan_performed=false`를
기록한다.

## 상태 판정

| 상태 | 좌표 | 시리즈 | B-2 처리 |
|---|---:|---:|---|
| `complete` | 238,023 | 39,752 | 지도에서 제외, 충족 |
| `no_trade` | 0 | 0 | 지도에서 제외, 충족 |
| `partial` | 99,733 | 4,918 | 재수집 후보: 행은 있으나 날짜를 덮는 종료 증명 없음 |
| `retry` | 223,275 | 38,176 | 재수집 후보: 확정 개장일에 증명된 결과 없음 |
| `terminal` | 1,626 | 81 | 재수집 제외: 비재개 실패 증거 보존 |

시리즈 수는 상태 사이에 겹칠 수 있다. `partial|retry`의 합집합이 실제 다음
단계 입력인 42,970시리즈다. `terminal`은 N0 단일 표의 수치를 단순 복사한
것이 아니라 최근 31일의 시리즈×날짜 좌표로 투영한 값이므로 N0의
`coverage_unattainable` 합계와 직접 비교하지 않는다.

자산별 결손 좌표는 다음과 같다.

| 자산 | partial | retry | terminal |
|---|---:|---:|---:|
| 국내 채권형 | 0 | 21 | 0 |
| 국내 파생 | 19 | 4 | 0 |
| 국내 주식(KRX+NXT) | 98,677 | 2,444 | 1,578 |
| 미국 주식 | 504 | 220,757 | 48 |
| 국내 지수 | 521 | 46 | 0 |
| 미국 지수 | 12 | 3 | 0 |

큰 축은 미국 주식 D `retry` 173,019, 국내 KRX 1분 `partial` 85,959,
미국 주식 W `retry` 35,731, NXT 1분 `partial` 12,718, 미국 주식 M
`retry` 11,983 순이다. 좌표 수를 provider 호출 수로 간주하지 않고 다음
단계에서 시리즈별 재개 요청으로 묶는다.

## NXT 빈 D 정체 판정

NXT D 파일에는 행 검사를 하지 않고 크기 0인 파일명만 날짜가 있는 roster와
현행 4,306종목 KR master에 조인했다. roster의 `covers_to=20260903`, 현 편입
606종목이며 현 편입∩master도 606종목이다.

| 분류 | 빈 D 파일 |
|---|---:|
| 현 roster∩현 master | 0 |
| 과거 roster∩현 master | 0 |
| roster 이력 없음∩현 master | 2,883 |
| 현 master 밖 | 482 |
| 합계 | 3,365 |

과거 roster이면서 현 master인 종목 자체는 394개지만 모두 비어 있지 않다.
따라서 E에서 제거한 과거 편출 호출을 되살리지 않으며 빈 D로 인한 재수집
대상은 0개다.

## 기각과 다음 단계 경계

- N0 전수 스캐너 재실행은 중복 조사이므로 기각했다.
- 빈 NXT D를 모두 결손으로 간주하는 방식은 현재 편입 근거가 없어 기각했다.
- `partial`을 완료로 올리거나 `terminal`을 retry로 되돌리는 방식은 A/D의
  종료 증명·실패 계약을 깨므로 기각했다.
- B-2에서는 지도만 만들었다. 브로커·키움·주문 호출은 모두 0건이다.
  다음 독립 단계가 이 지도의 `partial|retry`를 안전한 시리즈 단위로
  재수집하며, 그 뒤에만 B-3 재조사를 수행한다.

## 재현 명령

```bash
scripts/build-n1-missing-map.py \
  --series-ledger /tmp/n1-series-date-ledger-91c406ba.json \
  --series-ledger-ref core-engine:/app/data/candle-ingestion/series-date-ledger.json \
  --market-ledger /tmp/n1-market-ledger-91c406ba.json \
  --market-ledger-ref core-engine:/app/data/shared/market-calendar/market-ledger.json \
  --n0-report docs/open-trading-api/n0-candle-integrity-audit-20260904.md \
  --nxt-roster data/candle-store/equity/nxt/_roster.json \
  --kr-master data/shared/catalog/kr/symbols.json \
  --nxt-d-dir data/candle-store/equity/nxt/D \
  --output /tmp/n1-missing-map-20260904.jsonl \
  --output-ref core-engine:/app/data/diagnostics/candle-store/n1-missing-map-20260904.jsonl \
  --manifest /tmp/n1-missing-map-20260904.manifest.json \
  --baseline-head 93a6f8b1
```
