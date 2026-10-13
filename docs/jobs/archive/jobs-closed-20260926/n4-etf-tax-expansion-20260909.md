> **2026-09-20 검수:** 원 발행 E0/E1/E1′/E2/E5의 역사상 종결과 E3/E4 별도 후속은 유지한다. 다만 새 미커밋 후보에서 공식 LS 원본 hash 검사가 실패해 현재 문서는 todo에 유지한다. [검수 R01-4](three-week-review-20260920.md)를 참조한다. 계산 활성화의 새 승인이 아니다.

# N4-ETF 작업계획서 — ETF 과세 차단 게이트와 과표 원문 보존 — **정본** (2026-09-09 발행)

> # **문서 상태: 정본 (2026-09-09 발행)**
>
> **반박 5 라운드로 이견 0 도달** — r5 판정 「이견 0 — v5 는 정본화 가능하다. D8 은 닫혔고 D1~D7 의 닫힘을 유지한다」(`docs/jobs/archive/n4etf-rebuttal-20260909/r5.md`).
> 경과: r1 **8** → r2 **3 닫힘/5 부분** → r3 **D1·D3·D4·D6 닫힘 / D8** → r4 **D8 부분** → v5(실측값 채움) → **r5 이견 0.**
> **닫힘은 상위 계획의 이견 해소이지 구현 완료·배포 승인이 아니다.**
>
> ⚠️ **이 문서와 `docs/jobs/archive/n4etf-rebuttal-20260909/` 의 `r2.md` §2~§5 · `r3.md` §2~§3 · `r4.md` §2 는 함께 정본이다 — 구현 시 함께 읽는다.**
>
> ## 착수 전 확인
>
> - **이 발행의 본질은 「확대」가 아니라 「차단」이다.** 국장 ETF 의 component 기반 세후 계산을 **전부 막는다**(§2). **E4 계산 활성화는 이번 발행에서 보류**한다.
> - **E5(4 사 수수료율) 조사는 병행 가능하나 요율 적용·발행은 E0 검증 뒤**다. **E5 가 완료돼도 E0 를 우회하지 않는다.**
> - **§5-4 의 실측 기준값(승인 watermark `20260905` 등)은 발주 직전 4 단계로 재확인**한다.
> - **`-run '^TestN4ETF'` 와 `n4etf-projection.test.ts` 는 현재 0 건·부재가 정상**이다 — SOL 이 먼저 만든다.
> **상세 원문은 `docs/jobs/archive/n4etf-rebuttal-20260909/r2.md` §2~§5 와 `r3.md` §2~§3 이다 — 구현 시 함께 읽는다.**
> **상세 원문은 `docs/jobs/archive/n4etf-rebuttal-20260909/r2.md` §2~§5 다 — 구현 시 함께 읽는다.**
> **기준 HEAD**: `cb315fe27c05b725ef97770ca4826fc947a09343`.
> **발동**: 사용자 2026-09-09 「정본화 덜 된 작업 및 계획서에 대해 정본화작업을 끝내」 + 범위 선택 「ETF 과세」.
> **소유 승계**: N4 정본 §12-4 와 미검증 요율. N4 원 범위는 `c9768635` 로 구현 완료이며 재실행 대상이 아니다.
> 모델 역할: 반박 = 아스트라 · 코딩 = SOL · 검수 = 아스트라 · 배포 = Claude.
> **Codex 는 착수 전 `PROJECT_RULES.md` 전문을 읽는다.** 특히 「브로커 API 원본」 — **코드 추측 금지 · 키움은 실계좌.**
> 약칭: `G=apps/open-trading-api/api-gateway-go` · `C=apps/open-trading-api/contracts`.

## 0. v1 에서 무엇이 바뀌었나 — 전제 하나가 반례로 깨졌다

**v1 은 「지금 ETF 세후가 비어 있는 것은 계약상 의도된 값」이라고 썼다. 틀렸다.**

r1 이 현행 `Contract.Resolve` 를 수정 없이 호출해 반례를 만들었다. 과세 정보가 **전혀 없는** ETF 에 **관측 수수료**를 주자 결과가 `unavailable` 에서 열렸다.

```text
ETF/no-tax-metadata/default:
  status=unavailable, reason=component_unavailable
  broker_commission=null, kr_securities_transaction_tax=0
ETF/no-tax-metadata/observed-commission:
  status=available, total_cost=33, projected_after_cost_return_pct=9.967000
```

