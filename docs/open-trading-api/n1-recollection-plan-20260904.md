# N1 B 결손 재수집 계획·진실성 경로 (2026-09-04)

> BT-DEGATE 현행 대체(2026-11-09 사용자 결정): 아래 04~09시 승격·송신 제한은 폐기됐다. 명시 재수집은 시간창·수집 대상·자동 수집 정지와 무관하게 요청하며, 기존 실제 호출 한도·저널·오류 행 격리는 유지한다. 과거 구현 이력은 보존한다.

> 결론: B-2 결손 324,634좌표를 시리즈 단위로 묶되 terminal·F·비LS
> 소유권을 호출 전에 분리했다. B가 보낼 수 있는 것은 LS 소유
> 149,968좌표/30,865시리즈다. 관측 행에서 계산한 최소 114,833페이지는
> 실제 호출 예산이 아니라 하한이므로 전량을 한 번에 큐잉하지 않는다. 첫 배치는
> 최소 1페이지인 100시리즈로 제한했고, 2026-09-04 15:55 KST의 창 밖
> preflight에서는 transport 0건이다.

## 입력과 projection

- 기준 HEAD는 N0 완료 `93a6f8b1`이다. N0 전수조사는 재실행하지 않았다.
- B-2 JSONL SHA-256은
  `51084a110eafe30ee6315ff98970ea01b7030e6e4cdc3d8baf6230b4e143b9a0`,
  manifest SHA-256은
  `24ceda8ed301789c425bd74392192890a1a8409405a577dbf00f099179098720`다.
- `build-n1-recollection-plan.py`는 43,051시리즈를 메모리에 묶되 캔들 파일은
  읽지 않는다. 같은 시리즈의 날짜 범위·상태별 좌표·달력 proof ID·관측 행수를
  보존한다.
- plan JSONL은 43,051줄, SHA-256
  `b84921385cef9df3db6cd233bc3ec6edb912439de673bd455ec25a34be930514`,
  manifest SHA-256
  `7dd395aa2cfe328e674f063c078894a1ce278018610278dab4dac816e78c002c`다.
  대용량 실행 증거이므로 git에 넣지 않고
  `core-engine:/app/data/diagnostics/candle-store/`에 보존한다.

| 소유권 | 좌표 | 시리즈 | 관측 페이지 하한 | B 발신 |
|---|---:|---:|---:|---|
| `b_ls_recollection` | 149,968 | 30,865 | 114,833 | 가능 |
| `f_us_daily_prefilter` | 173,019 | 12,104 | 12,104 | 금지, F 소유 |
| `blocked_non_ls_provider` | 21 | 1 | 1 | 금지, KIS 채권 |
| `terminal_evidence_only` | 1,626 | 81 | 0 | 금지 |

terminal과 partial/retry가 섞인 시리즈가 있다면 terminal이 시리즈 전체에
우선해 range 병합으로 재시도하지 않는다. 실데이터에서는 그런 혼합이 0건이었다.
미국 주식 D는 정본 F-2b의 g3204 사전필터 소유다. 채권 21좌표의 기존 provider는
KIS `FHKBJ773701C0`이므로 사용자가 허용한 신규 KIS 달력 tuple 밖이며 B에서
차단했다.

## typed 재수집 경로

기존 E-CTL은 주식만 오래된 whole-range adapter로 우회해 `ProviderProof`, raw
response, `end_proof`를 남기지 않았다. 이 상태에서는 행이 채워져도 D 원장이
분봉을 `partial`로 유지하므로 재수집이 수렴할 수 없다. 따라서 주식도 공통
페이지 state machine으로 통합했다.

- 국내 주식은 venue를 exact `K|N|U`로 바꿔 t8451/t8452를 호출한다.
- 미국 주식은 canonical universe의 exchange code로 g3204/g3203을 호출한다.
- 모든 페이지는 원문을 content-addressed 보존하고 cursor 전후·continuation·
  OutBlock·provider code·request/response hash를 proof에 기록한 뒤 merge한다.
- bounded request의 최저 provider 날짜를 checkpoint에 누적한다. continuation이
  남았어도 요청 시작일을 넘은 페이지에서만 `RequestedRangeCovered`로 완료한다.
- `tr_cont=N` 또는 후속 0행이 요청 floor보다 얕으면
  `coverage_unattainable` 비재개 실패다. 커서 소실·정체는 여전히 완료 증명이
  아니다.
