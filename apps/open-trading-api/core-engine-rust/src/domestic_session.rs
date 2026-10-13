//! 국장 캔들 소비자와 주문 라우팅이 공유하는 계약 경계.

use std::sync::OnceLock;

pub(crate) struct DomesticSessionProjection {
    pub(crate) boundaries: std::collections::HashMap<String, i32>,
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
        DomesticSessionProjection {
            boundaries,
        }
    })
}

pub(crate) fn boundary(name: &str) -> i32 {
    *domestic_projection()
        .boundaries
        .get(name)
        .unwrap_or_else(|| panic!("missing domestic boundary {name}"))
}

/// 그 축(krx|nxt|unified)에서 **하루 첫 체결이 가능한 가장 이른 시각**(자정 기준 분, KST).
///
/// JSON 계약이 국장 세션 시간표의 단일 진실원이므로,
/// 캔들 읽기 경로가 "오늘 봉이 존재할 수 있는 시각인가"를 물을 때도 여기를 본다 —
/// 08:00 같은 숫자를 candle_store 에 다시 적지 않는다.
///
/// - KRX: 장전 시간외 종가 08:30 이 그날 KRX 첫 체결 창이다(session의 krx_phase 참조).
/// - NXT: 프리마켓 08:00.
/// - unified(통합): 두 축 중 이른 쪽 = NXT 프리 08:00. 통합 거래일이 그때 열린다.
pub fn venue_first_trade_minute(venue: &str) -> i32 {
    match venue.trim().to_ascii_lowercase().as_str() {
        "krx" | "j" | "kospi" | "kosdaq" => boundary("krx_opening_auction_open") / 60,
        // nxt / unified / 그 밖(모르면 가장 이른 창으로 — 콜을 건너뛰는 판정이라
        // 보수적인 쪽이 "일단 조회한다"이다).
        _ => boundary("nxt_pre_open") / 60,
    }
}

/// 그 KST 달력일이 **주말**인가. 공휴일은 여기서 판정하지 않는다 —
/// 엔진에 국장 휴장일 집합이 없고, 없는 달력을 지어내면 실제 거래일의 오늘 봉을
/// 통째로 잃는다. 공휴일은 조회 결과(오늘 봉 없음)를 캐시해서 흡수한다.
pub fn is_weekend_kst(date: chrono::NaiveDate) -> bool {
    use chrono::Datelike;
    matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun)
}

// Preserve typed deserialization of the full contract; order projection fields have no runtime consumer.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn venue_first_trade_uses_named_contract_boundaries() {
        let contract = contract_fixture::load_domestic_session_contract();
        assert_eq!(contract.timezone, "Asia/Seoul");
        for name in &contract.required_boundary_probes {
            contract_fixture::contract_boundary(&contract, name);
        }
        assert_eq!(
            venue_first_trade_minute("krx"),
            boundary("krx_opening_auction_open") / 60
        );
        assert_eq!(
            venue_first_trade_minute("nxt"),
            boundary("nxt_pre_open") / 60
        );
        assert_eq!(
            venue_first_trade_minute("unified"),
            boundary("nxt_pre_open") / 60
        );
    }
}
