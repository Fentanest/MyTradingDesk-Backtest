//! N17 cache deadlines belong to acquisition, never insertion or response time.
//! N16-D1 must retain this fence when replacing the minute cache. Provider facts,
//! source rows and calendar generations are immutable; expiry is not a failure
//! or proof of no trades. A new timetable or stale-cache tier was rejected.
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug)]
pub(crate) struct TodayLegAuthority {
    pub acquired_at: DateTime<Utc>,
    pub expires_at: SystemTime,
}
impl TodayLegAuthority {
    pub fn new(acquired_at: DateTime<Utc>, ttl: Duration) -> Self {
        let date = acquired_at
            .with_timezone(&chrono_tz::Asia::Seoul)
            .date_naive();
        let midnight = crate::candle_time::kst_naive_to_epoch(
            date.succ_opt()
                .expect("supported KR date")
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        let day_end = SystemTime::from(DateTime::from_timestamp(midnight, 0).expect("KR midnight"));
        Self {
            acquired_at,
            expires_at: (SystemTime::from(acquired_at) + ttl).min(day_end),
        }
    }
    /// Runs after optional generation validation, at the actual response boundary.
    pub fn finish(self, payload: &mut Value) {
        debug_assert!(SystemTime::from(self.acquired_at) <= self.expires_at);
        let response_now = now();
        // Existing retry timing may be earlier than source authority expiry.
        // Preserve that client scheduling bound without relabelling fresh
        // no-row/provider failure as expired (and disabling its independent seed).
        let cooldown_deadline = payload["provider_retry_after"]
            .as_str()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .map(SystemTime::from);
        let retry_deadline = cooldown_deadline.unwrap_or_else(|| {
            let normal = payload["retry_at"]
                .as_str()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(SystemTime::from)
                .map_or(self.expires_at, |retry| retry.min(self.expires_at));
            payload["provider_prefix_retry_after"]
                .as_str()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(SystemTime::from)
                .map_or(normal, |retry| retry.min(normal))
        });
        let deadline: DateTime<Utc> = retry_deadline.into();
        payload["retry_at"] = json!(deadline.to_rfc3339());
        payload["client_ttl_sec"] = json!(retry_deadline
            .min(self.expires_at)
            .duration_since(response_now)
            .map(|d| d.as_secs())
            .unwrap_or(0));
        if response_now < self.expires_at {
            return;
        }
        payload["client_ttl_sec"] = json!(0);
        payload["stale"] = json!(true);
        payload["stale_reason"] = json!("cache_authority_expired");
        payload["current_bar_state"] = json!("missing_retryable");
        payload["current_bar_ts"] = Value::Null;
        if payload["mode"] == "today" {
            payload["expected_bucket"] = Value::Null;
            payload["day_final"] = json!(false);
            let any = payload["candles"].as_array().is_some_and(|r| !r.is_empty());
            payload["coverage_status"] = json!(if any { "partial" } else { "unavailable" });
            if payload["window_status"] != "fetch_failed" {
                payload["window_status"] = json!(if any { "partial" } else { "no_data" });
            }
        } else {
            payload["expected_bucket"] = json!("");
            payload["current_bar_source"] = json!("");
            payload["current_bar_finality"] = Value::Null;
            payload["current_bar_capture_coverage"] = Value::Null;
        }
        crate::intraday_adapter::unavailable(payload, "cache_authority_expired");
    }
}

pub(crate) fn now() -> SystemTime {
    #[cfg(test)]
    if let Some(value) = TEST_CLOCK.with(|c| c.borrow().clone()) {
        return *value.lock().unwrap();
    }
    SystemTime::now()
}
pub(crate) fn utc_now() -> DateTime<Utc> {
    now().into()
}
#[cfg(test)]
thread_local! {static TEST_CLOCK: std::cell::RefCell<Option<std::sync::Arc<std::sync::Mutex<SystemTime>>>>=const {std::cell::RefCell::new(None)};}
/// BT #126: handle for carrying this thread's test clock onto a blocking worker.
#[cfg(test)]
pub(crate) fn current_test_clock() -> Option<std::sync::Arc<std::sync::Mutex<SystemTime>>> {
    TEST_CLOCK.with(|c| c.borrow().clone())
}
#[cfg(test)]
pub(crate) struct TestClock(std::sync::Arc<std::sync::Mutex<SystemTime>>);
#[cfg(test)]
impl TestClock {
    pub fn at(at: DateTime<Utc>) -> Self {
        let v = std::sync::Arc::new(std::sync::Mutex::new(at.into()));
        TEST_CLOCK.with(|c| {
            assert!(c.borrow().is_none());
            *c.borrow_mut() = Some(v.clone())
        });
        Self(v)
    }
    pub fn shared(&self) -> std::sync::Arc<std::sync::Mutex<SystemTime>> {
        self.0.clone()
    }
    pub fn attach(value: std::sync::Arc<std::sync::Mutex<SystemTime>>) -> Self {
        TEST_CLOCK.with(|c| {
            assert!(c.borrow().is_none());
            *c.borrow_mut() = Some(value.clone());
        });
        Self(value)
    }
    pub fn advance(&self, duration: Duration) {
        *self.0.lock().unwrap() += duration;
    }
}
#[cfg(test)]
impl Drop for TestClock {
    fn drop(&mut self) {
        TEST_CLOCK.with(|c| *c.borrow_mut() = None);
    }
}

#[cfg(test)]
pub(crate) fn test_advance(duration: Duration) {
    TEST_CLOCK.with(|c| {
        let value = c.borrow().as_ref().unwrap().clone();
        *value.lock().unwrap() += duration;
    });
}

#[cfg(test)]
#[test]
fn n15_e_cooldown_retry_deadline_overrides_authority_without_delaying_tail() {
    let at = DateTime::parse_from_rfc3339("2026-09-04T02:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let clock = TestClock::at(at);
    for seconds in [5, 60] {
        let retry = (at + chrono::Duration::seconds(seconds)).to_rfc3339();
        let mut response = json!({"mode":"today","retry_at":(at + chrono::Duration::seconds(20)).to_rfc3339(),
            "provider_retry_after":retry,"candles":[],"window_status":"fetch_failed"});
        TodayLegAuthority::new(at, Duration::from_secs(20)).finish(&mut response);
        assert_eq!(response["retry_at"], retry);
        assert!(response["client_ttl_sec"].as_u64().unwrap() <= 20);
    }
    let mut tail = json!({"mode":"today","retry_at":(at + chrono::Duration::seconds(20)).to_rfc3339(),
        "provider_retry_after":null,"provider_prefix_retry_after":(at + chrono::Duration::seconds(300)).to_rfc3339(),"candles":[]});
    TodayLegAuthority::new(at, Duration::from_secs(20)).finish(&mut tail);
    assert_eq!(
        tail["retry_at"],
        (at + chrono::Duration::seconds(20)).to_rfc3339()
    );
    clock.advance(Duration::from_secs(19));
    let near_prefix = at + chrono::Duration::seconds(19);
    let mut due = json!({"mode":"today","retry_at":(near_prefix + chrono::Duration::seconds(20)).to_rfc3339(),
        "provider_retry_after":null,"provider_prefix_retry_after":(at + chrono::Duration::seconds(20)).to_rfc3339(),"candles":[]});
    TodayLegAuthority::new(near_prefix, Duration::from_secs(20)).finish(&mut due);
    assert_eq!(
        due["retry_at"],
        (at + chrono::Duration::seconds(20)).to_rfc3339()
    );
    clock.advance(Duration::from_secs(1));
    let mut stale = json!({"mode":"today","retry_at":(at + chrono::Duration::seconds(20)).to_rfc3339(),
        "provider_retry_after":(at + chrono::Duration::seconds(60)).to_rfc3339(),"candles":[]});
    TodayLegAuthority::new(at, Duration::from_secs(20)).finish(&mut stale);
    assert_eq!(stale["client_ttl_sec"], 0);
    assert_eq!(
        stale["retry_at"],
        (at + chrono::Duration::seconds(60)).to_rfc3339()
    );
}

#[cfg(test)]
#[test]
fn n15_e_retry_schedule_does_not_extend_source_or_kst_day_ttl() {
    for (at_text, ttl_seconds, mode) in [
        ("2026-09-04T02:00:00Z", 20, "today"),
        ("2026-09-04T14:59:55Z", 20, "today"),
        ("2026-09-04T02:00:00Z", 20, "legacy"),
    ] {
        let at = DateTime::parse_from_rfc3339(at_text)
            .unwrap()
            .with_timezone(&Utc);
        let _clock = TestClock::at(at);
        let retry = (at + chrono::Duration::seconds(60)).to_rfc3339();
        let mut response = json!({"mode":mode,"retry_at":(at + chrono::Duration::seconds(20)).to_rfc3339(),
            "provider_retry_after":retry,"provider_failure_reason":"timeout","candles":[{"stale":false}],"window_status":"partial"});
        TodayLegAuthority::new(at, Duration::from_secs(ttl_seconds)).finish(&mut response);
        assert_eq!(response["provider_retry_after"], retry);
        assert_eq!(response["retry_at"], retry);
        assert!(
            response["client_ttl_sec"].as_u64().unwrap()
                <= if at_text.contains("14:59:55") { 5 } else { 20 }
        );
        assert_ne!(response["stale"], true);
    }
}
