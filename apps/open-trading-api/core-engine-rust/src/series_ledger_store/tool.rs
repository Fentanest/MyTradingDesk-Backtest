//! `series-ledger-tool` argument and status contract. It is selected by the
//! compile-time Cargo binary name before Tokio, dotenv, EngineState, workers, or
//! broker transports are constructed.

use super::{
    format,
    migration::{self, ImportRequest},
    owner::IdentityResolver,
    Caps, ErrorKind, StoreError,
};
use serde::Serialize;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

#[derive(Serialize)]
struct Status {
    status: String,
    active_state: String,
    migration_id: Option<String>,
    epoch: Option<String>,
    next_action: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Inspect,
    Import,
    Resume,
    Verify,
    Activate,
    Export,
}

impl Command {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "inspect" => Self::Inspect,
            "import" => Self::Import,
            "resume" => Self::Resume,
            "verify" => Self::Verify,
            "activate" => Self::Activate,
            "export" => Self::Export,
            _ => return None,
        })
    }
}

struct Args {
    command: Command,
    values: BTreeMap<String, String>,
    data_root: PathBuf,
    work_dir: PathBuf,
    expected_head: String,
    caps: Caps,
    deadline: Duration,
}

fn input_error(detail: impl Into<String>) -> StoreError {
    StoreError::new(ErrorKind::InvalidFormat, detail)
}

fn parse_usize(values: &BTreeMap<String, String>, key: &str) -> Result<usize, StoreError> {
    values
        .get(key)
        .ok_or_else(|| input_error(format!("missing --{key}")))?
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| input_error(format!("invalid --{key}")))
}

fn required<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, StoreError> {
    values
        .get(key)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| input_error(format!("missing --{key}")))
}

fn parse(raw: impl IntoIterator<Item = String>) -> Result<Args, StoreError> {
    let mut raw = raw.into_iter();
    let command = raw
        .next()
        .as_deref()
        .and_then(Command::parse)
        .ok_or_else(|| input_error("expected inspect/import/resume/verify/activate/export"))?;
    let mut values = BTreeMap::new();
    while let Some(flag) = raw.next() {
        let key = flag
            .strip_prefix("--")
            .filter(|key| !key.is_empty())
            .ok_or_else(|| input_error(format!("invalid argument {flag}")))?;
        let value = raw
            .next()
            .ok_or_else(|| input_error(format!("missing value for {flag}")))?;
        if values.insert(key.to_owned(), value).is_some() {
            return Err(input_error(format!("duplicate {flag}")));
        }
    }
    let common = [
        "data-root",
        "work-dir",
        "expected-head",
        "max-input-bytes",
        "max-series",
        "max-date-entries",
        "max-coordinate-bytes",
        "deadline-seconds",
    ];
    let specific: &[&str] = match command {
        Command::Inspect => &[],
        Command::Import | Command::Resume | Command::Verify => {
            &["source", "source-sha256", "migration-id"]
        }
        Command::Activate => &["source", "source-sha256", "migration-id", "expected-active"],
        Command::Export => &["expected-epoch", "output"],
    };
    for key in values.keys() {
        if !common.contains(&key.as_str()) && !specific.contains(&key.as_str()) {
            return Err(input_error(format!("unknown --{key}")));
        }
    }
    for key in common.iter().chain(specific) {
        required(&values, key)?;
    }
    let expected_head = required(&values, "expected-head")?.to_owned();
    if !matches!(expected_head.len(), 40 | 64)
        || !expected_head
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(input_error(
            "--expected-head must be a lowercase git digest",
        ));
    }
    let defaults = Caps::default();
    let mut caps = defaults.clone();
    caps.max_input_bytes = parse_usize(&values, "max-input-bytes")?;
    caps.max_series = parse_usize(&values, "max-series")?;
    caps.max_date_entries = parse_usize(&values, "max-date-entries")?;
    caps.max_coordinate_bytes = parse_usize(&values, "max-coordinate-bytes")?;
    let source_bound_command = matches!(
        command,
        Command::Import | Command::Resume | Command::Verify | Command::Activate
    );
    if (caps.max_input_bytes > defaults.max_input_bytes && !source_bound_command)
        || caps.max_series > defaults.max_series
        || caps.max_date_entries > defaults.max_date_entries
        || caps.max_coordinate_bytes > defaults.max_coordinate_bytes
    {
        return Err(input_error("CLI may lower but not raise the adopted caps"));
    }
    let deadline_seconds = parse_usize(&values, "deadline-seconds")? as u64;
    let deadline_cap = match command {
        Command::Import | Command::Resume | Command::Verify | Command::Activate => {
            defaults.import_deadline_seconds
        }
        Command::Export => defaults.export_deadline_seconds,
        Command::Inspect => defaults.small_fault_case_deadline_seconds,
    };
    if deadline_seconds > deadline_cap {
        return Err(input_error("deadline exceeds the adopted command cap"));
    }
    Ok(Args {
        command,
        data_root: PathBuf::from(required(&values, "data-root")?),
        work_dir: PathBuf::from(required(&values, "work-dir")?),
        expected_head,
        caps,
        deadline: Duration::from_secs(deadline_seconds),
        values,
    })
}

