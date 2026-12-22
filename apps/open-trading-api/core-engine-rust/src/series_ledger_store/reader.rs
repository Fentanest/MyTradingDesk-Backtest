//! Fixed metadata snapshots with lazy, immutable pages and exact old listing.
//! New ACTIVE wins over old JSON even when corrupt. Receipt validation is
//! descriptive only: this foundation cannot write projection/ACK/CSV/proof.

use super::{
    format::{self, *},
    owner::{SharedLease, StoreHandle, Ticket},
    paths, ErrorKind, Result, StoreError,
};
use crate::data_integrity_ledger::{EligibilityEvidence, SeriesDateLedger, SeriesLedgerSeries};
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    io::{BufReader, Read},
    rc::Rc,
    sync::Mutex,
};

#[cfg(test)]
pub(crate) static TEST_PAGE_CACHE_DECODES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
pub(crate) static TEST_COORDINATE_CACHE_DECODES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
thread_local! {
    /// Deterministic reuse counters: `ReadView::open` calls and full
    /// `ReadView::coordinate` JSON decodes on this thread.
    pub(crate) static TEST_READ_VIEW_OPENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static TEST_COORDINATE_DECODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static TEST_PAGE_BUSY: RefCell<BTreeMap<usize, usize>> = const { RefCell::new(BTreeMap::new()) };
}

