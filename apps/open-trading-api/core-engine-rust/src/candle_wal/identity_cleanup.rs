//! Narrow recovery for an explicitly archived TR-1 replacement. Ordinary
//! startup still refuses PREPARE-only physical-v2 writes (CALREPLAY invariant).
use super::*;

pub(crate) fn identity_cleanup_replace(
    permit: &RuntimeWritePermit,
    root: &str,
    path: &Path,
    rows: &[Row],
    before: &str,
    after: &str,
) -> Result<()> {
    let c = coordinate(root, path)?;
    permit.check_coordinate(Path::new(root), &c)?;
    anyhow::ensure!(readable(path), "cleanup refuses recovery-conflict marker");
    anyhow::ensure!(
        sha(rows.iter().map(Row::encode).collect::<String>().as_bytes()) == after,
        "cleanup output hash mismatch"
    );
    crate::candle_provenance::verify(root, &c, rows)?;
    let wal = wal_path(root, &c);
    let raw = match fs::read(&wal) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e.into()),
    };
    let (records, valid) = decode_records(&raw)?;
    // A torn new PREPARE before rename may follow a settled prior tx (or
    // an empty journal). The pinned original is still canonical in that case.
    if (valid != raw.len() || (raw.is_empty() && wal.try_exists()?))
        && file_sha(path)?.as_deref() == Some(before)
        && records
            .last()
            .is_none_or(|r| matches!(r, Record::Applied { .. } | Record::Abort { .. }))
    {
        if valid == 0 {
            // No complete transaction exists. Preserve the torn bytes as
            // evidence before removing only this empty journal shell, so v2
            // admission can start a fresh PREPARE against the pinned original.
            let evidence = wal.with_extension(format!("tr1-torn-{}.hex", sha(&raw)));
            crate::candle_provenance::immutable(&evidence, &hex::encode(&raw))?;
            fs::remove_file(&wal)?;
            crate::backfill_util::sync_parent(&wal)?;
        } else {
            let f = OpenOptions::new().write(true).open(&wal)?;
            f.set_len(valid as u64)?;
            f.sync_all()?;
        }
    }
    let tail = records
        .iter()
        .rposition(|r| matches!(r, Record::Prepare { .. }));
    if let Some(at) = tail {
        if let Record::Prepare {
            tx_id,
            coordinate,
            old_sha,
            new_sha,
            temp_name,
            proof_ids,
            ..
        } = &records[at]
        {
            if coordinate == &c && old_sha.as_deref() == Some(before) && new_sha == after {
                let mut committed = false;
                for r in &records[at + 1..] {
                    match r {
                        Record::Commit { tx_id: id } if id == tx_id && !committed => {
                            committed = true
                        }
                        Record::Applied { tx_id: id } if id == tx_id && committed => (),
                        _ => bail!("cleanup WAL terminal conflict"),
                    }
                }
                let expected: BTreeSet<_> = rows
                    .iter()
                    .filter(|r| !r.proof_id.is_empty())
                    .map(|r| r.proof_id.clone())
                    .collect();
                anyhow::ensure!(
                    expected == proof_ids.iter().cloned().collect(),
                    "cleanup WAL proof mismatch"
                );
                let current = file_sha(path)?;
                anyhow::ensure!(
                    current.as_deref() == Some(before) || current.as_deref() == Some(after),
                    "cleanup canonical changed"
                );
                if valid != raw.len() {
                    let f = OpenOptions::new().write(true).open(&wal)?;
                    f.set_len(valid as u64)?;
                    f.sync_all()?;
                }
                if !committed {
                    if current.as_deref() == Some(before) {
                        anyhow::ensure!(
                            !temp_name.contains('/')
                                && temp_name.starts_with(&format!(
                                    "{}.",
                                    path.file_name().unwrap().to_string_lossy()
                                )),
                            "cleanup invalid temporary path"
                        );
                        let temp = path.with_file_name(temp_name);
                        anyhow::ensure!(
                            file_sha(&temp)?.as_deref() == Some(after),
                            "cleanup temporary hash mismatch"
                        );
                        crate::candle_provenance::verify(
                            root,
                            &c,
                            &crate::candle_csv::read(&temp)?,
                        )?;
                        fs::rename(&temp, path)?;
                        publish_commit(path);
                        crate::backfill_util::sync_parent(path)?;
                    }
                    append(
                        &wal,
                        &Record::Commit {
                            tx_id: tx_id.clone(),
                        },
                    )?;
                }
            }
        }
    }
    // Recover only this coordinate; touching unrelated histories is outside TR-1.
    match permit {
        RuntimeWritePermit::Legacy(p) => recover_coordinate(p, root, path)?,
        RuntimeWritePermit::New(p) => ensure_new_wal_ready(p, root, &c)?,
    }
    if file_sha(path)?.as_deref() == Some(after) {
        anyhow::ensure!(is_committed(root, &c)?, "cleanup recovered without receipt");
        return Ok(());
    }
    anyhow::ensure!(
        file_sha(path)?.as_deref() == Some(before),
        "cleanup input changed"
    );
    crate::candle_provenance::immutable(&wal.with_extension("coordinate"), &c)?;
    match permit {
        RuntimeWritePermit::Legacy(p) => {
            commit(p, root, path, rows)?;
        }
        RuntimeWritePermit::New(p) => {
            commit_new(p, root, path, rows)?;
        }
    }
    Ok(())
}

#[cfg(test)]
thread_local! { pub(crate) static BEFORE_RENAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
pub(crate) fn before_rename() -> Result<()> {
    anyhow::ensure!(
        !BEFORE_RENAME.with(|v| v.replace(false)),
        "TR-1 injected PREPARE interruption"
    );
    Ok(())
}

#[cfg(test)]
pub(crate) fn tear_first_prepare(root: &str, coordinate: &str, empty: bool) {
    let wal = wal_path(root, coordinate);
    let raw = fs::read(&wal).unwrap();
    let (records, _) = decode_records(&raw).unwrap();
    assert_eq!(records.len(), 1);
    assert!(matches!(records[0], Record::Prepare { .. }));
    let length = if empty { 0 } else { raw.len() - 10 };
    fs::write(wal, &raw[..length]).unwrap();
}
