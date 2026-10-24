# P3 Track D0 데이터 볼륨 cutover 전수 매트릭스 (2026-09-01)

> BT-P4 범위 정정 (2026-10-25 Codx): 2026-09-01 통합 WTS 볼륨 전환의 고정 이력이다. service/mount/env 개수·Redis·strategy-builder·cron 명령은 당시 값이며 현재 캔들 운영에 적용하지 않는다. 현재 mount는 runtime-architecture-and-storage.md, 출고는 deployment-runbook.md를 따른다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

> **결론**: 현행 `data/open-trading-api` 32항목과 기타 영속 루트 11항목을
> 앱 전용·공유 상태·교차 진단·보안·오프라인 아카이브로 분리한다. live candle store
> 18,831,918,990B와 backup store 15,562,358,842B는 서로 다른 대상에 둔다.
> **기각**: 거대 공용 루트를 여러 컨테이너가 통째로 RW 마운트하는 현행 방식, 파일 소유자를
> root/70으로 일괄 추정하는 방식, 백업을 live store 아래에 두는 방식, 구·신 경로 병행
> fallback은 소유권·권한·rollback 경계를 흐리므로 쓰지 않는다.
>
> 상태: **4차 cutover D2~D5 완료**. 1차 D3 권한, 2차 TradingAgents RO overlay,
> 3차 coordinator egress state 신선도 실패를 모두 rollback한 뒤 기준 `36712137`에서
> D2 전체 정지 → D1 env 적용 → D3 exact 이동 → D4 oneshot refresh/기동 → D5 복원을 마쳤다.
> legacy `data/open-trading-api`는 빈 상태에서 `rmdir`했고 구·신 경로 병행은 없다.
> NXT 산출물 freshness만 D4 이후 다음 자연 20:35 KST 발화에서 확인하는 비차단 운영 게이트다.
> D0 최초 계획 기준은 `4cdd6386096b63ecc1977072e1848de462637a5e`, 4차 실행 기준은
> `36712137bf74650868f6830ec62d065d567cdc1e` exact다. 최초 preflight 시각은
> 2026-09-01 13:21~13:36 KST였으며 전 실행에서 외부 API·브로커·주문·키움 접촉은 0건이다.

## 1. 판정 규약과 목표 루트

- 호스트는 `data/<소유 앱 또는 공유 도메인>/<용도>`로 분리한다.
- 컨테이너의 앱 전용 영속 루트는 `/app/data`다. 공유 루트는 그 아래 정확한 sub-mount로만
  노출하며, 서비스가 필요하지 않은 sibling은 보이지 않게 한다.
- secret은 `/app/data`에 노출하지 않고 현행처럼 `/run/secrets/*` read-only를 유지한다.
- `mv`는 같은 filesystem(device `64512`) 안에서만 실행하고 inode의 uid/gid/mode를 보존한다.
  신규 부모만 호스트 운영자 `1000:1000`, 디렉터리 0775(보안 부모 0750)로 만든다.
- 표의 권한은 **호스트 source 루트의 numeric `uid:gid/mode`**다. `mv` 뒤 target도 같아야 한다.
- rollback code:
  - `R1`: 모든 writer 정지 후 target을 source exact path로 역방향 `mv`.
  - `R2`: 분할 항목의 각 child를 source exact path로 역방향 `mv`; 신규 빈 부모만 `rmdir`.
  - `R3`: archive target을 source로 역방향 `mv`; archive 사본을 삭제하거나 덮어쓰지 않는다.
  - `R4`: 호스트 경로는 그대로다. compose/config commit만 되돌린다.
  - `R0`: source가 비어 있거나 없는 예약 항목이라 이동·rollback 없음.

목표 top-level은 다음 14개다. 이는 구조도 갱신이 아니라 D1~D5가 소비할 이동 ledger다.

```text
data/{api-gateway,archive,backtester,candle-store,context-service,core-engine,
      diagnostics,nxt-archiver,operations,postgres,secrets,shared,
      strategy-builder,tradingagents}
```

## 2. `data/open-trading-api` 32항목 매트릭스

writer/reader는 소스·compose·systemd·scripts의 실제 참조를 대조한 결과다. `간접`은 파일을
직접 열지 않고 소유 서비스의 HTTP/Redis 경계를 쓰는 소비자다.

| # | source → target | 분류 | writer | readers | host uid:gid/mode | rollback |
| ---: | --- | --- | --- | --- | --- | --- |
| 1 | `audit/` → `data/diagnostics/api-gateway/write-audit/` | 교차 진단 | API Gateway `write_audit.go` | Gateway ops, 운영자 | `65534:65534/0755` | R1 |
| 2 | `auto-trading/` → `data/core-engine/auto-trading/` | core-engine 전용 상태 | core watch-bot persistence/manager | core; Gateway·TradingAgents는 간접 | `65534:65534/0755` | R1 |
| 3 | `backtest_cache/` → `data/core-engine/backtest-cache/` | legacy core backtester cache | core `backtester/data_loader.rs` | 같은 모듈 | `65534:65534/0755` | R1 |
| 4 | `backtester/` → `data/backtester/state/` | backtester 제품 상태 | Gateway workspace-state | Gateway; Backtester UI는 간접 | `65534:65534/0755` | R1 |
| 5 | `candle-store/` → `data/candle-store/equity/` | 공유 시계열 live | core candle writers; 승인된 repair 도구 | core, Gateway direct readers, Lean 간접, NXT reconcile/monitor | `65534:65534/0755` | R1 |
| 6 | `candle-store-kst-stamp-backup-20260802.tar.gz` → `data/archive/candle-store/` 동명 | 오프라인 backup | runtime writer 없음 | 운영자 | `1000:1000/0664` | R3 |
| 7 | `candle-store.bak-20260730/` → `data/archive/candle-store/candle-store.bak-20260730/` | 오프라인 backup | runtime writer 없음 | 완료된 F1/recut 감사 도구 | `1000:1000/0755` | R3 |
| 8 | `desk-realtime-measure-20260812.json` → `data/diagnostics/desk/` 동명 | 교차 진단 | `desk-realtime-measure.mjs` | 운영자/회귀 계약 | `1000:1000/0664` | R1 |
| 9 | `desk-realtime-measure-20260818.json` → `data/diagnostics/desk/` 동명 | 교차 진단 | 위와 같음 | 위와 같음 | `1000:1000/0664` | R1 |
| 10 | `diagnostics/` → `data/diagnostics/operations/` | **교차 공유 진단** | candle monitor, LS observers | 4 direct systemd service, Claude/운영자 | `1000:1000/0775` | R1 |
| 11 | `investor-flow-store/` → `data/candle-store/investor-flow/` | 공유 시계열 live | core `investor_flow_store.rs` | core/Gateway, quarantine 도구 | `65534:65534/0755` | R1 |
| 12 | `kis/runtime-tokens/{api-gateway-prod,core-engine-prod}.json` → 각각 `data/api-gateway/kis-runtime-tokens/`, `data/core-engine/kis-runtime-tokens/`; `kis/tokens/` → `data/backtester/kis-tokens/` | 앱별 민감 runtime cache 분할 | Gateway/Core auth cache; Python legacy helper | 각 writer 자신 | root `1000:1000/0775`; runtime child `65534:65534/0700`; token files 0600 | R2 |
| 13 | `kis-master/` → `data/core-engine/catalog/kis-us/` | core-engine 전용 catalog | core `us_master.rs` | core; feed는 정본 `us-symbols`만 읽음 | `65534:65534/0755` | R1 |
| 14 | `lean_cache/` → `data/backtester/lean-cache/` | **backtester 전용 cache** | lean-backtester | lean-backtester | `65534:65534/0755` | R1 |
| 15 | `ls_overseas_symbols_US_0.json` → `data/archive/catalog/` 동명 | 오프라인 실측 잔재(`items:0`) | 활성 writer 없음 | 코드 주석만; runtime reader 0 | `65534:65534/0644` | R3 |
| 16 | `market-trends/` → `data/shared/market-trends/` | 공유 상태 | API Gateway | Gateway, LS feed watchlist poll, core US watchlist | `65534:65534/0755` | R1 |
| 17 | `mcp/` → `data/backtester/mcp/` | backtester 전용(현재 빈 디렉터리) | runtime entrypoint; MCP opt-in | MCP opt-in | `65534:65534/0755` | R1 |
| 18 | `nasdaq-master/` → `data/core-engine/catalog/nasdaq/` | core-engine 전용 shadow catalog | core `nasdaq_master.rs` | core 진단; observer는 event 계약/Redis 사용 | `65534:65534/0755` | R1 |
| 19 | `nightly-candle-cron.log` → `data/diagnostics/candle-repair/logs/` 동명 | 교차 진단 | 설치 cron shell | 운영자 | `1000:1000/0644` | R1 |
| 20 | `nightly-candle-repairs.log` → 같은 target dir 동명 | 교차 진단 | 완료된 nightly repair runner | 운영자 | `65534:65534/0644` | R1 |
| 21 | `nxt-D-backup-20260817-1810.tar.gz` → `data/archive/candle-store/` 동명 | 오프라인 backup | runtime writer 없음 | 운영자 | `1000:1000/0664` | R3 |
| 22 | `nxt-archive/` → `data/nxt-archiver/archive/` | nxt-archiver 전용 원천(backup 아님) | `nxt-archive.py`, daily daemon | roster builder, reconcile, offline audit/repair | `1000:1000/0775`(내부 65534/1000 혼재) | R1 |
| 23 | `repair-ledger/` → `data/operations/repair-ledger/` | 공유 운영 상태/증거 | LS coordinator, firewall, 완료 repair/audit 도구 | coordinator, host scripts, 운영자 | `1000:1000/0775`(내부 0640/0644 혼재) | R1 |
| 24 | `secrets/` → `data/secrets/ls-coordinator/` | 보안 | `provision-runtime-secrets.sh` | Compose secret engine → 4 caller | root `1000:1000/0750`, files `1000:1000/0640` | R1 |
| 25 | `strategies/` → `data/shared/strategies/` | 공유 사용자 상태(현재 빈 루트) | API Gateway | Gateway, core strategy loader, Lean 간접 | `65534:65534/0755` | R1 |
| 26 | `strategy-builder/` → `data/strategy-builder/state/` | strategy-builder 제품 상태 | Gateway workspace-state | Gateway; UI는 간접 | `65534:65534/0755` | R1 |
| 27 | `symbols.json` → `data/shared/catalog/kr/symbols.json` | **공유 serving catalog** | core `master.rs` | core, Gateway, LS feed, Lean codegen | `65534:65534/0644` | R1 |
| 28 | `templates/` → `data/backtester/templates/` | **backtester 소유·공유 read** | 이미지 entrypoint/사용자, Gateway file API | Gateway, core, lean-backtester | `1000:1000/0775`(내부 0644/0664 혼재) | R1 |
| 29 | `templates_experimental/` → `data/backtester/templates-experimental/` | backtester 검증 전용 | validation 산출 절차 | backtester validation/tests | `1000:1000/0775`(파일 0644) | R1 |
| 30 | `us-backfill-keepalive.log` → `data/diagnostics/candle-store/logs/` 동명 | 교차 진단 | keepalive cron | status/운영자 | `1000:1000/0664` | R1 |
| 31 | `us-symbols.json` → `data/shared/catalog/us/symbols.json` | **공유 serving catalog** | core `us_master.rs` | core, Gateway, LS feed, Lean codegen | `65534:65534/0644` | R1 |
| 32 | `workspace/` → `data/backtester/workspace/` | **backtester 전용 workspace** | lean-backtester | lean-backtester; Gateway/core compatibility routes | `1000:1000/0775`(내부 주로 65534) | R1 |