#[cfg(test)]
pub(crate) struct TestPageBusyGuard(usize);
#[cfg(test)]
impl Drop for TestPageBusyGuard {
    fn drop(&mut self) {
        TEST_PAGE_BUSY.with(|busy| {
            busy.borrow_mut().remove(&self.0);
        });
    }
}
/// Test-only deterministic `GenerationBusy` injection for one metadata page.
#[cfg(test)]
pub(crate) fn test_inject_page_busy(index: usize, times: usize) -> TestPageBusyGuard {
    TEST_PAGE_BUSY.with(|busy| {
        busy.borrow_mut().insert(index, times);
    });
    TestPageBusyGuard(index)
}
#[cfg(test)]
fn test_take_page_busy(index: usize) -> bool {
    TEST_PAGE_BUSY.with(|busy| {
        let mut busy = busy.borrow_mut();
        match busy.get_mut(&index) {
            Some(remaining) if *remaining > 0 => {
                *remaining -= 1;
                true
            }
            _ => false,
        }
    })
}
#[cfg(test)]
pub(crate) fn test_page_cache_contains(h: &StoreHandle, key: &str) -> bool {
    h.page_cache
        .lock()
        .map(|cache| cache.entries.iter().any(|entry| entry.0 == key))
        .unwrap_or(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreSelection {
    Legacy,
    NoStore,
    New,
}
/// Disk reads and root digest check for the active generation, done before
/// `h.parse` is taken so file I/O and SHA-256 never serialize concurrent
/// views/admissions behind the parser mutex.
fn pre_read_active_and_root(
    h: &StoreHandle,
) -> Result<Option<(paths::ReadFile, paths::ReadFile)>> {
    if !h.namespace.entry_exists("ACTIVE.json")? {
        return Ok(None);
    }
    let active_raw = h
        .namespace
        .read("ACTIVE.json", h.uid, h.caps.max_metadata_root_bytes)?;
    let (peek, _) = decode_active(&active_raw.bytes, &h.caps)?;
    if peek.metadata_root_ref != paths::root_ref(&peek.ledger_epoch, peek.metadata_generation) {
        return Err(StoreError::new(ErrorKind::InvalidPath, "active root ref"));
    }
    let root_raw = h.namespace.read(
        &peek.metadata_root_ref,
        h.uid,
        h.caps.max_metadata_root_bytes,
    )?;
    if root_raw.sha256 != peek.metadata_root_sha256 {
        return Err(format::invalid("metadata root digest"));
    }
    Ok(Some((active_raw, root_raw)))
}
/// Decoded and bound ACTIVE/root pair with the retained-size charges.
pub(crate) struct DecodedRoot {
    active: ActiveV2,
    root: MetadataRootV2,
    active_bytes: usize,
    root_bytes: usize,
}
impl DecodedRoot {
    pub(crate) fn root(&self) -> &MetadataRootV2 {
        &self.root
    }
}
pub(crate) struct RootCacheEntry {
    active_sha256: String,
    root_sha256: String,
    decoded: std::sync::Arc<DecodedRoot>,
}
/// Content-addressed: the key is the SHA-256 of the exact on-disk bytes (read
/// before `h.parse`), so any changed or damaged byte misses and is fully
/// re-decoded and re-validated. `caps` is fixed per handle.
pub(crate) fn root_cache_hit(
    h: &StoreHandle,
    active_raw: &paths::ReadFile,
    root_raw: &paths::ReadFile,
) -> Option<std::sync::Arc<DecodedRoot>> {
    let cache = h.root_cache.lock().ok()?;
    let entry = cache.as_ref()?;
    (entry.active_sha256 == active_raw.sha256 && entry.root_sha256 == root_raw.sha256)
        .then(|| entry.decoded.clone())
}
/// A cache hit never touches `h.parse`; only a miss takes the parser.
fn decode_root_pair(
    h: &StoreHandle,
    active_raw: &paths::ReadFile,
    root_raw: &paths::ReadFile,
) -> Result<std::sync::Arc<DecodedRoot>> {
    if let Some(hit) = root_cache_hit(h, active_raw, root_raw) {
        return Ok(hit);
    }
    let parse = h.acquire_parse_op("decode_root")?;
    let decoded = decode_root_pair_parse_held(h, active_raw, root_raw)?;
    drop(parse);
    Ok(decoded)
}
/// Caller already holds `h.parse` (e.g. `select`); never re-enters the lock.
fn decode_root_pair_parse_held(
    h: &StoreHandle,
    active_raw: &paths::ReadFile,
    root_raw: &paths::ReadFile,
) -> Result<std::sync::Arc<DecodedRoot>> {
    if let Some(hit) = root_cache_hit(h, active_raw, root_raw) {
        return Ok(hit);
    }
    let (active, active_bytes) = decode_active(&active_raw.bytes, &h.caps)?;
    let (root, root_bytes) = decode_root(&root_raw.bytes, &h.caps)?;
    validate_root(&active, &root)?;
    let decoded = std::sync::Arc::new(DecodedRoot {
        active,
        root,
        active_bytes,
        root_bytes,
    });
    if let Ok(mut cache) = h.root_cache.lock() {
        *cache = Some(RootCacheEntry {
            active_sha256: active_raw.sha256.clone(),
            root_sha256: root_raw.sha256.clone(),
            decoded: decoded.clone(),
        });
    }
    Ok(decoded)
}
/// Content-addressed decode cache with a strict entry-count AND byte-sum bound
/// (LRU eviction). Entries are only decoded bytes of SHA-256-verified files;
/// validation and budget reservations always re-run on the caller.
pub(crate) struct DecodeCache<T> {
    entries: Vec<(String, std::sync::Arc<T>, usize)>,
    total_bytes: usize,
}
impl<T> DecodeCache<T> {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            total_bytes: 0,
        }
    }
    fn get(&mut self, key: &str) -> Option<std::sync::Arc<T>> {
        let index = self.entries.iter().position(|e| e.0 == key)?;
        let entry = self.entries.remove(index);
        let value = entry.1.clone();
        self.entries.push(entry);
        Some(value)
    }
    fn insert(
        &mut self,
        key: &str,
        value: std::sync::Arc<T>,
        bytes: usize,
        max_entries: usize,
        byte_cap: usize,
    ) {
        if bytes > byte_cap {
            return;
        }
        if let Some(index) = self.entries.iter().position(|e| e.0 == key) {
            self.total_bytes -= self.entries.remove(index).2;
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= max_entries || self.total_bytes + bytes > byte_cap)
        {
            self.total_bytes -= self.entries.remove(0).2;
        }
        self.total_bytes += bytes;
        self.entries.push((key.to_owned(), value, bytes));
    }
}
/// Decoded page cache value: the shared immutable page Arc plus the existing
/// parse-budget charge returned to `h.metadata.reserve` on every hit/miss.
pub(crate) struct PageCacheValue {
    page: std::sync::Arc<MetadataPageV2>,
    parse_bytes: usize,
}
pub(crate) type PageCache = DecodeCache<PageCacheValue>;
pub(crate) type CoordinateCache = DecodeCache<(CoordinateEnvelopeV2, usize)>;
const PAGE_CACHE_ENTRIES: usize = 256;
const COORDINATE_CACHE_ENTRIES: usize = 16;
const COORDINATE_CACHE_BYTES_MAX: usize = 4 * 1024 * 1024;
pub(crate) const LISTING_PAGE_BUSY_BACKOFF_MS: &[u64] = &[20, 50, 100];
/// Exact retained memory of a decoded page: struct, Vec allocation, every
/// owned string length, and eligibility string bytes. Parse-time accounting
/// (the `usize` returned by `decode_page`) is deliberately separate.
pub(crate) fn retained_page_bytes(page: &MetadataPageV2) -> usize {
    std::mem::size_of::<MetadataPageV2>()
        + page.ledger_epoch.len()
        + page.bucket.len()
        + page.entries.capacity() * std::mem::size_of::<MetadataEntryV2>()
        + page
            .entries
            .iter()
            .map(|e| {
                e.asset.len()
                    + e.market.len()
                    + e.venue.len()
                    + e.symbol.len()
                    + e.timeframe.len()
                    + e.store_ref.len()
                    + e.payload_ref.len()
                    + eligibility_bytes(&e.eligibility)
            })
            .sum::<usize>()
}
fn page_cache_byte_cap(h: &StoreHandle) -> usize {
    (h.caps.max_metadata_lock_pin_cache_bytes * 3 / 4).max(1)
}
fn coordinate_cache_byte_cap(h: &StoreHandle) -> usize {
    (h.caps.max_hot_transient_bytes / 4).min(COORDINATE_CACHE_BYTES_MAX)
}
/// Decode (never validate) a page, reusing a prior decode of the exact same
/// SHA-256-verified bytes. Identity validation always re-runs on the caller.
pub(crate) fn decode_page_cached(
    h: &StoreHandle,
    raw: &paths::ReadFile,
) -> Result<(std::sync::Arc<MetadataPageV2>, usize)> {
    if let Ok(mut cache) = h.page_cache.lock() {
        if let Some(hit) = cache.get(&raw.sha256) {
            return Ok((hit.page.clone(), hit.parse_bytes));
        }
    }
    let parse = h.acquire_parse_op("decode_page")?;
    // Double-check under the parser so a concurrent miss for the same bytes
    // reuses the first decode instead of deserializing the same page twice.
    if let Ok(mut cache) = h.page_cache.lock() {
        if let Some(hit) = cache.get(&raw.sha256) {
            return Ok((hit.page.clone(), hit.parse_bytes));
        }
    }
    #[cfg(test)]
    TEST_PAGE_CACHE_DECODES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (page, parse_bytes) = decode_page(&raw.bytes, &h.caps)?;
    let retained = retained_page_bytes(&page);
    let page = std::sync::Arc::new(page);
    let cached = std::sync::Arc::new(PageCacheValue {
        page: page.clone(),
        parse_bytes,
    });
    if let Ok(mut cache) = h.page_cache.lock() {
        cache.insert(
            &raw.sha256,
            cached,
            retained,
            PAGE_CACHE_ENTRIES,
            page_cache_byte_cap(h),
        );
    }
    drop(parse);
    Ok((page, parse_bytes))
}
/// Full-scan decode: reuse a hot cached page (promoting on hit) but never
/// insert a miss into the shared page cache or evict its hot working set.
fn decode_page_for_scan(
    h: &StoreHandle,
    raw: &paths::ReadFile,
) -> Result<(std::sync::Arc<MetadataPageV2>, usize)> {
    if let Ok(mut cache) = h.page_cache.lock() {
        if let Some(hit) = cache.get(&raw.sha256) {
            return Ok((hit.page.clone(), hit.parse_bytes));
        }
    }
    let parse = h.acquire_parse_op("decode_page_scan")?;
    let (page, parse_bytes) = decode_page(&raw.bytes, &h.caps)?;
    drop(parse);
    Ok((std::sync::Arc::new(page), parse_bytes))
}
/// Decode (never validate) a coordinate envelope; same contract as pages.
fn decode_coordinate_cached(
    h: &StoreHandle,
    raw: &paths::ReadFile,
) -> Result<std::sync::Arc<(CoordinateEnvelopeV2, usize)>> {
    if let Ok(mut cache) = h.coordinate_cache.lock() {
        if let Some(hit) = cache.get(&raw.sha256) {
            return Ok(hit);
        }
    }
    let parse = h.acquire_parse_op("decode_coordinate")?;
    // Double-check under the parser so concurrent misses for one large
    // coordinate never decode/parse the same JSON twice.
    if let Ok(mut cache) = h.coordinate_cache.lock() {
        if let Some(hit) = cache.get(&raw.sha256) {
            return Ok(hit);
        }
    }
    #[cfg(test)]
    TEST_COORDINATE_CACHE_DECODES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let mut caps = h.caps.clone();
    caps.max_hot_transient_bytes = caps.max_hot_transient_bytes.min(h.transient.remaining());
    let decoded = std::sync::Arc::new(decode_coordinate(&raw.bytes, &caps)?);
    if let Ok(mut cache) = h.coordinate_cache.lock() {
        cache.insert(
            &raw.sha256,
            decoded.clone(),
            decoded.1,
            COORDINATE_CACHE_ENTRIES,
            coordinate_cache_byte_cap(h),
        );
    }
    drop(parse);
    Ok(decoded)
}
pub(crate) fn select(h: &StoreHandle) -> Result<StoreSelection> {
    let pre = pre_read_active_and_root(h)?;
    if let Some((active_raw, root_raw)) = pre {
        // A content-addressed cache hit never takes `h.parse`; only a miss
        // waits briefly and decodes under the parser.
        if root_cache_hit(h, &active_raw, &root_raw).is_some() {
            return Ok(StoreSelection::New);
        }
        let _parse = h.acquire_parse_op("decode_root")?;
        decode_root_pair_parse_held(h, &active_raw, &root_raw)?;
        return Ok(StoreSelection::New);
    }
    let _parse = h.acquire_parse_op("select_legacy")?;
    match h.root.regular(paths::LEGACY, h.uid, false) {
        Ok(_) => Ok(StoreSelection::Legacy),
        Err(e) if e.is_not_found() => {
            if h.namespace.owner_shell_only()? {
                Ok(StoreSelection::NoStore)
            } else {
                Err(StoreError::new(
                    ErrorKind::NoStoreWithCandidate,
                    "nonempty inactive namespace",
                ))
            }
        }
        Err(e) => Err(e),
    }
}
pub(crate) fn validate_root(a: &ActiveV2, r: &MetadataRootV2) -> Result<()> {
    if r.ledger_epoch != a.ledger_epoch || r.metadata_generation != a.metadata_generation {
        return Err(format::invalid("active/root binding"));
    }
    for p in &r.pages {
        if p.path != paths::page_ref(&r.ledger_epoch, &p.bucket, &p.sha256) {
            return Err(StoreError::new(ErrorKind::InvalidPath, "metadata page ref"));
        }
    }
    Ok(())
}
pub(crate) fn resolve(h: &StoreHandle, coordinate: &str) -> Result<Identity> {
    let parts = paths::components(coordinate)?;
    if parts.first() != Some(&"candle-store") || !coordinate.ends_with(".csv") {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "canonical store_ref",
        ));
    }
    (h.resolver)(coordinate).ok_or_else(|| {
        StoreError::new(
            ErrorKind::IdentityMismatch,
            "existing resolver rejects store_ref",
        )
    })
}
pub(crate) fn validate_page(h: &StoreHandle, active: &ActiveV2, reference: &PageRefV2, page: &MetadataPageV2) -> Result<()> {
        if page.ledger_epoch != active.ledger_epoch || page.bucket != reference.bucket {
            return Err(format::invalid("root/page binding"));
        }
        for e in &page.entries {
            let resolved = resolve(h, &e.store_ref)?;
            if resolved.asset != e.asset
                || resolved.market != e.market
                || resolved.venue != e.venue
                || resolved.symbol != e.symbol
                || resolved.timeframe != e.timeframe
            {
                return Err(StoreError::new(
                    ErrorKind::IdentityMismatch,
                    "page identity",
                ));
            }
            let hash = format::sha(e.store_ref.as_bytes());
            if hash[..2] != page.bucket
                || e.payload_ref != paths::payload_ref_from_hash(&page.ledger_epoch, &hash)
            {
                return Err(StoreError::new(
                    ErrorKind::InvalidPath,
                    "page payload ref/bucket",
                ));
            }
        }
    Ok(())
}
pub(crate) fn validate_coordinate(active: &ActiveV2, identity: &Identity, entry: &MetadataEntryV2, store_ref: &str, envelope: &CoordinateEnvelopeV2) -> Result<ReceiptBinding> {
        if envelope.ledger_epoch != active.ledger_epoch
            || logical_identity(&envelope.logical) != *identity
            || envelope.logical.store_ref != store_ref
            || envelope.logical.eligibility != entry.eligibility
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "page/coordinate binding",
            ));
        }
        let receipt = if let Some(r) = &envelope.projection_receipt {
            if r.ledger_epoch == active.ledger_epoch
                && r.projection_digest == projection_digest(&envelope.logical)?
            {
                ReceiptBinding::Bound
            } else {
                ReceiptBinding::MissingOrStale
            }
        } else {
            ReceiptBinding::MissingOrStale
        };
    Ok(receipt)
}
struct Page {
    value: std::sync::Arc<MetadataPageV2>,
    _memory: Ticket,
}
struct NewSnapshot {
    active: ActiveV2,
    root: MetadataRootV2,
    pages: Mutex<BTreeMap<usize, Page>>,
    _memory: Ticket,
}
pub struct ReadView {
    lease: SharedLease,
    selection: StoreSelection,
    new: Option<NewSnapshot>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListingEntry {
    pub asset: String,
    pub market: String,
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub eligibility: EligibilityEvidence,
}
pub struct Listing {
    entries: Vec<ListingEntry>,
    _memory: Ticket,
}
// Old serde field semantics stay permissive, but the retained Vec is charged
// entry-by-entry. Dates/unknown values remain IgnoredAny, never a full Value.
struct LegacyListingSeed<'a> {
    memory: &'a mut Ticket,
    max_series: usize,
    market: &'a str,
}
impl<'de> DeserializeSeed<'de> for LegacyListingSeed<'_> {
    type Value = Vec<ListingEntry>;
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for LegacyListingSeed<'_> {
    type Value = Vec<ListingEntry>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("old listing object")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> std::result::Result<Self::Value, M::Error> {
        let mut series = None;
        while let Some(key) = m.next_key::<String>()? {
            if key == "series" {
                if series.is_some() {
                    return Err(serde::de::Error::duplicate_field("series"));
                }
                series = Some(m.next_value_seed(LegacyEntriesSeed {
                    memory: &mut *self.memory,
                    max_series: self.max_series,
                    market: self.market,
                })?);
            } else {
                m.next_value::<IgnoredAny>()?;
            }
        }
        series.ok_or_else(|| serde::de::Error::missing_field("series"))
    }
}
struct LegacyEntriesSeed<'a> {
    memory: &'a mut Ticket,
    max_series: usize,
    market: &'a str,
}
impl<'de> DeserializeSeed<'de> for LegacyEntriesSeed<'_> {
    type Value = Vec<ListingEntry>;
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for LegacyEntriesSeed<'_> {
    type Value = Vec<ListingEntry>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("old series array")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut s: S) -> std::result::Result<Self::Value, S::Error> {
        let mut out = Vec::new();
        let mut count = 0;
        while let Some(e) = s.next_element::<ListingEntry>()? {
            count += 1;
            if count > self.max_series {
                return Err(serde::de::Error::custom("capacity: old listing series"));
            }
            if e.market == self.market {
                self.memory
                    .grow(listing_bytes(&e))
                    .map_err(|e| serde::de::Error::custom(format!("capacity: {e:?}")))?;
                out.push(e);
            }
        }
        Ok(out)
    }
}
// serde's streaming reader may retain a scratch String. Bound raw token bytes
// before forwarding them. 13 known strings/entry × conservative four copies
// fit within the transient budget using 64 slots; this is memory accounting,
// not a new persisted field limit. Ignored dates still stream without retention.
struct LegacyTokenRead<R> {
    inner: R,
    quoted: bool,
    escaped: bool,
    token: usize,
    limit: usize,
    io_error: Rc<RefCell<Option<std::io::Error>>>,
}
impl<R: Read> Read for LegacyTokenRead<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        #[cfg(test)]
        let fault = paths::READ_FAULT.with(|f| {
            f.borrow()
                .as_ref()
                .filter(|(path, _)| path == paths::LEGACY)
                .map(|(_, errno)| *errno)
        });
        #[cfg(not(test))]
        let fault: Option<i32> = None;
        let result = match fault {
            Some(errno) => Err(std::io::Error::from_raw_os_error(errno)),
            None => self.inner.read(buf),
        };
        let n = result.inspect_err(|error| {
            *self.io_error.borrow_mut() = Some(match error.raw_os_error() {
                Some(errno) => std::io::Error::from_raw_os_error(errno),
                None => std::io::Error::new(error.kind(), error.to_string()),
            });
        })?;
        for &b in &buf[..n] {
            if self.quoted {
                self.token += 1;
                if self.escaped {
                    self.escaped = false;
                } else if b == b'\\' {
                    self.escaped = true;
                } else if b == b'"' {
                    self.quoted = false;
                    self.token = 0;
                }
            } else if b == b'"' {
                self.quoted = true;
                self.token = 0;
            } else if b.is_ascii_whitespace() || b"{}[]:,".contains(&b) {
                self.token = 0;
            } else {
                self.token += 1;
            }
            if self.token > self.limit {
                return Err(std::io::Error::other(
                    "capacity: old listing scalar allocation",
                ));
            }
        }
        Ok(n)
    }
}
// #48 C2: retain only the requested series from the old JSON in one streaming
// pass. A whole series is decoded through StrictValueSeed, so a store_ref after
// the dates array cannot bypass the single-series byte cap.
struct LegacySubsetSeed<'a> {
    targets: &'a BTreeSet<String>,
    max_coordinate_bytes: usize,
    out: &'a mut BTreeMap<String, SeriesLedgerSeries>,
}
impl<'de> DeserializeSeed<'de> for LegacySubsetSeed<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for LegacySubsetSeed<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("old series-date ledger object")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> std::result::Result<Self::Value, M::Error> {
        let mut series = None;
        while let Some(key) = m.next_key::<String>()? {
            if key == "series" {
                if series.is_some() {
                    return Err(serde::de::Error::duplicate_field("series"));
                }
                series = Some(m.next_value_seed(LegacySubsetEntriesSeed {
                    targets: self.targets,
                    max_coordinate_bytes: self.max_coordinate_bytes,
                    out: self.out,
                })?);
            } else {
                m.next_value::<IgnoredAny>()?;
            }
        }
        series.ok_or_else(|| serde::de::Error::missing_field("series"))
    }
}
struct LegacySubsetEntriesSeed<'a> {
    targets: &'a BTreeSet<String>,
    max_coordinate_bytes: usize,
    out: &'a mut BTreeMap<String, SeriesLedgerSeries>,
}
impl<'de> DeserializeSeed<'de> for LegacySubsetEntriesSeed<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for LegacySubsetEntriesSeed<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("old series-date ledger series array")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut s: S) -> std::result::Result<Self::Value, S::Error> {
        while let Some(value) = s.next_element_seed(StrictValueSeed {
            limit: self.max_coordinate_bytes,
        })? {
            let Some(store_ref) = value
                .get("store_ref")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
            else {
                return Err(serde::de::Error::custom("missing store_ref"));
            };
            if !self.targets.contains(&store_ref) {
                continue;
            }
            let encoded = serde_json::to_vec(&value)
                .map_err(|e| serde::de::Error::custom(e.to_string()))?;
            if encoded.len() > self.max_coordinate_bytes {
                return Err(serde::de::Error::custom(
                    "capacity: old series coordinate bytes",
                ));
            }
            let series: SeriesLedgerSeries = serde_json::from_value(value)
                .map_err(|e| serde::de::Error::custom(e.to_string()))?;
            self.out.insert(store_ref, series);
        }
        Ok(())
    }
}
impl Listing {
    #[allow(dead_code)] // Explicit reader/tool or pin-audit API, tested without startup full scans.
    pub fn entries(&self) -> &[ListingEntry] {
        &self.entries
    }
    pub fn hash(&self) -> Result<String> {
        Ok(format::sha(&format::encode(&self.entries)?))
    }
}
pub struct CoordinateRead {
    pub envelope: CoordinateEnvelopeV2,
    pub receipt_binding: ReceiptBinding,
    pub(crate) payload_sha256: String,
    _memory: Ticket,
}
impl CoordinateRead {
    /// Redo keeps authority rows alive while the hot writer decodes/replaces
    /// this envelope. Charge duplicate decode/serialization, bounded metadata,
    /// row grouping/hash vectors and worst-case added date records in advance.
    pub(crate) fn reserve_redo(
        &self,
        view: &ReadView,
        summary: &crate::candle_authority::projection::Summary,
    ) -> Result<Ticket> {
        let caps = &view.handle().caps;
        let charge = 4096usize.checked_mul(summary.dates.len())
            .and_then(|n| self._memory.bytes().checked_mul(3)?.checked_add(n))
            .and_then(|n| {
                caps.max_metadata_root_bytes
                    .checked_mul(2)?
                    .checked_add(caps.max_metadata_page_bytes)?
                    .checked_mul(32)?
                    .checked_add(n)
            })
            .ok_or_else(|| StoreError::new(ErrorKind::CapacityExceeded, "redo workspace overflow"))?;
        view.reserve_authority(charge)
    }

}
/// A local envelope binding does not validate canonical CSV/proof or WAL tx.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiptBinding {
    Bound,
    MissingOrStale,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectionCheck {
    Satisfied,
    MissingOrStaleReceipt,
    EvidenceConflict,
    StorageUnavailable,
}
pub struct WalProjection<'a> {
    pub tx_id: &'a str,
    pub new_sha: &'a str,
    pub canonical_and_evidence_valid: bool,
    pub storage_available: bool,
}
pub fn validate_wal_projection(
    c: &CoordinateEnvelopeV2,
    active_epoch: &str,
    w: &WalProjection<'_>,
) -> Result<ProjectionCheck> {
    if !w.storage_available {
        return Ok(ProjectionCheck::StorageUnavailable);
    }
    if !w.canonical_and_evidence_valid {
        return Ok(ProjectionCheck::EvidenceConflict);
    }
    let Some(r) = &c.projection_receipt else {
        return Ok(ProjectionCheck::MissingOrStaleReceipt);
    };
    if c.ledger_epoch != active_epoch
        || r.ledger_epoch != active_epoch
        || r.tx_id != w.tx_id
        || r.new_sha != w.new_sha
        || r.projection_digest != projection_digest(&c.logical)?
    {
        return Ok(ProjectionCheck::MissingOrStaleReceipt);
    }
    Ok(ProjectionCheck::Satisfied)
}

