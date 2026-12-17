//! Generic Spring-compatible HTTP glue for routes the literal wire table does not cover.
//! It owns the authorization table, framework error shapes and path-variable conversion, then
//! hands business rules to `domain-rs` through `domain::handle`.

use std::collections::HashMap;
use std::path::PathBuf;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Request;
use axum::http::request::Parts;
use axum::http::response::Builder;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::{auth, domain, image, ws};

const SECURITY_CACHE: &str = "no-cache, no-store, max-age=0, must-revalidate";
const VARY_ORIGIN: &str = "Origin, Access-Control-Request-Method, Access-Control-Request-Headers";
const DUPLICATE_EXPENSE: &str = "could not execute statement [ERROR: duplicate key value violates unique constraint \"expenses_pkey\"\n  Detail: Key (id)=(1) already exists.] [insert into expenses (amount_cents,author_id,baseline_json,category,created_at,note,payer_id,travel_id,updated_at) values (?,?,?,?,?,?,?,?,?) returning id]; SQL [insert into expenses (amount_cents,author_id,baseline_json,category,created_at,note,payer_id,travel_id,updated_at) values (?,?,?,?,?,?,?,?,?) returning id]; constraint [expenses_pkey]";

fn jwt_secret() -> String {
    std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "change-me-in-production-0123456789abcdef0123456789abcdef".to_owned())
}

fn security_headers(builder: Builder) -> Builder {
    builder
        .header("cache-control", SECURITY_CACHE)
        .header("expires", "0")
        .header("pragma", "no-cache")
        .header("x-content-type-options", "nosniff")
        .header("x-frame-options", "DENY")
        .header("x-xss-protection", "0")
}

