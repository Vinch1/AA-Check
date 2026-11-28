//! Glue from the front door to `domain-rs`: Spring Security, JPA persistence and JSON binding
//! are framework concerns, so they live here. The tangled `expense/` + `travel/` rules run in
//! `domain-rs` against a scenario built from the same database rows the original would read.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::SecondsFormat;
use rand::Rng;
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

static POOL: OnceLock<Result<PgPool, String>> = OnceLock::new();

type EditRow = (i64, i64, i64, i64, String, String, String, bool);

fn pool() -> Result<&'static PgPool, String> {
    POOL.get_or_init(|| {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://aacheck_rusttest:aacheck123@localhost:55432/aacheck_rusttest".to_owned()
        });
        PgPoolOptions::new()
            .max_connections(5)
            .connect_lazy(&url)
            .map_err(|error| error.to_string())
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// The original's failed `expenses` INSERT consumes one identity value before colliding with the
/// seeded row. The duplicate-key 500 is byte-for-byte, so the sequence side effect must match too.
pub async fn consume_expense_sequence() -> Result<(), ()> {
    let connection = pool().map_err(|_| ())?;
    sqlx::query_scalar::<_, i64>("SELECT nextval('expenses_id_seq')")
        .fetch_one(connection)
        .await
        .map(|_| ())
        .map_err(|_| ())
}

fn jwt_secret() -> String {
    std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "change-me-in-production-0123456789abcdef0123456789abcdef".to_owned())
}