/// Exclusive migration/terminalization reader. The caller already owns the
/// generation write lease, so reacquiring a shared lease would deadlock.
pub(crate) fn coordinate_under_exclusive(
    h: &StoreHandle,
    store_ref: &str,
) -> Result<(ActiveV2, CoordinateEnvelopeV2)> {
    let identity = resolve(h, store_ref)?;
    let active_raw = h
        .namespace
        .read("ACTIVE.json", h.uid, h.caps.max_metadata_root_bytes)?;
    let (active, _) = decode_active(&active_raw.bytes, &h.caps)?;
    let root_raw = h.namespace.read(
        &active.metadata_root_ref,
        h.uid,
        h.caps.max_metadata_root_bytes,
    )?;
    if root_raw.sha256 != active.metadata_root_sha256 {
        return Err(format::invalid("exclusive root digest"));
    }
    let (root, _) = decode_root(&root_raw.bytes, &h.caps)?;
    validate_root(&active, &root)?;
    let hash = format::sha(store_ref.as_bytes());
    let index = usize::from_str_radix(&hash[..2], 16)
        .map_err(|_| format::invalid("exclusive coordinate bucket"))?;
    let reference = &root.pages[index];
    let page_raw = h
        .namespace
        .read(&reference.path, h.uid, h.caps.max_metadata_page_bytes)?;
    if page_raw.sha256 != reference.sha256 {
        return Err(format::invalid("exclusive page digest"));
    }
    let (page, _) = decode_page(&page_raw.bytes, &h.caps)?;
    let entry = page
        .entries
        .iter()
        .find(|entry| entry.store_ref == store_ref)
        .ok_or_else(|| format::invalid("exclusive coordinate absent"))?;
    let raw = h
        .namespace
        .read(&entry.payload_ref, h.uid, h.caps.max_coordinate_bytes)?;
    let envelope = decode_coordinate(&raw.bytes, &h.caps)?.0;
    if envelope.ledger_epoch != active.ledger_epoch
        || envelope.logical.store_ref != store_ref
        || logical_identity(&envelope.logical) != identity
        || envelope.logical.eligibility != entry.eligibility
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "exclusive coordinate binding",
        ));
    }
    Ok((active, envelope))
}
impl ReadView {
    /// The real WAL authority reader shares the adopted transient budget with
    /// coordinate decoding. Reserve before allocation; no unbounded fs::read.
    pub(crate) fn reserve_authority(&self, bytes: usize) -> Result<super::owner::Ticket> {
        self.lease.handle.transient.reserve(bytes)
    }

