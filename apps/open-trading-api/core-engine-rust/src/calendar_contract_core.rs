//! Shared pure candle-slot calendar contract types and boundary-override validation
//! (0-diff WTS + BT). No filesystem or environment I/O lives in this module.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_MARKET_BYTES: u64 = 53_149_560;
pub const MAX_MARKET_ENTRIES: usize = 61_660;

pub fn hash(bytes: &[u8]) -> String {
    crate::util::sha256_hex(bytes)
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BoundaryWindow {
    pub window_code: String,
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BoundaryOverrides {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suppressed_windows: Vec<String>,
    pub timezone: String,
    // Complete replacement of this date's active windows. Omitted codes are
    // disabled (e.g. NXT premarket on opening day), never normal-window fallback.
    pub windows: Vec<BoundaryWindow>,
    pub candle_slot_contract_sha256: String,
    pub boundary_proof_id: String,
}

#[derive(Clone, Debug)]
pub struct Window {
    pub code: String,
    pub start: i64,
    pub end: i64,
    pub emission: String,
}

#[derive(Clone, Debug)]
pub struct Contract {
    pub sha256: String,
    #[allow(dead_code)]
    pub boundary_proof_write_sha256: String,
    pub boundary_proof_read_sha256: BTreeSet<String>,
    pub axes: BTreeMap<String, Vec<Window>>,
    pub(crate) domestic_effective_from: String,
    pub(crate) legacy_krx_windows: Vec<Window>,
}

impl Contract {
    pub fn validate(
        &self,
        market: &str,
        venue: &str,
        date: &str,
        b: &BoundaryOverrides,
        sources: &[(String, String)],
    ) -> Result<()> {
        if !self
            .boundary_proof_read_sha256
            .contains(&b.candle_slot_contract_sha256)
        {
            bail!("contract_mismatch");
        }
        let axis = match (market, venue) {
            ("kr", "krx") => "krx",
            ("kr", "nxt") => "nxt",
            ("us", "regular") => "us",
            _ => bail!("unsupported boundary axis"),
        };
        let zone = if market == "kr" {
            "Asia/Seoul"
        } else {
            "America/New_York"
        };
        if b.timezone != zone || b.windows.is_empty() {
            bail!("invalid boundary timezone/windows");
        }
        let compact_date = date.replace('-', "");
        let allowed =
            if axis == "krx" && compact_date.as_str() < self.domestic_effective_from.as_str() {
                &self.legacy_krx_windows
            } else {
                &self.axes[axis]
            };
        if b.windows.len() > allowed.len() {
            bail!("too many boundary windows");
        }
        let mut suppressed = BTreeSet::new();
        for code in &b.suppressed_windows {
            if !suppressed.insert(code)
                || !allowed
                    .iter()
                    .any(|w| w.code == *code && w.emission == "None")
                || b.windows.iter().any(|w| w.window_code == *code)
            {
                bail!("invalid suppressed order window");
            }
        }
        let mut codes = BTreeSet::new();
        let mut previous = None;
        for w in &b.windows {
            if !allowed
                .iter()
                .any(|a| a.code == w.window_code && a.emission != "None")
                || !codes.insert(&w.window_code)
            {
                bail!("invalid boundary window code");
            }
            let start = clock_seconds(&w.start)?;
            let end = clock_seconds(&w.end)?;
            if start >= end || previous.is_some_and(|p| start < p) {
                bail!("overlapping or unsorted boundary windows");
            }
            previous = Some(end);
        }
        if sources.is_empty() || sources.iter().any(|(r, h)| r.is_empty() || h.len() != 64) {
            bail!("missing boundary sources");
        }
        if boundary_proof_id(market, venue, date, b, sources) != b.boundary_proof_id {
            bail!("boundary_proof_mismatch");
        }
        Ok(())
    }
}

pub fn clock_seconds(s: &str) -> Result<i64> {
    let p: Vec<_> = s.split(':').collect();
    if p.len() != 3
        || p.iter()
            .any(|p| p.len() != 2 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        bail!("HH:MM:SS required");
    }
    let h: i64 = p[0].parse()?;
    let m: i64 = p[1].parse()?;
    let sec: i64 = p[2].parse()?;
    if h > 24 || m > 59 || sec > 59 || (h == 24 && (m != 0 || sec != 0)) {
        bail!("invalid clock");
    }
    Ok(h * 3600 + m * 60 + sec)
}

pub fn boundary_proof_id(
    market: &str,
    venue: &str,
    date: &str,
    b: &BoundaryOverrides,
    sources: &[(String, String)],
) -> String {
    let mut windows = b.windows.clone();
    windows.sort_by(|a, b| {
        (&a.window_code, &a.start, &a.end).cmp(&(&b.window_code, &b.start, &b.end))
    });
    let mut pairs = sources.to_vec();
    pairs.sort();
    let windows = windows
        .iter()
        .map(|w| format!("{}:{}-{};", w.window_code, w.start, w.end))
        .collect::<String>();
    let pairs = pairs
        .iter()
        .map(|(r, h)| format!("{r}={h};"))
        .collect::<String>();
    let mut suppressed = b.suppressed_windows.clone();
    suppressed.sort();
    let windows = if suppressed.is_empty() {
        windows
    } else {
        format!("{windows}|suppressed:{}", suppressed.join(","))
    };
    hash(
        [
            "boundary-proof",
            if suppressed.is_empty() { "1" } else { "2" },
            market,
            venue,
            date,
            &b.timezone,
            &b.candle_slot_contract_sha256,
            &windows,
            &pairs,
        ]
        .join("\0")
        .as_bytes(),
    )
}