const CODE_CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn used_codes(state: &Value) -> HashSet<String> {
    state
        .get("travels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("inviteCode").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

fn fresh_code(state: &Value) -> String {
    let mut used = used_codes(state);
    let mut rng = rand::rng();
    loop {
        let code: String = (0..6)
            .map(|_| CODE_CHARS[rng.random_range(0..CODE_CHARS.len())] as char)
            .collect();
        if used.insert(code.clone()) {
            return code;
        }
    }
}

fn materialize(value: &mut Value, now: &str, code: &str) {
    match value {
        Value::String(text) => {
            if text == "<now>" {
                *text = now.to_owned();
            } else if text == "CODE-GEN" {
                *text = code.to_owned();
            }
        }
        Value::Array(items) => {
            for item in items {
                materialize(item, now, code);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                materialize(item, now, code);
            }
        }
        _ => {}
    }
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
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn authorized_user(req: &Request) -> Option<i64> {
    let header = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = header.strip_prefix("Bearer ")?;
    security_rs::port::parse_token_user_id(token.trim().to_owned(), jwt_secret(), 30)
        .ok()
        .flatten()
}

async fn body_of(req: Request) -> Value {
    let (_, body) = req.into_parts();
    match to_bytes(body, usize::MAX).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}

/// The scenario state mirrors the eight tables the original repositories read. Timestamps are
/// formatted the way Spring's Jackson writes `Instant`; the port never sees a raw `Instant`.
async fn load_state(connection: &PgPool) -> Result<Value, ()> {
    type TravelRows = Vec<(
        i64,
        String,
        Option<String>,
        String,
        String,
        i64,
        Option<String>,
        Option<String>,
    )>;
    let travels: TravelRows = sqlx::query_as(
        r#"SELECT id, name, note, invite_code, status, creator_id,
                  to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
                  to_char(ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
           FROM travels ORDER BY id"#,
    )
    .fetch_all(connection)
    .await
    .map_err(|_| ())?;

    let members: Vec<(i64, i64, i64)> =
        sqlx::query_as("SELECT id, travel_id, user_id FROM travel_members ORDER BY id")
            .fetch_all(connection)
            .await
            .map_err(|_| ())?;

    let users: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, nickname, avatar_url FROM users ORDER BY id")
            .fetch_all(connection)
            .await
            .map_err(|_| ())?;

    type ExpenseRows = Vec<(
        i64,
        i64,
        i64,
        i64,
        i64,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    )>;
    let expenses: ExpenseRows = sqlx::query_as(
        r#"SELECT id, travel_id, author_id, payer_id, amount_cents, category, note,
                  to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
                  to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
                  baseline_json
           FROM expenses ORDER BY id"#,
    )
    .fetch_all(connection)
    .await
    .map_err(|_| ())?;

    let shares: Vec<(i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT id, expense_id, user_id, share_cents FROM expense_shares ORDER BY id",
    )
    .fetch_all(connection)
    .await
    .map_err(|_| ())?;

    let images: Vec<(i64, i64, String, i32)> =
        sqlx::query_as("SELECT id, expense_id, url, sort_order FROM expense_images ORDER BY id")
            .fetch_all(connection)
            .await
            .map_err(|_| ())?;

    let edits: Vec<EditRow> = sqlx::query_as(
        r#"SELECT id, expense_id, travel_id, editor_id, before_json, after_json, status,
                  (resolved_at IS NOT NULL)
           FROM expense_edits ORDER BY id"#,
    )
    .fetch_all(connection)
    .await
    .map_err(|_| ())?;

    Ok(json!({
        "travels": travels.iter().map(|t| json!({
            "id": t.0, "name": t.1, "note": t.2, "inviteCode": t.3, "status": t.4,
            "creatorId": t.5, "createdAt": t.6, "endedAt": t.7,
        })).collect::<Vec<_>>(),
        "members": members.iter().map(|m| json!({
            "id": m.0, "travelId": m.1, "userId": m.2,
        })).collect::<Vec<_>>(),
        "users": users.iter().map(|u| json!({
            "id": u.0, "nickname": u.1, "avatarUrl": u.2,
        })).collect::<Vec<_>>(),
        "expenses": expenses.iter().map(|e| json!({
            "id": e.0, "travelId": e.1, "authorId": e.2, "payerId": e.3,
            "amountCents": e.4, "category": e.5, "note": e.6,
            "createdAt": e.7, "updatedAt": e.8, "baselineJson": e.9,
        })).collect::<Vec<_>>(),
        "shares": shares.iter().map(|s| json!({
            "id": s.0, "expenseId": s.1, "userId": s.2, "shareCents": s.3,
        })).collect::<Vec<_>>(),
        "images": images.iter().map(|i| json!({
            "id": i.0, "expenseId": i.1, "url": i.2, "sortOrder": i.3,
        })).collect::<Vec<_>>(),
        "edits": edits.iter().map(|e| json!({
            "id": e.0, "expenseId": e.1, "travelId": e.2, "editorId": e.3,
            "beforeJson": e.4, "afterJson": e.5, "status": e.6, "resolved": e.7,
        })).collect::<Vec<_>>(),
    }))
}

fn state_rows(state: &Value, key: &str) -> HashMap<i64, Value> {
    state
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    row.get("id")
                        .and_then(Value::as_i64)
                        .map(|id| (id, row.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn field_str(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn field_opt(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn field_int(row: &Value, key: &str) -> i64 {
    row.get(key).and_then(Value::as_i64).unwrap_or_default()
}

async fn delete_ids(
    connection: &mut sqlx::PgConnection,
    table: &str,
    ids: &[i64],
) -> Result<(), sqlx::Error> {
    if ids.is_empty() {
        return Ok(());
    }
    sqlx::query(&format!("DELETE FROM {table} WHERE id = ANY($1)"))
        .bind(ids)
        .execute(connection)
        .await?;
    Ok(())
}

async fn sync_travels(
    connection: &mut sqlx::PgConnection,
    before: &Value,
    after: &Value,
) -> Result<(), sqlx::Error> {
    let (old, new) = (state_rows(before, "travels"), state_rows(after, "travels"));
    let removed: Vec<i64> = old
        .keys()
        .filter(|id| !new.contains_key(*id))
        .copied()
        .collect();
    delete_ids(connection, "travels", &removed).await?;
    for (id, row) in &new {
        let (name, note) = (field_str(row, "name"), field_opt(row, "note"));
        let (code, status) = (field_str(row, "inviteCode"), field_str(row, "status"));
        let (creator, created, ended) = (
            field_int(row, "creatorId"),
            field_opt(row, "createdAt"),
            field_opt(row, "endedAt"),
        );
        match old.get(id) {
            None => {
                sqlx::query("INSERT INTO travels (id, name, note, invite_code, status, creator_id, created_at, ended_at) VALUES ($1, $2, $3, $4, $5, $6, $7::timestamptz, $8::timestamptz)")
                    .bind(id).bind(&name).bind(&note).bind(&code).bind(&status)
                    .bind(creator).bind(&created).bind(&ended)
                    .execute(&mut *connection).await?;
            }
            Some(previous) if previous != row => {
                sqlx::query("UPDATE travels SET name=$2, note=$3, invite_code=$4, status=$5, creator_id=$6, created_at=$7::timestamptz, ended_at=$8::timestamptz WHERE id=$1")
                    .bind(id).bind(&name).bind(&note).bind(&code).bind(&status)
                    .bind(creator).bind(&created).bind(&ended)
                    .execute(&mut *connection).await?;
            }
            _ => {}
        }
    }
    Ok(())
}

async fn sync_members(
    connection: &mut sqlx::PgConnection,
    before: &Value,
    after: &Value,
) -> Result<(), sqlx::Error> {
    let (old, new) = (state_rows(before, "members"), state_rows(after, "members"));
    let removed: Vec<i64> = old
        .keys()
        .filter(|id| !new.contains_key(*id))
        .copied()
        .collect();
    delete_ids(connection, "travel_members", &removed).await?;
    for (id, row) in &new {
        let (travel, user) = (field_int(row, "travelId"), field_int(row, "userId"));
        match old.get(id) {
            None => {
                sqlx::query("INSERT INTO travel_members (id, travel_id, user_id, joined_at) VALUES ($1, $2, $3, now())")
                    .bind(id).bind(travel).bind(user)
                    .execute(&mut *connection).await?;
            }
            Some(previous) if previous != row => {
                sqlx::query("UPDATE travel_members SET travel_id=$2, user_id=$3 WHERE id=$1")
                    .bind(id)
                    .bind(travel)
                    .bind(user)
                    .execute(&mut *connection)
                    .await?;
            }
            _ => {}
        }
    }
    Ok(())
}

async fn sync_expenses(
    connection: &mut sqlx::PgConnection,
    before: &Value,
    after: &Value,
) -> Result<(), sqlx::Error> {
    let (old, new) = (
        state_rows(before, "expenses"),
        state_rows(after, "expenses"),
    );
    let removed: Vec<i64> = old
        .keys()
        .filter(|id| !new.contains_key(*id))
        .copied()
        .collect();
    delete_ids(connection, "expenses", &removed).await?;
    for (id, row) in &new {
        let (travel, author, payer, amount) = (
            field_int(row, "travelId"),
            field_int(row, "authorId"),
            field_int(row, "payerId"),
            field_int(row, "amountCents"),
        );
        let (category, note, baseline) = (
            field_str(row, "category"),
            field_opt(row, "note"),
            field_str(row, "baselineJson"),
        );
        let (created, updated) = (field_opt(row, "createdAt"), field_opt(row, "updatedAt"));
        match old.get(id) {
            None => {
                sqlx::query("INSERT INTO expenses (id, travel_id, author_id, payer_id, amount_cents, category, note, baseline_json, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9::timestamptz,$10::timestamptz)")
                    .bind(id).bind(travel).bind(author).bind(payer).bind(amount)
                    .bind(&category).bind(&note).bind(&baseline).bind(&created).bind(&updated)
                    .execute(&mut *connection).await?;
            }
            Some(previous) if previous != row => {
                sqlx::query("UPDATE expenses SET travel_id=$2, author_id=$3, payer_id=$4, amount_cents=$5, category=$6, note=$7, baseline_json=$8, created_at=$9::timestamptz, updated_at=$10::timestamptz WHERE id=$1")
                    .bind(id).bind(travel).bind(author).bind(payer).bind(amount)
                    .bind(&category).bind(&note).bind(&baseline).bind(&created).bind(&updated)
                    .execute(&mut *connection).await?;
            }
            _ => {}
        }
    }
    Ok(())
}

async fn sync_shares(
    connection: &mut sqlx::PgConnection,
    before: &Value,
    after: &Value,
) -> Result<(), sqlx::Error> {
    let (old, new) = (state_rows(before, "shares"), state_rows(after, "shares"));
    let removed: Vec<i64> = old
        .keys()
        .filter(|id| !new.contains_key(*id))
        .copied()
        .collect();
    delete_ids(connection, "expense_shares", &removed).await?;
    for (id, row) in &new {
        let (expense, user, cents) = (
            field_int(row, "expenseId"),
            field_int(row, "userId"),
            field_int(row, "shareCents"),
        );
        match old.get(id) {
            None => {
                sqlx::query("INSERT INTO expense_shares (id, expense_id, user_id, share_cents) VALUES ($1,$2,$3,$4)")
                    .bind(id).bind(expense).bind(user).bind(cents)
                    .execute(&mut *connection).await?;
            }
            Some(previous) if previous != row => {
                sqlx::query("UPDATE expense_shares SET expense_id=$2, user_id=$3, share_cents=$4 WHERE id=$1")
                    .bind(id).bind(expense).bind(user).bind(cents)
                    .execute(&mut *connection).await?;
            }
            _ => {}
        }
    }
    Ok(())
}

async fn sync_images(
    connection: &mut sqlx::PgConnection,
    before: &Value,
    after: &Value,
) -> Result<(), sqlx::Error> {
    let (old, new) = (state_rows(before, "images"), state_rows(after, "images"));
    let removed: Vec<i64> = old
        .keys()
        .filter(|id| !new.contains_key(*id))
        .copied()
        .collect();
    delete_ids(connection, "expense_images", &removed).await?;
    for (id, row) in &new {
        let (expense, url, order) = (
            field_int(row, "expenseId"),
            field_str(row, "url"),
            field_int(row, "sortOrder"),
        );
        match old.get(id) {
            None => {
                sqlx::query("INSERT INTO expense_images (id, expense_id, url, sort_order) VALUES ($1,$2,$3,$4)")
                    .bind(id).bind(expense).bind(&url).bind(order)
                    .execute(&mut *connection).await?;
            }
            Some(previous) if previous != row => {
                sqlx::query(
                    "UPDATE expense_images SET expense_id=$2, url=$3, sort_order=$4 WHERE id=$1",
                )
                .bind(id)
                .bind(expense)
                .bind(&url)
                .bind(order)
                .execute(&mut *connection)
                .await?;
            }
            _ => {}
        }
    }
    Ok(())
}

async fn sync_edits(
    connection: &mut sqlx::PgConnection,
    before: &Value,
    after: &Value,
) -> Result<(), sqlx::Error> {
    let (old, new) = (state_rows(before, "edits"), state_rows(after, "edits"));
    let removed: Vec<i64> = old
        .keys()
        .filter(|id| !new.contains_key(*id))
        .copied()
        .collect();
    delete_ids(connection, "expense_edits", &removed).await?;
    for (id, row) in &new {
        let (expense, travel, editor) = (
            field_int(row, "expenseId"),
            field_int(row, "travelId"),
            field_int(row, "editorId"),
        );
        let (before_json, after_json, status) = (
            field_str(row, "beforeJson"),
            field_str(row, "afterJson"),
            field_str(row, "status"),
        );
        let resolved = row
            .get("resolved")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match old.get(id) {
            None => {
                sqlx::query("INSERT INTO expense_edits (id, expense_id, travel_id, editor_id, before_json, after_json, status, created_at, resolved_at) VALUES ($1,$2,$3,$4,$5,$6,$7,now(), CASE WHEN $8 THEN now() ELSE NULL END)")
                    .bind(id).bind(expense).bind(travel).bind(editor)
                    .bind(&before_json).bind(&after_json).bind(&status).bind(resolved)
                    .execute(&mut *connection).await?;
            }
            Some(previous) if previous != row => {
                sqlx::query("UPDATE expense_edits SET expense_id=$2, travel_id=$3, editor_id=$4, before_json=$5, after_json=$6, status=$7, resolved_at=CASE WHEN $8 THEN COALESCE(resolved_at, now()) ELSE NULL END WHERE id=$1")
                    .bind(id).bind(expense).bind(travel).bind(editor)
                    .bind(&before_json).bind(&after_json).bind(&status).bind(resolved)
                    .execute(&mut *connection).await?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Writes the port's post-action state back to the database. The port returns a full snapshot
/// of all eight tables; every row absent from `after` is deleted, every changed row is updated,
/// and every new row is inserted with its projected id. The wired mutating routes only delete
/// and update rows, so identity sequences are never touched here.
async fn apply_state(pool: &PgPool, before: &Value, after: &Value) -> Result<(), ()> {
    let mut transaction = pool.begin().await.map_err(|_| ())?;
    sync_travels(&mut transaction, before, after)
        .await
        .map_err(|_| ())?;
    sync_members(&mut transaction, before, after)
        .await
        .map_err(|_| ())?;
    sync_expenses(&mut transaction, before, after)
        .await
        .map_err(|_| ())?;
    sync_shares(&mut transaction, before, after)
        .await
        .map_err(|_| ())?;
    sync_images(&mut transaction, before, after)
        .await
        .map_err(|_| ())?;
    sync_edits(&mut transaction, before, after)
        .await
        .map_err(|_| ())?;
    transaction.commit().await.map_err(|_| ())
}

fn outcome(output: &Value) -> Response {
    if let Some(result) = output.get("result") {
        return answer(StatusCode::OK, result.to_string(), true);
    }
    match output.get("error").and_then(Value::as_str) {
        Some("ApiException") => {
            let code = output
                .get("status")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok())
                .and_then(|value| StatusCode::from_u16(value).ok())
                .unwrap_or(StatusCode::BAD_REQUEST);
            let message = output
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            answer(code, json!({ "message": message }).to_string(), true)
        }
        _ => answer(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "message": "服务器内部错误" }).to_string(),
            true,
        ),
    }
}

/// `route` is the parameterized route template; `params` carries the raw path variables.
pub async fn handle(route: &str, params: HashMap<String, String>, req: Request) -> Response {
    let id = |name: &str| {
        params
            .get(name)
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or_default()
    };
    let Some(user_id) = authorized_user(&req) else {
        return answer(StatusCode::UNAUTHORIZED, String::new(), false);
    };
    let (action, travel_id, expense_id) = match route {
        "GET /api/travels" => ("travel.list", 0, 0),
        "GET /api/travels/{id}" => ("travel.detail", id("id"), 0),
        "GET /api/travels/{travelId}/expenses" => ("expense.list", id("travelId"), 0),
        "GET /api/travels/{travelId}/approvals" => ("expense.approvals", id("travelId"), 0),
        "GET /api/travels/{travelId}/settlement" => ("settlement.get", id("travelId"), 0),
        "GET /api/expenses/{id}" => ("expense.detail", 0, id("id")),
        "POST /api/travels" => ("travel.create", 0, 0),
        "POST /api/travels/join" => ("travel.join", 0, 0),
        "POST /api/travels/{travelId}/expenses" => ("expense.create", id("travelId"), 0),
        "PATCH /api/travels/{id}" => ("travel.update", id("id"), 0),
        "POST /api/travels/{id}/invite-code/regenerate" => ("travel.regenerate", id("id"), 0),
        "POST /api/travels/{id}/end" => ("travel.end", id("id"), 0),
        "PATCH /api/expenses/{id}" => ("expense.update", 0, id("id")),
        "DELETE /api/travels/{id}" => ("travel.delete", id("id"), 0),
        "DELETE /api/expenses/{id}" => ("expense.delete", 0, id("id")),
        "POST /api/expenses/{id}/approve" => ("expense.approve", 0, id("id")),
        "POST /api/expenses/{id}/disagree" => ("expense.dispute", 0, id("id")),
        "POST /api/expenses/{id}/withdraw" => ("expense.withdraw", 0, id("id")),
        _ => {
            return answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "message": "服务器内部错误" }).to_string(),
                true,
            );
        }
    };
    let body = body_of(req).await;
    let connection = match pool() {
        Ok(connection) => connection,
        Err(_) => {
            return answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "message": "服务器内部错误" }).to_string(),
                true,
            );
        }
    };
    let state = match load_state(connection).await {
        Ok(state) => state,
        Err(_) => {
            return answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "message": "服务器内部错误" }).to_string(),
                true,
            );
        }
    };
    let mutating = matches!(
        action,
        "travel.create"
            | "travel.join"
            | "travel.update"
            | "travel.regenerate"
            | "travel.end"
            | "travel.delete"
            | "expense.create"
            | "expense.update"
            | "expense.withdraw"
            | "expense.delete"
            | "expense.approve"
            | "expense.dispute"
    );
    let generated = matches!(
        action,
        "travel.create"
            | "travel.join"
            | "travel.regenerate"
            | "travel.end"
            | "expense.create"
            | "expense.update"
            | "expense.withdraw"
    );
    let scenario =
        domain_rs::port::http_scenario(action, user_id, travel_id, expense_id, body, state.clone());
    let mut output: Value = match domain_rs::port::run_domain(scenario) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    if generated {
        let now = chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Nanos, true);
        let code = fresh_code(&state);
        materialize(&mut output, &now, &code);
    }
    if mutating && output.get("result").is_some() {
        let Some(after) = output.get("state") else {
            return answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "message": "服务器内部错误" }).to_string(),
                true,
            );
        };
        if apply_state(connection, &state, after).await.is_err() {
            return answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "message": "服务器内部错误" }).to_string(),
                true,
            );
        }
    }
    outcome(&output)
}
