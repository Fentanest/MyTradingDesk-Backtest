//! BT #108: minute `obv` / `*_divergence` / `higher_tf_*` are identical between the
//! full BT history (5,000 bars) and a bounded live window (2,048 bars) cut in the
//! middle of a session. KR (normal + 330-minute delayed-open day) and US (spring
//! DST week, early-close day) lines.
use super::*;
use crate::dsl::{resolve_series_with_context, Operand};
use crate::indicator_context::{IndicatorEvalContext, MarketTimezone};
use chrono::{NaiveDate, TimeZone};
use chrono_tz::{America::New_York, Asia::Seoul};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `(date, open_minute, minutes)` lines in market-local time.
fn build(days: &[(NaiveDate, u32, u32)], tz: chrono_tz::Tz, seed: u64, limit: usize) -> Vec<Candle> {
    let mut rng = Rng(seed);
    let mut price = 100.0;
    let mut out = Vec::new();
    for (date, open, minutes) in days {
        for m in 0..*minutes {
            let at = open + m;
            let local = date.and_hms_opt(at / 60, at % 60, 0).unwrap();
            let ts = tz.from_local_datetime(&local).single().unwrap().timestamp();
            // slow sine + noise gives repeated pivots on every window
            let drift = ((out.len() as f64) / 37.0).sin() * 0.05;
            let open_p = price;
            price = (price + drift + (rng.next() - 0.5) * 0.6).max(1.0);
            let high = open_p.max(price) + rng.next() * 0.1;
            let low = (open_p.min(price) - rng.next() * 0.1).max(0.5);
            out.push(Candle::new(ts, open_p, high, low, price, (100.0 + rng.next() * 900.0).round()));
            if out.len() == limit {
                return out;
            }
        }
    }
    out
}

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn kr_candles() -> Vec<Candle> {
    // 2026-11-19 stands in for the delayed-open day: 10:00-15:30 = 330 minutes.
    let mut days = Vec::new();
    let mut date = d(2026, 11, 2);
    while days.len() < 16 {
        if date.format("%a").to_string() != "Sat" && date.format("%a").to_string() != "Sun" {
            days.push(if date == d(2026, 11, 19) { (date, 600, 330) } else { (date, 540, 390) });
        }
        date = date.succ_opt().unwrap();
    }
    build(&days, Seoul, 7, 5000)
}

fn us_candles(start: NaiveDate, early_close: Option<NaiveDate>) -> Vec<Candle> {
    let mut days = Vec::new();
    let mut date = start;
    while days.len() < 8 {
        if !matches!(date.format("%a").to_string().as_str(), "Sat" | "Sun") {
            let minutes = if Some(date) == early_close { 780 } else { 960 };
            days.push((date, 240, minutes));
        }
        date = date.succ_opt().unwrap();
    }
    build(&days, New_York, 11, 5000)
}

fn window_start(candles: &[Candle], tz: MarketTimezone) -> usize {
    let mut start = candles.len() - 2048;
    // must cut inside a session
    while crate::indicator_context::session_day_key(candles[start - 1].ts, tz)
        != crate::indicator_context::session_day_key(candles[start].ts, tz)
    {
        start += 1;
    }
    start
}

fn series(name: &str, params: &[f64], candles: &[Candle], tz: MarketTimezone, tf: &str) -> Vec<f64> {
    let ctx = IndicatorEvalContext::new(tz, tf);
    resolve_series_with_context(
        &Operand::Indicator { name: name.into(), params: params.to_vec() },
        candles,
        Some(&ctx),
    )
}

const CASES: &[(&str, &[f64])] = &[
    ("obv", &[]),
    ("stochastic_divergence_bull", &[14.0, 3.0, 3.0, 20.0]),
    ("stochastic_divergence_bear", &[14.0, 3.0, 3.0, 20.0]),
    ("rsi_divergence_bull", &[14.0, 3.0, 20.0]),
    ("rsi_divergence_bear", &[14.0, 3.0, 20.0]),
    ("macd_divergence_bull", &[12.0, 26.0, 9.0, 3.0, 20.0]),
    ("macd_divergence_bear", &[12.0, 26.0, 9.0, 3.0, 20.0]),
    ("higher_tf_ema", &[5.0, 20.0]),
    ("higher_tf_ema", &[15.0, 14.0]),
    ("higher_tf_rsi_regime_bull", &[5.0, 14.0, 3.0, 55.0]),
    ("higher_tf_rsi_regime_bear", &[15.0, 14.0, 3.0, 45.0]),
];

