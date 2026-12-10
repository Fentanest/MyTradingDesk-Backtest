//! L9 실데이터 규모 성능 측정(§2-1/§3-6). 운영 사본을 넣은 임시 데이터 루트에서만
//! 돌며 기본 실행에서는 건너뛴다(`#[ignore]`).
//!
//! 준비(운영 원본은 읽기만, 사본은 사용자 소유로):
//! ```text
//! mkdir -p /tmp/l9-perf-src
//! sudo cp <data>/shared/us-identity/identity-map.json /tmp/l9-perf-src/
//! sudo cp <data>/shared/catalog/us/symbols.json        /tmp/l9-perf-src/
//! sudo chown -R $USER /tmp/l9-perf-src
//! L9_PERF_SOURCE_DIR=/tmp/l9-perf-src L9_PERF_SAMPLES=8 L9_PERF_ROWS=250 \
//!   cargo test --bin core-engine-rust collect_perf_real_scale -- --ignored --nocapture --test-threads=1
//! ```
//!
//! L S(공급자) 대기는 포함하지 않는다 — 고정 봉을 직접 넘기는 쓰기 경로만 잰다.
use super::*;
use chrono::NaiveDate;
use std::time::Instant;

fn source_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("L9_PERF_SOURCE_DIR").map(std::path::PathBuf::from)
}

fn copy(source: &std::path::Path, dest: &std::path::Path) {
    crate::backfill_util::create_parent(dest).unwrap();
    std::fs::copy(source, dest).unwrap();
}

fn fixed_bars(rows: usize) -> Vec<Candle> {
    (1..=rows)
        .map(|ordinal| {
            let date = NaiveDate::from_yo_opt(2026, ordinal as u32).unwrap();
            let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            let base = 100.0 + ordinal as f64;
            Candle::new(ts, base, base + 1.0, base - 1.0, base + 0.5, 1_000.0)
        })
        .collect()
}

fn proof() -> crate::candle_ingestion::ProviderProof {
    let raw = r#"{"rsp_cd":"00000","g3204OutBlock1":[]}"#;
    crate::candle_ingestion::ProviderProof {
        provider: "ls".into(),
        endpoint_tr: "g3204".into(),
        request_date_start: "20260101".into(),
        request_date_end: "20261231".into(),
        raw_response: raw.into(),
        response_hash: crate::candle_csv::sha(raw.as_bytes()),
        response_at: "2026-12-07T20:05:00-05:00".into(),
        http_status: 200,
        provider_code: "00000".into(),
        ..Default::default()
    }
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[index]
}

#[ignore]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn collect_perf_real_scale() {
    let Some(source) = source_dir() else {
        eprintln!("skip: L9_PERF_SOURCE_DIR 미설정");
        return;
    };
    let map_source = source.join("identity-map.json");
    let catalog_source = source.join("symbols.json");
    assert!(map_source.is_file(), "{}", map_source.display());
    assert!(catalog_source.is_file(), "{}", catalog_source.display());

    let root_dir = crate::test_temp::TestTempDir::new("l9-collect-perf");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1").unwrap();
    copy(
        &map_source,
        &crate::us_ticker_identity::coords::identity_dir(&root).join("identity-map.json"),
    );
    copy(&catalog_source, &manifest_path(&root));
    crate::collection_targets::ensure_migrated(&root).unwrap();

    let started = Instant::now();
    let universe = target_universe(&root).unwrap();
    let planning = started.elapsed();

    let catalog = load_universe(&root);
    let by_symbol: BTreeMap<&str, &UsSymbol> =
        universe.iter().map(|symbol| (symbol.symbol.as_str(), symbol)).collect();
    let mut cik = 0usize;
    let mut fallback = 0usize;
    let mut unresolved = 0usize;
    for symbol in &universe {
        match symbol.security_key.as_deref() {
            Some(key) if key.starts_with("cik-") => cik += 1,
            Some(key) if key.starts_with("fb__") => fallback += 1,
            _ => unresolved += 1,
        }
    }
    let mut mismatches = 0usize;
    if let Ok(map) = crate::us_ticker_identity::IdentityMapStore::new(
        &crate::us_ticker_identity::coords::identity_dir(&root),
    )
    .load()
    {
        for entry in &catalog {
            if let Some(record) = map.records().iter().find(|record| record.symbol == entry.symbol)
            {
                if record.exchange != entry.exchange {
                    mismatches += 1;
                }
            }
        }
    }
    println!(
        "PLAN symbols={} catalog={} cik={cik} fb={fallback} unresolved={unresolved} catalog_vs_identity_exchange_mismatch={mismatches} planning_ms={}",
        universe.len(),
        catalog.len(),
        planning.as_millis()
    );

    let samples: usize = std::env::var("L9_PERF_SAMPLES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8);
    let rows: usize = std::env::var("L9_PERF_ROWS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(250);
    let bars = fixed_bars(rows);

    let mut candidates: Vec<&UsSymbol> = Vec::new();
    // Deterministic spread: one known mapped life, the exchange-mismatch shape,
    // then catalog symbols whose ticker has no identity record.
    for wanted in ["A", "ACCS", "ACA", "ACHV", "ADIL", "AFNXU", "ACLO", "ACLZ"] {
        if let Some(symbol) = by_symbol.get(wanted).copied() {
            candidates.push(symbol);
        }
    }
    for symbol in &universe {
        if candidates.len() >= samples {
            break;
        }
        if symbol.security_key.is_none() && !candidates.iter().any(|seen| seen.symbol == symbol.symbol)
        {
            candidates.push(symbol);
        }
    }
    candidates.truncate(samples);

    let mut times = Vec::new();
    for symbol in candidates {
        let start = Instant::now();
        let result = crate::candle_provenance::scope(async {
            crate::candle_provenance::capture(proof());
            merge_write_for_symbol(&root, "D", symbol, &bars).await
        })
        .await;
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        times.push(elapsed);
        match result {
            Ok(count) => println!(
                "LEG {} key={:?} rows={} ms={elapsed:.1}",
                symbol.symbol, symbol.security_key, count
            ),
            Err(error) => println!(
                "LEG {} key={:?} ERROR ms={elapsed:.1} {error:#}",
                symbol.symbol, symbol.security_key
            ),
        }
    }
    times.sort_by(|left, right| left.total_cmp(right));
    println!(
        "LEG_SUMMARY n={} p50_ms={:.1} p95_ms={:.1} max_ms={:.1}",
        times.len(),
        pct(&times, 0.50),
        pct(&times, 0.95),
        times.last().copied().unwrap_or(0.0)
    );

    let diagnostics = crate::us_ticker_identity::coords::identity_dir(&root)
        .join("exchange-mismatch-diagnostics.json");
    println!(
        "DIAGNOSTICS exists={} bytes={}",
        diagnostics.is_file(),
        std::fs::metadata(&diagnostics).map(|meta| meta.len()).unwrap_or(0)
    );
}
