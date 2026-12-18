//! Only the three growing containers use seeds. Scalar/page decoding remains
//! serde's; hashes cover raw read bytes, not reserialized JSON.
use crate::{
    boot_recovery_metrics::Source,
    candle_authority::{self as authority, Slot},
    candle_ingestion::ProviderProof,
};
use anyhow::{ensure, Result};
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{LazyLock, Mutex},
};

// Reserve before serde receives bytes that may expand a scalar/page. The
// allowance grows in the shared budget; there is no new scalar length limit.
struct DecodeRead<R> {
    inner: R,
    memory: Rc<authority::ScalarMemory>,
}
impl<R: Read> Read for DecodeRead<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if let Err(error) = self.memory.consume(&buf[..n], true) {
            *self.memory.error.borrow_mut() = Some(error);
            return Err(std::io::Error::other("proof decode memory"));
        }
        Ok(n)
    }
}
pub(crate) struct ProofMeta {
    pub coordinate: String,
    pub source: String,
    pub price_basis: String,
    pub row_content_hashes: HashSet<[u8; 32]>,
}
struct ProofMetaCollector {
    meta: ProofMeta,
    raw_stamps: Vec<(PathBuf, EvidenceStamp)>,
    cacheable: bool,
    collect_stamps: bool,
}
impl ProofMetaCollector {
    fn new(collect_stamps: bool) -> Self {
        Self {
            meta: ProofMeta {
                coordinate: String::new(),
                source: String::new(),
                price_basis: String::new(),
                row_content_hashes: HashSet::new(),
            },
            raw_stamps: Vec::new(),
            cacheable: true,
            collect_stamps,
        }
    }
    fn abort_cache_collection(&mut self) {
        self.cacheable = false;
        self.meta.row_content_hashes.clear();
        self.meta.row_content_hashes.shrink_to_fit();
        self.raw_stamps.clear();
        self.raw_stamps.shrink_to_fit();
    }
}
type EvidenceStamp = authority::EvidenceStamp;
struct ProofSeed<'a> {
    root: &'a str,
    coordinate: &'a str,
    source: &'a str,
    basis: &'a str,
    slots: &'a mut [Slot],
    storage: &'a RefCell<Option<anyhow::Error>>,
    allowance: Rc<authority::ScalarMemory>,
    evidence: Option<&'a RefCell<authority::Evidence>>,
    allow_missing: bool,
    meta: Option<&'a RefCell<ProofMetaCollector>>,
    bind: bool,
}
impl<'de> DeserializeSeed<'de> for ProofSeed<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for ProofSeed<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("row proof")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<(), M::Error> {
        let mut seen = 0u8;
        loop {
            self.allowance.reset();
            let Some(key) = map.next_key::<String>()? else {
                break;
            };
            let bit = match key.as_str() {
                "schema_version" => 1,
                "coordinate" => 2,
                "source" => 4,
                "price_basis" => 8,
                "provider_proofs" => 16,
                "row_content_hashes" => 32,
                "krx_finality" => 64,
                _ => 0,
            };
            if bit != 0 && seen & bit != 0 {
                return Err(de::Error::custom("duplicate proof field"));
            }
            seen |= bit;
            match key.as_str() {
                "schema_version" => {
                    let _: u32 = map.next_value()?;
                }
                "coordinate" => {
                    let value: String = map.next_value()?;
                    if let Some(meta) = self.meta {
                        meta.borrow_mut().meta.coordinate = value.clone();
                    }
                    if self.bind && value != self.coordinate {
                        return Err(de::Error::custom("proof coordinate mismatch"));
                    }
                }
                "source" => {
                    let value: String = map.next_value()?;
                    if let Some(meta) = self.meta {
                        meta.borrow_mut().meta.source = value.clone();
                    }
                    if self.bind && value != self.source {
                        return Err(de::Error::custom("proof source mismatch"));
                    }
                }
                "price_basis" => {
                    let value: String = map.next_value()?;
                    if let Some(meta) = self.meta {
                        meta.borrow_mut().meta.price_basis = value.clone();
                    }
                    if self.bind && value != self.basis {
                        return Err(de::Error::custom("proof basis mismatch"));
                    }
                }
                "provider_proofs" => map.next_value_seed(Pages {
                    root: self.root,
                    storage: self.storage,
                    allowance: self.allowance.clone(),
                    evidence: self.evidence,
                    allow_missing: self.allow_missing,
                    meta: self.meta,
                })?,
                "row_content_hashes" => map.next_value_seed(Hashes {
                    slots: &mut *self.slots,
                    allowance: self.allowance.clone(),
                    meta: self.meta,
                })?,
                "krx_finality" => map.next_value_seed(Finality {
                    allowance: self.allowance.clone(),
                })?,
                _ => {
                    let _: IgnoredAny = map.next_value()?;
                }
            }
        }
        if seen & 63 != 63 {
            return Err(de::Error::custom("missing proof field"));
        }
        Ok(())
    }
}
struct Hashes<'a> {
    slots: &'a mut [Slot],
    allowance: Rc<authority::ScalarMemory>,
    meta: Option<&'a RefCell<ProofMetaCollector>>,
}
impl<'de> DeserializeSeed<'de> for Hashes<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for Hashes<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("content hashes")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> std::result::Result<(), S::Error> {
        let mut cursor = 0usize;
        let mut previous = None;
        loop {
            self.allowance.reset();
            let Some(hash) = seq.next_element::<String>()? else {
                break;
            };
            // Arbitrary unused strings were allowed by the old membership set.
            if !crate::candle_csv::is_hash(&hash) {
                continue;
            }
            let mut key = [0; 32];
            hex::decode_to_slice(hash, &mut key).map_err(de::Error::custom)?;
            if let Some(meta) = self.meta {
                let mut collected = meta.borrow_mut();
                if collected.collect_stamps {
                    if collected.cacheable {
                        collected.meta.row_content_hashes.insert(key);
                        if collected
                            .meta
                            .row_content_hashes
                            .len()
                            .saturating_mul(80)
                            > VERIFIED_PROOF_CACHE_MAX_BYTES
                        {
                            collected.abort_cache_collection();
                        }
                    }
                } else {
                    // Call-local KRX witness verification still collects the
                    // full hash set for membership checks.
                    collected.meta.row_content_hashes.insert(key);
                }
            }
            if previous.is_some_and(|p| key < p) {
                cursor = self.slots.partition_point(|s| s.hash < key);
            } else {
                while cursor < self.slots.len() && self.slots[cursor].hash < key {
                    cursor += 1;
                }
            }
            let mut at = cursor;
            while at < self.slots.len() && self.slots[at].hash == key {
                self.slots[at].found = 1;
                at += 1;
            }
            previous = Some(key);
        }
        Ok(())
    }
}
struct Pages<'a> {
    root: &'a str,
    storage: &'a RefCell<Option<anyhow::Error>>,
    allowance: Rc<authority::ScalarMemory>,
    evidence: Option<&'a RefCell<authority::Evidence>>,
    allow_missing: bool,
    meta: Option<&'a RefCell<ProofMetaCollector>>,
}
impl<'de> DeserializeSeed<'de> for Pages<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for Pages<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("provider proofs")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> std::result::Result<(), S::Error> {
        loop {
            self.allowance.reset();
            let Some(page) = seq.next_element::<ProviderProof>()? else {
                break;
            };
            let expected = format!("candle-ingestion/provider-raw/{}.json", page.response_hash);
            if page.raw_response_ref != expected {
                return Err(de::Error::custom("provider raw hash mismatch"));
            }
            // Preserve the first raw error, but finish parsing the proof so a
            // malformed suffix takes precedence over an unavailable raw file.
            if self.storage.borrow().is_some() {
                continue;
            }
            let collect_stamps = match self.meta {
                Some(meta) => {
                    let collected = meta.borrow();
                    collected.collect_stamps && collected.cacheable
                }
                None => false,
            };
            let result = if collect_stamps {
                authority::hash_observed_stamped(self.root, &expected, Source::Raw).map(
                    |(hash, stamp)| {
                        let meta = self.meta.expect("stamp collector");
                        match stamp {
                            Some(stamp) => meta
                                .borrow_mut()
                                .raw_stamps
                                .push((Path::new(self.root).join(&expected), stamp)),
                            None => meta.borrow_mut().abort_cache_collection(),
                        }
                        hash
                    },
                )
            } else {
                authority::hash_observed(self.root, &expected, Source::Raw, self.evidence)
            };
            let hash = match result {
                Ok(hash) => hash,
                Err(error) if self.allow_missing && authority::is_not_found(&error) => {
                    if let Some(meta) = self.meta {
                        meta.borrow_mut().abort_cache_collection();
                    }
                    continue;
                }
                Err(error) => {
                    *self.storage.borrow_mut() = Some(error);
                    continue;
                }
            };
            if hash != page.response_hash {
                return Err(de::Error::custom("provider raw hash mismatch"));
            }
        }
        Ok(())
    }
}
struct Finality {
    allowance: Rc<authority::ScalarMemory>,
}
impl<'de> DeserializeSeed<'de> for Finality {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_option(self)
    }
}
impl<'de> Visitor<'de> for Finality {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("optional finality map")
    }
    fn visit_none<E: de::Error>(self) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_some<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_map(self)
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<(), M::Error> {
        loop {
            self.allowance.reset();
            if map.next_entry::<String, bool>()?.is_none() {
                break;
            }
        }
        Ok(())
    }
}
const VERIFIED_PROOF_CACHE_MAX_ENTRIES: usize = 4_096;
const VERIFIED_PROOF_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;
type ProofCacheKey = (String, String);
struct CachedProof {
    proof_stamp: EvidenceStamp,
    raw_stamps: Vec<(PathBuf, EvidenceStamp)>,
    coordinate: String,
    source: String,
    price_basis: String,
    row_content_hashes: HashSet<[u8; 32]>,
    approx_bytes: usize,
}
struct VerifiedProofCache {
    entries: HashMap<ProofCacheKey, (CachedProof, u64)>,
    lru: BTreeMap<u64, ProofCacheKey>,
    total_bytes: usize,
    clock: u64,
}
static VERIFIED_PROOF_CACHE: LazyLock<Mutex<VerifiedProofCache>> =
    LazyLock::new(|| {
        Mutex::new(VerifiedProofCache {
            entries: HashMap::new(),
            lru: BTreeMap::new(),
            total_bytes: 0,
            clock: 0,
        })
    });

