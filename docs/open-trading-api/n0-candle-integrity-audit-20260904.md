# N0 캔들스토어 전수조사 결과 (2026-09-04)

> 결론: writer를 멈춘 일관 시점에서 로컬 92,320파일·5.19억 행을 전수
> 검사했다. 확정 오염은 W/M/Y 논리 버킷 중복 230,909행이었고,
> reason·원본/결과 SHA-256·행 좌표를 남긴 후 격리했다. 복구 후 구조 위반은
> 0건이다. 의심 후보와 원본 보존 불가 구간은 canonical 파일을 수정하지 않았다.

## 안전 게이트와 실행 범위

- 기준 HEAD: `d21dd1132e9db44fc814c1823cf75f97b36cc0d2`.
- `core-engine`이 KRX/NXT candle writer를 동시에 소유하므로 2026-09-04 11:16 KST에
  이 서비스를 정지하고, 종료 상태와 작업 프로세스 부재를 확인한 뒤 스캔했다.
- 스캐너는 파일 전/후 `stat`·SHA-256를 대조하고 변경 파일을 안정화될 때까지
  재독한다. 실제 `changed_during_scan=0`, `unstable_files=[]`였다.
- 전수의 뜻은 로컬 전건 검사이다. provider를 9만 파일 단위로 재호출하지 않았고,
  NXT 의심 2종목에만 정확한 `t8451 K/N`을 읽기 조회했다.

## 1. 전수 구조 검사

| 항목 | 복구 전 | 복구 후 |
| --- | ---: | ---: |
| 스캔 파일 | 92,320 | 92,320 |
| 스캔 행 | 519,103,523 | 518,873,253 |
| 구조 위반 행 | 230,909 | 0 |
| 구조 위반 파일 | 9,348 | 0 |
| D UTC 자정 위반 | 0 | 0 |
| W/M/Y 논리 버킷 중복 | 230,909 | 0 |
| 스캔 중 변경/불안정 파일 | 0 / 0 | 0 / 0 |

확정 오염은 `equity` 230,907행과 `index` 2행이다. 같은 W/M/Y 버킷에
여러 source label이 공존했다. 복구는 버킷 내 가장 늦은 UTC 자정 label을
보존했고 OHLCV를 합성하지 않았다. 실행 결과는
`data/candle-store/_quarantine/n0-bucket-duplicates-20260904/`에 있다.

- `reason.json`: 파일별 before/after hash, 행 수, 사유.
- `*.rejected.tsv`: line, bucket, 제거 timestamp, 보존 timestamp, row SHA-256, 원행.
- `applied-report.json`: 9,348파일·230,909행 적용 완료 증거.

재발 방지로 `candle_store` 읽기·merge·replace 경로 모두가 D는 일자,
W/M/Y는 ISO 주·월·년 버킷당 가장 느진 label 1행만 보존하게 했다.

## 2. 빈 파일 인벤토리

빈 파일 17,530개는 오염으로 간주하지 않고 축별 completeness 증거로
분리했다.

| family/axis/period | 개수 | family/axis/period | 개수 |
| --- | ---: | --- | ---: |
| `derivatives/cme/1m` | 2 | `derivatives/cme/D` | 2 |
| `equity/krx/1m` | 461 | `equity/krx/M` | 1 |
| `equity/krx/Y` | 1 | `equity/nxt/1m` | 3,758 |
| `equity/nxt/D` | 3,365 | `equity/nxt/M` | 2,512 |
| `equity/nxt/W` | 3,365 | `equity/nxt/Y` | 3,550 |
| `equity/us/M` | 42 | `equity/us/W` | 7 |
| `equity/us/Y` | 464 |  |  |

NXT 빈 파일의 대부분은 LS `t8451/N`이 현재 편입 종목만 서빙하는 제약과
관련된다. 따라서 빈 파일 개수를 바로 결손이나 격리 대상으로 바꾸지 않았다.

## 3. NXT raw 원장 대조와 판정

NXT 공시 raw 369파일의 보존 구간은 2025-03-04~2026-09-03이다.
값 대조는 수정주가 store와 비수정 raw의 차이를 고려해 격리 근거가 아닌
`suspect`로만 분류했다.