fn assert_bit_identical(candles: &[Candle], tz: MarketTimezone, label: &str) {
    assert_eq!(candles.len(), 5000, "{label}");
    let start = window_start(candles, tz);
    let window = &candles[start..];
    let first_boundary = (start..candles.len())
        .find(|&i| {
            crate::indicator_context::session_day_key(candles[i].ts, tz)
                != crate::indicator_context::session_day_key(candles[start].ts, tz)
        })
        .expect("window crosses a session boundary");
    for (name, params) in CASES {
        let full = series(name, params, candles, tz, "1m");
        let part = series(name, params, window, tz, "1m");
        let mut compared = 0;
        let mut positives = 0;
        for (j, value) in part.iter().enumerate() {
            let i = start + j;
            if !value.is_finite() || (*name == "obv" && i < first_boundary) {
                continue;
            }
            assert_eq!(
                value.to_bits(),
                full[i].to_bits(),
                "{label} {name}{params:?} bar {i}: window {value} vs BT {}",
                full[i]
            );
            compared += 1;
            positives += usize::from(*value != 0.0);
        }
        // higher_tf needs ceil(W_htf / per_short_day) full days + a discarded first
        // run inside the 2,048 bars, so fewer bars are comparable there by design.
        let floor = if name.starts_with("higher_tf") { 100 } else { 1000 };
        assert!(compared > floor, "{label} {name}{params:?}: only {compared} bars compared");
        if name.contains("divergence") {
            assert!(positives > 0, "{label} {name}: no signal ever fired");
        }
    }
}

#[test]
fn kr_5000_vs_mid_session_2048_bit_identical() {
    assert_bit_identical(&kr_candles(), MarketTimezone::Kr, "KR");
}

#[test]
fn us_dst_week_5000_vs_mid_session_2048_bit_identical() {
    // DST starts Sunday 2026-03-08.
    assert_bit_identical(&us_candles(d(2026, 3, 4), None), MarketTimezone::Us, "US DST");
}

#[test]
fn us_early_close_5000_vs_mid_session_2048_bit_identical() {
    // Day after Thanksgiving 2026-11-27: 04:00-17:00 ET = 780 minutes.
    assert_bit_identical(&us_candles(d(2026, 11, 24), Some(d(2026, 11, 27))), MarketTimezone::Us, "US early close");
}

#[test]
fn daily_series_inside_a_minute_strategy_keeps_the_daily_definitions() {
    let candles = kr_candles();
    let daily = IndicatorEvalContext::new(MarketTimezone::Kr, "1d");
    assert!(!daily.is_intraday);
    for (name, params) in CASES {
        let legacy = resolve_series_with_context(
            &Operand::Indicator { name: (*name).into(), params: params.to_vec() },
            &candles,
            None,
        );
        let with_daily = resolve_series_with_context(
            &Operand::Indicator { name: (*name).into(), params: params.to_vec() },
            &candles,
            Some(&daily),
        );
        assert_eq!(
            legacy.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            with_daily.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "{name}"
        );
    }
    // and the minute definition really differs from the daily one for obv
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let volume: Vec<f64> = candles.iter().map(|c| c.volume).collect();
    let cumulative = obv(&close, &volume);
    let session = series("obv", &[], &candles, MarketTimezone::Kr, "1m");
    assert_ne!(cumulative[500], session[500]);
    assert_eq!(session[0], 0.0);
    assert_eq!(session[390], 0.0, "second trading day starts at 0");
}

#[test]
fn divergence_window_never_reads_a_later_bar() {
    // Appending bars must not change any earlier minute value (prefix identity).
    let candles = kr_candles();
    for (name, params) in CASES.iter().filter(|(n, _)| n.contains("divergence")) {
        let full = series(name, params, &candles[..3000], MarketTimezone::Kr, "1m");
        let more = series(name, params, &candles[..3500], MarketTimezone::Kr, "1m");
        for i in 0..3000 {
            assert_eq!(full[i].to_bits(), more[i].to_bits(), "{name} bar {i}");
        }
    }
}

