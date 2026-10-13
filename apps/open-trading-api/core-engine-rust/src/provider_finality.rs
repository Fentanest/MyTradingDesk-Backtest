//! N17 provider finality is proof state, separate from display finality.
//!
//! `current_bar_finality` predates provider correction-end evidence and remains a
//! display compatibility field. Consumers that persist or reuse authority must
//! use this closed enum instead. Time-of-day arithmetic never yields `Final`.

use serde::Serialize;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProviderFinality {
    Forming,
    Provisional,
    Final,
    Unknown,
}

impl ProviderFinality {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Forming => "forming",
            Self::Provisional => "provisional",
            Self::Final => "final",
            Self::Unknown => "unknown",
        }
    }
}

/// Current direct provider rows are forming for an open minute and provisional
/// for D/W/M/Y. The existing LS contracts do not prove their correction end, so
/// elapsed wall-clock time cannot promote either family to `Final`.
pub(crate) fn current_provider_finality(exists: bool, minute: bool) -> ProviderFinality {
    if !exists {
        ProviderFinality::Unknown
    } else if minute {
        ProviderFinality::Forming
    } else {
        ProviderFinality::Provisional
    }
}

/// N17 phase B has no checked provider fixture proving a direct W/M/Y seed.
/// Existing direct chart rows remain visible; this object only prevents them (or
/// D/1m/quote volume) from being silently re-labelled as a period seed.
pub(crate) fn period_seed_scope(period: &str) -> Value {
    match period {
        "W" | "M" | "Y" => json!({
            "schema_version": 1,
            "period": period,
            "state": "unsupported_period_seed",
            "reason": "provider_fixture_unavailable",
            "source": Value::Null,
            "provider_finality": ProviderFinality::Unknown.as_str(),
        }),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_never_promotes_provider_rows_to_final() {
        assert_eq!(
            current_provider_finality(false, false),
            ProviderFinality::Unknown
        );
        assert_eq!(
            current_provider_finality(true, true),
            ProviderFinality::Forming
        );
        assert_eq!(
            current_provider_finality(true, false),
            ProviderFinality::Provisional
        );
    }

    #[test]
    fn higher_period_seed_is_explicitly_unsupported_without_fixture() {
        for period in ["W", "M", "Y"] {
            let scope = period_seed_scope(period);
            assert_eq!(scope["state"], "unsupported_period_seed");
            assert_eq!(scope["source"], Value::Null);
            assert_eq!(scope["provider_finality"], "unknown");
        }
        assert!(period_seed_scope("D").is_null());
        assert!(period_seed_scope("1m").is_null());
    }

    #[test]
    fn inherited_n16_enum_is_closed_and_exact() {
        assert_eq!(
            [
                ProviderFinality::Forming,
                ProviderFinality::Provisional,
                ProviderFinality::Final,
                ProviderFinality::Unknown,
            ]
            .map(ProviderFinality::as_str),
            ["forming", "provisional", "final", "unknown"]
        );
    }
}