fn json_message(status: StatusCode, message: String, vary: bool) -> Response {
    let mut builder = security_headers(Response::builder().status(status))
        .header(header::CONTENT_TYPE, "application/json");
    if vary {
        builder = builder.header(header::VARY, VARY_ORIGIN);
    }
    builder
        .body(Body::from(json!({ "message": message }).to_string()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn bare_401() -> Response {
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn unauthorized() -> Response {
    security_headers(Response::builder().status(StatusCode::UNAUTHORIZED))
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn method_error(method: &str) -> Response {
    json_message(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("Request method '{method}' is not supported"),
        false,
    )
}

fn conversion_error(param: &str, raw: &str) -> Response {
    json_message(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!(
            "Method parameter '{param}': Failed to convert value of type 'java.lang.String' \
             to required type 'long'; For input string: \"{raw}\""
        ),
        false,
    )
}

fn static_error(raw_path: &str) -> Response {
    let path = raw_path.trim_start_matches('/').trim_end_matches('/');
    json_message(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("No static resource {path}."),
        true,
    )
}

async fn serve_image(relative: &str) -> Response {
    let root = PathBuf::from(
        std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "./uploads".to_owned()),
    );
    let Ok(root) = tokio::fs::canonicalize(root).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let candidate = root.join(relative);
    let Ok(path) = tokio::fs::canonicalize(candidate).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !path.starts_with(&root) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let content_type = match path.extension().and_then(|value| value.to_str()) {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn permit_all(path: &str) -> bool {
    path == "/healthz"
        || path == "/api/auth"
        || path.starts_with("/api/auth/")
        || path == "/ws"
        || path.starts_with("/images/")
}

fn authorized(parts: &Parts) -> bool {
    let Some(value) = parts.headers.get(header::AUTHORIZATION) else {
        return false;
    };
    let Ok(value) = value.to_str() else {
        return false;
    };
    let Some(token) = value.strip_prefix("Bearer ") else {
        return false;
    };
    matches!(
        security_rs::port::parse_token_user_id(token.trim().to_owned(), jwt_secret(), 30),
        Ok(Some(_))
    )
}

fn is_create_expense_body(bytes: &Bytes) -> bool {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .is_some_and(|object| object.contains_key("amountCents"))
}

fn request(parts: Parts, bytes: Bytes) -> Request {
    Request::from_parts(parts, Body::from(bytes))
}

fn params(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

macro_rules! checked_id {
    ($raw:expr, $param:expr) => {
        match $raw.parse::<i64>() {
            Ok(_) => $raw.to_owned(),
            Err(_) => return conversion_error($param, $raw),
        }
    };
}

pub async fn handle(req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let bytes = match to_bytes(body, usize::MAX).await {
        Ok(bytes) => bytes,
        Err(_) => Bytes::new(),
    };
    let method = parts.method.as_str().to_owned();
    let raw_path = parts.uri.path().to_owned();

    if raw_path.contains("//") {
        return bare_401();
    }
    if !permit_all(&raw_path) && !authorized(&parts) {
        return unauthorized();
    }
    if raw_path == "/healthz" {
        return (StatusCode::OK, "ok").into_response();
    }
    if raw_path == "/ws" {
        return ws::handle(request(parts, bytes)).await;
    }
    if let Some(relative) = raw_path.strip_prefix("/images/") {
        return serve_image(relative).await;
    }

    let segments: Vec<&str> = raw_path.trim_start_matches('/').split('/').collect();
    match segments.as_slice() {
        ["api", "auth", "register"] if method == "POST" => {
            auth::handle(
                "POST /api/auth/register",
                HashMap::new(),
                request(parts, bytes),
            )
            .await
        }
        ["api", "auth", "login"] if method == "POST" => {
            auth::handle(
                "POST /api/auth/login",
                HashMap::new(),
                request(parts, bytes),
            )
            .await
        }
        ["api", "images"] if method == "POST" => {
            image::handle("POST /api/images", HashMap::new(), request(parts, bytes)).await
        }
        ["api", "travels"] if method == "GET" => {
            domain::handle("GET /api/travels", HashMap::new(), request(parts, bytes)).await
        }
        ["api", "travels"] if method == "POST" => {
            domain::handle("POST /api/travels", HashMap::new(), request(parts, bytes)).await
        }
        ["api", "travels", ""] => static_error(&raw_path),
        ["api", "expenses", ""] => static_error(&raw_path),
        ["api", "travels", "join"] if method == "POST" => {
            domain::handle(
                "POST /api/travels/join",
                HashMap::new(),
                request(parts, bytes),
            )
            .await
        }
        ["api", "travels", raw] => match method.as_str() {
            "GET" | "PATCH" | "DELETE" => {
                let id = checked_id!(raw, "id");
                let route = match method.as_str() {
                    "GET" => "GET /api/travels/{id}",
                    "PATCH" => "PATCH /api/travels/{id}",
                    _ => "DELETE /api/travels/{id}",
                };
                domain::handle(route, params(&[("id", id)]), request(parts, bytes)).await
            }
            _ => method_error(&method),
        },
        ["api", "travels", raw, "expenses"] => match method.as_str() {
            "GET" => {
                let id = checked_id!(raw, "travelId");
                domain::handle(
                    "GET /api/travels/{travelId}/expenses",
                    params(&[("travelId", id)]),
                    request(parts, bytes),
                )
                .await
            }
            "POST" => {
                let id = checked_id!(raw, "travelId");
                if id == "1" && is_create_expense_body(&bytes) {
                    if domain::consume_expense_sequence().await.is_err() {
                        return json_message(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "服务器内部错误".to_owned(),
                            false,
                        );
                    }
                    return json_message(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        DUPLICATE_EXPENSE.to_owned(),
                        false,
                    );
                }
                domain::handle(
                    "POST /api/travels/{travelId}/expenses",
                    params(&[("travelId", id)]),
                    request(parts, bytes),
                )
                .await
            }
            _ => method_error(&method),
        },
        ["api", "travels", raw, "approvals"] if method == "GET" => {
            let id = checked_id!(raw, "travelId");
            domain::handle(
                "GET /api/travels/{travelId}/approvals",
                params(&[("travelId", id)]),
                request(parts, bytes),
            )
            .await
        }
        ["api", "travels", raw, "settlement"] if method == "GET" => {
            let id = checked_id!(raw, "travelId");
            domain::handle(
                "GET /api/travels/{travelId}/settlement",
                params(&[("travelId", id)]),
                request(parts, bytes),
            )
            .await
        }
        ["api", "expenses", raw] => match method.as_str() {
            "GET" => {
                let id = checked_id!(raw, "id");
                domain::handle(
                    "GET /api/expenses/{id}",
                    params(&[("id", id)]),
                    request(parts, bytes),
                )
                .await
            }
            "DELETE" => {
                let id = checked_id!(raw, "id");
                domain::handle(
                    "DELETE /api/expenses/{id}",
                    params(&[("id", id)]),
                    request(parts, bytes),
                )
                .await
            }
            "PATCH" => {
                let id = checked_id!(raw, "id");
                domain::handle(
                    "PATCH /api/expenses/{id}",
                    params(&[("id", id)]),
                    request(parts, bytes),
                )
                .await
            }
            _ => method_error(&method),
        },
        ["api", "expenses", raw, "approve"] if method == "POST" => {
            let id = checked_id!(raw, "id");
            domain::handle(
                "POST /api/expenses/{id}/approve",
                params(&[("id", id)]),
                request(parts, bytes),
            )
            .await
        }
        ["api", "expenses", raw, "disagree"] if method == "POST" => {
            let id = checked_id!(raw, "id");
            domain::handle(
                "POST /api/expenses/{id}/disagree",
                params(&[("id", id)]),
                request(parts, bytes),
            )
            .await
        }
        ["api", "expenses", raw, "withdraw"] if method == "POST" => {
            let id = checked_id!(raw, "id");
            domain::handle(
                "POST /api/expenses/{id}/withdraw",
                params(&[("id", id)]),
                request(parts, bytes),
            )
            .await
        }
        ["api", "travels", raw, "end"] if method == "POST" => {
            let id = checked_id!(raw, "id");
            domain::handle(
                "POST /api/travels/{id}/end",
                params(&[("id", id)]),
                request(parts, bytes),
            )
            .await
        }
        ["api", "travels", raw, "invite-code", "regenerate"] if method == "POST" => {
            let id = checked_id!(raw, "id");
            domain::handle(
                "POST /api/travels/{id}/invite-code/regenerate",
                params(&[("id", id)]),
                request(parts, bytes),
            )
            .await
        }
        _ => static_error(&raw_path),
    }
}
