# 운영 잡건 5건 — 작업서 (정본 v1, 2026-09-24, Claude Fable 5.1)

- 모드: `plan-and-implement`(todo 종결 캠페인 §C-6, 사용자 「전부 시작」). 출처: `docs/backlog.md` 9/23 항목(코어 healthcheck·이미지 빌드 게이트·singleflight 불안정·TA 테스트 로그 누수·포트폴리오 스냅샷 부분 수집).
- 기준 소스: main `70de7484`. 제품 동작 변경 없음(OPS-1 은 compose 헬스 판정 시간만, OPS-4 는 테스트만).

## OPS-1 코어 healthcheck `start_period`
- 사실: `docker-compose.yml:76-80` `x-healthcheck-engine`(interval 15s·retries 5·**start_period 10s**). 코어 기동 복구는 약 3분 30초(9/23 배포 실측) → unhealthy 판정 → 의존 서비스(api-gateway·UI 5개)가 `created` 로 남음.
- 작업: `start_period` 를 **300s** 로 올린다(기동 복구 3분 30초 + 여유). 같은 앵커를 쓰는 다른 서비스가 있으면 영향을 표로 적고, 코어만 다르게 해야 하면 코어 전용 앵커를 분리한다. `interval/retries` 는 유지.
- 완료 기준: `docker compose config` 로 렌더된 코어 healthcheck 값 확인(로그), 아키텍처 compose 계약 테스트(`tests/architecture/compose_contracts.py`, `healthcheck_contracts` 류) 통과. 런북 배포 절에 「코어 start_period 300s — 기동 복구 3.5분 실측」 한 줄.

## OPS-2 TradingAgents 테스트가 저장소 경로에 관측 로그를 남김
- 사실: `pytest` 뒤 `apps/tradingagents/data/tradingagents/state/credential-observations.{jsonl,lock}` 생성. `runtime_state.tradingagents_state_dir()` 기본값은 `~/.tradingagents/state`(원문 확인 필요) — 상대 경로가 어디서 오는지 미확정.
- 작업: 원인을 코드에서 확정(어느 테스트/설정이 `data/tradingagents/state` 를 만드는지) → 테스트 conftest 에서 `TRADINGAGENTS_STATE_DIR` 를 `tmp_path` 로 고정(전역 fixture, autouse). 원인이 제품 기본값이면 기본값은 바꾸지 않고 테스트만 고정. `.gitignore` 에 해당 경로가 없으면 추가(2중 방어).
- 완료 기준: `apps/tradingagents` 테스트 전체 실행 뒤 `git status --porcelain apps/tradingagents/data` 가 빈 출력(로그), 새 fixture 테스트 1건.

## OPS-3 이미지 빌드가 검증 게이트에 없음 (문서·게이트 결정)
- 사실: `validate-all --full` 통과 후보가 core Dockerfile 누락으로 빌드 실패(9/21 `32864e35`, 9/23 `b68c9cd0` 수리).
- 결정: **최종 통합 후보 필수 검사에 `bash scripts/deploy-compose.sh --build-only` 를 추가**한다(PROJECT_RULES 「검증 범위·재사용·최종 통합」 필수 검사 목록과 런북·verification-guide 갱신). `validate-all.sh` 에는 넣지 않는다(빌드는 무겁고 배포 스크립트가 이미 revision 계약을 검사).
- 완료 기준: 규칙·런북·가이드 3곳 문구 반영. (문서만 — 배정 기록 대상 아님)

## OPS-4 `ingestion_observability::timeout_singleflight_and_warm_gets_do_not_start_new_reads` 불안정
- 사실: `core-engine-rust/src/ingestion_observability.rs:1787` `workers_started == 1` 단언이 America/New_York 행렬에서 1회 실패, 단독 6회 통과. 100ms 지연·10ms 마감·120ms sleep 의 시간 경쟁.
- 작업: 실시간 sleep 대신 `tokio::time::pause()`+`advance` 또는 워커 시작을 관측하는 명시적 신호(Notify/채널)로 바꿔 부하와 무관하게 만든다. 제품 코드는 테스트 훅이 꼭 필요할 때만 최소로.
- 완료 기준: 해당 테스트 4TZ × 20회 반복(`--test-threads=1` 과 기본 둘 다) 통과 로그, 다른 `ingestion_observability` 테스트 회귀 없음.

## OPS-5 포트폴리오 자동 스냅샷 9/22 부분 수집 (조사 먼저)
- 사실: 키움 complete, KIS `partial/source_unavailable`, LS `partial/partial_valuation`(`COSOQ00201` rsp_cd `02679`), 토스 `partial/partial_valuation`. 원인 미조사.
- 작업: Gemini 조사(스냅샷 코드·로그·브로커 응답 코드 의미) → 원인별 세부 작업 재발주. 이번 작업서에서는 구현하지 않는다.

## 배정 기록
OPS-1·OPS-2·OPS-4 는 착수 전 `route-record`. OPS-3 문서만, OPS-5 조사만.