즉 지금의 `unavailable` 은 **과세 정보가 없어서가 아니라 수수료가 미검증이라 우연히** 나오는 값이다. 그리고 이 경로는 실험실 전용이 아니다 — `G/handlers/portfolio_source.go:338` 이 실제 수수료 조회를 배선하고 `G/handlers/pricing.go:394` 가 그 값을 resolver 로 넘긴다. **수수료가 확정되는 순간(E5) 또는 N13-U3 가 수수료 fallback 을 여는 순간, 세금을 0 으로 친 세후 수익률이 화면에 나온다.**

**따라서 이 계획의 첫 단계는 「확대」가 아니라 「차단」이다.**

또 하나: v1 표는 KODEX 200 을 「국내 주식형이라 비과세」로 분류했으나, 우리 fixture `tests/fixtures/product-market-data/kiwoom/ka40002.json` 의 KODEX 200 은 `etftxon_type=보유기간과세` 다. **세법상 분류를 우리가 추측하면 안 된다**는 근거가 하나 더 생겼다.

## 1. 왜 계산이 어려운가 (승계 — 변경 없음)

과세표준이 `min(실제 매매차익, 과표기준가 증가분) × 15.4%` 인데, **가정 매도 계산에는 「현재」 과표기준가가 필요**하다. 거래내역 필드(`kt00015.txon_base_pric`·`CDPCQ04700.TaxchrBasePrc`)는 **과거 체결 시점 값**이라 이것만으로 완결되지 않는다.

> **실제 차익 × 15.4% 로 근사하지 않는다.** 과대 계상되며 **조용히 틀린다.**

r1 이 추가로 밝힌 것: 현재 과표를 얻어도 **취득 과표·수량·계좌 귀속·조정 내역**이 있어야 증가분을 낼 수 있다. 순수 Decimal 실험으로 같은 현재 과표·수량에서도 취득 과표만 다르면 차액이 달라짐을 보였다. 현행 `G/portfolio/model.go:95` Holding 과 `G/pricing/resolver.go:16` ResolveInput 에는 취득 과표·lot 가 없고, 거래내역 기본 조회기간은 **35 일**(`G/handlers/portfolio_source.go:76`)이다.

## 2. E0 — 최소안 확정 (r2 §2 채택)

> **현행 입력으로는 「검증된 비과세 ETF」를 식별할 수 없다. 따라서 이번 발행은 국장 ETF 의 component 기반 세후 계산을 전부 차단하는 것이 최소안이다.**

**이것은 비과세 ETF 의 영구 금지가 아니다.** E3 가 검증된 분류와 전달 계약을 확보하면 **E4 의 과세 계산과 독립적으로 비과세 분기를 별도 정본화해 연다.** **현재 네 필드 원문만 받아서 `verified_non_taxable=true` 를 만들어서는 안 된다.**

> v2 §6.2 의 「검증된 비과세까지 막으면 안 된다」와 E1 의 「계산은 그대로 차단」의 모순은 이렇게 사라진다 — **이번 코드에 「검증된 비과세 허용 집합」은 없다. E3 근거 확보 전에는 예외 없이 차단하고, E3 후에는 검증된 비과세에 과표 입력을 요구하지 않는다.** 국내 상장 **해외자산 ETF 도 `Market=KR` 대상**이다. **`Market=US` ETF 로 확장하거나 ETN 정책을 임의 변경하지 않는다.**

### 2-1. 최소 코드 위치 — `G/pricing/resolver.go`

1. 기존 숫자·시각 검증과 `:95` 의 **ETF/ETN + NXT 구조적 오류를 보존**한다.
2. `:100~116` 의 **현행 적격 `opaque_total` 분기를 보존**한다(§2-2).
3. 그 뒤 **`covered := …` 보다 앞에서** `input.Market == "KR" && input.InstrumentType == "ETF"` 를 차단한다 → `Status="unavailable"` · 전용 `Reason="etf_tax_evidence_unavailable"` · `TotalCost=nil` · `ProjectedAfterCostReturnPct=nil` · **`Components=[]`**(부분 수수료 금액을 총비용으로 오인하지 않도록).
4. handler 는 현행 row 복사 경로(`pricing.go:402~411`)로 **사유와 null 을 전달**한다. `price_missing` · `quote_stale` · 대분류 실패 · 구조적 422 의 **기존 선행 순서를 뒤집지 않는다.** 이는 「세무 사유가 항상 최우선」이 아니라 **「세무 불충분 행이 available 로 완성되지 않는다」**는 계약이다.