#[test]
fn stochastic_percent_d_is_a_direct_window_sum() {
    let candles = kr_candles();
    let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
    let low: Vec<f64> = candles.iter().map(|c| c.low).collect();
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let (k, _) = stoch(&high, &low, &close, 14, 1);
    let direct = stoch_direct_d(&high, &low, &close, 14, 3);
    for i in 20..400 {
        assert_eq!(direct[i].to_bits(), ((k[i - 2] + k[i - 1] + k[i]) / 3.0).to_bits());
    }
}

#[test]
fn higher_tf_window_constants_for_issue_examples() {
    use crate::c1_preparation::requirements::*;
    // group_bars=5/period=20 and group_bars=15/period=14 on 1m lines.
    for (g, p) in [(5u64, 20u64), (15, 14)] {
        // NXT/UN at 1m with g=15 needs 2,160 bars (> MAX_BARS) and is rejected by design,
        // so the KRX and US lines are checked separately here.
        for (b_min, b_max) in [
            (KRX_LINE_MINUTES.0, KRX_LINE_MINUTES.1),
            (US_LINE_MINUTES.0, US_LINE_MINUTES.1),
        ] {
            let per_short_day = b_min / g;
            let need = higher_tf_ema_window(p).div_ceil(per_short_day) * b_max + b_max;
            println!("W_htf(ema {p}) = {} higher bars, line {b_min}/{b_max} g={g}: {need} base bars", higher_tf_ema_window(p));
            assert!(need <= MAX_BARS, "line {b_min}/{b_max} g={g} p={p}: {need}");
        }
    }
}

// ───────── cross-engine golden fixture (Rust BT <-> LEAN generated Python) ─────────
// contracts/fixtures/minute-reproducibility-v1.json holds deterministic KR/US
// minute candles and the sha256 of each minute indicator series (f64 little
// endian bits, NaN canonicalised). `backtester/tests/test_minute_defs.py` checks
// the Python definitions embedded in the LEAN algorithm against the same digests.
// Regenerate with MINUTE_FIXTURE_WRITE=1 only for an intentional definition change.

fn digest(values: &[f64]) -> String {
    let mut bytes = Vec::with_capacity(values.len() * 8);
    for v in values {
        let bits = if v.is_nan() { 0x7ff8_0000_0000_0000u64 } else { v.to_bits() };
        bytes.extend(bits.to_le_bytes());
    }
    crate::candle_csv::sha(&bytes)
}

fn fixture_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../contracts/fixtures/minute-reproducibility-v1.json")
}

#[test]
fn minute_definitions_match_the_cross_engine_golden_fixture() {
    let markets: [(&str, MarketTimezone, Vec<Candle>); 2] = [
        ("kr", MarketTimezone::Kr, kr_candles()[..1250].to_vec()),
        ("us", MarketTimezone::Us, us_candles(d(2026, 3, 4), None)[..1300].to_vec()),
    ];
    let mut doc = serde_json::Map::new();
    for (market, tz, candles) in &markets {
        let cases: Vec<serde_json::Value> = CASES
            .iter()
            .map(|(name, params)| {
                let out = series(name, params, candles, *tz, "1m");
                serde_json::json!({
                    "name": name, "params": params,
                    "sha256": digest(&out),
                    "finite": out.iter().filter(|v| v.is_finite()).count(),
                })
            })
            .collect();
        doc.insert(
            (*market).into(),
            serde_json::json!({
                "ts": candles.iter().map(|c| c.ts).collect::<Vec<_>>(),
                "open": candles.iter().map(|c| c.open).collect::<Vec<_>>(),
                "high": candles.iter().map(|c| c.high).collect::<Vec<_>>(),
                "low": candles.iter().map(|c| c.low).collect::<Vec<_>>(),
                "close": candles.iter().map(|c| c.close).collect::<Vec<_>>(),
                "volume": candles.iter().map(|c| c.volume).collect::<Vec<_>>(),
                "cases": cases,
            }),
        );
    }
    let actual = serde_json::Value::Object(doc);
    if std::env::var("MINUTE_FIXTURE_WRITE").is_ok() {
        std::fs::write(fixture_path(), serde_json::to_vec(&actual).unwrap()).unwrap();
        return;
    }
    let golden: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture_path()).expect("golden fixture")).unwrap();
    assert_eq!(golden, actual, "minute definitions drifted from the cross-engine fixture");
}
