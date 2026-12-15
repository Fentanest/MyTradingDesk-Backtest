//! Offline TR-1 tool: dry-run plan pins exact bytes; apply/resume requires that
//! plan, an existing store owner and immutable backups before any WAL mutation.
use super::*;
use crate::{
    candle_csv::{sha, Row},
    series_ledger_store::{Caps, StoreHandle},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct FilePlan {
    pub coordinate: String,
    pub policy: serde_json::Value,
    pub before_sha256: String,
    pub after_sha256: String,
    pub moved_rows: usize,
    pub retained_rows: usize,
    pub rejected_sha256: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExcludedCoordinate {
    pub coordinate: String,
    pub reason: String,
    pub candidate: Option<FilePlan>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    schema_version: u32,
    registry_sha256: String,
    data_root: PathBuf,
    pub files: Vec<FilePlan>,
    pub excluded: Vec<ExcludedCoordinate>,
}

fn split(root: &str, coordinate: &str, raw: &str) -> Result<(Vec<Row>, String)> {
    let mut kept = vec![];
    let mut rejected = String::new();
    for line in raw.split_inclusive('\n') {
        let row = Row::parse(line.trim_end_matches(['\r', '\n']))?;
        if coordinate_excluded(root, coordinate, &row.candle)? {
            rejected.push_str(line);
        } else {
            kept.push(row);
        }
    }
    Ok((kept, rejected))
}
fn describe(root: &str, coordinate: &str, raw: &str) -> Result<(FilePlan, Vec<Row>, String)> {
    let (kept, rejected) = split(root, coordinate, raw)?;
    let moved_rows = rejected.lines().count();
    let after = if moved_rows == 0 {
        raw.to_string()
    } else {
        kept.iter().map(Row::encode).collect()
    };
    Ok((
        FilePlan {
            coordinate: coordinate.into(),
            policy: serde_json::to_value(entry(
                coordinate
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .trim_end_matches(".csv"),
            ))?,
            before_sha256: sha(raw.as_bytes()),
            after_sha256: sha(after.as_bytes()),
            moved_rows,
            retained_rows: kept.len(),
            rejected_sha256: sha(rejected.as_bytes()),
        },
        kept,
        rejected,
    ))
}

pub(crate) fn plan(root: &Path) -> Result<Plan> {
    let root = root.canonicalize()?;
    let data_root = root.to_str().ok_or_else(|| anyhow::anyhow!("root UTF-8"))?;
    let mut files = vec![];
    let mut excluded = vec![];
    for e in &registry().entries {
        if matches!(
            e.status,
            Status::IdentityUnverified | Status::SameCompanyVerified
        ) {
            continue;
        }
        for period in ["D", "W", "M", "Y", "1m"] {
            let coordinate = format!("candle-store/us/{period}/{}.csv", e.symbol);
            let path = root.join(&coordinate);
            let mut candidate = None;
            let result = (|| -> Result<bool> {
                check_path(&root, &path)?;
                if !path.try_exists()? {
                    return Ok(false);
                }
                ensure!(
                    crate::candle_wal::readable(&path),
                    "recovery-conflict marker: {coordinate}"
                );
                let raw = fs::read_to_string(&path)?;
                let (file, kept, _) = describe(data_root, &coordinate, &raw)?;
                candidate = Some(file);
                let original = raw.lines().map(Row::parse).collect::<Result<Vec<_>>>()?;
                crate::candle_provenance::verify(data_root, &coordinate, &original)?;
                if candidate.as_ref().unwrap().moved_rows > 0 {
                    crate::data_integrity_ledger::project_wal_coordinate(
                        data_root,
                        &coordinate,
                        None,
                        &kept,
                        None,
                    )?;
                }
                Ok(true)
            })();
            match result {
                Ok(true) => files.push(candidate.unwrap()),
                Ok(false) => (),
                Err(error) => excluded.push(ExcludedCoordinate {
                    coordinate,
                    reason: format!("{error:#}"),
                    candidate,
                }),
            }
        }
    }
    ensure!(
        !files.is_empty() || !excluded.is_empty(),
        "no TR-1 CSVs found: verify the engine candle-store mount"
    );
    Ok(Plan {
        schema_version: 2,
        registry_sha256: sha(SOURCE.as_bytes()),
        data_root: root,
        files,
        excluded,
    })
}

fn check_path(root: &Path, path: &Path) -> Result<()> {
    let relative = path.strip_prefix(root)?;
    let mut cursor = root.to_path_buf();
    for part in relative.components() {
        ensure!(
            matches!(part, std::path::Component::Normal(_)),
            "invalid cleanup path"
        );
        cursor.push(part);
        match fs::symlink_metadata(&cursor) {
            Ok(meta) => ensure!(!meta.file_type().is_symlink(), "cleanup refuses symlink"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

pub(crate) fn archive(root: &str, coordinate: &str, raw: &str) -> Result<PathBuf> {
    let dir = Path::new(root)
        .join("candle-store/_quarantine/ticker-identity")
        .join(sha(SOURCE.as_bytes()))
        .join(sha(coordinate.as_bytes()))
        .join(sha(raw.as_bytes()));
    check_path(Path::new(root), &dir)?;
    crate::candle_provenance::immutable(&dir.join("original.csv"), raw)?;
    let (description, _, rejected) = describe(root, coordinate, raw)?;
    crate::candle_provenance::immutable(&dir.join("rejected.csv"), &rejected)?;
    crate::candle_provenance::immutable(
        &dir.join("manifest.json"),
        &serde_json::to_string_pretty(&description)?,
    )?;
    Ok(dir)
}

pub(crate) async fn apply(
    root: &Path,
    plan: &Plan,
    mut checkpoint: impl FnMut(u8) -> Result<()>,
) -> Result<()> {
    ensure!(
        plan.schema_version == 2
            && plan.registry_sha256 == sha(SOURCE.as_bytes())
            && root.canonicalize()? == plan.data_root,
        "cleanup plan root/registry mismatch"
    );
    let root = plan
        .data_root
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("root UTF-8"))?;
    let mut seen = BTreeSet::new();
    for excluded in &plan.excluded {
        ensure!(
            seen.insert(&excluded.coordinate),
            "duplicate excluded coordinate"
        );
    }
    // Entire included plan validated before writes. Excluded coordinates are
    // informational only: never opened, validated or migrated by apply.
    // Entire plan validated before writes. A changed unaffected file also
    // invalidates the approved dry-run; partial migration is only via resume.
    for f in &plan.files {
        ensure!(seen.insert(&f.coordinate), "duplicate cleanup coordinate");
        let valid = registry().entries.iter().any(|e| {
            !matches!(
                e.status,
                Status::IdentityUnverified | Status::SameCompanyVerified
            ) && ["D", "W", "M", "Y", "1m"]
                .iter()
                .any(|p| f.coordinate == format!("candle-store/us/{p}/{}.csv", e.symbol))
        });
        ensure!(valid, "coordinate outside cleanup scope");
        let path = Path::new(root).join(&f.coordinate);
        check_path(Path::new(root), &path)?;
        let current = sha(&fs::read(&path)?);
        ensure!(
            current == f.before_sha256 || current == f.after_sha256,
            "cleanup source changed: {}",
            f.coordinate
        );
    }
    for f in &plan.files {
        if f.moved_rows == 0 {
            continue;
        }
        let permit = crate::series_ledger_store::runtime_write(root)?;
        let path = Path::new(root).join(&f.coordinate);
        let lock = crate::backfill_util::file_lock(&path);
        let _guard = lock.lock().await;
        let current = fs::read_to_string(&path)?;
        let before = if sha(current.as_bytes()) == f.before_sha256 {
            current
        } else {
            let backup = Path::new(root)
                .join("candle-store/_quarantine/ticker-identity")
                .join(&plan.registry_sha256)
                .join(sha(f.coordinate.as_bytes()))
                .join(&f.before_sha256)
                .join("original.csv");
            check_path(Path::new(root), &backup)?;
            fs::read_to_string(backup)?
        };
        let (verified, rows, _) = describe(root, &f.coordinate, &before)?;
        ensure!(&verified == f, "cleanup plan differs from archived bytes");
        // Verify ALL original row proofs, including removed rows, before archiving.
        let original = before.lines().map(Row::parse).collect::<Result<Vec<_>>>()?;
        crate::candle_provenance::verify(root, &f.coordinate, &original)?;
        archive(root, &f.coordinate, &before)?;
        checkpoint(1)?;
        crate::candle_wal::identity_cleanup_replace(
            &permit,
            root,
            &path,
            &rows,
            &f.before_sha256,
            &f.after_sha256,
        )?;
        checkpoint(2)?;
        ensure!(
            sha(&fs::read(&path)?) == f.after_sha256
                && crate::candle_wal::is_committed(root, &f.coordinate)?,
            "cleanup commit not settled"
        );
    }
    Ok(())
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    ensure!(
        args.len() == 3 && matches!(args[0].as_str(), "dry-run" | "apply"),
        "usage: --us-ticker-cleanup dry-run|apply DATA_ROOT PLAN.json (apply also resumes)"
    );
    let root = Path::new(&args[1]);
    let plan_path = Path::new(&args[2]);
    // Owner flock excludes the running engine and other offline tools. No
    // namespace creation and no EngineState, dotenv, client or network setup.
    let _owner = StoreHandle::open_existing_owner(
        root,
        &Caps::default(),
        Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
    )?;
    if args[0] == "dry-run" {
        let plan = plan(root)?;
        let json = serde_json::to_string_pretty(&plan)?;
        crate::candle_provenance::immutable(plan_path, &json)?;
        println!("{json}");
    } else {
        let plan: Plan = serde_json::from_slice(&fs::read(plan_path)?)?;
        let runtime = tokio::runtime::Builder::new_current_thread().build()?;
        runtime.block_on(apply(root, &plan, |_| Ok(())))?;
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"status":"applied", "files":plan.files, "excluded":plan.excluded})
            )?
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests;