> **handler 의 대분류 분기만 고치는 안은 기각한다** — 순수 `Contract.Resolve` 가 그대로 열리고 **N14 estimate 의 별도 진입점이 우회**할 수 있다.
> **`covered_components["broker_commission"]` 도 차단 앞에 오면 안 된다** — r2 가 그것만 제공한 입력이 `available` 을 만드는 **추가 반례**를 실행했다. **정적·관측 수수료를 바꿔도 이 게이트에 영향이 없어야 한다.**
> **현행 HEAD 에는 estimate 입력 자체가 없으므로 「estimate 테스트 PASS」라고 쓰지 않는다.** strict/estimate 는 N14 와 함께 최종 resolver 에 도달하도록 **통합 반례로 등록**한다.
> **이번 발행에 새 과세 적격성 입력 bool 은 필요 없다.** E3 가 열 때 **서버가 검증·계좌/상품/시점 결합을 끝낸 내부 증거**를 입력하도록 확장한다. **프론트의 분류 자기신고를 신뢰하지 않는다.**

### 2-2. `opaque_total` 은 보존한다

**전부 차단하는 대상은 「우리가 component 로 합산하는 경로」**다. r1 에서 수용한 `opaque_total` 까지 일반 대분류 게이트로 자르지 않는다. `applicableObserved`(`resolver.go:307~`)는 통화·가격/수량 일치·관측시각·TTL 을 검사하고, 현재 producer 는 LS gross/net 매칭(`portfolio_source.go:415~442`)과 토스 amount/amountAfterCost 차이(`:621~644`)다.

> **다만 「그 총액이 ETF 세금을 포함한다」를 새로 입증한 것은 아니다.** 제외 표는 **「현행 producer 와 `applicableObserved` 계약만 유지, 신규 producer·입력 허용 확대 없음」**으로 고정하고 해당 기존 테스트를 남긴다. **과세 총액을 다시 더하지 않는다.**

### 2-3. E0 완료 조건

새 회귀: **KR ETF × KRX/UN × (정적 적격 / 관측 요율 / covered 수수료) × (분류 누락 / 기초 누락)** 의 **null 확인.** 보존 표본: NXT 오류 · KR 주식 · US 기존 계산 · 현행 적격 `opaque_total`. **「검증된 비과세 계산 성공」은 이번 발행 완료 주장에 넣지 않고 E3 활성화 단위로 옮긴다.** **E5 조사는 병행 가능하나 요율 적용·발행은 E0 검증 뒤다.**

## 2-B. 단계

| 단계 | 내용 | 끝났을 때 |
|---|---|---|
| **E0 차단 게이트** | §2 | 화면은 지금과 같아 보이지만 **이유가 우연이 아니라 계약이 된다** |
| **E1 원문 보존** | §2-C. **이미 배선된 세 경로만** — `ka40002.etftxon_type` · `t1901.taxgubun` · `kt00015.txon_base_pric` | 계산은 차단 유지. 값이 쌓이기 시작 |
| **E1' 오프라인 조사** | 미배선 `ka40004.txbs` · `CDPCQ04700.*` 의 schema·fixture 를 **오프라인으로만**. **adapter/capability/실행 등록 변경 없음** | 배선 판단 재료 |
| **E2 가용성 판정** | **입증 / 제한 범위 미지원 확인 / 미입증** 셋 중 하나. **2026-09-09 현재 「미입증」** | — |
| **E3 분류 근거** | 세법상 분류. **현행 네 필드로 불충분**(r1 판정) | 판별 실패는 계속 세전만 |
| **E4 계산 활성화** | **이번 발행 보류.** E2 입증 + 취득 과표 계보 + 계좌 지위 + 단위·절사가 **모두** 갖춰진 행만 별도 정본화 | — |
| **E5 4 사 수수료율** | **E2 와 독립.** 조사=제미나이 · 취합=Claude · 입력=SOL. §5 표 | 미확인 행이 남는 것은 **허용되는 종료 상태** |

## 2-C. E1 — fixture 계약과 보존 위치 (r2 §3 채택)

### fixture 세 종류를 섞지 않는다

| 종류 | 규칙 |
|---|---|
| **원본 예제** | 체크인 workbook·LS JSON 에서 **오프라인 추출.** 경로·파일 해시·TR·시트/행 또는 JSON 경로·추출 필드를 기록. **빈값과 종목/유형 모순을 고쳐서 「실제 응답」이라 부르지 않는다** |
| **합성 보존 fixture** | 누락 · JSON null · 빈 문자열 · 공백 문자열 · 문자열 `0` · 부호/소수 정밀도 · 미상 코드 · 상충 원문 · 잘못된 JSON 타입. **`synthetic` 과 목적을 명시.** **보존·실패 분기만 증명하며 특정 ETF 의 세법상 정답이 아니다** |
| **의미 입증 자료** | 제미나이가 공식 분류·단위·시점 근거를 조사하고 Claude 가 비식별 자료의 적용 범위를 취합. **없음은 E2 미입증 / E3 미확정이라는 정상 종료.** **SOL 이 라이브 키움 호출로 fixture 를 채우거나 기존 합성을 실측으로 승격하지 않는다** |

