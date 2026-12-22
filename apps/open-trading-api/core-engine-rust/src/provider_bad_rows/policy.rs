//! New reimport runs pin operational approval bytes. Old RunSpecs retain their
//! embedded replay policy and exact serialization/receipts.
use super::*;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    pub version: u32,
    pub approval_revision: u64,
    pub approval_snapshot_sha256: String,
    pub approval_snapshot_json: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    id: String,
    market: String,
    venue: String,
    symbol: String,
    period: String,
    observation_revision: u64,
    raw_row_sha256s: Vec<String>,
}
fn pins(doc: &Snapshot) -> Vec<Pin> {
    doc.items
        .values()
        .filter(|i| i.status == Status::ApprovedExcluded)
        .map(|i| {
            let o = &i.observation;
            Pin {
                id: i.id.clone(),
                market: o.market.clone(),
                venue: o.venue.clone(),
                symbol: o.symbol.clone(),
                period: o.period.clone(),
                observation_revision: i.observation_revision,
                raw_row_sha256s: current_hashes(i),
            }
        })
        .collect()
}
fn policy_from_doc(doc: &Snapshot) -> Result<Policy> {
    let bytes = serde_json::to_string(&pins(doc))?;
    Ok(Policy {
        version: 1,
        approval_revision: doc.approval_revision,
        approval_snapshot_sha256: crate::candle_csv::sha(bytes.as_bytes()),
        approval_snapshot_json: bytes,
    })
}
pub(crate) fn current(root: &str) -> Result<Policy> {
    let doc = load_cached_witnessed(root)?;
    policy_from_doc(&doc)
}
const STATUS_POLICY_CACHE_CAPACITY: usize = 32;
static STATUS_POLICY_CACHE: LazyLock<Mutex<HashMap<(String, u64, u64), Policy>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(super) fn evict_status_cache(canonical_root: &str) {
    if let Ok(mut cache) = STATUS_POLICY_CACHE.lock() {
        cache.retain(|(root, _, _), _| root != canonical_root);
    }
}
/// HTTP status path: use the fast witnessed snapshot reader and reuse the
/// computed policy for the same `(canonical_root, revision, approval_revision)`
/// so repeated `reimport/status` polls do not re-scan every snapshot item.
pub(crate) fn current_for_status(root: &str) -> Result<Policy> {
    let doc = load_snapshot_for_http_read(root)?;
    let key = (canonical_root_string(root), doc.revision, doc.approval_revision);
    if let Some(policy) = STATUS_POLICY_CACHE
        .lock()
        .ok()
        .and_then(|cache| cache.get(&key).cloned())
    {
        return Ok(policy);
    }
    let policy = policy_from_doc(&doc)?;
    if let Ok(mut cache) = STATUS_POLICY_CACHE.lock() {
        if cache.len() >= STATUS_POLICY_CACHE_CAPACITY && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.insert(key, policy.clone());
    }
    Ok(policy)
}
impl Policy {
    pub fn lock_coordinate(
        &self,
        root: &str,
        venue: &str,
        symbol: &str,
        period: &str,
    ) -> Result<std::sync::MutexGuard<'static, ()>> {
        let guard = LOCK
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        self.check_coordinate(root, venue, symbol, period)?;
        Ok(guard)
    }
    fn decode(&self) -> Result<Vec<Pin>> {
        ensure!(
            self.version == 1
                && self.approval_revision > 0
                && crate::candle_csv::sha(self.approval_snapshot_json.as_bytes())
                    == self.approval_snapshot_sha256,
            "badrow policy snapshot mismatch"
        );
        Ok(serde_json::from_str(&self.approval_snapshot_json)?)
    }
    pub fn count(&self) -> Result<usize> {
        Ok(self.decode()?.len())
    }
    pub fn check_coordinate(
        &self,
        root: &str,
        venue: &str,
        symbol: &str,
        period: &str,
    ) -> Result<()> {
        let expected_market = if venue == "us" { "us" } else { "kr" };
        let select = |pins: Vec<Pin>| {
            pins.into_iter()
                .filter(|p| {
                    p.market == expected_market && p.venue == venue && p.symbol == symbol && p.period == period
                })
                .collect::<Vec<_>>()
        };
        ensure!(
            select(self.decode()?) == select(pins(&load(root)?)),
            "approval_changed"
        );
        Ok(())
    }
}
