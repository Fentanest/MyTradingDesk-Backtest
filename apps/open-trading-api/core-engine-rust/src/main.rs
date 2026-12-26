//! Rust Core Trading Engine for KIS Open API.
//! N9-13 exports memory-only cycle aggregates in the existing readiness probe;
//! an extra polling endpoint or metrics-dependent readiness gate was rejected.
//! Startup precedes readers: classify WAL-bearing coordinates and accumulated
//! WAL bytes, then fully verify/recover unresolved transactions. Runtime reads,
//! completion checks and writes never use the startup settlement shortcut.
//! A rejected DATA_ROOT starts liveness only: background bootstrap must not
//! create paths through a link rejected by the owner admission. A valid new
//! namespace still permits unrelated calendar/workspace initialization.
//! Bind failures and any unexpected server return are logged nonzero exits.
//!
//! HTTP API consumed by the Go API gateway:
//!   GET  /health/live
//!   GET  /health/ready
//!   GET  /api/health
//!   GET  /api/market-calendar          — local canonical holiday evidence only
//!   POST /api/strategy/parse           — YAML/JSON body → AST
//!   POST /api/strategy/validate        — YAML/JSON body → validation report
//!   POST /api/backtest/run             — { strategy_id | yaml_content } → { job_id }
//!   POST /api/symbols/collect          — refresh the LS t8436 domestic master
//!   POST /internal/candles/ingestion/control/:action — protected-gateway E-CTL adapter
//!   GET  /internal/candle-ingestion/dq/index-us/:symbol — bounded V1a evidence walk