- B 입력은 모두 `confirmed_open` 좌표이므로 첫 페이지의 정상 0행도 완료가
  아니라 resumable 결손이다. 같은 checkpoint에서 최대 3회만 자동 재시도하고
  이후 `failed/resumable`을 유지해 B-3이 `retry`로 재판정하게 한다.

## import와 시간 경계

내부 `/internal/candles/ingestion/integrity-recollection`은 plan이 제공한 exact
시리즈·날짜 범위를 `request_source=integrity_recollection`, state `new`로만
내구 등록하고 receipt에 B-2 map hash를 기록한다. handler에는 transport handle이
없다. provider가 `ls:`가 아니거나 미국 주식 D이면 등록 전에 거부한다.

자동 scheduler는 KST `04:00 <= local < 09:00`에서만 이 source를 `new → queued`
전환한다. dispatch도 같은 시간 조건을 다시 검사하므로 창 밖 기동·기존 wake가
호출을 시작할 수 없다. importer는 기본 dry-run, 최대 500시리즈이며 plan/manifest
SHA와 owner를 다시 검증한다.

첫 batch dry-run은 100시리즈/관측 페이지 하한 100이다. 축은 국내 주식 KRX D
66, W 15, M 17, 1m 1과 국내 파생 D 1이다. dry-run JSON SHA-256은
`182fa0312d0e2561be6fc5300f4de03c996743d8357e4a2538913cbe6d4c448a`다.
창 밖에서는 실제 import를 하더라도 provider 호출이 없지만, 새 binary 배포와
runtime 등록 결과는 별도 운영 증거로 기록한 뒤에만 배치를 시작한다.

## batch 0 등록 증거

재수집 경로 커밋 `57eb5349ccf0e8ec2fc26cf09329e02b31d61b81`을 같은
full revision label의 Core 이미지로 빌드해 2026-09-04 16:13 KST에 교체했다.
컨테이너 `562c4b610759`는 `healthy`, LS firewall 원장은 `ready` 및
`missing_source_roles=[]`였다.

16:14:35 KST에 위 100시리즈를 `--execute`로 등록했다. 결과는 created 100,
duplicate 0이고 모든 응답이 `state=new`, `transport_started=false`였다. import
JSON은
`core-engine:/app/data/diagnostics/candle-store/n1-recollection-batch-000-import.json`,
SHA-256
`222d18fa761ff2507735fbca7c860f37019b2f0b6aee3e67ebbbee96e919aae1`다.
시리즈별 receipt도 100개이며 첫 receipt는 B-2 map SHA, exact
`derivative_kr/krx/A0169000/D`, `20260902..20260903`,
`transport_started=false`를 기록했다.

등록 직후 status는 cohort total/new 100, queued/running/completed/failed 0,
attempt 집합 `[0]`, `window_open=false`다. 같은 시각 증가한 t8451/t8452는
기존 16:10 KRX 정기 갱신기 source이며 B cohort가 아니다. 이를 E-CTL B 호출로
오인해 기존 consumer 32건을 잠시 pause했으나 즉시 같은 32건을 resume해 원상
복구했고, B 100건의 상태·attempt는 불변이었다.

따라서 batch 0은 내구 등록까지 완료했지만 재수집 완료가 아니다. scheduler가
다음 KST 04:00에만 `new → queued`로 승격한다. 100건의 terminal 상태와 provider
proof를 확인하기 전에는 B-3 재조사와 F를 시작하지 않는다.

## 재현 명령

```bash
scripts/build-n1-recollection-plan.py \
  --missing-map /tmp/n1-missing-map-20260904.jsonl \
  --missing-map-manifest /tmp/n1-missing-map-20260904.manifest.json \
  --output /tmp/n1-recollection-plan-20260904.jsonl \
  --manifest /tmp/n1-recollection-plan-20260904.manifest.json \
  --output-ref core-engine:/app/data/diagnostics/candle-store/n1-recollection-plan-20260904.jsonl \
  --baseline-head 93a6f8b1

scripts/import-n1-recollection-plan.py \
  --plan /tmp/n1-recollection-plan-20260904.jsonl \
  --manifest /tmp/n1-recollection-plan-20260904.manifest.json \
  --limit 100
```
