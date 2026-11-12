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
    fmt,
    io::{BufReader, Read, Seek, SeekFrom},
    rc::Rc,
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
                    if map.next_value::<String>()? != self.coordinate {
                        return Err(de::Error::custom("proof coordinate mismatch"));
                    }
                }
                "source" => {
                    if map.next_value::<String>()? != self.source {
                        return Err(de::Error::custom("proof source mismatch"));
                    }
                }
                "price_basis" => {
                    if map.next_value::<String>()? != self.basis {
                        return Err(de::Error::custom("proof basis mismatch"));
                    }
                }
                "provider_proofs" => map.next_value_seed(Pages {
                    root: self.root,
                    storage: self.storage,
                    allowance: self.allowance.clone(),
                    evidence: self.evidence,
                    allow_missing: self.allow_missing,
                })?,
                "row_content_hashes" => map.next_value_seed(Hashes {
                    slots: &mut *self.slots,
                    allowance: self.allowance.clone(),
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
            let hash =
                match authority::hash_observed(self.root, &expected, Source::Raw, self.evidence) {
                    Ok(hash) => hash,
                    Err(error) if self.allow_missing && authority::is_not_found(&error) => continue,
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
    let path = format!("candle-ingestion/row-proofs/{id}.json");
    let mut file = match authority::observed_open(root, &path, evidence) {
        Ok(file) => file,
        Err(error) if allow_missing && authority::is_not_found(&error) => return Ok(()),
        Err(error) => return Err(error),
    };
    let before = evidence
        .map(|_| authority::evidence_stamp(&file))
        .transpose()?;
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
    if let Some(evidence) = evidence {
        let hash = input.inner.into_inner();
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
    }
    Ok(())
}
