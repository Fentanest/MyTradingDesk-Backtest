//! N16-D1 bounded provider-only minute cache. It is process memory only and
//! cannot supply persistence or capture coverage.
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime},
};

/// Only dated, sampled g3203 one-minute windows are admissible as a supply
/// policy. The artifact is shared by chart projection and durable admission;
/// an absent coordinate remains unknown.
const SUPPLY_POLICY_JSON: &str = include_str!("../../contracts/us-minute-supply-policy-v1.json");

#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct SupplyWindow {
    pub id: String,
    pub trading_date: String,
    pub valid_date_from: String,
    pub valid_date_through: String,
    pub start_ts: i64,
    pub end_ts_exclusive: i64,
    pub reason: String,
}

#[derive(Debug, serde::Deserialize)]
struct SupplyPolicy {
    revision: String,
    provider: String,
    tr: String,
    symbols: Vec<String>,
    period: String,
    evidence: SupplyEvidence,
    windows: Vec<SupplyWindow>,
}

#[derive(Debug, serde::Deserialize)]
struct SupplyEvidence {
    sha256: String,
}

static SUPPLY_POLICY: std::sync::LazyLock<SupplyPolicy> = std::sync::LazyLock::new(|| {
    serde_json::from_str(SUPPLY_POLICY_JSON).expect("checked supply policy artifact")
});

pub(crate) fn supply_revision() -> &'static str {
    &SUPPLY_POLICY.revision
}

pub(crate) fn supply_evidence_sha256() -> &'static str {
    &SUPPLY_POLICY.evidence.sha256
}

pub(crate) fn supply_windows(
    provider: &str,
    tr: &str,
    symbol: &str,
    period: &str,
    trading_date: &str,
) -> Vec<&'static SupplyWindow> {
    let policy = &*SUPPLY_POLICY;
    if provider != policy.provider
        || tr != policy.tr
        || period != policy.period
        || !policy.symbols.iter().any(|candidate| candidate == symbol)
    {
        return Vec::new();
    }
    policy
        .windows
        .iter()
        .filter(|window| {
            trading_date == window.trading_date
                && trading_date >= window.valid_date_from.as_str()
                && trading_date <= window.valid_date_through.as_str()
        })
        .collect()
}

/// A request is blocked only when its entire target range is inside one
/// policy window. Broad seed/update/deepen requests remain admissible.
pub(crate) fn unavailable_window(
    provider: &str,
    tr: &str,
    symbol: &str,
    period: &str,
    trading_date: &str,
    start_ts: i64,
    end_ts_exclusive: i64,
) -> Option<&'static SupplyWindow> {
    if start_ts >= end_ts_exclusive {
        return None;
    }
    supply_windows(provider, tr, symbol, period, trading_date)
        .into_iter()
        .find(|window| window.start_ts <= start_ts && end_ts_exclusive <= window.end_ts_exclusive)
}

#[derive(Clone, Debug)]
pub(crate) struct NegativeRecord {
    pub reason: String,
    pub retry_after: SystemTime,
    pub revision: String,
    pub failures: u8,
    /// Exclusive end of the still missing wide prefix, only for page caps.
    pub missing_end_ts_exclusive: Option<i64>,
}

const NEGATIVE_MAX: usize = 512;
const NEGATIVE_DELAYS: [u64; 5] = [5, 10, 20, 40, 60];

