//! N13-F4 combined resident budget for confirmed history and the legacy shared
//! candle cache.
//!
//! The budget owns the sole strong resident reference to each candle allocation.
//! Cache indexes keep weak references and evaluation jobs receive pins. Eviction
//! therefore removes residency without pretending that a still-pinned allocation
//! was freed; the charge is released only when the last `Arc` disappears. Cloning
//! a pin never charges the shared allocation twice. Each cache registers a direct
//! eviction cleanup after publishing its weak index entry, so index memory is
//! reclaimed on the product mutation path. Metrics-driven cleanup was rejected:
//! observation must not be required for bounded memory.

use std::collections::HashMap;
use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, Mutex, Weak};

use crate::candle::Candle;

pub(crate) const CACHE_BUDGET_HIGH_BYTES: usize = 268_435_456;
pub(crate) const CACHE_BUDGET_LOW_BYTES: usize = 214_748_364;
pub(crate) const CACHE_ENTRY_MAX_BYTES: usize = 67_108_864;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CacheBudgetMetrics {
    /// Unique allocations, including evicted allocations retained by job pins.
    pub charged_bytes: usize,
    /// Unique allocations still reachable as cache hits.
    pub resident_bytes: usize,
    /// Evicted allocations that remain alive only because a job holds a pin.
    pub pinned_evicted_bytes: usize,
    pub resident_entries: usize,
    pub evictions: u64,
    pub rejections: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CacheBudgetError {
    EntryTooLarge {
        requested_bytes: usize,
        max_entry_bytes: usize,
    },
    CapacityUnavailable {
        requested_bytes: usize,
        charged_bytes: usize,
        high_bytes: usize,
    },
}

impl fmt::Display for CacheBudgetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EntryTooLarge {
                requested_bytes,
                max_entry_bytes,
            } => write!(
                formatter,
                "candle_cache_entry_too_large: requested={requested_bytes} max={max_entry_bytes}"
            ),
            Self::CapacityUnavailable {
                requested_bytes,
                charged_bytes,
                high_bytes,
            } => write!(
                formatter,
                "candle_cache_capacity_unavailable: requested={requested_bytes} charged={charged_bytes} high={high_bytes}"
            ),
        }
    }
}

impl std::error::Error for CacheBudgetError {}

struct BudgetState {
    next_id: u64,
    clock: u64,
    charged_bytes: usize,
    residents: HashMap<u64, Resident>,
    evictions: u64,
    rejections: u64,
}

impl Default for BudgetState {
    fn default() -> Self {
        Self {
            next_id: 1,
            clock: 0,
            charged_bytes: 0,
            residents: HashMap::new(),
            evictions: 0,
            rejections: 0,
        }
    }
}

struct Resident {
    allocation: Arc<CandleAllocation>,
    last_access: u64,
    eviction_cleanup: Option<EvictionCleanup>,
}

type EvictionCleanup = Box<dyn FnOnce() + Send + 'static>;

struct BudgetInner {
    high_bytes: usize,
    low_bytes: usize,
    max_entry_bytes: usize,
    /// Serializes the eviction/reservation/insert sequence across both caches.
    admission: Mutex<()>,
    state: Mutex<BudgetState>,
}

struct CandleAllocation {
    id: u64,
    charge_bytes: usize,
    candles: Vec<Candle>,
    budget: Weak<BudgetInner>,
}

impl Drop for CandleAllocation {
    fn drop(&mut self) {
        let Some(budget) = self.budget.upgrade() else {
            return;
        };
        let mut state = budget.state.lock().unwrap();
        state.charged_bytes = state.charged_bytes.saturating_sub(self.charge_bytes);
    }
}

#[derive(Clone)]
pub(crate) struct SharedCandleBudget {
    inner: Arc<BudgetInner>,
}

impl Default for SharedCandleBudget {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedCandleBudget {
    pub(crate) fn new() -> Self {
        Self::with_limits(
            CACHE_BUDGET_HIGH_BYTES,
            CACHE_BUDGET_LOW_BYTES,
            CACHE_ENTRY_MAX_BYTES,
        )
    }

    pub(crate) fn with_limits(high_bytes: usize, low_bytes: usize, max_entry_bytes: usize) -> Self {
        assert!(low_bytes <= high_bytes);
        assert!(max_entry_bytes <= high_bytes);
        Self {
            inner: Arc::new(BudgetInner {
                high_bytes,
                low_bytes,
                max_entry_bytes,
                admission: Mutex::new(()),
                state: Mutex::new(BudgetState::default()),
            }),
        }
    }