    pub(crate) fn authority_budget(&self) -> std::sync::Arc<super::owner::Budget> {
        self.lease.handle.transient.clone()
    }

    /// Reserve decoder/container overhead before parsing even malformed arrays
    /// of empty strings. Raw-byte multipliers alone undercount those inputs.
    /// Counting delimiters inside quoted text over-reserves safely; this is
    /// allocation accounting within the existing budget, not a format limit.
    pub(crate) fn reserve_json_authority(
        &self,
        bytes: &[u8],
        container_size: usize,
    ) -> Result<super::owner::Ticket> {
        let strings = bytes.iter().filter(|b| **b == b'"').count();
        let containers = bytes
            .iter()
            .filter(|b| matches!(**b, b'[' | b'{'))
            .count()
            .saturating_add(1);
        let charge = strings
            .checked_mul(4 * std::mem::size_of::<String>())
            .and_then(|n| {
                containers
                    .checked_mul(container_size)
                    .and_then(|v| v.checked_mul(4))
                    .and_then(|v| n.checked_add(v))
            })
            .ok_or_else(|| {
                StoreError::new(
                    ErrorKind::CapacityExceeded,
                    "authority JSON overhead overflow",
                )
            })?;
        self.reserve_authority(charge)
    }
    pub(crate) fn read_authority(
        &self,
        path: &std::path::Path,
        retained_factor: usize,
    ) -> Result<(Vec<u8>, super::owner::Ticket)> {
        use std::io::Read;
        let file =
            std::fs::File::open(path).map_err(|e| StoreError::storage("authority open", e))?;
        let size = usize::try_from(
            file.metadata()
                .map_err(|e| StoreError::storage("authority fstat", e))?
                .len(),
        )
        .map_err(|_| StoreError::new(ErrorKind::CapacityExceeded, "authority size"))?;
        let capacity = size
            .checked_add(1)
            .ok_or_else(|| StoreError::new(ErrorKind::CapacityExceeded, "authority capacity"))?;
        let charge = capacity
            .checked_mul(retained_factor)
            .ok_or_else(|| StoreError::new(ErrorKind::CapacityExceeded, "authority accounting"))?;
        let ticket = self.reserve_authority(charge)?;
        let mut bytes = Vec::with_capacity(capacity);
        crate::boot_recovery_metrics::CountRead { inner: file, source: crate::boot_recovery_metrics::source(path) }.take(capacity as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| StoreError::storage("authority read", e))?;
        if bytes.len() > size {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                "authority grew beyond reserved input",
            ));
        }
        Ok((bytes, ticket))
    }
    /// Read admission: a root-cache hit never takes `h.parse`.
    pub(crate) fn open(lease: SharedLease) -> Result<Self> {
        Self::open_inner(lease)
    }
    /// Write admission: a warm root-cache hit reuses the verified decode
    /// without touching `h.parse`; a miss waits briefly and decodes under it.
    /// Commit-time `select_during_write` keeps the explicit parser check.
    pub(crate) fn open_for_write(lease: SharedLease) -> Result<Self> {
        Self::open_inner(lease)
    }
    fn open_inner(lease: SharedLease) -> Result<Self> {
        #[cfg(test)]
        TEST_READ_VIEW_OPENS.with(|c| c.set(c.get() + 1));
        let (selection, new) = {
            let h = &lease.handle;
            // Disk reads and root digest checks happen before `h.parse`, like
            // `load_page`, so file I/O and SHA-256 never serialize every
            // concurrent view/admission behind the parser mutex (measured ~6 ms
            // holds that starved writers under continuous summary polling).
            let pre = pre_read_active_and_root(h)?;
            if let Some((active_raw, root_raw)) = pre {
                // Cache hits take no parser; a miss waits briefly and releases it inside.
                let decoded = decode_root_pair(h, &active_raw, &root_raw)?;
                let memory = h.metadata.reserve(
                    decoded.active_bytes + decoded.root_bytes + std::mem::size_of::<NewSnapshot>(),
                )?;
                (
                    StoreSelection::New,
                    Some(NewSnapshot {
                        active: decoded.active.clone(),
                        root: decoded.root.clone(),
                        pages: Mutex::new(BTreeMap::new()),
                        _memory: memory,
                    }),
                )
            } else {
                let _parse = h.acquire_parse_op("open_legacy")?;
                let selection = match h.root.regular(paths::LEGACY, h.uid, false) {
                    Ok(_) => StoreSelection::Legacy,
                    Err(e) if e.is_not_found() => {
                        if h.namespace.owner_shell_only()? {
                            StoreSelection::NoStore
                        } else {
                            return Err(StoreError::new(
                                ErrorKind::NoStoreWithCandidate,
                                "nonempty inactive namespace",
                            ));
                        }
                    }
                    Err(e) => return Err(e),
                };
                (selection, None)
            }
        };
        Ok(Self {
            lease,
            selection,
            new,
        })
    }
    pub fn selection(&self) -> StoreSelection {
        self.selection
    }
    pub(crate) fn handle(&self) -> &std::sync::Arc<StoreHandle> {
        &self.lease.handle
    }
    pub fn active(&self) -> Option<&ActiveV2> {
        self.new.as_ref().map(|snapshot| &snapshot.active)
    }
    pub fn root(&self) -> Option<&MetadataRootV2> {
        self.new.as_ref().map(|n| &n.root)
    }
    /// Release decoded immutable pages without changing this view's pinned
    /// ACTIVE/root generation. Startup WAL inspection consumes one coordinate
    /// at a time, so retaining pages from earlier coordinates only spends the
    /// bounded metadata cache without strengthening snapshot consistency.
    pub(crate) fn release_cached_metadata_pages(&self) -> Result<()> {
        if let Some(snapshot) = &self.new {
            snapshot
                .pages
                .lock()
                .map_err(|_| format::invalid("pages poisoned"))?
                .clear();
        }
        Ok(())
    }
    #[allow(dead_code)] // Explicit reader/tool or pin-audit API, tested without startup full scans.
    pub fn page_is_pinned(&self, path: &str) -> bool {
        self.new
            .as_ref()
            .is_some_and(|s| s.root.pages.iter().any(|p| p.path == path))
    }
    /// Read, digest-check, decode and bind one metadata page of this snapshot.
    /// Callers own the memory accounting (pinned cache or scan-transient).
    fn load_page(&self, index: usize) -> Result<(std::sync::Arc<MetadataPageV2>, usize)> {
        self.load_page_mode(index, false)
    }
    fn load_page_scan(&self, index: usize) -> Result<(std::sync::Arc<MetadataPageV2>, usize)> {
        self.load_page_mode(index, true)
    }
    fn load_page_mode(
        &self,
        index: usize,
        scan: bool,
    ) -> Result<(std::sync::Arc<MetadataPageV2>, usize)> {
        let h = &self.lease.handle;
        let s = self
            .new
            .as_ref()
            .ok_or_else(|| format::invalid("new snapshot required"))?;
        let reference = &s.root.pages[index];
        // Read and digest-check the immutable page file before acquiring
        // `h.parse`, so disk I/O and SHA-256 never hold the parser mutex.
        let raw = h
            .namespace
            .read(&reference.path, h.uid, h.caps.max_metadata_page_bytes)?;
        if raw.sha256 != reference.sha256 {
            return Err(format::invalid("metadata page digest"));
        }
        #[cfg(test)]
        if test_take_page_busy(index) {
            return Err(StoreError::new(ErrorKind::GenerationBusy, "parser occupied"));
        }
        // Cache hits take no parser; identity validation re-runs on every load.
        let (page, n) = if scan {
            decode_page_for_scan(h, &raw)?
        } else {
            decode_page_cached(h, &raw)?
        };
        validate_page(h, &s.active, reference, &page)?;
        Ok((page, n))
    }
    pub(crate) fn with_page<T>(
        &self,
        index: usize,
        f: impl FnOnce(&MetadataPageV2) -> Result<T>,
    ) -> Result<T> {
        let h = &self.lease.handle;
        let s = self
            .new
            .as_ref()
            .ok_or_else(|| format::invalid("new snapshot required"))?;
        let mut pages = s
            .pages
            .lock()
            .map_err(|_| format::invalid("pages poisoned"))?;
        if let std::collections::btree_map::Entry::Vacant(slot) = pages.entry(index) {
            let (page, n) = self.load_page(index)?;
            let memory = h.metadata.reserve(n + std::mem::size_of::<Page>() + 256)?;
            slot.insert(Page {
                value: page,
                _memory: memory,
            });
        }
        f(&pages[&index].value)
    }
    /// CAL-0c 수리 6: full scans (listing) visit every page once. Pinning all
    /// 256 pages into the snapshot cache exceeded the 64 MiB metadata budget in
    /// production (56,792 series), so a page not already pinned is charged to
    /// the same budget only while `f` runs and is not retained.
    fn with_page_scan<T>(
        &self,
        index: usize,
        f: impl FnOnce(&MetadataPageV2) -> Result<T>,
    ) -> Result<T> {
        let h = &self.lease.handle;
        let s = self
            .new
            .as_ref()
            .ok_or_else(|| format::invalid("new snapshot required"))?;
        {
            let pages = s
                .pages
                .lock()
                .map_err(|_| format::invalid("pages poisoned"))?;
            if let Some(page) = pages.get(&index) {
                return f(&page.value);
            }
        }
        let (page, n) = self.load_page_scan(index)?;
        let _memory = h.metadata.reserve(n + std::mem::size_of::<Page>() + 256)?;
        f(&page)
    }
    /// Per-page bounded retry for full scans: only `GenerationBusy` retries
    /// this page; already scanned earlier pages are never restarted.
    fn with_page_scan_retry<T>(
        &self,
        index: usize,
        mut f: impl FnMut(&MetadataPageV2) -> Result<T>,
    ) -> Result<T> {
        let mut retry = 0usize;
        loop {
            match self.with_page_scan(index, |page| f(page)) {
                Err(error) if error.kind == ErrorKind::GenerationBusy => {
                    let Some(ms) = LISTING_PAGE_BUSY_BACKOFF_MS.get(retry) else {
                        return Err(error);
                    };
                    retry += 1;
                    std::thread::sleep(std::time::Duration::from_millis(*ms));
                }
                result => return result,
            }
        }
    }
    pub(crate) fn metadata_entry(&self, store_ref: &str) -> Result<Option<MetadataEntryV2>> {
        let hash = format::sha(store_ref.as_bytes());
        let index = usize::from_str_radix(&hash[..2], 16)
            .map_err(|_| format::invalid("coordinate bucket"))?;
        self.with_page(index, |page| {
            Ok(page
                .entries
                .binary_search_by(|entry| entry.store_ref.as_str().cmp(store_ref))
                .ok()
                .map(|position| page.entries[position].clone()))
        })
    }
    /// Same lookup as `metadata_entry` but the page is charged only while the
    /// entry is read and is not pinned in this view (long scans stay in budget).
    #[allow(dead_code)]
    pub(crate) fn metadata_entry_scan(&self, store_ref: &str) -> Result<Option<MetadataEntryV2>> {
        let hash = format::sha(store_ref.as_bytes());
        let index = usize::from_str_radix(&hash[..2], 16)
            .map_err(|_| format::invalid("coordinate bucket"))?;
        self.with_page_scan(index, |page| {
            Ok(page
                .entries
                .iter()
                .find(|entry| entry.store_ref == store_ref)
                .cloned())
        })
    }
    /// Batched scan lookup: group requested store_refs by their 2-hex metadata
    /// bucket, scan each non-empty bucket's page at most once (one page in
    /// memory at a time, never pinned) and binary-search the sorted entries.
    pub(crate) fn metadata_entries_scan(
        &self,
        store_refs: &[&str],
    ) -> Result<HashMap<String, Option<MetadataEntryV2>>> {
        let mut buckets: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for store_ref in store_refs {
            let hash = format::sha(store_ref.as_bytes());
            let index = usize::from_str_radix(&hash[..2], 16)
                .map_err(|_| format::invalid("coordinate bucket"))?;
            buckets.entry(index).or_default().push(store_ref);
        }
        let mut result = HashMap::with_capacity(store_refs.len());
        for (index, mut refs) in buckets {
            refs.sort_unstable();
            refs.dedup();
            self.with_page_scan_retry(index, |page| {
                for store_ref in &refs {
                    let found = page
                        .entries
                        .binary_search_by(|entry| entry.store_ref.as_str().cmp(store_ref))
                        .ok()
                        .map(|position| page.entries[position].clone());
                    result.insert((*store_ref).to_owned(), found);
                }
                Ok(())
            })?;
        }
        Ok(result)
    }
    pub fn listing(&self, market: &str) -> Result<Listing> {
        let h = &self.lease.handle;
        let mut memory = h.metadata.reserve(0)?;
        let mut entries = if self.selection == StoreSelection::Legacy {
            let _parse = h.acquire_parse_op("legacy_listing")?;
            // Preserve the existing streaming old reader. Buffering the 629MB
            // old document here would worsen the very cost M2 is replacing.
            let file = h.root.regular(paths::LEGACY, h.uid, false)?;
            if file
                .metadata()
                .map_err(|e| StoreError::storage("old listing stat", e))?
                .len()
                > h.caps.max_input_bytes as u64
            {
                return Err(StoreError::new(
                    ErrorKind::CapacityExceeded,
                    "old listing input cap",
                ));
            }
            let scalar_limit = h.transient.remaining() / 64;
            let _scratch = h.transient.reserve(h.transient.remaining())?;
            let io_error = Rc::new(RefCell::new(None));
            let input = LegacyTokenRead {
                inner: file.take(h.caps.max_input_bytes as u64 + 1),
                quoted: false,
                escaped: false,
                token: 0,
                limit: scalar_limit,
                io_error: io_error.clone(),
            };
            let mut d = serde_json::Deserializer::from_reader(BufReader::new(input));
            let parsed = LegacyListingSeed {
                memory: &mut memory,
                max_series: h.caps.max_series,
                market,
            }
            .deserialize(&mut d)
            .and_then(|out| {
                d.end()?;
                Ok(out)
            });
            parsed.map_err(|e| {
                let message = e.to_string();
                if message.starts_with("capacity:") {
                    StoreError::new(ErrorKind::CapacityExceeded, message)
                } else if let Some(error) = io_error.borrow_mut().take() {
                    StoreError::storage("old listing read", error)
                } else {
                    format::invalid(message)
                }
            })?
        } else if self.selection == StoreSelection::New {
            let mut out = Vec::new();
            let mut seen = BTreeSet::new();
            let mut total = 0;
            for i in 0..256 {
                self.with_page_scan_retry(i, |page| {
                    for e in &page.entries {
                        total += 1;
                        if total > h.caps.max_series {
                            return Err(StoreError::new(
                                ErrorKind::CapacityExceeded,
                                "listing series cap",
                            ));
                        }
                        memory.grow(
                            256 + std::mem::size_of::<Identity>()
                                + e.asset.len()
                                + e.market.len()
                                + e.venue.len()
                                + e.symbol.len()
                                + e.timeframe.len(),
                        )?;
                        if !seen.insert(e.identity()) {
                            return Err(format::invalid("duplicate cross-page identity"));
                        }
                        if e.market == market {
                            memory.grow(
                                std::mem::size_of::<ListingEntry>() * 2
                                    + e.asset.len()
                                    + e.market.len()
                                    + e.venue.len()
                                    + e.symbol.len()
                                    + e.timeframe.len()
                                    + eligibility_bytes(&e.eligibility),
                            )?;
                            out.push(ListingEntry {
                                asset: e.asset.clone(),
                                market: e.market.clone(),
                                venue: e.venue.clone(),
                                symbol: e.symbol.clone(),
                                timeframe: e.timeframe.clone(),
                                eligibility: e.eligibility.clone(),
                            });
                        }
                    }
                    Ok(())
                })?;
            }
            out
        } else {
            return Err(format::invalid("no store listing"));
        };
        entries.sort_by(|a, b| {
            (&a.asset, &a.venue, &a.symbol, &a.timeframe).cmp(&(
                &b.asset,
                &b.venue,
                &b.symbol,
                &b.timeframe,
            ))
        });
        Ok(Listing {
            entries,
            _memory: memory,
        })
    }
    pub(crate) fn payload_sha256(&self, payload_ref: &str) -> Result<String> {
        let h = &self.lease.handle;
        h.namespace
            .sha256_streaming(payload_ref, h.uid, h.caps.max_coordinate_bytes)
    }
    pub fn coordinate(&self, store_ref: &str) -> Result<CoordinateRead> {
        #[cfg(test)]
        TEST_COORDINATE_DECODES.with(|c| c.set(c.get() + 1));
        let h = &self.lease.handle;
        let identity = resolve(h, store_ref)?;
        let s = self
            .new
            .as_ref()
            .ok_or_else(|| format::invalid("physical coordinate requires new store"))?;
        let hash = format::sha(store_ref.as_bytes());
        let index = usize::from_str_radix(&hash[..2], 16).unwrap();
        let entry = self.with_page(index, |page| {
            page.entries
                .binary_search_by(|e| e.store_ref.as_str().cmp(store_ref))
                .map(|position| page.entries[position].clone())
                .map_err(|_| format::invalid("coordinate absent from metadata"))
        })?;
        // Disk read + SHA-256 happen before `h.parse`, like `load_page`; the
        // parser is taken only for a decode-cache miss (inside the cached decode).
        let raw = h
            .namespace
            .read(&entry.payload_ref, h.uid, h.caps.max_coordinate_bytes)?;
        let decoded = decode_coordinate_cached(h, &raw)?;
        let (envelope, n) = (decoded.0.clone(), decoded.1);
        let receipt = validate_coordinate(&s.active, &identity, &entry, store_ref, &envelope)?;
        Ok(CoordinateRead {
            envelope,
            receipt_binding: receipt,
            payload_sha256: raw.sha256,
            _memory: h.transient.reserve(n)?,
        })
    }
    /// #48 C2: batch single-pass subset of the old ledger for startup cleanup.
    /// `NoStore` has no old ledger; `New` must not read it here.
    pub(crate) fn legacy_series_subset(
        &self,
        targets: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, SeriesLedgerSeries>> {
        if targets.is_empty() || self.selection != StoreSelection::Legacy {
            return Ok(BTreeMap::new());
        }
        let h = &self.lease.handle;
        let _parse = h.acquire_parse_op("legacy_subset")?;
        let file = h.root.regular(paths::LEGACY, h.uid, false)?;
        if file
            .metadata()
            .map_err(|e| StoreError::storage("old ledger stat", e))?
            .len()
            > h.caps.max_input_bytes as u64
        {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                "old ledger input cap",
            ));
        }
        let scalar_limit = h.caps.max_coordinate_bytes;
        let _scratch = h.transient.reserve(h.transient.remaining())?;
        let io_error = Rc::new(RefCell::new(None));
        let input = LegacyTokenRead {
            inner: file.take(h.caps.max_input_bytes as u64 + 1),
            quoted: false,
            escaped: false,
            token: 0,
            limit: scalar_limit,
            io_error: io_error.clone(),
        };
        let mut out = BTreeMap::new();
        let mut d = serde_json::Deserializer::from_reader(BufReader::new(input));
        LegacySubsetSeed {
            targets,
            max_coordinate_bytes: h.caps.max_coordinate_bytes,
            out: &mut out,
        }
        .deserialize(&mut d)
        .and_then(|()| {
            d.end()?;
            Ok(())
        })
        .map_err(|e| {
            let message = e.to_string();
            if message.starts_with("capacity:")
                || message.contains("CapacityExceeded")
                || message.contains("memory cap")
            {
                StoreError::new(ErrorKind::CapacityExceeded, message)
            } else if let Some(error) = io_error.borrow_mut().take() {
                StoreError::storage("old ledger read", error)
            } else {
                format::invalid(message)
            }
        })?;
        Ok(out)
    }
    #[allow(dead_code)] // Explicit reader/tool or pin-audit API, tested without startup full scans.
    pub fn legacy_full(&self) -> Result<SeriesDateLedger> {
        if self.selection != StoreSelection::Legacy {
            return Err(format::invalid("legacy full requires old store"));
        }
        let h = &self.lease.handle;
        // This is bounded offline full-shape inspection, not the streaming
        // importer. Refuse before allocating a larger-than-transient raw file.
        let limit = h.caps.max_input_bytes.min(h.transient.remaining());
        decode_legacy_full(&h.root.read(paths::LEGACY, h.uid, limit)?.bytes, &h.caps)
    }
}