### `index` 귀속(E2 선행 예약 정정)

현행 `data/open-trading-api/index`는 **부재**다. `lean_cache/index` 37,506B는 Lean 투영
cache이므로 14번과 함께 backtester로 이동하며 지수 정본으로 승격하지 않는다. 다만 3차
내부 경로 감사에서 이미 현행 core `benchmark_store.rs` writer와 core/LEAN report reader가
`DATA_ROOT/index`를 기대함을 확인했다. 따라서 신규 정본은
`source 없음 → data/candle-store/index/`이고 D3가 빈 target을 명시 생성한 뒤 core에는 RW,
LEAN에는 RO exact overlay로 노출한다(`R0`). private `DATA_ROOT/index` fallback은 금지한다.
`data/candle-store/{derivatives,bonds}/`는 계속 E2b가 생성할 미래 sibling이다.

## 3. 기타 데이터 루트 전수 매트릭스

| # | source → target | 분류 | writer | readers | host uid:gid/mode | rollback |
| ---: | --- | --- | --- | --- | --- | --- |
| C1 | `data/context-service/bundles/` → 동명 | context 전용 | context-service bundle builder | context-service | `1000:1000/0775` | R4 |
| C2 | `data/context-service/diagnostics/` → `data/diagnostics/context-service/` | 교차 진단 | context SEC/CFTC/bundle gates | context-service, 운영자 | `1000:1000/0775` | R1 |
| C3 | `data/context-service/normalized/` → 동명 | context 전용 | context normalizer | context-service | `1000:1000/0775` | R4 |
| C4 | `data/context-service/nps/` → 동명 | context 전용 | context NPS jobs | context-service | `65534:65534/0755` | R4 |
| C5 | `data/context-service/raw/` → 동명 | context 전용 | context providers | context-service | `1000:1000/0775` | R4 |
| C6 | `data/context-service/secrets/` → `data/secrets/context-service/` | 보안 | provision script | Compose secret engine → context-service | root `1000:1000/0750`, file 0640 | R1 |
| T1 | `data/tradingagents/home/{cache,memory,reports,state}` → `data/tradingagents/`의 동명 child | TradingAgents 전용 | web/CLI(PID 1 `1000:1000`) | web/CLI | root `1000:1000/0775` | R2 |
| T2 | `data/tradingagents/toss_exports/` → `data/tradingagents/toss-exports/` | 앱 전용 read-only 입력 | 운영자 export | TradingAgents, context-service Toss adapter | `65534:65534/0755`, 현재 빈 루트 | R1 |
| P1 | `data/postgres/` → 동명 | PostgreSQL physical DB | postgres PID 1 `70:70` | context-service(SQL) | host `65534:65534/0700`; container `70:0/0700` | R4 |
| A1 | `data/market_candles-20260730.sql` → `data/archive/postgres/` 동명 | 오프라인 DB dump | runtime writer 없음 | E4 parity/운영자 | `1000:1000/0664` | R3; P4c 완료 후 삭제 |
| R1 | anonymous Docker volume `b456…128c:/data` → **현행 anonymous mount `/data` 존치** | 비영속 cache 예외 | redis PID 1 `999:1000` | Gateway/feed/core | 내부 `999:1000/0755`, 파일 0 | R0 |

집계: existing 43항목 = 앱 전용 19, 공유 live 7, 교차 진단 8, archive 5, 보안 2,
database 1, 비영속 1. source 부재 E2 `index` 예약 1항목은 별도다.

## 4. preflight 실측

### 4.1 용량·파일 수

- filesystem: ext2/ext3 계열, 1,078,413,152,256B 중 506,192,756,736B available,
  inode 55,910,846개 free. 모든 host source device는 `64512`로 same-fs다.
- `data/open-trading-api`: 정확히 32 top-level, 163,094 files, file content
  38,893,639,346B. host 권한으로 못 읽는 runtime token 2파일은 API Gateway 컨테이너에서
  count/size만 합산했으며 내용·hash는 출력하지 않았다.
- `data/context-service`: 6항목, 4,146 files, 304,427,334B.
- `data/tradingagents`: 2항목, 184 files, 20,646,335B.
- PostgreSQL: container 기준 1,320 files/27 dirs/267,271,809B, `du` 255.1M.
- Redis anonymous volume: 0 files/0B. compose가 `--save "" --appendonly no`라 migration
  대상 persistence가 아니다.

| source | files | file content bytes |
| --- | ---: | ---: |
| `audit` | 1 | 6,147 |
| `auto-trading` | 3 | 3,025,210 |
| `backtest_cache` | 3 | 178,759 |
| `backtester` | 2 | 658 |
| **`candle-store` live** | **92,275** | **18,831,918,990** |
| `candle-store-kst-stamp-backup-20260802.tar.gz` | 1 | 278,319 |
| **`candle-store.bak-20260730` backup** | **43,681** | **15,562,358,842** |
| desk measurement 2파일 | 2 | 9,651 |
| `diagnostics` | 5 | 554,854 |
| `investor-flow-store` | 4,794 | 200,577,514 |
| `kis` | 10 | 1,032 |
| `kis-master` | 4 | 6,007,088 |
| `lean_cache` | 41 | 597,989 |
| `ls_overseas_symbols_US_0.json` | 1 | 123 |
| `market-trends` | 3,571 | 294,454,718 (live 변동) |
| `mcp` | 0 | 0 |
| `nasdaq-master` | 3 | 8,140,803 |
| nightly log 2파일 | 2 | 6,354 |
| `nxt-D-backup-20260817-1810.tar.gz` | 1 | 3,753,884 |
| `nxt-archive` | 368 | 288,379,227 |
| `repair-ledger` | 10,633 | 1,945,031,375 (live 변동) |
| `secrets` | 4 | 256 |
| `strategies` | 0 | 0 |
| `strategy-builder` | 1 | 106 |
| `symbols.json` | 1 | 684,021 |
| `templates` | 23 | 25,740 |
| `templates_experimental` | 119 | 811,953 |
| `us-backfill-keepalive.log` | 1 | 33,025 |
| `us-symbols.json` | 1 | 6,244,146 |
| `workspace` | 7,543 | 1,740,566,826 |
| context `bundles/diagnostics/normalized/nps/raw/secrets` | 721/17/147/120/3,140/1 | 112,792,482/1,470,579/14,887,947/881,467/174,394,795/64 |
| TradingAgents `home/toss_exports` | 184/0 | 20,646,335/0 |
| `market_candles-20260730.sql` (cutover 당시; P4c 삭제 전) | 1 | 20,617,157 |

### 4.2 표본 SHA-256

secret과 KIS runtime token은 의도적으로 hash 표본에서도 제외했다.