use std::{
    future::Future,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axum::{
    extract::{Query, State},
    http::Method,
    middleware,
    response::IntoResponse,
    routing::{delete, get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::cors::{Any, CorsLayer};
use tracing::info;

// A 60 s docker stop grace was exhausted by the old unbounded runtime drop.
// Keep these sequential budgets within the Compose stop grace period.
const HTTP_SHUTDOWN_WAIT: Duration = Duration::from_secs(5);
const WRITER_DRAIN_WAIT: Duration = Duration::from_secs(15);
const RUNTIME_SHUTDOWN_WAIT: Duration = Duration::from_secs(5);

mod backfill_util;
mod backtest_api;
mod backtester;
mod benchmark_store;
mod index_year;
mod index_minute_session;
mod c1_preparation;
mod calendar_contract;
mod calendar_contract_core;
mod official_calendar;
mod official_calendar_core;
mod calendar_types;
mod calendar_rules;
#[cfg(test)]
mod calperf_benchmark;
mod basis_change;
mod candle;
mod candle_time;
mod candlestick;
mod collection_targets;
mod screener;
mod provider_bad_rows;
mod candle_trash;
mod candle_cache_budget;
mod candle_csv;
mod candle_authority;
mod candle_audit;
mod boot_recovery_metrics;
mod candle_due;
pub mod candle_expectations;
mod candle_expectations_core;
mod candle_ingestion;
mod candle_ingestion_fetch;
mod candle_integrity;
mod candle_provenance;
mod candle_store;
mod candle_wal;
mod coordinate_retry;
mod data_integrity_ledger;
mod dsl;
mod graph_runtime;
mod file_stamp;
mod ingestion_coordinates;
mod ingestion_observability;
mod ingestion_progress;
// E1's provider-neutral store reader is the only historical read/miss boundary.
// Consumers remain crate-private so the path cannot become an unaudited broker API.
mod generated_intraday_bundle;
mod historical_reader;
mod minute_backing;
mod store_timeframe;
mod http_error;
mod indicator_map;
mod indicator_context;
mod indicators;
mod intraday_adapter;
mod intraday_evidence;
mod intraday_generation;
mod investor_flow_store;
mod ls_coordinator;
mod ls_overseas_chart;
mod ls_overseas_chart_core;
mod ls_rest;
mod ls_rest_parser_core;
mod master;
mod master_parser_core;
mod nasdaq_master;
mod observability;
mod observability_core;
mod intraday_generation_core;
mod series_fetch_core;
mod tail_offsets_core;
mod net_egress;
mod parser;
mod strategy_check;
mod strategy_preview;
mod param_resolution;
mod persistence_coverage;
mod provider_finality;
mod provider_minute_cache;
mod series_fetch;
mod domestic_session_contract;
mod domestic_session;
mod session_evaluation;
mod session_eval_core;
mod state;
mod store_routes;
#[cfg(test)]
mod test_latency;
#[cfg(test)]
mod test_temp;
#[cfg(test)]
mod test_support;
#[cfg(test)]
#[path = "graph_runtime/test_fixtures.rs"]
mod graph_runtime_test_fixtures;
#[cfg(test)]
mod fresh_install_startup_tests;
#[cfg(test)]
mod ingestion_regression_guards_tests;
#[cfg(test)]
mod test_update_gate;
mod strategy;
mod strategy_runtime_types;
mod strategy_runtime_stock;
mod strategy_build;
// 미장 캔들 스토어/적재기 — 국장 `candle_store` 의 KST 전제를 격리한 별도 모듈.
mod session_display_candle;
mod us_candle_store;
// 미장 전종목 명단(KIS NAS/NYS/AMS 마스터) — 국장 `master` 의 미장 대응물.
mod us_master;
// 미장 세션 시간표 정본(ET 기준) — 국장 전용 `session.rs` 와 분리된다.
mod us_session;
mod us_session_core;
mod us_minute_core;
mod session_authority_core;
mod us_session_authority;
// N15-R3-4 freezes the shared F contract before R3-1/2/3/5 wire its consumers.
mod us_chart_lane;
mod us_ticker_identity;
mod us_chart_observation;
mod us_chart_reconcile;
mod util;
// Legacy period work history; transport permission uses normal broker budgets.
mod weekend_period_queue;

#[cfg(test)]
use backtest_api::BacktestRunRequest;
use backtest_api::{
    backtest_cancel, backtest_compare, backtest_delete, backtest_factsheet, backtest_jobs, backtest_result,
    backtest_run, backtest_status,
};
use ls_overseas_chart::ls_overseas_candles;
// 시리즈/캔들 페치 헬퍼는 series_fetch로 이동 — 형제 모듈(backtest_api)이
// 기존 `crate::…` 경로 그대로 쓰도록 crate 루트로 재수출한다.
pub(crate) use series_fetch::{domestic_index_code_for_target, graph_plan_requires_external_series};
use state::EngineState;
use store_routes::{
    candle_backfill_start, candle_backfill_status, candle_update_start, candle_update_status,
    candles_read, historical_candles_read, investor_backfill_start, investor_backfill_status,
    investor_update_start, market_backfill_start, market_backfill_status, market_update_start,
    market_update_status, us_candle_backfill_start, us_candle_backfill_status,
    us_candle_deepen_start, us_candle_update_start, us_candle_update_status, us_master_collect,
    us_nasdaq_parity,
};
use strategy_build::{build_custom_strategy_artifact, strategy_candidates};
mod series_ledger_store;

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--prepare-preroll") {
        if let Err(error) = c1_preparation::preparation::run_cli() {
            eprintln!("preroll preparation failed: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    if args.first().is_some_and(|a| a == "--freeze-calendar-history") {
        let result = if args.len() == 3 {
            official_calendar::import::freeze(std::path::Path::new(&args[1]), std::path::Path::new(&args[2]))
        } else { Err(anyhow::anyhow!("usage: --freeze-calendar-history INPUT_DATA_ROOT NEW_OUTPUT_DIRECTORY")) };
        match result { Ok(n) => println!("frozen {n} official rows"), Err(e) => { eprintln!("{e:#}"); std::process::exit(1); } }
        return;
    }
    if option_env!("CARGO_BIN_NAME") == Some("core-engine-rust")
        && args.first().is_some_and(|a| a == "--us-ticker-cleanup")
    {
        if let Err(error) = us_ticker_identity::migration::run(&args[1..]) {
            eprintln!("TR-1 cleanup failed: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    if option_env!("CARGO_BIN_NAME") == Some("core-engine-rust")
        && args.first().is_some_and(|a| a == "--cleanup-us-index-after-hours")
    {
        if let Err(error) = candle_ingestion::run_us_index_after_hours_cleanup_cli(&args[1..]) {
            eprintln!("D545 US index after-hours cleanup failed: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    if option_env!("CARGO_BIN_NAME") == Some("core-engine-rust")
        && args.first().is_some_and(|a| a == us_ticker_identity::by_id_migration::COMMAND)
    {
        if let Err(error) = us_ticker_identity::by_id_migration::run(&args[1..]) {
            eprintln!("US identity migration failed: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    if option_env!("CARGO_BIN_NAME") == Some("series-ledger-tool") {
        std::process::exit(series_ledger_store::tool::run(std::env::args().skip(1)));
    }
    if option_env!("CARGO_BIN_NAME") == Some("series-ledger-reader") {
        std::process::exit(series_ledger_store::logical_tool::run(
            std::env::args().skip(1),
        ));
    }
    let runtime = tokio::runtime::Runtime::new().expect("core-engine Tokio runtime");
    let exit_code = runtime.block_on(engine_main());
    // Runtime shutdown requests cancellation of background async tasks. Blocking
    // workers get only this bounded opportunity to finish; they are not joined
    // indefinitely after a signal.
    let started = std::time::Instant::now();
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN_WAIT);
    info!(elapsed_ms = started.elapsed().as_millis(), "core-engine runtime shutdown complete");
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}

async fn engine_main() -> i32 {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    // Explicit offline checkpoint command cannot construct a transport/runtime.
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        // Offline projection command deliberately runs before EngineState/client
        // construction. Reader-first rollout can validate and publish without
        // starting candle workers or contacting any broker.
        if args.len() == 2 && args[0] == "--reconcile-market-calendar" {
            match data_integrity_ledger::reconcile_market_calendar(&args[1], chrono::Utc::now()) {
                Ok(ledger) => println!(
                    "{}",
                    json!({"schema_version":ledger.schema_version,"entries":ledger.entries.len()})
                ),
                Err(error) => {
                    tracing::error!("offline calendar reconcile failed: {error}");
                    return 1;
                }
            }
            return 0;
        }

        tracing::error!(
            "unsupported command; expected no arguments for server"
        );
        return 2;
    }

    let started = std::time::Instant::now();
    // As container PID 1 the kernel drops SIGTERM until a handler exists, and
    // WAL recovery below can run for minutes. Register before building state.
    let early_root = state::resolve_data_root();
    let sigterm = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(error) => {
            tracing::error!("core-engine SIGTERM registration failed: {error}");
            candle_store::collection_gate::begin_shutdown(&early_root);
            return finish_writers(&early_root, 1).await;
        }
    };
    let shutdown_root = early_root.clone();
    let stopping = tokio::spawn(async move {
        termination_signal(sigterm).await;
        let started = std::time::Instant::now();
        candle_store::collection_gate::begin_shutdown(&shutdown_root);
        started
    });
    let initial_state = boot_recovery_metrics::Phase::start("state");
    let (engine, ledger_startup) = tokio::task::spawn_blocking(EngineState::new_with_ledger_owner)
        .await
        .expect("engine startup task");
    initial_state.finish(ledger_startup.error.is_none());
    if startup_stop_requested(&stopping, &early_root, &engine.data_root) {
        return finish_writers(&early_root, 0).await;
    }
    let initialization = boot_recovery_metrics::Phase::start("settlement_migration_bootstrap");
    let root_admitted = ledger_startup.owner.is_some();
    let ledger_startup = Arc::new(ledger_startup);
    let state = Arc::new(engine);
    if root_admitted {
        let phase = boot_recovery_metrics::Phase::start("reimport_settlement");
        let result = candle_store::kis_reimport::operator::recover(&state.data_root);
        phase.finish(result.is_ok());
        if let Err(error) = result {
            tracing::error!("reimport settlement recovery failed: {error:#}");
            // Settlement alarms belong to the affected run, not root admission.
        }
    }
    if startup_stop_requested(&stopping, &early_root, &state.data_root) {
        return finish_writers(&early_root, 0).await;
    }
    // PLAN-v0.3 §3.1: the collection-target migration record (kr/us = all) is
    // written before any campaign below can start or resume.
    if root_admitted {
        let phase = boot_recovery_metrics::Phase::start("target_migration");
        let result = collection_targets::ensure_migrated(&state.data_root);
        phase.finish(result.is_ok());
        if let Err(error) = result {
            tracing::error!("collection targets migration failed: {error:#}");
        }
    }
    if startup_stop_requested(&stopping, &early_root, &state.data_root) {
        return finish_writers(&early_root, 0).await;
    }
    if root_admitted {
        let phase = boot_recovery_metrics::Phase::start("series_ledger_empty_init");
        let result = series_ledger_store::initialize_empty_new_store(
            Path::new(&state.data_root),
            chrono::Utc::now(),
            data_integrity_ledger::ReconcileLimits::from_env(),
        );
        phase.finish(result.is_ok());
        match result {
            Ok(true) => tracing::info!("fresh empty data root initialized as physical-v2 ledger"),
            Ok(false) => {}
            // Log only; startup continues. The later runtime write admission
            // decides whether collectors may run.
            Err(error) => tracing::warn!("fresh series ledger initialization failed: {error}"),
        }
    }
    if startup_stop_requested(&stopping, &early_root, &state.data_root) {
        return finish_writers(&early_root, 0).await;
    }
    let ledger_writable = series_ledger_store::runtime_write(&state.data_root).is_ok();
    if root_admitted {
        let phase = boot_recovery_metrics::Phase::start("provider_bad_rows_migration");
        let result = provider_bad_rows::ensure_migrated(&state.data_root);
        phase.finish(result.is_ok());
        if result.is_err() {
            // Bad-row APIs fail closed; unrelated collectors retain fail-isolate.
            tracing::error!("provider bad rows migration unavailable; state remains unknown");
        }
    }
    if startup_stop_requested(&stopping, &early_root, &state.data_root) {
        return finish_writers(&early_root, 0).await;
    }
    // Migrate any legacy venue-less candle store → candle-store/krx/ before reads.
    let phase = boot_recovery_metrics::Phase::start("legacy_layout");
    candle_store::migrate_legacy_layout(&state.data_root);
    phase.finish(true);
    // Daily timestamp normalization already runs on each read/merge. Scanning
    // all historical CSVs here adds no reader protection and delays readiness.
    let data_root = state.data_root.clone();
    if startup_stop_requested(&stopping, &early_root, &data_root) {
        return finish_writers(&data_root, 0).await;
    }
    if ledger_writable {
        let phase = boot_recovery_metrics::Phase::start("ingestion_bootstrap_registration");
        candle_ingestion::bootstrap(state.clone());
        phase.finish(true);
        coordinate_retry::spawn_dispatcher(state.clone());
        // UC-3 W/M/Y 교정 intent 가 주말 창 큐에 남아 있으면 구동기를 다시 띄운다.
        us_chart_reconcile::resume_weekend_intents(&state);
    }
    // Resume an incremental candle update interrupted by deploy/OOM/reboot. Its
    // `_update.json` cursor advances after each coordinate settles (complete or
    // isolated), so this resumes only a process-interrupted campaign. A data gap
    // never pins the cursor; execution_settled and coverage_complete stay separate.
    let update_checkpoint = candle_store::current_update_progress(&state.data_root);
    // BT #131: a running checkpoint whose next scheduled fire already passed is a
    // dead campaign; the scheduler's latest fire takes over instead of resuming it.
    // This MUST finish before spawn_daily_updater: the scheduler reads the same
    // `_update.json`, and converting it while a fire starts would overwrite the new
    // campaign and delete its journals.
    let kst_now = chrono::Utc::now().with_timezone(&util::kst_offset()).naive_local();
    let expired = ledger_writable
        && update_checkpoint.running
        && candle_store::supersede_expired_checkpoint(&state.data_root, kst_now);
    // Keep the candle store fresh: append new bars once a day (CANDLE_UPDATE_AT).
    if ledger_writable {
        let root = state.data_root.clone();
        tokio::task::spawn_blocking(move || {
            candle_store::cleanup_update_journals_at_startup(&root)
        });
        candle_store::spawn_daily_updater(state.clone());
    }
    // 미장 캔들 스토어 적재기 — ET 16:00 증분(끝날 때까지, 창 제한 없음 — NB1) +
    // KST 05:30 야간 딥닝. 코드 기본값은 OFF(US_CANDLE_UPDATE_ENABLED)이고 compose 가
    // 켠다(PLAN-v0.3 NB2).
    if ledger_writable {
        us_candle_store::spawn_daily_updater(state.clone());
        candle_store::basis_reimport::spawn_worker(state.clone());
    }
    // Keep the investor-flow store fresh: post-close t1702 재조회 병합 1회/일
    // (INVESTOR_UPDATE_AT, 기본 16:40 — candle 업데이트와 pace() 예산 공유).
    if root_admitted {
        investor_flow_store::spawn_daily_updater(state.clone());
    }
    // Resume an incremental candle update interrupted by deploy/OOM/reboot (the
    // decision below; `update_checkpoint`/`expired` were settled before the scheduler
    // started).
    if ledger_writable
        && update_checkpoint.running
        && !expired
        && candle_store::collection_gate::paused(&state.data_root)
    {
        info!("candle daily update: collectors paused at boot; deferring resume until collectors resume");
    } else if ledger_writable && update_checkpoint.running && !expired {
        let venues = if update_checkpoint.venues.is_empty() {
            candle_store::default_update_venues()
        } else {
            update_checkpoint.venues.clone()
        };
        let periods = if update_checkpoint.periods.is_empty() {
            candle_store::parse_periods_arg(None)
        } else {
            update_checkpoint.periods.clone()
        };
        let throttle_ms = if update_checkpoint.throttle_ms == 0 {
            250
        } else {
            update_checkpoint.throttle_ms
        };
        if candle_store::spawn_update(state.clone(), venues.clone(), periods.clone(), throttle_ms) {
            info!(
                "candle daily update: resuming interrupted run from checkpoint (venues={venues:?}, periods={periods:?}, throttle_ms={throttle_ms}, next={})",
                update_checkpoint.next_key
            );
        }
    }
    // Auto-resume a deep backfill interrupted by a restart: the on-disk checkpoint
    // still says running=true when the previous container died mid-run (deploy/OOM/
    // reboot) — without this a multi-day run silently halts until someone re-POSTs
    // /api/candles/backfill/start. A normal finish rewrites running=false, so a
    // completed run never auto-starts. Re-spawn with the saved venues/periods/
    // throttle; the shared RUNNING lock prevents a duplicate alongside a manual
    // trigger or the daily updater.
    let checkpoint = candle_store::current_progress(&state.data_root);
    if ledger_writable
        && checkpoint.running
        && candle_store::collection_gate::paused(&state.data_root)
    {
        info!("candle backfill: collectors paused at boot; deferring resume until collectors resume");
    } else if ledger_writable && checkpoint.running {
        let venues = if checkpoint.venues.is_empty() {
            candle_store::parse_venues("krx,nxt")
        } else {
            checkpoint.venues.clone()
        };
        let periods = if checkpoint.periods.is_empty() {
            candle_store::parse_periods_arg(None)
        } else {
            checkpoint.periods.clone()
        };
        let throttle_ms = candle_store::resumed_backfill_throttle_ms(checkpoint.throttle_ms);
        // force=false: boot-resume continues from the checkpoint as before.
        if candle_store::spawn_backfill(
            state.clone(),
            venues.clone(),
            periods.clone(),
            throttle_ms,
            false,
        ) {
            info!(
                "candle backfill: resuming interrupted run from checkpoint (venues={venues:?}, periods={periods:?}, throttle_ms={throttle_ms})"
            );
        }
    }
    // 미장 백필도 같은 규약으로 자동 재개한다. 국장과 달리 이 런은 **12,228종 규모라
    // 며칠 단위**로 도는데, 컨테이너가 배포·OOM·재부팅으로 한 번만 죽어도 사람이
    // 다시 POST 하기 전까지 조용히 멈춰 있었다(그때까지 이 재개 블록이 없었다).
    // 정상 종료는 running=false 를 다시 쓰므로 완료된 run 이 되살아나지는 않는다.
    //
    // 저장된 주기는 재개 범위이고, 현재 수집 정책을 레그마다 적용한다.
    // 분봉 백필 깊이는 `resume_edate` 가 이어받는다.
    // NB2(PLAN-v0.3 §3.3): 미장 수집 대상이 「전체」면(이행 포함) 코어가 D/W/M/Y·분봉
    // 백필 캠페인을 스스로 시작·재개한다. 같은 완료 원장을 이어 받으므로 아래 옛 재개
    // 블록을 대신한다(시작했으면 RUNNING 이 잡혀 아래는 건너뛴다).
    if ledger_writable && us_candle_store::start_target_campaign(state.clone(), "boot") {
        info!("us candle backfill: collection-target campaign started at boot (mode=all)");
    }
    // BT-C3-F1: 목록→전체 전환의 재적재 대기는 재기동·잠금 경합 뒤에도 30초 틱이 이어 간다.
    if ledger_writable {
        collection_targets::spawn_reseed_tick(state.clone());
        us_ticker_identity::sec_sync::spawn_sec_sync(state.clone());
        candle_trash::spawn_maintenance(state.clone());
    }
    let us_checkpoint = us_candle_store::current_progress(&state.data_root);
    if ledger_writable && us_checkpoint.running {
        let mut opts = us_candle_store::BackfillOptions::default();
        if !us_checkpoint.periods.is_empty() {
            opts.periods = us_checkpoint.periods.clone();
        }
        if us_checkpoint.budget_max > 0 {
            opts.max_calls = us_checkpoint.budget_max;
        }
        // force=false: 완료 키는 건너뛰고 미완 키만 `resume_edate` 로 이어받는다.
        let periods = opts.periods.clone();
        let max_calls = opts.max_calls;
        if us_candle_store::spawn_backfill(state.clone(), opts) {
            info!(
                "us candle backfill: resuming interrupted run from checkpoint (periods={periods:?}, max_calls={max_calls})"
            );
        }
    }
    // Daily checkpoint recovery is owned by spawn_daily_updater's 30s loop,
    // ahead of its immediate D retry. Only a standalone period resume stays here.
    let us_update_checkpoint = us_candle_store::current_update_state(&state.data_root);
    if ledger_writable
        && !us_update_checkpoint.running
        && !us_update_checkpoint.resume_pending
        && us_candle_store::period_update_state(&state.data_root).resume_pending
    {
        // 0은 NO_CALL_GUARD다. 크래시 재개라고 새 호출 상한을 발명하면 정상 실행과
        // 재개 실행의 종료 계약이 달라지고, 폐기한 400콜 quota가 되살아난다.
        let max_calls = us_update_checkpoint.budget_max;
        if us_candle_store::spawn_update_with_trigger(
            state.clone(),
            max_calls,
            "period_resume_after_daily",
        ) {
            info!(
                "us candle update: resuming interrupted run from durable cursor '{}' \
                 (previous current='{}', max_calls={max_calls})",
                us_update_checkpoint.cursor, us_update_checkpoint.current
            );
        }
    }
    if root_admitted {
        investor_flow_store::resume_investor_backfill(state.clone());
    }

    let cors = CorsLayer::new()
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_origin(Any)
        .allow_headers(Any);

    initialization.finish(true);
    let routing = boot_recovery_metrics::Phase::start("router");
    let app = Router::new()
        .merge(collection_targets::routes(state.clone()))
        .merge(provider_bad_rows::routes(state.clone()))
        .merge(candle_trash::routes(state.clone()))
        .route("/health/live", get(health_live))
        .route("/health/ready", get(health_ready))
        .route("/api/health", get(health))
        .route("/api/market-calendar", get(market_calendar))
        .route("/metrics", get(metrics))
        .route("/api/strategy/parse", post(parse_strategy))
        .route("/api/strategy/validate", post(validate_strategy))
        .route("/api/strategy/check", post(strategy_check::handler))
        .route("/api/strategy/signal-preview", post(strategy_preview::handler))
        .route("/api/strategy/build", post(build_strategy))
        .route("/api/strategy/preview", post(preview_strategy))
        .route("/api/screener/run", post(screener::run))
        .route("/api/backtest/run", post(backtest_run))
        .route("/api/backtest/jobs", get(backtest_jobs))
        .route("/api/backtest/compare", post(backtest_compare))
        .route("/api/backtest/:job_id/status", get(backtest_status))
        .route("/api/backtest/:job_id/result", get(backtest_result))
        .route(
            "/api/backtest/:job_id/factsheet.pdf",
            get(backtest_factsheet),
        )
        .route("/api/backtest/:job_id/cancel", post(backtest_cancel))
        .route("/api/backtest/:job_id", delete(backtest_delete))
        .route("/api/symbols/collect", post(symbols_collect))
        .route("/api/candles/backfill/start", post(candle_backfill_start))
        .route("/api/candles/backfill/status", get(candle_backfill_status))
        .route("/api/candles/update", post(candle_update_start))
        .route("/api/candles/update/status", get(candle_update_status))
        .route(
            "/api/candles/markets/:market/backfill/start",
            post(market_backfill_start),
        )
        .route(
            "/api/candles/markets/:market/backfill/status",
            get(market_backfill_status),
        )
        .route("/api/candles/markets/:market/update", post(market_update_start))
        .route(
            "/api/candles/markets/:market/update/status",
            get(market_update_status),
        )
        .route(
            "/api/candles/ingestion/status",
            get(candle_ingestion::status_handler),
        )
        .route(
            "/api/candles/ingestion/summary",
            get(ingestion_observability::summary_http_handler),
        )
        .route(
            "/api/candles/ingestion/timeframe-progress",
            get(ingestion_progress::handler),
        )
        .route(
            "/api/candles/ingestion/requests",
            get(ingestion_observability::requests_handler),
        )
        .route(
            "/api/candles/ingestion/coordinates",
            get(ingestion_observability::coordinates_handler),
        )
        .route(
            "/api/candles/ingestion/expected-coordinates",
            get(ingestion_coordinates::handler),
        )
        .route(
            "/api/candles/ingestion/registrations",
            post(candle_ingestion::registration_handler),
        )
        .route(
            "/internal/candles/auxiliary-visibility",
            post(backtest_api::auxiliary_visibility),
        )
        .route(
            "/internal/candles/ingestion/store-misses",
            post(candle_ingestion::store_miss_handler),
        )
        .route(
            "/internal/candles/ingestion/integrity-recollection",
            post(candle_ingestion::integrity_recollection_handler),
        )
        .route("/internal/candles/collectors/status", get(candle_store::collection_gate::get_handler))
        .route("/internal/candles/collectors/:action", post(candle_store::collection_gate::post_handler))
        .route(
            "/internal/candles/ingestion/control/:action",
            post(candle_ingestion::control_handler),
        )
        .route(
            "/internal/candles/ingestion/period-reset/:action",
            post(candle_store::period_reset::operator::post_handler)
                .get(candle_store::period_reset::operator::get_handler),
        )
        .route(
            "/internal/candles/ingestion/reimport/:action",
            post(candle_store::kis_reimport::operator::post_handler)
                .get(candle_store::kis_reimport::operator::get_handler),
        )
        .route(
            "/internal/candles/ingestion/coordinate-retries",
            post(coordinate_retry::post_handler),
        )
        .route(
            "/internal/candles/ingestion/coordinate-retries/:retry_id",
            get(coordinate_retry::get_handler),
        )
        .route(
            "/internal/candle-ingestion/dq/us/:symbol",
            get(candle_ingestion::dq_us_requery_handler),
        )
        .route(
            "/internal/candle-ingestion/dq/kr/:symbol",
            get(candle_ingestion::dq_kr_requery_handler),
        )
        .route(
            "/internal/candle-ingestion/dq/index-us/:symbol",
            get(candle_ingestion::dq_index_us_requery_handler),
        )
        .route(
            "/api/candles/history/:asset/:market/:symbol",
            get(historical_candles_read),
        )
        .route("/api/candles/:code", get(candles_read))
        // 미장 캔들 스토어(candle-store/us/{period}/{SYMBOL}.csv) — 국장 라우트 미러.
        // 읽기 엔드포인트를 따로 두지 않는다: 차트는 기존
        // `/api/ls/overseas/candles/:symbol` 이 스토어를 먼저 읽고 오늘만 LS 를 부른다.
        .route(
            "/api/us-candles/backfill/start",
            post(us_candle_backfill_start),
        )
        .route(
            "/api/us-candles/backfill/status",
            get(us_candle_backfill_status),
        )
        .route("/api/us-candles/update", post(us_candle_update_start))
        .route(
            "/api/us-candles/update/status",
            get(us_candle_update_status),
        )
        .route("/api/us-candles/deepen", post(us_candle_deepen_start))
        // 미장 전종목 명단 — KIS 정적 마스터 3파일(무인증·무유량). 국장
        // `/api/symbols/collect` 미러이며 LS 게이트를 지나지 않는다.
        .route("/api/us-symbols/collect", post(us_master_collect))
        // Official Nasdaq Trader parity audit. This never promotes the current
        // KIS public-master manifest until every parity/LS-subscription gate passes.
        .route("/api/us-symbols/nasdaq-parity", post(us_nasdaq_parity))
        // 투자자 매매동향 스토어(t1702 일별 축적) — candle backfill 라우트 미러.
        .route(
            "/api/investor-flow/backfill/start",
            post(investor_backfill_start),
        )
        .route(
            "/api/investor-flow/backfill/status",
            get(investor_backfill_status),
        )
        .route(
            "/api/investor-flow/update/start",
            post(investor_update_start),
        )
        // 미장(해외주식) 차트 — LS g3203(N분)/g3204(일주월년). 기존 KIS 해외 차트
        // 경로와 **나란히** 추가되는 새 경로다(프론트 전환은 다음 라운드).
        // 게이트웨이가 LS 를 직접 부르면 core-engine 백필과 계정 단위 초당1을
        // 다투므로(gateway ls/client.go 에는 pace 게이트가 없다) 반드시 여기 경유.
        .route("/api/ls/overseas/candles/:symbol", get(ls_overseas_candles))
        .layer(middleware::from_fn(http_error::normalize_http_errors))
        .layer(cors)
        .layer(axum::Extension(ledger_startup.clone()))
        .with_state(state.clone());

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2998);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    routing.finish(true);
    let bind = boot_recovery_metrics::Phase::start("bind_listen");
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(listener) => listener,
        Err(error) => {
            bind.finish(false);
            tracing::error!("core-engine listener bind failed on {addr}: {error}");
            candle_store::collection_gate::begin_shutdown(&data_root);
            return finish_writers(&data_root, 1).await;
        }
    };
    bind.finish(true);
    info!(
        elapsed_ms = started.elapsed().as_millis(),
        "core-engine listening on {addr}"
    );
    // Only initial projection of a store without a checkpoint may scan history,
    // after the socket opens. Its status never gates process-local readiness.
    if root_admitted {
        let warmup_state = state.clone();
        let warmup_owner = ledger_startup.owner.clone();
        tokio::task::spawn_blocking(move || data_integrity_ledger::bootstrap(state));
        provider_bad_rows::spawn_startup_warmup(data_root.clone());
        // Warm ingestion observability and default expected-coordinate caches
        // asynchronously after listen bind so the first post-restart UI read
        // never hits a cold 15s projection timeout without delaying /health/ready.
        tokio::spawn(async move {
            warmup_state
                .candle_ingestion
                .observations
                .warmup(warmup_state.clone())
                .await;
            warmup_state
                .candle_ingestion
                .observations
                .spawn_background_refresh(warmup_state.clone());
            if let Some(owner) = warmup_owner {
                warmup_state
                    .candle_ingestion
                    .expected_coordinates
                    .warmup_defaults(warmup_state.data_root.clone(), owner)
                    .await;
            }
        });
    }
    // Establish the validated calendar generation in the background so the
    // first readiness probe reads metadata instead of replaying history.
    let readiness_root = data_root.clone();
    tokio::task::spawn_blocking(move || {
        let _ = data_integrity_ledger::replay_cache::readiness(&readiness_root);
    });
    let mut http_started = None;
    let outcome = serve_until_shutdown(listener, app, async {
        http_started = Some(stopping.await.expect("termination signal task"));
    }).await;
    let exit_code = outcome.exit_code();
    // Also stop admitted work if the listener fails independently of a signal.
    candle_store::collection_gate::begin_shutdown(&data_root);
    let elapsed_ms = http_started.map_or(0, |started| started.elapsed().as_millis());
    match outcome {
        ServeExit::Graceful => {
            info!(elapsed_ms, "core-engine HTTP connections drained after termination signal");
        }
        ServeExit::Unexpected(result) => {
            tracing::error!(?result, "core-engine HTTP listener terminated unexpectedly");
        }
        ServeExit::DrainTimeout => {
            tracing::error!(elapsed_ms, "core-engine HTTP drain exceeded shutdown deadline");
        }
    }
    finish_writers(&data_root, exit_code).await
}

/// True once SIGTERM/SIGINT was seen during startup. Also latches the gate on
/// the engine's own root key in case it resolves differently from `early_root`.
fn startup_stop_requested(
    stopping: &tokio::task::JoinHandle<std::time::Instant>,
    early_root: &str,
    engine_root: &str,
) -> bool {
    let requested = stopping.is_finished()
        || candle_store::collection_gate::is_shutting_down(early_root)
        || candle_store::collection_gate::is_shutting_down(engine_root);
    if requested {
        candle_store::collection_gate::begin_shutdown(early_root);
        candle_store::collection_gate::begin_shutdown(engine_root);
        info!("core-engine shutdown requested during startup; exiting cleanly");
    }
    requested
}

async fn finish_writers(data_root: &str, exit_code: i32) -> i32 {
    match candle_store::collection_gate::wait_for_writers_drained(data_root, WRITER_DRAIN_WAIT).await {
        Ok(()) => exit_code,
        Err(pending) => {
            tracing::error!(?pending, "core-engine writer drain deadline exceeded");
            1
        }
    }
}

enum ServeExit {
    Graceful,
    Unexpected(std::io::Result<()>),
    DrainTimeout,
}

impl ServeExit {
    fn exit_code(&self) -> i32 {
        match self {
            Self::Graceful => 0,
            Self::Unexpected(_) | Self::DrainTimeout => 1,
        }
    }
}

async fn termination_signal(mut sigterm: tokio::signal::unix::Signal) {
    tokio::select! {
        _ = sigterm.recv() => info!("core-engine received SIGTERM"),
        result = tokio::signal::ctrl_c() => match result {
            Ok(()) => info!("core-engine received SIGINT"),
            Err(error) => {
                tracing::error!("core-engine SIGINT registration failed: {error}; awaiting SIGTERM");
                sigterm.recv().await;
                info!("core-engine received SIGTERM");
            }
        },
    }
}

async fn serve_until_shutdown<F>(
    listener: tokio::net::TcpListener,
    app: Router,
    shutdown: F,
) -> ServeExit
where
    F: Future<Output = ()>,
{
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        let _ = stopped.await;
    });
    finish_server(async move { server.await }, shutdown, stop).await
}

async fn finish_server<S, F>(
    server: S,
    shutdown: F,
    stop: tokio::sync::oneshot::Sender<()>,
) -> ServeExit
where
    S: Future<Output = std::io::Result<()>>,
    F: Future<Output = ()>,
{
    tokio::pin!(server);
    tokio::select! {
        result = &mut server => ServeExit::Unexpected(result),
        () = shutdown => {
            let _ = stop.send(());
            match tokio::time::timeout(HTTP_SHUTDOWN_WAIT, &mut server).await {
                Ok(Ok(())) => ServeExit::Graceful,
                Ok(Err(error)) => ServeExit::Unexpected(Err(error)),
                Err(_) => ServeExit::DrainTimeout,
            }
        }
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;

    #[tokio::test]
    async fn shutdown_future_drains_and_exits_zero() {
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let server = async move {
            stopped.await.unwrap();
            Ok(())
        };
        let (signal, received) = tokio::sync::oneshot::channel();
        signal.send(()).unwrap();
        let outcome = finish_server(server, async move { received.await.unwrap() }, stop).await;
        assert_eq!(outcome.exit_code(), 0);
    }

    #[tokio::test]
    async fn shutdown_waits_for_admitted_wal_and_leaves_no_durable_pause() {
        use crate::candle_store::collection_gate as gate;
        use crate::candle_wal as wal;
        use crate::candle_ingestion::{EndProof, ProviderProof};

        let (_fixture, owner, root) = series_ledger_store::test_empty_physical_store();
        let path = PathBuf::from(&root).join("candle-store/krx/D/005930.csv");
        let coordinate = wal::coordinate(&root, &path).unwrap();
        let bar = crate::candle::Candle::new(1788220800, 100.0, 101.0, 99.0, 100.0, 5.0);
        let raw = r#"{"rsp_cd":"00000","fixture":"local only"}"#;
        let rows = candle_provenance::attribute_with(
            &root, &coordinate, &[bar], "D", vec![ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "t8451".into(),
                request_date_start: "20260901".into(),
                request_date_end: "20260901".into(),
                request_hash: candle_csv::sha(b"shutdown test"),
                raw_response: raw.into(),
                response_hash: candle_csv::sha(raw.as_bytes()),
                response_at: "2026-09-06T00:00:00Z".into(),
                end_proof: Some(EndProof::TrContN),
                ..Default::default()
            }],
        ).unwrap();
        let writer = gate::writer(&root).unwrap();
        let campaign = gate::us_campaign(&root, None).unwrap();
        let (waiting, admitted) = tokio::sync::oneshot::channel();
        let (release, go) = std::sync::mpsc::channel();
        let task = tokio::task::spawn_blocking({
            let root = root.clone();
            let path = path.clone();
            let owner = owner.clone();
            move || {
                let _writer = writer;
                let permit = owner.try_new_write().unwrap();
                let lock = backfill_util::file_lock(&path);
                let _csv = lock.try_lock().unwrap();
                waiting.send(()).unwrap();
                go.recv_timeout(Duration::from_secs(5)).unwrap();
                wal::commit_new(&permit, &root, &path, &rows).unwrap()
            }
        });
        admitted.await.unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let server = async move {
            stopped.await.unwrap();
            Ok(())
        };
        let outcome = finish_server(server, async { gate::begin_shutdown(&root); }, stop).await;
        assert_eq!(outcome.exit_code(), 0);
        assert!(gate::collector(&root).is_err());
        assert!(gate::writer(&root).is_err());
        assert!(matches!(gate::maintenance(&root), Err(e) if e.is::<gate::ShuttingDown>()));
        assert!(gate::us_campaign(&root, None).is_err());
        assert!(gate::enter_named_writer(&root, "calendar_import").is_err());
        assert!(gate::try_enter(&root, "D", 1, 1).is_none());

        let drain = finish_writers(&root, outcome.exit_code());
        tokio::pin!(drain);
        assert!(tokio::time::timeout(Duration::from_millis(25), &mut drain).await.is_err());
        assert!(!task.is_finished());
        release.send(()).unwrap();
        assert_eq!(task.await.unwrap(), 1);
        assert!(tokio::time::timeout(Duration::from_millis(25), &mut drain).await.is_err());
        drop(campaign);
        assert_eq!(tokio::time::timeout(Duration::from_secs(1), drain).await.unwrap(), 0);

        let canonical = candle_csv::read(&path).unwrap();
        assert_eq!(canonical.len(), 1);
        assert_eq!(canonical[0].candle, bar);
        let (tx_id, _) = wal::test_committed_receipt(&root, &coordinate);
        let receipt = wal::wal_path(&root, &coordinate)
            .with_file_name(format!("{tx_id}.settled.json"));
        let receipt = std::fs::read(receipt).unwrap();
        let body: Value = serde_json::from_slice(&receipt).unwrap();
        assert_eq!(body["rows_written"], 1);
        let settlement = wal::normal_row_settlement(&root, &path, &canonical[0].proof_id).unwrap();
        assert_eq!(settlement, Some((tx_id, Some(candle_csv::sha(&receipt)))));
        assert_eq!(owner.recovery_status()["pending_count"], 0);
        assert!(!gate::paused(&root));

        let mut dirs = vec![PathBuf::from(&root)];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    dirs.push(entry.path());
                } else {
                    assert!(!entry.file_name().to_string_lossy().contains(".tmp"), "{:?}", entry.path());
                }
            }
        }
    }

    #[tokio::test]
    async fn unexpected_listener_completion_exits_nonzero() {
        let (stop, _stopped) = tokio::sync::oneshot::channel();
        let outcome = finish_server(async { Ok(()) }, std::future::pending::<()>(), stop).await;
        assert_eq!(outcome.exit_code(), 1);
    }
}

async fn health() -> Json<Value> {
    health_payload("healthy")
}

#[derive(Debug, Deserialize)]
struct MarketCalendarQuery {
    market: String,
    venue: Option<String>,
    date: String,
    timeframe: Option<String>,
}

// Read-only by construction: the query walks the canonical ledger and retained
// local proof files. It never invokes a provider or schedules a refresh.
async fn market_calendar(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<MarketCalendarQuery>,
) -> impl IntoResponse {
    let data_root = state.data_root.clone();
    let now = chrono::Utc::now();
    match tokio::task::spawn_blocking(move || market_calendar_response(&data_root, &query, now)).await {
        Ok(response) => response,
        Err(error) => (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status":"error","reason":"calendar_reader_unavailable","message":error.to_string()})),
        ).into_response(),
    }
}

// The HTTP mapping stays separate from EngineState construction so acceptance
// tests exercise real JSON/status responses without startup or provider effects.
fn market_calendar_response(
    data_root: &str,
    query: &MarketCalendarQuery,
    now: chrono::DateTime<chrono::Utc>,
) -> axum::response::Response {
    if let Some(timeframe) = query.timeframe.as_deref() {
        if !query.market.eq_ignore_ascii_case("kr") || !matches!(timeframe, "W" | "M" | "Y") {
            return (axum::http::StatusCode::BAD_REQUEST,
                Json(json!({"status":"error","reason":"invalid_request: domestic W/M/Y required"}))).into_response();
        }
    }
    match data_integrity_ledger::query_market_calendar(data_root, &query.market, query.venue.as_deref(), &query.date, now) {
        Ok(response) => {
            let mut payload = json!(response);
            if let Some(timeframe) = query.timeframe.as_deref() {
                // Reuse DATEPIN's exact closure/physical-label check; no second calendar.
                let date = chrono::NaiveDate::parse_from_str(&query.date.trim().replace('-', ""), "%Y%m%d")
                    .expect("calendar query already validated date");
                let venue = query.venue.as_deref().unwrap_or_default().trim().to_ascii_lowercase();
                let session = if venue == "nxt" { "NX" } else { "J" };
                let boundary = candle_due::BoundaryPlan::load(data_root, session, &venue, date, now);
                let target = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
                payload["target_period_closed"] = json!(matches!(boundary.decisions.get(timeframe),
                    Some(candle_due::Decision::Due { period, .. }) if period.physical_ts == target));
            }
            (axum::http::StatusCode::OK, Json(payload)).into_response()
        },
        Err(error) if error.to_string().starts_with("invalid_request:") => (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"status":"error","reason":error.to_string()})),
        )
            .into_response(),
        Err(error) => (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status":"error","reason":"calendar_reader_unavailable","message":error.to_string()})),
        )
            .into_response(),
    }
}

