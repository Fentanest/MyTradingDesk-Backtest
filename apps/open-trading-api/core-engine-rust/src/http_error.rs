//! Track 12 HTTP non-2xx envelope boundary.
//!
//! Successful and in-band domain payloads are never rewritten. LS-origin 502
//! bodies under `/api/ls/*` remain byte-identical broker-delivery evidence;
//! exempting the whole LS route family was rejected because local 400/422/503
//! failures still belong to this service's transport contract.

use axum::{
    body::{to_bytes, Body},
    extract::Request,
    http::{header, StatusCode},
    middleware::Next,
    response::Response,
};
use serde_json::{json, Value};

fn error_code(status: StatusCode) -> &'static str {
    match status.as_u16() {
        400 => "invalid_request",
        401 => "unauthorized",
        403 => "forbidden",
        404 => "not_found",
        405 => "method_not_allowed",
        409 => "conflict",
        422 => "validation_error",
        429 => "rate_limited",
        500 => "internal_error",
        502 => "upstream_error",
        503 => "service_unavailable",
        504 => "upstream_timeout",
        _ => "http_error",
    }
}

fn message_from_details(details: &Value, status: StatusCode) -> String {
    if let Some(message) = details
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return message.to_string();
    }
    if let Some(payload) = details.as_object() {
        for key in ["message", "detail", "error"] {
            if let Some(message) = payload
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                return message.to_string();
            }
        }
    }
    if status == StatusCode::UNPROCESSABLE_ENTITY {
        return "request validation failed".to_string();
    }
    status
        .canonical_reason()
        .unwrap_or("HTTP error")
        .to_string()
}

fn normalize_error_payload(status: StatusCode, body: &[u8]) -> Vec<u8> {
    let details = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).trim().to_string()))
    };
    if details.as_object().is_some_and(|payload| {
        payload.get("code").and_then(Value::as_str).is_some()
            && payload.get("message").and_then(Value::as_str).is_some()
            && payload.contains_key("details")
    }) {
        return body.to_vec();
    }
    serde_json::to_vec(&json!({
        "code": error_code(status),
        "message": message_from_details(&details, status),
        "details": details,
    }))
    .expect("HTTP error envelope is serializable")
}

pub(crate) async fn normalize_http_errors(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let response = next.run(request).await;
    let status = response.status();
    if !status.is_client_error() && !status.is_server_error() {
        return response;
    }
    if status == StatusCode::BAD_GATEWAY && path.starts_with("/api/ls/") {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let raw = to_bytes(body, 1024 * 1024).await.unwrap_or_default();
    let normalized = normalize_error_payload(status, &raw);
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json; charset=utf-8"),
    );
    Response::from_parts(parts, Body::from(normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn representative_error_fixtures_use_stable_codes_and_messages() {
        for (status, code) in [
            (StatusCode::BAD_REQUEST, "invalid_request"),
            (StatusCode::NOT_FOUND, "not_found"),
            (StatusCode::CONFLICT, "conflict"),
            (StatusCode::UNPROCESSABLE_ENTITY, "validation_error"),
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        ] {
            let raw = br#"{"detail":"fixture message"}"#;
            let payload: Value =
                serde_json::from_slice(&normalize_error_payload(status, raw)).unwrap();
            assert_eq!(payload["code"], code);
            assert_eq!(payload["message"], "fixture message");
            assert_eq!(payload["details"]["detail"], "fixture message");
        }
    }
}
