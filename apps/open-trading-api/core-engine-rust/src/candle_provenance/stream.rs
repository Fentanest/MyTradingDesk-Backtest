//! Only the three growing containers use seeds. Scalar/page decoding remains
//! serde's; hashes cover raw read bytes, not reserialized JSON.
use crate::{candle_authority::{self as authority, Slot}, candle_ingestion::ProviderProof, boot_recovery_metrics::Source};
use anyhow::{Result, ensure};
use serde::de::{self, DeserializeSeed, Visitor, MapAccess, SeqAccess, IgnoredAny};
use std::{fmt, cell::{Cell, RefCell}, rc::Rc, io::{Read, BufReader}};

// serde may allocate while decoding a scalar/page. A wire allowance bounds
// that allocation before it happens; 64x the allowance fits the reserved 0.5MiB
// scalar workspace, including arrays of tiny strings within one ProviderProof.
struct DecodeRead<R> { inner: R, remaining: Rc<Cell<usize>>, exceeded: Rc<Cell<bool>> }
impl<R: Read> Read for DecodeRead<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.remaining.get() == 0 { self.exceeded.set(true); return Err(std::io::Error::other("proof scalar workspace")); }
        let len = buf.len().min(self.remaining.get()); let n = self.inner.read(&mut buf[..len])?;
        self.remaining.set(self.remaining.get()-n); Ok(n)
    }
}
struct ProofSeed<'a> { root: &'a str, coordinate: &'a str, source: &'a str, basis: &'a str, slots: &'a mut [Slot], storage: &'a RefCell<Option<anyhow::Error>>, allowance: Rc<Cell<usize>> }
impl<'de> DeserializeSeed<'de> for ProofSeed<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> { d.deserialize_map(self) }
}
impl<'de> Visitor<'de> for ProofSeed<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("row proof") }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<(), M::Error> {
        let mut seen = 0u8;
        loop {
            self.allowance.set(authority::ITEM_WIRE);
            let Some(key) = map.next_key::<String>()? else { break };
            let bit = match key.as_str() { "schema_version"=>1, "coordinate"=>2, "source"=>4, "price_basis"=>8, "provider_proofs"=>16, "row_content_hashes"=>32, "krx_finality"=>64, _=>0 };
            if bit != 0 && seen & bit != 0 { return Err(de::Error::custom("duplicate proof field")); } seen |= bit;
            match key.as_str() {
                "schema_version" => { let _: u32 = map.next_value()?; }
                "coordinate" => { if map.next_value::<String>()? != self.coordinate { return Err(de::Error::custom("proof coordinate mismatch")); } }
                "source" => { if map.next_value::<String>()? != self.source { return Err(de::Error::custom("proof source mismatch")); } }
                "price_basis" => { if map.next_value::<String>()? != self.basis { return Err(de::Error::custom("proof basis mismatch")); } }
                "provider_proofs" => map.next_value_seed(Pages { root: self.root, storage: self.storage, allowance: self.allowance.clone() })?,
                "row_content_hashes" => map.next_value_seed(Hashes { slots: &mut *self.slots, allowance: self.allowance.clone() })?,
                "krx_finality" => map.next_value_seed(Finality { allowance: self.allowance.clone() })?,
                _ => { let _: IgnoredAny = map.next_value()?; }
            }
        }
        if seen & 63 != 63 { return Err(de::Error::custom("missing proof field")); }
        Ok(())
    }
}
struct Hashes<'a> { slots: &'a mut [Slot], allowance: Rc<Cell<usize>> }
impl<'de> DeserializeSeed<'de> for Hashes<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> { d.deserialize_seq(self) }
}
impl<'de> Visitor<'de> for Hashes<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("content hashes") }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> std::result::Result<(), S::Error> {
        loop {
            self.allowance.set(authority::ITEM_WIRE);
            let Some(hash) = seq.next_element::<String>()? else { break };
            // Arbitrary unused strings were allowed by the old membership set.
            if !crate::candle_csv::is_hash(&hash) { continue; }
            let mut key = [0;32]; hex::decode_to_slice(hash, &mut key).map_err(de::Error::custom)?;
            let start = self.slots.partition_point(|s| s.hash < key);
            for slot in self.slots[start..].iter_mut().take_while(|s| s.hash == key) { slot.found = 1; }
        }
        Ok(())
    }
}
struct Pages<'a> { root: &'a str, storage: &'a RefCell<Option<anyhow::Error>>, allowance: Rc<Cell<usize>> }
impl<'de> DeserializeSeed<'de> for Pages<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> { d.deserialize_seq(self) }
}
impl<'de> Visitor<'de> for Pages<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("provider proofs") }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> std::result::Result<(), S::Error> {
        loop {
            self.allowance.set(authority::ITEM_WIRE);
            let Some(page) = seq.next_element::<ProviderProof>()? else { break };
            let expected = format!("candle-ingestion/provider-raw/{}.json", page.response_hash);
            if page.raw_response_ref != expected { return Err(de::Error::custom("provider raw hash mismatch")); }
            let hash = match authority::hash_file(&std::path::Path::new(self.root).join(expected), Source::Raw) {
                Ok(hash) => hash,
                Err(error) => { *self.storage.borrow_mut() = Some(error); return Err(de::Error::custom("provider raw storage")); }
            };
            if hash != page.response_hash { return Err(de::Error::custom("provider raw hash mismatch")); }
        }
        Ok(())
    }
}
struct Finality { allowance: Rc<Cell<usize>> }
impl<'de> DeserializeSeed<'de> for Finality {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> { d.deserialize_option(self) }
}
impl<'de> Visitor<'de> for Finality {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("optional finality map") }
    fn visit_none<E: de::Error>(self) -> std::result::Result<(), E> { Ok(()) }
    fn visit_some<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> { d.deserialize_map(self) }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<(), M::Error> {
        loop { self.allowance.set(authority::ITEM_WIRE); if map.next_entry::<String, bool>()?.is_none() { break; } } Ok(())
    }
}
pub(crate) fn verify_proof(root: &str, coordinate: &str, id: &str, source: &str, basis: &str, slots: &mut [Slot]) -> Result<()> {
    let hash = authority::HashRead::new(authority::open(&super::path(root,id))?, Source::Proof);
    let allowance = Rc::new(Cell::new(authority::ITEM_WIRE)); let exceeded = Rc::new(Cell::new(false));
    let mut input = DecodeRead { inner: BufReader::with_capacity(64*1024, hash), remaining: allowance.clone(), exceeded: exceeded.clone() };
    let storage = RefCell::new(None);
    let result = {
        let mut decoder = serde_json::Deserializer::from_reader(&mut input);
        ProofSeed { root, coordinate, source, basis, slots, storage: &storage, allowance: allowance.clone() }.deserialize(&mut decoder)
            .and_then(|()| { allowance.set(authority::ITEM_WIRE); decoder.end() })
    };
    if let Some(error) = storage.into_inner() { return Err(error); }
    if exceeded.get() { return Err(authority::capacity("proof scalar workspace")); }
    result?;
    ensure!(input.inner.get_ref().digest() == id, "proof_id mismatch");
    ensure!(slots.iter().all(|s| s.found == 1), "row content absent from proof");
    Ok(())
}
