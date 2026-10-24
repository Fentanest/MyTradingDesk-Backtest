//! Pure shared read contract, also compiled by the standalone historical harness.
use anyhow::{Context, Result};
use std::path::Path;
pub(crate) fn is_trashed(root: &str, market: &str, symbol: &str) -> Result<bool> {
    let symbol = symbol.trim().to_ascii_uppercase();
    anyhow::ensure!(
        matches!(market, "kr" | "us")
            && !symbol.is_empty()
            && symbol.len() <= if market == "kr" { 12 } else { 16 }
            && !symbol.contains("..")
            && symbol
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')),
        "invalid trash identity"
    );
    let p = Path::new(root)
        .join("shared/candle-trash")
        .join(format!("{market}-{symbol}.json"));
    let bytes = match std::fs::read(p) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let r: serde_json::Value = serde_json::from_slice(&bytes).context("trash record malformed")?;
    anyhow::ensure!(
        r["market"] == market && r["symbol"] == symbol,
        "trash identity mismatch"
    );
    match r["state"].as_str() {
        Some("restored") => Ok(false),
        Some("trashed" | "deleting" | "deleted") => Ok(true),
        _ => anyhow::bail!("trash state unavailable"),
    }
}
pub(crate) fn require_visible(
    root: &str,
    asset: &str,
    symbol: &str,
) -> std::result::Result<(), String> {
    let market = match asset {
        "equity_kr" => "kr",
        "equity_us" => "us",
        _ => return Ok(()),
    };
    match is_trashed(root, market, symbol) {
        Ok(false) => Ok(()),
        Ok(true) => Err("휴지통".into()),
        Err(_) => Err("휴지통 확인 불가".into()),
    }
}