fn cached_proof_bytes(key: &ProofCacheKey, entry: &CachedProof) -> usize {
    let strings = key.0.len()
        + key.1.len()
        + entry.coordinate.len()
        + entry.source.len()
        + entry.price_basis.len()
        + 256;
    let raws = entry
        .raw_stamps
        .iter()
        .map(|(path, _)| path.as_os_str().len() + 64)
        .sum::<usize>();
    std::mem::size_of::<CachedProof>()
        .saturating_add(std::mem::size_of::<ProofCacheKey>())
        .saturating_add(128)
        .saturating_add(strings)
        .saturating_add(raws)
        .saturating_add(entry.row_content_hashes.len().saturating_mul(32 + 48))
}

fn next_cache_tick(cache: &mut VerifiedProofCache) -> u64 {
    loop {
        cache.clock = cache.clock.wrapping_add(1);
        if !cache.lru.contains_key(&cache.clock) {
            return cache.clock;
        }
    }
}

fn remove_cached_proof(cache: &mut VerifiedProofCache, key: &ProofCacheKey) {
    if let Some((old, tick)) = cache.entries.remove(key) {
        cache.total_bytes = cache.total_bytes.saturating_sub(old.approx_bytes);
        cache.lru.remove(&tick);
    }
}

fn proof_cache_get_valid(
    key: &ProofCacheKey,
    root: &str,
    coordinate: &str,
    source: &str,
    basis: &str,
    slots: &mut [Slot],
) -> bool {
    let Ok(mut cache) = VERIFIED_PROOF_CACHE.lock() else {
        return false;
    };
    let valid = match cache.entries.get(key) {
        Some((entry, _tick)) => {
            let proof_path = Path::new(root)
                .join("candle-ingestion/row-proofs")
                .join(format!("{}.json", key.1));
            let proof_ok = authority::path_evidence_stamp(&proof_path)
                .is_ok_and(|stamp| stamp == Some(entry.proof_stamp));
            let raw_ok = entry.raw_stamps.iter().all(|(path, expected)| {
                authority::path_evidence_stamp(path).is_ok_and(|stamp| stamp == Some(*expected))
            });
            let binding_ok =
                entry.coordinate == coordinate && entry.source == source && entry.price_basis == basis;
            let slots_ok = slots
                .iter()
                .all(|slot| entry.row_content_hashes.contains(&slot.hash));
            proof_ok && raw_ok && binding_ok && slots_ok
        }
        None => return false,
    };
    if valid {
        let new_tick = next_cache_tick(&mut cache);
        if let Some((entry, tick)) = cache.entries.remove(key) {
            cache.entries.insert(key.clone(), (entry, new_tick));
            cache.lru.remove(&tick);
            cache.lru.insert(new_tick, key.clone());
        }
        for slot in slots.iter_mut() {
            slot.found = 1;
        }
        true
    } else {
        remove_cached_proof(&mut cache, key);
        false
    }
}