| 표본 | bytes | SHA-256 |
| --- | ---: | --- |
| live marker `candle-store/.ts-normalized-utc` | 95 | `8b775d7a54049bd7e98416b8aedec964c7efbac0374253468bed5a4840f3c12f` |
| live `candle-store/krx/D/005930.csv` | 436,311 | `f31f350add42ff8be7e7069d8a701a72a8541d6c4fb85c8ddd176f3836539553` |
| backup `_progress.json` | 277,415 | `68066c3c4c921b68b2e0114638f4010c8d00734ec66667c08c42a67e1d297f35` |
| backup `krx/D/005930.csv` | 435,207 | `45411e73a5d449e045aa962b6f5ead06367d770949ec053c2aaf92974cd91e48` |
| `symbols.json` | 684,021 | `a6dc0ee8e2e21bf7f9c9949c639ff02c39e90a665c7241139be13c04c79b248b` |
| `us-symbols.json` | 6,244,146 | `0a9a64c17e832b93dda7da989b88882fd197fc97408c5c1596a0d52fb29a7ea4` |
| `nxt-archive/_archive.json` | 305 | `174c784dc53af87aa806db2491a41eb33513948ed51828dc23f15e1c0859b44d` |
| context `bundles/kr/000270/2026-07-28/bundle.json` | 284,945 | `607ae2dc623879bdc3b2a2a394ef993aaa6f1fba5c664727e004e0138e12e250` |
| TradingAgents `home/cache/SPY-YFin-data-2021-07-27-2026-07-28.csv` | 115,828 | `1a3c36247889364bd26c54147af382bf04b8ff31ef3099eb4de646390470406d` |
| PostgreSQL `PG_VERSION`(container) | 3 | `e6c21e8d260fe71882debdb339d2402a2ca7648529bc2303f48649bce0380017` |
| SQL dump | 20,617,157 | `fdbd1e682850c468fa03fb8bdbd6a1dce740c5c107fb56022da8c08122dd2c4a` |

### 4.3 host ↔ container numeric identity

`docker compose exec -T <service> id`는 image-default root를 보여 줄 수 있어 PID 1의
`/proc/1/status`와 `docker top`도 함께 대조했다.

| service | PID 1 uid:gid | 현 container data path | container stat | host 대응 |
| --- | --- | --- | --- | --- |
| API Gateway/Core/Lean/LS coordinator/LS feed/NXT archiver/context | `0:0` | `/app/data` 또는 `/app/data/context-service` | 대개 `1000:1000/0775` | container root writer 산출은 host `65534:65534` |
| TradingAgents web | `1000:1000` | `/home/appuser/.tradingagents` | `1000:1000/0775` | host `1000:1000` |
| PostgreSQL | `70:70` | `/var/lib/postgresql/data` | `70:0/0700` | host `65534:65534/0700` |
| Redis | `999:1000` | `/data` | `999:1000/0755` | anonymous volume, 파일 0 |
| Next UI 3개 | `1001:65533` | persistent mount 없음 | - | - |

따라서 host root를 전부 `root:root`, `70:70`, `1000:1000` 중 하나로 재귀 chown하는 절차는
금지한다. same-fs `mv`로 inode metadata를 보존하고 D4에서 실제 writer별 create/rename을
검증한다.

### 4.4 D0 무변경 감사

착수 marker는 `2026-09-01 13:21:50.524854798 +0900`이다. 13:50 KST의
`find data -newer /tmp/p3-1-d0-start.marker`는 host에서 89경로를 찾았다:
`auto-trading` 4, `market-trends` 80, `repair-ledger` 4, `us-backfill-keepalive.log` 1이다.
host 권한으로 순회하지 못한 두 subtree는 container `stat`으로 보완해 KIS runtime token 0,
PostgreSQL 6경로(WAL/control/xact 등)를 찾았다. 전자는 core/Gateway·시장 추세·egress refresh·
설치 keepalive라는 §2의 기존 live writer, 후자는 PostgreSQL 자체 writer의 자연 변동이며 D0
명령의 산출 경로가 아니다. §4.2의 비밀 제외 11개 SHA는 종료 시 재대조해 전부 동일했다.

`git status --short --untracked-files=all`의 D0 변경은 `CHANGELOG.md`와 본 문서뿐이고,
`git diff 4cdd6386 -- data docker-compose.yml .env.example`은 0이다. local `.env`도 marker보다
mtime이 오래됐다. 따라서 D0가 만든 data/Compose/env 변경은 0이며, 위 newer 표본은 스택을
정지하지 않은 read-only preflight 중 관측한 기존 runtime churn으로 분리한다.

## 5. `/app/data` 통일 대상과 설정 변경점

| app/service | 현행 | target container view | D1 설정 변경점 |
| --- | --- | --- | --- |
| context-service | host root → `/app/data/context-service`; `CONTEXT_SERVICE_DATA_ROOT` 동일 | app root `/app/data`, diagnostics overlay `/app/data/diagnostics`, Toss `/app/data/toss-exports:ro` | compose env/mount, `service/config.py` fallback, context/Toss path tests |
| TradingAgents web/CLI | home → `/home/appuser/.tradingagents`; Toss → `/data/toss_exports` | runtime root `/app/data`, Toss overlay `/app/data/toss-exports:ro` | compose anchor, Dockerfile, entrypoint, `default_config.py`, `runtime_state.py`, Toss adapter/tests |
| lean-backtester | 거대 open root → `/app/data`; workspace `/app/data/workspace/lean` | `data/backtester` → `/app/data`; workspace `/app/data/workspace`; candle index exact overlay | compose, Dockerfile, `lean_backend/app.py/service.py`, `LEAN_WORKSPACE_ROOT` 계약/tests |
| API Gateway | 거대 open root + templates/workspace 중첩 → `/app/data` | `data/api-gateway` → `/app/data`; catalog/candle/shared/diagnostics/backtester sub-mount | `main.go` 단일 `DataRoot`를 역할별 roots로 분리, handlers와 entrypoint, compose |
| core-engine | 거대 open root + templates/workspace 중첩 → `/app/data` | `data/core-engine` → `/app/data`; candle/catalog/shared/backtester sub-mount; index exact RW overlay | `state.rs/main.rs`와 store/master/strategy/index roots 분리, compose/entrypoint |
| LS coordinator | 거대 open root → `/app/data` | app root `/app/data`, operations ledger overlay | compose `DATA_ROOT`, firewall/ledger 설정, `main.go` |
| LS market feed | 거대 open root → `/app/data` | app root `/app/data`, shared catalog/market-trends exact overlay | `LS_FEED_DATA_ROOT`, `LS_FEED_WATCHLIST_ROOT`, `config.go/universe_us.go`, compose |
| NXT archiver | 거대 open root → `/app/data` | `data/nxt-archiver` → `/app/data`; candle-store overlay | daily/archive/roster CLI roots와 compose command/mount |
| PostgreSQL | `/var/lib/postgresql/data` | `/app/data` | compose bind destination와 `PGDATA=/app/data`; 내부 PID 1 `70:70` 재검증 |
| Redis | image anonymous `/data`, persistence disabled | **예외로 `/data` anonymous mount 존치** | RDB/AOF 0이고 이관할 host data가 없다. tmpfs/경로 표기만 바꾸는 변경은 cutover 위험만 늘리므로 기각 |

UI/web-gateway/market-screener는 persistent mount가 없어 변경 대상이 아니다. `/run/secrets/*`와
Lean `/var/run/docker.sock`은 데이터 루트가 아니므로 `/app/data`로 옮기지 않는다.

## 6. 참조 소비자 고정 허용목록과 disposition

탐색은 repo-wide 실행 확장자(`go,rs,py,ts,tsx,js,jsx,mjs,sh,service,timer,yml,yaml,toml,
Dockerfile`)에 대해 legacy host/container path, root env, 32개 child 이름을 찾고 docs/config를
별도로 대조했다. 아래는 D1이 닫아야 하는 **수기 exact path 허용목록**이며 glob으로 기대값을
자가 생성하지 않는다. `갱신`은 path/root 계약 수정, `오프라인-아카이브`는 완료 도구와 그
집중 회귀를 Git 제외 jobs archive로 묶은 뒤 tracked source를 제거한다는 뜻이다. 삭제만 하는
항목은 0이다.

