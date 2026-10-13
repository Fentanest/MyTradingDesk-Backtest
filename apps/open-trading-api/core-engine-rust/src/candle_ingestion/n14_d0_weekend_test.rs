use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const FIXTURE_SEED: u64 = 20_260_919;
const WINDOW_SECONDS: i64 = 18_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Window {
    start_utc: DateTime<Utc>,
    end_utc: DateTime<Utc>,
}

fn window(date: NaiveDate) -> Window {
    assert!(matches!(date.weekday(), Weekday::Fri | Weekday::Sat));
    let start = New_York
        .with_ymd_and_hms(date.year(), date.month(), date.day(), 20, 10, 0)
        .single()
        .unwrap()
        .with_timezone(&Utc);
    Window {
        start_utc: start,
        end_utc: start + Duration::seconds(WINDOW_SECONDS),
    }
}

impl Window {
    fn admits(&self, at: DateTime<Utc>) -> bool {
        at >= self.start_utc && at < self.end_utc
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct QueueKey {
    market: String,
    venue: String,
    symbol: String,
    period: String,
    bucket: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct QueueItem {
    key: QueueKey,
    manifest_hash: String,
    due_at: DateTime<Utc>,
    next_attempt_at: DateTime<Utc>,
    state: String,
}

#[derive(Default, Serialize, Deserialize)]
struct DryQueue {
    items: BTreeMap<QueueKey, QueueItem>,
}

#[derive(Debug, PartialEq, Eq)]
enum Admit {
    Inserted,
    Deduped,
    ReplanNeeded,
}

impl DryQueue {
    fn admit(&mut self, item: QueueItem) -> Admit {
        match self.items.get(&item.key) {
            Some(existing) if existing.manifest_hash == item.manifest_hash => Admit::Deduped,
            Some(_) => Admit::ReplanNeeded,
            None => {
                self.items.insert(item.key.clone(), item);
                Admit::Inserted
            }
        }
    }
    fn retry(&mut self, key: &QueueKey, next: DateTime<Utc>) {
        let item = self.items.get_mut(key).unwrap();
        assert!(next > item.next_attempt_at);
        item.next_attempt_at = next;
    }
    fn planned_sends(&self, at: DateTime<Utc>, window: &Window) -> usize {
        if !window.admits(at) {
            return 0;
        }
        self.items
            .values()
            .filter(|item| {
                item.next_attempt_at <= at && matches!(item.key.period.as_str(), "W" | "M" | "Y")
            })
            .count()
    }
    fn ordered(&self) -> Vec<&QueueItem> {
        let mut out = self.items.values().collect::<Vec<_>>();
        out.sort_by(|left, right| {
            left.due_at
                .cmp(&right.due_at)
                .then_with(|| left.key.cmp(&right.key))
        });
        out
    }
}

fn fixture_item(period: &str, due_at: DateTime<Utc>, manifest: &str) -> QueueItem {
    QueueItem {
        key: QueueKey {
            market: "us".into(),
            venue: "regular".into(),
            symbol: "AAPL".into(),
            period: period.into(),
            bucket: "2026-W38".into(),
        },
        manifest_hash: manifest.into(),
        due_at,
        next_attempt_at: due_at,
        state: "queued".into(),
    }
}

#[derive(Serialize)]
struct Measurement {
    schema_version: u8,
    fixture_seed: u64,
    fixture_digest: String,
    windows: usize,
    window_seconds: i64,
    projected_wmy_calls: u64,
    projected_seconds: u64,
    daily_minute_reserve_calls: u64,
    other_reserve_calls: u64,
    budget_gate_satisfied: bool,
    transport_window_capability: bool,
    promotion_gate_satisfied: bool,
    product_activated: bool,
    external_calls: u8,
}

#[test]
fn n14_d_dst_windows_are_exact_elapsed_time_and_expected_utc() {
    let cases = [
        ("2026-03-06", "2026-03-07T01:10:00+00:00"),
        ("2026-03-07", "2026-03-08T01:10:00+00:00"),
        ("2026-10-30", "2026-10-31T00:10:00+00:00"),
        ("2026-10-31", "2026-11-01T00:10:00+00:00"),
    ];
    for (date, expected) in cases {
        let value = window(NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap());
        assert_eq!(value.start_utc.to_rfc3339(), expected);
        assert_eq!(
            (value.end_utc - value.start_utc).num_seconds(),
            WINDOW_SECONDS
        );
        assert_eq!(
            value
                .end_utc
                .with_timezone(&New_York)
                .format("%H:%M")
                .to_string(),
            "01:10"
        );
    }
    assert_eq!(
        window(NaiveDate::from_ymd_opt(2026, 3, 13).unwrap())
            .start_utc
            .format("%H:%M")
            .to_string(),
        "00:10"
    );
    assert_eq!(
        window(NaiveDate::from_ymd_opt(2026, 11, 6).unwrap())
            .start_utc
            .format("%H:%M")
            .to_string(),
        "01:10"
    );
}

#[test]
fn n14_d_window_boundaries_holiday_month_year_and_iso_year_are_civil_date_based() {
    for date in [
        NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
        NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(),
        NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
    ] {
        let value = window(date);
        assert!(!value.admits(value.start_utc - Duration::nanoseconds(1)));
        assert!(value.admits(value.start_utc));
        assert!(!value.admits(value.end_utc));
        assert_eq!(
            (value.end_utc - value.start_utc).num_seconds(),
            WINDOW_SECONDS
        );
    }
}

#[test]
fn n14_d_queue_dedupes_replans_restarts_and_retry_moves_only_next_attempt() {
    let value = window(NaiveDate::from_ymd_opt(2026, 9, 18).unwrap());
    let item = fixture_item("W", value.start_utc, "manifest-a");
    let mut queue = DryQueue::default();
    assert_eq!(queue.admit(item.clone()), Admit::Inserted);
    assert_eq!(queue.admit(item.clone()), Admit::Deduped);
    let mut conflict = item.clone();
    conflict.manifest_hash = "manifest-b".into();
    assert_eq!(queue.admit(conflict), Admit::ReplanNeeded);
    let before = queue.items.get(&item.key).unwrap().clone();
    queue.retry(&item.key, value.start_utc + Duration::minutes(5));
    let after = queue.items.get(&item.key).unwrap();
    assert_eq!(after.due_at, before.due_at);
    assert_eq!(after.manifest_hash, before.manifest_hash);
    assert!(after.next_attempt_at > before.next_attempt_at);
    let bytes = serde_json::to_vec(&queue.items.values().cloned().collect::<Vec<_>>()).unwrap();
    let restored: Vec<QueueItem> = serde_json::from_slice(&bytes).unwrap();
    let restarted = DryQueue {
        items: restored
            .into_iter()
            .map(|item| (item.key.clone(), item))
            .collect(),
    };
    assert_eq!(restarted.items.get(&item.key), Some(after));
    assert_eq!(restarted.ordered().len(), 1);
}

#[test]
fn n14_d_outside_window_sends_zero_and_daily_minute_are_not_queued() {
    let value = window(NaiveDate::from_ymd_opt(2026, 9, 18).unwrap());
    let mut queue = DryQueue::default();
    for period in ["W", "M", "Y", "D", "1m"] {
        let mut item = fixture_item(period, value.start_utc, "manifest-a");
        item.key.bucket = format!("bucket-{period}");
        assert_eq!(queue.admit(item), Admit::Inserted);
    }
    assert_eq!(
        queue.planned_sends(value.start_utc - Duration::seconds(1), &value),
        0
    );
    assert_eq!(queue.planned_sends(value.end_utc, &value), 0);
    assert_eq!(queue.planned_sends(value.start_utc, &value), 3);
}

#[test]
fn n14_d_dry_measurement_counts_shared_reserve_without_activation() {
    let projected_wmy_calls = 17_140_u64;
    let call_millis = 1_099_u64;
    let daily_minute_reserve_calls = 3_500_u64;
    let other_reserve_calls = 2_000_u64;
    let safe_window_calls = 32_760_u64;
    let raw = (
        FIXTURE_SEED,
        projected_wmy_calls,
        call_millis,
        daily_minute_reserve_calls,
        other_reserve_calls,
    );
    let digest = hex::encode(Sha256::digest(serde_json::to_vec(&raw).unwrap()));
    let total = projected_wmy_calls + daily_minute_reserve_calls + other_reserve_calls;
    let budget_gate_satisfied = total * 10 <= safe_window_calls * 9;
    let measurement = Measurement {
        schema_version: 1,
        fixture_seed: FIXTURE_SEED,
        fixture_digest: digest,
        windows: 2,
        window_seconds: WINDOW_SECONDS,
        projected_wmy_calls,
        projected_seconds: projected_wmy_calls * call_millis / 1000,
        daily_minute_reserve_calls,
        other_reserve_calls,
        budget_gate_satisfied,
        transport_window_capability: false,
        promotion_gate_satisfied: false,
        product_activated: false,
        external_calls: 0,
    };
    assert!(measurement.budget_gate_satisfied);
    assert!(!measurement.transport_window_capability);
    assert!(!measurement.promotion_gate_satisfied);
    assert!(!measurement.product_activated);
    assert_eq!(measurement.external_calls, 0);
    let output = serde_json::to_string(&measurement).unwrap();
    println!("N14_D0_MEASUREMENT={output}");
}
