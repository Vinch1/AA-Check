//! Glue from the front door to `image-rs`: Spring Security, multipart binding and the original
//! file location are framework concerns, so they live here; the upload rules live in `image-rs`.

use std::collections::HashMap;

use axum::extract::{FromRequest, Multipart, Request};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

fn jwt_secret() -> String {
    std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "change-me-in-production-0123456789abcdef0123456789abcdef".to_owned())
}

fn upload_dir() -> String {
    std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "./uploads".to_owned())
}

fn url_prefix() -> String {
    std::env::var("IMAGE_URL_PREFIX").unwrap_or_else(|_| "/images".to_owned())
}

fn answer(status: StatusCode, body: String, with_content_type: bool) -> Response {
    let mut builder = Response::builder()
        .status(status)
        .header(
            "cache-control",
            "no-cache, no-store, max-age=0, must-revalidate",
        )
        .header("expires", "0")
        .header("pragma", "no-cache")
        .header("x-content-type-options", "nosniff")
        .header("x-frame-options", "DENY")
        .header("x-xss-protection", "0");
    if with_content_type {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    builder
        .body(axum::body::Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn json_answer(status: StatusCode, value: serde_json::Value) -> Response {
    answer(status, value.to_string(), true)
}

fn failure(error: String) -> Response {
    match error.strip_prefix("ApiException: ") {
        Some(text) => json_answer(StatusCode::BAD_REQUEST, json!({ "message": text })),
        None => json_answer(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "message": "服务器内部错误" }),
        ),
    }
}

fn framework_error(message: &str) -> Response {
    json_answer(
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({ "message": message }),
    )
}

fn authorized(req: &Request) -> bool {
    let Some(header) = req.headers().get(header::AUTHORIZATION) else {
        return false;
    };
    let Ok(header) = header.to_str() else {
        return false;
    };
    let Some(token) = header.strip_prefix("Bearer ") else {
        return false;
    };
    matches!(
        security_rs::port::parse_token_user_id(token.trim().to_owned(), jwt_secret(), 30),
        Ok(Some(_))
    )
}

/// `route` is the route as wired (`GET /users/{id}`, or `*`), `params` its path parameters.
pub async fn handle(route: &str, params: HashMap<String, String>, req: Request) -> Response {
    let _ = (route, params);
    if !authorized(&req) {
        return answer(StatusCode::UNAUTHORIZED, String::new(), false);
    }
    let mut multipart = match Multipart::from_request(req, &()).await {
        Ok(multipart) => multipart,
        Err(_) => return framework_error("Current request is not a multipart request"),
    };

    let mut file = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => return framework_error("Required part 'file' is not present."),
        };
        if field.name() == Some("file") {
            let content_type = field.content_type().map(str::to_owned);
            let bytes = match field.bytes().await {
                Ok(bytes) => bytes.to_vec(),
                Err(_) => return framework_error("Required part 'file' is not present."),
            };
            file = Some((content_type, bytes));
        }
    }
    let Some((content_type, bytes)) = file else {
        return framework_error("Required part 'file' is not present.");
    };

    let ext = match image_rs::port::validate_upload(bytes.len() as i64, content_type.as_deref()) {
        Ok(ext) => ext,
        Err(error) => return failure(error),
    };
    match image_rs::port::store_upload(&bytes, ext, &url_prefix(), &upload_dir()) {
        Ok(url) => json_answer(StatusCode::OK, json!({ "url": url })),
        Err(error) => failure(error),
    }
}
