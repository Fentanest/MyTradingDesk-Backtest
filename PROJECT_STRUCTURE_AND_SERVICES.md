# 프로젝트 구조 및 서비스 작동 구조

BT-P4 기준: `bt-int` 5640cd8d에 병합된 C1~C5·P1~P3·P2-F1~F6·AU-B의 캔들 저장소 구조다. 과거 WTS 전체 스택과 분리한다. 모델·승인·제품 계약은 PROJECT_RULES.md와 docs/project-contracts.md를 따른다.

## 1. 디렉터리와 서비스

| 경로 | 책임 |
| --- | --- |
| `apps/open-trading-api/api-gateway-go/` | 공개 HTTP 중계·운영자 인증, 한투 조회, 달력 공급자 증거 |
| `apps/open-trading-api/core-engine-rust/` | 캔들 writer·수집 대상·휴지통·원장·달력 resolver·Rust 재생 엔진 |
| `apps/open-trading-api/backtester/` | LEAN backend·Next.js backtester frontend·전략 schema/변환/비용표·템플릿 |
| `apps/open-trading-api/frontend-shared/` | 남은 백테스터 소비자용 공용 타입·스타일·API |
| `apps/open-trading-api/ls-coordinator/` | LS REST 허용 TR·자격증명·rate lane·전송 원장 |
| `apps/open-trading-api/contracts/` | 봉 슬롯·달력·원천 fixture 계약 |
| `apps/web-gateway/` | nginx 단일 브라우저 진입점 |
| `scripts/`, `tests/architecture/`, `tests/e2e/` | 빌드·검증·NXT 공개 아카이브·오프라인 UI 검증 |

`strategy_builder/`, KIS 공개 예제·legacy·MCP·stocks_info 원본 사본은 삭제됐다. WTS 주문·계좌·실시간 feed·Redis 및 관련 product_market_* 실행 표면과 ls-market-event 계약·n13-stage3 Go 시험은 제거됐다. 남은 내부 전략/지표 모듈을 주문 서비스 배선으로 해석하지 않는다. `check-n18-order-boundaries.py`는 주문 신호 0을 지키는 부정 관문이다.

| Compose 서비스 | 내부 포트 | host 기본값 | 책임 |
| --- | --- | --- | --- |
| `backtester-ui` | 3000 | 직접 publish 없음 | `/backtest` UI·수집 대상·적재 관측 |
| `lean-backtester` | 8002 | 없음 | 국장 YAML→LEAN Python/CSV·job 관리 |
| `ls-coordinator` | 2996 | 127.0.0.1:3096 | LS 직렬 조회 |
| `api-gateway` | 2997 | 127.0.0.1:3097 | 브라우저 API·한투 조회·코어/LEAN 중계 |
| `core-engine` | 2998 | 127.0.0.1:3098 | 수집·저장·Rust 백테스트 |
| `nxt-archiver` | 없음 | 없음 | NXT 원본·로스터·달력 증거 |
| `web-gateway` | 8080 | 8081 | 브라우저 단일 진입점 |

7서비스/7소스 이미지이며 `scripts/source-build-images.tsv`와 Compose의 image mapping이 정본이다. 브라우저는 `/backtest`, `/backtest/collection-targets`, `/backtest/markets/candle-store`과 허용된 same-origin `/api/*`를 쓴다. 삭제된 `/trading`·`/agents`·`/watch-live` 경로를 사용하지 않는다.

## 2. 읽기·쓰기와 상태

```text
브라우저 → web-gateway → api-gateway → core-engine → candle-store
                                 └→ lean-backtester → quantconnect/lean
core-engine → api-gateway → KIS 조회 (국장)
core-engine / api-gateway → ls-coordinator → LS 조회 (미장)
nxt-archiver → NXT 공개 자료 → archive / roster / 달력 증거
```

