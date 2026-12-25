//! M2 new-reader verification shares a bounded transient budget; old authority is unchanged.
//! A locally matching receipt cannot replace exact raw/proof/row verification.
//! N7-D immutable row proofs, reusing N1's provider-raw storage without changing
//! its layout or retention. Capture is scoped to one writer's fetch+merge future;
//! a process-global OHLCV lookup was rejected because it mixes symbols/venues.
//! Final proof contains content hashes, never the self-referential final row hash.
//! Post-commit accounting lives in a separate immutable settlement document.
//! The pre-existing Toss yield adapter retains unattributed compatibility rows;
//! extending the LS/KIS enum or disabling unrelated history was rejected.

pub(crate) mod stream;
#[cfg(test)]
pub(crate) use stream::clear_verified_proof_cache_for_root;

use crate::{
    candle::Candle,
    candle_csv::{sha, Row},
    candle_ingestion::ProviderProof,
};
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::HashSet,
    future::Future,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

const DURABLE_IMMUTABLE_CAP: usize = 65_536;
/// Process-local proof that an immutable inode was already fsynced with its
/// parent directory. Keyed by path + inode identity so deleting/recreating the
/// same path can never produce a stale hit.
type DurableImmutableKey = (PathBuf, u64, u64, u64);

static DURABLE_IMMUTABLE: LazyLock<Mutex<HashSet<DurableImmutableKey>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

