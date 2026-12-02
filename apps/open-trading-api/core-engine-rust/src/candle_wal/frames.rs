//! Frame-sized reuse of the existing decoder; no all-journal Record vector.
use super::*;
use std::io::{Read, Seek, SeekFrom};
pub(super) struct ChargedRecord {
    pub record: Record,
    pub memory: (
        crate::series_ledger_store::owner::Ticket,
        crate::series_ledger_store::owner::Ticket,
    ),
}
pub(super) struct Frames {
    file: std::fs::File,
    length: u64,
    at: u64,
    pub complete: bool,
    budget: std::sync::Arc<crate::series_ledger_store::owner::Budget>,
}
impl Frames {
    pub fn open(path: &Path, view: &ReadView) -> Result<Self> {
        let file = crate::candle_authority::open(path)?;
        Self::from_file(file, view.authority_budget())
    }
    pub fn from_file(
        file: std::fs::File,
        budget: std::sync::Arc<crate::series_ledger_store::owner::Budget>,
    ) -> Result<Self> {
        let length = file.metadata()?.len();
        Ok(Self {
            file,
            length,
            at: 0,
            complete: true,
            budget,
        })
    }
    fn at(&mut self, at: u64) -> Result<Option<(ChargedRecord, u64)>> {
        use crate::boot_recovery_metrics::{CountRead, Source};
        if self.length.saturating_sub(at) < HEADER as u64 {
            return Ok(None);
        }
        self.file.seek(SeekFrom::Start(at))?;
        let mut reader = CountRead {
            inner: &mut self.file,
            source: Source::Wal,
        };
        let mut header = [0; HEADER];
        reader.read_exact(&mut header)?;
        let len = u32::from_be_bytes(header[4..8].try_into().unwrap()) as usize;
        if &header[..4] != MAGIC || len > MAX_FRAME || at + HEADER as u64 + len as u64 > self.length
        {
            return Ok(None);
        }
        let _memory = self
            .budget
            .reserve((len + HEADER).checked_mul(4).context("frame size")?)?;
        let mut bytes = Vec::with_capacity(HEADER + len);
        bytes.extend_from_slice(&header);
        bytes.resize(HEADER + len, 0);
        reader.read_exact(&mut bytes[HEADER..])?;
        let strings = bytes.iter().filter(|b| **b == b'"').count();
        let containers = bytes
            .iter()
            .filter(|b| matches!(**b, b'[' | b'{'))
            .count()
            .saturating_add(1);
        let charge = strings
            .checked_mul(std::mem::size_of::<String>())
            .and_then(|n| n.checked_mul(4))
            .and_then(|n| {
                containers
                    .checked_mul(std::mem::size_of::<Record>())?
                    .checked_mul(4)?
                    .checked_add(n)
            })
            .context("frame JSON accounting overflow")?;
        let _decode = self.budget.reserve(charge)?;
        // A checksum-valid malformed record remains an error, not torn tail.
        let (mut records, valid) = decode_records(&bytes)?;
        Ok((valid == bytes.len())
            .then(|| {
                records.pop().map(|record| {
                    (
                        ChargedRecord {
                            record,
                            memory: (_memory, _decode),
                        },
                        HEADER as u64 + len as u64,
                    )
                })
            })
            .flatten())
    }
    pub fn next(&mut self) -> Result<Option<ChargedRecord>> {
        if self.at == self.length {
            return Ok(None);
        }
        let at = self.at;
        if let Some((record, consumed)) = self.at(at)? {
            self.at += consumed;
            return Ok(Some(record));
        }
        // Only failure pays for resynchronization, with the same three cases
        // as decode_records. Reuse frame decoding rather than a new JSON parser.
        for later in at + 1..self.length.saturating_sub(HEADER as u64) + 1 {
            match self.at(later) {
                Ok(Some(_)) => bail!("middle WAL checksum/framing corruption"),
                Err(error) if is_storage_error(&error) => return Err(error),
                _ => {}
            }
        }
        self.file.seek(SeekFrom::Start(at))?;
        let mut header = [0; HEADER];
        let n = crate::candle_audit::read(
            &mut self.file,
            &mut header,
            crate::boot_recovery_metrics::Source::Wal,
        )?;
        crate::boot_recovery_metrics::add(crate::boot_recovery_metrics::Source::Wal, n);
        if n == HEADER && &header[..4] == MAGIC {
            let len = u32::from_be_bytes(header[4..8].try_into().unwrap()) as u64;
            if len <= MAX_FRAME as u64 && at + HEADER as u64 + len < self.length {
                bail!("middle WAL corruption before torn tail");
            }
        }
        self.complete = false;
        self.at = self.length;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boot_fast_streaming_frame_decoder_keeps_corruption_classes() {
        let root_dir = crate::test_temp::TestTempDir::new("boot-frame");
        let root = root_dir.to_path_buf();
        fs::create_dir_all(&root).unwrap();
        let owner = crate::series_ledger_store::test_owner(&root);
        let view = owner.try_read_view().unwrap();
        let path = root.join("input.wal");
        let record = Record::Prepare {
            tx_id: "tx".into(),
            coordinate: "candle-store/us/1m/AAPL.csv".into(),
            old_sha: None,
            new_sha: sha(b"csv"),
            proof_ids: vec![],
            temp_name: "x.tmp".into(),
            replace_image: false,
        };
        append(&path, &record).unwrap();
        append(&path, &Record::Commit { tx_id: "tx".into() }).unwrap();
        let original = fs::read(&path).unwrap();
        let mut tail = original.clone();
        tail.extend_from_slice(b"NCW2\0\0");
        let mut middle = original.clone();
        middle[12] ^= 1;
        let payload = br#"{"kind":"UNRECOGNIZED"}"#;
        let len = (payload.len() as u32).to_be_bytes();
        let mut hashed = len.to_vec();
        hashed.extend_from_slice(payload);
        let mut malformed = MAGIC.to_vec();
        malformed.extend_from_slice(&len);
        malformed.extend_from_slice(&hex::decode(sha(&hashed)).unwrap());
        malformed.extend_from_slice(payload);
        for bytes in [original, tail, middle, malformed] {
            fs::write(&path, &bytes).unwrap();
            let reference = decode_records(&bytes);
            let mut stream = Frames::open(&path, &view).unwrap();
            let mut decoded = Vec::new();
            let result: Result<()> = (|| {
                while let Some(r) = stream.next()? {
                    decoded.push(r.record);
                }
                Ok(())
            })();
            match reference {
                Ok((records, valid)) => {
                    result.unwrap();
                    assert_eq!(stream.complete, valid == bytes.len());
                    assert_eq!(
                        serde_json::to_value(records).unwrap(),
                        serde_json::to_value(decoded).unwrap()
                    );
                }
                Err(_) => assert!(result.is_err()),
            }
        }
        assert_eq!(owner.memory_usage().1, 0);
        drop(view);
        drop(owner);
        fs::remove_dir_all(root).unwrap();
    }
}
