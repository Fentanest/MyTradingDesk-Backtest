use std::{
    collections::HashMap,
    fmt::Write,
    sync::{OnceLock, RwLock},
    time::Duration,
};

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct CounterKey {
    origin: String,
    mode: String,
    method: String,
    category: String,
    tr_id: String,
    status_code: String,
    rt_cd: String,
    failure: String,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct HistogramKey {
    origin: String,
    mode: String,
    method: String,
    category: String,
    tr_id: String,
}

#[derive(Debug, Clone)]
struct HistogramValue {
    buckets: Vec<u64>,
    sum: f64,
    count: u64,
}

#[derive(Default)]
struct MetricsStore {
    requests: HashMap<CounterKey, u64>,
    failures: HashMap<CounterKey, u64>,
    durations: HashMap<HistogramKey, HistogramValue>,
    last_observed: Option<i64>,
}

static STORE: OnceLock<RwLock<MetricsStore>> = OnceLock::new();
const DURATION_BUCKETS: [f64; 8] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0];

fn store() -> &'static RwLock<MetricsStore> {
    STORE.get_or_init(|| RwLock::new(MetricsStore::default()))
}

pub fn record_call(
    origin: &str,
    mode: &str,
    method: &str,
    category: &str,
    tr_id: &str,
    status_code: u16,
    rt_cd: Option<&str>,
    duration: Duration,
) {
    let mut guard = store().write().unwrap();
    let key = CounterKey {
        origin: normalize_label(origin, "unclassified"),
        mode: normalize_label(mode, "vps"),
        method: method.trim().to_ascii_uppercase(),
        category: normalize_label(category, "unknown"),
        tr_id: normalize_label(tr_id, "unknown"),
        status_code: status_code.to_string(),
        rt_cd: normalize_label(rt_cd.unwrap_or_default(), "unknown"),
        failure: String::new(),
    };
    *guard.requests.entry(key.clone()).or_insert(0) += 1;
    if status_code >= 400 || key.rt_cd != "0" && key.rt_cd != "unknown" {
        let failure = if status_code >= 400 { "http" } else { "rt_cd" };
        *guard
            .failures
            .entry(CounterKey {
                failure: failure.to_string(),
                ..key.clone()
            })
            .or_insert(0) += 1;
    }
    observe_duration(
        &mut guard,
        key.origin,
        key.mode,
        key.method,
        key.category,
        key.tr_id,
        duration,
    );
}

fn observe_duration(
    store: &mut MetricsStore,
    origin: String,
    mode: String,
    method: String,
    category: String,
    tr_id: String,
    duration: Duration,
) {
    let key = HistogramKey {
        origin,
        mode,
        method,
        category,
        tr_id,
    };
    let histogram = store
        .durations
        .entry(key)
        .or_insert_with(|| HistogramValue {
            buckets: vec![0; DURATION_BUCKETS.len()],
            sum: 0.0,
            count: 0,
        });
    let seconds = duration.as_secs_f64();
    for (index, bucket) in DURATION_BUCKETS.iter().enumerate() {
        if seconds <= *bucket {
            histogram.buckets[index] += 1;
        }
    }
    histogram.sum += seconds;
    histogram.count += 1;
    store.last_observed = Some(chrono::Utc::now().timestamp());
}