// Track 12: readiness remains process-local. Coordinator/context failures are
// enforced at their actual call boundaries and aggregated by API Gateway;
// duplicating those probes here would introduce a startup dependency cycle.
async fn health_live() -> Json<Value> {
    health_payload("live")
}

async fn health_ready(
    axum::Extension(ledger): axum::Extension<Arc<series_ledger_store::Startup>>,
) -> axum::response::Response {
    let mut payload = health_payload("ready").0;
    payload["calendar_reader"] = tokio::task::spawn_blocking(calendar_contract::readiness)
        .await
        .unwrap_or_else(|error| json!({"status":"unavailable","reason":error.to_string()}));
    payload["store_migration"] = json!(data_integrity_ledger::store_migration_status());
    tokio::task::spawn_blocking(move || health_ready_response(payload, &ledger))
        .await
        .expect("series ledger readiness task")
}

fn health_ready_response(
    mut payload: Value,
    ledger: &series_ledger_store::Startup,
) -> axum::response::Response {
    payload["series_ledger"] = ledger.readiness();
    let ready = payload["series_ledger"]["ready"] == true;
    if !ready {
        payload["status"] = json!("not_ready");
    }
    if ready { boot_recovery_metrics::first_ready(); }
    let status = if ready {
        axum::http::StatusCode::OK
    } else {
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(payload)).into_response()
}

