//! Glue from the front door to `auth-rs`: read the request, call `auth_rs::port`,
//! answer what the original answers (status, headers that matter, body).

use std::collections::HashMap;
use std::sync::OnceLock;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

static POOL: OnceLock<Result<PgPool, String>> = OnceLock::new();

fn pool() -> Result<&'static PgPool, String> {
    POOL.get_or_init(|| {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://aacheck_rusttest:aacheck123@localhost:55432/aacheck_rusttest".to_owned()
        });
        PgPoolOptions::new()
            .max_connections(5)
            .connect_lazy(&url)
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn jwt_secret() -> String {
    std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "change-me-in-production-0123456789abcdef0123456789abcdef".to_owned())
}

fn answer(status: StatusCode, body: String) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            "cache-control",
            "no-cache, no-store, max-age=0, must-revalidate",
        )
        .header("expires", "0")
        .header("pragma", "no-cache")
        .header("x-content-type-options", "nosniff")
        .header("x-frame-options", "DENY")
        .header("x-xss-protection", "0")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn message(status: StatusCode, text: &str) -> Response {
    answer(status, json!({ "message": text }).to_string())
}

fn failure(error: String) -> Response {
    match error.strip_prefix("ApiException: ") {
        Some(text) => message(StatusCode::BAD_REQUEST, text),
        None => message(StatusCode::INTERNAL_SERVER_ERROR, "服务器内部错误"),
    }
}

fn field(body: &Value, name: &str) -> Option<String> {
    match body.get(name) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(value)) => Some(value.to_string()),
        _ => None,
    }
}

async fn body_of(req: Request) -> Value {
    let (_, body) = req.into_parts();
    match to_bytes(body, usize::MAX).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}

async fn register(route: &str, req: Request) -> Response {
    let body = body_of(req).await;
    if !body.is_object() {
        return failure("java.lang.NullPointerException: null".to_owned());
    }
    let connection = match pool() {
        Ok(connection) => connection,
        Err(_) => return failure("database unavailable".to_owned()),
    };
    let known: Vec<String> = match sqlx::query_scalar("SELECT phone FROM users")
        .fetch_all(connection)
        .await
    {
        Ok(phones) => phones,
        Err(_) => return failure("database unavailable".to_owned()),
    };
    let prepared = match auth_rs::port::prepare_registration(
        field(&body, "phone"),
        field(&body, "password"),
        field(&body, "nickname"),
        known,
    ) {
        Ok(prepared) => prepared,
        Err(error) => return failure(error),
    };
    let id: i64 = match sqlx::query_scalar(
        "INSERT INTO users (phone, password_hash, nickname, avatar_url, created_at) \
         VALUES ($1, $2, $3, NULL, now()) RETURNING id",
    )
    .bind(&prepared.phone)
    .bind(&prepared.password_hash)
    .bind(&prepared.nickname)
    .fetch_one(connection)
    .await
    {
        Ok(id) => id,
        Err(_) => return failure("database unavailable".to_owned()),
    };
    let token = match auth_rs::port::issue_token(id, &jwt_secret(), 30) {
        Ok(token) => token,
        Err(error) => return failure(error),
    };
    let user = json!({
        "id": id,
        "phone": prepared.phone,
        "nickname": prepared.nickname,
        "avatarUrl": Value::Null,
    });
    let _ = route;
    answer(
        StatusCode::OK,
        json!({ "token": token, "user": user }).to_string(),
    )
}

async fn login(req: Request) -> Response {
    let body = body_of(req).await;
    if !body.is_object() {
        return failure("java.lang.NullPointerException: null".to_owned());
    }
    let phone = match field(&body, "phone") {
        Some(phone) => auth_rs::port::normalize_phone_for_app(&phone),
        None => return failure("java.lang.NullPointerException: null".to_owned()),
    };
    let password = match field(&body, "password") {
        Some(password) => password,
        None => return failure("java.lang.NullPointerException: null".to_owned()),
    };
    let connection = match pool() {
        Ok(connection) => connection,
        Err(_) => return failure("database unavailable".to_owned()),
    };
    let row: Option<(i64, String, String, Option<String>)> = match sqlx::query_as(
        "SELECT id, password_hash, nickname, avatar_url FROM users WHERE phone = $1",
    )
    .bind(&phone)
    .fetch_optional(connection)
    .await
    {
        Ok(row) => row,
        Err(_) => return failure("database unavailable".to_owned()),
    };
    let Some((id, hash, nickname, avatar_url)) = row else {
        return failure("ApiException: 手机号或密码错误".to_owned());
    };
    if !auth_rs::port::matches_password(&password, &hash) {
        return failure("ApiException: 手机号或密码错误".to_owned());
    }
    let token = match auth_rs::port::issue_token(id, &jwt_secret(), 30) {
        Ok(token) => token,
        Err(error) => return failure(error),
    };
    let user = json!({
        "id": id,
        "phone": phone,
        "nickname": nickname,
        "avatarUrl": avatar_url,
    });
    answer(
        StatusCode::OK,
        json!({ "token": token, "user": user }).to_string(),
    )
}

/// `route` is the route as wired (`GET /users/{id}`, or `*`), `params` its path parameters.
pub async fn handle(route: &str, params: HashMap<String, String>, req: Request) -> Response {
    let _ = params;
    if route == "POST /api/auth/register" {
        register(route, req).await
    } else {
        login(req).await
    }
}