pub(crate) const TOTAL_BYTES: usize = 64 << 20;
pub(crate) const ITEM_BYTES: usize = 16 << 20;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Selector {
    pub market: String,
    pub session: String,
    pub symbol: String,
    pub period: String,
    pub trading_date: String,
}
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Key {
    pub selector: Selector,
    pub source_generation: String,
}
#[derive(Clone, Debug)]
pub(crate) struct Provenance {
    pub axis: String,
    pub trading_date: String,
    pub period: String,
    pub source_generation: String,
    pub acquired_at: SystemTime,
    pub expires_at: SystemTime,
    /// Incomplete source rows may remain as stale evidence after fresh expiry.
    /// Complete entries are removed at expires_at as before.
    pub retain_until: Option<SystemTime>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Unavailable {
    MissingAuthority,
    AxisMismatch,
    GenerationMismatch,
    Expired,
    ItemLimit,
    TotalLimit,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Metrics {
    pub used_bytes: usize,
    pub reserved_bytes: usize,
    pub entries: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub rejected: u64,
}
struct Entry<V> {
    value: V,
    provenance: Provenance,
    bytes: usize,
    lru: u64,
    pins: usize,
}
struct State<V> {
    entries: HashMap<Key, Entry<V>>,
    latest: HashMap<Selector, String>,
    next_token: u64,
    reservations: HashMap<u64, usize>,
    tick: u64,
    metrics: Metrics,
    negative: HashMap<Selector, NegativeRecord>,
    prefix_negative: HashMap<(Selector, i64), NegativeRecord>,
}
pub(crate) struct ProviderMinuteCache<V> {
    inner: Mutex<State<V>>,
}
impl<V> Default for ProviderMinuteCache<V> {
    fn default() -> Self {
        Self {
            inner: Mutex::new(State {
                entries: HashMap::new(),
                latest: HashMap::new(),
                next_token: 0,
                reservations: HashMap::new(),
                tick: 0,
                metrics: Metrics::default(),
                negative: HashMap::new(),
                prefix_negative: HashMap::new(),
            }),
        }
    }
}
pub(crate) struct Reservation<'a, V> {
    cache: &'a ProviderMinuteCache<V>,
    token: u64,
    pinned: Option<Key>,
    finished: bool,
}
impl<V: Clone> ProviderMinuteCache<V> {
    fn state(&self) -> MutexGuard<'_, State<V>> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn remove_locked(state: &mut State<V>, key: &Key) {
        if let Some(entry) = state.entries.remove(key) {
            state.metrics.used_bytes = state.metrics.used_bytes.saturating_sub(entry.bytes);
            if state.latest.get(&key.selector) == Some(&key.source_generation) {
                state.latest.remove(&key.selector);
            }
        }
    }
    fn evict_for(state: &mut State<V>, need: usize) -> bool {
        while state.metrics.used_bytes + state.metrics.reserved_bytes + need > TOTAL_BYTES {
            let victim = state
                .entries
                .iter()
                .filter(|(_, e)| e.pins == 0)
                .min_by_key(|(_, e)| e.lru)
                .map(|(k, _)| k.clone());
            let Some(victim) = victim else {
                return false;
            };
            Self::remove_locked(state, &victim);
            state.metrics.evictions += 1;
        }
        true
    }
    pub(crate) fn reserve(
        &self,
        bytes: usize,
        pin: Option<&Key>,
    ) -> Result<Reservation<'_, V>, Unavailable> {
        if bytes > ITEM_BYTES {
            self.state().metrics.rejected += 1;
            return Err(Unavailable::ItemLimit);
        }
        let mut state = self.state();
        if !Self::evict_for(&mut state, bytes) {
            state.metrics.rejected += 1;
            return Err(Unavailable::TotalLimit);
        }
        let pinned = pin.and_then(|key| {
            state.entries.get_mut(key).map(|e| {
                e.pins += 1;
                key.clone()
            })
        });
        state.next_token += 1;
        let token = state.next_token;
        state.reservations.insert(token, bytes);
        state.metrics.reserved_bytes += bytes;
        drop(state);
        Ok(Reservation {
            cache: self,
            token,
            pinned,
            finished: false,
        })
    }
    pub(crate) fn get_current(
        &self,
        selector: &Selector,
        now: SystemTime,
    ) -> Result<(V, Provenance), Unavailable> {
        let generation = self
            .state()
            .latest
            .get(selector)
            .cloned()
            .ok_or(Unavailable::MissingAuthority)?;
        self.get_exact(
            &Key {
                selector: selector.clone(),
                source_generation: generation,
            },
            now,
        )
    }
    pub(crate) fn get_exact(
        &self,
        key: &Key,
        now: SystemTime,
    ) -> Result<(V, Provenance), Unavailable> {
        let mut state = self.state();
        let current = state
            .latest
            .get(&key.selector)
            .cloned()
            .ok_or(Unavailable::MissingAuthority)?;
        if current != key.source_generation {
            state.metrics.misses += 1;
            return Err(Unavailable::GenerationMismatch);
        }
        let expired = state
            .entries
            .get(key)
            .map(|e| now >= e.provenance.expires_at)
            .ok_or(Unavailable::MissingAuthority)?;
        if expired {
            let retain_until = state
                .entries
                .get(key)
                .and_then(|entry| entry.provenance.retain_until);
            if retain_until.is_none_or(|until| now >= until) {
                Self::remove_locked(&mut state, key);
            }
            state.metrics.misses += 1;
            return Err(Unavailable::Expired);
        }
        state.tick += 1;
        let tick = state.tick;
        let entry = state.entries.get_mut(key).expect("checked entry");
        entry.lru = tick;
        let result = (entry.value.clone(), entry.provenance.clone());
        state.metrics.hits += 1;
        Ok(result)
    }
    /// Retain an expired, incomplete response as display evidence while its
    /// original acquisition age is within the bounded stale window. Callers
    /// must not treat this as a fresh cache hit.
    pub(crate) fn previous(
        &self,
        selector: &Selector,
        now: SystemTime,
        max_age: Duration,
    ) -> Option<(V, Provenance)> {
        let state = self.state();
        let generation = state.latest.get(selector)?;
        let entry = state.entries.get(&Key {
            selector: selector.clone(),
            source_generation: generation.clone(),
        })?;
        if now.duration_since(entry.provenance.acquired_at).ok()? > max_age {
            return None;
        }
        Some((entry.value.clone(), entry.provenance.clone()))
    }
    pub(crate) fn metrics(&self) -> Metrics {
        let mut s = self.state();
        s.metrics.entries = s.entries.len();
        s.metrics
    }
    pub(crate) fn admit(
        &self,
        selector: &Selector,
        now: SystemTime,
        revision: &str,
    ) -> Result<(), NegativeRecord> {
        let mut state = self.state();
        let Some(record) = state.negative.get(selector).cloned() else {
            return Ok(());
        };
        if record.revision != revision || now >= record.retry_after {
            if record.revision != revision {
                state.negative.remove(selector);
            }
            return Ok(());
        }
        Err(record)
    }
    pub(crate) fn record_failure(
        &self,
        selector: Selector,
        reason: &str,
        now: SystemTime,
        revision: &str,
    ) -> NegativeRecord {
        let mut state = self.state();
        let failures = state
            .negative
            .get(&selector)
            .filter(|record| record.revision == revision)
            .map_or(1, |record| record.failures.saturating_add(1).min(6));
        let delay = NEGATIVE_DELAYS[(failures.saturating_sub(1) as usize).min(4)];
        let record = NegativeRecord {
            reason: reason.to_owned(),
            retry_after: now + Duration::from_secs(delay),
            revision: revision.to_owned(),
            failures,
            missing_end_ts_exclusive: None,
        };
        if state.negative.len() >= NEGATIVE_MAX && !state.negative.contains_key(&selector) {
            if let Some(oldest) = state
                .negative
                .iter()
                .min_by_key(|(_, value)| value.retry_after)
                .map(|(key, _)| key.clone())
            {
                state.negative.remove(&oldest);
            }
        }
        state.negative.insert(selector, record.clone());
        record
    }
    pub(crate) fn clear_failure(&self, selector: &Selector) {
        self.state().negative.remove(selector);
    }
    /// A page cap only cools down the same wide prefix. A narrower start
    /// timestamp (or another selector) remains admissible.
    pub(crate) fn admit_prefix(
        &self,
        selector: &Selector,
        start_ts: i64,
        now: SystemTime,
        revision: &str,
    ) -> Result<(), NegativeRecord> {
        let key = (selector.clone(), start_ts);
        let mut state = self.state();
        let Some(record) = state.prefix_negative.get(&key).cloned() else {
            return Ok(());
        };
        if record.revision != revision || now >= record.retry_after {
            if record.revision != revision {
                state.prefix_negative.remove(&key);
            }
            return Ok(());
        }
        Err(record)
    }
    pub(crate) fn record_page_cap(
        &self,
        selector: Selector,
        start_ts: i64,
        missing_end_ts_exclusive: i64,
        now: SystemTime,
        revision: &str,
    ) -> NegativeRecord {
        let mut state = self.state();
        let key = (selector, start_ts);
        if state.prefix_negative.len() >= NEGATIVE_MAX && !state.prefix_negative.contains_key(&key)
        {
            if let Some(oldest) = state
                .prefix_negative
                .iter()
                .min_by_key(|(_, value)| value.retry_after)
                .map(|(key, _)| key.clone())
            {
                state.prefix_negative.remove(&oldest);
            }
        }
        let record = NegativeRecord {
            reason: "page_cap".into(),
            retry_after: now + Duration::from_secs(300),
            revision: revision.into(),
            failures: 1,
            missing_end_ts_exclusive: Some(missing_end_ts_exclusive),
        };
        state.prefix_negative.insert(key, record.clone());
        record
    }
    pub(crate) fn clear_page_cap(&self, selector: &Selector, start_ts: i64) {
        self.state()
            .prefix_negative
            .remove(&(selector.clone(), start_ts));
    }
    #[cfg(test)]
    pub(crate) fn expire_current_for_test(&self, selector: &Selector) {
        let mut s = self.state();
        if let Some(generation) = s.latest.get(selector).cloned() {
            if let Some(entry) = s.entries.get_mut(&Key {
                selector: selector.clone(),
                source_generation: generation,
            }) {
                entry.provenance.expires_at = SystemTime::UNIX_EPOCH;
            }
        }
    }
    #[cfg(test)]
    pub(crate) fn remove_symbol_for_test(&self, symbol: &str) {
        let mut state = self.state();
        let keys: Vec<_> = state
            .entries
            .keys()
            .filter(|key| key.selector.symbol == symbol)
            .cloned()
            .collect();
        for key in keys {
            Self::remove_locked(&mut state, &key);
        }
        state.negative.retain(|key, _| key.symbol != symbol);
        state
            .prefix_negative
            .retain(|(key, _), _| key.symbol != symbol);
    }
}
impl<'a, V: Clone> Reservation<'a, V> {
    pub(crate) fn commit(
        mut self,
        key: Key,
        provenance: Provenance,
        value: V,
        actual_bytes: usize,
    ) -> Result<(), Unavailable> {
        let mut state = self.cache.state();
        let reserved = state.reservations.remove(&self.token).unwrap_or(0);
        state.metrics.reserved_bytes = state.metrics.reserved_bytes.saturating_sub(reserved);
        if let Some(pin) = self.pinned.take() {
            if let Some(e) = state.entries.get_mut(&pin) {
                e.pins = e.pins.saturating_sub(1);
            }
        }
        if actual_bytes > ITEM_BYTES {
            state.metrics.rejected += 1;
            self.finished = true;
            return Err(Unavailable::ItemLimit);
        }
        if provenance.axis != key.selector.session
            || provenance.trading_date != key.selector.trading_date
            || provenance.period != key.selector.period
            || provenance.source_generation != key.source_generation
            || key.source_generation.is_empty()
        {
            state.metrics.rejected += 1;
            self.finished = true;
            return Err(Unavailable::AxisMismatch);
        }
        if !ProviderMinuteCache::<V>::evict_for(&mut state, actual_bytes) {
            state.metrics.rejected += 1;
            self.finished = true;
            return Err(Unavailable::TotalLimit);
        }
        if let Some(old) = state.entries.remove(&key) {
            state.metrics.used_bytes = state.metrics.used_bytes.saturating_sub(old.bytes);
        }
        state.tick += 1;
        let lru = state.tick;
        state.metrics.used_bytes += actual_bytes;
        state
            .latest
            .insert(key.selector.clone(), key.source_generation.clone());
        state.entries.insert(
            key,
            Entry {
                value,
                provenance,
                bytes: actual_bytes,
                lru,
                pins: 0,
            },
        );
        self.finished = true;
        Ok(())
    }
}
impl<V> Drop for Reservation<'_, V> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let mut state = self
            .cache
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(bytes) = state.reservations.remove(&self.token) {
            state.metrics.reserved_bytes = state.metrics.reserved_bytes.saturating_sub(bytes);
        }
        if let Some(pin) = self.pinned.take() {
            if let Some(e) = state.entries.get_mut(&pin) {
                e.pins = e.pins.saturating_sub(1);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::time::Duration;
    fn selector(symbol: &str) -> Selector {
        Selector {
            market: "kr".into(),
            session: "krx".into(),
            symbol: symbol.into(),
            period: "1m".into(),
            trading_date: "2026-09-20".into(),
        }
    }
    fn put(
        cache: &ProviderMinuteCache<Vec<u8>>,
        symbol: &str,
        generation: &str,
        bytes: usize,
        now: SystemTime,
    ) -> Key {
        let selector = selector(symbol);
        let key = Key {
            selector: selector.clone(),
            source_generation: generation.into(),
        };
        let provenance = Provenance {
            axis: "krx".into(),
            trading_date: selector.trading_date.clone(),
            period: "1m".into(),
            source_generation: generation.into(),
            acquired_at: now,
            expires_at: now + Duration::from_secs(20),
            retain_until: None,
        };
        cache
            .reserve(bytes, None)
            .unwrap()
            .commit(key.clone(), provenance, vec![1], bytes)
            .unwrap();
        key
    }
    #[test]
    fn n16_d1_caps_expiry_generation_lru_and_restart() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let cache = ProviderMinuteCache::default();
        let first = put(&cache, "A", "g1", 16 << 20, now);
        assert!(cache.reserve((16 << 20) + 1, None).is_err());
        assert!(cache
            .get_exact(&first, now + Duration::from_secs(19))
            .is_ok());
        assert_eq!(
            cache
                .get_exact(&first, now + Duration::from_secs(20))
                .unwrap_err(),
            Unavailable::Expired
        );
        let old = put(&cache, "A", "g1", 16 << 20, now);
        let _new = put(&cache, "A", "g2", 16 << 20, now);
        assert_eq!(
            cache.get_exact(&old, now).unwrap_err(),
            Unavailable::GenerationMismatch
        );
        let b = put(&cache, "B", "g1", 16 << 20, now);
        let pin = cache.reserve(16 << 20, Some(&b)).unwrap();
        put(&cache, "C", "g1", 16 << 20, now);
        put(&cache, "D", "g1", 16 << 20, now);
        drop(pin);
        let m = cache.metrics();
        assert!(m.used_bytes <= TOTAL_BYTES && m.reserved_bytes == 0 && m.evictions > 0);
        let restarted: ProviderMinuteCache<Vec<u8>> = ProviderMinuteCache::default();
        assert_eq!(
            restarted.get_current(&selector("B"), now).unwrap_err(),
            Unavailable::MissingAuthority
        );
    }

    #[test]
    fn n15_e_policy_binds_evidence_and_only_sampled_slots() {
        const EVIDENCE: &str =
            include_str!("../../contracts/fixtures/n15-supply-nflx-20260806-07.json");
        assert_eq!(
            format!("{:x}", Sha256::digest(EVIDENCE.as_bytes())),
            supply_evidence_sha256()
        );
        assert_eq!(supply_revision(), "n15-e-supply-v1-nflx-20260806-07");
        let artifact: serde_json::Value = serde_json::from_str(SUPPLY_POLICY_JSON).unwrap();
        assert_eq!(artifact["schema_version"], 1);
        assert_eq!(artifact["provider"], "LS");
        assert_eq!(artifact["tr"], "g3203");
        assert_eq!(artifact["symbols"], serde_json::json!(["NFLX"]));
        assert_eq!(artifact["period"], "1m");
        assert_eq!(
            artifact["evidence"]["path"],
            "apps/open-trading-api/contracts/fixtures/n15-supply-nflx-20260806-07.json"
        );
        for window in artifact["windows"].as_array().unwrap() {
            assert_eq!(window["valid_date_from"], window["trading_date"]);
            assert_eq!(window["valid_date_through"], window["trading_date"]);
            for (field, epoch) in [
                ("utc_start", "start_ts"),
                ("utc_end_exclusive", "end_ts_exclusive"),
            ] {
                let parsed =
                    chrono::DateTime::parse_from_rfc3339(window[field].as_str().unwrap()).unwrap();
                assert_eq!(parsed.timestamp(), window[epoch].as_i64().unwrap());
            }
        }
        let after = unavailable_window(
            "LS",
            "g3203",
            "NFLX",
            "1m",
            "2026-08-06",
            1786053600,
            1786053660,
        )
        .unwrap();
        assert_eq!(after.id, "nflx-20260806-after");
        assert_eq!(after.end_ts_exclusive - after.start_ts, 119 * 60);
        let daytime = unavailable_window(
            "LS",
            "g3203",
            "NFLX",
            "1m",
            "2026-08-07",
            1786087200,
            1786087260,
        )
        .unwrap();
        assert_eq!(daytime.end_ts_exclusive - daytime.start_ts, 40 * 60);
        for (provider, tr, symbol, period, date, start, end) in [
            (
                "LS",
                "g3204",
                "NFLX",
                "1m",
                "2026-08-06",
                1786053600,
                1786053660,
            ),
            (
                "LS",
                "g3203",
                "AAPL",
                "1m",
                "2026-08-06",
                1786053600,
                1786053660,
            ),
            (
                "LS",
                "g3203",
                "NFLX",
                "3m",
                "2026-08-06",
                1786053600,
                1786053660,
            ),
            (
                "LS",
                "g3203",
                "NFLX",
                "1m",
                "2026-12-06",
                1786053600,
                1786053660,
            ),
            (
                "LS",
                "g3203",
                "NFLX",
                "1m",
                "2026-08-06",
                1786060740,
                1786060800,
            ),
            (
                "LS",
                "g3203",
                "NFLX",
                "1m",
                "2026-08-06",
                1786053540,
                1786053660,
            ),
        ] {
            assert!(unavailable_window(provider, tr, symbol, period, date, start, end).is_none());
        }
    }

    #[test]
    fn n15_e_negative_cache_retries_and_revision_release() {
        let cache: ProviderMinuteCache<u8> = ProviderMinuteCache::default();
        let key = selector("NFLX");
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let first = cache.record_failure(key.clone(), "transport", now, supply_revision());
        assert_eq!(first.failures, 1);
        assert_eq!(first.retry_after, now + Duration::from_secs(5));
        assert!(cache.admit(&key, now, supply_revision()).is_err());
        assert!(cache
            .admit(&selector("AAPL"), now, supply_revision())
            .is_ok());
        assert!(cache
            .admit(&key, now + Duration::from_secs(5), supply_revision())
            .is_ok());
        let second = cache.record_failure(key.clone(), "transport", now, supply_revision());
        assert_eq!(second.failures, 2);
        assert_eq!(second.retry_after, now + Duration::from_secs(10));
        for expected in [20, 40, 60, 60] {
            let last = cache.record_failure(key.clone(), "transport", now, supply_revision());
            assert_eq!(last.retry_after, now + Duration::from_secs(expected));
        }
        assert!(cache.admit(&key, now, "corrected-policy-revision").is_ok());
        assert!(cache.admit(&key, now, supply_revision()).is_ok());
    }

    #[test]
    fn n15_e_page_cap_only_cools_down_same_prefix() {
        let cache: ProviderMinuteCache<u8> = ProviderMinuteCache::default();
        let selector = selector("NFLX");
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        cache.record_page_cap(selector.clone(), 100, 200, now, supply_revision());
        assert_eq!(
            cache
                .admit_prefix(&selector, 100, now, supply_revision())
                .unwrap_err()
                .retry_after,
            now + Duration::from_secs(300)
        );
        assert_eq!(
            cache
                .admit_prefix(&selector, 100, now, supply_revision())
                .unwrap_err()
                .missing_end_ts_exclusive,
            Some(200)
        );
        assert!(cache
            .admit_prefix(
                &selector,
                100,
                now + Duration::from_secs(300),
                supply_revision()
            )
            .is_ok());
        assert!(cache
            .admit_prefix(&selector, 101, now, supply_revision())
            .is_ok());
        assert!(cache.admit_prefix(&selector, 100, now, "revised").is_ok());
        cache.record_page_cap(selector.clone(), 100, 200, now, supply_revision());
        cache.clear_page_cap(&selector, 100);
        assert!(cache
            .admit_prefix(&selector, 100, now, supply_revision())
            .is_ok());
    }
}
