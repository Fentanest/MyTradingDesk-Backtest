//! Shared HTTP/JSON plumbing for operator adapters (kis reimport and period reset).

use anyhow::Result;
use axum::{http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) intent_json: String,
    pub(crate) scope_ref: String,
    pub(crate) operation_digest: String,
}

pub(crate) fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    crate::backfill_util::write_atomic(path, &serde_json::to_string_pretty(value)?)
}

pub(crate) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

pub(crate) fn http_error(e: anyhow::Error) -> (StatusCode, Json<Value>) {
    (StatusCode::CONFLICT, Json(json!({"error": e.to_string()})))
}
