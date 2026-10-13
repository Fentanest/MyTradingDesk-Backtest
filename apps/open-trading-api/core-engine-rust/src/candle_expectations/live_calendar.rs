//! N2 basis-aware live date projection. Calendar rules can authorize a live
//! session but never a Closed official period; those readers keep N1's C gate.
use crate::{calendar_contract::BoundaryOverrides, data_integrity_ledger::CalendarState};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "state")]
pub enum LiveCalendarProjection {
    KnownOpen {
        basis: String,
        date: String,
        proof_id: String,
        boundary_overrides: Option<BoundaryOverrides>,
    },
    KnownClosed {
        basis: String,
        date: String,
        proof_id: String,
    },
    Unknown {
        reason: String,
    },
}

pub fn project_live_calendar(
    root: &str,
    market: &str,
    venue: &str,
    date: &str,
) -> LiveCalendarProjection {
    map_live_entry(crate::calendar_rules::market_live_entry(
        root, market, venue, date,
    ))
}

fn map_live_entry(
    value: anyhow::Result<crate::data_integrity_ledger::MarketCalendarEntry>,
) -> LiveCalendarProjection {
    match value {
        Ok(entry) => match entry.state {
            CalendarState::ConfirmedOpen | CalendarState::RuleProjectedOpen => {
                LiveCalendarProjection::KnownOpen {
                    basis: entry.state.basis().into(),
                    date: entry.date,
                    proof_id: entry.proof.proof_id,
                    boundary_overrides: entry.boundary_overrides,
                }
            }
            CalendarState::ConfirmedClosed | CalendarState::RuleProjectedClosed => {
                LiveCalendarProjection::KnownClosed {
                    basis: entry.state.basis().into(),
                    date: entry.date,
                    proof_id: entry.proof.proof_id,
                }
            }
            CalendarState::Unverified => LiveCalendarProjection::Unknown {
                reason: "calendar_unverified".into(),
            },
        },
        Err(error) => LiveCalendarProjection::Unknown {
            reason: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rule_grade_is_visible_for_both_open_and_closed() {
        let packet: serde_json::Value = serde_json::from_str(include_str!(
            "../../../contracts/fixtures/nxt-calendar/rule-projection-fixture.json"
        ))
        .unwrap();
        for value in packet["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["venue"] == "nxt")
        {
            let entry = serde_json::from_value(value.clone()).unwrap();
            let projected = serde_json::to_value(map_live_entry(Ok(entry))).unwrap();
            assert_eq!(projected["basis"], "rule_projected");
            assert_eq!(
                projected["state"],
                if value["state"] == "rule_projected_open" {
                    "KnownOpen"
                } else {
                    "KnownClosed"
                }
            );
        }
    }
}
