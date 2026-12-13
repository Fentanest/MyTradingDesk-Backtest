# Runtime Architecture And Storage

캔들 저장소의 현재 영속 저장 계약이다(BT-P4, 2026-10-25). 현재 실행 구성은 루트 Compose의 7서비스이며 WTS의 분석·실시간·주문 저장 경로는 적용하지 않는다.

## 기준 원칙

- 각 서비스는 자기 host data root를 컨테이너 `/app/data`로 받는다.
- 앱 사이에 공유해야 하는 데이터만 역할별 exact sub-mount로 노출한다.
- 단일 `data/open-trading-api` bind, legacy compatibility bind, 구·신 경로 fallback은 없다.
- 공용 프리셋 YAML의 소스 정본은 `apps/open-trading-api/backtester/templates/`이고,
  런타임 overlay는 `data/backtester/templates/`다.
- 과거 시계열 소비자는 `candle-store`만 읽고, 범위가 부족하면 E1 typed store-miss를
  durable queue에 등록한 뒤 실패한다. 소비 요청 안에서 broker를 동기 호출하지 않는다.
- N1 시장 달력의 단일 정본은 Core가 Gateway의 immutable provider cache와 승인된 LS
  지수 교집합을 투영한 `shared/market-calendar/market-ledger.json`이다. 제품 read가
  provider cache를 독자 재해석하거나 달력 조회를 동기 발신하지 않는다.
- `.env`와 `data/`는 Git에 커밋하지 않는다.

## Host bind와 컨테이너 view

| host 기본값 | 주 writer/consumer | container view | 모드 |
| --- | --- | --- | --- |
| `data/api-gateway` | API Gateway | `/app/data` | rw |
| `data/core-engine` | Core Engine | `/app/data` | rw |
| `data/backtester` | Lean backtester | `/app/data` | rw |
| `data/candle-store/equity` | Core writer, API/Lean/NXT reader | `/app/data/candle-store` | writer rw, reader ro |
| `data/candle-store/index` | Core writer, Lean reader | `/app/data/candle-store/index` | writer rw, reader ro |
| `data/candle-store/derivatives`, `data/candle-store/bonds` | Core writer | `/app/data/candle-store/derivatives`, `/app/data/candle-store/bonds` | rw |
| `data/candle-store/investor-flow` | Core writer, API reader | `/app/data/investor-flow-store` | writer rw, reader ro |
| `data/shared` | API/Core/Lean | `/app/data/shared` | 역할별 rw/ro |
| `data/operations` | LS coordinator | `/app/data` 또는 `/app/data/operations` | coordinator rw, core ro |
| `data/diagnostics` | API/host diagnostics | exact child | 역할별 rw |
| `data/nxt-archiver` | NXT archiver | `/app/data` | rw |
| `data/kis-reimport` | Core Engine | `/app/data-kis-reimport` | rw |
| `data/diagnostics/sec-egress` | Core Engine | `/app/data/sec-egress-diagnostics` | rw |

LEAN의 `/var/run/docker.sock`과 `/run/secrets/*`는 데이터 루트가 아니다. Redis 서비스·클라이언트·데이터 mount는 없다.

루트 `.env`의 host 선택 키는 `*_DATA_DIR` 이름을 쓴다. 대표 기본값은 다음과 같다.

```dotenv
API_GATEWAY_DATA_DIR=./data/api-gateway
CORE_ENGINE_DATA_DIR=./data/core-engine
BACKTESTER_DATA_DIR=./data/backtester
CANDLE_STORE_DATA_DIR=./data/candle-store/equity
CANDLE_INDEX_DATA_DIR=./data/candle-store/index
CANDLE_DERIVATIVES_DATA_DIR=./data/candle-store/derivatives
CANDLE_BONDS_DATA_DIR=./data/candle-store/bonds
INVESTOR_FLOW_DATA_DIR=./data/candle-store/investor-flow
SHARED_DATA_DIR=./data/shared
OPERATIONS_DATA_DIR=./data/operations
DIAGNOSTICS_DATA_DIR=./data/diagnostics
NXT_ARCHIVER_DATA_DIR=./data/nxt-archiver
KIS_REIMPORT_DATA_DIR=./data/kis-reimport
SEC_EGRESS_DIAGNOSTICS_HOST_DIR=./data/diagnostics/sec-egress
```

