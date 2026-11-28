//! `/ws` handshake and live subscription fan-out. The token rules come from the original
//! `WebSocketConfig`; message handling runs through `ws-rs::port::run_ws` so the live hub uses the
//! same projected rules the 23-case unit corpus proves.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequest, Request};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use tokio::sync::mpsc;

struct LiveSession {
    user_id: i64,
    travels: Vec<i64>,
    attributes: BTreeMap<String, String>,
    tx: mpsc::UnboundedSender<String>,
}

struct Hub {
    next_id: i64,
    sessions: BTreeMap<i64, LiveSession>,
}

static HUB: OnceLock<Mutex<Hub>> = OnceLock::new();

fn hub() -> &'static Mutex<Hub> {
    HUB.get_or_init(|| {
        Mutex::new(Hub {
            next_id: 1,
            sessions: BTreeMap::new(),
        })
    })
}

fn lock_hub() -> MutexGuard<'static, Hub> {
    hub().lock().unwrap_or_else(|error| error.into_inner())
}

fn jwt_secret() -> String {
    std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "change-me-in-production-0123456789abcdef0123456789abcdef".to_owned())
}

fn token_from(parts: &Parts) -> Option<String> {
    if let Some(query) = parts.uri.query() {
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            if key == "token" {
                return Some(value.to_owned());
            }
        }
    }
    let header = parts.headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    header
        .strip_prefix("Bearer ")
        .map(str::trim)
        .map(str::to_owned)
}

fn parse_user(token: &str) -> Option<i64> {
    security_rs::port::parse_token_user_id(token.to_owned(), jwt_secret(), 30)
        .ok()
        .flatten()
}

fn scenario_sessions(with_payload: Option<(i64, &str)>) -> Vec<Value> {
    let state = lock_hub();
    state
        .sessions
        .iter()
        .map(|(id, session)| {
            let mut node = json!({
                "id": id,
                "open": true,
                "userId": session.user_id,
                "travels": session.travels,
            });
            if let Some((target, payload)) = with_payload
                && target == *id
            {
                node["payload"] = json!(payload);
            }
            node
        })
        .collect()
}

fn sync_projection(output: &Value) {
    let mut state = lock_hub();
    for session in state.sessions.values_mut() {
        session.travels.clear();
    }
    if let Some(subscriptions) = output.get("subscriptions").and_then(Value::as_array) {
        for entry in subscriptions {
            let Some(travel) = entry.get("travelId").and_then(Value::as_i64) else {
                continue;
            };
            let Some(ids) = entry.get("sessions").and_then(Value::as_array) else {
                continue;
            };
            for id in ids.iter().filter_map(Value::as_i64) {
                if let Some(session) = state.sessions.get_mut(&id) {
                    session.travels.push(travel);
                }
            }
        }
    }
    if let Some(attributes) = output.get("attributes").and_then(Value::as_array) {
        for entry in attributes {
            let Some(id) = entry.get("session").and_then(Value::as_i64) else {
                continue;
            };
            let Some(rows) = entry.get("entries").and_then(Value::as_array) else {
                continue;
            };
            if let Some(session) = state.sessions.get_mut(&id) {
                session.attributes = rows
                    .iter()
                    .filter_map(|row| {
                        let pair = row.as_array()?;
                        Some((
                            pair.first()?.as_str()?.to_owned(),
                            pair.get(1)?.as_str()?.to_owned(),
                        ))
                    })
                    .collect();
            }
        }
    }
}

fn apply_message(id: i64, payload: &str) {
    let scenario = json!({
        "action": "message",
        "sessions": scenario_sessions(Some((id, payload))),
    });
    if let Ok(output) = ws_rs::port::run_ws(scenario.to_string())
        && let Ok(value) = serde_json::from_str::<Value>(&output)
    {
        sync_projection(&value);
    }
}

fn remove_session(id: i64) {
    let scenario = {
        let state = lock_hub();
        json!({
            "action": "drop",
            "sessions": state.sessions.get(&id).map(|session| json!([{
                "id": id,
                "open": true,
                "userId": session.user_id,
                "travels": session.travels,
            }])).unwrap_or_default(),
        })
    };
    if let Ok(output) = ws_rs::port::run_ws(scenario.to_string())
        && let Ok(value) = serde_json::from_str::<Value>(&output)
    {
        sync_projection(&value);
    }
    lock_hub().sessions.remove(&id);
}

/// Push a projected `WsEvent` to every open subscriber of `travel_id`.
#[expect(
    dead_code,
    reason = "live fan-out is ready for the lift; no HTTP case exercises it"
)]
pub fn push(travel_id: i64, event: Value) {
    let scenario = json!({
        "action": "push",
        "travelId": travel_id,
        "sessions": scenario_sessions(None),
        "event": event,
    });
    let Ok(output) = ws_rs::port::run_ws(scenario.to_string()) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(&output) else {
        return;
    };
    sync_projection(&value);
    let senders: BTreeMap<i64, mpsc::UnboundedSender<String>> = lock_hub()
        .sessions
        .iter()
        .map(|(id, session)| (*id, session.tx.clone()))
        .collect();
    if let Some(messages) = value.get("messages").and_then(Value::as_array) {
        for message in messages {
            let Some(id) = message.get("session").and_then(Value::as_i64) else {
                continue;
            };
            let Some(payload) = message.get("payload").and_then(Value::as_str) else {
                continue;
            };
            if let Some(sender) = senders.get(&id) {
                let _ = sender.send(payload.to_owned());
            }
        }
    }
}

async fn live_socket(mut socket: WebSocket, id: i64, user_id: i64) {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    {
        let mut state = lock_hub();
        let attributes = BTreeMap::from([("userId".to_owned(), user_id.to_string())]);
        state.sessions.insert(
            id,
            LiveSession {
                user_id,
                travels: Vec::new(),
                attributes,
                tx,
            },
        );
    }
    loop {
        tokio::select! {
            Some(payload) = rx.recv() => {
                if socket.send(Message::Text(payload.into())).await.is_err() {
                    break;
                }
            }
            Some(message) = socket.recv() => {
                match message {
                    Ok(Message::Text(payload)) => apply_message(id, payload.as_ref()),
                    Ok(Message::Close(_)) | Err(_) => break,
                    _ => {}
                }
            }
            else => break,
        }
    }
    remove_session(id);
}

pub async fn handle(req: Request) -> Response {
    let (parts, _) = req.into_parts();
    let Some(token) = token_from(&parts) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Some(user_id) = parse_user(&token) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Ok(upgrade) =
        WebSocketUpgrade::from_request(Request::from_parts(parts, Body::empty()), &()).await
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = {
        let mut state = lock_hub();
        state.next_id += 1;
        state.next_id
    };
    upgrade.on_upgrade(move |socket| live_socket(socket, id, user_id))
}