fn proof_cache_insert(key: ProofCacheKey, mut entry: CachedProof) {
    let approx = cached_proof_bytes(&key, &entry);
    if approx > VERIFIED_PROOF_CACHE_MAX_BYTES {
        return;
    }
    let Ok(mut cache) = VERIFIED_PROOF_CACHE.lock() else {
        return;
    };
    remove_cached_proof(&mut cache, &key);
    while cache.entries.len() >= VERIFIED_PROOF_CACHE_MAX_ENTRIES
        || cache.total_bytes.saturating_add(approx) > VERIFIED_PROOF_CACHE_MAX_BYTES
    {
        let Some((&old_tick, old_key)) = cache.lru.iter().next() else {
            break;
        };
        let old_key = old_key.clone();
        cache.lru.remove(&old_tick);
        if let Some((old, _)) = cache.entries.remove(&old_key) {
            cache.total_bytes = cache.total_bytes.saturating_sub(old.approx_bytes);
        }
    }
    entry.approx_bytes = approx;
    let tick = next_cache_tick(&mut cache);
    cache.total_bytes = cache.total_bytes.saturating_add(approx);
    cache.entries.insert(key.clone(), (entry, tick));
    cache.lru.insert(tick, key);
}

#[cfg(test)]
pub(crate) fn clear_verified_proof_cache_for_root(root: &str) {
    if let Ok(mut cache) = VERIFIED_PROOF_CACHE.lock() {
        let keys: Vec<ProofCacheKey> = cache
            .entries
            .keys()
            .filter(|(cached_root, _)| cached_root == root)
            .cloned()
            .collect();
        for key in keys {
            remove_cached_proof(&mut cache, &key);
        }
    }
}

