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
    collections::{BTreeMap, HashMap},
    fmt,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, LazyLock, Mutex},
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
#[derive(Clone, Debug, Default)]
pub(crate) struct SortedHashes(Box<[[u8; 32]]>);
impl SortedHashes {
    fn from_unsorted(mut hashes: Vec<[u8; 32]>) -> Self {
        hashes.sort_unstable();
        hashes.dedup();
        Self(hashes.into_boxed_slice())
    }
    pub(crate) fn contains(&self, hash: &[u8; 32]) -> bool {
        self.0.binary_search(hash).is_ok()
    }
}
pub(crate) struct ProofMeta {
    pub coordinate: String,
    pub source: String,
    pub price_basis: String,
    pub row_content_hashes: SortedHashes,
}
struct ProofMetaCollector {
    coordinate: String,
    source: String,
    price_basis: String,
    row_content_hashes: Vec<[u8; 32]>,
    raw_stamps: Vec<(PathBuf, EvidenceStamp)>,
    cacheable: bool,
    collect_stamps: bool,
}
impl ProofMetaCollector {
    fn new(collect_stamps: bool) -> Self {
        Self {
            coordinate: String::new(),
            source: String::new(),
            price_basis: String::new(),
            row_content_hashes: Vec::new(),
            raw_stamps: Vec::new(),
            cacheable: true,
            collect_stamps,
        }
    }
    fn abort_cache_collection(&mut self) {
        self.cacheable = false;
        self.row_content_hashes.clear();
        self.row_content_hashes.shrink_to_fit();
        self.raw_stamps.clear();
        self.raw_stamps.shrink_to_fit();
    }
    fn into_meta(self) -> ProofMeta {
        ProofMeta {
            coordinate: self.coordinate,
            source: self.source,
            price_basis: self.price_basis,
            row_content_hashes: SortedHashes::from_unsorted(self.row_content_hashes),
        }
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
                        meta.borrow_mut().coordinate = value.clone();
                    }
                    if self.bind && value != self.coordinate {
                        return Err(de::Error::custom("proof coordinate mismatch"));
                    }
                }
                "source" => {
                    let value: String = map.next_value()?;
                    if let Some(meta) = self.meta {
                        meta.borrow_mut().source = value.clone();
                    }
                    if self.bind && value != self.source {
                        return Err(de::Error::custom("proof source mismatch"));
                    }
                }
                "price_basis" => {
                    let value: String = map.next_value()?;
                    if let Some(meta) = self.meta {
                        meta.borrow_mut().price_basis = value.clone();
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
                        collected.row_content_hashes.push(key);
                        if collected
                            .row_content_hashes
                            .len()
                            .saturating_mul(32)
                            > VERIFIED_PROOF_CACHE_MAX_BYTES
                        {
                            collected.abort_cache_collection();
                        }
                    }
                } else {
                    // Call-local KRX witness verification still collects the
                    // full hash list for membership checks.
                    collected.row_content_hashes.push(key);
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
const VERIFIED_PROOF_CACHE_MAX_ENTRIES: usize = 65_536;
const VERIFIED_PROOF_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;
const SINGLE_PASS_PROOF_MAX_BYTES: usize = 512 * 1024;
type ProofCacheKey = (String, String);
struct CachedProof {
    proof_stamp: EvidenceStamp,
    raw_stamps: Vec<(PathBuf, EvidenceStamp)>,
    coordinate: String,
    source: String,
    price_basis: String,
    row_content_hashes: Box<[[u8; 32]]>,
    approx_bytes: usize,
}
struct VerifiedProofCache {
    entries: HashMap<ProofCacheKey, (Arc<CachedProof>, u64)>,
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
        .saturating_add(entry.row_content_hashes.len().saturating_mul(32))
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

fn bump_cached_proof_lru(cache: &mut VerifiedProofCache, key: &ProofCacheKey, entry: &Arc<CachedProof>) {
    let same = cache
        .entries
        .get(key)
        .is_some_and(|(current, _)| Arc::ptr_eq(current, entry));
    if !same {
        return;
    }
    let new_tick = next_cache_tick(cache);
    if let Some((current, tick)) = cache.entries.remove(key) {
        cache.entries.insert(key.clone(), (current, new_tick));
        cache.lru.remove(&tick);
        cache.lru.insert(new_tick, key.clone());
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
    let entry = {
        let Ok(mut cache) = VERIFIED_PROOF_CACHE.lock() else {
            return false;
        };
        let Some((entry, _tick)) = cache.entries.get(key) else {
            return false;
        };
        let binding_ok =
            entry.coordinate == coordinate && entry.source == source && entry.price_basis == basis;
        let slots_ok = slots
            .iter()
            .all(|slot| entry.row_content_hashes.binary_search(&slot.hash).is_ok());
        if !(binding_ok && slots_ok) {
            remove_cached_proof(&mut cache, key);
            return false;
        }
        entry.clone()
    };
    // Filesystem stat syscalls happen without the cache mutex held.
    let proof_path = Path::new(root)
        .join("candle-ingestion/row-proofs")
        .join(format!("{}.json", key.1));
    let proof_ok = authority::path_evidence_stamp(&proof_path)
        .is_ok_and(|stamp| stamp == Some(entry.proof_stamp));
    let raw_ok = entry.raw_stamps.iter().all(|(path, expected)| {
        authority::path_evidence_stamp(path).is_ok_and(|stamp| stamp == Some(*expected))
    });
    let valid = proof_ok && raw_ok;
    let Ok(mut cache) = VERIFIED_PROOF_CACHE.lock() else {
        return false;
    };
    if valid {
        bump_cached_proof_lru(&mut cache, key, &entry);
        drop(cache);
        for slot in slots.iter_mut() {
            slot.found = 1;
        }
        true
    } else {
        // Never evict a concurrently refreshed entry for the same key.
        let same = cache
            .entries
            .get(key)
            .is_some_and(|(current, _)| Arc::ptr_eq(current, &entry));
        if same {
            remove_cached_proof(&mut cache, key);
        }
        false
    }
}

fn insert_cached_proof(
    cache: &mut VerifiedProofCache,
    key: ProofCacheKey,
    mut entry: CachedProof,
    max_entries: usize,
    max_bytes: usize,
) {
    let approx = cached_proof_bytes(&key, &entry);
    if approx > max_bytes {
        return;
    }
    remove_cached_proof(cache, &key);
    while cache.entries.len() >= max_entries
        || cache.total_bytes.saturating_add(approx) > max_bytes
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
    let tick = next_cache_tick(cache);
    cache.total_bytes = cache.total_bytes.saturating_add(approx);
    cache.entries.insert(key.clone(), (Arc::new(entry), tick));
    cache.lru.insert(tick, key);
}

fn proof_cache_insert(key: ProofCacheKey, entry: CachedProof) {
    let Ok(mut cache) = VERIFIED_PROOF_CACHE.lock() else {
        return;
    };
    insert_cached_proof(
        &mut cache,
        key,
        entry,
        VERIFIED_PROOF_CACHE_MAX_ENTRIES,
        VERIFIED_PROOF_CACHE_MAX_BYTES,
    );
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
    let allowance = Rc::new(authority::ScalarMemory::new(authority::budget(root)?));
    let storage = RefCell::new(None);
    let collector = cacheable.then(|| RefCell::new(ProofMetaCollector::new(true)));
    // General proofs up to 512 KiB are authenticated once into a bounded buffer
    // and parsed from that exact verified slice (no second read/seek/hash).
    // Larger or unknown-size files keep the 2-pass streaming verification.
    let fast_len = file
        .metadata()
        .ok()
        .filter(|meta| meta.file_type().is_file())
        .and_then(|meta| usize::try_from(meta.len()).ok())
        .filter(|len| *len <= SINGLE_PASS_PROOF_MAX_BYTES);
    let parsed = (|| -> Result<(File, String, u64)> {
        if let Some(fast_len) = fast_len {
            let mut buf = Vec::with_capacity(fast_len);
            {
                let mut reader = authority::HashRead::new(
                    (&mut file).take((SINGLE_PASS_PROOF_MAX_BYTES + 1) as u64),
                    Source::Proof,
                );
                reader.read_to_end(&mut buf)?;
                ensure!(reader.digest() == id, "proof_id mismatch");
            }
            ensure!(
                buf.len() <= SINGLE_PASS_PROOF_MAX_BYTES,
                "proof grew beyond single-pass cap"
            );
            allowance.consume(&buf, true)?;
            let result = {
                let mut decoder = serde_json::Deserializer::from_slice(&buf);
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
            let bytes = buf.len() as u64;
            return Ok((file, id.to_owned(), bytes));
        }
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
        let mut input = DecodeRead {
            inner: BufReader::with_capacity(64 * 1024, hash),
            memory: allowance.clone(),
        };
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
        let hash = input.inner.into_inner();
        let digest = hash.digest();
        let bytes = hash.bytes_read();
        Ok((hash.into_inner(), digest, bytes))
    })();
    let (file, digest, bytes) = parsed?;
    if let Some(error) = storage.into_inner() {
        return Err(error);
    }
    ensure!(
        slots.iter().all(|s| s.found == 1),
        "row content absent from proof"
    );
    if let Some(evidence) = evidence {
        evidence.borrow_mut().record(
            authority::MeasuredFile {
                kind: "proof".into(),
                path,
                sha256: digest,
                bytes,
            },
            file,
            before.expect("release proof stamp"),
        )?;
    } else if let Some(collector) = collector {
        let after_fd = authority::evidence_stamp(&file).ok();
        let after_path = authority::path_evidence_stamp(&full_path).ok().flatten();
        let mut collected = collector.into_inner();
        let proof_ok = cache_proof_stamp.is_some()
            && after_fd == cache_proof_stamp
            && after_path == cache_proof_stamp;
        if collected.cacheable && collected.collect_stamps && proof_ok {
            let proof_stamp = cache_proof_stamp.unwrap();
            let raw_stamps = std::mem::take(&mut collected.raw_stamps);
            let ProofMeta {
                coordinate,
                source,
                price_basis,
                row_content_hashes,
            } = collected.into_meta();
            let entry = CachedProof {
                proof_stamp,
                raw_stamps,
                coordinate,
                source,
                price_basis,
                row_content_hashes: row_content_hashes.0,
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
    let meta = collector.into_inner().into_meta();
    ensure!(meta.coordinate == coordinate, "proof coordinate mismatch");
    Ok(meta)
}

#[cfg(test)]
mod bt147_proof_cache_tests {
    use super::*;
    use crate::candle::Candle;
    use crate::candle_authority::Slot;
    use crate::candle_csv::Row;
    use crate::candle_ingestion::{EndProof, ProviderProof};

    fn slot_for(row: &Row) -> Slot {
        let mut hash = [0u8; 32];
        hex::decode_to_slice(row.content_hash(), &mut hash).unwrap();
        Slot {
            hash,
            ordinal: 0,
            group: 0,
            found: 0,
        }
    }

    fn slots_for(rows: &[Row]) -> Vec<Slot> {
        rows.iter().map(slot_for).collect()
    }

    fn cache_entry(root: &str, id: &str) -> Option<Arc<CachedProof>> {
        let cache = VERIFIED_PROOF_CACHE.lock().unwrap();
        cache
            .entries
            .get(&(root.to_owned(), id.to_owned()))
            .map(|(entry, _)| entry.clone())
    }

    #[test]
    fn bt147_compact_proof_cache_accepts_valid_rejects_missing_and_tampered_stamps() {
        let root_dir = crate::test_temp::TestTempDir::new("bt147-proof-cache");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let coordinate = "candle-store/krx/D/005930.csv";
        let raw = r#"{"rsp_cd":"00000","fixture":"proof cache"}"#;
        let page = ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "fixture_tr".into(),
            raw_response: raw.into(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            response_at: "2026-09-06T00:00:00Z".into(),
            end_proof: Some(EndProof::TrContN),
            ..Default::default()
        };
        let candles = [
            Candle::new(1_788_220_800, 100., 101., 99., 100., 10.),
            Candle::new(1_788_307_200, 101., 102., 100., 101., 11.),
        ];
        let rows = crate::candle_provenance::attribute_with(
            &root,
            coordinate,
            &candles,
            "D",
            vec![page],
        )
        .unwrap();
        clear_verified_proof_cache_for_root(&root);
        let id = rows[0].proof_id.clone();
        let proof_path = crate::candle_provenance::path(&root, &id);
        let original_proof = std::fs::read(&proof_path).unwrap();

        // First verify populates the compact sorted cache.
        let mut slots = slots_for(&rows);
        verify_proof(
            &root,
            coordinate,
            &id,
            &rows[0].source,
            &rows[0].price_basis,
            &mut slots,
            None,
            true,
        )
        .unwrap();
        assert!(slots.iter().all(|slot| slot.found == 1));
        let entry = cache_entry(&root, &id).expect("cache entry inserted");
        assert_eq!(entry.row_content_hashes.len(), 2);
        assert!(entry
            .row_content_hashes
            .windows(2)
            .all(|pair| pair[0] < pair[1]));
        for slot in &slots {
            assert!(entry.row_content_hashes.binary_search(&slot.hash).is_ok());
        }
        assert_eq!(
            entry.approx_bytes,
            cached_proof_bytes(&(root.clone(), id.clone()), &entry)
        );

        // A cached hit accepts the valid rows.
        let mut slots = slots_for(&rows);
        verify_proof(
            &root,
            coordinate,
            &id,
            &rows[0].source,
            &rows[0].price_basis,
            &mut slots,
            None,
            true,
        )
        .unwrap();
        assert!(slots.iter().all(|slot| slot.found == 1));

        // Missing row is rejected and the stale cache entry is retired.
        let mut missing = slots_for(&rows);
        missing[0].hash[0] ^= 0xff;
        let error = verify_proof(
            &root,
            coordinate,
            &id,
            &rows[0].source,
            &rows[0].price_basis,
            &mut missing,
            None,
            true,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("row content absent from proof"),
            "{error:#}"
        );
        assert!(cache_entry(&root, &id).is_none());

        // Repopulate, then tamper the proof file: stamp mismatch misses the
        // cache and the full hash verification fails closed.
        let mut slots = slots_for(&rows);
        verify_proof(
            &root,
            coordinate,
            &id,
            &rows[0].source,
            &rows[0].price_basis,
            &mut slots,
            None,
            true,
        )
        .unwrap();
        assert!(cache_entry(&root, &id).is_some());
        let mut tampered_proof = original_proof.clone();
        tampered_proof[0] ^= 0x01;
        std::fs::write(&proof_path, &tampered_proof).unwrap();
        let mut slots = slots_for(&rows);
        let error = verify_proof(
            &root,
            coordinate,
            &id,
            &rows[0].source,
            &rows[0].price_basis,
            &mut slots,
            None,
            true,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("proof_id mismatch")
                || error.to_string().contains("expected value"),
            "tampered proof must fail full verification: {error:#}"
        );
        assert!(cache_entry(&root, &id).is_none());
        std::fs::write(&proof_path, &original_proof).unwrap();

        // Repopulate, then tamper the referenced provider raw file: the raw
        // stamp check misses the cache and full verification rejects the hash.
        let mut slots = slots_for(&rows);
        verify_proof(
            &root,
            coordinate,
            &id,
            &rows[0].source,
            &rows[0].price_basis,
            &mut slots,
            None,
            true,
        )
        .unwrap();
        let proof: crate::candle_provenance::Proof =
            serde_json::from_slice(&original_proof).unwrap();
        let raw_path = Path::new(&root).join(&proof.provider_proofs[0].raw_response_ref);
        let mut raw_bytes = std::fs::read(&raw_path).unwrap();
        raw_bytes[0] ^= 0x01;
        std::fs::write(&raw_path, &raw_bytes).unwrap();
        let mut slots = slots_for(&rows);
        let error = verify_proof(
            &root,
            coordinate,
            &id,
            &rows[0].source,
            &rows[0].price_basis,
            &mut slots,
            None,
            true,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("provider raw hash mismatch"),
            "tampered raw must fail full verification: {error:#}"
        );
        assert!(cache_entry(&root, &id).is_none());
    }

    #[test]
    fn bt147_proof_cache_keeps_over_4096_entries_and_respects_32mib_byte_cap() {
        assert_eq!(VERIFIED_PROOF_CACHE_MAX_ENTRIES, 65_536);
        assert_eq!(VERIFIED_PROOF_CACHE_MAX_BYTES, 32 * 1024 * 1024);
        let mut cache = VerifiedProofCache {
            entries: HashMap::new(),
            lru: BTreeMap::new(),
            total_bytes: 0,
            clock: 0,
        };
        let entry = |seed: u8, hashes: usize| CachedProof {
            proof_stamp: (seed as u64, 0, 0, 0, 0, 0, 0),
            raw_stamps: Vec::new(),
            coordinate: "candle-store/krx/D/005930.csv".into(),
            source: "ls".into(),
            price_basis: "adjusted".into(),
            row_content_hashes: vec![[seed; 32]; hashes].into_boxed_slice(),
            approx_bytes: 0,
        };
        for index in 0..5_000u64 {
            insert_cached_proof(
                &mut cache,
                ("bt147-cap-root".into(), format!("small-{index:05}")),
                entry((index % 251) as u8, 0),
                VERIFIED_PROOF_CACHE_MAX_ENTRIES,
                VERIFIED_PROOF_CACHE_MAX_BYTES,
            );
        }
        assert_eq!(
            cache.entries.len(),
            5_000,
            "the raised entry cap must retain more than the old 4096 proof entries"
        );
        assert!(cache.total_bytes <= VERIFIED_PROOF_CACHE_MAX_BYTES);
        assert_eq!(cache.lru.len(), cache.entries.len());

        for index in 0..300u64 {
            insert_cached_proof(
                &mut cache,
                ("bt147-cap-root".into(), format!("large-{index:05}")),
                entry((index % 251) as u8, 4_096),
                VERIFIED_PROOF_CACHE_MAX_ENTRIES,
                VERIFIED_PROOF_CACHE_MAX_BYTES,
            );
        }
        assert!(cache.total_bytes <= VERIFIED_PROOF_CACHE_MAX_BYTES);
        assert!(cache.entries.len() < 300);
        assert!(!cache
            .entries
            .contains_key(&("bt147-cap-root".into(), "small-00000".into())));
        assert!(cache
            .entries
            .contains_key(&("bt147-cap-root".into(), "large-00299".into())));
        assert_eq!(cache.lru.len(), cache.entries.len());
    }
}