| 원시 증거 | 건수 | 최종 판정·조치 |
| --- | ---: | --- |
| raw/store 값 불일치 | 11,883 | `suspect`, 격리 0 |
| NXT 개장 전 W/M/Y 행 | 22,339 | `suspect`, 격리 0 |
| KRX/NXT 20행+ 장기 동일 후보 | 2 | 아래 정확 재조회 후 `coverage_unattainable` |
| raw 양의 체결 좌표가 store에 없음 | 841 | 33 `missing_retryable`, 808 `coverage_unattainable` |
| raw 0거래·store 행 없음 | 409 | `expected_empty/no_trade` |

장기 동일 후보의 정확한 LS 축 재조회 결과는 다음과 같다.

| 종목 | `t8451/K` | `t8451/N` | 판정 |
| --- | --- | --- | --- |
| `094820` | 4,643행 | 0행 | NXT 과거 축을 현재 LS로 입증 불가; 격리 금지 |
| `298000` | 1,999행 | 0행 | NXT 과거 축을 현재 LS로 입증 불가; 격리 금지 |

841 결손은 NXT 전수 roster로 다시 나뉘었다. 편출 6종목의 808건은
store가 전부 비어 있고 LS가 과거 N축을 제공하지 않아 `coverage_unattainable`이다.
현 편입 11종목(`005440`, `005490`, `026890`, `026960`, `031430`, `031980`,
`039840`, `071050`, `071320`, `095340`, `095500`)의 2026-09-01~03 33건은 2026-09-04
수동 `venue=nxt&periods=D` 증분 런으로 single-writer 재적재했다. 런은
1,000/1,000·오류 1로 12:12:16 KST에 terminal이었고, 유일한 오류 `064260`은
이 11종목에 속하지 않는다. 최종 raw 대조에서 결손이 841→808로 줄어 33건 전부의
수렴을 확인했다. raw OHLCV를 canonical store에 직접 넣지 않았다.

최종 스캐너의 기계 분류는 `suspect=34,224`, `missing_retryable=808`,
`expected_empty/no_trade=409`, raw 보존 종료일 다음 날인 2026-09-04 store 좌표
`coverage_unattainable=606`이었다. 그 뒤 exact K/N 재조회 2건과 roster/lifecycle
판정을 적용해 장기 동일 후보 2건과 편출 808건을 `coverage_unattainable`로 옮겼다.
따라서 아래 표는 기계 후보가 아니라 최종 운영 판정이다.

## 4. 최종 판정표

| 판정 | 건수 | 격리/조치 |
| --- | ---: | --- |
| `confirmed_invalid` | 230,909 | 사유·hash·좌표 기록 후 격리, 재스캔 0 |
| `suspect` | 34,222 | canonical 불변, 격리 0 |
| `missing_retryable` | 0 | 최초 33건은 단일 writer 재적재 후 전부 수렴 |
| `expected_empty/no_trade` | 409 | 정상 빈 좌표 |
| `coverage_unattainable` | 1,416 | 편출 결손 808 + 정확 재조회 불가 2 + raw 보존창 밖 당일 store 606; 격리 0 |

## 5. 재현 명령

```bash
.venv-tests/bin/python scripts/scan-candle-integrity.py \
  --root data/candle-store \
  --nxt-archive-root data/nxt-archiver/archive \
  --workers 8 --max-details 500 \
  --report /tmp/n0-candle-integrity-20260904.json

.venv-tests/bin/python scripts/repair-candle-bucket-duplicates.py \
  --root data/candle-store \
  --scan-report /tmp/n0-candle-integrity-20260904.json \
  --report /tmp/n0-candle-bucket-repair-plan-20260904.json

.venv-tests/bin/python scripts/scan-candle-integrity.py \
  --root data/candle-store \
  --nxt-archive-root data/nxt-archiver/archive \
  --workers 8 --max-details 500 \
  --report /tmp/n0-candle-integrity-final-20260904.json
```

적용은 권한이 동일한 candle-store volume 내부에서 `--apply`를 추가해 수행했다.
원본 보존을 포함한 적용 재실행은 필요하지 않다. 스크립트는 이미 정상인
파일에서는 변경 0인 멱등 계획을 낸다.