pub(crate) fn verify_proof(
    root: &str,
    coordinate: &str,
    id: &str,
    source: &str,
    basis: &str,
    slots: &mut [Slot],
    evidence: Option<&RefCell<authority::Evidence>>,
    allow_missing: bool,
) -> Result<()> {
    // Only the runtime received-row path (allow_missing without release
    // evidence) may consult the process-local cache. Boot recovery, explicit
    // verify/verify_observed and audit evidence always stream from disk.
    let cacheable = allow_missing && evidence.is_none();
    if cacheable {
        let key = (root.to_owned(), id.to_owned());
        if proof_cache_get_valid(&key, root, coordinate, source, basis, slots) {
            return Ok(());
        }
    }
    let path = format!("candle-ingestion/row-proofs/{id}.json");
    let full_path = Path::new(root).join(&path);
    let mut file = match authority::observed_open(root, &path, evidence) {
        Ok(file) => file,
        Err(error) if allow_missing && authority::is_not_found(&error) => return Ok(()),
        Err(error) => return Err(error),
    };
    let before = evidence
        .map(|_| authority::evidence_stamp(&file))
        .transpose()?;
    let cache_proof_stamp = if cacheable {
        authority::evidence_stamp(&file)
            .ok()
            .filter(|opened| {
                authority::path_evidence_stamp(&full_path).ok().flatten() == Some(*opened)
            })
    } else {
        None
    };
    // Authenticate the immutable proof before following raw references. Reuse
    // this inode and rehash the parsing pass too; never lend a prior read's hash
    // to bytes observed after an in-place modification.
    {
        let mut check = authority::HashRead::new(&mut file, Source::Proof);
        let mut chunk = [0; 64 * 1024];
        while check.read(&mut chunk)? != 0 {}
        ensure!(check.digest() == id, "proof_id mismatch");
    }
    file.seek(SeekFrom::Start(0))?;
    let hash = authority::HashRead::new(file, Source::Proof);
    let allowance = Rc::new(authority::ScalarMemory::new(authority::budget(root)?));
    let mut input = DecodeRead {
        inner: BufReader::with_capacity(64 * 1024, hash),
        memory: allowance.clone(),
    };
    let storage = RefCell::new(None);
    let collector = cacheable.then(|| RefCell::new(ProofMetaCollector::new(true)));
    let result = {
        let mut decoder = serde_json::Deserializer::from_reader(&mut input);
        ProofSeed {
            root,
            coordinate,
            source,
            basis,
            slots,
            storage: &storage,
            allowance: allowance.clone(),
            evidence,
            allow_missing,
            meta: collector.as_ref(),
            bind: true,
        }
        .deserialize(&mut decoder)
        .and_then(|()| {
            allowance.reset();
            decoder.end()
        })
    };
    if let Some(error) = allowance.error.borrow_mut().take() {
        return Err(error);
    }
    result?;
    ensure!(input.inner.get_ref().digest() == id, "proof_id mismatch");
    if let Some(error) = storage.into_inner() {
        return Err(error);
    }
    ensure!(
        slots.iter().all(|s| s.found == 1),
        "row content absent from proof"
    );
    let hash = input.inner.into_inner();
    if let Some(evidence) = evidence {
        evidence.borrow_mut().record(
            authority::MeasuredFile {
                kind: "proof".into(),
                path,
                sha256: hash.digest(),
                bytes: hash.bytes,
            },
            hash.inner,
            before.expect("release proof stamp"),
        )?;
    } else if let Some(collector) = collector {
        let after_fd = authority::evidence_stamp(&hash.inner).ok();
        let after_path = authority::path_evidence_stamp(&full_path).ok().flatten();
        let mut collected = collector.into_inner();
        let proof_ok = cache_proof_stamp.is_some()
            && after_fd == cache_proof_stamp
            && after_path == cache_proof_stamp;
        if collected.cacheable && collected.collect_stamps && proof_ok {
            let proof_stamp = cache_proof_stamp.unwrap();
            let entry = CachedProof {
                proof_stamp,
                raw_stamps: std::mem::take(&mut collected.raw_stamps),
                coordinate: collected.meta.coordinate,
                source: collected.meta.source,
                price_basis: collected.meta.price_basis,
                row_content_hashes: collected.meta.row_content_hashes,
                approx_bytes: 0,
            };
            proof_cache_insert((root.to_owned(), id.to_owned()), entry);
        }
    }
    Ok(())
}

