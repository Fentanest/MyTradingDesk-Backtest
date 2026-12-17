//! M2 listing selects old/new through the registered owner and pinned metadata.
//! Falling back to old JSON after a new ACTIVE error would change the denominator.
//! N7-G consumes N2 official periods, never a second holiday table. A closed D
//! cannot suppress W/M/Y evaluation. Unknown future dates are calendar waits.
//! Snapshots freeze N1 eligibility and task membership; rebuilding a campaign
//! from a changed roster after restart was rejected because it changes coverage.
use crate::candle_expectations::{
    CalendarEvidence, DateRange, ExpectationEngine, FormingReason, PeriodKey, PeriodOutcome,
    PeriodState,
};
use anyhow::Result;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Decision {
    Due {
        period: PeriodKey,
        proof: CalendarEvidence,
    },
    Forming {
        reason: FormingReason,
    },
    BoundaryWaitCalendar {
        reason: String,
    },
    NotExpected {
        proof: CalendarEvidence,
    },
}
impl Decision {
    pub fn from_outcome(outcome: PeriodOutcome) -> Self {
        match outcome {
            PeriodOutcome::Available {
                periods,
                calendar_proof,
            } => {
                let Some(period) = periods.into_iter().next() else {
                    return Self::BoundaryWaitCalendar {
                        reason: "empty_available_period".into(),
                    };
                };
                match (&period.state, &period.forming_reason) {
                    (PeriodState::Closed, _) => Self::Due {
                        period,
                        proof: calendar_proof,
                    },
                    (_, Some(FormingReason::RemainingDatesUnverified { count, first })) => {
                        Self::BoundaryWaitCalendar {
                            reason: format!(
                                "remaining_dates_unverified:count={count},first={first}"
                            ),
                        }
                    }
                    (_, Some(reason)) => Self::Forming {
                        reason: reason.clone(),
                    },
                    _ => Self::BoundaryWaitCalendar {
                        reason: "forming_reason_missing".into(),
                    },
                }
            }
            PeriodOutcome::KnownClosed { calendar_proof } => Self::NotExpected {
                proof: calendar_proof,
            },
            PeriodOutcome::Unavailable { reason, .. } => Self::BoundaryWaitCalendar { reason },
        }
    }
    #[cfg(test)]
    pub fn is_due(&self) -> bool {
        matches!(self, Self::Due { .. })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BoundaryPlan {
    pub decisions: BTreeMap<String, Decision>,
}
impl BoundaryPlan {
    pub fn load(
        root: &str,
        session: &str,
        venue: &str,
        date: NaiveDate,
        now: DateTime<Utc>,
    ) -> Self {
        let engine = ExpectationEngine::load(Path::new(root), 0);
        let decisions = ["D", "W", "M", "Y"]
            .into_iter()
            .map(|tf| {
                let decision = match &engine {
                    Ok(engine) => match engine.expected_periods(
                        session,
                        venue,
                        tf,
                        DateRange {
                            start: date,
                            end: date,
                            as_of: now,
                        },
                    ) {
                        Ok(outcome) => Decision::from_outcome(outcome),
                        Err(e) => Decision::BoundaryWaitCalendar {
                            reason: format!("{e:#}"),
                        },
                    },
                    Err(e) => Decision::BoundaryWaitCalendar {
                        reason: format!("{e:#}"),
                    },
                };
                (tf.into(), decision)
            })
            .collect();
        Self { decisions }
    }
    /// CAL-0h: independent, fail-closed buckets, INCLUDING the evaluation
    /// bucket once its last venue trading day has settled. A calendar hole
    /// excludes only that bucket. Projection never establishes finality.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn completed_periods(
        root: &str,
        session: &str,
        venue: &str,
        timeframe: &str,
        date: NaiveDate,
        days: i64,
        now: DateTime<Utc>,
    ) -> Vec<PeriodKey> {
        let Ok(engine) = ExpectationEngine::load(Path::new(root), 0) else {
            return Vec::new();
        };
        Self::completed_periods_with_engine(&engine, session, venue, timeframe, date, days, now)
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn completed_periods_with_engine<C: crate::candle_expectations::Calendar>(
        engine: &ExpectationEngine<C>,
        session: &str,
        venue: &str,
        timeframe: &str,
        date: NaiveDate,
        days: i64,
        now: DateTime<Utc>,
    ) -> Vec<PeriodKey> {
        let Ok(tf) = crate::candle_expectations::Timeframe::parse(timeframe) else {
            return Vec::new();
        };
        if !matches!(timeframe, "W" | "M" | "Y") {
            return Vec::new();
        }
        let floor = date - chrono::Duration::days(days.max(0));
        let mut cursor = date;
        let mut completed = Vec::new();
        while cursor >= floor {
            if let Ok(outcome) = engine.expected_periods(
                session,
                venue,
                timeframe,
                DateRange {
                    start: cursor,
                    end: cursor,
                    as_of: now,
                },
            ) {
                if let Decision::Due { period, .. } = Decision::from_outcome(outcome) {
                    completed.push(period);
                }
            }
            let Ok((start, _)) = tf.bounds(cursor) else {
                break;
            };
            let Some(previous) = start.pred_opt() else {
                break;
            };
            cursor = previous;
        }
        completed.reverse();
        completed
    }

    #[cfg(test)]
    pub fn due(&self, timeframe: &str) -> bool {
        let tf = if crate::candle_store::minute_ncnt(timeframe).is_some() {
            "D"
        } else {
            timeframe
        };
        self.decisions.get(tf).is_some_and(Decision::is_due)
    }
    #[cfg(test)]
    pub fn wait_calendar(&self) -> bool {
        self.decisions
            .values()
            .any(|d| matches!(d, Decision::BoundaryWaitCalendar { .. }))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Denominator {
    pub frozen_at: String,
    pub universe_hash: String,
    pub roster_hashes: BTreeMap<String, String>,
    pub listing_validity_hash: String,
    pub coordinates_hash: String,
    pub coordinates_count: usize,
}

/// Immutable execution manifest, not a second coverage ledger. Checkpoints hold
/// only its hash: rewriting every symbol after each leg would make I/O quadratic.
pub fn freeze_work<T: Serialize>(root: &str, work: &T) -> Result<String> {
    let bytes = serde_json::to_string(work)?;
    let hash = crate::calendar_contract::hash(bytes.as_bytes());
    let path = Path::new(root)
        .join("candle-store/update-campaigns")
        .join(format!("{hash}.json"));
    if path.exists() {
        anyhow::ensure!(
            std::fs::read(&path)? == bytes.as_bytes(),
            "campaign_manifest_conflict"
        );
    } else {
        crate::backfill_util::write_atomic(&path, &bytes)?;
    }
    Ok(hash)
}

pub fn thaw_work<T: serde::de::DeserializeOwned>(root: &str, hash: &str) -> Result<T> {
    anyhow::ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid campaign hash"
    );
    let bytes = std::fs::read(
        Path::new(root)
            .join("candle-store/update-campaigns")
            .join(format!("{hash}.json")),
    )?;
    anyhow::ensure!(
        crate::calendar_contract::hash(&bytes) == hash,
        "campaign_manifest_conflict"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

/// Consume N1 eligibility only; skip the large dates arrays while deserializing.
/// This creates no new listing authority or ledger.
pub fn listing_validity_hash(root: &str, market: &str) -> Result<String> {
    listing_validity_hash_with_retry(
        LISTING_BUSY_BACKOFF_MS,
        std::thread::sleep,
        || {
            let owner =
                crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root))?;
            Ok(owner.try_read_view()?.listing(market)?.hash()?)
        },
    )
}

/// The parser holds the ledger generation briefly while it publishes. Only that
/// transient `GenerationBusy` is retried; every other failure returns at once.
/// `ReadView::listing` already retries a single busy page within its bounded
/// per-page budget, so the outer loop stays short while remaining finite.
const LISTING_BUSY_BACKOFF_MS: &[u64] = &[25, 50, 100, 100, 150];

fn is_generation_busy(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<crate::series_ledger_store::StoreError>()
        .is_some_and(|e| {
            matches!(e.kind, crate::series_ledger_store::ErrorKind::GenerationBusy)
        })
        || error.chain().any(|cause| {
            cause
                .downcast_ref::<crate::series_ledger_store::StoreError>()
                .is_some_and(|e| {
                    matches!(e.kind, crate::series_ledger_store::ErrorKind::GenerationBusy)
                })
        })
}

fn listing_validity_hash_with_retry(
    backoff_ms: &[u64],
    sleep: impl Fn(std::time::Duration),
    mut attempt: impl FnMut() -> Result<String>,
) -> Result<String> {
    let mut waits = backoff_ms.iter();
    loop {
        match attempt() {
            Err(error) if is_generation_busy(&error) => match waits.next() {
                Some(ms) => sleep(std::time::Duration::from_millis(*ms)),
                None => return Err(error),
            },
            other => return other,
        }
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use crate::candle_expectations::tests::{engine, period_calendar};
    use chrono::{Datelike, TimeZone};

    pub fn boundary(date: NaiveDate, session: &str, venue: &str) -> BoundaryPlan {
        let e = engine(period_calendar(
            &format!("{}0101", date.year() - 1),
            &format!("{}1231", date.year() + 1),
        ));
        let zone = if session == "regular" {
            chrono_tz::America::New_York
        } else {
            chrono_tz::Asia::Seoul
        };
        let now = zone
            .from_local_datetime(&date.and_hms_opt(23, 59, 59).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc);
        BoundaryPlan {
            decisions: ["D", "W", "M", "Y"]
                .into_iter()
                .map(|tf| {
                    (
                        tf.into(),
                        Decision::from_outcome(
                            e.expected_periods(
                                session,
                                venue,
                                tf,
                                DateRange {
                                    start: date,
                                    end: date,
                                    as_of: now,
                                },
                            )
                            .unwrap(),
                        ),
                    )
                })
                .collect(),
        }
    }

    /// Complete deterministic authority for existing executor fixtures. These
    /// weekdays describe test data only; production reads N1 and never infers them.
    pub fn write_ledgers(root: &str, codes: &[&str]) {
        write_ledgers_for_venues(root, codes, &["krx"]);
    }

    pub fn write_ledgers_for_venues(root: &str, codes: &[&str], venues: &[&str]) {
        let root = Path::new(root);
        let entries: Vec<_> = period_calendar("20250101", "20271231")
            .0
            .into_values()
            .collect();
        let path = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({
                "schema_version":2,"generated_at":"2026-09-04T12:00:00Z","entries":entries
            }))
            .unwrap(),
        )
        .unwrap();
        let path = root.join("candle-ingestion/series-date-ledger.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let series: Vec<_> = venues
            .iter()
            .flat_map(|venue| codes.iter().map(move |code| (venue, code)))
            .map(|(venue, code)| {
                serde_json::json!({
                    "asset":"equity","market":"kr","venue":venue,"symbol":code,"timeframe":"D",
                    "eligibility": {
                        "listing_start_date":"20250101","listing_start_proof":"fixture",
                        "listing_end_date":null,"listing_end_proof":"no_listing_end_asserted",
                        "eligibility_start_date":"20250101","eligibility_start_proof":"fixture",
                        "eligibility_end_date":null,"eligibility_end_proof":"current_master"
                    }
                })
            })
            .collect();
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"series":series})).unwrap(),
        )
        .unwrap();
    }
}