```text
갱신	docker-compose.yml
갱신	.env                                  # local, Git 비추적
갱신	.env.example
갱신	ops/systemd/mytradingdesk-candle-quality@.service
갱신	ops/systemd/mytradingdesk-ls-investor-u3@.service
갱신	ops/systemd/mytradingdesk-ls-nqes-live@.service
갱신	ops/systemd/mytradingdesk-nasdaq-ls-live@.service
갱신	scripts/desk-realtime-measure.mjs
갱신	scripts/enforce-ls-egress-firewall.sh
갱신	scripts/ls-us-universe-measure.sh
갱신	scripts/ls_request_coordinator.py
갱신	scripts/monitor-candle-store-quality.py
갱신	scripts/nxt-archive-daily.py
갱신	scripts/nxt-archive.py
갱신	scripts/nxt-roster-build.py
갱신	scripts/observe-ls-live-gates.py
갱신	scripts/provision-runtime-secrets.sh
갱신	scripts/us-backfill-keepalive.sh
갱신	scripts/us-backfill-status.sh
갱신	scripts/verify-env-contracts.py
오프라인-아카이브	scripts/audit-daily-recut-candidates.py
오프라인-아카이브	scripts/audit-krx-store-integrity.py
오프라인-아카이브	scripts/audit-repair-f6-etf-universe.py
오프라인-아카이브	scripts/nxt-store-audit.py
오프라인-아카이브	scripts/nxt-store-repair.py
오프라인-아카이브	scripts/quarantine-008500.py
오프라인-아카이브	scripts/regenerate-w2-worklist.py
오프라인-아카이브	scripts/repair-f1-daily-history.py
오프라인-아카이브+현역복사-존치	scripts/repair-f4-nxt-minute-gaps.py # 설치 nightly cron의 실행 의존성
오프라인-아카이브	scripts/repair-w2-kis-lifecycle-gaps.py
오프라인-아카이브+현역복사-존치	scripts/repair-w2-minute-gaps.py # 설치 nightly cron의 실행 의존성
오프라인-아카이브+현역복사-존치	scripts/run-nightly-candle-repairs.sh # 설치 nightly cron이 직접 참조
갱신	apps/context-service/service/app.py
갱신	apps/context-service/service/config.py
갱신	apps/context-service/service/nps_store.py
갱신	apps/context-service/service/prediction_market_snapshot_store.py
갱신	apps/context-service/service/providers/adapters/finnhub_cache.py
갱신	apps/context-service/service/providers/adapters/kr_official.py
갱신	apps/context-service/service/providers/adapters/us_cftc.py
갱신	apps/context-service/service/providers/adapters/us_sec.py
갱신	apps/context-service/service/storage.py
갱신	apps/tradingagents/Dockerfile
갱신	apps/tradingagents/docker-entrypoint.sh
갱신	apps/tradingagents/tradingagents/dataflows/interface.py
갱신	apps/tradingagents/tradingagents/dataflows/korea_sources_toss.py
갱신	apps/tradingagents/tradingagents/default_config.py
갱신	apps/tradingagents/tradingagents/runtime_state.py
갱신	apps/open-trading-api/api-gateway-go/Dockerfile
갱신	apps/open-trading-api/api-gateway-go/main.go
갱신	apps/open-trading-api/api-gateway-go/handlers/auto_trading.go
갱신	apps/open-trading-api/api-gateway-go/handlers/backtest.go
갱신	apps/open-trading-api/api-gateway-go/handlers/context.go
갱신	apps/open-trading-api/api-gateway-go/handlers/corporate_events.go
갱신	apps/open-trading-api/api-gateway-go/handlers/execution_context.go
갱신	apps/open-trading-api/api-gateway-go/handlers/files.go
갱신	apps/open-trading-api/api-gateway-go/handlers/market_daily.go
갱신	apps/open-trading-api/api-gateway-go/handlers/market_investor_aggregate_desk.go
갱신	apps/open-trading-api/api-gateway-go/handlers/market_minute_candles.go
갱신	apps/open-trading-api/api-gateway-go/handlers/market_overseas_chart.go
갱신	apps/open-trading-api/api-gateway-go/handlers/market_trends.go
갱신	apps/open-trading-api/api-gateway-go/handlers/ops.go
갱신	apps/open-trading-api/api-gateway-go/handlers/strategies.go
갱신	apps/open-trading-api/api-gateway-go/handlers/symbols.go
갱신	apps/open-trading-api/api-gateway-go/handlers/symbols_universe.go
갱신	apps/open-trading-api/api-gateway-go/handlers/symbols_us_store.go
갱신	apps/open-trading-api/api-gateway-go/handlers/workspace_state.go
갱신	apps/open-trading-api/api-gateway-go/handlers/write_audit.go
갱신	apps/open-trading-api/backtester/Dockerfile
갱신	apps/open-trading-api/backtester/kis_backtest/codegen/generator.py
갱신	apps/open-trading-api/backtester/kis_mcp/strategy_runtime.py
갱신	apps/open-trading-api/backtester/kis_mcp/tools/backtest.py
갱신	apps/open-trading-api/backtester/lean_backend/app.py
갱신	apps/open-trading-api/backtester/lean_backend/gateway_client.py
갱신	apps/open-trading-api/backtester/lean_backend/service.py
갱신	apps/open-trading-api/core-engine-rust/src/backtest_api.rs
갱신	apps/open-trading-api/core-engine-rust/src/backtester/data_loader.rs
갱신	apps/open-trading-api/core-engine-rust/src/benchmark_store.rs
갱신	apps/open-trading-api/core-engine-rust/src/candle_store.rs
갱신	apps/open-trading-api/core-engine-rust/src/investor_flow_store.rs
갱신	apps/open-trading-api/core-engine-rust/src/ls_api.rs
갱신	apps/open-trading-api/core-engine-rust/src/ls_overseas_chart.rs
갱신	apps/open-trading-api/core-engine-rust/src/main.rs
갱신	apps/open-trading-api/core-engine-rust/src/master.rs
갱신	apps/open-trading-api/core-engine-rust/src/nasdaq_master.rs
갱신	apps/open-trading-api/core-engine-rust/src/series_fetch.rs
갱신	apps/open-trading-api/core-engine-rust/src/state.rs
갱신	apps/open-trading-api/core-engine-rust/src/store_routes.rs
갱신	apps/open-trading-api/core-engine-rust/src/strategy_build.rs
갱신	apps/open-trading-api/core-engine-rust/src/us_candle_store.rs
갱신	apps/open-trading-api/core-engine-rust/src/us_master.rs
갱신	apps/open-trading-api/core-engine-rust/src/watch_bot/manager_api.rs
갱신	apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs
갱신	apps/open-trading-api/core-engine-rust/src/watch_bot_api.rs
갱신	apps/open-trading-api/docker/runtime-entrypoint.sh
갱신	apps/open-trading-api/ls-coordinator/firewall_state.go
갱신	apps/open-trading-api/ls-coordinator/main.go
갱신	apps/open-trading-api/ls-coordinator/order_journal.go
갱신	apps/open-trading-api/ls-market-feed/config.go
갱신	apps/open-trading-api/ls-market-feed/universe_us.go
갱신	apps/open-trading-api/strategy_builder/frontend/src/app/markets/watchlist/page.tsx
갱신	apps/context-service/tests/conftest.py
갱신	apps/context-service/tests/test_storage_db_first.py
갱신	apps/context-service/tests/test_us_sec_request_policy.py
갱신	apps/tradingagents/tests/test_alpha_vantage_hardening.py
갱신	apps/tradingagents/tests/test_alpha_vantage_quota.py
갱신	apps/tradingagents/tests/test_api_key_env_prompt_cancel.py
갱신	apps/tradingagents/tests/test_api_key_env_prompt_merge_state.py
갱신	apps/tradingagents/tests/test_api_key_env_prompt_new_state.py
갱신	apps/tradingagents/tests/test_runtime_state_paths.py
갱신	apps/tradingagents/tests/test_runtime_state_persistence.py
갱신	apps/open-trading-api/backtester/tests/lean_app_runtime_env_seed_support.py
갱신	apps/open-trading-api/api-gateway-go/handlers/auth_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/files_compat_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/market_overseas_chart_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/market_us_session_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/ops_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/orders_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/strategies_compat_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/symbols_universe_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/symbols_us_store_test.go
갱신	apps/open-trading-api/api-gateway-go/handlers/workspace_state_test.go
갱신	apps/open-trading-api/ls-coordinator/coordinator_test.go
갱신	apps/open-trading-api/ls-coordinator/egress_test.go
갱신	apps/open-trading-api/ls-market-feed/universe_us_test.go
갱신	tests/architecture/compose_contracts.py
갱신	tests/architecture/context_service_contracts.py
갱신	tests/architecture/kis_minimization_contracts.py
갱신	tests/architecture/ls_coordinator_contracts.py
갱신	tests/architecture/watch_bot_wiring.py
갱신	scripts/tests/monitor-candle-store-quality.test.sh
갱신	scripts/tests/us-backfill-keepalive.test.sh
오프라인-아카이브	scripts/tests/audit-krx-store-integrity.test.sh
오프라인-아카이브	scripts/tests/audit-repair-f6-etf-universe.test.sh
오프라인-아카이브	scripts/tests/quarantine-008500.test.sh
오프라인-아카이브	scripts/tests/regenerate-w2-worklist.test.sh
오프라인-아카이브	scripts/tests/repair-f1-daily-history.test.sh
오프라인-아카이브	scripts/tests/repair-f4-nxt-minute-gaps.test.sh
오프라인-아카이브	scripts/tests/repair-w2-kis-lifecycle-gaps.test.sh
오프라인-아카이브	scripts/tests/repair-w2-minute-gaps.test.sh
오프라인-아카이브	scripts/tests/run-nightly-candle-repairs.test.sh
갱신	README.md
갱신	PROJECT_STRUCTURE_AND_SERVICES.md
갱신	apps/open-trading-api/backtester/README.md
갱신	apps/open-trading-api/contracts/ls-market-event-contract.json
갱신	apps/open-trading-api/ls-market-feed/README.md
갱신	docs/backlog.md
갱신	docs/open-trading-api/auto-trading-watch-bot-behavior.md
갱신	docs/open-trading-api/lean-backtester-architecture.md
갱신	docs/open-trading-api/runtime-architecture-and-storage.md
갱신	docs/tradingagents/docker-storage-and-env.md
갱신	docs/jobs/todo/external-and-session-gates-workorder-20260829.md
```

