//! External harness for an archived calendar_contract.rs.
//!
//! The driver copies this file into an archived crate and adds a temporary bin
//! target. The production reader source remains byte-for-byte archive content.

mod candle_expectations {
    pub fn project_live_calendar(
        _root: &str,
        _market: &str,
        _venue: &str,
        _date: &str,
    ) -> serde_json::Value {
        serde_json::json!({"status": "harness-not-evaluated"})
    }
}

// Archived legacy readiness harness does not evaluate official inputs. The
// C2 native consumer tests exercise that path with real source replay.
mod official_calendar {
    pub fn readiness(_: &std::path::Path) -> serde_json::Value {
        serde_json::json!({"status":"harness-not-evaluated"})
    }
}
mod calendar_contract;

fn main() {
    let expected_status =
        std::env::var("W_F2_EXPECT_NXT_STATUS").expect("W_F2_EXPECT_NXT_STATUS is required");
    let expected_hash = std::env::var("W_F2_EXPECT_CONTRACT_SHA256")
        .expect("W_F2_EXPECT_CONTRACT_SHA256 is required");
    let readiness = calendar_contract::readiness();
    assert_eq!(readiness["status"], "healthy", "{readiness}");
    assert_eq!(
        readiness["candle_slot_contract_sha256"], expected_hash,
        "{readiness}"
    );
    assert_eq!(
        readiness["nxt_calendar"]["status"], expected_status,
        "{readiness}"
    );
    println!("{readiness}");
}