fn resolver() -> IdentityResolver {
    Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref)
}

fn execute(args: &Args) -> Result<Status, StoreError> {
    match args.command {
        Command::Inspect => {
            let result = migration::inspect(&args.data_root, &args.work_dir, &args.caps)?;
            Ok(Status {
                status: "complete".into(),
                active_state: result.active_state,
                migration_id: None,
                epoch: result.epoch,
                next_action: if result.candidates.is_empty() {
                    "none".into()
                } else {
                    format!(
                        "explicit resume/verify required: {}",
                        result.candidates.join(",")
                    )
                },
            })
        }
        Command::Import | Command::Resume => {
            let migration_id = required(&args.values, "migration-id")?;
            let source = PathBuf::from(required(&args.values, "source")?);
            let request = ImportRequest {
                data_root: &args.data_root,
                work_dir: &args.work_dir,
                source: &source,
                source_sha256: required(&args.values, "source-sha256")?,
                migration_id,
                expected_head: &args.expected_head,
                caps: &args.caps,
                deadline: args.deadline,
                resume: args.command == Command::Resume,
            };
            let result = migration::import_or_resume(&request)?;
            Ok(Status {
                status: "complete".into(),
                active_state: "unchanged".into(),
                migration_id: Some(migration_id.into()),
                epoch: Some(result.epoch),
                next_action: "verify".into(),
            })
        }
        Command::Verify => {
            let migration_id = required(&args.values, "migration-id")?;
            let manifest = migration::verify(migration::VerifyRequest {
                data_root: &args.data_root,
                work_dir: &args.work_dir,
                source: &PathBuf::from(required(&args.values, "source")?),
                source_sha256: required(&args.values, "source-sha256")?,
                migration_id,
                expected_head: &args.expected_head,
                caps: &args.caps,
                deadline: args.deadline,
            })?;
            Ok(Status {
                status: "complete".into(),
                active_state: "unchanged".into(),
                migration_id: Some(migration_id.into()),
                epoch: Some(manifest.epoch),
                next_action: "activate".into(),
            })
        }
        Command::Activate => {
            let migration_id = required(&args.values, "migration-id")?;
            let expected = required(&args.values, "expected-active")?;
            let expected = if expected == "none" {
                None
            } else {
                if !format::is_hex(expected, 64) {
                    return Err(input_error("--expected-active must be none or sha256"));
                }
                Some(expected)
            };
            let result = migration::activate(
                &args.data_root,
                &args.work_dir,
                &PathBuf::from(required(&args.values, "source")?),
                required(&args.values, "source-sha256")?,
                migration_id,
                &args.expected_head,
                expected,
                &args.caps,
                resolver(),
            )?;
            Ok(Status {
                status: "complete".into(),
                active_state: "new".into(),
                migration_id: Some(migration_id.into()),
                epoch: Some(result.epoch),
                next_action: "export or enable separately authorized writer".into(),
            })
        }
        Command::Export => {
            let epoch = required(&args.values, "expected-epoch")?;
            let output = PathBuf::from(required(&args.values, "output")?);
            migration::export(
                &args.data_root,
                &args.work_dir,
                epoch,
                &output,
                &args.caps,
                resolver(),
            )?;
            Ok(Status {
                status: "complete".into(),
                active_state: "new".into(),
                migration_id: None,
                epoch: Some(epoch.into()),
                next_action: "run the fixed old-reader comparison".into(),
            })
        }
    }
}

