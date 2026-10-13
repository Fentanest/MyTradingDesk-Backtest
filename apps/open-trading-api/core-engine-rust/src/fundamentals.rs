//! Fundamental data model + parser (개선계획 테마 E §1.5 Layer 1).
//!
//! context-service already collects rich per-symbol fundamentals (EPS, ROE,
//! margins, debt ratios, dividend yield, market cap, …) for both KR (DART) and
//! US (SEC/yfinance) names, but the strategy DSL only saw price/volume. This
//! module normalises a context-service financials payload into a flat
//! `canonical_name -> f64` map the evaluator can read as `fund.*` sources, so a
//! value/quality screen like `fund.per < 15 && fund.roe > 10` becomes authorable.
//!
//! Pure (no I/O): callers fetch the payload (via the gateway/context-service) and
//! hand the JSON here. The parser is alias-tolerant (KR/US field names differ and
//! the payload shape is nested) and normalises ratio fields to **percent** so a
//! user can write `fund.roe > 10` regardless of whether the source reported 0.10
//! or "10%".

use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

use serde_json::Value;

/// Process-level fundamentals cache. Fundamentals change at most quarterly, so a
/// per-symbol entry is reused for the whole KST trading day rather than refetched
/// every watch-bot cycle. Keyed by `"{market}:{symbol}"`.
#[derive(Default)]
pub struct FundamentalsStore {
    inner: RwLock<HashMap<String, CachedFundamentals>>,
}

struct CachedFundamentals {
    date: String,
    values: BTreeMap<String, f64>,
}

impl FundamentalsStore {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(HashMap::new()),
        }
    }

    /// Cached values for `key` iff they were fetched on `date` (KST YYYY-MM-DD).
    pub fn get_fresh(&self, key: &str, date: &str) -> Option<BTreeMap<String, f64>> {
        let guard = self.inner.read().ok()?;
        let entry = guard.get(key)?;
        (entry.date == date).then(|| entry.values.clone())
    }

    pub fn put(&self, key: &str, date: String, values: BTreeMap<String, f64>) {
        if let Ok(mut guard) = self.inner.write() {
            guard.insert(key.to_string(), CachedFundamentals { date, values });
        }
    }
}

/// Canonical fundamental field names exposed to the DSL as `fund.<name>`.
/// `per`/`pbr`/`earnings_yield` may be left unset here and derived at eval time
/// from the current close + per-share values (so the valuation ratio is current,
/// not stale from the data vendor).
const ALIASES: &[(&str, &[&str])] = &[
    // Per-share figures (basis for current-price valuation ratios).
    (
        "eps",
        &[
            "eps",
            "trailingeps",
            "trailing_eps",
            "epstrailingtwelvemonths",
            "주당순이익",
        ],
    ),
    (
        "bps",
        &[
            "bps",
            "bookvaluepershare",
            "book_value_per_share",
            "주당순자산",
        ],
    ),
    ("dps", &["dps", "dividendpershare", "주당배당금"]),
    // Directly-reported valuation ratios (used as-is when present).
    (
        "per",
        &[
            "per",
            "peratio",
            "trailingpe",
            "trailing_pe",
            "priceearningsratio",
        ],
    ),
    ("pbr", &["pbr", "pbratio", "pricetobook", "price_to_book"]),
    (
        "psr",
        &["psr", "pricetosales", "pricetosalestrailing12months"],
    ),
    // Quality / profitability (percent-normalised).
    (
        "roe",
        &[
            "roe",
            "returnonequity",
            "returnonequityttm",
            "자기자본이익률",
        ],
    ),
    ("roa", &["roa", "returnonassets", "returnonassetsttm"]),
    (
        "operating_margin",
        &[
            "operatingmargin",
            "operatingmargins",
            "operatingmarginttm",
            "영업이익률",
        ],
    ),
    (
        "net_margin",
        &["netmargin", "profitmargins", "netprofitmargin", "순이익률"],
    ),
    (
        "gross_margin",
        &["grossmargin", "grossmargins", "grossprofitmargin"],
    ),
    (
        "dividend_yield",
        &[
            "dividendyield",
            "dividend_yield",
            "trailingannualdividendyield",
            "배당수익률",
        ],
    ),
    // Growth (percent-normalised).
    (
        "revenue_yoy",
        &["revenuegrowth", "revenue_yoy", "매출증가율"],
    ),
    ("eps_yoy", &["earningsgrowth", "eps_yoy", "epsgrowth"]),
    // Balance-sheet ratios (left in source units — too ambiguous to rescale).
    (
        "debt_to_equity",
        &["debttoequity", "debt_to_equity", "부채비율"],
    ),
    (
        "current_ratio",
        &["currentratio", "current_ratio", "유동비율"],
    ),
    // Scale / absolute figures.
    (
        "market_cap",
        &[
            "market_cap",
            "marketcap",
            "marketcapitalization",
            "시가총액",
        ],
    ),
    (
        "revenue",
        &["totalrevenue", "revenue", "revenues", "매출액"],
    ),
    (
        "operating_income",
        &["operatingincome", "operatingincomeloss", "영업이익"],
    ),
    (
        "net_income",
        &[
            "netincome",
            "netincometocommon",
            "netincomeloss",
            "당기순이익",
        ],
    ),
    (
        "shares_out",
        &["sharesoutstanding", "shares_outstanding", "상장주식수"],
    ),
];

