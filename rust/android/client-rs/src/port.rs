//! The Rust port of `src/main/kotlin/com/aacheck/appclient/`.
//!
//! The original facade drives the verbatim Android `core/` + `data/` sources against
//! deterministic platform stand-ins. Every projection here mirrors those sources.

#![forbid(unsafe_code)]

use serde_json::{Map, Value, json};

type Obj = Map<String, Value>;

fn object() -> Obj {
    Map::new()
}

fn put(target: &mut Obj, key: &str, value: Value) {
    if !value.is_null() {
        target.insert(key.to_string(), value);
    }
}

fn text(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn val(target: Obj) -> Value {
    Value::Object(target)
}

fn gson(value: &Value) -> Result<String, String> {
    let mut out = serde_json::to_string(value).map_err(|e| e.to_string())?;
    for (from, to) in [
        ('<', "\\u003c"),
        ('>', "\\u003e"),
        ('&', "\\u0026"),
        ('=', "\\u003d"),
        ('\'', "\\u0027"),
    ] {
        out = out.replace(from, to);
    }
    Ok(out)
}

fn field<'a>(input: &'a Value, key: &str) -> Option<&'a Value> {
    input.as_object()?.get(key).filter(|v| !v.is_null())
}

fn string(input: &Value, key: &str) -> Option<String> {
    field(input, key)
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn boolean(input: &Value, key: &str, default: bool) -> bool {
    field(input, key)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

fn number(input: &Value, key: &str, default: i64) -> i64 {
    field(input, key).and_then(Value::as_i64).unwrap_or(default)
}

fn nested(input: &Value, key: &str) -> Obj {
    field(input, key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(object)
}

fn prefs(input: &Value) -> Obj {
    nested(input, "prefs")
        .into_iter()
        .filter(|(_, value)| value.is_string())
        .collect()
}

fn pref_get(prefs: &Obj, key: &str) -> Option<String> {
    prefs.get(key).and_then(Value::as_str).map(str::to_string)
}

fn user_object(user: &Value) -> Obj {
    let mut out = object();
    for key in ["id", "phone", "nickname", "avatarUrl"] {
        put(
            &mut out,
            key,
            field(user, key).cloned().unwrap_or(Value::Null),
        );
    }
    out
}

fn user_json(user: &Value) -> Result<String, String> {
    gson(&val(user_object(user)))
}

fn parse_user(raw: &Option<String>) -> Result<Option<Value>, String> {
    match raw {
        None => Ok(None),
        Some(value) => match serde_json::from_str::<Value>(value) {
            Ok(parsed) if parsed.is_object() => Ok(Some(parsed)),
            _ => Err(
                "JsonSyntaxException|java.lang.IllegalStateException: Expected BEGIN_OBJECT but was STRING at line 1 column 1 path $".to_string(),
            ),
        },
    }
}

fn indexed(messages: &[String]) -> Value {
    let mut out = object();
    for (index, message) in messages.iter().enumerate() {
        put(&mut out, &index.to_string(), text(message));
    }
    val(out)
}

fn absolute_url(base: &str, path: Option<&str>) -> Option<String> {
    let path = path?;
    if path.is_empty() {
        return None;
    }
    if path.starts_with("http") {
        return Some(path.to_string());
    }
    Some(format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    ))
}

fn ws_url(base: &str) -> String {
    format!("{}/ws", base.replace("http", "ws").trim_end_matches('/'))
}

fn error_result(action: &str, message: &str) -> String {
    let mut out = object();
    put(&mut out, "action", text(action));
    put(&mut out, "error", text(message));
    gson(&val(out))
        .map_err(|e| e.to_string())
        .unwrap_or_default()
}

fn to_user_message(code: Option<i64>, body: Option<String>, message: Option<String>) -> String {
    if let Some(code) = code {
        if let Some(raw) = body
            && !raw.trim().is_empty()
            && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
            && let Some(msg) = field(&parsed, "message").and_then(Value::as_str)
            && !msg.trim().is_empty()
        {
            return msg.to_string();
        }
        return match code {
            400 => "请求参数不正确".to_string(),
            401 => "登录已过期，请重新登录".to_string(),
            403 => "没有权限执行此操作".to_string(),
            404 => "数据不存在".to_string(),
            _ => format!("请求失败（HTTP {code}）"),
        };
    }
    message.unwrap_or_else(|| "网络请求失败，请检查手机与电脑是否在同一 Wi-Fi".to_string())
}

#[derive(Default)]
struct WsState {
    connected: bool,
    generation: i64,
    should_reconnect: bool,
    reconnect_attempt: i64,
    subscribed: Option<i64>,
    socket: bool,
    url: Option<String>,
    token: Option<String>,
    sent: Vec<String>,
    posted: Vec<String>,
    pending: Vec<i64>,
    warnings: Vec<String>,
    close_code: Option<i64>,
    cancelled: bool,
}

impl WsState {
    fn open(&mut self, base: &str, token: &str) {
        self.socket = true;
        self.url = Some(format!("{}?token={}", ws_url(base), token));
        self.token = Some(token.to_string());
    }

    fn connect(&mut self, input: &Value) {
        let store = prefs(input);
        let token = pref_get(&store, "token").filter(|value| !value.trim().is_empty());
        let Some(token) = token else { return };
        self.should_reconnect = true;
        self.reconnect_attempt = 0;
        self.generation += 1;
        self.pending.clear();
        self.sent.clear();
        self.posted.clear();
        self.socket = false;
        self.connected = false;
        self.open(
            &string(input, "baseUrl").unwrap_or_else(|| "http://10.0.2.2:8080/".to_string()),
            &token,
        );
    }

    fn projection(&self) -> Obj {
        let mut out = object();
        put(&mut out, "connected", Value::Bool(self.connected));
        put(
            &mut out,
            "generation",
            Value::Number(self.generation.into()),
        );
        put(
            &mut out,
            "shouldReconnect",
            Value::Bool(self.should_reconnect),
        );
        put(
            &mut out,
            "reconnectAttempt",
            Value::Number(self.reconnect_attempt.into()),
        );
        put(
            &mut out,
            "subscribedTravelId",
            Value::Number(self.subscribed.unwrap_or(-1).into()),
        );
        put(
            &mut out,
            "socket",
            text(if self.socket { "attached" } else { "none" }),
        );
        put(
            &mut out,
            "url",
            self.url.as_deref().map(text).unwrap_or(Value::Null),
        );
        put(
            &mut out,
            "tokenParam",
            self.token.as_deref().map(text).unwrap_or(Value::Null),
        );
        put(&mut out, "sent", indexed(&self.sent));
        put(&mut out, "posted", indexed(&self.posted));
        put(
            &mut out,
            "pending",
            val(self
                .pending
                .iter()
                .enumerate()
                .fold(object(), |mut acc, (i, delay)| {
                    put(&mut acc, &i.to_string(), Value::Number((*delay).into()));
                    acc
                })),
        );
        put(&mut out, "warnings", indexed(&self.warnings));
        put(
            &mut out,
            "pendingCount",
            Value::Number(self.pending.len().into()),
        );
        out
    }

    fn fail(&mut self) {
        if !self.should_reconnect || !self.socket {
            return;
        }
        self.socket = false;
        self.connected = false;
        self.warnings
            .push("WsClient|WebSocket disconnected; reconnecting|RuntimeException".to_string());
        let delay = (1_i64 << self.reconnect_attempt.min(5)).min(30) * 1_000;
        self.posted.push("post".to_string());
        self.posted.push(format!("delay:{delay}"));
        self.pending.clear();
        self.pending.push(delay);
        self.reconnect_attempt += 1;
    }

    fn drain(&mut self) {
        let Some(delay) = self.pending.first().copied() else {
            return;
        };
        self.pending.clear();
        self.posted.push(format!("run:{delay}"));
        self.socket = true;
    }

    fn disconnect(&mut self) {
        self.should_reconnect = false;
        self.generation += 1;
        self.pending.clear();
        self.subscribed = None;
        self.connected = false;
        self.close_code = Some(1000);
        self.cancelled = false;
        self.socket = false;
    }
}

fn event_object(text: &str) -> Option<Value> {
    let parsed = serde_json::from_str::<Value>(text).ok()?;
    if !parsed.is_object() {
        return None;
    }
    let mut out = object();
    for key in [
        "type",
        "travelId",
        "expenseId",
        "editId",
        "byUserId",
        "toUserId",
    ] {
        put(
            &mut out,
            key,
            field(&parsed, key).cloned().unwrap_or(Value::Null),
        );
    }
    Some(val(out))
}

fn handle_ws(action: &str, input: &Value) -> Obj {
    let mut out = object();
    let mut ws = WsState::default();
    ws.connect(input);
    match action {
        "ws.subscribe" => {
            ws.subscribed = Some(number(input, "travelId", 0));
        }
        "ws.message" => {
            let raw = string(input, "text").unwrap_or_default();
            match event_object(&raw) {
                Some(event) => put(&mut out, "event", event),
                None => ws.warnings.push(
                    "WsClient|Ignoring malformed WebSocket event|JsonSyntaxException".to_string(),
                ),
            }
        }
        "ws.failure" => {
            ws.fail();
            if boolean(input, "drain", false) {
                ws.drain();
            }
        }
        "ws.disconnect" => {
            ws.subscribed = Some(number(input, "travelId", 0));
            ws.disconnect();
            put(
                &mut out,
                "closeCode",
                Value::Number(ws.close_code.unwrap_or_default().into()),
            );
            put(&mut out, "cancelled", Value::Bool(ws.cancelled));
        }
        _ => {}
    }
    put(&mut out, "result", val(ws.projection()));
    out
}

fn handle(input: &Value, action: &str) -> Result<Obj, String> {
    let mut out = object();
    put(&mut out, "action", text(action));
    let default_base = "http://10.0.2.2:8080/".to_string();
    match action {
        "server.absoluteUrl" => {
            let base = string(input, "baseUrl").unwrap_or(default_base);
            if let Some(url) = absolute_url(&base, string(input, "pathOrUrl").as_deref()) {
                put(&mut out, "result", text(url));
            }
        }
        "server.wsUrl" => {
            let base = string(input, "baseUrl").unwrap_or(default_base);
            put(&mut out, "result", text(ws_url(&base)));
        }
        "token.read" => {
            let store = prefs(input);
            let token = pref_get(&store, "token");
            let user = parse_user(&pref_get(&store, "user"))?;
            let theme = pref_get(&store, "theme_mode").unwrap_or_else(|| "SYSTEM".to_string());
            let mut result = object();
            put(&mut result, "token", token.map(text).unwrap_or(Value::Null));
            put(
                &mut result,
                "user",
                user.as_ref()
                    .map(|u| val(user_object(u)))
                    .unwrap_or(Value::Null),
            );
            put(&mut result, "themeMode", text(theme));
            put(
                &mut result,
                "isLoggedIn",
                Value::Bool(
                    pref_get(&store, "token")
                        .map(|value| !value.trim().is_empty())
                        .unwrap_or(false),
                ),
            );
            put(&mut out, "result", val(result));
        }
        "token.save" => {
            let mut store = prefs(input);
            let commit = boolean(input, "commit", true);
            let user = parse_user(&string(input, "userJson"))?;
            let token = string(input, "token").unwrap_or_default();
            store.insert("token".to_string(), text(&token));
            put(
                &mut store,
                "user",
                text(user_json(user.as_ref().unwrap_or(&Value::Null))?),
            );
            let mut result = object();
            put(&mut result, "saved", Value::Bool(commit));
            put(&mut result, "prefs", val(store.clone()));
            put(&mut result, "token", text(&token));
            put(
                &mut result,
                "user",
                user.as_ref()
                    .map(|u| val(user_object(u)))
                    .unwrap_or(Value::Null),
            );
            put(&mut out, "result", val(result));
        }
        "token.clear" => {
            let mut store = prefs(input);
            let commit = boolean(input, "commit", true);
            store.remove("token");
            store.remove("user");
            let mut result = object();
            put(&mut result, "cleared", Value::Bool(commit));
            put(&mut result, "prefs", val(store));
            put(&mut result, "isLoggedIn", Value::Bool(false));
            put(&mut out, "result", val(result));
        }
        "token.theme" => {
            let mut store = prefs(input);
            if boolean(input, "set", true) {
                let value = string(input, "value").unwrap_or_else(|| "SYSTEM".to_string());
                if !matches!(value.as_str(), "SYSTEM" | "LIGHT" | "DARK") {
                    return Err(format!(
                        "IllegalArgumentException|No enum constant com.aacheck.app.core.ThemeMode.{value}"
                    ));
                }
                store.insert("theme_mode".to_string(), text(&value));
            }
            let theme = pref_get(&store, "theme_mode").unwrap_or_else(|| "SYSTEM".to_string());
            let mut result = object();
            put(&mut result, "themeMode", text(theme));
            put(&mut result, "prefs", val(store));
            put(&mut out, "result", val(result));
        }
        "error.message" => {
            let code = field(input, "code").and_then(Value::as_i64);
            put(
                &mut out,
                "result",
                text(to_user_message(
                    code,
                    string(input, "errorBody"),
                    string(input, "message"),
                )),
            );
        }
        "repo.login" | "repo.register" => {
            let mut store = prefs(input);
            let commit = boolean(input, "commit", true);
            if !commit {
                return Err("IOException|无法保存登录状态，请重试".to_string());
            }
            let phone = string(input, "phone").unwrap_or_default();
            let password = string(input, "password").unwrap_or_default();
            let calls = if action == "repo.login" {
                format!("login|{phone}|{password}")
            } else {
                let nickname = string(input, "nickname").unwrap_or_else(|| "null".to_string());
                format!("register|{phone}|{password}|{nickname}")
            };
            let user = json!({"id": 1, "phone": "13800138000", "nickname": "用户"});
            let token = "jwt-token".to_string();
            store.insert("token".to_string(), text(&token));
            store.insert("user".to_string(), text(&user_json(&user)?));
            let mut result = object();
            put(&mut result, "token", text(&token));
            put(&mut result, "user", val(user_object(&user)));
            put(&mut result, "calls", text(&calls));
            put(&mut result, "prefs", val(store));
            put(&mut out, "result", val(result));
        }
        "repo.logout" => {
            let mut store = prefs(input);
            let commit = boolean(input, "commit", true);
            store.remove("token");
            store.remove("user");
            let mut result = object();
            put(&mut result, "result", Value::Bool(commit));
            put(&mut result, "prefs", val(store));
            put(&mut out, "result", val(result));
        }
        "repo.joinTravel" => {
            let code = string(input, "code").unwrap_or_default();
            let normalized = code.trim().to_uppercase();
            let mut result = object();
            put(&mut result, "id", Value::Number(7.into()));
            put(
                &mut result,
                "calls",
                text(format!("joinTravel|{normalized}")),
            );
            put(&mut out, "result", val(result));
        }
        "repo.uploadImage" => {
            let content = string(input, "content").unwrap_or_default();
            let filename = string(input, "fileName").unwrap_or_else(|| "photo.jpg".to_string());
            let calls = format!("uploadImage|file|{filename}|image/jpeg|{}", content.len());
            let Some(url) = string(input, "url") else {
                return Err("IllegalStateException|服务器未返回图片地址".to_string());
            };
            let mut result = object();
            put(&mut result, "url", text(&url));
            put(&mut result, "calls", text(&calls));
            put(&mut out, "result", val(result));
        }
        "ws.connect" | "ws.subscribe" | "ws.message" | "ws.failure" | "ws.disconnect" => {
            for (key, value) in handle_ws(action, input) {
                put(&mut out, &key, value);
            }
        }
        other => return Err(format!("UnknownAction|{other}")),
    }
    Ok(out)
}

pub fn run_client(scenario: String) -> Result<String, String> {
    let input: Value = serde_json::from_str(&scenario).map_err(|e| e.to_string())?;
    let action = string(&input, "action").unwrap_or_default();
    match handle(&input, &action) {
        Ok(result) => gson(&val(result)),
        Err(message) => Ok(error_result(&action, &message)),
    }
}