fn eligibility_bytes(e: &EligibilityEvidence) -> usize {
    e.listing_start_date.as_ref().map_or(0, String::len)
        + e.listing_start_proof.len()
        + e.listing_end_date.as_ref().map_or(0, String::len)
        + e.listing_end_proof.len()
        + e.eligibility_start_date.len()
        + e.eligibility_start_proof.len()
        + e.eligibility_end_date.as_ref().map_or(0, String::len)
        + e.eligibility_end_proof.len()
}
fn listing_bytes(e: &ListingEntry) -> usize {
    std::mem::size_of::<ListingEntry>() * 2
        + e.asset.len()
        + e.market.len()
        + e.venue.len()
        + e.symbol.len()
        + e.timeframe.len()
        + eligibility_bytes(&e.eligibility)
}

#[cfg(test)]
mod bt122_cache_tests {
    use super::DecodeCache;
    use std::sync::Arc;

    #[test]
    fn bt122_decode_cache_enforces_byte_sum_and_entry_bounds_with_lru() {
        let mut cache = DecodeCache::<u8>::new();
        // 10-byte cap: three 4-byte entries cannot coexist.
        cache.insert("a", Arc::new(1), 4, 64, 10);
        cache.insert("b", Arc::new(2), 4, 64, 10);
        assert!(cache.get("a").is_some()); // a is now most recent
        cache.insert("c", Arc::new(3), 4, 64, 10);
        assert!(cache.total_bytes <= 10);
        assert!(cache.get("b").is_none(), "oldest (b) evicted first");
        assert!(cache.get("a").is_some() && cache.get("c").is_some());
        // An entry larger than the cap is never cached and evicts nothing.
        cache.insert("huge", Arc::new(9), 11, 64, 10);
        assert!(cache.get("huge").is_none());
        assert_eq!(cache.entries.len(), 2);
        // Entry-count bound.
        let mut small = DecodeCache::<u8>::new();
        for i in 0..5u8 {
            small.insert(&i.to_string(), Arc::new(i), 1, 3, 100);
        }
        assert_eq!(small.entries.len(), 3);
        assert_eq!(small.total_bytes, 3);
        // Re-insert of the same key does not double count.
        small.insert("4", Arc::new(4), 1, 3, 100);
        assert_eq!(small.total_bytes, 3);
    }
}