> **현재 replay 는 과세 필드를 버려도 통과한다.** 따라서 **기존 replay 재실행만 E1 완료 명령으로 적는 안은 기각**한다. **새 필드의 exact value·presence 와 source 보존을 실제로 assert** 해야 한다.

### 보존 위치

| 입력 | 보존 위치 | 배선 경계 |
|---|---|---|
| `ka40002.etftxon_type` | `kiwoom\|etf\|instrument_detail` 의 `payload.fund` | **기존 호출 응답만.** snapshot/nav 위해 ka40002 를 추가 조회하지 않음 |
| `t1901.taxgubun` | `ls\|etf\|snapshot` · `instrument_detail` · `nav` **세 operation** 의 `payload.fund` | `lsFundMetrics` 에 필드 보존 + **LS `instrument_detail` 반환에도 `Fund` 를 추가**해야 한다. **다른 상품·selector 의 공통 helper 호출에 과세 의미를 전파하지 않음** |
| `kt00015.txon_base_pric` | `portfolio.Transaction` 의 optional 원문 증거 | 이미 수행하는 **daily_full** transaction 정규화 → Overview → **daily_full `OverviewStore` JSON** 에 보존. AccountRef·종목·거래 ID/시각 결합 유지 |
| `ka40004` · `CDPCQ04700` | **오프라인 조사 산출만** | adapter·capability·실행 등록 **변경 없음** |

**공통 원문 증거의 최소 계약**: `provider` · `selector` · `field` · `presence` · `raw_value` · `observed_at` · `basis_at` · `unit_status`(실제 필드명은 정본에서 하나로 고정).

- **`presence` 는 누락 / null / 문자열 값 / 잘못된 타입을 구별**하고, 문자열 값 안에서 `""` · `" "` · `"0"` 과 **원문 부호·소수 자릿수를 그대로 유지**한다.
- **`raw_value` 는 optional string 이며 `float64` 나 절댓값 helper 를 경유하지 않는다.**
- **`mapString` 은 TrimSpace, `marketDecimal` 은 TrimSpace + 쉼표 제거를 한다 — 과세 원형 보존에 이 helper 를 무심코 재사용하면 계약 위반이다.** 별도 정규 decimal 이 필요하면 **원문과 구분**한다.
- **관측시각은 주입 가능한 서버 수신시각(명시 UTC)이며 과표 가격의 기준시각으로 쓰지 않는다.** 근거가 없으면 **`basis_at=null` · 단위 unknown.** 거래 `OccurredAt` 은 문맥으로 남기되 **그것만으로 과표 유효시점을 입증했다고 쓰지 않는다.** **구 저장본 필드 부재는 missing/unknown 으로 읽는다.**

**이번 저장 범위**: `ProductMarketDataEnvelope` 는 **기존 HTTP 응답에서만** 보존하며 **새 공유 tax cache 나 portfolio 분류 조회를 만들지 않는다.** `kt00015` 원문은 **daily_full 의 기존 디스크 cache** 에 보존된다. **`fast_balance` 로 거래를 합치거나 조회를 추가하지 않는다** — `RefreshCoordinator.Latest()` 가 최신 mode 를 택하므로 **fast_balance 가 최신일 때 그 원문이 없는 것은 이 범위의 정상 상태**다. **durable Snapshot·일별 TWR 원장은 바꾸지 않는다.** **이것을 「모든 보유분의 과표가 누적된다」로 보고하지 않는다.**

**DTO 범위**: product-market payload 와 내부 portfolio `OverviewCache` 의 선택된 원문 필드까지. **공개 portfolio 페이지 DTO 는 거래를 노출하지 않는 헤더/exact-key 계약을 유지하고 raw 과표를 추가하지 않는다.** E0 의 사유·null 은 pricing API 가 운반한다. **이 선택이면 Snapshot·페이지 버전을 함께 올릴 필요가 없다** — schema 버전 유지가 가능한 optional 필드인지 validator·왕복 테스트로 확인한다.

## 2-D. revision 을 어디에 둘 것인가 (r2 §4 채택)

`pricing/store.go:268~282` 는 **정적 계약 JSON 과 계좌 overlay 만** 해싱한다. **이를 raw FundMetrics 가 바뀔 때마다 흔드는 안은 기각한다** — 원문 관측시각 갱신만으로 모든 계좌의 요율 revision 이 바뀌고 **N14 의 입력 불변 시 반복 요청 억제와 충돌**한다.

