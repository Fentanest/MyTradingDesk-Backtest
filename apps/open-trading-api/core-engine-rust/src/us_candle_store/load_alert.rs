//! CAL-0k: retain fail-closed reads on every poll, but alert only on transitions.
//! Persistent failures emit a five-minute summary; recovery resets suppression.
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

const SUMMARY_INTERVAL: Duration = Duration::from_secs(300);

struct Failure {
    reason: String,
    last_report: Instant,
    suppressed: u64,
}

#[derive(Debug, PartialEq)]
enum Notice {
    Changed { suppressed: u64 },
    Summary { suppressed: u64 },
    Recovered { suppressed: u64 },
}

#[derive(Default)]
struct Alerts(HashMap<(String, bool), Failure>);

impl Alerts {
    fn observe(
        &mut self,
        root: &str,
        periods: bool,
        reason: Option<String>,
        now: Instant,
    ) -> Option<Notice> {
        let key = (root.to_owned(), periods);
        let Some(reason) = reason else {
            return self.0.remove(&key).map(|old| Notice::Recovered {
                suppressed: old.suppressed,
            });
        };
        if let Some(old) = self.0.get_mut(&key) {
            if old.reason == reason {
                old.suppressed += 1;
                if now.duration_since(old.last_report) < SUMMARY_INTERVAL {
                    return None;
                }
                old.last_report = now;
                return Some(Notice::Summary {
                    suppressed: std::mem::take(&mut old.suppressed),
                });
            }
        }
        let old = self.0.insert(
            key,
            Failure {
                reason,
                last_report: now,
                suppressed: 0,
            },
        );
        Some(Notice::Changed {
            suppressed: old.map_or(0, |v| v.suppressed),
        })
    }
}

static ALERTS: LazyLock<Mutex<Alerts>> = LazyLock::new(Default::default);

pub(super) fn observe(root: &str, periods: bool, error: Option<&anyhow::Error>) {
    let reason = error.map(|error| format!("{error:#}"));
    let notice = ALERTS
        .lock()
        .unwrap()
        .observe(root, periods, reason.clone(), Instant::now());
    match notice {
        Some(Notice::Changed { suppressed }) => tracing::error!(
            event = "us_update_state_unavailable", periods, reason = %reason.unwrap(), suppressed,
            "US checkpoint/journal preserved; update blocked"
        ),
        Some(Notice::Summary { suppressed }) => tracing::info!(
            event = "us_update_state_unavailable_summary", periods, reason = %reason.unwrap(), suppressed,
            "US checkpoint/journal still unavailable; repeated alerts suppressed"
        ),
        Some(Notice::Recovered { suppressed }) => tracing::info!(
            event = "us_update_state_recovered",
            periods,
            suppressed,
            "US checkpoint/journal reads recovered"
        ),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cal0k_fix2_load_alert_transitions_summary_and_recovery() {
        let mut alerts = Alerts::default();
        let start = Instant::now();
        let failure = || Some("journal unavailable".to_string());
        assert_eq!(
            alerts.observe("a", false, failure(), start),
            Some(Notice::Changed { suppressed: 0 })
        );
        for poll in 1..10 {
            assert_eq!(
                alerts.observe(
                    "a",
                    false,
                    failure(),
                    start + Duration::from_secs(poll * 30)
                ),
                None
            );
        }
        let now = start + SUMMARY_INTERVAL;
        assert_eq!(
            alerts.observe("a", false, failure(), now),
            Some(Notice::Summary { suppressed: 10 })
        );
        assert_eq!(alerts.observe("a", false, failure(), now), None);
        assert_eq!(
            alerts.observe("a", true, failure(), now),
            Some(Notice::Changed { suppressed: 0 })
        );
        assert_eq!(
            alerts.observe("b", false, failure(), now),
            Some(Notice::Changed { suppressed: 0 })
        );
        assert_eq!(
            alerts.observe("a", false, Some("manifest unavailable".into()), now),
            Some(Notice::Changed { suppressed: 1 })
        );
        assert_eq!(
            alerts.observe("a", false, None, now),
            Some(Notice::Recovered { suppressed: 0 })
        );
        assert_eq!(alerts.observe("a", false, None, now), None);
        assert_eq!(
            alerts.observe("a", false, failure(), now),
            Some(Notice::Changed { suppressed: 0 })
        );
    }
}
