//! Automatic resolution is backed by the exact newly observed normal label,
//! canonical Row, attributed proof and real WAL transaction/settlement.
use super::ingestion::Label;
use super::*;

pub(crate) fn normal_stored(
    root: &str,
    labels: &[Label],
    request: &str,
    period: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let selection = if matches!(period, "W" | "M")
        && Path::new(root)
            .join("candle-ingestion/staging")
            .join(format!("{request}.labels.json"))
            .try_exists()?
    {
        Some(ingestion::selected_labels(root, request, period)?)
    } else {
        None
    };
    for label in labels
        .iter()
        .filter(|l| l.bad_item_id.is_none() && l.target_revision.is_some())
    {
        let o = &label.source;
        let id = identity(o)?;
        if let Some(selected) = &selection {
            let key = bucket(o)?.context("correction date unknown")?;
            if selected.get(&key) != Some(&(label.timestamp, false)) {
                continue;
            }
        }
        let path = if o.market == "us" {
            Path::new(root)
                .join("candle-store/us")
                .join(period)
                .join(format!("{}.csv", o.symbol))
        } else {
            Path::new(root)
                .join("candle-store")
                .join(&o.venue)
                .join(period)
                .join(format!("{}.csv", o.symbol))
        };
        let rows = canonical_rows(root, o)?;
        let Some(row) = rows.iter().find(|r| r.candle.ts == label.timestamp) else {
            continue;
        };
        let p = &o.parsed_ohlcv;
        if [p.open, p.high, p.low, p.close, p.volume]
            != [
                Some(row.candle.open),
                Some(row.candle.high),
                Some(row.candle.low),
                Some(row.candle.close),
                Some(row.candle.volume),
            ]
            || row.source != o.provider
            || row.price_basis != o.price_basis
            || row.proof_id.is_empty()
        {
            continue;
        }
        let coordinate = crate::candle_wal::coordinate(root, &path)?;
        crate::candle_provenance::verify(root, &coordinate, std::slice::from_ref(row))?;
        let proof_bytes = std::fs::read(crate::candle_provenance::path(root, &row.proof_id))?;
        let proof: crate::candle_provenance::Proof = serde_json::from_slice(&proof_bytes)?;
        ensure!(
            crate::candle_csv::sha(&proof_bytes) == row.proof_id,
            "correction proof hash mismatch"
        );
        if !proof
            .provider_proofs
            .iter()
            .any(|p| p.response_hash == label.response_sha256)
        {
            continue;
        }
        let Some((tx, receipt)) =
            crate::candle_wal::normal_row_settlement(root, &path, &row.proof_id)?
        else {
            continue;
        };
        let finality = match proof
            .krx_finality
            .as_ref()
            .and_then(|m| m.get(&row.content_hash()))
            .copied()
        {
            Some(true) => FinalityState::Confirmed,
            Some(false) => FinalityState::Pending,
            None if o.market == "kr" && o.venue == "krx" && period != "1m" => continue,
            None => FinalityState::NotRequired,
        };
        let original_labels = if selection.is_some() {
            ingestion::staged_labels(root, request)?
        } else {
            labels.to_vec()
        };
        let artifact = json!({"label":label,"original_labels":original_labels,"selected_labels":selection,"row_content_sha256":row.content_hash(),"row_proof_id":row.proof_id});
        let bytes = serde_json::to_string(&artifact)?;
        let selection_id = crate::candle_csv::sha(bytes.as_bytes());
        crate::candle_provenance::immutable(
            &Path::new(root)
                .join("shared/provider-bad-rows/selections")
                .join(format!("{selection_id}.json")),
            &bytes,
        )?;
        let evidence = CorrectionEvidence {
            state: if receipt.is_none() {
                CorrectionState::WalPending
            } else if finality == FinalityState::Pending {
                CorrectionState::FinalityPending
            } else {
                CorrectionState::EligibleSettled
            },
            selected_provider_timestamp: label.timestamp,
            selection_proof_id: selection_id,
            normal_row_content_sha256: row.content_hash(),
            row_proof_id: row.proof_id.clone(),
            response_sha256: label.response_sha256.clone(),
            wal_transaction_id: tx,
            wal_receipt_sha256: receipt.clone(),
            stored_at: time(now),
            settled_at: receipt.map(|_| time(now)),
            finality,
            finality_proof_id: (finality == FinalityState::Confirmed).then(|| row.proof_id.clone()),
        };
        let _lock = LOCK
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        let mut doc = load(root)?;
        let Some(current) = doc.items.get(&id).cloned() else {
            continue;
        };
        let historical = Some(current.observation_revision) != label.target_revision;
        let mut item = if historical {
            let Some(item) = doc
                .events
                .iter()
                .rev()
                .find(|e| {
                    e.item_id == id && Some(e.item.observation_revision) == label.target_revision
                })
                .map(|e| e.item.clone())
            else {
                continue;
            };
            item
        } else {
            current
        };
        if item.status == Status::ResolvedByProvider {
            continue;
        }
        evidence.validate(&item.observation)?;
        item.last_checked_at = Some(time(now));
        item.next_check_at = Some(time(now + Duration::days(7)));
        item.correction = Some(evidence.clone());
        let resolved = evidence.state == CorrectionState::EligibleSettled;
        if resolved {
            item.status = Status::ResolvedByProvider;
            item.revision += 1;
            item.resolution = Some(ResolutionEvidence {
                resolved_at: time(now),
                observation_revision: item.observation_revision,
                raw_row_sha256s: current_hashes(&item),
                correction: evidence,
            });
            doc.approval_revision += 1;
        }
        event(
            &mut doc,
            &item,
            if resolved {
                EventKind::ResolvedByProvider
            } else {
                EventKind::NormalStored
            },
            Actor::Collector,
            None,
            None,
            now,
        );
        if !historical {
            doc.items.insert(id, item);
        }
        doc.revision += 1;
        save(root, &doc)?;
    }
    Ok(())
}