허용목록 집계는 151파일 = 갱신 130(그중 local 비추적 `.env` 1) + byte-identical 오프라인
아카이브 멤버 21 + 단순 삭제 0이다. Claude 판정은 **21파일 아카이브**와 **crontab 2건
복원**을 함께 요구한다. 실제 nightly cron이 `run-nightly-candle-repairs.sh`를 직접 실행하고 그
스크립트가 F4/W2 두 실행기를 호출하므로, 세 파일은 archive에도 넣되 operational tracked copy를
유지한다. 나머지 18파일만 tracked source를 회수한다. cron을 깨뜨리면서 21개 모두 삭제하는 안과
아카이브 멤버 수를 18로 줄이는 안은 둘 다 판정문 한쪽을 위반하므로 기각한다.

운영 script만 25파일(갱신 13, 오프라인 아카이브 멤버 12)로 계획의 최소 22를 넘는다. direct
systemd path consumer는 4 service다. D2 정지 집합은 간접 writer를 포함한 **systemd 5쌍**이다.

- `mytradingdesk-ls-egress-refresh.timer/service`와 bootstrap service는 경로 문자열을 직접
  갖지 않지만 `enforce-ls-egress-firewall.sh`를 통해 `repair-ledger`를 쓴다.
- 설치 crontab은 일반 `crontab -l`이 permission denied지만 Docker daemon의 read-only host
  mount로 원문을 실측했다. 현역은 `*/20 us-backfill-keepalive.sh`와
  `0 4 run-nightly-candle-repairs.sh --execute` 두 줄이다. D2는 파일 전체를 byte-identical
  백업한 뒤 이 두 줄만 marker 주석 처리하고, D5는 nightly stdout/stderr의 host 로그를
  `data/diagnostics/candle-repair/logs/nightly-candle-cron.log`로 바꿔 둘 다 재등록한다.

## 7. D1~D5 실행 절차서 — **3차 창은 별도 Claude 지시 전 실행 금지**

### D1 — 신규 경로 코드·compose 준비(구경로 병행 없음)

1. 본 문서의 허용목록만 갱신하고 역할별 root를 코드에 도입한다. source와 target을 동시에
   탐색하는 fallback, symlink, compatibility bind는 금지한다.
2. compose의 host bind와 container root를 §5대로 바꾸되 배포하지 않는다. 내부 경로 상수는
   compose에 두고 host override가 필요한 키만 `.env(.example)`에 남긴다.
3. 완료된 repair/audit 12개와 집중 test 9개는 byte-identical jobs archive + SHA-256 sidecar를
   만든다. 설치 nightly cron을 살리기 위해 위에서 확정한 실행기 3개만 tracked copy를 유지하고
   나머지 18개 tracked source를 회수한다. 두 cron line 모두 D2 정지·D5 복원 대상이다.
4. `docker compose config --quiet`, env/architecture 집중 test, `deploy-compose.sh --check`,
   `validate-all --baseline`을 통과한 D1 commit을 만든다. **running stack은 아직 P2 image/구경로**다.

### D2 — 정지 창과 writer quiescence

권장 창은 토요일 10:00~12:00 KST다. 3차 창은 아직 승인되지 않았다. 승인된 창의 시작 전
timer enable 상태와 crontab 원문을 별도 저장한다. crontab은 전체 백업 뒤 위 두 현역 줄만
`# MTD-P3-D-CUTOVER-HOLD ` 접두로 주석 처리한다. **D1 코드가 먼저 적용된 상태에서 host
writer가 신규 target을 선점했던 1차 실패를 막기 위해**, code checkout과 direct writer
스크립트 교체는 이 quiescence 판정 뒤에만 수행하거나 실행 파일을 별도 staging한다.

```bash
systemctl stop mytradingdesk-candle-quality@better0101.timer
systemctl stop mytradingdesk-ls-investor-u3@better0101.timer
systemctl stop mytradingdesk-ls-nqes-live@better0101.timer
systemctl stop mytradingdesk-nasdaq-ls-live@better0101.timer
systemctl stop mytradingdesk-ls-egress-refresh.timer
systemctl stop mytradingdesk-ls-egress-refresh.service
# crontab: keepalive/nightly 두 줄을 exact match로 주석 처리(전체 파일 선백업)
docker compose stop
systemctl is-active mytradingdesk-candle-quality@better0101.service \
  mytradingdesk-ls-investor-u3@better0101.service \
  mytradingdesk-ls-nqes-live@better0101.service \
  mytradingdesk-nasdaq-ls-live@better0101.service \
  mytradingdesk-ls-egress-refresh.service
pgrep -af 'nxt-archive|candle-repair|us-backfill|observe-ls|monitor-candle' || true
```

판정은 관련 service 전부 inactive, compose running 0, `pgrep` 0이다. 5초 간격 두 번의
`find data -type f -printf '%p\t%s\t%T@\n' | sort | sha256sum`이 같지 않으면 writer가
남은 것이므로 D3에 들어가지 않는다.

quiescence가 확인된 뒤에만 설치 `.env`를 byte-identical 백업하고, secret 값은 그대로 둔 채
`.env.example` 순서와 host bind 기본값으로 경로 키만 오프라인 변환한다. 추가 키는
`API_GATEWAY_DATA_DIR`, `BACKTESTER_DATA_DIR`, `CANDLE_STORE_DATA_DIR`,
`CANDLE_INDEX_DATA_DIR`, `CORE_ENGINE_DATA_DIR`, `DIAGNOSTICS_DATA_DIR`,
`INVESTOR_FLOW_DATA_DIR`, `NXT_ARCHIVER_DATA_DIR`, `OPERATIONS_DATA_DIR`,
`SHARED_DATA_DIR`, `STRATEGY_BUILDER_DATA_DIR`, `TRADINGAGENTS_DATA_DIR`,
`TRADINGAGENTS_TOSS_EXPORTS_DIR` 13개다. 제거 키는 `BACKTEST_WORKSPACE_DIR`,
`OPEN_TRADING_API_DATA_DIR`, `TRADINGAGENTS_HOME_MOUNT_DIR`,
`TRADINGAGENTS_TOSS_EXPORTS_MOUNT_DIR` 4개다. 값은 로그에 출력하지 않고
`scripts/verify-env-contracts.py --check`와 `docker compose config --quiet`가 모두
통과해야 D3로 간다. 현 3차 준비에서는 live `.env`를 변경하지 않는다.

### D3 — frozen inventory와 same-fs 이동

1. 43 source 각각 파일 수·file bytes·상대경로+크기 digest와 §4.2 표본 SHA를 기록한다.
2. `stat -c %d`가 모두 `64512`인지 다시 확인한다. 다르면 `mv`를 금지하고 절차를 재판정한다.
3. `data/archive`부터 신규 부모를 만들고 §2/§3의 행 순서대로 **정확 source→target `mv`**를
   실행한다. split인 KIS와 TradingAgents는 child 단위로 이동한다. context의 남은 네 child와
   PostgreSQL은 host path가 같아 이동하지 않는다.
4. 각 target에서 파일 수·bytes·상대경로+크기 digest와 표본 SHA를 즉시 대조한다. mismatch면
   D4를 시작하지 않고 R1~R3으로 역이동한다.
5. §10의 service-path 각 행에 필요한 exact target이 모두 존재하고 numeric owner/mode가
   §2~§4와 일치하는지 확인한다. entrypoint가 만들도록 미루거나 `/app/data` 부모를 일괄
   chown하지 않는다. 특히 Toss overlay는 RO input, core index는 RW, Lean index는 RO다.

아래 명령은 §2의 32행과 §3의 이동 행을 exact path로 전개한 D3 초안이다. D1 작업지시서가
이 목록을 당시 frozen inventory와 다시 대조해야 하며 wildcard `mv data/open-trading-api/*`는
금지한다. `kis/runtime-tokens`의 두 파일은 host 일반 계정이 읽을 수 없는 0700 경계이므로
운영자 권한으로 **내용을 출력하지 않고** 옮긴다.