pub fn render() -> String {
    let guard = store().read().unwrap();
    let mut out = String::new();

    out.push_str("# HELP open_trading_api_engine_kis_requests_total Total core-engine KIS calls by category, TR, status, and rt_cd.\n");
    out.push_str("# TYPE open_trading_api_engine_kis_requests_total counter\n");
    let mut request_keys = guard.requests.keys().cloned().collect::<Vec<_>>();
    request_keys.sort_by(sort_counter_key);
    for key in request_keys {
        let value = guard.requests.get(&key).copied().unwrap_or_default();
        let _ = writeln!(
            out,
            "open_trading_api_engine_kis_requests_total{{origin=\"{}\",mode=\"{}\",method=\"{}\",category=\"{}\",tr_id=\"{}\",status_code=\"{}\",rt_cd=\"{}\"}} {}",
            key.origin, key.mode, key.method, key.category, key.tr_id, key.status_code, key.rt_cd, value
        );
    }

    out.push_str("# HELP open_trading_api_engine_kis_failures_total Total core-engine KIS failures by category, TR, and failure type.\n");
    out.push_str("# TYPE open_trading_api_engine_kis_failures_total counter\n");
    let mut failure_keys = guard.failures.keys().cloned().collect::<Vec<_>>();
    failure_keys.sort_by(sort_counter_key);
    for key in failure_keys {
        let value = guard.failures.get(&key).copied().unwrap_or_default();
        let _ = writeln!(
            out,
            "open_trading_api_engine_kis_failures_total{{origin=\"{}\",mode=\"{}\",method=\"{}\",category=\"{}\",tr_id=\"{}\",status_code=\"{}\",rt_cd=\"{}\",failure=\"{}\"}} {}",
            key.origin,
            key.mode,
            key.method,
            key.category,
            key.tr_id,
            key.status_code,
            key.rt_cd,
            key.failure,
            value
        );
    }

    out.push_str("# HELP open_trading_api_engine_kis_request_duration_seconds Core-engine KIS call latency by category and TR.\n");
    out.push_str("# TYPE open_trading_api_engine_kis_request_duration_seconds histogram\n");
    let mut histogram_keys = guard.durations.keys().cloned().collect::<Vec<_>>();
    histogram_keys.sort_by(sort_histogram_key);
    for key in histogram_keys {
        let Some(histogram) = guard.durations.get(&key) else {
            continue;
        };
        let mut cumulative = 0_u64;
        for (index, bucket) in DURATION_BUCKETS.iter().enumerate() {
            cumulative += histogram.buckets[index];
            let _ = writeln!(
                out,
                "open_trading_api_engine_kis_request_duration_seconds_bucket{{origin=\"{}\",mode=\"{}\",method=\"{}\",category=\"{}\",tr_id=\"{}\",le=\"{}\"}} {}",
                key.origin,
                key.mode,
                key.method,
                key.category,
                key.tr_id,
                format_bucket(*bucket),
                cumulative
            );
        }
        let _ = writeln!(
            out,
            "open_trading_api_engine_kis_request_duration_seconds_bucket{{origin=\"{}\",mode=\"{}\",method=\"{}\",category=\"{}\",tr_id=\"{}\",le=\"+Inf\"}} {}",
            key.origin, key.mode, key.method, key.category, key.tr_id, histogram.count
        );
        let _ = writeln!(
            out,
            "open_trading_api_engine_kis_request_duration_seconds_sum{{origin=\"{}\",mode=\"{}\",method=\"{}\",category=\"{}\",tr_id=\"{}\"}} {:.6}",
            key.origin, key.mode, key.method, key.category, key.tr_id, histogram.sum
        );
        let _ = writeln!(
            out,
            "open_trading_api_engine_kis_request_duration_seconds_count{{origin=\"{}\",mode=\"{}\",method=\"{}\",category=\"{}\",tr_id=\"{}\"}} {}",
            key.origin, key.mode, key.method, key.category, key.tr_id, histogram.count
        );
    }

    if let Some(timestamp) = guard.last_observed {
        out.push_str("# HELP open_trading_api_engine_kis_last_observed_timestamp_seconds Unix timestamp of the last observed KIS call.\n");
        out.push_str("# TYPE open_trading_api_engine_kis_last_observed_timestamp_seconds gauge\n");
        let _ = writeln!(
            out,
            "open_trading_api_engine_kis_last_observed_timestamp_seconds {}",
            timestamp
        );
    }

    out
}

pub fn infer_category(path: &str) -> &'static str {
    let normalized = path.to_ascii_lowercase();
    if normalized.contains("domestic-stock") {
        "domestic_stock"
    } else if normalized.contains("overseas-stock") {
        "overseas_stock"
    } else if normalized.contains("domestic-futureoption") {
        "domestic_futureoption"
    } else if normalized.contains("overseas-futureoption") {
        "overseas_futureoption"
    } else if normalized.contains("domestic-bond") {
        "domestic_bond"
    } else if normalized.contains("/oauth2/") {
        "auth"
    } else if normalized.contains("/hashkey") {
        "utility"
    } else {
        "unknown"
    }
}

pub fn rt_cd_from_text(text: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|value| {
            value
                .get("rt_cd")
                .and_then(|rt_cd| rt_cd.as_str())
                .map(str::to_string)
        })
}

fn normalize_label(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn format_bucket(bucket: f64) -> String {
    if bucket.fract().abs() <= f64::EPSILON {
        format!("{bucket:.0}")
    } else {
        format!("{bucket}")
    }
}

fn sort_counter_key(left: &CounterKey, right: &CounterKey) -> std::cmp::Ordering {
    left.origin
        .cmp(&right.origin)
        .then_with(|| left.category.cmp(&right.category))
        .then_with(|| left.tr_id.cmp(&right.tr_id))
        .then_with(|| left.method.cmp(&right.method))
        .then_with(|| left.mode.cmp(&right.mode))
        .then_with(|| left.status_code.cmp(&right.status_code))
        .then_with(|| left.rt_cd.cmp(&right.rt_cd))
        .then_with(|| left.failure.cmp(&right.failure))
}

fn sort_histogram_key(left: &HistogramKey, right: &HistogramKey) -> std::cmp::Ordering {
    left.origin
        .cmp(&right.origin)
        .then_with(|| left.category.cmp(&right.category))
        .then_with(|| left.tr_id.cmp(&right.tr_id))
        .then_with(|| left.method.cmp(&right.method))
        .then_with(|| left.mode.cmp(&right.mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendered_kis_metrics_keep_execution_and_market_data_origins_separate() {
        record_call(
            "market_data",
            "prod",
            "GET",
            "domestic_stock",
            "FHKST01010100",
            200,
            Some("0"),
            Duration::from_millis(10),
        );
        record_call(
            "execution",
            "prod",
            "POST",
            "domestic_stock",
            "TTTC0802U",
            200,
            Some("0"),
            Duration::from_millis(10),
        );
        let output = render();
        assert!(output.contains("origin=\"market_data\""));
        assert!(output.contains("origin=\"execution\""));
    }
}
