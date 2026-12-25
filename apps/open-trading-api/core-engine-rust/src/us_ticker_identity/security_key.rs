//! The persisted v1 key grammar. The key records issuance facts, which may
//! differ from the current ticker, exchange or SEC identifiers.

use crate::us_ticker_identity::normalize_symbol;
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct UsSecurityKey(String);

impl UsSecurityKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Tickername encoded in the persisted key grammar (issuance symbol).
    pub(crate) fn symbol(&self) -> Option<String> {
        let rest = self
            .0
            .split_once("__sym-")
            .or_else(|| self.0.split_once("__u-"))?
            .1;
        let encoded = rest.strip_suffix("__g-001")
            .or_else(|| {
                let (encoded, generation) = rest.rsplit_once("__g-")?;
                (generation.len() == 3).then_some(encoded)
            })?;
        dec_symbol(encoded).ok()
    }

    pub fn issue(
        symbol: &str,
        exchange: &str,
        cik: Option<&str>,
        series: Option<&str>,
        class: Option<&str>,
        generation: u16,
    ) -> Result<Self> {
        let encoded = enc_symbol(symbol)?;
        match (cik, series, class) {
            (Some(cik), Some(series), Some(class)) => format!("cik-{cik}__s-{series}__c-{class}"),
            (Some(cik), Some(series), None) => {
                format!("cik-{cik}__s-{series}__u-{encoded}__g-{generation:03}")
            }
            (Some(cik), None, None) => format!("cik-{cik}__sym-{encoded}__g-{generation:03}"),
            (None, None, None) => format!("fb__exch-{exchange}__sym-{encoded}__g-{generation:03}"),
            _ => anyhow::bail!("incomplete SEC fund identity"),
        }
        .parse()
    }
}

impl FromStr for UsSecurityKey {
    type Err = anyhow::Error;

    fn from_str(raw: &str) -> Result<Self> {
        ensure!(
            (8..=96).contains(&raw.len())
                && raw
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                && valid_structure(raw),
            "invalid US security key"
        );
        Ok(Self(raw.into()))
    }
}

impl TryFrom<String> for UsSecurityKey {
    type Error = anyhow::Error;

    fn try_from(raw: String) -> Result<Self> {
        raw.parse()
    }
}

impl From<UsSecurityKey> for String {
    fn from(key: UsSecurityKey) -> Self {
        key.0
    }
}

impl std::fmt::Display for UsSecurityKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub(super) fn digits(raw: &str, count: usize) -> bool {
    raw.len() == count && raw.bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn valid_exchange(exchange: &str) -> bool {
    matches!(exchange, "NAS" | "NYS" | "AMS")
}

fn valid_structure(raw: &str) -> bool {
    if let Some((exchange, tail)) = raw
        .strip_prefix("fb__exch-")
        .and_then(|s| s.split_once("__sym-"))
    {
        return valid_exchange(exchange) && valid_symbol_generation(tail);
    }
    let Some((cik, tail)) = raw.strip_prefix("cik-").and_then(|s| s.split_once("__")) else {
        return false;
    };
    if !digits(cik, 10) {
        return false;
    }
    if let Some(symbol) = tail.strip_prefix("sym-") {
        return valid_symbol_generation(symbol);
    }
    let Some((series, tail)) = tail.strip_prefix("s-S").and_then(|s| s.split_once("__")) else {
        return false;
    };
    digits(series, 9)
        && (tail
            .strip_prefix("c-C")
            .is_some_and(|class| digits(class, 9))
            || tail.strip_prefix("u-").is_some_and(valid_symbol_generation))
}

fn valid_symbol_generation(tail: &str) -> bool {
    tail.rsplit_once("__g-")
        .is_some_and(|(encoded, generation)| digits(generation, 3) && dec_symbol(encoded).is_ok())
}

pub(crate) fn enc_symbol(symbol: &str) -> Result<String> {
    ensure!(
        normalize_symbol(symbol).as_deref() == Some(symbol),
        "symbol must be normalized before encoding"
    );
    Ok(symbol.replace('.', "_d_").replace('-', "_h_"))
}

pub(crate) fn dec_symbol(encoded: &str) -> Result<String> {
    ensure!(
        (1..=48).contains(&encoded.len()),
        "invalid encoded symbol length"
    );
    let decoded = encoded.replace("_d_", ".").replace("_h_", "-");
    ensure!(
        normalize_symbol(&decoded).as_deref() == Some(decoded.as_str())
            && enc_symbol(&decoded)? == encoded,
        "invalid encoded symbol"
    );
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_grammar_and_symbol_round_trip() {
        for raw in [
            "cik-0001432353__s-S000061717__c-C000201123",
            "cik-0001432353__s-S000061717__u-XYLD__g-001",
            "cik-0001500435__sym-GPRO__g-001",
            "cik-0001067983__sym-BRK_d_B__g-001",
            "fb__exch-NAS__sym-A_h___g-001",
        ] {
            assert_eq!(raw.parse::<UsSecurityKey>().unwrap().as_str(), raw);
        }
        assert_eq!(enc_symbol("A-").unwrap(), "A_h_");
        assert_eq!(dec_symbol("A_h_").unwrap(), "A-");
        assert!(dec_symbol("A_x_").is_err());
        assert!(dec_symbol("A_d__d_B").is_err());
        assert!("fb__exch-NAS__sym-A_x___g-001"
            .parse::<UsSecurityKey>()
            .is_err());
        let longest = UsSecurityKey::issue(
            &"-".repeat(16),
            "NAS",
            Some("0001432353"),
            Some("S000061717"),
            None,
            1,
        )
        .unwrap();
        assert_eq!(longest.as_str().len(), 87);
        let same_series = |symbol, generation| {
            UsSecurityKey::issue(
                symbol,
                "NAS",
                Some("0001432353"),
                Some("S000061717"),
                None,
                generation,
            )
            .unwrap()
        };
        assert_ne!(same_series("XYLD", 1), same_series("XYLE", 1));
        assert_ne!(same_series("XYLD", 1), same_series("XYLD", 2));

        for len in [96, 97] {
            let raw = format!("{}{}", longest.as_str(), "0".repeat(len - 87));
            assert!(raw.parse::<UsSecurityKey>().is_err());
        }
    }
}