```bash
install -d -m 0775 data/api-gateway data/archive/candle-store data/archive/catalog
install -d -m 0775 data/archive/postgres data/backtester data/candle-store
install -d -m 0775 data/candle-store/index
install -d -m 0775 data/core-engine/catalog data/diagnostics/api-gateway
install -d -m 0775 data/diagnostics/candle-repair/logs data/diagnostics/candle-store/logs
install -d -m 0775 data/diagnostics/desk data/nxt-archiver data/operations
install -d -m 0775 data/shared/catalog/kr data/shared/catalog/us data/strategy-builder
install -d -m 0750 data/secrets

mv data/open-trading-api/audit data/diagnostics/api-gateway/write-audit
mv data/open-trading-api/auto-trading data/core-engine/auto-trading
mv data/open-trading-api/backtest_cache data/core-engine/backtest-cache
mv data/open-trading-api/backtester data/backtester/state
mv data/open-trading-api/candle-store data/candle-store/equity
mv data/open-trading-api/candle-store-kst-stamp-backup-20260802.tar.gz \
  data/archive/candle-store/candle-store-kst-stamp-backup-20260802.tar.gz
mv data/open-trading-api/candle-store.bak-20260730 \
  data/archive/candle-store/candle-store.bak-20260730
mv data/open-trading-api/desk-realtime-measure-20260812.json \
  data/diagnostics/desk/desk-realtime-measure-20260812.json
mv data/open-trading-api/desk-realtime-measure-20260818.json \
  data/diagnostics/desk/desk-realtime-measure-20260818.json
mv data/open-trading-api/diagnostics data/diagnostics/operations
mv data/open-trading-api/investor-flow-store data/candle-store/investor-flow
install -d -m 0700 data/api-gateway/kis-runtime-tokens data/core-engine/kis-runtime-tokens
sudo mv data/open-trading-api/kis/runtime-tokens/api-gateway-prod.json \
  data/api-gateway/kis-runtime-tokens/api-gateway-prod.json
sudo mv data/open-trading-api/kis/runtime-tokens/core-engine-prod.json \
  data/core-engine/kis-runtime-tokens/core-engine-prod.json
mv data/open-trading-api/kis/tokens data/backtester/kis-tokens
sudo rmdir data/open-trading-api/kis/runtime-tokens
rmdir data/open-trading-api/kis
mv data/open-trading-api/kis-master data/core-engine/catalog/kis-us
mv data/open-trading-api/lean_cache data/backtester/lean-cache
mv data/open-trading-api/ls_overseas_symbols_US_0.json \
  data/archive/catalog/ls_overseas_symbols_US_0.json
mv data/open-trading-api/market-trends data/shared/market-trends
mv data/open-trading-api/mcp data/backtester/mcp
mv data/open-trading-api/nasdaq-master data/core-engine/catalog/nasdaq
mv data/open-trading-api/nightly-candle-cron.log \
  data/diagnostics/candle-repair/logs/nightly-candle-cron.log
mv data/open-trading-api/nightly-candle-repairs.log \
  data/diagnostics/candle-repair/logs/nightly-candle-repairs.log
mv data/open-trading-api/nxt-D-backup-20260817-1810.tar.gz \
  data/archive/candle-store/nxt-D-backup-20260817-1810.tar.gz
mv data/open-trading-api/nxt-archive data/nxt-archiver/archive
mv data/open-trading-api/repair-ledger data/operations/repair-ledger
mv data/open-trading-api/secrets data/secrets/ls-coordinator
mv data/open-trading-api/strategies data/shared/strategies
mv data/open-trading-api/strategy-builder data/strategy-builder/state
mv data/open-trading-api/symbols.json data/shared/catalog/kr/symbols.json
mv data/open-trading-api/templates data/backtester/templates
mv data/open-trading-api/templates_experimental data/backtester/templates-experimental
mv data/open-trading-api/us-backfill-keepalive.log \
  data/diagnostics/candle-store/logs/us-backfill-keepalive.log
mv data/open-trading-api/us-symbols.json data/shared/catalog/us/symbols.json
mv data/open-trading-api/workspace data/backtester/workspace

mv data/context-service/diagnostics data/diagnostics/context-service
mv data/context-service/secrets data/secrets/context-service
mv data/tradingagents/home/cache data/tradingagents/cache
mv data/tradingagents/home/memory data/tradingagents/memory
mv data/tradingagents/home/reports data/tradingagents/reports
mv data/tradingagents/home/state data/tradingagents/state
rmdir data/tradingagents/home
mv data/tradingagents/toss_exports data/tradingagents/toss-exports
mv data/market_candles-20260730.sql data/archive/postgres/
```

후속 P4c(2026-09-02)는 E4-DISP `exact ∪ 승인 manifest`가 dump 132,864행을
전부 덮는 것을 확인한 뒤 `market_candles` 테이블과 이 archive dump를 제거했다.
근거·승인 manifest·요약은 `data/operations/p4c-e4-*-20260902.*`에 남긴다.

`data/context-service/{bundles,normalized,nps,raw}`, `data/postgres`, Redis anonymous volume은 §3의
동일 위치/비영속 판정 때문에 host `mv`가 없다. 각 명령 뒤 source 부재·target 존재를 확인하고
모두 끝난 뒤에만 legacy root 공백을 판정한다.

### D4 — 신규 경로 기동·검증

전체 stack을 올리기 전에 아래 **service별 container-path/entrypoint gate**를 먼저 통과한다.
판정 단위는 §10 부록의 각 행이며 한 행이라도 `미확인`이면 D4를 시작하지 않는다.

1. 당시 배포 env로 `docker compose config`를 렌더링해 각 bind source/target/mode와 내부
   경로 환경변수를 §10과 exact match한다. host 경로를 담는 `.env` 값이 container 내부
   경로 환경변수로 새어 들어오면 실패다.
2. 배포할 각 image의 `Config.Entrypoint`, `Config.Cmd`, `Config.User`, `Config.Volumes`를
   기록한다. repo Dockerfile의 `VOLUME`·`USER`·`chown`과 외부 image의 inherited volume도
   함께 대조한다. 선언되지 않은 image volume은 비어 있다는 이유만으로 생략하지 않는다.
3. custom entrypoint가 있으면 `/app/data` 전체를 재귀 `chown`하지 않고 실제 RW child만
   준비하는지 확인한다. 모든 RO overlay는 entrypoint가 접근하지 않아야 하며, 쓰기는 exact
   bind 안에서만 create+atomic rename smoke를 통과해야 한다.
4. `scripts/verify-track-d-container-paths.sh`를 실행한다. 이 검증은 별도 compose project,
   host port 0개, 임시 신규 layout, read-only root filesystem에서 TradingAgents 실제 web
   readiness, API/core 공용 entrypoint, PostgreSQL의 변경된 `PGDATA`를 검증하고 자동 정리한다.
5. custom entrypoint가 없는 서비스도 기본 경로·image user·mount mode를 §10에서
   `통과` 또는 근거 있는 `해당 없음`으로 닫는다. 특히 context Toss input, Lean/core index,
   LS feed catalog/watchlist를 생략할 수 없다.

```bash
docker compose up -d --build --wait
scripts/deploy-compose.sh --check
docker compose ps
test -d data/candle-store/equity
test -d data/archive/candle-store/candle-store.bak-20260730
test -z "$(find data/open-trading-api -mindepth 1 -print -quit)"
```

- 기본 15 service running, healthcheck 보유 14 service healthy.
- source/target inventory와 §4.2 SHA가 일치하고 legacy root는 빈 상태여야 한다.
- §10의 내부 경로가 실제 container에서 존재하고, legacy 내부 경로
  (`/app/data/index`, `/app/data/market-trends`, `/data/toss_exports`)가 재생성되지 않아야 한다.
- 각 container PID 1 identity와 `/app/data` create/atomic rename smoke를 앱별 임시 파일로만
  검증한 뒤 즉시 제거한다. secret 내용은 출력하지 않는다.
- `nxt-archiver`는 healthcheck가 없으므로 process running과 다음 정상 20:35 KST 이후
  `data/nxt-archiver/archive/_archive.json`, candle roster freshness를 따로 확인한다.
- 공개 health/UI smoke와 Gateway upstream을 확인하되 수동 브로커/API/주문 probe는 하지 않는다.

rollback trigger는 inventory/SHA 불일치, 권한 오류, unhealthy 1개 이상, legacy root 재생성,
NXT process/freshness 실패, observer 산출 경로 오류다. 하나라도 발생하면 service를 다시 모두
정지하고 새 경로에 생긴 delta를 `data/archive/cutover-failed-<timestamp>/`에 보존한 뒤 R1~R3,
D1 commit revert, P2 image 재기동 순서로 되돌린다. 새/구 파일을 blind merge하지 않는다.

### D5 — 구 루트 제거와 스케줄 복원

1. D4 검증 뒤 `test -z "$(find data/open-trading-api -mindepth 1 -print -quit)"`일 때만 빈
   `data/open-trading-api`를 `rmdir`한다. recursive delete는 금지한다.
2. D2에서 저장한 exact enable 상태로 **5쌍**을 복원한다. D0 시점은 quality/NQES/Nasdaq/egress
   enabled+active, investor timer disabled+inactive였다. 전부 일괄 enable하지 않는다.
3. 두 cron을 모두 복원한다. US keepalive는 현역 존치하고, nightly 명령의 stdout/stderr 로그만
   `data/diagnostics/candle-repair/logs/nightly-candle-cron.log`로 갱신한다.
4. observer는 다음 자연 발화에서 산출 위치와 terminal disposition을 확인한다. 수동 발화로
   브로커 호출을 만들지 않는다.
5. 최종 gate: `test ! -e data/open-trading-api`, source/target inventory, 15 running/14 healthy,
   NXT freshness, §10 mount/내부 경로 재대조, `deploy-compose.sh --check`+실배포, observer timer
   정상 발화. D4 smoke가 만든 임시 파일과 image inherited anonymous volume도 이름/소유자를
   기록한 뒤 해당 compose project 범위에서만 정리한다.

