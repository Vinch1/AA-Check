//! The Rust port of `src/main/kotlin/com/aacheck/uiface/`.
//!
//! The recorded facade drives verbatim ViewModel snapshots against deterministic repository
//! and WebSocket stand-ins. This port mirrors the projected state, effects and error messages.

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

fn set(target: &mut Obj, key: &str, value: Value) {
    if value.is_null() {
        target.remove(key);
    } else {
        target.insert(key.to_string(), value);
    }
}

fn val(target: Obj) -> Value {
    Value::Object(target)
}

fn ordered(source: &Obj, keys: &[&str]) -> Value {
    let mut out = object();
    for key in keys {
        if let Some(value) = source.get(*key) {
            put(&mut out, key, value.clone());
        }
    }
    val(out)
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

fn string(input: &Value, key: &str) -> String {
    field(input, key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn opt_string(input: &Value, key: &str) -> Option<String> {
    field(input, key)
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn long(input: &Value, key: &str) -> i64 {
    field(input, key)
        .and_then(Value::as_i64)
        .unwrap_or_default()
}

fn opt_long(input: &Value, key: &str) -> Option<i64> {
    field(input, key).and_then(Value::as_i64)
}

fn text(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn project(target: &mut Obj, source: &Value, keys: &[&str]) {
    for key in keys {
        put(
            target,
            key,
            field(source, key).cloned().unwrap_or(Value::Null),
        );
    }
}

fn project_list(source: Option<&Value>, project_one: fn(&Value) -> Value) -> Value {
    match source.and_then(Value::as_array) {
        Some(items) => Value::Array(items.iter().map(project_one).collect()),
        None => json!([]),
    }
}

fn member(value: &Value) -> Value {
    let mut out = object();
    project(
        &mut out,
        value,
        &["userId", "nickname", "avatarUrl", "isCreator"],
    );
    val(out)
}

fn travel(value: &Value) -> Value {
    let mut out = object();
    project(
        &mut out,
        value,
        &[
            "id",
            "name",
            "note",
            "status",
            "inviteCode",
            "amCreator",
            "createdAt",
            "endedAt",
        ],
    );
    put(
        &mut out,
        "members",
        project_list(field(value, "members"), member),
    );
    val(out)
}

fn share(value: &Value) -> Value {
    let mut out = object();
    project(&mut out, value, &["userId", "shareCents"]);
    val(out)
}

fn snapshot(value: &Value) -> Value {
    let mut out = object();
    project(&mut out, value, &["amountCents", "payerId", "category"]);
    put(
        &mut out,
        "shares",
        project_list(field(value, "shares"), share),
    );
    val(out)
}

fn open_edit(value: &Value) -> Value {
    let mut out = object();
    project(&mut out, value, &["editId", "editorId", "status"]);
    put(
        &mut out,
        "before",
        snapshot(field(value, "before").unwrap_or(&Value::Null)),
    );
    put(
        &mut out,
        "after",
        snapshot(field(value, "after").unwrap_or(&Value::Null)),
    );
    val(out)
}

fn expense(value: &Value) -> Value {
    let mut out = object();
    project(
        &mut out,
        value,
        &[
            "id",
            "travelId",
            "authorId",
            "payerId",
            "amountCents",
            "category",
            "note",
            "createdAt",
            "updatedAt",
        ],
    );
    put(
        &mut out,
        "shares",
        project_list(field(value, "shares"), share),
    );
    put(
        &mut out,
        "images",
        field(value, "images").cloned().unwrap_or(json!([])),
    );
    put(
        &mut out,
        "openEdit",
        field(value, "openEdit")
            .map(open_edit)
            .unwrap_or(Value::Null),
    );
    val(out)
}

fn approval(value: &Value) -> Value {
    let mut out = object();
    project(&mut out, value, &["editId", "expenseId", "editorId"]);
    put(
        &mut out,
        "before",
        snapshot(field(value, "before").unwrap_or(&Value::Null)),
    );
    put(
        &mut out,
        "after",
        snapshot(field(value, "after").unwrap_or(&Value::Null)),
    );
    put(
        &mut out,
        "expense",
        expense(field(value, "expense").unwrap_or(&Value::Null)),
    );
    val(out)
}

fn balance(value: &Value) -> Value {
    let mut out = object();
    project(
        &mut out,
        value,
        &["userId", "nickname", "avatarUrl", "netCents"],
    );
    val(out)
}

fn transfer(value: &Value) -> Value {
    let mut out = object();
    project(&mut out, value, &["fromUserId", "toUserId", "amountCents"]);
    val(out)
}

fn breakdown(value: &Value) -> Value {
    let mut out = object();
    project(&mut out, value, &["category", "paidCents", "owedCents"]);
    val(out)
}

fn member_breakdown(value: &Value) -> Value {
    let mut out = object();
    project(&mut out, value, &["userId", "nickname"]);
    put(
        &mut out,
        "categories",
        project_list(field(value, "categories"), breakdown),
    );
    val(out)
}

fn settlement(value: &Value) -> Value {
    let mut out = object();
    put(
        &mut out,
        "members",
        project_list(field(value, "members"), balance),
    );
    put(
        &mut out,
        "transfers",
        project_list(field(value, "transfers"), transfer),
    );
    put(
        &mut out,
        "breakdown",
        project_list(field(value, "breakdown"), member_breakdown),
    );
    put(
        &mut out,
        "totalCents",
        field(value, "totalCents").cloned().unwrap_or(Value::Null),
    );
    put(
        &mut out,
        "expenseCount",
        field(value, "expenseCount").cloned().unwrap_or(Value::Null),
    );
    val(out)
}

#[derive(Default)]
struct RepoError {
    code: Option<i64>,
    body: Option<String>,
    message: Option<String>,
}

fn to_user_message(error: &RepoError) -> String {
    if let Some(code) = error.code {
        if let Some(raw) = &error.body
            && !raw.trim().is_empty()
            && let Ok(parsed) = serde_json::from_str::<Value>(raw)
            && let Some(message) = field(&parsed, "message").and_then(Value::as_str)
            && !message.trim().is_empty()
        {
            return message.to_string();
        }
        return match code {
            400 => "请求参数不正确".to_string(),
            401 => "登录已过期，请重新登录".to_string(),
            403 => "没有权限执行此操作".to_string(),
            404 => "数据不存在".to_string(),
            _ => format!("请求失败（HTTP {code}）"),
        };
    }
    error
        .message
        .clone()
        .unwrap_or_else(|| "网络请求失败，请检查手机与电脑是否在同一 Wi-Fi".to_string())
}

fn error_of(value: &Value) -> RepoError {
    let code = field(value, "code").and_then(Value::as_i64);
    let body = opt_string(value, "body");
    let message = if code.is_some() {
        None
    } else {
        Some(opt_string(value, "message").unwrap_or_default())
    };
    RepoError {
        code,
        body,
        message,
    }
}

fn repo(input: &Value, method: &str) -> Result<Value, RepoError> {
    if let Some(error) = field(input, "errors").and_then(|e| field(e, method)) {
        return Err(error_of(error));
    }
    field(input, "results")
        .and_then(|r| field(r, method))
        .cloned()
        .ok_or_else(|| RepoError {
            code: None,
            body: None,
            message: Some(format!("missing result for {method}")),
        })
}

fn join_list(value: Option<&Value>) -> String {
    match value.and_then(Value::as_array) {
        None => "<null>".to_string(),
        Some(items) => items
            .iter()
            .map(|item| match item {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => item.to_string(),
            })
            .collect::<Vec<_>>()
            .join(","),
    }
}

fn request_effect(prefix: &str, req: &Value) -> String {
    [
        prefix.to_string(),
        opt_long(req, "payerId").map_or("<null>".to_string(), |v| v.to_string()),
        opt_long(req, "amountCents").map_or("<null>".to_string(), |v| v.to_string()),
        opt_string(req, "category").unwrap_or_else(|| "<null>".to_string()),
        opt_string(req, "note").unwrap_or_else(|| "<null>".to_string()),
        join_list(field(req, "participantIds")),
        join_list(field(req, "imageUrls")),
    ]
    .join("|")
}

struct Runtime<'a> {
    input: &'a Value,
    effects: Vec<String>,
}

impl Runtime<'_> {
    fn effect(&mut self, value: String) {
        self.effects.push(value);
    }

    fn call(&mut self, method: &str) -> Result<Value, RepoError> {
        repo(self.input, method)
    }
}

fn fail(state: &mut Obj, error: RepoError) {
    set(state, "error", text(to_user_message(&error)));
}

fn fail_auth(state: &mut Obj, error: RepoError) {
    *state = object();
    put(state, "busy", json!(false));
    put(state, "error", text(to_user_message(&error)));
    put(state, "success", json!(false));
}

fn refresh_expenses(rt: &mut Runtime, state: &mut Obj, travel_id: i64) {
    rt.effect(format!("repo.expenses:{travel_id}"));
    if let Ok(items) = rt.call("expenses") {
        set(
            state,
            "expenses",
            project_list(field(&items, "values").or(Some(&items)), expense),
        );
    }
}

fn refresh_approvals(rt: &mut Runtime, state: &mut Obj, travel_id: i64) {
    rt.effect(format!("repo.pendingApprovals:{travel_id}"));
    if let Ok(items) = rt.call("pendingApprovals") {
        set(
            state,
            "approvals",
            project_list(field(&items, "values").or(Some(&items)), approval),
        );
    }
}

fn refresh_settlement(rt: &mut Runtime, state: &mut Obj, travel_id: i64) {
    rt.effect(format!("repo.settlement:{travel_id}"));
    if let Ok(value) = rt.call("settlement") {
        set(state, "settlement", settlement(&value));
    }
}

fn run_auth(rt: &mut Runtime, state: &mut Obj, step: &Value) -> Result<(), String> {
    match step
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "auth.login" => {
            let phone = string(step, "phone");
            let password = string(step, "password");
            if phone.trim().is_empty() || password.trim().is_empty() {
                *state = object();
                put(state, "busy", json!(false));
                put(state, "error", text("请输入手机号和密码"));
                put(state, "success", json!(false));
                return Ok(());
            }
            *state = object();
            put(state, "busy", json!(true));
            rt.effect(format!("repo.login:{}|{}", phone.trim(), password));
            match rt.call("login") {
                Ok(_) => {
                    *state = object();
                    put(state, "busy", json!(false));
                    put(state, "success", json!(true));
                }
                Err(error) => fail_auth(state, error),
            }
        }
        "auth.register" => {
            let phone = string(step, "phone");
            let password = string(step, "password");
            if phone.trim().is_empty() || password.encode_utf16().count() < 6 {
                *state = object();
                put(state, "busy", json!(false));
                put(state, "error", text("手机号不能为空，密码至少 6 位"));
                put(state, "success", json!(false));
                return Ok(());
            }
            *state = object();
            put(state, "busy", json!(true));
            let nickname = string(step, "nickname");
            let nickname = nickname.trim();
            let nickname = if nickname.is_empty() {
                "<null>"
            } else {
                nickname
            };
            rt.effect(format!(
                "repo.register:{}|{}|{}",
                phone.trim(),
                password,
                nickname
            ));
            match rt.call("register") {
                Ok(_) => {
                    *state = object();
                    put(state, "busy", json!(false));
                    put(state, "success", json!(true));
                }
                Err(error) => fail_auth(state, error),
            }
        }
        "auth.clearError" => set(state, "error", Value::Null),
        action => return Err(format!("IllegalArgumentException|UnknownAction|{action}")),
    }
    Ok(())
}

fn run_home(
    rt: &mut Runtime,
    state: &mut Obj,
    step: &Value,
    logout: &mut Option<bool>,
) -> Result<(), String> {
    match step
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "home.refresh" => {
            set(state, "loading", json!(true));
            set(state, "error", Value::Null);
            rt.effect("repo.myTravels".to_string());
            match rt.call("myTravels") {
                Ok(items) => {
                    *state = object();
                    put(state, "travels", project_list(Some(&items), travel));
                    put(state, "loading", json!(false));
                }
                Err(error) => {
                    set(state, "loading", json!(false));
                    fail(state, error);
                }
            }
        }
        "home.create" => {
            let name = string(step, "name");
            let note = opt_string(step, "note").unwrap_or_else(|| "<null>".to_string());
            rt.effect(format!("repo.createTravel:{name}|{note}"));
            match rt.call("createTravel") {
                Ok(value) => rt.effect(format!("onDone:{}", long(&value, "id"))),
                Err(error) => fail(state, error),
            }
        }
        "home.join" => {
            let code = string(step, "code");
            rt.effect(format!("repo.joinTravel:{code}"));
            match rt.call("joinTravel") {
                Ok(value) => rt.effect(format!("onDone:{}", long(&value, "id"))),
                Err(error) => fail(state, error),
            }
        }
        "home.logout" => {
            let value = field(rt.input, "results")
                .and_then(|r| field(r, "logout"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if value {
                rt.effect("logout".to_string());
            }
            *logout = Some(value);
        }
        "home.clearError" => set(state, "error", Value::Null),
        action => return Err(format!("IllegalArgumentException|UnknownAction|{action}")),
    }
    Ok(())
}

fn run_travel(rt: &mut Runtime, state: &mut Obj, step: &Value) -> Result<(), String> {
    let travel_id = long(step, "travelId");
    match step
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "travel.load" => {
            *state = object();
            put(state, "loading", json!(true));
            rt.effect(format!("repo.travelDetail:{travel_id}"));
            match rt.call("travelDetail") {
                Ok(value) => {
                    set(state, "travel", travel(&value));
                    set(state, "loading", json!(false));
                }
                Err(error) => {
                    set(state, "loading", json!(false));
                    fail(state, error);
                }
            }
            rt.effect("connect".to_string());
            rt.effect(format!("subscribe:{travel_id}"));
            refresh_expenses(rt, state, travel_id);
            refresh_approvals(rt, state, travel_id);
            refresh_settlement(rt, state, travel_id);
        }
        "travel.onWsEvent" => {
            refresh_expenses(rt, state, travel_id);
            refresh_approvals(rt, state, travel_id);
            refresh_settlement(rt, state, travel_id);
        }
        "travel.refreshExpenses" => refresh_expenses(rt, state, travel_id),
        "travel.refreshSettlement" => refresh_settlement(rt, state, travel_id),
        "travel.setFilter" => {
            set(
                state,
                "filterMemberId",
                field(step, "memberId").cloned().unwrap_or(Value::Null),
            );
            set(
                state,
                "filterCategory",
                field(step, "category").cloned().unwrap_or(Value::Null),
            );
        }
        "travel.clearError" => set(state, "error", Value::Null),
        "travel.onCleared" => rt.effect("disconnect".to_string()),
        "travel.createExpense" | "travel.updateExpense" => {
            let updating = step
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or_default()
                == "travel.updateExpense";
            let req = field(step, "req")
                .ok_or_else(|| "IllegalArgumentException|missing req".to_string())?;
            let (method, effect) = if updating {
                ("updateExpense", request_effect("repo.updateExpense", req))
            } else {
                ("createExpense", request_effect("repo.createExpense", req))
            };
            rt.effect(effect);
            match rt.call(method) {
                Ok(_) => {
                    rt.effect("onDone".to_string());
                    refresh_expenses(rt, state, travel_id);
                    refresh_settlement(rt, state, travel_id);
                }
                Err(error) => fail(state, error),
            }
        }
        "travel.deleteExpense" | "travel.approve" | "travel.disagree" | "travel.withdraw" => {
            let method = match step
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or_default()
            {
                "travel.deleteExpense" => "deleteExpense",
                "travel.approve" => "approve",
                "travel.disagree" => "disagree",
                _ => "withdraw",
            };
            let id = long(step, "expenseId");
            rt.effect(format!("repo.{method}:{id}"));
            match rt.call(method) {
                Ok(_) => {
                    if method != "deleteExpense" {
                        refresh_approvals(rt, state, travel_id);
                    }
                    refresh_expenses(rt, state, travel_id);
                    if method != "disagree" {
                        refresh_settlement(rt, state, travel_id);
                    }
                }
                Err(error) => fail(state, error),
            }
        }
        "travel.endTravel" => {
            rt.effect(format!("repo.endTravel:{travel_id}"));
            match rt.call("endTravel") {
                Ok(value) => {
                    rt.effect("onDone".to_string());
                    set(state, "travel", travel(&value));
                }
                Err(error) => fail(state, error),
            }
        }
        "travel.renameTravel" => {
            let name = string(step, "name");
            rt.effect(format!("repo.updateTravel:{travel_id}|{name}"));
            match rt.call("updateTravel") {
                Ok(value) => set(state, "travel", travel(&value)),
                Err(error) => fail(state, error),
            }
        }
        "travel.regenerateCode" => {
            rt.effect(format!("repo.regenerateInviteCode:{travel_id}"));
            match rt.call("regenerateInviteCode") {
                Ok(value) => set(state, "travel", travel(&value)),
                Err(error) => fail(state, error),
            }
        }
        "travel.deleteTravel" => {
            rt.effect(format!("repo.deleteTravel:{travel_id}"));
            match rt.call("deleteTravel") {
                Ok(_) => rt.effect("onDone".to_string()),
                Err(error) => fail(state, error),
            }
        }
        action => return Err(format!("IllegalArgumentException|UnknownAction|{action}")),
    }
    Ok(())
}

/// Port of `runUi` (`src/main/kotlin/com/aacheck/uiface/UiFacade.kt`).
pub fn run_ui(scenario: String) -> Result<String, String> {
    let input: Value = serde_json::from_str(&scenario).map_err(|e| e.to_string())?;
    let steps: Vec<Value> = match field(&input, "steps").and_then(Value::as_array) {
        Some(items) => items.clone(),
        None => vec![input.clone()],
    };
    let action = steps
        .last()
        .map(|step| string(step, "action"))
        .unwrap_or_default();
    let family = action.split('.').next().unwrap_or_default().to_string();
    let mut out = object();
    put(&mut out, "action", text(action.as_str()));
    let mut rt = Runtime {
        input: &input,
        effects: Vec::new(),
    };
    let mut state = object();
    let mut logout = None;
    let failure = match family.as_str() {
        "auth" => {
            put(&mut state, "busy", json!(false));
            put(&mut state, "success", json!(false));
            steps
                .iter()
                .try_for_each(|step| run_auth(&mut rt, &mut state, step))
        }
        "home" => {
            put(&mut state, "travels", json!([]));
            put(&mut state, "loading", json!(false));
            steps
                .iter()
                .try_for_each(|step| run_home(&mut rt, &mut state, step, &mut logout))
        }
        "travel" => {
            put(&mut state, "expenses", json!([]));
            put(&mut state, "approvals", json!([]));
            put(&mut state, "loading", json!(false));
            steps
                .iter()
                .try_for_each(|step| run_travel(&mut rt, &mut state, step))
        }
        _ => Err(format!("IllegalArgumentException|UnknownAction|{action}")),
    };

    match failure {
        Ok(()) => {
            let mut result = object();
            let state = match family.as_str() {
                "auth" => ordered(&state, &["busy", "error", "success"]),
                "home" => ordered(&state, &["travels", "loading", "error"]),
                _ => ordered(
                    &state,
                    &[
                        "travel",
                        "expenses",
                        "approvals",
                        "settlement",
                        "loading",
                        "error",
                        "filterMemberId",
                        "filterCategory",
                    ],
                ),
            };
            put(&mut result, "state", state);
            if family == "travel"
                && let Some(current) = opt_long(&input, "currentUserId")
            {
                put(&mut result, "currentUserId", json!(current));
            }
            if let Some(value) = logout {
                put(&mut result, "logout", json!(value));
            }
            put(&mut out, "result", val(result));
        }
        Err(message) => put(&mut out, "error", text(message)),
    }
    put(
        &mut out,
        "effects",
        Value::Array(rt.effects.into_iter().map(text).collect()),
    );
    gson(&val(out))
}