/// Ratio fields reported as a fraction by some vendors (0.10) and as a percent by
/// others ("10%"). Normalised to percent so DSL thresholds read intuitively.
const PERCENT_FIELDS: &[&str] = &[
    "roe",
    "roa",
    "operating_margin",
    "net_margin",
    "gross_margin",
    "dividend_yield",
    "revenue_yoy",
    "eps_yoy",
];

/// Parse a number out of a JSON scalar that may be a number or a string carrying
/// commas, a percent sign, or currency/unit text.
fn parse_number(value: &Value) -> Option<(f64, bool)> {
    match value {
        Value::Number(n) => n.as_f64().map(|v| (v, false)),
        Value::String(s) => {
            let had_percent = s.contains('%');
            let cleaned: String = s
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
                .collect();
            if cleaned.is_empty() {
                return None;
            }
            cleaned.parse::<f64>().ok().map(|v| (v, had_percent))
        }
        _ => None,
    }
}

fn normalize(field: &str, raw: f64, had_percent: bool) -> f64 {
    if PERCENT_FIELDS.contains(&field) && !had_percent && raw.abs() <= 1.0 && raw != 0.0 {
        // Looks like a fraction (0.10) → percent (10.0).
        raw * 100.0
    } else {
        raw
    }
}

/// Recursively collect canonical fundamentals from a (possibly nested) payload.
/// First occurrence of an alias wins, so top-level/explicit fields take priority
/// over ones buried deeper. Returns canonical_name -> value (ratios in percent).
pub fn parse_fundamentals(payload: &Value) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    collect(payload, &mut out);
    out
}

