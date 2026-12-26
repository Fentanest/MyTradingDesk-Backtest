//! Domestic-session contract boundary projection and fixture DTOs shared by
//! WTS and BT. Pure contract reader; no runtime order state.
use anyhow::Context;
use std::sync::OnceLock;

#[allow(dead_code)]
pub(crate) struct DomesticSessionProjection {
    pub(crate) effective_from: String,
    pub(crate) boundaries: std::collections::HashMap<String, i32>,
    pub(crate) legacy_boundaries: std::collections::HashMap<String, i32>,
}

pub(crate) fn domestic_projection() -> &'static DomesticSessionProjection {
    static PROJECTION: OnceLock<DomesticSessionProjection> = OnceLock::new();
    PROJECTION.get_or_init(|| {
        let value: serde_json::Value = serde_json::from_str(include_str!(
            "../../contracts/domestic-session-contract.json"
        ))
        .expect("domestic session contract must parse");
        let boundaries = serde_json::from_value(value["boundaries"].clone())
            .expect("domestic session boundaries must parse");
        let legacy_boundaries = serde_json::from_value(
            value["effective_selector"]["legacy_overrides"]["boundaries"].clone(),
        )
        .expect("legacy domestic session boundaries must parse");
        DomesticSessionProjection {
            effective_from: value["effective_selector"]["rules"][0]["effective_from"]
                .as_str()
                .expect("domestic effective_from")
                .to_owned(),
            boundaries,
            legacy_boundaries,
        }
    })
}

pub(crate) fn boundary(name: &str) -> i32 {
    *domestic_projection()
        .boundaries
        .get(name)
        .unwrap_or_else(|| panic!("missing domestic boundary {name}"))
}

pub(crate) fn effective_windows<I, F>(
    contract: &crate::calendar_contract::Contract,
    entry: &crate::calendar_types::MarketCalendarEntry<I>,
    official_windows: F,
) -> anyhow::Result<Vec<crate::calendar_contract::Window>>
where
    F: FnOnce(
        &crate::calendar_types::MarketCalendarEntry<I>,
        &crate::calendar_contract::Contract,
    ) -> anyhow::Result<Vec<crate::calendar_contract::Window>>,
{
    if entry.is_official_tagged() {
        return official_windows(entry, contract);
    }
    let axis = if entry.market == "us" {
        "us"
    } else {
        &entry.venue
    };
    let defaults = contract.axes.get(axis).context("unknown window axis")?;
    let Some(overrides) = &entry.boundary_overrides else {
        return Ok(defaults.clone());
    };
    overrides
        .windows
        .iter()
        .map(|w| {
            let declared = defaults
                .iter()
                .find(|d| d.code == w.window_code)
                .context("unknown override code")?;
            let offset = declared.start.div_euclid(86400) * 86400;
            let start = crate::calendar_contract::clock_seconds(&w.start)? + offset;
            let end = crate::calendar_contract::clock_seconds(&w.end)? + offset;
            // N1 replacement windows are half-open intervals. An auction's
            // end is its print boundary, just as source_window_ref declares.
            // A one-second interval explicitly represents the point itself.
            let (start, end) = if declared.emission == "SinglePrintAtBoundary" {
                let point = if end - start == 1 { start } else { end };
                (point, point + 1)
            } else {
                (start, end)
            };
            Ok(crate::calendar_contract::Window {
                code: w.window_code.clone(),
                start,
                end,
                emission: declared.emission.clone(),
            })
        })
        .collect()
}

// Preserve typed deserialization of the full contract; order projection fields
// have no runtime consumer.
#[cfg(test)]
#[allow(dead_code)]
pub(crate) mod contract_fixture {
    pub(crate) const DOMESTIC_SESSION_CONTRACT_PATH: &str = "../contracts/domestic-session-contract.json";

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractPhaseWindow {
        pub(crate) phase: String,
        pub(crate) start_boundary: String,
        pub(crate) end_boundary: String,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractVenueWindows {
        pub(crate) krx: Vec<ContractPhaseWindow>,
        pub(crate) nxt: Vec<ContractPhaseWindow>,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractPreOffhoursWindow {
        pub(crate) start_boundary: String,
        pub(crate) end_boundary: String,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractDeskWindow {
        pub(crate) start_boundary: String,
        pub(crate) end_boundary: String,
        pub(crate) regular_open: bool,
        pub(crate) tradeable: bool,
        pub(crate) order_entry_only: bool,
        pub(crate) execution_open: bool,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractProjections {
        pub(crate) venue_phase_windows: ContractVenueWindows,
        pub(crate) krx_pre_offhours_window: ContractPreOffhoursWindow,
        pub(crate) desk_windows: Vec<ContractDeskWindow>,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractOfficialWindows {
        pub(crate) krx: Vec<serde_json::Value>,
        pub(crate) nxt: Vec<serde_json::Value>,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractSelectorRule {
        pub(crate) effective_from: String,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractLegacyOverrides {
        pub(crate) boundaries: std::collections::HashMap<String, i32>,
        pub(crate) krx_phase: ContractPhaseWindow,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct ContractEffectiveSelector {
        pub(crate) rules: Vec<ContractSelectorRule>,
        pub(crate) legacy_overrides: ContractLegacyOverrides,
    }

    #[derive(serde::Deserialize)]
    pub(crate) struct DomesticSessionContract {
        pub(crate) version: u32,
        pub(crate) timezone: String,
        pub(crate) boundaries: std::collections::HashMap<String, i32>,
        pub(crate) effective_selector: ContractEffectiveSelector,
        pub(crate) official_windows: ContractOfficialWindows,
        pub(crate) projections: ContractProjections,
        pub(crate) required_boundary_probes: Vec<String>,
    }

    pub(crate) fn load_domestic_session_contract() -> DomesticSessionContract {
        let raw = std::fs::read_to_string(DOMESTIC_SESSION_CONTRACT_PATH).unwrap_or_else(|error| {
            panic!("국장 계약본을 읽을 수 없다 ({DOMESTIC_SESSION_CONTRACT_PATH}): {error}")
        });
        let contract: DomesticSessionContract =
            serde_json::from_str(&raw).expect("국장 계약본 JSON 파싱 실패");
        assert_eq!(contract.version, 3);
        assert!(!contract.boundaries.is_empty());
        assert!(!contract.official_windows.krx.is_empty());
        assert!(!contract.official_windows.nxt.is_empty());
        assert!(!contract.projections.venue_phase_windows.krx.is_empty());
        assert!(!contract.projections.venue_phase_windows.nxt.is_empty());
        assert!(!contract.projections.desk_windows.is_empty());
        assert!(!contract.required_boundary_probes.is_empty());
        contract
    }

    pub(crate) fn contract_boundary(contract: &DomesticSessionContract, name: &str) -> i32 {
        *contract
            .boundaries
            .get(name)
            .unwrap_or_else(|| panic!("계약 경계 {name:?}가 없다"))
    }
}