backtester 자체 MCP의 `KIS_MCP_DATA_DIR`는 단독 실행용 예시 키다. `KIS_TOKEN_DIR`는 독립 kis_auth helper 전용이며 루트 Compose 키 목록에 넣지 않는다. 이 helper를 운영 수집 경계로 쓰지 않는다.

## 역할별 저장 구조

```text
data/
├── api-gateway/                   # Gateway 전용 상태·write audit
├── core-engine/                   # 수집 요청·원장·WAL·catalog
├── backtester/
│   ├── templates/
│   ├── workspace/lean/
│   ├── lean-cache/
│   ├── backtest-cache/
│   ├── kis-tokens/
│   └── mcp/
├── candle-store/
│   ├── equity/{krx,nxt,us}/
│   ├── index/{krx,us}/
│   ├── derivatives/{krx,cme}/
│   ├── bonds/{krx}/
│   └── investor-flow/{krx,nxt,unified}/
├── shared/
│   ├── catalog/{kr,us}/
│   ├── market-calendar/{provider-cache,provider-raw,provider-status,market-ledger.json}
│   ├── collection-targets/{kr,us,reseed-kr,reseed-us}.json
│   ├── candle-trash/{market}-{symbol}.json
│   └── data-integrity/
├── operations/repair-ledger/
├── diagnostics/{api-gateway,nxt-archiver,operations}/
├── kis-reimport/period-reset/
├── nxt-archiver/archive/
├── secrets/
└── archive/
```

주요 파일 계약은 다음과 같다.

| 경로 | 소유자·용도 |
| --- | --- |
| `shared/catalog/kr/symbols.json` | Core가 한투 공개 KOSPI/KOSDAQ ZIP 마스터로 갱신하는 국내 마스터 |
| `shared/catalog/us/symbols.json` | Core의 미장 수집 매니페스트 |
| `core-engine/catalog/nasdaq/` | Nasdaq 공식 후보와 parity 보고서 |
| `candle-store/equity/{venue}/{period}/{code}.csv` | Core의 닫힌 캔들 정본 |
| `candle-store/equity/_us_progress-completions.*` | 미장 백필 snapshot/backup/journal |
| `candle-store/equity/_us_update.json` | 미장 수집 대상 기반 증분 durable cursor |
| `candle-store/index/{krx,us}/{timeframe}/{target}.csv` | Core가 쓰고 Lean이 읽는 benchmark 정본 |
| `shared/market-calendar/provider-cache/` | Gateway가 날짜별 claim으로 남기는 KIS/LS와 Finnhub 명시 휴장 proof cache. Finnhub 실패 snapshot은 공개하지 않음 미장 `<provider>/<date>.json` 은 현재 증거 포인터이고, CAL-0e 재조회는 최근 14개 달력 날짜 중 최초 시도가 있고 원장이 아직 확정되지 않았으며 공급자 기록이 전송·5xx 실패이거나 짝 없는 유효 0행인 날짜만(요일 필터 없음) 두 공급자를 같은 `requery_round` 로 다시 보내며 이력을 `<provider>/attempts/<date>/NN.claim.json`·`NN.json`(01 = 최초 ET 20:10)에 append-only 로 보존한다. 휴장 확정은 같은 회차의 유효 0행 두 건일 때만 |
| `shared/market-calendar/provider-raw/` | content-addressed 달력 원문. Finnhub token은 request identity와 raw에 기록하지 않음 |
| `shared/market-calendar/provider-status/` | 공급자별 최신 refresh 성공/실패 상태. 검증된 last-good과 분리 |
| `shared/market-calendar/market-ledger.json` | Core만 쓰는 `(market,venue,date)` 달력 정본. v2 `holiday_observation`은 writer revision gate 대상 |
| `core-engine/candle-ingestion/series-date-ledger.json` | 최근 31일 `(asset,market,venue,symbol,timeframe,trading_date)` 수집 상태 원장 |
| `shared/data-integrity/reconcile-failures/` | reconcile 상한·schema 실패와 마지막 정상본 보존 여부 |
| `operations/repair-ledger/ls-request-ledger.jsonl` | LS coordinator append-only 전송 원장 |
| `operations/repair-ledger/mtd-backtest-ls-egress-firewall.state.json` | 현 boot·180초 신선도·kernel exact set 검증을 묶는 coordinator fail-closed 상태 |
| `api-gateway/kis-runtime-tokens/api-gateway-<앱키 지문>.json` | Gateway KIS 현행 재기동 cache. 앱키별 지문으로 파일 분리 |
| `api-gateway/kis-runtime-tokens/api-gateway-prod.json` | 구버전 이행용 파일. 현행 파일이 없을 때 호환 읽기하며 새 파일 저장 성공 뒤 삭제 |
| `backtester/workspace/lean/` | Lean job 상태·프로젝트·결과 |