fn collect(value: &Value, out: &mut BTreeMap<String, f64>) {
    match value {
        Value::Object(map) => {
            // Shallow-first: set canonicals from this level's own scalar fields
            // before recursing, so an explicit top-level field wins over one
            // buried in a nested object (depth priority, not key-name order).
            for (key, child) in map {
                if let Some(canonical) = canonical_for(&key.to_ascii_lowercase()) {
                    if !out.contains_key(canonical) {
                        if let Some((raw, had_percent)) = parse_number(child) {
                            if raw.is_finite() {
                                out.insert(
                                    canonical.to_string(),
                                    normalize(canonical, raw, had_percent),
                                );
                            }
                        }
                    }
                }
            }
            // context-service panels present many figures as label/value rows
            // (`{"label": "ROE", "current_value": "12.5", "value": "..."}`) rather
            // than `{roe: 12.5}`. Map the label through the same alias table,
            // preferring the most recent (`current_value`) column.
            if let Some(Value::String(label)) = map.get("label") {
                if let Some(canonical) = canonical_for(&label.to_ascii_lowercase()) {
                    if !out.contains_key(canonical) {
                        let cell = map
                            .get("current_value")
                            .or_else(|| map.get("value"))
                            .or_else(|| map.get("latest_value"));
                        if let Some((raw, had_percent)) = cell.and_then(parse_number) {
                            if raw.is_finite() {
                                out.insert(
                                    canonical.to_string(),
                                    normalize(canonical, raw, had_percent),
                                );
                            }
                        }
                    }
                }
            }
            for child in map.values() {
                collect(child, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect(item, out);
            }
        }
        _ => {}
    }
}

fn canonical_for(key_lc: &str) -> Option<&'static str> {
    ALIASES
        .iter()
        .find_map(|(canonical, aliases)| aliases.contains(&key_lc).then_some(*canonical))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_us_style_fractions_to_percent() {
        let payload = json!({
            "trailingEps": 5.2,
            "returnOnEquity": 0.183,      // fraction → 18.3%
            "profitMargins": 0.21,        // → net_margin 21%
            "debtToEquity": 45.0,         // left as-is
            "dividendYield": 0.012,       // → 1.2%
            "marketCap": 1_200_000_000.0
        });
        let f = parse_fundamentals(&payload);
        assert_eq!(f.get("eps"), Some(&5.2));
        assert!((f["roe"] - 18.3).abs() < 1e-6);
        assert!((f["net_margin"] - 21.0).abs() < 1e-6);
        assert_eq!(f.get("debt_to_equity"), Some(&45.0));
        assert!((f["dividend_yield"] - 1.2).abs() < 1e-6);
        assert_eq!(f.get("market_cap"), Some(&1_200_000_000.0));
    }

    #[test]
    fn parses_percent_strings_and_commas_without_double_scaling() {
        let payload = json!({
            "ReturnOnEquityTTM": "12.5%",   // already percent
            "OperatingMarginTTM": "8.0%",
            "totalRevenue": "1,234,567",
            "per": "11.4"
        });
        let f = parse_fundamentals(&payload);
        assert!((f["roe"] - 12.5).abs() < 1e-6);
        assert!((f["operating_margin"] - 8.0).abs() < 1e-6);
        assert_eq!(f.get("revenue"), Some(&1_234_567.0));
        assert!((f["per"] - 11.4).abs() < 1e-6);
    }

    #[test]
    fn parses_korean_aliases_and_nested_objects() {
        let payload = json!({
            "company": {
                "주당순이익": "8,100",
                "자기자본이익률": "9.4%",
                "부채비율": "38.2"
            },
            "valuation": { "PBR": 1.1 }
        });
        let f = parse_fundamentals(&payload);
        assert_eq!(f.get("eps"), Some(&8100.0));
        assert!((f["roe"] - 9.4).abs() < 1e-6);
        assert_eq!(f.get("debt_to_equity"), Some(&38.2));
        assert!((f["pbr"] - 1.1).abs() < 1e-6);
    }

    #[test]
    fn parses_label_value_rows_from_context_panels() {
        // context-service panel shape: metrics/statement rows with label + columns.
        let payload = json!({
            "panels": {
                "financials": {
                    "meta": {
                        "metrics": [
                            { "label": "ROE", "current_value": "11.0%", "previous_value": "9.0%" },
                            { "label": "Revenue", "current_value": "26000000000" },
                            { "label": "부채비율", "current_value": "38.0" }
                        ]
                    }
                }
            }
        });
        let f = parse_fundamentals(&payload);
        assert!((f["roe"] - 11.0).abs() < 1e-6);
        assert_eq!(f.get("revenue"), Some(&26_000_000_000.0));
        assert_eq!(f.get("debt_to_equity"), Some(&38.0));
    }

    #[test]
    fn first_occurrence_wins_and_non_numbers_skipped() {
        let payload = json!({
            "per": 10.0,
            "nested": { "peRatio": 99.0 },  // ignored, per already set
            "eps": "n/a"                      // unparseable → absent
        });
        let f = parse_fundamentals(&payload);
        assert_eq!(f.get("per"), Some(&10.0));
        assert_eq!(f.get("eps"), None);
    }
}