#[cfg(test)]
thread_local! {
    pub(crate) static PROVENANCE_FSYNC_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
pub(crate) fn reset_provenance_fsync_count() {
    PROVENANCE_FSYNC_COUNT.with(|count| count.set(0));
}
#[cfg(test)]
pub(crate) fn provenance_fsync_count() -> usize {
    PROVENANCE_FSYNC_COUNT.with(|count| count.get())
}
fn count_provenance_fsync() {
    #[cfg(test)]
    PROVENANCE_FSYNC_COUNT.with(|count| count.set(count.get() + 1));
}
fn fsync_file(file: &std::fs::File) -> std::io::Result<()> {
    crate::backfill_util::fsync_file_counted(file, count_provenance_fsync)
}
fn sync_parent(path: &Path) -> Result<()> {
    crate::backfill_util::sync_parent_counted(path, count_provenance_fsync)
}
fn durable_key(path: &Path, metadata: &std::fs::Metadata) -> DurableImmutableKey {
    (
        path.to_path_buf(),
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
    )
}
fn is_durable_immutable(key: &DurableImmutableKey) -> bool {
    DURABLE_IMMUTABLE
        .lock()
        .is_ok_and(|keys| keys.contains(key))
}
fn mark_key_durable(key: DurableImmutableKey) {
    if let Ok(mut keys) = DURABLE_IMMUTABLE.lock() {
        if keys.len() >= DURABLE_IMMUTABLE_CAP {
            keys.clear();
        }
        keys.insert(key);
    }
}
/// Register an immutable file only after a successful durable write (temp
/// fsync + link/rename + parent fsync). Failures simply leave it unmarked so
/// the next access falls back to fail-closed syncing.
pub(crate) fn mark_durable_immutable(path: &Path) {
    if let Ok(metadata) = std::fs::metadata(path) {
        mark_key_durable(durable_key(path, &metadata));
    }
}
fn ensure_durable_immutable(file: &std::fs::File, path: &Path) -> Result<()> {
    let key = durable_key(path, &file.metadata()?);
    if is_durable_immutable(&key) {
        return Ok(());
    }
    fsync_file(file)?;
    sync_parent(path)?;
    mark_key_durable(key);
    Ok(())
}

tokio::task_local! { static CAPTURE: RefCell<Vec<ProviderProof>>; }

pub async fn scope<T>(future: impl Future<Output = T>) -> T {
    CAPTURE.scope(RefCell::new(Vec::new()), future).await
}
pub fn capture(proof: ProviderProof) {
    let _ = CAPTURE.try_with(|pages| pages.borrow_mut().push(proof));
}
pub fn active() -> bool {
    CAPTURE.try_with(|_| ()).is_ok()
}
pub(crate) fn captured() -> Vec<ProviderProof> {
    CAPTURE.try_with(|pages|pages.borrow().clone()).unwrap_or_default()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proof {
    pub schema_version: u32,
    pub coordinate: String,
    pub source: String,
    pub price_basis: String,
    pub provider_proofs: Vec<ProviderProof>,
    pub row_content_hashes: Vec<String>,
    /// BT-KR-CLOSE-F1: immutable observation verdict, keyed by row content hash.
    /// Absence means the pre-2026-10-27 protection policy, never a new final row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub krx_finality: Option<std::collections::BTreeMap<String, bool>>,
    /// B#33(b) stage 3: set only on a proof re-sealed for a new `by-id`
    /// coordinate. The original proof and provider raw stay immutable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_from_proof_id: Option<String>,
    /// The `plan_sha256` that authorized this re-seal. Non-migrated proofs keep
    /// the exact pre-existing serialized bytes (`None` is skipped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_plan_sha256: Option<String>,
}

pub fn path(root: &str, id: &str) -> PathBuf {
    Path::new(root)
        .join("candle-ingestion/row-proofs")
        .join(format!("{id}.json"))
}

/// Deterministic encoded bytes/id for a proof re-sealed onto a new `by-id`
/// coordinate. Pure: the caller publishes it only when the plan is applied. The
/// source proof keeps its original `provider_proofs`, `source`, `price_basis`
/// and `krx_finality`; only the coordinate and migration markers change.
pub(crate) fn migrated_proof(
    source: &Proof,
    source_proof_id: &str,
    dest_coordinate: &str,
    row_content_hashes: &[String],
    migration_plan_sha256: &str,
) -> Result<(String, String)> {
    let mut hashes = row_content_hashes.to_vec();
    hashes.sort();
    hashes.dedup();
    let mut proof = source.clone();
    proof.coordinate = dest_coordinate.to_owned();
    proof.row_content_hashes = hashes;
    proof.migrated_from_proof_id = Some(source_proof_id.to_owned());
    proof.migration_plan_sha256 = Some(migration_plan_sha256.to_owned());
    let encoded = serde_json::to_string(&serde_json::to_value(&proof)?)?;
    let id = sha(encoded.as_bytes());
    Ok((id, encoded))
}

/// Re-seal the supplied verified rows under a new immutable proof bound to
/// `dest_coordinate` and confirm the destination coordinate verifies at once.
/// `legacy_unattributed` rows must never reach this helper (no new proof id).
pub(crate) fn rebind_migrated_proof(
    root: &str,
    source_proof_id: &str,
    dest_coordinate: &str,
    rows: &[Row],
    migration_plan_sha256: &str,
) -> Result<Vec<Row>> {
    ensure!(
        !rows.is_empty() && rows.iter().all(|row| row.source != "legacy_unattributed"),
        "legacy rows cannot be rebound to a provider proof"
    );
    let source_bytes = std::fs::read(path(root, source_proof_id))?;
    ensure!(sha(&source_bytes) == source_proof_id, "source proof_id mismatch");
    let source: Proof = serde_json::from_slice(&source_bytes)?;
    let hashes: Vec<String> = rows.iter().map(Row::content_hash).collect();
    let (new_id, encoded) = migrated_proof(
        &source,
        source_proof_id,
        dest_coordinate,
        &hashes,
        migration_plan_sha256,
    )?;
    immutable(&path(root, &new_id), &encoded)?;
    let mut rebound = rows.to_vec();
    for row in &mut rebound {
        row.proof_id = new_id.clone();
        row.seal();
    }
    verify(root, dest_coordinate, &rebound)?;
    Ok(rebound)
}

/// Publish once, refuse different contents. Same-directory hard-link publishes a
/// fully synced inode without overwriting a concurrent publisher's final proof.
pub fn immutable(path: &Path, bytes: &str) -> Result<()> {
    immutable_with(path, bytes, false)
}
pub fn immutable_with(path: &Path, bytes: &str, private: bool) -> Result<()> {
    if path.exists() {
        let mut file = std::fs::File::open(path)?;
        let mut existing = Vec::new();
        file.read_to_end(&mut existing)?;
        if existing != bytes.as_bytes() {
            bail!("immutable evidence collision: {}", path.display());
        }
        let key = durable_key(path, &file.metadata()?);
        if is_durable_immutable(&key) {
            return Ok(());
        }
        fsync_file(&file)?;
        sync_parent(path)?;
        mark_key_durable(key);
        return Ok(());
    }
    crate::candle_wal::create_parent(path)?;
    let tmp = path.with_extension(format!("{}.tmp", crate::candle_wal::tx_id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    struct TempCleanup(PathBuf);
    impl Drop for TempCleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = TempCleanup(tmp.clone());
    file.write_all(bytes.as_bytes())?;
    // POSIX durability only needs the inode synced before link and the parent
    // directory synced once after link. The unpublished temp never needs a
    // directory fsync of its own.
    fsync_file(&file)?;
    drop(file);
    let created = match std::fs::hard_link(&tmp, path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if std::fs::read(path)? != bytes.as_bytes() {
                bail!("immutable evidence collision");
            }
            false
        }
        Err(e) => return Err(e.into()),
    };
    std::fs::remove_file(&tmp)?;
    sync_parent(path)?;
    if created {
        if let Ok(metadata) = std::fs::metadata(path) {
            mark_key_durable(durable_key(path, &metadata));
        }
    }
    Ok(())
}

pub fn attribute(
    root: &str,
    coordinate: &str,
    candles: &[Candle],
    period: &str,
) -> Result<Vec<Row>> {
    let pages = CAPTURE.try_with(|p| p.borrow().clone()).unwrap_or_default();
    if pages.is_empty() {
        return Ok(candles.iter().copied().map(Row::legacy).collect());
    }
    attribute_with(root, coordinate, candles, period, pages)
}

pub fn attribute_with(
    root: &str,
    coordinate: &str,
    candles: &[Candle],
    period: &str,
    pages: Vec<ProviderProof>,
) -> Result<Vec<Row>> {
    attribute_with_calendar(root, root, coordinate, candles, period, pages)
}

pub(crate) fn attribute_with_calendar(
    root: &str,
    calendar_root: &str,
    coordinate: &str,
    candles: &[Candle],
    period: &str,
    mut pages: Vec<ProviderProof>,
) -> Result<Vec<Row>> {
    let source = pages
        .first()
        .map(|p| p.provider.as_str())
        .unwrap_or("")
        .to_string();
    // The existing Toss yield adapter is outside the LS/KIS source enum. Keep
    // its legacy unattributed representation and immutable provider evidence;
    // disabling that unrelated reader's history or inventing LS attribution
    // would be a regression. It cannot satisfy N7-D provenance completeness.
    if source == "toss"
        && coordinate.starts_with("candle-store/bonds/bond_yield_indicator/")
        && pages
            .iter()
            .all(|p| p.provider == "toss" && p.endpoint_tr == "MARKET_INDICATOR_CHART")
    {
        for proof in &mut pages {
            crate::candle_ingestion::persist_provider_proof(root, "wal", proof)?;
        }
        return Ok(candles.iter().copied().map(Row::legacy).collect());
    }
    if !matches!(source.as_str(), "ls" | "kis") || pages.iter().any(|p| p.provider != source) {
        bail!("basis_mismatch: mixed or unknown provider");
    }
    // These are labels for actual request contracts, not a guessed equivalence
    // between LS/KIS minute or overseas pricing. Cross-provider mixing below is
    // permitted for the approved domestic tuple and N7-B HHDFS76240000 only
    // through the internal MODP=1 handler (official dailyprice sample).
    let basis = if pages.iter().all(|p| {
        matches!(
            p.endpoint_tr.as_str(),
            "t8451" | "g3204" | "FHKST03010100" | "HHDFS76240000"
        )
    }) {
        "adjusted"
    } else if crate::candle_store::minute_ncnt(period).is_some() {
        "provider_intraday"
    } else {
        "provider_official"
    };
    for proof in &mut pages {
        crate::candle_ingestion::persist_provider_proof(root, "wal", proof)?;
        // Existing N1 raw files predate fsync too; make the referenced inode
        // durable once, then trust only the exact synced inode identity.
        let raw = Path::new(root).join(&proof.raw_response_ref);
        let file = std::fs::File::open(&raw)?;
        ensure_durable_immutable(&file, &raw)?;
    }
    let mut rows: Vec<Row> = candles
        .iter()
        .copied()
        .map(|c| {
            let mut row = Row::legacy(c);
            row.source = source.clone();
            row.price_basis = basis.into();
            row
        })
        .collect();
    let mut hashes: Vec<_> = rows.iter().map(Row::content_hash).collect();
    hashes.sort();
    hashes.dedup();
    let krx_finality = crate::candle_wal::krx_finality::classify(calendar_root, coordinate, period, &rows, &pages)?;
    let proof = Proof {
        schema_version: if krx_finality.is_some() { 3 } else { 2 },
        krx_finality,
        coordinate: coordinate.into(),
        source,
        price_basis: basis.into(),
        provider_proofs: pages,
        row_content_hashes: hashes,
        migrated_from_proof_id: None,
        migration_plan_sha256: None,
    };
    // Value's object keys are sorted by serde_json (without preserve_order).
    let encoded = serde_json::to_string(&serde_json::to_value(&proof)?)?;
    let id = sha(encoded.as_bytes());
    immutable(&path(root, &id), &encoded)?;
    for row in &mut rows {
        row.proof_id = id.clone();
        row.seal();
    }
    Ok(rows)
}

pub fn verify(root: &str, coordinate: &str, rows: &[Row]) -> Result<()> {
    verify_impl(root, coordinate, rows, None)
}

#[cfg(test)]
pub(crate) fn verify_with_view(
    root: &str,
    coordinate: &str,
    rows: &[Row],
    view: &crate::series_ledger_store::ReadView,
) -> Result<()> {
    verify_impl(root, coordinate, rows, Some(view))
}

fn verify_impl(
    root: &str, coordinate: &str, rows: &[Row], view: Option<&crate::series_ledger_store::ReadView>,
) -> Result<()> {
    let result = crate::candle_authority::verify(root, coordinate, &mut crate::candle_authority::Rows::Slice(rows), None).map(|_| ());
    result.map_err(|error| {
        if view.is_some() && error.is::<std::io::Error>() {
            crate::series_ledger_store::StoreError::storage("authority read", error.downcast::<std::io::Error>().unwrap()).into()
        } else { error }
    })
}

#[cfg(test)]
pub(crate) fn baseline_verify_impl(
    root: &str,
    coordinate: &str,
    rows: &[Row],
    view: Option<&crate::series_ledger_store::ReadView>,
) -> Result<()> {
    // Group references, not cloned rows, so each proof/raw response is checked
    // once and released before the next proof. Keeping every decoded proof for
    // an entire deep minute series exhausted the shared transient budget.
    let attributed_count = rows.iter().filter(|row| row.source != "legacy_unattributed").count();
    let _index_memory = view.map(|view| view.reserve_authority(
        attributed_count.saturating_mul(std::mem::size_of::<&Row>()),
    )).transpose()?;
    let mut ordered = Vec::with_capacity(attributed_count);
    ordered.extend(rows.iter().filter(|row| row.source != "legacy_unattributed"));
    ordered.sort_unstable_by(|a, b| a.proof_id.cmp(&b.proof_id));
    let mut remaining = ordered.as_slice();
    while let Some(first) = remaining.first() {
        let end = remaining.partition_point(|row| row.proof_id == first.proof_id);
        let (group, rest) = remaining.split_at(end);
        remaining = rest;
        // Preserve the existing pre-allocation accounting and budget. Only the
        // lifetime of the completed proof changes; no verification is skipped.
        let mut memory = Vec::new();
        let bytes = if let Some(view) = view {
            let (bytes, ticket) = view.read_authority(&path(root, &first.proof_id), 8)?;
            memory.push(ticket);
            memory.push(view.reserve_json_authority(
                &bytes,
                std::mem::size_of::<Proof>()
                    + std::mem::size_of::<ProviderProof>()
                    + 4 * std::mem::size_of::<String>(),
            )?);
            bytes
        } else {
            baseline_read(&path(root, &first.proof_id), crate::boot_recovery_metrics::Source::Proof)?
        };
        let proof: Proof = serde_json::from_slice(&bytes)?;
        if sha(&bytes) != first.proof_id {
            bail!("proof_id mismatch");
        }
        for page in &proof.provider_proofs {
            let expected = format!("candle-ingestion/provider-raw/{}.json", page.response_hash);
            if page.raw_response_ref != expected {
                bail!("provider raw hash mismatch");
            }
            let raw_path = Path::new(root).join(&expected);
            let raw_hash = if let Some(view) = view {
                let (raw, _ticket) = view.read_authority(&raw_path, 1)?;
                sha(&raw)
            } else {
                sha(&baseline_read(&raw_path, crate::boot_recovery_metrics::Source::Raw)?)
            };
            if raw_hash != page.response_hash {
                bail!("provider raw hash mismatch");
            }
        }
        let contents: std::collections::HashSet<_> = proof.row_content_hashes.iter().collect();
        for row in group {
            let content = row.content_hash();
            if !contents.contains(&content) {
                bail!("row content absent from proof");
            }
            if row.row_hash != sha(format!("{content}{}", row.proof_id).as_bytes()) {
                bail!("row_hash mismatch");
            }
            if proof.coordinate != coordinate
                || proof.source != row.source
                || proof.price_basis != row.price_basis
            {
                bail!("proof coordinate/source/basis mismatch");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
fn baseline_read(path: &Path, source: crate::boot_recovery_metrics::Source) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    crate::boot_recovery_metrics::CountRead { inner: std::fs::File::open(path)?, source }.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn capture_ls(
    body: &Value,
    tr: &str,
    raw: &str,
    status: u16,
    headers: &reqwest::header::HeaderMap,
    at: &str,
) {
    if !active()
        || !matches!(tr, "t8451" | "t8452" | "g3203" | "g3204" | "t1511")
        || !(200..300).contains(&status)
    {
        return;
    }
    let Ok(payload) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    let code = payload["rsp_cd"].as_str().unwrap_or("");
    if raw.contains("IGW00201") {
        return;
    }
    let input = body
        .as_object()
        .and_then(|b| b.values().next())
        .unwrap_or(&Value::Null);
    let cont = headers
        .get("tr_cont")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let end = if cont == "N" {
        Some(crate::candle_ingestion::EndProof::TrContN)
    } else {
        None
    };
    capture(ProviderProof {
        provider: "ls".into(),
        endpoint_tr: tr.into(),
        request_date_start: input["sdate"].as_str().unwrap_or("").into(),
        request_date_end: input["edate"].as_str().unwrap_or("").into(),
        request_hash: sha(serde_json::to_string(body).unwrap_or_default().as_bytes()),
        response_hash: sha(raw.as_bytes()),
        raw_response: raw.into(),
        http_status: status,
        provider_code: code.into(),
        provider_message: payload["rsp_msg"].as_str().unwrap_or("").into(),
        response_at: at.into(),
        tr_cont: cont.into(),
        end_proof: end,
        ..ProviderProof::default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boot_fast_missing_evidence_preserves_io_and_integrity_error_precedence() {
        use crate::candle_store::{classify_attempt_error, UpdateProvider, UpdateErrorKind};
        use crate::boot_recovery_metrics::{Capture, Source};
        let root_dir = crate::test_temp::TestTempDir::new("boot-missing");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let root_s = root.to_str().unwrap();
        let coordinate = "candle-store/us/1m/AAPL.csv";
        let mut rows = attribute_with(root_s, coordinate, &[Candle::new(1788220800,100.,101.,99.,100.,1.)], "1m", vec![ProviderProof {
            provider:"ls".into(),endpoint_tr:"g3203".into(),raw_response:"{}".into(),response_hash:sha(b"{}"),request_hash:sha(b"fixture"),..Default::default()
        }]).unwrap();
        let proof = path(root_s, &rows[0].proof_id);
        let bytes = std::fs::read(&proof).unwrap();
        std::fs::remove_dir_all(root.join("candle-ingestion/provider-raw")).unwrap();
        let old = baseline_verify_impl(root_s, coordinate, &rows, None).unwrap_err();
        let new = verify(root_s, coordinate, &rows).unwrap_err();
        assert_eq!(new.downcast_ref::<std::io::Error>().unwrap().kind(), std::io::ErrorKind::NotFound);
        let old = classify_attempt_error(UpdateProvider::Ls, old);
        let new = classify_attempt_error(UpdateProvider::Ls, new);
        assert_eq!(new.kind, UpdateErrorKind::Deterministic);
        assert_eq!(new.error_class, old.error_class);
        assert_ne!(new.error_class, "storage_pending");
        let capture = Capture::start(false);
        std::fs::write(&proof, [bytes.as_slice(), b" "].concat()).unwrap();
        assert!(verify(root_s, coordinate, &rows).unwrap_err().to_string().contains("proof_id mismatch"));
        assert_eq!(capture.counts().bytes[Source::Raw as usize], 0);
        drop(capture);
        let malformed = [bytes.as_slice(), b"x"].concat();
        rows[0].proof_id = sha(&malformed); rows[0].seal();
        std::fs::write(path(root_s, &rows[0].proof_id), malformed).unwrap();
        assert!(verify(root_s, coordinate, &rows).unwrap_err().is::<serde_json::Error>());
        std::fs::remove_file(path(root_s, &rows[0].proof_id)).unwrap();
        assert_eq!(verify(root_s, coordinate, &rows).unwrap_err().downcast_ref::<std::io::Error>().unwrap().kind(), std::io::ErrorKind::NotFound);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verifier_checks_content_membership_then_proof_then_final_hash() {
        let root_dir = crate::test_temp::TestTempDir::new("n7d-proof");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let root = root.to_string_lossy();
        let c = "candle-store/krx/D/005930.csv";
        let rows = attribute_with(
            &root,
            c,
            &[Candle::new(1788220800, 100.0, 101.0, 99.0, 100.0, 1.0)],
            "D",
            vec![ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "t8451".into(),
                raw_response: "{}".into(),
                response_hash: sha(b"{}"),
                request_hash: sha(b"fixture"),
                ..Default::default()
            }],
        )
        .unwrap();
        verify(&root, c, &rows).unwrap();
        let row = &rows[0];
        assert_eq!(Row::parse(row.encode().trim()).unwrap(), *row);
        let mut changed = row.clone();
        changed.candle.volume = 2.0;
        changed.seal();
        assert!(verify(&root, c, &[changed])
            .unwrap_err()
            .to_string()
            .contains("content absent"));
        let mut changed = row.clone();
        changed.row_hash = "0".repeat(64);
        assert!(verify(&root, c, &[changed])
            .unwrap_err()
            .to_string()
            .contains("row_hash mismatch"));
        let file = path(&root, &row.proof_id);
        let bytes = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{bytes} ")).unwrap();
        assert!(verify(&root, c, &rows)
            .unwrap_err()
            .to_string()
            .contains("proof_id mismatch"));
        std::fs::write(&file, &bytes).unwrap();
        assert!(immutable(&file, "different").is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), bytes);
        std::fs::remove_dir_all(root.as_ref()).unwrap();
    }
    #[test]
    fn existing_toss_yield_rows_remain_readable_without_claiming_ls_kis_provenance() {
        let root_dir = crate::test_temp::TestTempDir::new("n7d-yield");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let rows = attribute_with(
            &root.to_string_lossy(),
            "candle-store/bonds/bond_yield_indicator/us/D/US10Y.csv",
            &[Candle::new(1788220800, 3.0, 3.2, 2.9, 3.1, 0.0)],
            "D",
            vec![ProviderProof {
                provider: "toss".into(),
                endpoint_tr: "MARKET_INDICATOR_CHART".into(),
                raw_response: "{}".into(),
                response_hash: sha(b"{}"),
                ..Default::default()
            }],
        )
        .unwrap();
        assert_eq!(rows[0].source, "legacy_unattributed");
        assert!(rows[0].proof_id.is_empty());
        assert_eq!(
            Row::parse(rows[0].encode().trim()).unwrap().candle.close,
            3.1
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fsync_order_fixture() {
        let root_dir = crate::test_temp::TestTempDir::new("n7d-fsync");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let root = root.to_string_lossy();
        let c = "candle-store/krx/D/005930.csv";
        let rows = attribute_with(
            &root,
            c,
            &[Candle::new(1788220800, 100.0, 101.0, 99.0, 100.0, 1.0)],
            "D",
            vec![ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "t8451".into(),
                raw_response: "{}".into(),
                response_hash: sha(b"{}"),
                request_hash: sha(b"fixture"),
                ..Default::default()
            }],
        )
        .unwrap();
        let _ledger_owner = crate::series_ledger_store::test_owner(&*root);
        crate::candle_wal::merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &Path::new(root.as_ref()).join(c),
            rows,
            "D",
            crate::candle_wal::MergeMode::Upsert,
        )
        .unwrap();
        let stored = crate::candle_csv::read(&Path::new(root.as_ref()).join(c)).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].candle, Candle::new(1788220800, 100.0, 101.0, 99.0, 100.0, 1.0));
        assert_eq!(stored[0].source, "ls");
        verify(&root, c, &stored).unwrap();
        println!("fsync fixture root={root}");
        std::fs::remove_dir_all(root.as_ref()).unwrap();
    }
}