| 시점 | 계약 |
|---|---|
| **이번 발행** | E0 의 코드 정책 변경을 식별하는 **고정 `tax_gate_policy_revision`** 을 pricing 정책 상수로 두고 **`Store.Revision` 의 해시 입력에 포함**한다. source hash·설정 fingerprint 와 혼동하지 않는다. **기존 overlay 는 그대로 읽고 account HMAC key fingerprint 를 바꾸지 않는다.** 동일 정책·계약·overlay 의 revision 은 안정적이고 **게이트 정책 버전이 바뀌면 달라지는 테스트**를 둔다 |
| **E3/E4 활성화 시** | 별도 **`tax_evidence_revision`** 을 **계좌·상품·보유 세대에 결합된 검증 증거**에서 만든다. **단순 수신시각은 의미 변경과 구별.** N14-I2 의 계산 식별자에 추가하고 유효기간 만료는 `next_revaluation_at` 에도 반영. N13 의 프론트 캐시 키·늦은 응답 세대 거부·decoder 에 함께 전달. **계좌별 증거를 전역 종목 원문 cache 하나로 대체하지 않는다** |

> **이번 E1 의 원문은 계산 입력이 아니므로 raw 변경으로 E0 가 열리지 않으며 결과는 계속 null 이다.** v2 §5 의 ⑩ 「세무 증거 변경 시 cache 무효화」는 **① 현재 정책 revision 교체 검증**과 **② 미래 활성 증거 변경 무효화 검증**으로 **나눈다.** **「구현 때 정한다」는 선택은 없다.**

## 3. 소유 경계 — 제외 표만으로는 부족하다 (r1 D6·D7)

이 계획이 만질 resolver·입력·DTO 는 **열린 N13-U3·U12 와 N14-I 가 직접 소유하는 표면**이다.

| 무엇을 | 누가 소유 |
|---|---|
| 세무 원문 · 검증된 분류 · 과세기초 · **ETF 계산 적격성** | **N4-ETF(여기)** |
| venue 수수료 fallback · 배지 · 사유 표시 | **N13-U3** |
| 표시 분모 · 합산 · 세대 결합 | **N13-U12** |
| 가격 원천 · 신선도 · strict/estimate · 재평가 예약 | **N14-B / N14-I** |
| 계좌 HMAC 계보 | **N14-G** |

- **N4-ETF 는 UN 규칙을 복원하거나 분모를 바꾸지 않는다.**
- 분류·과표 갱신은 **새 재계산 원인**이지만 현행 pricing revision 해시(`G/pricing/store.go:268`)는 계약 JSON 과 계좌 overlay 만 해싱한다. **세무 증거가 바뀌어도 캐시가 안 깨진다** — 이 계획이 **tax evidence revision 과 cache 무효화 계약**을 함께 정해야 한다.
- `G/handlers/pricing.go:365~394` 는 `price_missing` → `quote_stale` → 대분류 → resolver 순이다. **N14 가 앞쪽을 수리하면 §0 의 반례가 더 자주 노출된다** — E0 를 먼저 넣어야 하는 또 다른 이유다.
- 구현 직전 **세 문서와 HEAD 를 재대조**한다. 이견 해소 전에는 같은 파일을 각 실행서에서 독립 수정하도록 지시하지 않는다.

## 4. 명시 제외

| 제외 | 이유 |
|---|---|
| **해외 양도소득세 자동 계산** | **영구 제외.** 원천징수가 없어 표시 대상이 아니다 |
| **`ka40004`·`CDPCQ04700` 의 런타임 배선** | **새 브로커 표면**이다. E1' 오프라인 조사까지만. 배선은 요청/응답·scope·pagination·빈값·실패·호출예산을 확정한 별도 단위 |
| 키움 실주문·주문 경로 접촉 | **영구 금지**(실계좌) |
| ETF·ETN + `venue=NXT` | 구조적 422 거부가 현행 계약 |
| 브로커가 주는 **적격 청산 총액**(`resolver.go:100` `opaque_total`) 경로 | **현행 별도 계약이다.** 무조건 제거하거나 세금을 재가산하지 않는다. 인정 근거·범위는 별도로 명시한다 — **수수료 관측값과 청산 총액을 같은 증거로 취급하지 않는다** |
| snapshot·페이지 버전 동시 상향 | 별도 결정 |

## 5. 완료 기준 — 네 단계 (r3 §2 채택)

### 5-1. 작업 중 — cwd 를 고정한다

> r3 실측: v3 표의 Go 선택식은 **3 패키지에서 0 개**를 골랐고, 표시 의도대로 고쳐도 **portfolio 0 개**, 루트 프론트 명령은 **exit 1** 이었다. **표 안에 명령을 쓰면 cwd 가 사라진다** — code fence 로 분리한다.

