//! Internal-only routes. Gateway owns operator authentication/challenges.
use super::*;
use axum::{
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use std::sync::Arc;
type Reply = (StatusCode, Json<Value>);

pub(crate) fn routes<S: Clone + Send + Sync + 'static>(
    state: Arc<crate::state::EngineState>,
) -> Router<S> {
    Router::new()
        .route("/internal/candles/provider-bad-rows", get(list_handler))
        .route(
            "/internal/candles/provider-bad-rows/summary",
            get(summary_handler),
        )
        .route(
            "/internal/candles/provider-bad-rows/:id",
            get(detail_handler),
        )
        .route(
            "/internal/candles/provider-bad-rows/:id/history",
            get(history_handler),
        )
        .route(
            "/internal/candles/provider-bad-rows/:id/neighbors",
            get(neighbors_handler),
        )
        .route(
            "/internal/candles/provider-bad-rows/approve",
            post(approve_handler),
        )
        .route(
            "/internal/candles/provider-bad-rows/revoke",
            post(revoke_handler),
        )
        .route(
            "/internal/candles/provider-bad-rows/refetch",
            post(refetch_handler),
        )
        .route(
            "/internal/candles/provider-bad-rows/refetch/:request_id",
            get(refetch_status_handler),
        )
        .with_state(state)
}
fn reply(result: Result<Value>) -> Reply {
    match result {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(e) => {
            // Only a real policy OFF is a 409; an unreadable target file stays a retryable 503.
            if let Some(reason) = crate::collection_targets::not_collected_reason(&e)
                .filter(|_| !crate::collection_targets::not_collected_is_unreadable(&e))
            {
                return (StatusCode::CONFLICT, Json(json!({
                    "error": {"code": "not_collected", "message": reason, "resumable": false}
                })));
            }
            let msg = e.to_string();
            let (status, code) = match msg.as_str() {
                "batch_limit"
                | "invalid_selection"
                | "invalid_mutation"
                | "batch_group_mismatch"
                | "invalid_filter"
                | "invalid_date_filter"
                | "invalid_pagination"
                | "refetch_date_unknown"
                | "duplicate_refetch_coordinate" => (StatusCode::BAD_REQUEST, msg.as_str()),
                "item_not_found" => (StatusCode::NOT_FOUND, "item_not_found"),
                "item_changed"
                | "already_resolved"
                | "refetch_busy"
                | "refetch_already_pending"
                | "collectors_paused_or_maintenance"
                | "date_unknown" => (StatusCode::CONFLICT, msg.as_str()),
                "refetch_capacity_exceeded" | "refetch_cooldown" => {
                    (StatusCode::TOO_MANY_REQUESTS, msg.as_str())
                }
                // Never leak paths or lower-level error strings to public APIs.
                _ => {
                    tracing::warn!(error = %format!("{e:#}"), "provider-bad-rows request mapped to 503");
                    (StatusCode::SERVICE_UNAVAILABLE, "badrow_state_unavailable")
                }
            };
            (
                status,
                Json(
                    json!({"error":{"code":code,"message":code,"resumable":status.is_server_error()}}),
                ),
            )
        }
    }
}
async fn blocking(f: impl FnOnce() -> Result<Value> + Send + 'static) -> Reply {
    reply(
        tokio::task::spawn_blocking(f)
            .await
            .unwrap_or_else(|_| Err(anyhow!("badrow_worker_failed"))),
    )
}
async fn list_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    Query(f): Query<Filter>,
) -> Reply {
    blocking(move || list_for_http_cached(&s.data_root, &f, Utc::now())).await
}
pub(super) async fn summary_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    Query(f): Query<Filter>,
) -> Reply {
    blocking(move || summary_for_http_cached(&s.data_root, &f, Utc::now())).await
}
fn item(root: &str, id: &str) -> Result<Item> {
    ensure!(digest(id), "item_not_found");
    load_cached_witnessed(root)?
        .items
        .get(id)
        .cloned()
        .context("item_not_found")
}
async fn detail_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    UrlPath(id): UrlPath<String>,
) -> Reply {
    blocking(move||{
        let item=item(&s.data_root,&id)?;
        Ok(json!({"item":public_item(&s.data_root,&item)?,"observation":item.observation,"conflicting_observations":item.conflicting_observations,"decision":item.decision}))
    }).await
}
async fn history_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    UrlPath(id): UrlPath<String>,
) -> Reply {
    blocking(move||{item(&s.data_root,&id)?;Ok(json!({"id":id,"events":load_cached_witnessed(&s.data_root)?.events.iter().filter(|e|e.item_id==id).cloned().collect::<Vec<_>>()}))}).await
}
async fn neighbors_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    UrlPath(id): UrlPath<String>,
) -> Reply {
    blocking(move || neighbors(&s.data_root, &item(&s.data_root, &id)?)).await
}
async fn mutate_handler(
    s: Arc<crate::state::EngineState>,
    r: Mutation,
    action: &'static str,
) -> Reply {
    blocking(move||{
        let _permit=crate::series_ledger_store::runtime_write(&s.data_root)?;
        let doc=mutate(&s.data_root,action,&r,Utc::now())?;
        Ok(json!({"status":"success","revision":doc.revision,"approval_revision":doc.approval_revision,"items":r.items.iter().filter_map(|s|doc.items.get(&s.id)).map(|i|json!({"id":i.id,"revision":i.revision,"status":i.status})).collect::<Vec<_>>()}))
    }).await
}
async fn approve_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    Json(r): Json<Mutation>,
) -> Reply {
    mutate_handler(s, r, "approve").await
}
async fn revoke_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    Json(r): Json<Mutation>,
) -> Reply {
    mutate_handler(s, r, "revoke").await
}
async fn refetch_handler(
    State(s): State<Arc<crate::state::EngineState>>,
    Json(r): Json<Mutation>,
) -> Reply {
    let state=s.clone();
    let result=blocking(move||recheck::register(&s,&r,false,Utc::now())).await;
    if result.0.is_success() {
        let ids = result.1.0["items"].as_array().into_iter().flatten()
            .filter_map(|item| item["request_id"].as_str().map(str::to_owned)).collect();
        crate::candle_ingestion::spawn_worker_for_requests(state, ids);
    }
    result
}
async fn refetch_status_handler(
    State(s):State<Arc<crate::state::EngineState>>,UrlPath(id):UrlPath<String>,
)->Reply {
    blocking(move||recheck::status(&s.data_root,&id)).await
}

#[cfg(test)]
mod pause_reply_tests {
    use super::*;
    #[test]
    fn collector_pause_refusal_keeps_domain_code() {
        let (status, Json(v)) = reply(Err(anyhow!("collectors_paused_or_maintenance")));
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(v["error"]["code"], "collectors_paused_or_maintenance");
        assert_eq!(v["error"]["resumable"], false);
    }

    #[test]
    fn collection_policy_refusal_reports_conflict_with_reason() {
        let error = crate::collection_targets::NotCollected { reason: "분봉 수집 꺼짐".into() };
        let (status, Json(v)) = reply(Err(error.into()));
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(v["error"]["code"], "not_collected");
        assert_eq!(v["error"]["message"], "분봉 수집 꺼짐");
        assert_eq!(v["error"]["resumable"], false);
    }

    #[test]
    fn unreadable_collection_target_stays_retryable_503() {
        let error = crate::collection_targets::NotCollected {
            reason: crate::collection_targets::TARGET_UNKNOWN_REASON.into(),
        };
        let (status, Json(v)) = reply(Err(error.into()));
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(v["error"]["code"], "badrow_state_unavailable");
        assert_eq!(v["error"]["resumable"], true);
    }
}