Gateway KIS runtime token은 0700 디렉터리 안의 0600 원자 파일이다. 현행 파일명의 앱키 지문은 SHA-256 앞 16바이트의 32자리 16진수다. 앱 키 지문·만료 여유가 맞는 토큰만 복구하며, 구버전 파일에도 이 검증을 적용한 뒤 현행 파일로 이행한다. 비밀 원문은 기록하지 않는다. core에 주문 키를 주입하지 않는다. backtester의 독립 helper token 경로와도 공유하지 않는다.

## 서비스 책임과 시간 계약

- API Gateway는 브라우저 HTTP 경계·운영자 인증과 한투 조회·달력 공급자 캐시를 담당한다. 공유 전략·파일 API는 백테스트 입력용이다.
- Core는 candle/investor-flow·시장 달력·시리즈 날짜 원장의 단일 writer다. 최근 31일 기동 reconcile의 상한 초과는 마지막 정상 원장을 보존하며 부분본을 게시하지 않는다.
- 국장 equity는 한투 원천이며 KRX 일봉 가격은 정규장 15:30, 거래량은 시간외·애프터 포함 하루 전체다. 확정·정기 갱신은 20:10 이후, NXT는 20:30 기본값을 따른다. W/M/Y도 받은 정상 공급자 행을 저장하며 달력 마감·finality 증명을 저장 허가로 쓰지 않는다. KRX 지수는 별도 정산 시계다.
- 미장 확정 D/W/M/Y는 정규 기준 공급자 봉, 분봉은 저장된 실제 관측 범위를 따른다. 미장 정기 갱신은 기본 ET 16:00(KST 05:00 EDT / 06:00 EST)에 시작한다. KST 04:00~09:00 제한은 없다. 백필·딥닝은 정기 갱신이 시작되면 레그 경계에서 양보하고 그 뒤 재개한다.
- 대화형 차트·미장 지수, 정기 갱신, 시드·딥닝 순으로 LS 직렬 게이트를 나눈다. 국장 캔들은 한투이므로 LS 예산을 쓰지 않는다. 코어가 미장 전체 캠페인을 자가 시작·재개하며 호스트 keepalive/status 스크립트는 폐기됐다.
- LEAN은 공유 캔들·catalog·index·휴지통을 RO로 읽고 생성물은 backtester root에 쓴다. Rust 백테스터도 같은 정본을 읽으며, 새 정상 저장 행은 과거 삭제 이력 때문에 숨기지 않는다(삭제는 즉시 영구 삭제 정산). 실행 중 브로커 동기 조회로 결손을 보충하지 않는다.
- LS coordinator는 operations/repair-ledger의 live writer이며 조회 허용 TR만 실행한다. 주문 dedupe 원장·Redis bus·LS 실시간 feed는 현행 경로가 아니다.
- LS egress refresh는 현 boot·exact policy와 180초 신선도를 검증한다. 실패 원 상태의 타임스탬프를 갱신해 정상으로 위장하지 않는다. 현재 상태 파일명은 Compose와 위 표를 따른다.
- NXT archiver는 공개 원본·달력 증거와 로스터만 쓴다. equity 전체 RO 위의 nxt 루트 RW overlay는 `_roster.json` 교체용이며 1m/D/W/M/Y CSV 버킷은 RO다.

## 수집 대상·재적재