fn health_payload(status: &str) -> Json<Value> {
    Json(json!({
        "status": status,
        "service": "core-engine-rust",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn metrics() -> impl IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        observability::render(),
    )
}

#[derive(Deserialize)]
struct YamlBody {
    yaml: Option<String>,
}

async fn parse_strategy(body: String) -> Json<Value> {
    let yaml = extract_yaml(&body);
    match parser::parse_yaml_str(&yaml) {
        Ok(s) => Json(json!({"status": "success", "strategy": s})),
        Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
    }
}

// P5-s: WTS 실행 차단으로 미사용 — 사용자 결정 D9 구조 가지치기 때 제거

// P5-s: WTS 실행 차단으로 미사용 — 사용자 결정 D9 구조 가지치기 때 제거

async fn validate_strategy(body: String) -> Json<Value> {
    let yaml = extract_yaml(&body);
    match validate_strategy_yaml(&yaml) {
        Ok(report) => Json(json!({"status": "success", "report": report})),
        Err(e) => Json(json!({"status": "error", "message": e})),
    }
}

/// Document validation plus the shared risk-policy rules (same source as /api/strategy/check and /api/backtest/run).
fn validate_strategy_yaml(yaml: &str) -> Result<parser::ValidationReport, String> {
    let doc = parser::parse_yaml_str(yaml).map_err(|e| e.to_string())?;
    let mut report = parser::validate(&doc);
    let effective = graph_runtime::risk_policy::EffectiveRiskPolicy::resolve(
        &doc,
        &graph_runtime::risk_policy::JobRiskPolicy::default(),
    );
    if let Err(err) = effective.validate_policy_rules(true) {
        if !report.errors.contains(&err) {
            report.errors.push(err);
        }
        report.valid = report.errors.is_empty();
    }
    Ok(report)
}

fn strategy_preview_raw_cache_key(session: &str, code: &str, timeframe: &str) -> String {
    format!(
        "preview-raw::{}",
        series_fetch::session_candle_cache_key(session, code, timeframe)
    )
}

/// N13-R3d/R3e: the preview's reuse of the shared trading key. Confirmed
/// (daily-or-longer) series are reused only while the physical generation of
/// their proof-bearing load is current (metadata/WAL, no CSV read); untagged,
/// changed or conflicted values are misses. Intraday values carry today's live
/// merge, have no single history generation and keep the previous lookup.
fn preview_shared_candles(
    candles: &candle::CandleStore,
    cache_key: &str,
    daily_or_longer: bool,
) -> Vec<candle::Candle> {
    if daily_or_longer {
        candles
            .get_proven(cache_key)
            .map(|(cached, _)| cached.to_vec())
            .unwrap_or_default()
    } else {
        candles
            .get(cache_key)
            .map(|cached| cached.to_vec())
            .unwrap_or_default()
    }
}

fn cache_strategy_preview_raw(
    candles: &candle::CandleStore,
    session: &str,
    code: &str,
    timeframe: &str,
    stored: Vec<candle::Candle>,
) -> Result<(), candle_cache_budget::CacheBudgetError> {
    candles.put(
        &strategy_preview_raw_cache_key(session, code, timeframe),
        stored,
    )
}

// P5-s: WTS 실행 차단으로 미사용 — 사용자 결정 D9 구조 가지치기 때 제거

#[derive(Debug, Deserialize)]
struct BuildRequest {
    name: String,
    buy_condition: String,
    #[serde(default)]
    sell_condition: Option<String>,
}

async fn build_strategy(Json(req): Json<BuildRequest>) -> Json<Value> {
    match build_custom_strategy_artifact(
        &req.name,
        &req.buy_condition,
        req.sell_condition.as_deref(),
    ) {
        Ok(artifact) => Json(json!({
            "status": "success",
            "message": format!("전략 생성 완료: {}", artifact.file_name),
            "strategy_name": artifact.name,
            "strategy_id": artifact.strategy_id,
            "file_name": artifact.file_name,
            "buy_dsl": artifact.buy_dsl,
            "sell_dsl": artifact.sell_dsl,
            "required_days": artifact.required_days,
            "yaml": artifact.yaml,
        })),
        Err(message) => Json(json!({
            "status": "error",
            "message": format!("전략 생성 실패: {message}"),
        })),
    }
}

async fn preview_strategy(Json(req): Json<BuildRequest>) -> Json<Value> {
    match build_custom_strategy_artifact(
        &req.name,
        &req.buy_condition,
        req.sell_condition.as_deref(),
    ) {
        Ok(artifact) => Json(json!({
            "status": "success",
            "yaml": artifact.yaml,
            "required_days": artifact.required_days,
            "buy_dsl": artifact.buy_dsl,
            "sell_dsl": artifact.sell_dsl,
            "strategy_id": artifact.strategy_id,
        })),
        Err(message) => Json(json!({
            "status": "error",
            "message": message,
        })),
    }
}

async fn symbols_collect(State(state): State<Arc<EngineState>>) -> Json<Value> {
    let path = PathBuf::from(&state.data_root).join("shared/catalog/kr/symbols.json");
    match master::collect_domestic(&path).await {
        Ok(result) => Json(result),
        Err(error) => Json(json!({
            "status": "error", "message": error.to_string(), "kept_existing": true,
        })),
    }
}

fn extract_yaml(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<YamlBody>(body) {
        if let Some(t) = v.yaml {
            return t;
        }
    }
    body.to_string()
}

/// 단조 증가 카운터를 함께 넣어 밀리초/나노초가 겹쳐도 job_id 가 유일하다.
static BACKTEST_JOB_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn new_backtest_job_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let seq = BACKTEST_JOB_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("bt-{nanos}-{seq}")
}

pub(crate) fn load_strategy_doc(
    state: &EngineState,
    id: &str,
) -> anyhow::Result<parser::KisStrategy> {
    if !strategy_build::is_valid_strategy_id(id) {
        anyhow::bail!("invalid strategy_id: {}", id);
    }
    for path in strategy_candidates(&state.data_root, id) {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            return parser::parse_yaml_str(&raw).map_err(|e| anyhow::anyhow!(e.to_string()));
        }
    }
    anyhow::bail!("strategy not found: {}", id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n13_f1_preview_raw_stays_displayable_but_is_typed_unavailable_to_watchbot() {
        let store = candle::CandleStore::new();
        let raw_preview = vec![candle::Candle::new(1, 10.0, 11.0, 9.0, 10.5, 100.0)];

        cache_strategy_preview_raw(&store, "J", "005930", "1d", raw_preview.clone()).unwrap();

        assert_eq!(
            store
                .get(&strategy_preview_raw_cache_key("J", "005930", "1d"))
                .map(|candles| candles.to_vec()),
            Some(raw_preview),
            "preview 전용 키에서는 raw 표시 봉을 계속 읽을 수 있어야 한다"
        );
        assert!(
            store
                .get(&series_fetch::session_candle_cache_key("J", "005930", "1d"))
                .is_none(),
            "raw preview가 proof-bearing 거래 키를 채우면 안 된다"
        );

    }

    fn r3e_preview_state(root: &std::path::Path) -> Arc<EngineState> {
        Arc::new(EngineState {
            candles: candle::CandleStore::new(),
            historical_candles: historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::builder().no_proxy().build().unwrap(),

            ls_auth: None,
            candle_ingestion: Arc::new(
                candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
            ),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: "http://127.0.0.1:9".into(),

            backtest_jobs: backtester::JobStore::new(),

        })
    }

    /// N13-R3e: the preview's shared trading-key hit for a confirmed series
    /// is reused only under a current physical generation; a miss drops to
    /// the existing display-only raw path (exception 8) or the proven loader.
    #[tokio::test]
    async fn n13_f3_r3e_preview_shared_cache_revalidates_generation() {
        let root_dir = crate::test_temp::TestTempDir::new("n13-r3e-preview");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::create_dir_all(root.join("candle-store/krx/D")).unwrap();
        let today = chrono::Utc::now()
            .with_timezone(&util::kst_offset())
            .date_naive();
        let previous = today.pred_opt().unwrap();
        let entries = vec![
            candle_expectations::tests::ordinary("kr", "krx", previous),
            candle_expectations::tests::entry(
                "kr",
                "krx",
                today,
                candle_expectations::CalendarState::ConfirmedClosed,
            ),
        ];
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&json!({
                "schema_version": 2,
                "generated_at": chrono::Utc::now().to_rfc3339(),
                "entries": entries,
            }))
            .unwrap(),
        )
        .unwrap();
        let required = previous.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let first = required - 500 * 86_400;
        let path = root.join("candle-store/krx/D/005930.csv");
        let rows =
            |close: &str| format!("{first},90,90,90,90,10\n{required},{close},130,80,{close},10\n");
        let key = series_fetch::session_candle_cache_key("J", "005930", "1d");
        let raw_key = strategy_preview_raw_cache_key("J", "005930", "1d");
        let seed = |state: &EngineState| {
            let (candles, generation) = series_fetch::fetch_candles_for_session_at_tagged(
                state,
                "005930",
                "1d",
                "J",
                chrono::Utc::now(),
            )
            .unwrap();
            state.candles.put_proven(&key, candles, generation).unwrap();
        };
        std::fs::write(&path, rows("100")).unwrap();
        let state = r3e_preview_state(&root);
        seed(&state);

        assert!(!preview_shared_candles(&state.candles, &key, true).is_empty());
        assert!(state.candles.get(&raw_key).is_none());
        std::fs::write(&path, rows("125.5")).unwrap();
        assert!(preview_shared_candles(&state.candles, &key, true).is_empty());
        assert!(state.candles.get_proven(&key).is_none());
        let state = r3e_preview_state(&root);
        seed(&state);
        let marker = path.with_extension("csv.recovery-conflict");
        std::fs::write(&marker, "isolated").unwrap();
        assert!(preview_shared_candles(&state.candles, &key, true).is_empty());
        assert!(state.candles.get(&raw_key).is_none());
        std::fs::remove_file(&marker).unwrap();
        let state = r3e_preview_state(&root);
        state.candles.put(&key, vec![candle::Candle::new(required, 1.0, 1.0, 1.0, 1.0, 1.0)]).unwrap();
        assert!(preview_shared_candles(&state.candles, &key, true).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn standard_health_payloads_preserve_the_legacy_service_shape() {
        for status in ["live", "ready", "healthy"] {
            let payload = health_payload(status).0;
            assert_eq!(payload["status"], status);
            assert_eq!(payload["service"], "core-engine-rust");
        }
    }

    #[test]
    fn build_custom_strategy_artifact_generates_yaml_only() {
        let artifact = build_custom_strategy_artifact(
            "골든 크로스",
            "ma(5) crosses_above ma(20)",
            Some("ma(5) crosses_below ma(20)"),
        )
        .expect("artifact");
        assert_eq!(artifact.strategy_id, "custom_builder");
        assert!(artifact.yaml.contains("cross_above"));
        assert!(artifact.required_days >= 30);
    }

    #[test]
    fn strategy_candidates_supports_legacy_custom_prefix() {
        let candidates = strategy_candidates("/tmp/data", "custom:mean_reversion");
        let rendered = candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>();
        assert!(rendered
            .iter()
            .any(|path| path.contains("custom_mean_reversion.kis.yaml")));
    }

    #[test]
    fn backtest_run_request_accepts_strategy_id_payloads() {
        let request: BacktestRunRequest = serde_json::from_value(json!({
            "strategy_id": "sma_crossover",
            "symbols": ["005930"],
            "start_date": "2024-01-01",
            "end_date": "2024-12-31",
            "initial_capital": 10000000
        }))
        .expect("preset payload should deserialize");

        assert_eq!(request.strategy_id, "sma_crossover");
        assert!(request.yaml_content.is_empty());
        assert_eq!(request.symbols, vec!["005930"]);
        assert_eq!(request.interval, "1d");
    }

    #[test]
    fn backtest_run_request_accepts_yaml_payloads() {
        let request: BacktestRunRequest = serde_json::from_value(json!({
            "yaml_content": "version: v1",
            "symbols": ["005930"],
            "start_date": "2024-01-01",
            "end_date": "2024-12-31",
            "initial_capital": 10000000
        }))
        .expect("yaml payload should deserialize");

        assert!(request.strategy_id.is_empty());
        assert_eq!(request.yaml_content, "version: v1");
        assert_eq!(request.symbols, vec!["005930"]);
        assert_eq!(request.interval, "1d");
    }

    #[test]
    fn backtest_run_request_accepts_explicit_interval() {
        let request: BacktestRunRequest = serde_json::from_value(json!({
            "strategy_id": "sma_crossover",
            "symbols": ["005930"],
            "start_date": "2024-01-01",
            "end_date": "2024-12-31",
            "interval": "15m",
            "initial_capital": 10000000
        }))
        .expect("interval payload should deserialize");

        assert_eq!(request.interval, "15m");
    }

    #[test]
    fn live_only_builder_and_saved_strategy_shapes() {
        let builder_state = json!({
            "algorithm": {"graph": {
                "entryTrigger": "bar_close",
                "entrypoints": [
                    {"id": "on_bar", "trigger": "bar_close"},
                    {"id": "on_fill", "trigger": "order_fill"}
                ],
                "nodes": [
                    {"id": "on_bar", "kind": "trigger", "data": {"trigger": "bar_close"}},
                    {"id": "on_fill", "kind": "trigger", "data": {"trigger": "order_fill"}}
                ],
                "edges": []
            }}
        });
        let builder_plan =
            graph_runtime::model::build_plan_from_builder_state(&builder_state, &std::collections::BTreeMap::new())
                .expect("builder state")
                .expect("builder graph");
        assert_eq!(graph_runtime::model::live_only_entry_triggers(&builder_plan), vec!["order_fill"]);
        let saved_yaml = r#"
metadata:
  name: "Saved live strategy"
strategy:
  id: saved_live_strategy
  graph:
    entry_trigger: quote_tick
    nodes:
      - id: on_quote
        kind: trigger
        title: Quote
        data: { trigger: quote_tick }
    edges: []
"#;
        let saved = parser::parse_yaml_str(saved_yaml).expect("saved strategy yaml");
        let saved_plan = graph_runtime::model::build_plan_from_strategy(&saved, &std::collections::BTreeMap::new())
            .expect("saved strategy")
            .expect("saved graph");
        assert_eq!(graph_runtime::model::live_only_entry_triggers(&saved_plan), vec!["quote_tick"]);
    }

    /// BT #92: 밀리초가 겹쳐도 job_id 는 유일하다(동시 생성 포함).
    #[test]
    fn bt92_new_backtest_job_ids_are_unique_across_threads() {
        let handles = (0..8)
            .map(|_| std::thread::spawn(|| (0..500).map(|_| new_backtest_job_id()).collect::<Vec<_>>()))
            .collect::<Vec<_>>();
        let mut ids = handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>();
        let total = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), total);
        assert!(ids.iter().all(|id| id.starts_with("bt-")));
    }

    const OVERNIGHT_BASE: &str = "metadata: {name: Example}\nstrategy: {id: example, entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, value: 0}]}}";

    fn overnight_yaml(entry_window: bool, with_force_exit: bool) -> String {
        match (entry_window, with_force_exit) {
            (false, false) => format!("{OVERNIGHT_BASE}\nwatch_bot: {{time_window: {{allow_overnight: false}}}}"),
            (false, true) => format!("{OVERNIGHT_BASE}\nwatch_bot: {{time_window: {{allow_overnight: false, force_exit_at_hhmm: \"15:20\"}}}}"),
            (true, false) => format!("{OVERNIGHT_BASE}\nrisk: {{entry_window: {{enabled: true, allow_overnight: false}}}}"),
            (true, true) => format!("{OVERNIGHT_BASE}\nrisk: {{entry_window: {{enabled: true, allow_overnight: false}}, time_stop: {{enabled: true, force_exit_at_hhmm: \"15:20\"}}}}"),
        }
    }

    /// (validate, check, backtest-prepare) outcome: None = accepted, Some(msg) = rejected.
    fn overnight_three_paths(yaml: &str) -> [Option<String>; 3] {
        let validate = validate_strategy_yaml(yaml).map(|r| (!r.valid).then(|| r.errors.join("; "))).unwrap_or_else(Some);
        let req = strategy_check::CheckRequest::for_test(yaml);
        let checked = strategy_check::check(req);
        let check = if checked["execution"]["status"] == "unsupported" {
            let e = &checked["execution"]["first_error"];
            Some(format!("{} {}", e["code"].as_str().unwrap_or(""), e["message"].as_str().unwrap_or("")))
        } else { None };
        let prepared = strategy_check::document(yaml).and_then(|doc| {
            backtest_api::prepare_risk_strategy(&doc, &Default::default(), "1m", &graph_runtime::risk_policy::JobRiskPolicy::default(), "kr").map(|_| ())
        }).err();
        [validate, check, prepared]
    }

    #[test]
    fn overnight_ban_without_force_exit_rejected_on_all_three_paths() {
        for entry_window in [false, true] {
            for msg in overnight_three_paths(&overnight_yaml(entry_window, false)) {
                let msg = msg.unwrap_or_else(|| panic!("accepted (entry_window={entry_window})"));
                assert!(msg.contains("RISK_POLICY_UNRESOLVED"), "{msg}");
                assert!(msg.contains("force_exit_at_hhmm"), "{msg}");
            }
            for msg in overnight_three_paths(&overnight_yaml(entry_window, true)) {
                assert!(msg.is_none(), "rejected with force exit (entry_window={entry_window}): {msg:?}");
            }
        }
    }

    #[test]
    fn official_templates_pass_validate_strategy_yaml() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../backtester/templates");
        let mut n = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if !path.to_string_lossy().ends_with(".kis.yaml") { continue; }
            let report = validate_strategy_yaml(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert!(report.valid, "{}: {:?}", path.display(), report.errors);
            n += 1;
        }
        assert_eq!(n, 14);
    }
}
