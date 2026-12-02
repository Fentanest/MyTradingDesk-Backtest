//! U28-E: operator-bound inspection, reset and explicit bundle release.
//! Authentication remains in the existing Go operator boundary.
use super::*;
use axum::{
    extract::{Path as HttpPath, State},
    http::StatusCode,
    Json,
};
use serde_json::json;

// 1,000 ASCII paths of <=256 bytes fit twice (current + confirmed missing)
// with bounded pending/error metadata comfortably below the gateway's 1 MiB.
const MAX_COORDINATES: usize = 1000;
const MAX_COORDINATE_BYTES: usize = 256;
const MAX_UNSETTLED: usize = 100;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    run_id: String,
    canonical_root: String,
    coordinates: BTreeMap<String, Option<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    run_id: String,
    artifact_sha256: String,
    coordinates: Vec<String>,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    confirmed_unreceived: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    intent_json: String,
    scope_ref: String,
    operation_digest: String,
}
fn run(root: &str, id: &str) -> PathBuf {
    directory(root).join("runs").join(id)
}
fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    crate::backfill_util::write_atomic(path, &serde_json::to_string_pretty(value)?)
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn artifact(root: &str, id: &str, expected: &str) -> Result<Artifact> {
    anyhow::ensure!(
        super::super::kis_reimport::operator::valid_id(id),
        "invalid/reserved run ID"
    );
    let bytes = fs::read(run(root, id).join("artifact.json"))?;
    anyhow::ensure!(
        crate::candle_csv::sha(&bytes) == expected,
        "artifact hash mismatch"
    );
    let a: Artifact = serde_json::from_slice(&bytes)?;
    anyhow::ensure!(
        a.run_id == id && a.canonical_root == root && !a.coordinates.is_empty(),
        "artifact identity mismatch"
    );
    for c in a.coordinates.keys() {
        validate_coordinate(c)?;
    }
    Ok(a)
}
fn inspect(root: &str, id: &str, coordinates: &[String]) -> Result<Value> {
    anyhow::ensure!(
        super::super::kis_reimport::operator::valid_id(id),
        "invalid/reserved run ID"
    );
    let path = run(root, id).join("artifact.json");
    if path.exists() {
        anyhow::ensure!(coordinates.is_empty(), "resume uses server artifact only");
        return status(root, id);
    }
    anyhow::ensure!(!coordinates.is_empty(), "empty reset coordinates");
    anyhow::ensure!(coordinates.len() <= MAX_COORDINATES, "reset coordinate limit: {MAX_COORDINATES}");
    anyhow::ensure!(coordinates.iter().all(|c| c.len() <= MAX_COORDINATE_BYTES), "reset coordinate too long");
    let maintenance = collection_gate::maintenance(root)?;
    maintenance.sync_scope(|| {
        let mut fixed = BTreeMap::new();
        for c in coordinates {
            validate_coordinate(c)?;
            ensure_recollection_supported(root, c)?;
            if let Some(r) = read_reset(root, c)? {
                anyhow::bail!(
                    "coordinate already reset by execution {}; retry that same execution ID",
                    r.execution_id
                );
            }
            let absolute = Path::new(root).join(c);
            // Reject symlink traversal, including parents of absent CSVs.
            let mut ancestor = absolute.as_path();
            while !ancestor.try_exists()? {
                ancestor = ancestor.parent().context("invalid coordinate path")?;
            }
            anyhow::ensure!(
                ancestor.canonicalize()? == ancestor,
                "reset path is not canonical"
            );
            fixed.insert(c.clone(), hash(&absolute)?);
        }
        let a = Artifact {
            run_id: id.into(),
            canonical_root: root.into(),
            coordinates: fixed,
        };
        crate::candle_provenance::immutable(&path, &serde_json::to_string_pretty(&a)?)?;
        write(
            &path.with_file_name("inspection-result.json"),
            &json!({"inspection":"complete"}),
        )?;
        status(root, id)
    })
}
pub(super) fn ensure_recollection_supported(root: &str, c: &str) -> Result<()> {
    validate_coordinate(c)?;
    let parts: Vec<_> = c.split('/').collect();
    let code = parts.last().unwrap().trim_end_matches(".csv");
    let us = parts[1] == "us";
    let supported = if us {
        crate::us_candle_store::exchcd_for_symbol(root,code).is_some()
    } else if parts[1] == "index" {
        crate::candle_ingestion_fetch::kis_index_code(code).is_ok()
    } else {
        // Alphanumeric request syntax alone does not prove recollection.
        // Preserve those existing files; retain the established numeric path.
        code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())
            && !crate::candle_store::is_ingestion_excluded(code)
    };
    if !supported && (us || Path::new(root).join(c).try_exists()?) {
        let reason = format!("reset recollection unsupported or unverified; original preserved: {c}");
        tracing::warn!(coordinate = %c, reason = %reason, "period reset refused");
        anyhow::bail!(reason);
    }
    // Explicit reset validates identity independently of automatic selection.
    if supported && parts[1] != "index" {
        let admission = crate::collection_targets::equity_admission(
            root,
            if us { crate::collection_targets::Market::Us } else { crate::collection_targets::Market::Kr },
            code,
        );
        if let Some(refusal) = admission.refusal() {
            let reason = format!("reset refused: {refusal}; original preserved: {c}");
            tracing::warn!(coordinate = %c, reason = %reason, "period reset refused");
            anyhow::bail!(reason);
        }
    }
    Ok(())
}
fn ensure_not_cleaned(root: &str, id: &str) -> Result<()> {
    anyhow::ensure!(!run(root, id).join("cleanup-result.json").exists(),
        "reset run already cleaned; apply is not allowed after archive cleanup");
    Ok(())
}
fn apply(
    root: &str,
    id: &str,
    expected: &str,
    service: &crate::candle_ingestion::CandleIngestionService,
) -> Result<Value> {
    let a = artifact(root, id, expected)?;
    ensure_not_cleaned(root, id)?;
    anyhow::ensure!(a.coordinates.len() <= MAX_COORDINATES && a.coordinates.keys().all(|c| c.len() <= MAX_COORDINATE_BYTES), "reset artifact exceeds coordinate limit; inspect smaller runs");
    let coordinates = a.coordinates.keys().cloned().collect::<Vec<_>>();
    service.reset_periods(id, &coordinates, &a.coordinates)?;
    Ok(json!({"run_id":id,"artifact_sha256":expected,"application":"complete"}))
}
fn unreceived(a: &Artifact, receipts: &[Reset]) -> Vec<String> {
    let completed: std::collections::BTreeSet<_> = receipts.iter()
        .filter(|r| r.execution_id == a.run_id && r.stage == Stage::Settled && !r.receiving)
        .map(|r| &r.coordinate).collect();
    a.coordinates.keys().filter(|c| !completed.contains(c)).cloned().collect()
}
fn release(root: &str, id: &str, expected: &str, cleanup: bool, confirmed: &[String]) -> Result<Value> {
    let a = artifact(root, id, expected)?;
    let confirmation = run(root, id).join("release-confirmation.json");
    let receipts = receipts(root)?;
    // A pending destructive transaction still needs its backup for recovery.
    anyhow::ensure!(receipts.iter().filter(|r| a.coordinates.contains_key(&r.coordinate))
        .all(|r| r.execution_id == id && r.stage == Stage::Settled), "reset is incomplete");
    let missing = unreceived(&a, &receipts);
    if cleanup {
        anyhow::ensure!(confirmed.is_empty(), "confirm unreceived coordinates via confirm-release");
        let saved = read(&confirmation).context("release confirmation required before cleanup")?;
        anyhow::ensure!(saved["artifact_sha256"] == expected && saved["run_id"] == id, "release binding mismatch");
        let accepted: Vec<String> = serde_json::from_value(saved.get("confirmed_unreceived").cloned().unwrap_or(json!([])))?;
        anyhow::ensure!(missing.iter().all(|c| accepted.contains(c)), "unreceived coordinates require explicit confirmation");
        let bundle = bundle_root(root)?.join(id);
        if bundle.try_exists()? {
            anyhow::ensure!(bundle.canonicalize()? == bundle, "bundle path is not canonical");
            fs::remove_dir_all(&bundle)?;
            crate::backfill_util::sync_parent(&bundle)?;
        }
        write(&run(root, id).join("cleanup-result.json"),
            &json!({"run_id":id,"artifact_sha256":expected,"cleaned":true}))?;
    } else {
        let mut accepted = confirmed.to_vec();
        accepted.sort();
        anyhow::ensure!(accepted == missing, "unreceived coordinates require explicit confirmation");
        crate::candle_provenance::immutable(&confirmation, &serde_json::to_string_pretty(
            &json!({"run_id":id,"artifact_sha256":expected,"release_confirmed":true,"confirmed_unreceived":accepted}))?)?;
    }
    status(root, id)
}
fn unsettled(receipts: &[Reset]) -> Value {
    let pending: Vec<_> = receipts.iter().filter(|r| r.stage != Stage::Settled).collect();
    let list = if pending.len() <= MAX_UNSETTLED {
        pending.iter().map(|r| json!({"run_id":r.execution_id,"coordinate":r.coordinate,
            "reason":"period_reset_incomplete","stage":r.stage})).collect::<Vec<_>>()
    } else { vec![] };
    json!({"unsettled":list,"unsettled_count":pending.len(),"unsettled_omitted":pending.len() > MAX_UNSETTLED})
}
fn status(root: &str, id: &str) -> Result<Value> {
    status_with_receipts(root, id, &receipts(root)?, true)
}
fn status_with_receipts(root: &str, id: &str, receipts: &[Reset], detail: bool) -> Result<Value> {
    anyhow::ensure!(super::super::kis_reimport::operator::valid_id(id), "invalid/reserved run ID");
    let dir = run(root, id);
    let bytes = fs::read(dir.join("artifact.json"))?;
    let a: Artifact = serde_json::from_slice(&bytes)?;
    let own: Vec<_> = receipts.iter().filter(|r| r.execution_id == id).cloned().collect();
    let missing = unreceived(&a, &own);
    let mut value = json!({"run_id":id,"coordinate_count":a.coordinates.len(),
        "settled_count":own.iter().filter(|r| r.stage == Stage::Settled).count(),
        "unreceived_count":missing.len(),"unsettled_count":own.iter().filter(|r| r.stage != Stage::Settled).count()});
    for (key, file) in [("inspection_result", "inspection-result.json"),
        ("application_result", "application-result.json"), ("cleanup_result", "cleanup-result.json")] {
        if dir.join(file).exists() { value[key] = read(&dir.join(file))?; }
    }
    let lock = crate::backfill_util::file_lock(&dir.join("operator-lock"));
    value["applying"] = json!(value["application_result"]["application"] == "applying" && lock.try_lock().is_err());
    if value["application_result"]["application"] == "applying" && value["applying"] == false {
        value["application_result"]["application"] = json!("interrupted");
    }
    value["stop_requested"] = json!(dir.join("stop-request.json").try_exists()?);
    value["stopped"] = json!(value["stop_requested"] == true && value["applying"] == false);
    if detail {
        value["coordinates"] = json!(a.coordinates.keys().collect::<Vec<_>>());
        value["artifact_sha256"] = json!(crate::candle_csv::sha(&bytes));
        let pending = unsettled(&own);
        for key in ["unsettled", "unsettled_omitted"] { value[key] = pending[key].clone(); }
        let bounded = a.coordinates.len() <= MAX_COORDINATES && a.coordinates.keys().all(|c| c.len() <= MAX_COORDINATE_BYTES);
        value["unreceived"] = if bounded { json!(missing) } else { json!([]) };
        value["unreceived_omitted"] = json!(!bounded);
        for (key, file) in [("acknowledgement", "acknowledgement.json"), ("release_confirmation", "release-confirmation.json")] {
            if dir.join(file).exists() { value[key] = read(&dir.join(file))?; }
        }
    } else {
        // Public status has states/counts only: operator notes stay authenticated.
        for (key, field) in [("inspection_result", "inspection"), ("application_result", "application"), ("cleanup_result", "cleaned")] {
            value[key] = value[key][field].clone();
        }
        value["release_confirmed"] = json!(dir.join("release-confirmation.json").exists());
    }
    Ok(value)
}
pub(crate) fn summary(root: &str) -> Result<Value> {
    let receipts = receipts(root)?; // one disk scan, independent of run count
    let mut by_run: BTreeMap<&str, Vec<Reset>> = BTreeMap::new();
    for r in &receipts { by_run.entry(&r.execution_id).or_default().push(r.clone()); }
    let dirs = directory(root).join("runs");
    let mut runs = vec![];
    if dirs.exists() {
        for entry in fs::read_dir(dirs)? {
            let id = entry?.file_name().to_string_lossy().into_owned();
            let value = match status_with_receipts(root, &id, by_run.get(id.as_str()).map(Vec::as_slice).unwrap_or(&[]), false) {
                Ok(v) => v,
                Err(_) => json!({"run_id":id,"error":"status_unavailable"}),
            };
            runs.push(value);
        }
    }
    let mut value = unsettled(&receipts);
    value["runs"] = json!(runs);
    Ok(value)
}
fn dispatch(
    state: Arc<EngineState>,
    root: String,
    action: String,
    request: Request,
) -> Result<Value> {
    anyhow::ensure!(
        request.operation_digest.len() == 64
            && request
                .operation_digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
            && request.scope_ref
                == format!(
                    "reset1:{}",
                    crate::candle_csv::sha(request.intent_json.as_bytes())
                ),
        "invalid operator binding"
    );
    let intent: Intent = serde_json::from_str(&request.intent_json)?;
    anyhow::ensure!(
        action == "inspect" || !intent.run_id.is_empty(),
        "run ID required"
    );
    let id = if intent.run_id.is_empty() {
        request.operation_digest
    } else {
        intent.run_id
    };
    anyhow::ensure!(
        super::super::kis_reimport::operator::valid_id(&id),
        "invalid/reserved run ID"
    );
    if action == "stop" {
        anyhow::ensure!(intent.coordinates.is_empty() && intent.confirmed_unreceived.is_empty(), "invalid stop intent");
        artifact(&root, &id, &intent.artifact_sha256)?;
        return crate::candle_store::kis_reimport::operator::request_stop(&run(&root, &id));
    }
    let lock = crate::backfill_util::file_lock(&run(&root, &id).join("operator-lock"));
    let guard = lock.try_lock_owned().context("reset operation busy")?;
    anyhow::ensure!(action == "confirm-release" || intent.confirmed_unreceived.is_empty(), "unreceived confirmation requires confirm-release");
    if action == "inspect" {
        anyhow::ensure!(
            intent.artifact_sha256.is_empty(),
            "inspection does not accept a hash"
        );
        return inspect(&root, &id, &intent.coordinates);
    }
    anyhow::ensure!(
        intent.coordinates.is_empty(),
        "apply uses server artifact only"
    );
    artifact(&root, &id, &intent.artifact_sha256)?;
    if action == "confirm-release" || action == "cleanup" {
        return release(&root, &id, &intent.artifact_sha256, action == "cleanup", &intent.confirmed_unreceived);
    }
    anyhow::ensure!(
        action == "apply" || action == "acknowledge",
        "unsupported reset action"
    );
    ensure_not_cleaned(&root, &id)?;
    crate::candle_store::kis_reimport::operator::clear_stop(&run(&root, &id))?;
    if action == "acknowledge" {
        anyhow::ensure!(
            !intent.reason.trim().is_empty() && intent.reason.len() <= 1000,
            "cause confirmation required"
        );
        write(
            &run(&root, &id).join("acknowledgement.json"),
            &json!({"run_id":id,"artifact_sha256":intent.artifact_sha256,"reason":intent.reason}),
        )?;
    }
    write(
        &run(&root, &id).join("application-result.json"),
        &json!({"application":"applying"}),
    )?;
    let response = json!({"run_id":id,"application":"accepted"});
    // Detached blocking task owns both admission lifetime and the result; dropping
    // the HTTP future cannot cancel deletion or settlement.
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let outcome = match apply(&root, &id, &intent.artifact_sha256, &state.candle_ingestion) {
            Ok(v) => v,
            Err(e) => json!({"application":if e.to_string()=="operator_stop_requested" {"stopped"} else {"failed"},"error":e.to_string()}),
        };
        if let Err(e) = write(&run(&root, &id).join("application-result.json"), &outcome) {
            tracing::error!(run_id=%id, "reset result persistence failed: {e}");
        }
    });
    Ok(response)
}
fn http_error(e: anyhow::Error) -> (StatusCode, Json<Value>) {
    (StatusCode::CONFLICT, Json(json!({"error":e.to_string()})))
}
pub(crate) async fn post_handler(
    State(state): State<Arc<EngineState>>,
    HttpPath(action): HttpPath<String>,
    Json(request): Json<Request>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let root = state.data_root.clone();
    tokio::task::spawn_blocking(move || {
        let root = fs::canonicalize(root)?;
        dispatch(
            state,
            root.to_str().context("root encoding")?.into(),
            action,
            request,
        )
    })
    .await
    .map_err(|e| http_error(e.into()))?
    .map(Json)
    .map_err(http_error)
}
pub(crate) async fn get_handler(
    State(state): State<Arc<EngineState>>,
    HttpPath(id): HttpPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let root = state.data_root.clone();
    tokio::task::spawn_blocking(move || {
        let root = fs::canonicalize(root)?;
        let root = root.to_str().context("root encoding")?;
        if id == "status" {
            summary(root)
        } else {
            status(root, &id)
        }
    })
    .await
    .map_err(|e| http_error(e.into()))?
    .map(Json)
    .map_err(http_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    const C: &str = "candle-store/krx/W/005930.csv";
    #[test]
    fn btfeat_reset_stop_finishes_current_coordinate_before_next() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let second = "candle-store/krx/W/000660.csv";
        fs::copy(Path::new(&root).join(C), { let p=Path::new(&root).join(second); fs::create_dir_all(p.parent().unwrap()).unwrap(); p }).unwrap();
        let service=crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
        let coordinates=vec![second.to_string(),C.to_string()];
        let run_id="btfeat-stop";
        let inspected=inspect(&root,run_id,&coordinates).unwrap();
        let hash=inspected["artifact_sha256"].as_str().unwrap();
        let error=reset_bound_steps_live(&root,run_id,&coordinates,None,Some(&service),|stage| {
            if stage=="checkpoints" { crate::candle_store::kis_reimport::operator::request_stop(&run(&root,run_id))?; }
            Ok(())
        }).unwrap_err();
        assert_eq!(error.to_string(),"operator_stop_requested");
        let state=status(&root,run_id).unwrap();
        assert_eq!(state["stopped"],true);
        assert_eq!(state["settled_count"],1);
        assert_eq!(state["unreceived_count"],2);
        assert!(Path::new(&root).join(C).exists(),"next coordinate must remain unchanged");
        crate::candle_store::kis_reimport::operator::clear_stop(&run(&root,run_id)).unwrap();
        apply(&root,run_id,hash,&service).unwrap();
        assert_eq!(status(&root,run_id).unwrap()["settled_count"],2);
        assert_eq!(status(&root,run_id).unwrap()["unreceived_count"],2,"reset is not receipt of candles");
        super::super::tests::cleanup(&root);
    }
    #[tokio::test]
    async fn u10_f1_alphanumeric_original_preserved_with_failure_result() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let state = crate::candle_store::update_checkpoint_tests::fixture_engine(&root, None);
        let coordinate = "candle-store/nxt/W/0000D0.csv";
        let path = Path::new(&root).join(coordinate);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let before = fs::read(Path::new(&root).join(C)).unwrap();
        fs::write(&path, &before).unwrap();
        let request = |value: Value| {
            let intent_json = value.to_string();
            Request {
                scope_ref: format!("reset1:{}", crate::candle_csv::sha(intent_json.as_bytes())),
                intent_json,
                operation_digest: "a".repeat(64),
            }
        };
        let (code, Json(rejected)) = post_handler(
            State(state.clone()), HttpPath("inspect".into()),
            Json(request(json!({"run_id":"alpha-new","artifact_sha256":"","coordinates":[coordinate]}))),
        ).await.unwrap_err();
        assert_eq!(code, StatusCode::CONFLICT);
        let reason = rejected["error"].as_str().unwrap();
        assert!(reason.contains("unverified; original preserved"));
        assert!(reason.contains(coordinate));
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(!run(&root, "alpha-new").join("artifact.json").exists());
        // An old artifact with a matching original hash must receive the same protection.
        let a = Artifact { run_id: "alpha-old".into(), canonical_root: root.clone(),
            coordinates: BTreeMap::from([(coordinate.into(), hash(&path).unwrap())]) };
        let artifact_path = run(&root, &a.run_id).join("artifact.json");
        write(&artifact_path, &a).unwrap();
        let digest = crate::candle_csv::sha(&fs::read(artifact_path).unwrap());
        let Json(accepted) = post_handler(State(state), HttpPath("apply".into()),
            Json(request(json!({"run_id":a.run_id,"artifact_sha256":digest,"coordinates":[]}))),
        ).await.unwrap();
        assert_eq!(accepted["application"], "accepted");
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let report = status(&root, &a.run_id).unwrap();
                if report["application_result"]["application"] == "failed" {
                    assert_eq!(report["application_result"]["error"], reason);
                    println!("preservation result: {}", report["application_result"]);
                    break;
                }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(read_reset(&root, coordinate).unwrap().is_none());
        assert!(!bundle_root(&root).unwrap().join(&a.run_id).exists());
        super::super::tests::cleanup(&root);
    }
    #[test]
    fn u10_f1_old_artifact_cannot_delete_excluded_original() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let service = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
        let coordinate = "candle-store/krx/W/008500.csv";
        let path = Path::new(&root).join(coordinate);
        let before = fs::read(Path::new(&root).join(C)).unwrap();
        fs::write(&path, &before).unwrap();
        // Exact old artifact shape, including the unchanged original hash.
        let a = Artifact { run_id: "old-excluded".into(), canonical_root: root.clone(),
            coordinates: BTreeMap::from([(coordinate.into(), hash(&path).unwrap())]) };
        let artifact_path = run(&root, &a.run_id).join("artifact.json");
        write(&artifact_path, &a).unwrap();
        let digest = crate::candle_csv::sha(&fs::read(artifact_path).unwrap());
        let error = apply(&root, &a.run_id, &digest, &service).unwrap_err();
        assert!(error.to_string().contains("original preserved"));
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(read_reset(&root, coordinate).unwrap().is_none());
        assert!(!bundle_root(&root).unwrap().join(&a.run_id).exists());
        super::super::tests::cleanup(&root);
    }
    #[test]
    fn period_reset_u28e_f2_cleaned_unapplied_run_rejects_apply() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let service = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
        let before = fs::read(Path::new(&root).join(C)).unwrap();
        let inspected = inspect(&root, "cleaned-unapplied", &[C.into()]).unwrap();
        let hash = inspected["artifact_sha256"].as_str().unwrap();
        // Explicitly release a coordinate that has never acquired a reset receipt.
        release(&root, "cleaned-unapplied", hash, false, &[C.into()]).unwrap();
        release(&root, "cleaned-unapplied", hash, true, &[]).unwrap();
        let error = apply(&root, "cleaned-unapplied", hash, &service).unwrap_err();
        assert!(error.to_string().contains("already cleaned"));
        assert_eq!(fs::read(Path::new(&root).join(C)).unwrap(), before);
        assert!(read_reset(&root, C).unwrap().is_none());
        assert!(!bundle_root(&root).unwrap().join("cleaned-unapplied").exists());
        super::super::tests::cleanup(&root);
    }
    #[test]
    fn period_reset_operator_artifact_drain_retry_and_release() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let service = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
        let bytes = fs::read(Path::new(&root).join(C)).unwrap();
        for (id, c) in [
            ("period-reset", C),
            ("status", C),
            ("bad-d", "candle-store/krx/D/005930.csv"),
            ("bad-us", "candle-store/nasdaq/W/AAPL.csv"),
        ] {
            assert!(inspect(&root, id, &[c.into()]).is_err());
        }
        let excluded = Path::new(&root).join("candle-store/krx/W/008500.csv");
        fs::write(&excluded, &bytes).unwrap();
        assert!(inspect(&root, "excluded", &["candle-store/krx/W/008500.csv".into()]).is_err());
        assert_eq!(fs::read(&excluded).unwrap(), bytes);
        let report = inspect(&root, "run-one", &[C.into()]).unwrap();
        let hash = report["artifact_sha256"].as_str().unwrap();
        assert!(apply(&root, "run-one", &"0".repeat(64), &service).is_err());
        let path = Path::new(&root).join(C);
        fs::write(&path, b"changed after inspection").unwrap();
        assert!(apply(&root, "run-one", hash, &service)
            .unwrap_err()
            .to_string()
            .contains("hash mismatch"));
        fs::write(&path, &bytes).unwrap();
        let writer = collection_gate::writer(&root).unwrap();
        assert!(apply(&root, "run-one", hash, &service)
            .unwrap_err()
            .to_string()
            .contains("writer_busy"));
        drop(writer);
        apply(&root, "run-one", hash, &service).unwrap();
        assert!(!path.exists());
        fs::write(&path, &bytes).unwrap(); // later KIS rows survive idempotent replay
        apply(&root, "run-one", hash, &service).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(inspect(&root, "run-two", &[C.into()])
            .unwrap_err()
            .to_string()
            .contains("run-one"));
        // A previously inspected competing run is rejected at application too.
        let mut a: Artifact =
            serde_json::from_slice(&fs::read(run(&root, "run-one").join("artifact.json")).unwrap())
                .unwrap();
        a.run_id = "run-two".into();
        write(&run(&root, "run-two").join("artifact.json"), &a).unwrap();
        let h2 =
            crate::candle_csv::sha(&fs::read(run(&root, "run-two").join("artifact.json")).unwrap());
        assert!(apply(&root, "run-two", &h2, &service)
            .unwrap_err()
            .to_string()
            .contains("same execution ID"));
        // M5b: without a listed exception, reception completion is mandatory.
        assert!(release(&root, "run-one", hash, false, &[]).is_err());
        // M5c: another execution's archive must survive this cleanup.
        let other_bundle = bundle_root(&root).unwrap().join("other-run");
        fs::create_dir_all(&other_bundle).unwrap();
        fs::write(other_bundle.join("evidence"), b"retain").unwrap();
        finish_receiving(&root, C).unwrap();
        assert!(release(&root, "run-one", hash, true, &[])
            .unwrap_err()
            .to_string()
            .contains("confirmation required"));
        release(&root, "run-one", hash, false, &[]).unwrap();
        release(&root, "run-one", hash, true, &[]).unwrap();
        assert!(!bundle_root(&root).unwrap().join("run-one").exists());
        assert_eq!(fs::read(other_bundle.join("evidence")).unwrap(), b"retain");
        assert!(run(&root, "run-one")
            .join("inspection-result.json")
            .exists());
        assert_eq!(
            status(&root, "run-one").unwrap()["cleanup_result"]["cleaned"],
            true
        );
        assert!(apply(&root, "run-one", hash, &service).unwrap_err().to_string().contains("already cleaned"));
        assert!(
            !bundle_root(&root).unwrap().join("run-one").exists(),
            "retry after cleanup must not recreate backup"
        );
        super::super::tests::cleanup(&root);
    }
    #[test]
    fn period_reset_u28e_f1_unreceived_confirmation_and_unlocked_copy() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let service = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
        let key = crate::data_integrity_ledger::wal_ingestion_key(&root, C).unwrap();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        service.register(key, "consumer_store_miss").unwrap();
        let absent = "candle-store/krx/W/000001.csv".to_string();
        let report = inspect(&root, "exception", &[C.into(), absent.clone()]).unwrap();
        let hash = report["artifact_sha256"].as_str().unwrap();
        let a = artifact(&root, "exception", hash).unwrap();
        // A copy-stage panic must neither block snapshot nor poison the live ledger.
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            reset_bound_steps_live(&root, "exception", &[C.into()], Some(&a.coordinates), Some(&service), |stage| {
                if stage == "after_copy" {
                    assert_eq!(service.snapshot().len(), 1);
                    panic!("injected copy panic");
                }
                Ok(())
            }).unwrap();
        }));
        assert!(panic.is_err());
        assert_eq!(service.snapshot().len(), 1);
        // Retry the interrupted coordinate; the other artifact coordinate has no receipt.
        reset_bound_steps_live(&root, "exception", &[C.into()], Some(&a.coordinates), Some(&service), |_| Ok(())).unwrap();
        assert_eq!(service.snapshot()[0].error.as_ref().unwrap().error_class, "period_reset_retired");
        let missing = vec![absent, C.into()];
        assert_eq!(status(&root, "exception").unwrap()["unreceived"], json!(missing));
        assert!(release(&root, "exception", hash, true, &[]).is_err());
        assert!(release(&root, "exception", hash, false, &[]).is_err());
        assert!(release(&root, "exception", hash, false, &[C.into()]).is_err());
        release(&root, "exception", hash, false, &missing).unwrap();
        assert_eq!(read(&run(&root, "exception").join("release-confirmation.json")).unwrap()["confirmed_unreceived"], json!(missing));
        release(&root, "exception", hash, true, &[]).unwrap();
        assert!(!bundle_root(&root).unwrap().join("exception").exists());
        super::super::tests::cleanup(&root);
    }

    #[test]
    fn period_reset_u28e_f1_response_byte_limits() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        // Opus's 24,000-coordinate retained history, including >100 pending.
        let mut a = Artifact { run_id: "large-history".into(), canonical_root: root.clone(), coordinates: BTreeMap::new() };
        fs::create_dir_all(directory(&root).join("coordinates")).unwrap();
        for i in 0..24_000 {
            let c = format!("candle-store/krx/W/{i:06}.csv");
            a.coordinates.insert(c.clone(), Some("a".repeat(64)));
            let r = Reset { execution_id: a.run_id.clone(), coordinate: c, old_sha: Some("a".repeat(64)), wal_sha: Some("b".repeat(64)),
                stage: if i < 101 { Stage::Deleted } else { Stage::Settled }, retirement: false, receiving: false };
            fs::write(receipt_path(&root, &r.coordinate), serde_json::to_vec(&r).unwrap()).unwrap();
        }
        write(&run(&root, &a.run_id).join("artifact.json"), &a).unwrap();
        write(&run(&root, &a.run_id).join("application-result.json"), &json!({"application":"failed","error":"injected failure"})).unwrap();
        write(&run(&root, &a.run_id).join("acknowledgement.json"), &json!({"reason":"private operator note"})).unwrap();
        let detail = status(&root, &a.run_id).unwrap();
        assert!(detail.get("artifact").is_none() && detail.get("receipts").is_none());
        assert_eq!(detail["unsettled_count"], 101);
        assert_eq!(detail["unsettled"], json!([]));
        assert_eq!(detail["application_result"]["error"], "injected failure");
        assert_eq!(detail["artifact_sha256"].as_str().unwrap().len(), 64);
        let public = summary(&root).unwrap();
        let public_bytes = serde_json::to_vec(&public).unwrap();
        assert_eq!(public["unsettled_count"], 101);
        assert!(!String::from_utf8_lossy(&public_bytes).contains("private operator note"));
        assert!(public_bytes.len() < 64 * 1024); // well within the 4 MiB probe budget
        assert!(serde_json::to_vec(&detail).unwrap().len() < 1024 * 1024);

        // Worst admitted path length, with both current and confirmed missing lists.
        let paths: Vec<_> = (0..MAX_COORDINATES).map(|i| format!("candle-store/krx/W/{}{:06}.csv", "x".repeat(227), i)).collect();
        assert_eq!(paths[0].len(), MAX_COORDINATE_BYTES);
        assert!(inspect(&root, "oversize", &vec![paths[0].clone(); MAX_COORDINATES + 1]).is_err());
        let inspected = inspect(&root, "bounded", &paths).unwrap();
        let hash = inspected["artifact_sha256"].as_str().unwrap();
        let confirmed = release(&root, "bounded", hash, false, &paths).unwrap();
        let inspect_bytes = serde_json::to_vec(&inspected).unwrap().len();
        let detail_bytes = serde_json::to_vec(&confirmed).unwrap().len();
        assert!(inspect_bytes < 1024 * 1024 && detail_bytes < 1024 * 1024);
        println!("u28e_f1 bytes: public_24000={} legacy_detail={} inspect_1000={} confirmed_detail_1000={}", public_bytes.len(), serde_json::to_vec(&detail).unwrap().len(), inspect_bytes, detail_bytes);
        super::super::tests::cleanup(&root);
    }

    #[tokio::test]
    async fn period_reset_state_failure_receipts_and_live_queue_resume() {
        let _update_gate = crate::test_update_gate::kr().await;
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let service = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
        let key = crate::data_integrity_ledger::wal_ingestion_key(&root, C).unwrap();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        service.register(key, "consumer_store_miss").unwrap();
        let report = inspect(&root, "state-fail", &[C.into()]).unwrap();
        let hash = report["artifact_sha256"].as_str().unwrap();
        let a = artifact(&root, "state-fail", hash).unwrap();
        assert!(reset_bound_steps(
            &root,
            "state-fail",
            &[C.into()],
            Some(&a.coordinates),
            |stage| {
                anyhow::ensure!(stage != "checkpoints", "injected state publication failure");
                Ok(())
            }
        )
        .is_err());
        assert!(!Path::new(&root).join(C).exists());
        let pending = summary(&root).unwrap();
        assert_eq!(pending["unsettled"][0]["reason"], "period_reset_incomplete");
        assert!(check_ready(&root, C)
            .unwrap_err()
            .to_string()
            .contains("period_reset_incomplete"));
        let state = crate::candle_store::update_checkpoint_tests::fixture_engine(&root, None);
        let descriptor = crate::ingestion_coordinates::RetryDescriptor {
            owner: "candle_update".into(),
            campaign: "old".into(),
            coordinate_id: "old".into(),
            revision: "old".into(),
            native_key: "old".into(),
            target_date: "2026-09-11".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "W".into(),
            bucket_id: "2026-W37".into(),
            listing_exchange: None,
            attempts_ls: 0,
            attempts_kis: 1,
            not_before: None,
            execution_state: "kis_queued".into(),
            coverage_state: "missing_retryable".into(),
            error_class: "provider_transient".into(),
            request_binding: json!({}),
        };
        let err = crate::candle_store::manual_retry_one(state, &descriptor, "retry")
            .await
            .unwrap_err();
        assert!(
            err.to_string().starts_with("period_reset_incomplete"),
            "{err}"
        );
        assert_eq!(crate::coordinate_retry::native_retry_error_reason(&err.to_string()), "period_reset_incomplete");
        apply(&root, "state-fail", hash, &service).unwrap();
        let request = &service.snapshot()[0];
        assert_eq!(request.state, crate::candle_ingestion::RequestState::Failed);
        assert_eq!(
            request.error.as_ref().unwrap().error_class,
            "period_reset_retired"
        );
        assert!(request.checkpoint.cursor.is_empty());
        assert_eq!(summary(&root).unwrap()["unsettled"], json!([]));
        super::super::tests::cleanup(&root);
    }
    #[tokio::test]
    async fn period_reset_http_server_owned_apply_and_separate_results() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        let state = crate::candle_store::update_checkpoint_tests::fixture_engine(&root, None);
        let request = |value: Value| {
            let intent_json = value.to_string();
            Request {
                scope_ref: format!("reset1:{}", crate::candle_csv::sha(intent_json.as_bytes())),
                intent_json,
                operation_digest: "a".repeat(64),
            }
        };
        let Json(inspected) = post_handler(
            State(state.clone()),
            HttpPath("inspect".into()),
            Json(request(
                json!({"run_id":"http-run","artifact_sha256":"","coordinates":[C]}),
            )),
        )
        .await
        .unwrap();
        let hash = inspected["artifact_sha256"].as_str().unwrap();
        let body = json!({"run_id":"http-run","artifact_sha256":hash,"coordinates":[]});
        let mut wrong_scope = request(body.clone());
        wrong_scope.scope_ref = "reset1:wrong".into();
        assert!(post_handler(
            State(state.clone()),
            HttpPath("apply".into()),
            Json(wrong_scope)
        )
        .await
        .is_err());
        let changed = json!({"run_id":"http-run","artifact_sha256":hash,"coordinates":[C]});
        assert!(post_handler(
            State(state.clone()),
            HttpPath("apply".into()),
            Json(request(changed))
        )
        .await
        .is_err());
        let Json(accepted) = post_handler(
            State(state.clone()),
            HttpPath("apply".into()),
            Json(request(body)),
        )
        .await
        .unwrap();
        assert_eq!(accepted["application"], "accepted");
        drop(state); // request/state owner gone; the detached operation must finish
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let report = status(&root, "http-run").unwrap();
                if report["application_result"]["application"] == "complete" {
                    assert_eq!(report["inspection_result"]["inspection"], "complete");
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!Path::new(&root).join(C).exists());
        super::super::tests::cleanup(&root);
    }
    #[test]
    fn reimport_us_period_plan_stop_resume_and_receiving_share_reset_engine() {
        let (_fixture, root, _owner) = super::super::tests::fixture();
        crate::collection_targets::test_admit(&root,&["005930"],&["BRK.B"]);
        let catalog=Path::new(&root).join("shared/catalog/us/symbols.json");
        fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        fs::write(catalog,r#"[{"symbol":"BRK.B","exchcd":"81","exchange":"NYS","source":["master"],"active":true}]"#).unwrap();
        let coordinate="candle-store/us/W/BRK.B.csv";
        let path=Path::new(&root).join(coordinate);fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original=b"1789084800,100,110,90,105,10\n";fs::write(&path,original).unwrap();
        let mut progress=serde_json::to_value(crate::us_candle_store::UsProgress::default()).unwrap();
        progress["completed"]=json!(["us:BRK.B:W","us:BRK.B:D","us:AAPL:W"]);
        fs::write(Path::new(&root).join("candle-store/_us_progress.json"),progress.to_string()).unwrap();
        let service=crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
        let plan=inspect(&root,"us-week",&[coordinate.into()]).unwrap();
        let hash=plan["artifact_sha256"].as_str().unwrap();
        assert_eq!(plan["coordinate_count"],1);
        crate::candle_store::kis_reimport::operator::request_stop(&run(&root,"us-week")).unwrap();
        assert_eq!(apply(&root,"us-week",hash,&service).unwrap_err().to_string(),"operator_stop_requested");
        assert_eq!(fs::read(&path).unwrap(),original);
        crate::candle_store::kis_reimport::operator::clear_stop(&run(&root,"us-week")).unwrap();
        apply(&root,"us-week",hash,&service).unwrap();
        assert!(!path.exists());assert!(Path::new(&root).join(C).exists(),"domestic coordinate preserved");
        let remaining=crate::us_candle_store::current_progress(&root).completed;
        assert!(!remaining.contains("us:BRK.B:W"));assert!(remaining.contains("us:BRK.B:D"));assert!(remaining.contains("us:AAPL:W"));
        let state=status(&root,"us-week").unwrap();assert_eq!(state["settled_count"],1);assert_eq!(state["unreceived_count"],1);
        let backup=bundle_root(&root).unwrap().join("us-week").join(crate::candle_csv::sha(coordinate.as_bytes())).join("canonical.csv");
        assert_eq!(fs::read(backup).unwrap(),original);
        apply(&root,"us-week",hash,&service).unwrap(); // same identity is idempotent
        assert_eq!(status(&root,"us-week").unwrap()["unreceived_count"],1);
        super::super::tests::cleanup(&root);
    }

}