```sh
# cwd = apps/open-trading-api/api-gateway-go
go test ./pricing ./portfolio -count=1                                       # 패키지를 통째로
go test ./handlers -run '^TestN4ETF' -count=1                                # 신규 E0/E1 회귀
go test ./handlers -run 'TestProjectionRejectsETFAndETNOnNXWith422' -count=1 # 기존 보존 표본

# cwd = apps/open-trading-api/strategy_builder/frontend
node --import tsx --test src/lib/api/pricing.test.ts src/components/portfolio/n4etf-projection.test.ts
```

**신규 handler 테스트 이름은 `TestN4ETF…` 로 고정**하고 **구현 후 실제 선택 수가 0 이 아님을 완료 보고에 남긴다.** 기존 표본을 **대체하지 않고 확장**한다.

> **프론트 — 두 파일의 역할을 나눈다** (r4 §2.2).
> 현 `src/lib/api/pricing.test.ts` 는 **fetch 를 대체한 API 요청·인증·decimal 전달 1 개**이고 projection fixture 가 `projections: []` 이며 **표시·cache 소비자를 import 하지 않는다.** **따라서 이 runner 의 기존 PASS 를 「새 사유·null 표시·revision 반영 PASS」로 부를 수 없다.**
>
> | 파일 | 역할·기대 |
> |---|---|
> | `src/lib/api/pricing.test.ts` (기존, **확장**) | 신규 **BLOCK 응답의 사유 · 수익률 null · 빈 components 운반** 검증 |
> | `src/components/portfolio/n4etf-projection.test.ts` (**신규 — 현재 없음**) | **실제 UI 표시·revision 소비.** 기대: **새 사유 안내 표시** · **숫자 null 유지** · **정책 revision 교체 뒤 이전 결과 미재사용** |
>
> **구현은 실제 소비 코드를 호출해야 하며 테스트 안에서 별도 모조 계산식을 만들어 같은 결론을 assert 하면 안 된다.** **N13/N14 후속 세대 확장 전체를 이번에 구현하라는 뜻은 아니다.** 기존 소비 테스트 경로를 확장해도 되지만 **정본에 경로·runner·assert 범위를 실제로 적어야 한다.**

### 5-2. 커밋 직전

```sh
scripts/validate-all.sh --full
scripts/tz-matrix-test.sh all --strict
```

### 5-3. 검수 — 반례 기대값 (r3 §3 채택)

**`BLOCK` 의 정의**: resolver 기준 `status="unavailable"` · `reason="etf_tax_evidence_unavailable"` · `total_cost=null` · `projected_after_cost_return_pct=null` · **`components=[]`**. pricing HTTP DTO 는 **기존에 노출하는 사유·수익률 null·빈 components 를 그대로 운반**한다. **`total_cost` 를 공개 DTO 에 새로 추가하라는 지시가 아니다.**

기본 합성 입력: Toss/KR/ETF/KOSPI/any · sell/KRW · 가격 `11000` · 수량 `10` · 매입금액 `100000` · `2026-09-09T01:00:00Z` 신선. **`0.0003` 과 opaque `100` 은 테스트용 숫자이며 실제 요율·세액 근거가 아니다.**