#[cfg(test)]
mod bt162_stage2_batch_scan_tests {
    use super::*;
    use crate::data_integrity_ledger::{
        EligibilityEvidence, ReconcileLimits, SeriesDateLedger, SeriesLedgerSeries, SeriesScanStats,
    };
    use std::path::Path;

    fn eligibility() -> EligibilityEvidence {
        EligibilityEvidence {
            listing_start_date: Some("2020-01-02".into()),
            listing_start_proof: "fixture".into(),
            listing_end_date: None,
            listing_end_proof: String::new(),
            eligibility_start_date: "2020-01-02".into(),
            eligibility_start_proof: "fixture".into(),
            eligibility_end_date: None,
            eligibility_end_proof: String::new(),
        }
    }

    #[test]
    fn bt162_stage2_summary_batches_metadata_page_scans_by_bucket() {
        let mut store_refs = Vec::new();
        let mut series = Vec::new();
        let mut candidate = 0u32;
        while store_refs.len() < 12 {
            let symbol = format!("BT162S{candidate:05}");
            let store_ref = format!("candle-store/us/D/{symbol}.csv");
            let bucket = &format::sha(store_ref.as_bytes())[..2];
            if bucket == "00" || bucket == "01" {
                store_refs.push(store_ref.clone());
                series.push(SeriesLedgerSeries {
                    asset: "equity_us".into(),
                    market: "us".into(),
                    venue: "regular".into(),
                    symbol,
                    timeframe: "D".into(),
                    eligibility: eligibility(),
                    store_ref,
                    dates: Vec::new(),
                });
            }
            candidate += 1;
        }
        let mut buckets = BTreeSet::new();
        for store_ref in &store_refs {
            buckets.insert(format::sha(store_ref.as_bytes())[..2].to_owned());
        }
        assert!(!buckets.is_empty() && buckets.len() <= 2);
        let ledger = SeriesDateLedger {
            schema_version: 1,
            reconciled_at: "2026-10-25T00:00:00Z".into(),
            window_start: "20200102".into(),
            window_end: "20261231".into(),
            scan_complete: true,
            stats: SeriesScanStats {
                files_discovered: store_refs.len(),
                series_scanned: store_refs.len(),
                bytes_read: 0,
                entries_written: 0,
                limits: ReconcileLimits {
                    max_series: 100_000,
                    max_bytes: 1 << 30,
                    max_entries: 1_000_000,
                    max_wall_seconds: 600,
                },
            },
            series,
        };
        let dir = crate::test_temp::TestTempDir::new("bt162-stage2-batch");
        let root = dir.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        crate::series_ledger_store::test_materialize_physical(Path::new(&root), &ledger);
        let view = owner.try_read_view().unwrap();
        let refs: Vec<&str> = store_refs.iter().map(String::as_str).collect();
        let mut with_duplicate = refs.clone();
        with_duplicate.push(refs[0]);
        crate::series_ledger_store::format::TEST_DECODE_PAGE_CALLS.with(|c| c.set(0));
        let scanned = view.metadata_entries_scan(&with_duplicate).unwrap();
        let calls = crate::series_ledger_store::format::TEST_DECODE_PAGE_CALLS.with(|c| c.get());
        assert_eq!(scanned.len(), store_refs.len());
        let epoch = "a".repeat(64);
        for store_ref in &store_refs {
            let entry = scanned
                .get(store_ref)
                .unwrap_or_else(|| panic!("missing scan result for {store_ref}"))
                .as_ref()
                .unwrap_or_else(|| panic!("missing metadata entry for {store_ref}"));
            assert_eq!(&entry.store_ref, store_ref);
            assert_eq!(
                entry.payload_ref,
                crate::series_ledger_store::paths::payload_ref(&epoch, store_ref)
            );
        }
        let bucket_count = buckets.len();
        assert!(
            calls <= bucket_count,
            "decode_page calls {calls} exceeded unique buckets {bucket_count}"
        );
        assert_eq!(calls, bucket_count, "one scan decode per requested bucket");

        // Foreign parser hold fails closed instead of silently returning absent entries.
        {
            let _parse = owner.parse.lock().unwrap();
            let error = view.metadata_entries_scan(&refs[..1]).unwrap_err();
            assert_eq!(error.kind, ErrorKind::GenerationBusy, "{error:?}");
        }

        // Page generation/digest validation still fails closed for batch scans.
        let snapshot = view.root().unwrap();
        let index = usize::from_str_radix(&format::sha(refs[0].as_bytes())[..2], 16).unwrap();
        let page_path = Path::new(&root)
            .join(paths::NAMESPACE)
            .join(&snapshot.pages[index].path);
        let original = std::fs::read(&page_path).unwrap();
        std::fs::write(&page_path, b"{}").unwrap();
        let error = view.metadata_entries_scan(&refs[..1]).unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidFormat, "{error:?}");
        assert!(error.detail.contains("metadata page digest"), "{error:?}");
        std::fs::write(&page_path, &original).unwrap();
    }
}
