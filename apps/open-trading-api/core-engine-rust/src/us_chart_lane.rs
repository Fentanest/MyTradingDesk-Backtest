//! UC-2 chart validation budget. Process-wide, per TR, independent of tabs and
//! symbols. Every physical retry re-enters here; egress is limited to one send.
//!
//! UC-4 (N-1): the default burst is 4, not 2. A re-completion must be able to
//! fill the D display query page cap (4 pages, `us_forming_response`) inside
//! the budget; with burst 2 every 3+ page daytime re-completion was refused
//! (0.2/s refills only 0.4 token inside the 2 s wait). Rate and wait stay.
use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

tokio::task_local! { pub(crate) static VALIDATION: bool; }
pub(crate) fn validation() -> bool {
    VALIDATION.try_with(|v| *v).unwrap_or(false)
}

struct Bucket {
    tokens: f64,
    at: Instant,
}
pub(crate) struct Lane {
    buckets: Mutex<[Bucket; 2]>,
    rate: f64,
    burst: f64,
    wait: Duration,
}
impl Lane {
    fn new(rate: f64, burst: u32, wait: Duration) -> Self {
        let now = Instant::now();
        Self {
            buckets: Mutex::new(std::array::from_fn(|_| Bucket {
                tokens: burst as f64,
                at: now,
            })),
            rate,
            burst: burst as f64,
            wait,
        }
    }
    fn reserve(&self, index: usize, now: Instant) -> bool {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let b = &mut buckets[index];
        b.tokens = (b.tokens + now.duration_since(b.at).as_secs_f64() * self.rate).min(self.burst);
        b.at = now;
        if b.tokens < 1.0 {
            return false;
        }
        b.tokens -= 1.0;
        true
    }
    async fn acquire(&self, tr: &str) -> anyhow::Result<()> {
        let index = match tr {
            "g3203" => 0,
            "g3204" => 1,
            _ => return Ok(()),
        };
        let end = Instant::now() + self.wait;
        loop {
            if self.reserve(index, Instant::now()) {
                return Ok(());
            }
            if Instant::now() >= end {
                anyhow::bail!("chart_validation_budget_exhausted");
            }
            tokio::time::sleep(
                Duration::from_millis(10).min(end.saturating_duration_since(Instant::now())),
            )
            .await;
        }
    }
}
fn setting(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(default)
}
pub(crate) const DEFAULT_RATE: f64 = 0.2;
pub(crate) const DEFAULT_BURST: u32 = 4;
pub(crate) const DEFAULT_WAIT_SECONDS: f64 = 2.0;
fn from_settings() -> Lane {
    Lane::new(
        setting("US_CHART_VALIDATION_RATE", DEFAULT_RATE),
        setting("US_CHART_VALIDATION_BURST", f64::from(DEFAULT_BURST)).clamp(1.0, 100.0) as u32,
        Duration::from_secs_f64(
            setting("US_CHART_VALIDATION_WAIT_SECONDS", DEFAULT_WAIT_SECONDS).min(60.0),
        ),
    )
}
static LANE: LazyLock<Lane> = LazyLock::new(from_settings);
#[cfg(test)]
tokio::task_local! {
    /// Test seam: a task-scoped lane instead of the process-wide one, so a
    /// test's token arithmetic does not depend on other tests' consumption.
    pub(crate) static TEST_LANE: std::sync::Arc<Lane>;
}
#[cfg(test)]
pub(crate) fn test_lane(rate: f64, burst: u32, wait: Duration) -> std::sync::Arc<Lane> {
    std::sync::Arc::new(Lane::new(rate, burst, wait))
}
#[cfg(test)]
pub(crate) fn default_test_lane() -> std::sync::Arc<Lane> {
    std::sync::Arc::new(Lane::new(
        DEFAULT_RATE,
        DEFAULT_BURST,
        Duration::from_secs_f64(DEFAULT_WAIT_SECONDS),
    ))
}
pub(crate) async fn physical_attempt(tr: &str) -> anyhow::Result<Option<u8>> {
    if !validation() {
        return Ok(None);
    }
    #[cfg(test)]
    if let Ok(lane) = TEST_LANE.try_with(|lane| lane.clone()) {
        lane.acquire(tr).await?;
        return Ok(Some(1));
    }
    LANE.acquire(tr).await?;
    Ok(Some(1))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uc2_multi_chart_tabs_and_retry_share_tokens_per_tr() {
        let lane = Lane::new(0.2, 2, Duration::ZERO);
        let now = Instant::now();
        assert!(lane.reserve(0, now)); // chart A, first page
        assert!(lane.reserve(0, now)); // chart B/tab B or retry: same physical bucket
        assert!(!lane.reserve(0, now));
        assert!(lane.reserve(1, now)); // g3204 progresses independently
        assert!(!lane.reserve(0, now + Duration::from_secs(4)));
        assert!(lane.reserve(0, now + Duration::from_secs(5)));
        assert!(!lane.reserve(0, now + Duration::from_secs(5)));
    }
    #[tokio::test]
    async fn uc2_budget_deadline_and_interactive_consumers() {
        let lane = Lane::new(0.2, 2, Duration::from_millis(15));
        lane.acquire("g3203").await.unwrap();
        lane.acquire("g3203").await.unwrap();
        assert_eq!(
            lane.acquire("g3203").await.unwrap_err().to_string(),
            "chart_validation_budget_exhausted"
        );
        assert_eq!(physical_attempt("g3203").await.unwrap(), None);
        lane.acquire("other-tr").await.unwrap();
    }
    #[test]
    fn uc4_default_burst_fills_the_d_display_page_cap() {
        // N-1: burst 4 (rate 0.2/s, wait 2 s unchanged). Four back-to-back
        // pages of one re-completion fit; the fifth waits for refill.
        assert_eq!(DEFAULT_BURST, 4);
        assert_eq!(DEFAULT_RATE, 0.2);
        assert_eq!(DEFAULT_WAIT_SECONDS, 2.0);
        let lane = Lane::new(DEFAULT_RATE, DEFAULT_BURST, Duration::ZERO);
        let now = Instant::now();
        for page in 0..4 {
            assert!(lane.reserve(0, now), "page {page} of a 4-page re-completion");
        }
        assert!(!lane.reserve(0, now));
        assert!(lane.reserve(1, now), "g3204 keeps its own bucket");
        if std::env::var("US_CHART_VALIDATION_BURST").is_err() {
            assert_eq!(from_settings().burst, 4.0);
        }
    }

#[tokio::test]
    async fn ax_initial_lane_accounts_each_page_and_retry_without_key_multiplier() {
        use crate::us_chart_lane::*;
        let lane = test_lane(0.2, 4, std::time::Duration::ZERO);
        TEST_LANE
            .scope(
                lane,
                VALIDATION.scope(true, async {
                    for tr in ["g3203", "g3204"] {
                        for _ in 0..4 {
                            assert_eq!(physical_attempt(tr).await.unwrap(), Some(1));
                        }
                        assert!(physical_attempt(tr)
                            .await
                            .unwrap_err()
                            .to_string()
                            .contains("chart_validation_budget_exhausted"));
                    }
                }),
            )
            .await;
    }

#[tokio::test]
async fn validation_budget_after_first_attempt() {
    let lane = test_lane(0.2, 1, std::time::Duration::ZERO);
    TEST_LANE.scope(lane, VALIDATION.scope(true, async {
        physical_attempt("g3203").await.unwrap();
        assert!(physical_attempt("g3203").await.unwrap_err().to_string().contains("chart_validation_budget_exhausted"));
    })).await;
}

}