| 반례 | 기대값 | 한계 |
|---|---|---|
| KR ETF, 분류·과표 없음, 기본 미검증 수수료, KRX/UN | **BLOCK** | 우연한 `component_unavailable` 을 **전용 세무 사유**로 바꾼다 |
| KR ETF × KRX/UN × (적격 정적 / 관측 요율 / covered 수수료) | **모든 조합 BLOCK** | 현행 `33 / 9.967000` 반례를 차단 |
| 국내 상장 해외자산 ETF, 비과세처럼 보이는 이름·원문 | **`Market=KR` ETF 이면 BLOCK** | **명칭·지수·원문 문자열로 verified bool 을 만들지 않는다** |
| 현행 적격 `opaque_total=100` | **현행대로 available**, `total_cost=100`, 수익률 `9.900000`, opaque component 1 개 | **현행 producer·적격 조건만 보존.** 총액에 과세 비용을 **재가산하지 않는다** |
| opaque 통화·가격·수량 불일치 또는 TTL 초과 | 적격 opaque 분기 진입 실패 → **KR ETF 는 BLOCK** | **수수료만으로 되살아나지 않음.** TTL 경계는 현행 `age > TTL` 그대로 |
| KR ETF/ETN + NXT | resolver 오류 `ETF/ETN cannot use NXT`; HTTP NX 요청은 **422** | 기존 구조적 거부 유지. **ETN 의 다른 세무 정책을 바꾸지 않음** |
| KR 주식 · US 기존 계산 | **기존 회귀 기대값 유지** | **새 KR ETF 분기를 US ETF 전체로 확대하지 않음** |
| `price_missing` / `quote_stale` / 대분류 실패 | **기존 선행 사유·null 유지** | **세무 사유를 항상 최우선으로 강제하지 않음** |
| E1 원문 누락 / JSON null / 잘못된 타입 | presence **세 상태 구별**, `raw_value` 를 만들어내지 않음, 분류 unknown | 잘못된 타입 객체나 전체 계좌 응답을 DTO 에 붙이지 않음 |
| E1 `""` · `" "` · `"0"` · `"-001.2300"` · 미상·상충 | presence=문자열 값, **`raw_value` 원형 exact 보존**, 분류 unknown, E0 는 **계속 BLOCK** | **TrimSpace·float64·절댓값 helper 금지.** 합성 fixture 표시 |
| E1 출처·시각 | provider/selector/field 보존, **주입된 수신시각 UTC**, 근거 없으면 `basis_at=null` · `unit_status=unknown` | **거래 `OccurredAt` 과 과표 기준시각을 동일시하지 않음** |
| `ka40002` detail / LS `t1901` snapshot·detail·nav | 각 지정 `payload.fund` 에 같은 보존 계약, **추가 broker 호출 0** | **LS detail 에 `Fund` 추가.** 타 상품·selector 에 과세 의미 전파 금지 |
| `kt00015` daily_full 저장 → 재시작 읽기 | AccountRef·종목·거래 ID/시각 문맥과 optional 증거 **exact 보존** | **35 일 거래의 원문 보존이며 보유 lot 전체 재구성이 아님** |
| 구 OverviewStore 증거 없음 / `fast_balance` 가 최신 | missing/unknown / **해당 원문 없는 상태 허용** | **daily_full 거래를 합치거나 추가 조회하지 않음.** 공개 page DTO·Snapshot·TWR 불변 |
| 계좌 A/B 분리 · 조회기간 밖 취득 | A 거래 원문을 B 에 붙이지 않음, **없는 취득 과표를 생성하지 않음**, 계산 **BLOCK** | 취득 계보를 쓴 계산 성공은 **E4 후속** |
| 동일 정책·계약·overlay / **정책 revision 교체** | **동일 revision / 다른 revision** | 기존 overlay 읽기와 **HMAC fingerprint 유지.** N13/N14 pricing revision 소비와 연결 |
| `raw_value` 또는 `observed_at` 만 갱신 | **이번 정책 revision 을 raw 변경으로 흔들지 않음.** E0 유지 | 동적 증거 소비는 없음 |
| strict/estimate 통합 | N14 구현 후 **두 경로 모두 최종 resolver 에서 같은 BLOCK**, 기존 선행 가격 사유 보존 | **현 HEAD 에 estimate 미구현 — 이번 표본 PASS 주장 금지** |
| 검증된 비과세 성공 / 활성 `tax_evidence_revision` 변경·만료 | **E3/E4 후속 정본의 기대값** | **이번 발행 완료 성공 사례로 세지 않음** |

### 5-4. 배포 (Claude) — 실행 절차 (r4 §2.1 채택 · 2026-09-09 실측값)

**현재 compose 정본 namespace·tag 를 그대로 사용**한다. 아래를 **순서대로, 각각** 실행한다.

**1) compose 게이트 — 세 명령을 각각**

```sh
scripts/deploy-compose.sh --check
scripts/deploy-compose.sh            # 인자 없는 deploy
scripts/deploy-compose.sh --verify   # 13 이미지 · 13 컨테이너 동일 revision
```

**2) 두 reader readiness 채집**

```sh
curl -fsS http://127.0.0.1:2998/health/ready -o /tmp/n4etf-rust-ready.json
curl -fsS http://127.0.0.1:2997/api/health   -o /tmp/n4etf-go-ready.json
```

**3) 대조 — 두 파일의 `reader_revision` 이 같고, 각 `nxt_calendar.status` 가 `ready` 여야 한다**

```sh
python3 -c "
import json
r=json.load(open('/tmp/n4etf-rust-ready.json')); g=json.load(open('/tmp/n4etf-go-ready.json'))
rc=r.get('calendar_reader',{}); gc=g.get('calendar_reader',{})
print('rust reader_revision =', rc.get('reader_revision'), 'nxt =', (rc.get('nxt_calendar') or {}).get('status'))
print('go   reader_revision =', gc.get('reader_revision'), 'nxt =', (gc.get('nxt_calendar') or {}).get('status'))
print('go status =', g.get('status'))
assert rc.get('reader_revision') == gc.get('reader_revision'), '두 reader revision 불일치 — cutover 가 거부된다'
assert (rc.get('nxt_calendar') or {}).get('status') == 'ready'
assert (gc.get('nxt_calendar') or {}).get('status') == 'ready'
"
```