    pub(crate) fn admit(
        &self,
        candles: Vec<Candle>,
        bookkeeping_bytes: usize,
    ) -> Result<PinnedCandles, CacheBudgetError> {
        let charge_bytes = candles
            .capacity()
            .saturating_mul(std::mem::size_of::<Candle>())
            .saturating_add(bookkeeping_bytes);
        if charge_bytes > self.inner.max_entry_bytes {
            let mut state = self.inner.state.lock().unwrap();
            state.rejections = state.rejections.saturating_add(1);
            drop(state);
            return Err(CacheBudgetError::EntryTooLarge {
                requested_bytes: charge_bytes,
                max_entry_bytes: self.inner.max_entry_bytes,
            });
        }

        let _admission = self.inner.admission.lock().unwrap();
        let needs_eviction = {
            let state = self.inner.state.lock().unwrap();
            state.charged_bytes.saturating_add(charge_bytes) > self.inner.high_bytes
        };
        if needs_eviction {
            loop {
                let victim = {
                    let mut state = self.inner.state.lock().unwrap();
                    let within_target = state.charged_bytes <= self.inner.low_bytes
                        && state.charged_bytes.saturating_add(charge_bytes)
                            <= self.inner.high_bytes;
                    if within_target {
                        None
                    } else {
                        let oldest = state
                            .residents
                            .iter()
                            .min_by_key(|(_, resident)| resident.last_access)
                            .map(|(id, _)| *id);
                        oldest.and_then(|id| {
                            let removed = state.residents.remove(&id);
                            if removed.is_some() {
                                state.evictions = state.evictions.saturating_add(1);
                            }
                            removed
                        })
                    }
                };
                let Some(mut victim) = victim else {
                    break;
                };
                if let Some(cleanup) = victim.eviction_cleanup.take() {
                    cleanup();
                }
                // Dropping outside the state lock lets the allocation return its
                // charge. A job pin keeps it charged, as required.
                drop(victim);
            }
        }

        let mut state = self.inner.state.lock().unwrap();
        if state.charged_bytes.saturating_add(charge_bytes) > self.inner.high_bytes {
            state.rejections = state.rejections.saturating_add(1);
            return Err(CacheBudgetError::CapacityUnavailable {
                requested_bytes: charge_bytes,
                charged_bytes: state.charged_bytes,
                high_bytes: self.inner.high_bytes,
            });
        }
        let id = state.next_id;
        state.next_id = state.next_id.saturating_add(1);
        state.clock = state.clock.saturating_add(1);
        let last_access = state.clock;
        let allocation = Arc::new(CandleAllocation {
            id,
            charge_bytes,
            candles,
            budget: Arc::downgrade(&self.inner),
        });
        state.charged_bytes = state.charged_bytes.saturating_add(charge_bytes);
        state.residents.insert(
            id,
            Resident {
                allocation: allocation.clone(),
                last_access,
                eviction_cleanup: None,
            },
        );
        Ok(PinnedCandles { allocation })
    }

    /// Bind the cache's weak index entry to this resident allocation.
    ///
    /// Admission and registration are separate because the cache must first
    /// publish its key. Serializing registration with admission closes the gap:
    /// if another admission already evicted the allocation, cleanup runs here.
    pub(crate) fn register_index_cleanup(
        &self,
        weak: &WeakCandles,
        cleanup: impl FnOnce() + Send + 'static,
    ) {
        let _admission = self.inner.admission.lock().unwrap();
        let mut state = self.inner.state.lock().unwrap();
        if let Some(resident) = state.residents.get_mut(&weak.id) {
            debug_assert!(resident.eviction_cleanup.is_none());
            resident.eviction_cleanup = Some(Box::new(cleanup));
            return;
        }
        drop(state);
        cleanup();
    }

    pub(crate) fn pin(&self, weak: &WeakCandles) -> Option<PinnedCandles> {
        let mut state = self.inner.state.lock().unwrap();
        state.clock = state.clock.saturating_add(1);
        let access = state.clock;
        let resident = state.residents.get_mut(&weak.id)?;
        let allocation = weak.allocation.upgrade()?;
        debug_assert!(Arc::ptr_eq(&resident.allocation, &allocation));
        resident.last_access = access;
        Some(PinnedCandles { allocation })
    }

