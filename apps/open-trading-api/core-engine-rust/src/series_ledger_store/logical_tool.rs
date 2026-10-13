//! Read-only bounded logical-coordinate CLI for offline consumers. It acquires
//! the existing owner on physical-v2, pins one generation, reads only requested
//! payloads, and emits JSONL. Legacy input is strict-streamed one series at a
//! time. It never creates a namespace, candidate, output, WAL record, or ACK.

use super::{migration, owner::IdentityResolver, Caps, ErrorKind, StoreError};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Deserialize)]
struct Scope {
    coordinate_count: usize,
    coordinates: Vec<ScopeCoordinate>,
}

#[derive(Deserialize)]
struct ScopeCoordinate {
    identity: Vec<String>,
    original: ScopeOriginal,
}

#[derive(Deserialize)]
struct ScopeOriginal {
    asset: String,
    market: String,
    venue: String,
    symbol: String,
    timeframe: String,
    trading_date: String,
    store_ref: String,
}

struct Args {
    data_root: PathBuf,
    scope: PathBuf,
    max_scope_bytes: usize,
    caps: Caps,
}

fn invalid(detail: impl Into<String>) -> StoreError {
    StoreError::new(ErrorKind::InvalidFormat, detail)
}

fn parse_usize(values: &BTreeMap<String, String>, key: &str) -> Result<usize, StoreError> {
    values
        .get(key)
        .ok_or_else(|| invalid(format!("missing --{key}")))?
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid(format!("invalid --{key}")))
}

fn parse(raw: impl IntoIterator<Item = String>) -> Result<Args, StoreError> {
    let mut raw = raw.into_iter();
    let mut values = BTreeMap::new();
    while let Some(flag) = raw.next() {
        let key = flag
            .strip_prefix("--")
            .filter(|key| !key.is_empty())
            .ok_or_else(|| invalid(format!("invalid argument {flag}")))?;
        let value = raw
            .next()
            .ok_or_else(|| invalid(format!("missing value for {flag}")))?;
        if values.insert(key.to_owned(), value).is_some() {
            return Err(invalid(format!("duplicate --{key}")));
        }
    }
    let exact = [
        "data-root",
        "scope",
        "max-scope-bytes",
        "max-input-bytes",
        "max-series",
        "max-date-entries",
        "max-coordinate-bytes",
    ];
    if values.len() != exact.len() || values.keys().any(|key| !exact.contains(&key.as_str())) {
        return Err(invalid("logical reader argument set"));
    }
    let defaults = Caps::default();
    let mut caps = defaults.clone();
    caps.max_input_bytes = parse_usize(&values, "max-input-bytes")?;
    caps.max_series = parse_usize(&values, "max-series")?;
    caps.max_date_entries = parse_usize(&values, "max-date-entries")?;
    caps.max_coordinate_bytes = parse_usize(&values, "max-coordinate-bytes")?;
    if caps.max_input_bytes > defaults.max_input_bytes
        || caps.max_series > defaults.max_series
        || caps.max_date_entries > defaults.max_date_entries
        || caps.max_coordinate_bytes > defaults.max_coordinate_bytes
    {
        return Err(invalid("logical reader may lower but not raise caps"));
    }
    let max_scope_bytes = parse_usize(&values, "max-scope-bytes")?;
    if max_scope_bytes > 1_048_576 {
        return Err(invalid("scope cap exceeds 1 MiB"));
    }
    let data_root = PathBuf::from(values.get("data-root").unwrap());
    let scope = PathBuf::from(values.get("scope").unwrap());
    if !data_root.is_absolute() || !scope.is_absolute() {
        return Err(invalid("data-root and scope must be absolute"));
    }
    Ok(Args {
        data_root,
        scope,
        max_scope_bytes,
        caps,
    })
}

fn resolver() -> IdentityResolver {
    Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref)
}

fn read_scope(path: &Path, max_bytes: usize, caps: &Caps) -> Result<Scope, StoreError> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| StoreError::storage("scope metadata", error))?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return Err(invalid("scope must be a regular non-symlink file"));
    }
    if metadata.len() > max_bytes as u64 {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "scope byte cap",
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize + 1);
    File::open(path)
        .map_err(|error| StoreError::storage("scope open", error))?
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| StoreError::storage("scope read", error))?;
    if bytes.len() > max_bytes {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "scope grew beyond cap",
        ));
    }
    let scope: Scope = serde_json::from_slice(&bytes).map_err(|error| invalid(error.to_string()))?;
    if scope.coordinate_count != scope.coordinates.len()
        || scope.coordinate_count > caps.max_date_entries
    {
        return Err(invalid("scope coordinate count"));
    }
    Ok(scope)
}

fn execute(args: Args) -> Result<(), StoreError> {
    let scope = read_scope(&args.scope, args.max_scope_bytes, &args.caps)?;
    let mut selected = BTreeMap::<String, BTreeSet<String>>::new();
    for coordinate in scope.coordinates {
        let original = coordinate.original;
        let expected = [
            original.asset.as_str(),
            original.market.as_str(),
            original.venue.as_str(),
            original.symbol.as_str(),
            original.timeframe.as_str(),
            original.trading_date.as_str(),
        ];
        if coordinate.identity.len() != expected.len()
            || coordinate
                .identity
                .iter()
                .map(String::as_str)
                .ne(expected)
        {
            return Err(invalid("scope identity/original mismatch"));
        }
        let dates = selected.entry(original.store_ref).or_default();
        if !dates.insert(original.trading_date) {
            return Err(invalid("duplicate scope coordinate"));
        }
    }
    if selected.len() > args.caps.max_series {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "scope series cap",
        ));
    }
    let requested_store_refs = selected.keys().cloned().collect::<BTreeSet<_>>();
    let stdout = std::io::stdout();
    let mut output = BufWriter::new(stdout.lock());
    let mut emitted = 0usize;
    let summary = migration::read_selected_logical_coordinates(
        &args.data_root,
        &requested_store_refs,
        &args.caps,
        resolver(),
        |series| {
            let record = json!({
                "record_type":"series",
                "requested_dates":selected[&series.store_ref],
                "series":series,
            });
            serde_json::to_writer(&mut output, &record)
                .map_err(|error| StoreError::storage("logical reader stdout", std::io::Error::other(error)))?;
            output
                .write_all(b"\n")
                .map_err(|error| StoreError::storage("logical reader stdout", error))?;
            emitted += 1;
            Ok(())
        },
    )?;
    serde_json::to_writer(
        &mut output,
        &json!({
            "record_type":"summary",
            "scope_coordinate_count":scope.coordinate_count,
            "scope_series_count":selected.len(),
            "emitted_series":emitted,
            "snapshot":summary,
        }),
    )
    .map_err(|error| {
        StoreError::storage("logical reader stdout", std::io::Error::other(error))
    })?;
    output
        .write_all(b"\n")
        .and_then(|_| output.flush())
        .map_err(|error| StoreError::storage("logical reader stdout", error))?;
    Ok(())
}

pub fn run(raw: impl IntoIterator<Item = String>) -> i32 {
    match parse(raw).and_then(execute) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{}", json!({"status":"rejected","error":error.to_string()}));
            match error.kind {
                ErrorKind::StorageUnavailable
                | ErrorKind::OwnerBusy
                | ErrorKind::GenerationBusy => 3,
                _ => 2,
            }
        }
    }
}
