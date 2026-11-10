//! OHLCV candle type — shared by indicators, DSL evaluator, and the KIS quote
//! parser. Timestamps are unix-second epochs.

use serde::{Deserialize, Serialize};

/// 국장 표준시(KST, UTC+9) 오프셋.
pub const KST_OFFSET_SECONDS: i64 = 9 * 3600;

/// KST 벽시계(연·월·일·시·분·초)를 **진짜 UTC epoch** 로 바꾼다.
///
/// KIS/LS 가 주는 `20260504` / `153000` 은 KST 벽시계다. 이를 `NaiveDateTime`
/// 으로 파싱해 `and_utc()` 하면 "이 값이 UTC 였다" 고 선언하는 셈이라 실제보다
/// 9시간 앞선 epoch 가 나온다. 그렇게 저장된 값은 `now()` 와 비교하는 순간
/// 어긋나고, 미장(ET + DST)을 같은 저장소에 넣으면 규약 자체가 성립하지 않는다.
///
/// 저장·비교·전달에 쓰는 모든 캔들 ts 는 이 함수를 거쳐 절대 시각이 되어야 한다.
pub fn kst_naive_to_epoch(naive: chrono::NaiveDateTime) -> i64 {
    naive.and_utc().timestamp() - KST_OFFSET_SECONDS
}