    pub(crate) fn remove(&self, weak: &WeakCandles) {
        let removed = self.inner.state.lock().unwrap().residents.remove(&weak.id);
        drop(removed);
    }

    pub(crate) fn metrics(&self) -> CacheBudgetMetrics {
        let state = self.inner.state.lock().unwrap();
        let resident_bytes = state
            .residents
            .values()
            .map(|resident| resident.allocation.charge_bytes)
            .sum::<usize>();
        CacheBudgetMetrics {
            charged_bytes: state.charged_bytes,
            resident_bytes,
            pinned_evicted_bytes: state.charged_bytes.saturating_sub(resident_bytes),
            resident_entries: state.residents.len(),
            evictions: state.evictions,
            rejections: state.rejections,
        }
    }
}

pub(crate) struct PinnedCandles {
    allocation: Arc<CandleAllocation>,
}

impl fmt::Debug for PinnedCandles {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PinnedCandles")
            .field("id", &self.allocation.id)
            .field("charge_bytes", &self.allocation.charge_bytes)
            .field("len", &self.allocation.candles.len())
            .finish()
    }
}

impl Clone for PinnedCandles {
    fn clone(&self) -> Self {
        Self {
            allocation: self.allocation.clone(),
        }
    }
}

impl PinnedCandles {
    pub(crate) fn downgrade(&self) -> WeakCandles {
        WeakCandles {
            id: self.allocation.id,
            allocation: Arc::downgrade(&self.allocation),
        }
    }
}

impl Deref for PinnedCandles {
    type Target = [Candle];

    fn deref(&self) -> &Self::Target {
        &self.allocation.candles
    }
}

#[derive(Clone)]
pub(crate) struct WeakCandles {
    id: u64,
    allocation: Weak<CandleAllocation>,
}

impl WeakCandles {
    pub(crate) fn same_allocation(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candles(bytes: usize) -> Vec<Candle> {
        let rows = bytes.div_ceil(std::mem::size_of::<Candle>());
        (0..rows)
            .map(|index| Candle::new(index as i64 + 1, 1.0, 1.0, 1.0, 1.0, 0.0))
            .collect()
    }

    #[test]
    fn n13_f4_shared_arc_is_charged_once() {
        let budget = SharedCandleBudget::with_limits(4096, 2048, 4096);
        let pin = budget.admit(candles(960), 64).unwrap();
        let charged = budget.metrics().charged_bytes;
        let a = pin.clone();
        let b = pin.clone();
        assert_eq!(budget.metrics().charged_bytes, charged);
        assert_eq!(a.as_ptr(), b.as_ptr());
    }

    #[test]
    fn n13_f4_legacy_and_historical_share_one_eviction_budget() {
        let budget = SharedCandleBudget::with_limits(2048, 1024, 1800);
        let legacy = crate::candle::CandleStore::with_budget(budget.clone());
        legacy.put("legacy", candles(1200)).unwrap();
        assert!(legacy.get("legacy").is_some());

        let historical = budget.admit(candles(1200), 64).unwrap();
        assert!(
            legacy.get("legacy").is_none(),
            "historical admission must be able to evict a legacy resident"
        );
        assert!(budget.metrics().charged_bytes <= 2048);
        drop(historical);
    }

    #[test]
    fn n13_f4_evicted_pin_stays_charged_until_last_release() {
        let budget = SharedCandleBudget::with_limits(4096, 2048, 4096);
        let pin = budget.admit(candles(960), 64).unwrap();
        let weak = pin.downgrade();
        let clone = pin.clone();
        budget.remove(&weak);
        assert_eq!(budget.metrics().resident_bytes, 0);
        assert!(budget.metrics().pinned_evicted_bytes > 0);
        drop(pin);
        assert!(budget.metrics().charged_bytes > 0);
        drop(clone);
        assert_eq!(budget.metrics().charged_bytes, 0);
    }

    #[test]
    fn n13_f4_pinned_capacity_returns_typed_rejection() {
        let budget = SharedCandleBudget::with_limits(2048, 1024, 2048);
        let pin = budget.admit(candles(1200), 64).unwrap();
        let error = budget.admit(candles(1200), 64).unwrap_err();
        assert!(matches!(
            error,
            CacheBudgetError::CapacityUnavailable { .. }
        ));
        drop(pin);

        let too_large = budget.admit(candles(2200), 0).unwrap_err();
        assert!(matches!(too_large, CacheBudgetError::EntryTooLarge { .. }));
    }
}