/// Verify one proof file and its referenced provider raw files, returning the
/// decoded binding metadata without retaining provider raw payloads. Used by
/// the call-local KRX finality witness cache.
pub(crate) fn verify_proof_meta(root: &str, coordinate: &str, id: &str) -> Result<ProofMeta> {
    let path = format!("candle-ingestion/row-proofs/{id}.json");
    let full_path = Path::new(root).join(&path);
    let mut file = authority::open(&full_path)?;
    {
        let mut check = authority::HashRead::new(&mut file, Source::Proof);
        let mut chunk = [0; 64 * 1024];
        while check.read(&mut chunk)? != 0 {}
        ensure!(check.digest() == id, "proof_id mismatch");
    }
    file.seek(SeekFrom::Start(0))?;
    let hash = authority::HashRead::new(file, Source::Proof);
    let allowance = Rc::new(authority::ScalarMemory::new(authority::budget(root)?));
    let mut input = DecodeRead {
        inner: BufReader::with_capacity(64 * 1024, hash),
        memory: allowance.clone(),
    };
    let storage = RefCell::new(None);
    let collector = RefCell::new(ProofMetaCollector::new(false));
    let mut slots: [Slot; 0] = [];
    let result = {
        let mut decoder = serde_json::Deserializer::from_reader(&mut input);
        ProofSeed {
            root,
            coordinate,
            source: "",
            basis: "",
            slots: &mut slots,
            storage: &storage,
            allowance: allowance.clone(),
            evidence: None,
            allow_missing: false,
            meta: Some(&collector),
            bind: false,
        }
        .deserialize(&mut decoder)
        .and_then(|()| {
            allowance.reset();
            decoder.end()
        })
    };
    if let Some(error) = allowance.error.borrow_mut().take() {
        return Err(error);
    }
    result?;
    ensure!(input.inner.get_ref().digest() == id, "proof_id mismatch");
    if let Some(error) = storage.into_inner() {
        return Err(error);
    }
    let meta = collector.into_inner().meta;
    ensure!(meta.coordinate == coordinate, "proof coordinate mismatch");
    Ok(meta)
}