#[cfg(test)]
mod tests {
    fn busy() -> anyhow::Error {
        crate::series_ledger_store::StoreError::new(
            crate::series_ledger_store::ErrorKind::GenerationBusy,
            "parser occupied",
        )
        .into()
    }

    #[test]
    fn listing_hash_retries_only_transient_generation_busy() {
        let slept = std::cell::Cell::new(0u32);
        let calls = std::cell::Cell::new(0u32);
        let ok = listing_validity_hash_with_retry(
            &[1, 1, 1],
            |_| slept.set(slept.get() + 1),
            || {
                calls.set(calls.get() + 1);
                if calls.get() <= 2 { Err(busy()) } else { Ok("h".into()) }
            },
        );
        assert_eq!(ok.unwrap(), "h");
        assert_eq!((calls.get(), slept.get()), (3, 2));

        calls.set(0);
        let exhausted = listing_validity_hash_with_retry(&[1, 1], |_| {}, || {
            calls.set(calls.get() + 1);
            Err(busy())
        });
        assert!(is_generation_busy(&exhausted.unwrap_err()));
        assert_eq!(calls.get(), 3);

        calls.set(0);
        let other = listing_validity_hash_with_retry(&[1, 1], |_| {}, || {
            calls.set(calls.get() + 1);
            Err(crate::series_ledger_store::StoreError::new(
                crate::series_ledger_store::ErrorKind::InvalidFormat,
                "bad",
            )
            .into())
        });
        assert!(other.is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn listing_backoff_budget_is_bounded() {
        assert!(LISTING_BUSY_BACKOFF_MS.len() <= 20);
        assert!(LISTING_BUSY_BACKOFF_MS.iter().sum::<u64>() <= 2_000);
        // Combined per-page + outer retry wall bound stays finite even when a
        // page is sustained-busy and every outer attempt reaches its budget.
        let page_attempts =
            1 + crate::series_ledger_store::reader::LISTING_PAGE_BUSY_BACKOFF_MS.len() as u64;
        let page_wait_ms = crate::series_ledger_store::owner::PARSE_WAIT_TIMEOUT.as_millis() as u64;
        let page_backoff_ms = crate::series_ledger_store::reader::LISTING_PAGE_BUSY_BACKOFF_MS
            .iter()
            .sum::<u64>();
        let outer_attempts = 1 + LISTING_BUSY_BACKOFF_MS.len() as u64;
        let worst_ms = outer_attempts * (page_attempts * page_wait_ms + page_backoff_ms)
            + LISTING_BUSY_BACKOFF_MS.iter().sum::<u64>();
        assert!(worst_ms <= 5_000, "combined listing retry bound {worst_ms}ms");
    }
    use super::*;

    #[test]
    fn candle_due_cal0h_completed_buckets_fail_closed_independently() {
        let root_dir = crate::test_temp::TestTempDir::new("cal0h-due");
        let root = root_dir.to_path_buf();
        let root = root.to_str().unwrap();
        fixtures::write_ledgers(root, &["000001"]);
        let path = Path::new(root).join("shared/market-calendar/market-ledger.json");
        let mut ledger: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for entry in ledger["entries"].as_array_mut().unwrap() {
            if entry["market"] == "kr" && entry["venue"] == "krx" && entry["date"] == "20260916" {
                entry["state"] = "rule_projected_open".into();
            }
        }
        std::fs::write(path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-09-28T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let weekly =
            BoundaryPlan::completed_periods(root, "J", "krx", "W", now.date_naive(), 30, now);
        let labels: Vec<_> = weekly.iter().map(|p| p.label.as_str()).collect();
        assert!(labels.contains(&"2026-W37"));
        assert!(!labels.contains(&"2026-W38"));
        assert!(labels.contains(&"2026-W39"));
        assert!(!labels.contains(&"2026-W40"));
        assert!(weekly
            .iter()
            .all(|p| p.state == PeriodState::Closed && p.settlement_at <= now.timestamp()));
        let monthly =
            BoundaryPlan::completed_periods(root, "J", "krx", "M", now.date_naive(), 1200, now);
        assert_eq!(monthly.last().unwrap().label, "2026-08");
        let yearly =
            BoundaryPlan::completed_periods(root, "J", "krx", "Y", now.date_naive(), 4000, now);
        assert_eq!(yearly.len(), 1);
        assert_eq!(yearly[0].label, "2025");
        std::fs::remove_dir_all(root).unwrap();
    }
}