`shared/collection-targets/{kr,us}.json`은 코어 단일 기록자·원자 교체 계약이다. version·mode(all/list)·symbols·updated_at·이행 사유를 보존한다. 첫 이행은 두 시장 전체이고 미장은 D/W/M/Y·1m을 모두 포함한다. 수집 대상은 자동 수집 구성원의 선택 입력이다. 전체는 현재 마스터/매니페스트, 목록은 그 교집합이며 NXT는 로스터와 추가 교집합을 취한다. 자동 수집은 제외 종목을 선택하지 않는다. WTS 파일·환경 종목·manifest active·종목 상한·분봉 코호트는 대상 결정에 쓰지 않는다.

추가는 `register_added`의 새 요청, 빼기는 `target_removed` 은퇴다. 빼도 정본 데이터는 유지한다. 재추가는 새 요청으로 재개한다. 목록→전체 전환은 새로 포함된 종목을 `reseed-{kr,us}.json`에 기록하고 해당 백필 완료 키만 해제한 뒤 캠페인을 시작한다. 기존에도 대상이던 종목은 이 전환 때문에 초기화하지 않는다. 국장 부분 범위 백필은 그 런 범위의 키만 소비하고 나머지는 대기한다.

자동 정기·백필·딥닝·기간 완성·분봉은 이 대상 판정을 공유한다. 진행 중 자동 캠페인 계획과 proof/분모는 동결하고 레그 직전 제외는 `target_removed`로 정산한다. 명시 등록·단건 재조회·재확인·기간 초기화는 대상 밖 종목도 요청할 수 있으며 `collectors-paused`와 무관하게 실행한다. 사용자 정지는 자동 수집만 막고 실제 호출 한도·저널·writer 정비 잠금은 유지한다. 국장 투자자 수급은 전 종목 별도 수집이다.

## 휴지통·영구 삭제와 원장 예외

`shared/candle-trash/{market}-{symbol}.json`은 시장·종목·대상 좌표·삭제/만료 시각·상태를 보존하는 삭제 이력이다. 명시 삭제는 수집 대상 여부나 전체/목록 모드와 무관하게 기존 retirement 경로로 바로 정산한다. 새 요청의 삭제·만료 시각은 같고, 완료 뒤 `deleted`를 반환한다. 새 정상 저장 행은 과거 삭제 이력 때문에 숨기지 않는다. 자동 선택은 기존 삭제 이력을 계속 참조한다.

이전 `trashed` 기록은 기존 만료·복원 이력을 보존한다. 이미 시작된 `deleting`은 재시작 때 이어서 정산한다. 자동 수집 정지는 명시 삭제와 그 복구를 막지 않는다. 정비 잠금·writer/inflight 및 해당 종목을 포함하는 미장 동결 캠페인과의 충돌은 기존대로 기다리며, 정비 불가 상태·실패 원문은 보존한다.

영구 삭제는 U30 period_reset의 retirement 모드를 쓴다. 디스크 정본 경로 ∪ 원장 좌표를 대상으로 **Intent → Copied → Deleted → Settled** 순으로 정산한다. 원본 CSV/WAL·manifest 백업 번들은 정본 밖 `data/kis-reimport/period-reset/`에 보존하며 정본 삭제·publish_commit 뒤 원장 dates·영수증·WAL·완료 키·관련 checkpoint/작업을 정리한다. 재수집은 하지 않는다. **원장 정체성 항목과 불변 증거를 통째로 지우는 기능이 아니다.** append-only 관측 이력을 보존하되 승인된 영구 삭제는 날짜 집합을 비우고 세대를 게시하는 예외다. 백업 번들 자동 폐기는 이 UI의 범위가 아니다.

기동 복구는 **기존 period_reset 영수증 → 휴지통 deleting 정산 → WAL 재생**이다. 자동 수집 정지 중에도 은퇴 정산과 일반 reset 복구를 수행한다. 실패 원문·미정산 영수증을 보존하고 startup write admission 성공을 확인하기 전 정상 수집으로 판정하지 않는다. 구체적인 drain·기동 소요·출고 확인은 [설치·갱신 안내](../public-deploy.md)(운영자는 내부 배포 런북)를 따른다.

```text
대상 설정 → 승인된 수집 → Core writer → candle-store → Rust / LEAN / 조회 API
명시 요청 → 대상/자동 정지와 독립적으로 수집 → 기존 호출 한도·저널
명시 삭제 → retirement 정산 → 삭제 세대 게시(기존 이력 보존)
```

— Codx (BT-P4)