과거 봉의 정본은 candle-store다. 국장 원천은 한투, 미장 원천은 LS이며 결손을 KIS 시세로 자동 보충하지 않으며 데이터 부족·거부 사유를 반환한다. 요청 중 브로커 동기 조회로 채우지 않는다. 수집 대상·휴지통은 자동 수집 선택에 사용하며, 명시 등록·단건 재조회·재확인·기간 초기화는 대상 밖 종목에도 실행한다. 지수·채권·파생·투자자 수급은 수집 대상 메뉴 범위 밖이다.

`api-gateway /health/ready`와 `/api/health`의 하드 의존은 core-engine·lean-backtester·ls-coordinator 3개다. `/api/system/status`는 같은 3서비스와 수집 inventory/summary·자격증명 상태를 읽는 5초 캐시 운영 read model이다. 이 경로는 `apps/web-gateway/nginx.conf` 브라우저 API 허용목록에 없어 브라우저(`:8081`)로는 접근할 수 없고, 호스트 loopback `api-gateway`(`127.0.0.1:3097`) 전용이다. Docker socket이나 삭제된 WTS 서비스로 상태를 판정하지 않는다. NXT archiver freshness는 기대 최신 거래일과 실제 archive 거래일로 판정한다.

## 3. 수집 대상·휴지통

코어가 `data/shared/collection-targets/{kr,us}.json`의 유일 writer다. 첫 이행은 두 시장 전체이며 미장은 D/W/M/Y·1m 전부다. 전체=마스터/미장 매니페스트, 목록=목록∩마스터/매니페스트, NXT=실효 국장 대상∩로스터다. WTS 관심종목·env·active·코호트 단계·종목 상한으로 수집 대상을 정하지 않는다.

추가는 새 적재 요청을 만들고 빼기는 요청을 `target_removed`로 은퇴시키며 저장 데이터는 유지한다. 목록→전체는 새로 포함된 종목의 백필 완료 키만 해제하고 기존 캠페인을 시작한다. 진행 중 계획은 동결하며 레그 직전 비대상/휴지통 여부를 재판정해 분모·해시를 보존한다. 미장 전체는 코어가 스스로 시작·재개하고 정기 갱신에 백필이 레그 경계 양보한다. KST 고정 수집 창·keepalive는 폐기됐다.

사용자의 명시 삭제는 수집 대상 여부·국장 전체 모드 때문에 거부하지 않는다. 기존 휴지통 이력은 보존하되 새 7일 가림·강제 휴지통 대기를 만들지 않는다. 삭제·복원 API와 원장 정산은 [운영자 런북](docs/open-trading-api/system-status-operator-runbook.md), [저장 계약](docs/open-trading-api/runtime-architecture-and-storage.md)을 따른다.

## 4. 백테스트와 비용

