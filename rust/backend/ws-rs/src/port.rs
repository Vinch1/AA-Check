//! Rust port of `src/main/kotlin/com/aacheck/wsface/WsFacade.kt`.
//!
//! The facade drives the verbatim original `EventPushService` and `TravelWebSocketHandler`
//! with JDK-proxy sessions and projects their observable effects into a stable JSON shape.
//! This module reproduces that behavior on the same in-memory state: sorted messages,
//! sorted subscriptions (empty travel sets are kept) and sorted session attributes.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

const BAD: &str = r#"{"error":"bad-scenario"}"#;
const UNKNOWN: &str = r#"{"error":"unknown-action"}"#;
const ACTIONS: [&str; 6] = [
    "message",
    "close",
    "push",
    "subscribe",
    "unsubscribe",
    "drop",
];

struct Session {
    open: bool,
    fail_send: bool,
    payload: String,
    travels: Vec<i64>,
    user_id: Option<i64>,
    attributes: BTreeMap<String, String>,
}

/// Jackson's `JsonNode.asText()` for the node kinds this facade sees.
fn as_text(node: Option<&Value>) -> String {
    match node {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Null) => "null".to_owned(),
        _ => String::new(),
    }
}

/// Jackson's `JsonNode.asLong()`: missing, non-numeric and null nodes become 0.
fn as_long(node: Option<&Value>) -> i64 {
    match node {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64))
            .unwrap_or(0),
        Some(Value::String(text)) => text
            .parse::<i64>()
            .or_else(|_| text.parse::<f64>().map(|value| value as i64))
            .unwrap_or(0),
        Some(Value::Bool(flag)) => i64::from(*flag),
        _ => 0,
    }
}

/// The facade sets an optional field to `null` only for an explicit JSON null; a missing
/// field goes through `asLong()` and becomes 0.
fn event_long(event: &Value, name: &str) -> Value {
    match event.get(name) {
        Some(Value::Null) => Value::Null,
        found => json!(as_long(found)),
    }
}

fn event_json(event: Option<&Value>) -> String {
    let empty = Value::Null;
    let event = event.unwrap_or(&empty);
    let mut fields = Map::new();
    fields.insert("type".to_owned(), Value::String(as_text(event.get("type"))));
    fields.insert("travelId".to_owned(), json!(as_long(event.get("travelId"))));
    fields.insert("expenseId".to_owned(), event_long(event, "expenseId"));
    fields.insert("editId".to_owned(), event_long(event, "editId"));
    fields.insert("byUserId".to_owned(), event_long(event, "byUserId"));
    fields.insert("toUserId".to_owned(), event_long(event, "toUserId"));
    Value::Object(fields).to_string()
}

fn remove_from_all(subscriptions: &mut BTreeMap<i64, Vec<i64>>, session: i64) {
    for members in subscriptions.values_mut() {
        members.retain(|id| *id != session);
    }
}

fn subscribe(subscriptions: &mut BTreeMap<i64, Vec<i64>>, travel: i64, session: i64) {
    subscriptions.entry(travel).or_default().push(session);
}

/// The original handler's `handleTextMessage`, as observed through the facade.
fn on_message(
    session: &mut Session,
    payload: &str,
    subscriptions: &mut BTreeMap<i64, Vec<i64>>,
    id: i64,
) {
    let node: Value = match serde_json::from_str(payload) {
        Ok(node) => node,
        Err(_) => return,
    };
    let Some(user_id) = session.user_id else {
        return;
    };
    if as_text(node.get("type")) != "subscribe" {
        return;
    }
    let Some(travel_value) = node.get("travelId") else {
        return;
    };
    let travel = as_long(Some(travel_value));
    session
        .attributes
        .insert(format!("subscribed_{travel}"), user_id.to_string());
    subscribe(subscriptions, travel, id);
}