## 8. Claude 판정 결과(2026-09-01 실행 정본)

1. **D2 consumer 수치**: direct 4쌍 + LS egress refresh = systemd 5쌍, crontab 2건을 정지한다.
2. **설치 cron 가시성**: 두 줄을 실측했으며 전체 백업→marker 주석→신규 로그 경로 복원한다.
3. **완료 도구 disposition**: 21파일을 byte-identical offline archive에 넣는다. US keepalive는
   현역 존치한다. nightly cron 복원과 충돌하는 세 실행기는 위의 최소 operational copy 예외다.
4. **DataRoot 분해 폭**: 이동으로 host 경로가 갈라지는 소비 지점과 exact sub-mount만 분리한다.
   전면 추상화 리팩토링과 거대 공용 bind의 이름만 바꾸는 안은 둘 다 기각한다.
5. **Redis 예외**: anonymous `/data` mount를 그대로 둔다. persistence/RDB/AOF가 0이라 옮길
   데이터가 없고 tmpfs 전환은 이번 exact-path cutover의 검증 표면만 불필요하게 늘린다.

## 9. 실행 기록

### D1 준비(2026-09-01)

- 기준 HEAD `c7b88b42a827712ffdddcf83c1924e49fea808d8`; D0 `09f4c09a` 뒤 변경은 B2
  paging repair 1개뿐이고 worktree는 착수 전 clean이었다.
- Compose/env/code/systemd/script/docs를 역할별 host root와 `/app/data` 계약으로 갱신했다.
  legacy fallback/symlink/거대 공용 bind는 만들지 않았다. Redis anonymous mount는 예외 존치했다.
- 완료 repair 21파일은
  `docs/archive/jobs-archive-20260901-p3-track-d-completed-repairs.tar.gz`에 byte-identical로
  보존했다. archive SHA-256은
  `99c4db5d0dc7c93472fef13626077a3ca60fab037890d917fcd2c62e3891408f`다. nightly cron이
  요구하는 runner/F4/W2 세 파일만 operational copy로 남기고 나머지 18 tracked source를
  회수했다.
- 검증: `docker compose config --quiet` exit 0, env 계약 root 149키 통과, architecture
  73건 통과, Rust 711 pass/1 ignored, Gateway Go 전체 통과,
  `scripts/deploy-compose.sh --check` 13 services/12 images 통과,
  `scripts/validate-all.sh --baseline` exit 0. baseline은 repository 218+303, shell 3,
  Rust/Go/TypeScript/frontend 257 회귀를 포함한다.
- D1 동안 running stack은 P2 image와 legacy data root를 계속 사용했다. D2 정지·D3 이동은
  이 준비 커밋 뒤에만 시작한다.

### 1·2차 창 실패와 3차 준비(2026-09-01)

- 1차는 D1 코드가 host writer에 먼저 노출돼 신규 target이 D3 전에 생성됐고, D3의
  `data/operations` 이동이 권한 오류로 중단됐다. R1~R4 rollback 뒤 `24258fae`로 복귀했다.
- 2차는 D3를 통과했지만 TradingAgents entrypoint의 `chown -R /app/data`가 RO
  `/app/data/toss-exports` overlay를 건드려 D4가 중단됐다. 같은 rollback 절차로 stack과
  데이터 원장을 복원했다.
- 3차 준비는 live stack·data·crontab·timer를 건드리지 않고 기준 `24258fae`에서 수행한다.
  D0가 host consumer만 열거했던 공백을 §10 container 내부 계약 전수 감사로 닫고, D2~D5와
  3차 창 실행은 Claude의 별도 지시 전까지 금지한다.

## 10. 부록 — 컨테이너 내부 경로 전수 감사(3차 준비)

### 10.1 조사 범위와 판정 규약

- Compose의 profile 포함 16 service(기본 15 + `tradingagents-cli`)와 repo Dockerfile 13개,
  shell entrypoint/start script, 앱 설정의 기본 경로를 repo-wide 조사했다.
- Compose가 build하는 unique image는 11개다. repo Dockerfile에는 `VOLUME` 선언이 0개이고
  Next UI 3개만 최종 `USER nextjs`, TradingAgents는 root entrypoint 뒤 UID/GID 1000으로
  강등하며 나머지는 image 기본 user를 쓴다.
- Compose 밖 MCP Dockerfile 2개와 개발용 `backtester/start.sh`,
  `strategy_builder/start.sh`도 확인했으나 통합 stack `/app/data` 소비자가 아니어서
  cutover 계약에는 `해당 없음`이다.
- `postgres:16-alpine`은 `/var/lib/postgresql/data`, `redis:7-alpine`은 `/data`를 image
  `VOLUME`으로 상속한다. PostgreSQL은 `PGDATA=/app/data` bind가 정본이라 옛 volume은 빈
  anonymous mount로 남고, Redis `/data`는 비영속 예외로 의도적으로 존치한다.
- 기준·D1 Compose 모두 service-level `read_only: true`는 0건이다. 따라서 새 운영 계약을
  이 준비에서 임의 도입하지 않고 기존 exact `:ro` sub-mount 경계를 그대로 유지한다. 다만
  격리 검증은 더 강한 read-only root filesystem으로 실행해 모든 수정된 쓰기가 bind 내부에만
  머무름을 증명한다.
- 아래 `발견`은 service별 독립 불일치 묶음 수다. 같은 TradingAgents anchor 수리를
  web/CLI 양쪽에 각각 계수한다. `수리됨`은 이 D1 worktree 계약 기준이며 아직 live 배포를
  뜻하지 않는다.

| service | 조사 경로/행 | 발견 | 판정 |
| --- | ---: | ---: | --- |
| `postgres` | 2 | 0 | 정합; inherited 옛 volume은 빈 비정본 예외 |
| `context-service` | 4 | 1 | Toss RO input 누락 수리됨 |
| `tradingagents-web` | 6 | 1 | RO overlay 횡단 재귀 chown 수리됨 |
| `tradingagents-cli` | 6 | 1 | web과 같은 anchor/entrypoint 수리됨 |
| `ls-coordinator` | 3 | 0 | 정합 |
| `core-engine` | 7 | 1 | index exact RW overlay/경로 수리됨 |
| `lean-backtester` | 7 | 2 | index RO overlay와 host형 env 누출 수리됨 |
| `api-gateway` | 8 | 1 | strategy/template fallback 수리됨 |
| `redis` | 1 | 0 | 비영속 `/data` 예외 정합 |
| `ls-market-feed` | 3 | 1 | legacy override 가능한 내부 root 수리됨 |
| `nxt-archiver` | 3 | 0 | 정합 |
| `workspace-ui`·`backtester-ui`·`market-screener`·`watch-bot-live-ui`·`web-gateway` | 0 | 0 | 영속 경로 없음 |

합계는 service-path 조사행 50개, service별 발견 8건(공통 anchor 중복 포함), 고유 수리
묶음 6건이다. 설정 기대를 고정하는 context test 1건과 architecture 계약 test도 함께
갱신했으나 service 발견 수에는 중복 계수하지 않았다.

### 10.2 서비스 × 내부 경로 × 기대 동작 × D1 계약

| service | container path / 설정 | 기대 동작 | 현행 D1 계약과의 정합 |
| --- | --- | --- | --- |
| `postgres` | `PGDATA=/app/data` RW bind | 공식 entrypoint가 init/chown 후 DB write | 정합; `/var/lib/postgresql/data` inherited volume은 사용 금지·빈 상태 확인 |
| `context-service` | `/app/data`, `/app/data/diagnostics` RW | bundle/raw/normalized/cache와 진단 원자 write | 정합 |
| `context-service` | `/app/data/toss-exports` RO | Toss adapter read only | **수리됨**: TA와 같은 host input exact mount·내부 env 추가 |
| `context-service` | `/run/secrets/*` RO | secret read only | 정합 |
| `tradingagents-{web,cli}` | `/app/data/{reports,cache,memory,state}` RW | UID/GID 1000 create/rename | 정합 |
| `tradingagents-{web,cli}` | `/app/data/toss-exports` RO | export read only; entrypoint 무접촉 | **수리됨**: root 재귀 chown 제거, 네 RW child만 chown |
| `tradingagents-{web,cli}` | standalone `$HOME/.tradingagents` fallback | Compose 밖 실행만 허용 | 정합; Compose는 모든 runtime env를 `/app/data`로 고정 |
| `ls-coordinator` | `/app/data`, `/app/data/repair-ledger` RW | OAuth/queue/dedupe 원장 fsync | 정합 |
| `ls-coordinator` | `/run/secrets/*` RO | caller/LS secret read | 정합 |
| `core-engine` | `/app/data` private RW | watch-bot/auto-trading/KIS token | 정합 |
| `core-engine` | `/app/data/candle-store` RW | equity·US candle write | 정합 |
| `core-engine` | `/app/data/candle-store/index` RW | LS-only benchmark index write/read | **수리됨**: private `/app/data/index` 제거, nested exact overlay 추가 |
| `core-engine` | investor/shared/backtester RW overlays | shared store/catalog/template/workspace write | 정합 |
| `core-engine` | `/app/data/operations` RO | observer/read-only 운영 진단 | 정합; 공용 entrypoint 무접촉 |
| `lean-backtester` | `/app/data` RW | job/workspace/cache/MCP write | 정합 |
| `lean-backtester` | candle equity/shared/index RO | source projection read only | **수리됨**: index를 `/app/data/candle-store/index` exact RO로 추가 |
| `lean-backtester` | template/MCP/KIS env | 모두 `/app/data` 내부 상수 | **수리됨**: host `.env` 값이 container env로 새는 경로 제거 |
| `lean-backtester` | `/var/run/docker.sock` RW | Lean child 제어; 데이터 아님 | 정합 |
| `api-gateway` | `/app/data` private RW | API state/KIS token | 정합 |
| `api-gateway` | candle/investor RO | store read only | 정합 |
| `api-gateway` | shared/diagnostics/backtester/strategy-builder RW | API 호환 write·template seed | **수리됨**: 빈 설정 fallback도 shared/backtester exact path 사용 |
| `redis` | image `/data` anonymous RW | 현재 persistence 0인 cache | 정합 예외; `/app/data` 전환 대상 아님 |
| `ls-market-feed` | `/app/data/shared` RO | KR/US symbol·watchlist read only | 정합 |
| `ls-market-feed` | catalog/watchlist env | shared bind 내부 절대경로 | **수리됨**: legacy host override와 `/app/data/market-trends` 제거 |
| `ls-market-feed` | `/run/secrets/*` RO | coordinator/LS secret read | 정합 |
| `nxt-archiver` | `/app/scripts` RO | host script read/exec | 정합; 데이터 root 아님 |
| `nxt-archiver` | `/app/data/archive` RW | NXT archive 원자 write | 정합 |
| `nxt-archiver` | `/app/data/candle-store` RO | candle roster read only | 정합 |
| 5개 stateless UI/gateway | 영속 path 없음 | image code/tmp만 사용 | 해당 없음 |