fn emit(status: &Status) {
    match serde_json::to_string(status) {
        Ok(value) => println!("{value}"),
        Err(_) => println!(
            "{{\"status\":\"unknown\",\"active_state\":\"unknown\",\"migration_id\":null,\"epoch\":null,\"next_action\":\"status serialization failed\"}}"
        ),
    }
}

fn failure(error: StoreError) -> (i32, Status) {
    let (exit, status, active_state) = match error.kind {
        ErrorKind::UnknownActivation => (4, "unknown", "unknown"),
        ErrorKind::StorageUnavailable | ErrorKind::OwnerBusy | ErrorKind::GenerationBusy => {
            (3, "incomplete", "unchanged")
        }
        _ => (2, "rejected", "unchanged"),
    };
    (
        exit,
        Status {
            status: status.into(),
            active_state: active_state.into(),
            migration_id: None,
            epoch: None,
            next_action: error.to_string(),
        },
    )
}

pub fn run(raw: impl IntoIterator<Item = String>) -> i32 {
    let raw: Vec<String> = raw.into_iter().collect();
    if raw.first().is_some_and(|s| s == "audit-release") {
        return super::audit_release::run(raw.into_iter().skip(1));
    }
    match parse(raw).and_then(|args| execute(&args)) {
        Ok(status) => {
            emit(&status);
            0
        }
        Err(error) => {
            let (exit, status) = failure(error);
            emit(&status);
            exit
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(command: &str, max_input_bytes: usize) -> Vec<String> {
        let mut values = vec![
            command.into(),
            "--data-root".into(),
            "/tmp/m2-source-bound-data".into(),
            "--work-dir".into(),
            "/tmp/m2-source-bound-work".into(),
            "--expected-head".into(),
            "d".repeat(40),
            "--max-input-bytes".into(),
            max_input_bytes.to_string(),
            "--max-series".into(),
            "100000".into(),
            "--max-date-entries".into(),
            "2000000".into(),
            "--max-coordinate-bytes".into(),
            "8388608".into(),
            "--deadline-seconds".into(),
            "30".into(),
        ];
        match command {
            "import" | "resume" | "verify" => values.extend([
                "--source".into(),
                "/tmp/m2-source-bound-source.json".into(),
                "--source-sha256".into(),
                "a".repeat(64),
                "--migration-id".into(),
                "source-bound-case".into(),
            ]),
            "activate" => values.extend([
                "--source".into(),
                "/tmp/m2-source-bound-source.json".into(),
                "--source-sha256".into(),
                "a".repeat(64),
                "--migration-id".into(),
                "source-bound-case".into(),
                "--expected-active".into(),
                "none".into(),
            ]),
            "export" => values.extend([
                "--expected-epoch".into(),
                "a".repeat(64),
                "--output".into(),
                "/tmp/m2-source-bound-export.json".into(),
            ]),
            "inspect" => {}
            _ => unreachable!(),
        }
        values
    }

    #[test]
    fn m2_contract_19_only_source_bound_commands_may_cross_global_input_cap() {
        println!("m2_contract_id=19; implementation=physical-v2");
        let global = Caps::default().max_input_bytes;
        assert_eq!(global, 2_147_483_648);
        let above_global = global + 1;
        for command in ["import", "resume", "verify", "activate"] {
            assert!(parse(arguments(command, above_global)).is_ok(), "{command}");
        }
        for command in ["inspect", "export"] {
            let error = match parse(arguments(command, above_global)) {
                Ok(_) => panic!("{command} raised the global input cap"),
                Err(error) => error,
            };
            assert_eq!(error.kind, ErrorKind::InvalidFormat, "{command}");
            assert!(
                error.detail.contains("may lower but not raise"),
                "{command}"
            );
        }
    }
}