**4) 승인 watermark `C` 취득 — 현재 값을 읽는다. 오늘 날짜로 추측하지 않는다**

```sh
docker compose exec -T core-engine cat /app/data/shared/market-calendar/nxt-cutover.json |
  python3 -c "import json,sys; d=json.load(sys.stdin); print(d['watermark'])"
```

**5) NXT 달력 게이트 — verify-only (이번 발행의 기본)**

```sh
python3 scripts/nxt-calendar-cutover.py --data-root data --rust-readiness /tmp/n4etf-rust-ready.json --go-readiness /tmp/n4etf-go-ready.json --watermark <4단계에서 읽은 값> --contract apps/open-trading-api/contracts/candle-slot-contract.json
```

**성공 조건**: `exit 0` · **`written=false`** · **새 artifact 없음.**

**2026-09-09 실측 기준값**(발주 직전 4 단계로 **재확인**한다 — 그 사이 바뀌었으면 새 값을 쓴다):

| 항목 | 실측값 |
|---|---|
| 승인 watermark `C` | **`20260905`** |
| 양 reader `reader_revision` | **`a0ef091c295af145b2d09e04fc0287c40cfb3e6f`(일치)** |
| 양쪽 `nxt_calendar.status` | **`ready`** |
| cutover 파일 | `schema_version=2` · `verified_at=2026-09-09T00:46:29Z` |

> **이번 발행은 `--write` 없는 verify-only 가 기본이다.** **E0/E1 발행만으로 watermark `C` 를 전진시킬 이유가 없다.** `C` 발행이 필요해지면 **그 근거와 검증을 먼저 적고** `--write` 단계와 `written=true` 기대를 명시한다.
>
> **13/13 compose 게이트는 달력 게이트를 호출하지 않는다** — **그 성공만으로 5 단계를 대신할 수 없다.**

**중간 실패·복구**: 실패 시 **후속 교체·발행을 중단**하고 이전 이미지·설정을 **일관되게 복구**한 뒤 **위 2 → 3 → 5 를 같은 명령으로 재검증**한다. **E5 요율 적용을 남겨 둔 채 E0 이전 resolver 만 복구해 §0 반례를 되살리지 않는다.**

**발행 이유**: 두 UI 의 **새 사유·null·revision 호환**. *(「새 서버 + 옛 화면이면 차단이 되살아난다」는 단정은 r2 가 기각했으므로 쓰지 않는다.)*

## 6. E5 조사 입력 표 (r2 §5 채택)

**현행 `broker_pricing` 20 개 row_id 전부**에 대해 아래를 채운다. **행을 발견 glob 으로 자동 승인하거나 `any` 계좌유형을 실제 계좌 확인으로 취급하지 않는다.**

| 열 | 내용 |
|---|---|
| `row_id` / `broker` | 계약의 기존 행 식별자 |
| `predicate` | market · instrument · venue · side · currency · account_type · 채널/상품 적용 범위 |
| `official_status` | 확인 / 미확인 |
| `source` / `evidence_id` | 공식 자료 경로·URL, 문서 버전·페이지, **조사일**, 확인한 요율·최소/최대·절사 조건 |
| `effective_from` / `effective_to` | 시행 범위. **불명은 미확인** |
| `account_application` | 적용 확인 / 미확인 / 비적용 + 허용된 **비식별** 계좌 식별과 적용 근거 |
| `unresolved_reason` | 공식 자료 부재 · 범위/계좌 미확인 · 상충 등 |
| `proposed_action` | 현행 `unverified` 유지 / **검증된 범위만** 입력. **근거보다 넓은 승격 금지** |
| `owner` / `followup` | 조사=제미나이 · 적용 취합=Claude · 입력=SOL |

> **검증된 분류와 수수료는 다른 축이다. E5 가 완료돼도 E0 를 우회하지 않는다.** 미확인 행 유지와 사유 보고는 **수용되는 종료**이며 **「4 사 실제 계좌 요율 검증 완료」로 확대하지 않는다.**

## 7. 발주 순서

**E0(차단) → E1(원문 보존) → E1'(오프라인 조사) → E2(가용성 판정).** **E3·E4 는 E2 가 「입증」으로 바뀐 뒤 별도 정본화**한다. **E5 는 독립 조사 단위**이며 **적용·발행은 E0 검증 뒤**다.

**발행 단위**: 게이트웨이 + 프론트(`strategy_builder/frontend` → `workspace-ui`·`watch-bot-live-ui` **둘 다**).