/// Port of `runWs` (`src/main/kotlin/com/aacheck/wsface/WsFacade.kt`).
pub fn run_ws(scenario: String) -> Result<String, String> {
    let root: Value = match serde_json::from_str(&scenario) {
        Ok(root) => root,
        Err(_) => return Ok(BAD.to_owned()),
    };
    if !root.is_object() {
        return Ok(BAD.to_owned());
    }
    let action = match root.get("action") {
        Some(Value::Null) | None => return Ok(BAD.to_owned()),
        found => as_text(found),
    };
    if !ACTIONS.contains(&action.as_str()) {
        return Ok(UNKNOWN.to_owned());
    }

    let mut sessions = BTreeMap::new();
    if let Some(Value::Array(nodes)) = root.get("sessions") {
        for node in nodes {
            let mut attributes = BTreeMap::new();
            let user_id = match node.get("userId") {
                Some(Value::Null) => None,
                found => {
                    let id = as_long(found);
                    attributes.insert("userId".to_owned(), id.to_string());
                    Some(id)
                }
            };
            let open = match node.get("open") {
                Some(Value::Null) => true,
                Some(Value::Bool(flag)) => *flag,
                _ => false,
            };
            let fail_send = matches!(node.get("failSend"), Some(Value::Bool(true)));
            let payload = match node.get("payload") {
                Some(Value::Null) | None => String::new(),
                Some(Value::String(text)) => text.clone(),
                Some(other) => as_text(Some(other)),
            };
            let travels = match node.get("travels") {
                Some(Value::Array(values)) => {
                    values.iter().map(|value| as_long(Some(value))).collect()
                }
                _ => Vec::new(),
            };
            sessions.insert(
                as_long(node.get("id")),
                Session {
                    open,
                    fail_send,
                    payload,
                    travels,
                    user_id,
                    attributes,
                },
            );
        }
    }

    let mut subscriptions = BTreeMap::new();
    for (id, session) in &sessions {
        for travel in &session.travels {
            subscribe(&mut subscriptions, *travel, *id);
        }
    }

    let travel_id = as_long(root.get("travelId"));
    let mut messages = Vec::new();
    match action.as_str() {
        "message" => {
            let ids: Vec<i64> = sessions.keys().copied().collect();
            for id in ids {
                let session = sessions.get_mut(&id).expect("session id came from the map");
                let payload = session.payload.clone();
                on_message(session, &payload, &mut subscriptions, id);
            }
        }
        "close" => {
            let ids: Vec<i64> = sessions.keys().copied().collect();
            for id in ids {
                remove_from_all(&mut subscriptions, id);
            }
        }
        "push" => {
            let payload = event_json(root.get("event"));
            let ids = subscriptions.get(&travel_id).cloned().unwrap_or_default();
            let mut dropped = Vec::new();
            for id in ids {
                if let Some(session) = sessions.get(&id)
                    && session.open
                {
                    if session.fail_send {
                        dropped.push(id);
                    } else {
                        messages.push((id, payload.clone()));
                    }
                }
            }
            for id in dropped {
                remove_from_all(&mut subscriptions, id);
            }
        }
        "subscribe" => {
            let ids: Vec<i64> = sessions.keys().copied().collect();
            for id in ids {
                subscribe(&mut subscriptions, travel_id, id);
            }
        }
        "unsubscribe" => {
            let ids: Vec<i64> = sessions.keys().copied().collect();
            for id in ids {
                if let Some(members) = subscriptions.get_mut(&travel_id) {
                    members.retain(|member| *member != id);
                }
            }
        }
        "drop" => {
            let ids: Vec<i64> = sessions.keys().copied().collect();
            for id in ids {
                remove_from_all(&mut subscriptions, id);
            }
        }
        _ => unreachable!("action was checked against ACTIONS"),
    }

    let mut out = Map::new();
    out.insert(
        "messages".to_owned(),
        Value::Array(
            messages
                .into_iter()
                .map(|(session, payload)| {
                    let mut item = Map::new();
                    item.insert("session".to_owned(), json!(session));
                    item.insert("payload".to_owned(), Value::String(payload));
                    Value::Object(item)
                })
                .collect(),
        ),
    );
    out.insert(
        "subscriptions".to_owned(),
        Value::Array(
            subscriptions
                .iter()
                .map(|(travel, members)| {
                    let mut sorted = members.clone();
                    sorted.sort_unstable();
                    let mut item = Map::new();
                    item.insert("travelId".to_owned(), json!(travel));
                    item.insert(
                        "sessions".to_owned(),
                        Value::Array(sorted.into_iter().map(|id| json!(id)).collect()),
                    );
                    Value::Object(item)
                })
                .collect(),
        ),
    );
    out.insert(
        "attributes".to_owned(),
        Value::Array(
            sessions
                .iter()
                .map(|(id, session)| {
                    let mut item = Map::new();
                    item.insert("session".to_owned(), json!(id));
                    item.insert(
                        "entries".to_owned(),
                        Value::Array(
                            session
                                .attributes
                                .iter()
                                .map(|(key, value)| json!([key, value]))
                                .collect(),
                        ),
                    );
                    Value::Object(item)
                })
                .collect(),
        ),
    );
    Ok(Value::Object(out).to_string())
}