달력 원장·proof 준비는 정상 CSV 사용의 전제가 아니다. Rust의 C1 계산 시각·C2 하위 행 forming·값 없음 안내는 [제품 계약](docs/project-contracts.md#bt-degate-백테스트-계산-시각forming-rust-검수-완료)을 따른다. LEAN C2는 구현 후 검수 대기이며, 무거래 표시·N분 V>0 산식의 전체 소비자 연결은 후속이며, 이 문서만으로 완료를 선언하지 않는다.

국장 KRX/J 단순 단일 시계열은 공식 LEAN, NXT/NX·통합/UN·미장·다단계/그래프는 Rust 재생 엔진을 사용한다. Go gateway가 `/api/backtest/*`를 분기하며, NXT·통합·미장을 명시 `engine=lean` 또는 LEAN 서비스에 직접 요청하면 `LEAN_MARKET_CONTEXT_UNSUPPORTED`로 거부한다. LEAN은 공유 캔들·달력의 KRX/J 입력을 RO로 읽고 job별 CSV·생성 코드·결과는 `data/backtester`에 쓴다. Docker socket은 LEAN 자식 컨테이너 실행에만 사용한다.

비용 정본은 `backtester/lean_backend/backtest_cost_defaults.json`이다. 화면에서 증권사를 필수 선택해 공식 기본 수수료를 쓰며 우대는 입력한다. 슬리피지 기본 0, 과거 매도세는 체결 날짜별 법정 표를 적용한다. API의 broker 생략은 기존 공통 기본값 계약을 유지하며 증권사마다 다른 비용은 명시값 없으면 거부한다. 자세한 엔진·비용·사이징은 [백테스터 구조](docs/open-trading-api/lean-backtester-architecture.md)를 본다.

## 5. 저장 경로와 소유권

| host 경로 | 책임 |
| --- | --- |
| `data/api-gateway/` | gateway 감사·조회 상태·KIS runtime token |
| `data/core-engine/` | 수집 요청·시리즈/날짜 원장·WAL·catalog·복구 상태 |
| `data/backtester/` | 템플릿 overlay·LEAN workspace·캐시·결과 |
| `data/candle-store/equity/{krx,nxt,us}/{period}/` | Core 단일 writer의 정상 공급자 캔들 CSV |
| `data/candle-store/index/`, `derivatives/`, `bonds/` | 해당 자산 좌표 정본 |
| `data/candle-store/investor-flow/` | 한투 국장 투자자 수급, 수집 대상·휴지통 제외 |
| `data/shared/catalog/{kr,us}/` | 한투 공개 국내 마스터·미장 매니페스트 |
| `data/shared/collection-targets/`, `candle-trash/` | 대상 설정·재적재 대기·휴지통 기록 |
| `data/shared/market-calendar/` | 공급자 raw/cache/status·코어 최종 달력 원장 |
| `data/shared/data-integrity/` | 무결성·게시 세대·reconcile 증거 |
| `data/operations/repair-ledger/` | LS 전송 원장·발신 준비 상태 |
| `data/nxt-archiver/`, `data/diagnostics/` | 공개 NXT 원본·달력 증거, 제한된 진단 |
| `data/kis-reimport/` | 정본 밖 정비 staging·백업 |
| `data/secrets/` | 서비스 소유 비밀 파일, 값 출력·커밋 금지 |

Compose가 exact mount와 RW/RO를 선언한다. `data/strategy-builder`·TradingAgents/context/Postgres·Redis mount는 없다. 상세 파일과 영구 삭제 예외는 저장 계약을 본다. `.env.example`과 `verify-env-contracts.py --check`가 설정 키 정본이며 과거 키 개수를 문서 고정값으로 사용하지 않는다.

## 6. 유지보수와 검증

제품 코드는 바꾸는 작업에서만 관련 시험·설정·생성기를 함께 검토한다. 공용 프런트 사본은 `sync-frontend-shared.mjs`, 생성물은 `check-generated-drift.py` 계약을 따른다. 문서 검증은 저장소 계약의 아키텍처/백테스터 검사와 환경 예시 계약으로 수행한다. 운영 데이터·자격증명·실주문을 시험 입력으로 쓰지 않는다.

현재 운영 문서 진입점은 [문서 인덱스](docs/open-trading-api/README.md)다. 과거 WTS 문서와 검수 이력은 당시 근거로 보존하며 현재 명령으로 실행하지 않는다. 완료 변경·판정·살아 있는 후속은 내부 기록(공개 패키지 미포함)에 남기고 원시 로그는 작업 산출물에 둔다.

— Codx (2026-10-25)

### CALIMP P3 calendar producer (2026-10-19)

`core-engine-rust/src/official_calendar/import/producer.rs` owns external calendar
GET, immutable bundle validation, scheduled publication and the frozen/import
ledger. `api-gateway-go/handlers/market_calendar_import.go` independently replays
those proofs for retained ledger recovery/test seams. Public calendar queries proxy
the Rust canonical reader; removed WTS order/freshness projections are not restored.
The gateway readiness metadata remains C1-specific and is a P3 deployment carryover. Core startup/periodic legacy reconcile,
Go calendar `Start` and Python C1 refresh/rebind no longer run automatically.
NXT price archive keeps its independent price-list walk until P4 input separation.
No new service, writable mount or broker permission is introduced. — Codx