/// Calculation availability of a provider date label, independent of calendar proof.
/// W/M/Y become visible at the last date's daily clock, including weekends.
pub(crate) fn period_available_at(ts: i64, timeframe: &str, is_us: bool) -> Result<i64, String> {
    use chrono::{Datelike, Duration, TimeZone};
    let date = chrono::DateTime::from_timestamp(ts, 0)
        .ok_or("invalid period timestamp")?.date_naive();
    let last = match timeframe {
        "W" | "1w" => date + Duration::days(6 - i64::from(date.weekday().num_days_from_monday())),
        "M" | "1mo" => chrono::NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
            .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
            .and_then(|d| d.pred_opt()).ok_or("period overflow")?,
        "Y" | "1y" => chrono::NaiveDate::from_ymd_opt(date.year(), 12, 31).ok_or("period overflow")?,
        "D" | "1d" => date,
        _ => return Ok(ts),
    };
    if is_us {
        chrono_tz::America::New_York.from_local_datetime(&last.and_hms_opt(16, 0, 0).unwrap())
            .single().map(|at| at.timestamp()).ok_or("invalid US period clock".into())
    } else {
        Ok(last.and_hms_opt(16, 0, 0).unwrap().and_utc().timestamp())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Candle {
    pub ts: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

impl Candle {
    pub fn new(ts: i64, open: f64, high: f64, low: f64, close: f64, volume: f64) -> Self {
        Self {
            ts,
            open,
            high,
            low,
            close,
            volume,
        }
    }
}

/// Sorted in-memory candle store keyed by stock code. N13-F4 makes this legacy
/// shared cache participate in the same resident budget as confirmed history.
/// The index keeps weak references: the combined budget owns residency and a
/// consumer pin keeps an evicted allocation charged until the pin is released.
///
/// N13-R3d: an entry may carry the physical generation of the proof-bearing
/// historical load that produced it. The generation lives in the same index
/// slot as the value, so any later untagged `put` for the key replaces both
/// and a proven lookup can never pair a newer generation with an older value.
/// It is boxed so untagged entries pay one pointer, and every entry is charged
/// with its real slot size plus any generation it owns (see
/// [`store_entry_bookkeeping_bytes`]); counting only tagged entries or only the
/// weak handle was rejected because the combined N13-F4 budget would undercount.
pub struct CandleStore {
    inner: std::sync::Arc<std::sync::RwLock<std::collections::HashMap<String, CandleStoreEntry>>>,
    budget: crate::candle_cache_budget::SharedCandleBudget,
}

#[derive(Clone)]
struct CandleStoreEntry {
    candles: crate::candle_cache_budget::WeakCandles,
    generation: Option<Box<crate::historical_reader::HistoricalGeneration>>,
}

/// Budget charge for one index slot beyond the candle rows themselves: the
/// key (owned twice, once by the eviction cleanup), the map's key/value slot
/// layout, a fixed allocator/map allowance, and a boxed generation's owned
/// bytes when present.
pub(crate) fn store_entry_bookkeeping_bytes(
    code: &str,
    generation: Option<&crate::historical_reader::HistoricalGeneration>,
) -> usize {
    code.len()
        .saturating_mul(2)
        .saturating_add(std::mem::size_of::<String>())
        .saturating_add(std::mem::size_of::<CandleStoreEntry>())
        .saturating_add(128)
        .saturating_add(generation.map_or(0, |generation| generation.owned_bytes()))
}

impl CandleStore {
    pub fn new() -> Self {
        Self::with_budget(crate::candle_cache_budget::SharedCandleBudget::new())
    }

    pub(crate) fn with_budget(budget: crate::candle_cache_budget::SharedCandleBudget) -> Self {
        Self {
            inner: std::sync::Arc::new(std::sync::RwLock::new(std::collections::HashMap::new())),
            budget,
        }
    }

    pub fn put(
        &self,
        code: &str,
        candles: Vec<Candle>,
    ) -> Result<(), crate::candle_cache_budget::CacheBudgetError> {
        self.put_entry(code, candles, None)
    }

    /// Publish a value derived from one proof-bearing historical load together
    /// with that load's physical generation (N13-R3d).
    #[allow(dead_code)] // Unused by the standalone N13-F4 release harness.
    pub(crate) fn put_proven(
        &self,
        code: &str,
        candles: Vec<Candle>,
        generation: crate::historical_reader::HistoricalGeneration,
    ) -> Result<(), crate::candle_cache_budget::CacheBudgetError> {
        self.put_entry(code, candles, Some(generation))
    }

    fn put_entry(
        &self,
        code: &str,
        candles: Vec<Candle>,
        generation: Option<crate::historical_reader::HistoricalGeneration>,
    ) -> Result<(), crate::candle_cache_budget::CacheBudgetError> {
        // The eviction cleanup owns a second copy of the key until this
        // resident is removed, so both copies participate in the budget.
        let bookkeeping_bytes = store_entry_bookkeeping_bytes(code, generation.as_ref());
        let pin = self.budget.admit(candles, bookkeeping_bytes)?;
        let weak = pin.downgrade();
        let key = code.to_string();
        let previous = self.inner.write().unwrap().insert(
            key.clone(),
            CandleStoreEntry {
                candles: weak.clone(),
                generation: generation.map(Box::new),
            },
        );
        if let Some(previous) = previous {
            self.budget.remove(&previous.candles);
        }
        let entries = std::sync::Arc::downgrade(&self.inner);
        let indexed = weak.clone();
        self.budget.register_index_cleanup(&weak, move || {
            let Some(entries) = entries.upgrade() else {
                return;
            };
            let mut entries = entries.write().unwrap();
            if entries
                .get(&key)
                .is_some_and(|current| current.candles.same_allocation(&indexed))
            {
                entries.remove(&key);
            }
        });
        Ok(())
    }

    pub(crate) fn get(&self, code: &str) -> Option<crate::candle_cache_budget::PinnedCandles> {
        let weak = self
            .inner
            .read()
            .unwrap()
            .get(code)
            .map(|entry| entry.candles.clone())?;
        self.pin_weak(code, &weak)
    }

    /// N13-R3d: return a value only when it was published with a physical
    /// generation that is still current. Untagged values (legacy writers,
    /// live overlays) and changed/deleted/conflicted files are misses; the
    /// caller then goes through the canonical proof-bearing loader. The check
    /// is metadata/WAL only — no historical CSV read or content hash.
    /// The returned generation is the one bound to the returned value.
    #[allow(dead_code)] // Unused by the standalone N13-F4 release harness.
    pub(crate) fn get_proven(
        &self,
        code: &str,
    ) -> Option<(
        crate::candle_cache_budget::PinnedCandles,
        crate::historical_reader::HistoricalGeneration,
    )> {
        let entry = self.inner.read().unwrap().get(code).cloned()?;
        let generation = *entry.generation?;
        if !generation.is_current() {
            return None;
        }
        Some((self.pin_weak(code, &entry.candles)?, generation))
    }

    fn pin_weak(
        &self,
        code: &str,
        weak: &crate::candle_cache_budget::WeakCandles,
    ) -> Option<crate::candle_cache_budget::PinnedCandles> {
        let pinned = self.budget.pin(weak);
        if pinned.is_none() {
            let mut entries = self.inner.write().unwrap();
            if entries
                .get(code)
                .is_some_and(|current| current.candles.same_allocation(weak))
            {
                entries.remove(code);
            }
        }
        pinned
    }

    #[allow(dead_code)] // Used by the standalone N13-F4 release harness.
    pub(crate) fn index_entries(&self) -> usize {
        self.inner.read().unwrap().len()
    }
}

impl Default for CandleStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod kst_epoch_tests {
    use super::*;

    /// 캔들 ts 는 **진짜 UTC epoch**(절대 시각)여야 한다.
    ///
    /// 2026-07-30 정규화 이전에는 KIS/LS 가 준 KST 벽시계를 `and_utc()` 로
    /// 감싸 실제보다 9시간 앞선 값을 저장했다. 그 상태로는 `now()` 와 비교하면
    /// 어긋나고, 미장(ET + DST)을 같은 저장소에 넣으면 규약이 성립하지 않는다.
    #[test]
    fn kst_wall_clock_becomes_true_utc_epoch() {
        // 2026-05-04 09:00 KST = 2026-05-04 00:00 UTC
        let naive = chrono::NaiveDate::from_ymd_opt(2026, 5, 4)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let ts = kst_naive_to_epoch(naive);

        let expected = chrono::DateTime::parse_from_rfc3339("2026-05-04T00:00:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(ts, expected, "KST 09:00 은 UTC 00:00 이어야 한다");

        // UTC 로 읽으면 00시, KST 로 읽으면 09시.
        let as_utc = chrono::DateTime::from_timestamp(ts, 0).unwrap();
        assert_eq!(as_utc.format("%H").to_string(), "00");
        let kst = crate::util::kst_offset();
        assert_eq!(
            as_utc.with_timezone(&kst).format("%H").to_string(),
            "09",
            "KST 로 읽으면 장 시작 시각이어야 한다"
        );
    }

    /// 장 마감(15:30 KST)이 날짜를 넘지 않아야 한다 — 종전에는 다음날 00:30 이
    /// 되어 하루가 두 날짜로 쪼개졌다.
    #[test]
    fn market_close_stays_on_the_same_kst_day() {
        let naive = chrono::NaiveDate::from_ymd_opt(2026, 5, 4)
            .unwrap()
            .and_hms_opt(15, 30, 0)
            .unwrap();
        let ts = kst_naive_to_epoch(naive);
        let kst = crate::util::kst_offset();
        let back = chrono::DateTime::from_timestamp(ts, 0)
            .unwrap()
            .with_timezone(&kst);
        assert_eq!(
            back.format("%Y-%m-%d %H:%M").to_string(),
            "2026-05-04 15:30"
        );
    }
}

#[cfg(test)]
mod timeframe_convention_tests {
    /// **두 규약이 공존한다. 섞으면 안 된다.**
    ///
    ///   * 분봉 ts = 진짜 UTC epoch(절대 시각). `kst_naive_to_epoch` 를 쓴다.
    ///   * 일봉/주/월/년 ts = 그 날짜의 **UTC 자정**(날짜 표현). 오프셋을 주지 않는다.
    ///
    /// 일봉에 KST 오프셋을 주면 `toISOString().slice(0, 10)` 로 날짜를 뽑는
    /// 차트가 하루씩 밀리고, 주/월 집계 경계도 어긋난다. 반대로 분봉을 UTC
    /// 자정 규약으로 두면 장 시간이 9시간 밀려 하루가 두 날짜로 쪼개진다.
    #[test]
    fn daily_stays_utc_midnight_while_minute_is_absolute() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 5, 4).unwrap();

        // 일봉: UTC 자정 그대로.
        let daily_ts = day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        assert_eq!(
            chrono::DateTime::from_timestamp(daily_ts, 0)
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-05-04 00:00",
            "일봉을 UTC 로 읽으면 그 날짜의 자정이어야 한다"
        );

        // 분봉: KST 09:00 → UTC 00:00 (절대 시각).
        let minute_ts = super::kst_naive_to_epoch(day.and_hms_opt(9, 0, 0).unwrap());
        assert_eq!(
            minute_ts, daily_ts,
            "KST 09:00 은 그날 UTC 자정과 같은 순간이다"
        );

        // 장 마감 15:30 KST 는 같은 날 06:30 UTC — 날짜를 넘지 않는다.
        let close_ts = super::kst_naive_to_epoch(day.and_hms_opt(15, 30, 0).unwrap());
        assert_eq!(
            chrono::DateTime::from_timestamp(close_ts, 0)
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-05-04 06:30"
        );
    }
}

#[cfg(test)]
mod store_entry_budget_tests {
    use super::*;
    use crate::candle_cache_budget::{SharedCandleBudget, WeakCandles};
    use crate::historical_reader::{
        AssetClass, HistoricalAuthorityProof, HistoricalCandleCache, HistoricalGeneration,
        HistoricalKey, HistoricalReadSnapshot,
    };

    fn generation_fixture() -> (std::path::PathBuf, HistoricalGeneration) {
        let root = std::env::temp_dir().join(format!(
            "n13-r3d-entry-budget-{}",
            crate::candle_wal::tx_id()
        ));
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let data_root = root.to_string_lossy().into_owned();
        let key = HistoricalKey {
            asset: AssetClass::IndexKr,
            market: "krx".into(),
            symbol: "001".into(),
            timeframe: "D".into(),
        };
        let path = key.store_path(&data_root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "1,9,10,8,9,1\n").unwrap();
        let snapshot =
            HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
        let (_, generation) = HistoricalCandleCache::new()
            .load_required_with_generation(&data_root, key, "probe", None, None, &snapshot, || {
                Ok(vec![Candle::new(1, 9.0, 10.0, 8.0, 9.0, 1.0)])
            })
            .unwrap();
        (root, generation)
    }

    fn rows(count: usize) -> Vec<Candle> {
        (0..count)
            .map(|index| Candle::new(index as i64 + 1, 1.0, 1.0, 1.0, 1.0, 1.0))
            .collect()
    }

    fn row_bytes(candles: &[Candle]) -> usize {
        std::mem::size_of_val(candles)
    }

    /// N13-R3d-fix R2: every slot is charged with its real layout. Untagged
    /// entries pay only the boxed-option pointer; tagged entries also pay the
    /// boxed generation's inline size and heap strings.
    #[test]
    fn n13_f4_r3d_entry_charge_matches_layout_for_untagged_and_tagged() {
        let (root, generation) = generation_fixture();
        assert_eq!(
            std::mem::size_of::<Option<Box<HistoricalGeneration>>>(),
            std::mem::size_of::<usize>(),
            "an absent generation costs one niche pointer"
        );
        assert_eq!(
            std::mem::size_of::<CandleStoreEntry>(),
            std::mem::size_of::<WeakCandles>() + std::mem::size_of::<usize>()
        );
        assert!(
            std::mem::size_of::<CandleStoreEntry>() < std::mem::size_of::<HistoricalGeneration>()
        );
        assert!(
            generation.owned_bytes()
                >= std::mem::size_of::<HistoricalGeneration>() + root.to_string_lossy().len()
        );

        let key = "J::__series__::kospi::1d";
        let untagged = key.len() * 2
            + std::mem::size_of::<String>()
            + std::mem::size_of::<CandleStoreEntry>()
            + 128;
        assert_eq!(store_entry_bookkeeping_bytes(key, None), untagged);
        assert_eq!(
            store_entry_bookkeeping_bytes(key, Some(&generation)),
            untagged + generation.owned_bytes()
        );

        let budget = SharedCandleBudget::with_limits(1 << 20, 1 << 19, 1 << 20);
        let store = CandleStore::with_budget(budget.clone());
        let values = rows(3);
        store.put(key, values.clone()).unwrap();
        assert_eq!(
            budget.metrics().charged_bytes,
            row_bytes(&values) + untagged
        );
        store
            .put_proven(key, values.clone(), generation.clone())
            .unwrap();
        println!(
            "N13-R3d entry charge untagged={} tagged={} entry_layout={} generation_owned={}",
            row_bytes(&values) + untagged,
            budget.metrics().charged_bytes,
            std::mem::size_of::<CandleStoreEntry>(),
            generation.owned_bytes()
        );
        assert_eq!(
            budget.metrics().charged_bytes,
            row_bytes(&values) + untagged + generation.owned_bytes(),
            "replacing the untagged slot releases its charge and charges the tagged one"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Many small untagged writers plus tagged and historical residents stay
    /// inside one combined high-water mark, and the resident charge equals the
    /// per-slot layout formula for exactly the surviving entries.
    #[test]
    fn n13_f4_r3d_many_small_entries_share_combined_budget() {
        let (root, generation) = generation_fixture();
        let budget = SharedCandleBudget::with_limits(8192, 4096, 8192);
        let store = CandleStore::with_budget(budget.clone());
        let mut expected = std::collections::HashMap::new();
        let mut historical = Vec::new();
        for index in 0..64 {
            let key = format!("legacy::{index:03}");
            let values = rows(1);
            let charge = row_bytes(&values) + store_entry_bookkeeping_bytes(&key, None);
            store.put(&key, values).unwrap();
            expected.insert(key, charge);
            if index % 8 == 7 {
                let key = format!("tagged::{index:03}");
                let values = rows(1);
                let charge =
                    row_bytes(&values) + store_entry_bookkeeping_bytes(&key, Some(&generation));
                store.put_proven(&key, values, generation.clone()).unwrap();
                expected.insert(key, charge);
                // A historical resident admitted through the same budget.
                historical.push(budget.admit(rows(4), 64).unwrap().downgrade());
            }
            assert!(budget.metrics().charged_bytes <= 8192, "high-water mark");
        }
        let metrics = budget.metrics();
        let surviving = expected
            .iter()
            .filter(|(key, _)| store.get(key).is_some())
            .map(|(_, charge)| *charge)
            .sum::<usize>();
        let historical_resident = historical
            .iter()
            .filter(|weak| budget.pin(weak).is_some())
            .count()
            * (row_bytes(&rows(4)) + 64);
        println!(
            "N13-R3d combined budget charged={} resident={} evictions={} legacy_indexes={} residents={}",
            metrics.charged_bytes,
            metrics.resident_bytes,
            metrics.evictions,
            store.index_entries(),
            metrics.resident_entries
        );
        assert!(metrics.evictions > 0, "small entries must force eviction");
        assert!(metrics.charged_bytes <= 8192);
        assert_eq!(metrics.resident_bytes, surviving + historical_resident);
        std::fs::remove_dir_all(root).unwrap();
    }
}