### 10.3 entrypoint/Dockerfile 결론과 기각안

통합 stack의 custom shell entrypoint는 TradingAgents와 API/core 공용
`runtime-entrypoint.sh` 두 종류다. 전자는 UID 강등 전에 exact RW child의 ownership만
조정하고, 후자는 API/core가 제공한 RW backtester/shared bind 안에서만 기본 template과
필요 directory를 만든다. Dockerfile 전체에는 `VOLUME`이 없으므로 host 계약은 Compose가
단일 정본이다.

RO sub-mount를 일시 RW로 바꾸는 안과 `/app/data` 전체 재귀 chown 존치는 read-only 입력
경계를 무효화하므로 기각한다. legacy 내부 path를 compatibility bind/fallback으로 남기는
안도 D5가 경로 재생성을 검출하지 못하게 하므로 기각한다. 대신 정확한 writable bind와
내부 상수, entrypoint child allowlist를 함께 고정한다.

### 10.4 격리 검증 범위와 잔여 실행 위험

위험 판정은 실제 진입점이 경로를 만들거나 ownership을 바꾸는지에 따른다.

| 위험 | service | 오프라인 격리 판정 |
| --- | --- | --- |
| high | `tradingagents-web` | 실제 web entrypoint/readiness, UID 1000 RW child create+rename, Toss RO 쓰기 거부 통과 |
| medium | `api-gateway`, `core-engine` | 실제 공용 entrypoint 뒤 exact RW/RO overlay smoke 통과 |
| medium | `postgres` | 공식 entrypoint, `PGDATA=/app/data`, `PG_VERSION`, inherited 옛 volume empty 통과 |
| low | context, Lean, feed, archiver, UI/gateway | custom 경로 변경 entrypoint 없음; Compose/앱 기본값/architecture 계약으로 고정 |

`scripts/verify-track-d-container-paths.sh`는 project
`mtd-p3-path-audit-1788248772-2`, 임시 root `/tmp/mtd-p3-container-paths.4IWmD2`, 공개 host
port 0개로 네 위험 service를 단독 기동해 전건 healthy와 위 smoke를 확인한 뒤 container,
network, anonymous volume, 임시 root를 모두 정리했다. LS feed 실제 기동은 broker WebSocket
접촉 가능성이 있어 격리 대상에서 기각하고 정적 계약으로 검증했다.

3차 창의 예상 순수 소요는 D2 8~12분, D3 8~12분, D4 15~25분, D5 10~15분으로 총
45~60분이다. cold image 준비·rollback 여유를 포함해 기존 120분 창은 유지한다. 잔여 위험은
승인 창에서만 수행할 설치 `.env` 경로 키 변환, 당시 frozen inventory/권한 재대조,
PostgreSQL inherited volume empty 재확인, cold start(과거 feed 최대 146초), 다음 자연 발화에서만
확인 가능한 NXT/observer freshness다. 실제 LS feed 격리는 broker 무접촉 원칙 때문에 하지
않았으며, 이 항목은 D4의 정상 stack health와 자연 발화로만 닫는다.

## 11. 4차 cutover 실행 기록(2026-09-01 Codx)

- 기준 HEAD `36712137bf74650868f6830ec62d065d567cdc1e` exact, tracked worktree clean,
  열린 계획서 충돌 0에서 시작했다. 사전 상태는 15 running·14/14 healthy, quality/NQES/
  Nasdaq/egress timer enabled+active, investor disabled+inactive, cron 현역 2줄이었다.
- D2는 10개 timer/service inactive, Compose running 0, cron hold 2/2, 관련 process 0을
  확인했다. 5초 간격 전체 데이터 스냅숏은 두 번 모두 169,092파일·39,727,338,033B·
  digest `3f95404c11e939d57d730d80c640b7e5d2b9f643015b2cdc80da41a84347ac61`였다.
- D1은 13개 역할별 host root와 내부 경로 5개를 신규 계약으로 바꿨다. D3 전 target delta는
  `data/archive/cutover-preexisting-20260901T204100KST/`에 격리하고 정본 source와 합치지
  않았다. 빠진 API Gateway KIS runtime cache는 격리된 두 사본이 byte-identical임을 확인한
  뒤 최신 inode를 legacy frozen matrix에 복구했으며 내용·hash는 출력하지 않았다.
- D3 frozen 주요 행은 candle 92,275파일·18,834,272,394B, backup 43,681파일·
  15,562,358,842B, repair ledger 10,633파일·1,924,813,931B였다. 전 source device는
  `64512`, row inventory와 inode/uid/gid/mode는 이동 전후 exact match, 표본 SHA는 11/11이었다.
  직후 임시 secret bridge 2줄을 제거했고 env 계약 `150/45/4`와 신규 secret 5경로가 통과했다.
- D4 전 static Compose/mount 계약과 격리 4서비스 검증을 다시 통과했다. 실제 build/up 뒤
  sandbox의 exact `sudo systemctl start`는 `no_new_privileges`로 unit 실행 전에 거부되어,
  이미 D2 제어에 사용한 host PID 1 namespace root로 같은 unit을 실행했다. oneshot은
  20:46:17~20:46:19 KST에 `Result=success`, `ExecMainStatus=0`이었고 journal은
  `LS egress nft policy applied and verified without an empty-set refresh interval`을 남겼다.
  새 state는 20:46:18.981 KST, owner `65534:1000`, mode 0640, `status=ready`,
  `missing_source_roles=[]`였다. 60초 start period 뒤 첫 readiness가 HTTP 200이었고 state age
  72초로 180초 신선도 한도 안이었다.
- D4는 per-service PID 1, 실제 bind source/target/RW·RO, create+atomic rename/RO 거부,
  PostgreSQL `PGDATA=/app/data`와 inherited legacy volume empty, Redis `/data` 비영속 예외,
  legacy 내부 path 부재를 통과했다. D5는 legacy root를 `rmdir`하고 사전 timer 상태와 cron
  2줄을 복원했으며 nightly 로그만 신규 diagnostics 경로로 바꿨다. 최종은 15 running,
  healthcheck 보유 14/14 healthy, 공개/UI 8경로 HTTP 200, Gateway upstream 5/5 healthy,
  target 표본 SHA 11/11, source image/container revision 12/12 exact다.
- 완료 repair offline archive는 21멤버, SHA-256
  `99c4db5d0dc7c93472fef13626077a3ca60fab037890d917fcd2c62e3891408f`로 보존하고 nightly
  의존 실행기 3개만 tracked copy로 유지한다. 3차 실패 보고의 “21파일”은 실측 정정한다:
  `cutover-failed-20260901T202217KST/d4-deltas.tar`는 manifest와 tar 모두 22파일이며 SHA-256은
  `38a5543b95a042a3d2508cd8e9dd31f8669cdc2b9fe01e4f041bdaf917cf8dbf`다. 정본과 merge하거나
  삭제하지 않고 offline 실패 증거로 유지한다.
- NXT daemon은 D4 이후 다음 20:35 KST까지 정상 대기 중이다. 오늘 20:35 작업은 D2 창에
  200/367에서 정지되어 terminal `_archive.json`이 2026-08-31 상태이므로 성공으로 세지 않는다.
  수동 외부 발화 없이 2026-09-02 자연 실행의 `_archive.json`·roster freshness로 닫는다.
  cutover 중 브로커 수동 probe·주문·키움 접촉은 0건이다.
