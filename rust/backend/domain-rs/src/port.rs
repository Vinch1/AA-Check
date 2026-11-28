//! Rust port of the tangled `expense/` + `travel/` piece.
//!
//! The recording facade (`harness/.../domain/DomainFacade.kt`) drives the verbatim original
//! controllers and services against in-memory repositories, a seeded SecurityContext and a
//! capturing WebSocket session. This module implements the same behavior on that in-memory
//! state and emits the same stable projection: generated invite codes become `CODE-GEN`,
//! timestamps the original takes from `Instant.now()` become `<now>`, ids come from the same
//! per-table counters, and DTOs keep the original's field order and nulls.
//!
//! Spring concerns (security filter chain, transactions, JPA, JSON binding) are not part of
//! this unit; the front door's glue owns them.

#![forbid(unsafe_code)]

use std::collections::HashSet;

use serde_json::{Value, json};

const NOW: &str = "<now>";
const FIXED: &str = "2025-01-01T00:00:00Z";
const CODE_MARKER: &str = "CODE-GEN";
const CATEGORIES: [&str; 7] = [
    "FOOD",
    "TRANSPORT",
    "TICKET",
    "HOTEL",
    "SHOPPING",
    "ENTERTAINMENT",
    "OTHER",
];
const BAD: &str = r#"{"error":"bad-scenario"}"#;
const UNKNOWN: &str = r#"{"error":"unknown-action"}"#;

const ACTIONS: [&str; 18] = [
    "expense.create",
    "expense.list",
    "expense.detail",
    "expense.approvals",
    "expense.update",
    "expense.approve",
    "expense.dispute",
    "expense.withdraw",
    "expense.delete",
    "settlement.get",
    "travel.create",
    "travel.join",
    "travel.list",
    "travel.detail",
    "travel.update",
    "travel.regenerate",
    "travel.end",
    "travel.delete",
];

#[derive(Debug)]
enum Failure {
    Api(i64, &'static str),
    Other(&'static str),
}

fn api(status: i64, message: &'static str) -> Failure {
    Failure::Api(status, message)
}

fn node<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.get(name).filter(|found| !found.is_null())
}

fn text(value: &Value, name: &str) -> Option<String> {
    node(value, name).map(|found| match found {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    })
}

fn integer(value: &Value, name: &str) -> Option<i64> {
    node(value, name).and_then(|found| found.as_i64())
}

fn number(value: &Value, name: &str) -> i64 {
    integer(value, name).unwrap_or(0)
}

fn array(value: &Value, name: &str) -> Vec<Value> {
    node(value, name)
        .and_then(|found| found.as_array())
        .cloned()
        .unwrap_or_default()
}

fn longs(value: &Value, name: &str) -> Option<Vec<i64>> {
    node(value, name)
        .and_then(|found| found.as_array())
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_i64().unwrap_or(0))
                .collect()
        })
}

fn strings(value: &Value, name: &str) -> Option<Vec<String>> {
    node(value, name)
        .and_then(|found| found.as_array())
        .map(|items| {
            items
                .iter()
                .map(|item| match item {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect()
        })
}

fn trimmed(value: &str) -> String {
    value.trim().to_owned()
}

fn take_500(value: &str) -> String {
    value.chars().take(500).collect()
}

fn distinct(values: Vec<i64>) -> Vec<i64> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for value in values {
        if seen.insert(value) {
            result.push(value);
        }
    }
    result
}

fn category(value: Option<String>) -> Option<String> {
    value.filter(|name| CATEGORIES.contains(&name.as_str()))
}

fn instant_key(value: &str) -> String {
    if value == NOW {
        "9999-12-31T00:00:00Z".to_owned()
    } else {
        value.to_owned()
    }
}

#[derive(Clone)]
struct TravelRow {
    id: i64,
    name: String,
    note: Option<String>,
    invite_code: String,
    status: String,
    creator_id: i64,
    created_at: String,
    ended_at: Option<String>,
}

#[derive(Clone)]
struct MemberRow {
    id: i64,
    travel_id: i64,
    user_id: i64,
}

#[derive(Clone)]
struct UserRow {
    id: i64,
    nickname: String,
    avatar_url: Option<String>,
}

#[derive(Clone)]
struct ExpenseRow {
    id: i64,
    travel_id: i64,
    author_id: i64,
    payer_id: i64,
    amount_cents: i64,
    category: String,
    note: String,
    created_at: String,
    updated_at: String,
    baseline_json: String,
}

#[derive(Clone)]
struct ShareRow {
    id: i64,
    expense_id: i64,
    user_id: i64,
    share_cents: i64,
}

#[derive(Clone)]
struct ImageRow {
    id: i64,
    expense_id: i64,
    url: String,
    sort_order: i64,
}

#[derive(Clone)]
struct EditRow {
    id: i64,
    expense_id: i64,
    travel_id: i64,
    editor_id: i64,
    before_json: String,
    after_json: String,
    status: String,
    resolved: bool,
}

struct Store {
    travels: Vec<TravelRow>,
    members: Vec<MemberRow>,
    users: Vec<UserRow>,
    expenses: Vec<ExpenseRow>,
    shares: Vec<ShareRow>,
    images: Vec<ImageRow>,
    edits: Vec<EditRow>,
    events: Vec<String>,
    subscribed: Vec<i64>,
    code_attempts: i64,
    collisions_left: i64,
    next: [i64; 7],
}

const TRAVEL: usize = 0;
const MEMBER: usize = 1;
const USER: usize = 2;
const EXPENSE: usize = 3;
const SHARE: usize = 4;
const IMAGE: usize = 5;
const EDIT: usize = 6;

impl Store {
    fn from_scenario(root: &Value) -> Store {
        let state = root.get("state").cloned().unwrap_or_else(|| json!({}));
        let mut store = Store {
            travels: Vec::new(),
            members: Vec::new(),
            users: Vec::new(),
            expenses: Vec::new(),
            shares: Vec::new(),
            images: Vec::new(),
            edits: Vec::new(),
            events: Vec::new(),
            subscribed: Vec::new(),
            code_attempts: 0,
            collisions_left: number(
                root.get("options").unwrap_or(&Value::Null),
                "codeCollisions",
            ),
            next: [1; 7],
        };
        for item in array(&state, "travels") {
            store.travels.push(TravelRow {
                id: number(&item, "id"),
                name: text(&item, "name").unwrap_or_default(),
                note: text(&item, "note"),
                invite_code: text(&item, "inviteCode").unwrap_or_default(),
                status: text(&item, "status").unwrap_or_else(|| "ACTIVE".to_owned()),
                creator_id: number(&item, "creatorId"),
                created_at: text(&item, "createdAt").unwrap_or_else(|| FIXED.to_owned()),
                ended_at: if node(&item, "ended")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
                {
                    Some(NOW.to_owned())
                } else {
                    text(&item, "endedAt")
                },
            });
        }
        for item in array(&state, "members") {
            store.members.push(MemberRow {
                id: number(&item, "id"),
                travel_id: number(&item, "travelId"),
                user_id: number(&item, "userId"),
            });
        }
        for item in array(&state, "users") {
            store.users.push(UserRow {
                id: number(&item, "id"),
                nickname: text(&item, "nickname").unwrap_or_default(),
                avatar_url: text(&item, "avatarUrl"),
            });
        }
        for item in array(&state, "expenses") {
            store.expenses.push(ExpenseRow {
                id: number(&item, "id"),
                travel_id: number(&item, "travelId"),
                author_id: number(&item, "authorId"),
                payer_id: number(&item, "payerId"),
                amount_cents: number(&item, "amountCents"),
                category: category(text(&item, "category")).unwrap_or_else(|| "OTHER".to_owned()),
                note: text(&item, "note").unwrap_or_default(),
                created_at: text(&item, "createdAt").unwrap_or_else(|| FIXED.to_owned()),
                updated_at: text(&item, "updatedAt").unwrap_or_else(|| FIXED.to_owned()),
                baseline_json: text(&item, "baselineJson").unwrap_or_default(),
            });
        }
        for item in array(&state, "shares") {
            store.shares.push(ShareRow {
                id: number(&item, "id"),
                expense_id: number(&item, "expenseId"),
                user_id: number(&item, "userId"),
                share_cents: number(&item, "shareCents"),
            });
        }
        for item in array(&state, "images") {
            store.images.push(ImageRow {
                id: number(&item, "id"),
                expense_id: number(&item, "expenseId"),
                url: text(&item, "url").unwrap_or_default(),
                sort_order: number(&item, "sortOrder"),
            });
        }
        for item in array(&state, "edits") {
            store.edits.push(EditRow {
                id: number(&item, "id"),
                expense_id: number(&item, "expenseId"),
                travel_id: number(&item, "travelId"),
                editor_id: number(&item, "editorId"),
                before_json: text(&item, "beforeJson").unwrap_or_default(),
                after_json: text(&item, "afterJson").unwrap_or_default(),
                status: text(&item, "status").unwrap_or_else(|| "PENDING".to_owned()),
                resolved: node(&item, "resolved")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false),
            });
        }
        store.next[TRAVEL] = store.travels.iter().map(|row| row.id).max().unwrap_or(0) + 1;
        store.next[MEMBER] = store.members.iter().map(|row| row.id).max().unwrap_or(0) + 1;
        store.next[USER] = store.users.iter().map(|row| row.id).max().unwrap_or(0) + 1;
        store.next[EXPENSE] = store.expenses.iter().map(|row| row.id).max().unwrap_or(0) + 1;
        store.next[SHARE] = store.shares.iter().map(|row| row.id).max().unwrap_or(0) + 1;
        store.next[IMAGE] = store.images.iter().map(|row| row.id).max().unwrap_or(0) + 1;
        store.next[EDIT] = store.edits.iter().map(|row| row.id).max().unwrap_or(0) + 1;
        for id in store.travels.iter().map(|row| row.id) {
            store.subscribed.push(id);
        }
        store.subscribed.push(number(root, "travelId"));
        store.subscribed = distinct(store.subscribed);
        store
    }

    fn next_id(&mut self, kind: usize) -> i64 {
        let id = self.next[kind];
        self.next[kind] += 1;
        id
    }

    fn add_expense(&mut self, row: ExpenseRow) -> i64 {
        let id = self.next_id(EXPENSE);
        let mut row = row;
        row.id = id;
        self.expenses.push(row);
        id
    }

    fn add_share(&mut self, expense_id: i64, user_id: i64, share_cents: i64) {
        let id = self.next_id(SHARE);
        self.shares.push(ShareRow {
            id,
            expense_id,
            user_id,
            share_cents,
        });
    }

    fn add_image(&mut self, expense_id: i64, url: String, sort_order: i64) {
        let id = self.next_id(IMAGE);
        self.images.push(ImageRow {
            id,
            expense_id,
            url,
            sort_order,
        });
    }

    fn add_edit(&mut self, row: EditRow) {
        let id = self.next_id(EDIT);
        let mut row = row;
        row.id = id;
        self.edits.push(row);
    }

    fn add_travel(&mut self, row: TravelRow) -> i64 {
        let id = self.next_id(TRAVEL);
        let mut row = row;
        row.id = id;
        self.travels.push(row);
        id
    }

    fn add_member(&mut self, travel_id: i64, user_id: i64) {
        let id = self.next_id(MEMBER);
        self.members.push(MemberRow {
            id,
            travel_id,
            user_id,
        });
    }

    fn put_expense(&mut self, row: &ExpenseRow) {
        if let Some(existing) = self.expenses.iter_mut().find(|item| item.id == row.id) {
            *existing = row.clone();
        }
    }

    fn open_edit_indexes(&self, expense_id: i64, statuses: &[&str]) -> Vec<usize> {
        self.edits
            .iter()
            .enumerate()
            .filter(|(_, edit)| {
                edit.expense_id == expense_id && statuses.contains(&edit.status.as_str())
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn generate_unique_code(&mut self) -> String {
        loop {
            self.code_attempts += 1;
            if self.collisions_left > 0 {
                self.collisions_left -= 1;
                continue;
            }
            break;
        }
        CODE_MARKER.to_owned()
    }

    fn push(&mut self, kind: &str, travel_id: i64, expense_id: Option<i64>, by_user_id: i64) {
        if !self.subscribed.contains(&travel_id) {
            return;
        }
        self.events.push(
            json!({
                "type": kind,
                "travelId": travel_id,
                "expenseId": expense_id,
                "editId": Value::Null,
                "byUserId": by_user_id,
                "toUserId": Value::Null,
            })
            .to_string(),
        );
    }

    fn snapshot(&self) -> Value {
        json!({
            "travels": self.travels.iter().map(|t| json!({
                "id": t.id, "name": t.name, "note": t.note, "inviteCode": t.invite_code,
                "status": t.status, "creatorId": t.creator_id, "createdAt": t.created_at,
                "endedAt": t.ended_at,
            })).collect::<Vec<_>>(),
            "members": self.members.iter().map(|m| json!({
                "id": m.id, "travelId": m.travel_id, "userId": m.user_id,
            })).collect::<Vec<_>>(),
            "users": self.users.iter().map(|u| json!({
                "id": u.id, "nickname": u.nickname, "avatarUrl": u.avatar_url,
            })).collect::<Vec<_>>(),
            "expenses": self.expenses.iter().map(|e| json!({
                "id": e.id, "travelId": e.travel_id, "authorId": e.author_id,
                "payerId": e.payer_id, "amountCents": e.amount_cents, "category": e.category,
                "note": e.note, "createdAt": e.created_at, "updatedAt": e.updated_at,
                "baselineJson": e.baseline_json,
            })).collect::<Vec<_>>(),
            "shares": self.shares.iter().map(|s| json!({
                "id": s.id, "expenseId": s.expense_id, "userId": s.user_id,
                "shareCents": s.share_cents,
            })).collect::<Vec<_>>(),
            "images": self.images.iter().map(|i| json!({
                "id": i.id, "expenseId": i.expense_id, "url": i.url,
                "sortOrder": i.sort_order,
            })).collect::<Vec<_>>(),
            "edits": self.edits.iter().map(|e| json!({
                "id": e.id, "expenseId": e.expense_id, "travelId": e.travel_id,
                "editorId": e.editor_id, "beforeJson": e.before_json, "afterJson": e.after_json,
                "status": e.status, "resolved": e.resolved,
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone)]
struct Snapshot {
    amount_cents: i64,
    payer_id: i64,
    category: String,
    shares: Vec<(i64, i64)>,
}

impl Snapshot {
    fn to_value(&self) -> Value {
        json!({
            "amountCents": self.amount_cents,
            "payerId": self.payer_id,
            "category": self.category,
            "shares": self.shares.iter().map(|(user_id, share_cents)| json!({
                "userId": user_id, "shareCents": share_cents,
            })).collect::<Vec<_>>(),
        })
    }
}

fn read_snapshot(json: &str) -> Result<Snapshot, Failure> {
    let value: Value =
        serde_json::from_str(json).map_err(|_| Failure::Other("JsonProcessingException"))?;
    let shares = node(&value, "shares")
        .and_then(|found| found.as_array())
        .ok_or(Failure::Other("JsonProcessingException"))?
        .iter()
        .map(|item| (number(item, "userId"), number(item, "shareCents")))
        .collect();
    Ok(Snapshot {
        amount_cents: number(&value, "amountCents"),
        payer_id: number(&value, "payerId"),
        category: text(&value, "category").unwrap_or_else(|| "OTHER".to_owned()),
        shares,
    })
}

fn require_user(user_id: i64) -> Result<i64, Failure> {
    if user_id == 0 {
        Err(api(401, "请先登录"))
    } else {
        Ok(user_id)
    }
}

fn require_active_member(
    store: &Store,
    travel_id: i64,
    user_id: i64,
    allow_ended: bool,
) -> Result<(), Failure> {
    if !store
        .members
        .iter()
        .any(|m| m.travel_id == travel_id && m.user_id == user_id)
    {
        return Err(api(403, "你不是该旅行的成员"));
    }
    if !allow_ended {
        let travel = store
            .travels
            .iter()
            .find(|t| t.id == travel_id)
            .ok_or(api(404, "旅行不存在"))?;
        if travel.status == "ENDED" {
            return Err(api(400, "旅行已结束"));
        }
    }
    Ok(())
}

fn require_members(store: &Store, travel_id: i64, ids: &[i64]) -> Result<(), Failure> {
    let members: HashSet<i64> = store
        .members
        .iter()
        .filter(|m| m.travel_id == travel_id)
        .map(|m| m.user_id)
        .collect();
    for id in ids {
        if !members.contains(id) {
            return Err(api(400, "存在非旅行成员的参与人"));
        }
    }
    Ok(())
}

fn expense_row(store: &Store, id: i64) -> Result<ExpenseRow, Failure> {
    store
        .expenses
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .ok_or(api(404, "记录不存在"))
}

fn travel_row(store: &Store, id: i64) -> Result<TravelRow, Failure> {
    store
        .travels
        .iter()
        .find(|t| t.id == id)
        .cloned()
        .ok_or(api(404, "旅行不存在"))
}

fn write_shares(store: &mut Store, expense_id: i64, amount: i64, participants: Vec<i64>) {
    let mut sorted = distinct(participants);
    sorted.sort();
    let count = sorted.len() as i64;
    let base = amount / count;
    let mut remainder = amount % count;
    for user_id in sorted {
        let extra = if remainder > 0 {
            remainder -= 1;
            1
        } else {
            0
        };
        store.add_share(expense_id, user_id, base + extra);
    }
}

fn clear_shares(store: &mut Store, expense_id: i64) {
    store.shares.retain(|share| share.expense_id != expense_id);
}

fn save_images(store: &mut Store, expense_id: i64, urls: Option<Vec<String>>) {
    for (index, url) in urls
        .unwrap_or_default()
        .into_iter()
        .filter(|url| !url.trim().is_empty())
        .take(2)
        .enumerate()
    {
        store.add_image(expense_id, url, index as i64);
    }
}

fn current_participants(store: &Store, expense_id: i64) -> Vec<i64> {
    store
        .shares
        .iter()
        .filter(|share| share.expense_id == expense_id)
        .map(|share| share.user_id)
        .collect()
}

fn current_snapshot(store: &Store, expense_id: i64) -> Result<Snapshot, Failure> {
    let expense = store
        .expenses
        .iter()
        .find(|e| e.id == expense_id)
        .ok_or(Failure::Other("NoSuchElementException"))?;
    let mut shares: Vec<(i64, i64)> = store
        .shares
        .iter()
        .filter(|share| share.expense_id == expense_id)
        .map(|share| (share.user_id, share.share_cents))
        .collect();
    shares.sort_by_key(|(user_id, _)| *user_id);
    Ok(Snapshot {
        amount_cents: expense.amount_cents,
        payer_id: expense.payer_id,
        category: expense.category.clone(),
        shares,
    })
}

fn expense_view(store: &Store, expense_id: i64) -> Result<Value, Failure> {
    let expense = expense_row(store, expense_id)?;
    let mut shares: Vec<&ShareRow> = store
        .shares
        .iter()
        .filter(|share| share.expense_id == expense_id)
        .collect();
    shares.sort_by_key(|share| share.user_id);
    let mut images: Vec<&ImageRow> = store
        .images
        .iter()
        .filter(|image| image.expense_id == expense_id)
        .collect();
    images.sort_by_key(|image| image.sort_order);
    let open_edit = store
        .edits
        .iter()
        .find(|edit| {
            edit.expense_id == expense_id && (edit.status == "PENDING" || edit.status == "DISPUTED")
        })
        .map(|edit| {
            json!({
                "editId": edit.id,
                "editorId": edit.editor_id,
                "status": edit.status,
                "before": read_snapshot(&edit.before_json)
                    .map(|snapshot| snapshot.to_value())
                    .unwrap_or(Value::Null),
                "after": read_snapshot(&edit.after_json)
                    .map(|snapshot| snapshot.to_value())
                    .unwrap_or(Value::Null),
            })
        });
    Ok(json!({
        "id": expense.id,
        "travelId": expense.travel_id,
        "authorId": expense.author_id,
        "payerId": expense.payer_id,
        "amountCents": expense.amount_cents,
        "category": expense.category,
        "note": expense.note,
        "createdAt": expense.created_at,
        "updatedAt": expense.updated_at,
        "shares": shares.iter().map(|share| json!({
            "userId": share.user_id, "shareCents": share.share_cents,
        })).collect::<Vec<_>>(),
        "images": images.iter().map(|image| image.url.clone()).collect::<Vec<_>>(),
        "openEdit": open_edit.unwrap_or(Value::Null),
    }))
}

fn member_briefs(store: &Store, travel_id: i64, creator_id: i64) -> Vec<Value> {
    store
        .members
        .iter()
        .filter(|member| member.travel_id == travel_id)
        .filter_map(|member| {
            store
                .users
                .iter()
                .find(|user| user.id == member.user_id)
                .map(|user| {
                    json!({
                        "userId": user.id,
                        "nickname": user.nickname,
                        "avatarUrl": user.avatar_url,
                        "isCreator": user.id == creator_id,
                    })
                })
        })
        .collect()
}

fn travel_dto(store: &Store, travel_id: i64, user_id: i64) -> Result<Value, Failure> {
    let travel = travel_row(store, travel_id)?;
    Ok(json!({
        "id": travel.id,
        "name": travel.name,
        "note": travel.note,
        "status": travel.status,
        "inviteCode": travel.invite_code,
        "amCreator": user_id == travel.creator_id,
        "createdAt": travel.created_at,
        "endedAt": travel.ended_at,
        "members": member_briefs(store, travel_id, travel.creator_id),
    }))
}

#[derive(Clone)]
struct Upsert {
    payer_id: Option<i64>,
    amount_cents: Option<i64>,
    category: Option<String>,
    note: Option<String>,
    participant_ids: Option<Vec<i64>>,
    image_urls: Option<Vec<String>>,
}

impl Upsert {
    fn from(value: &Value) -> Upsert {
        Upsert {
            payer_id: integer(value, "payerId"),
            amount_cents: integer(value, "amountCents"),
            category: category(text(value, "category")),
            note: text(value, "note"),
            participant_ids: longs(value, "participantIds"),
            image_urls: strings(value, "imageUrls"),
        }
    }

    fn account_edit(&self) -> AccountEdit {
        (
            self.amount_cents,
            self.payer_id,
            self.category.clone(),
            self.participant_ids.clone(),
        )
    }
}

type AccountEdit = (Option<i64>, Option<i64>, Option<String>, Option<Vec<i64>>);

fn account_is_empty(edit: &AccountEdit) -> bool {
    edit.0.is_none() && edit.1.is_none() && edit.2.is_none() && edit.3.is_none()
}

fn apply_account_edit(
    store: &mut Store,
    expense_id: i64,
    edit: &AccountEdit,
) -> Result<(), Failure> {
    let mut expense = expense_row(store, expense_id)?;
    if let Some(payer_id) = edit.1 {
        require_members(store, expense.travel_id, &[payer_id])?;
        expense.payer_id = payer_id;
    }
    if let Some(category) = &edit.2 {
        expense.category = category.clone();
    }
    if edit.0.is_some() || edit.3.is_some() {
        let new_amount = edit.0.unwrap_or(expense.amount_cents);
        if new_amount <= 0 {
            return Err(api(400, "金额必须大于 0"));
        }
        let participants = distinct(
            edit.3
                .clone()
                .unwrap_or_else(|| current_participants(store, expense_id)),
        );
        if participants.is_empty() {
            return Err(api(400, "至少要有一个参与人"));
        }
        require_members(store, expense.travel_id, &participants)?;
        expense.amount_cents = new_amount;
        store.put_expense(&expense);
        clear_shares(store, expense_id);
        write_shares(store, expense_id, new_amount, participants);
    } else {
        store.put_expense(&expense);
    }
    Ok(())
}

fn create_expense(
    store: &mut Store,
    travel_id: i64,
    req: &Upsert,
    user_id: i64,
) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    require_active_member(store, travel_id, user_id, false)?;
    let travel = travel_row(store, travel_id)?;
    if travel.status == "ENDED" {
        return Err(api(400, "旅行已结束，不能添加记录"));
    }
    let amount = req.amount_cents.ok_or(api(400, "金额不能为空"))?;
    if amount <= 0 {
        return Err(api(400, "金额必须大于 0"));
    }
    let payer_id = req.payer_id.unwrap_or(user_id);
    require_members(store, travel_id, &[payer_id])?;
    let requested = req.participant_ids.clone().unwrap_or_default();
    let participants = distinct(if requested.is_empty() {
        vec![payer_id]
    } else {
        requested
    });
    require_members(store, travel_id, &participants)?;
    let note = req
        .note
        .as_deref()
        .map(|value| take_500(&trimmed(value)))
        .unwrap_or_default();
    let expense_id = store.add_expense(ExpenseRow {
        id: 0,
        travel_id,
        author_id: user_id,
        payer_id,
        amount_cents: amount,
        category: req.category.clone().unwrap_or_else(|| "OTHER".to_owned()),
        note,
        created_at: NOW.to_owned(),
        updated_at: NOW.to_owned(),
        baseline_json: String::new(),
    });
    write_shares(store, expense_id, amount, participants);
    save_images(store, expense_id, req.image_urls.clone());
    let baseline = current_snapshot(store, expense_id)?.to_value().to_string();
    let mut expense = expense_row(store, expense_id)?;
    expense.baseline_json = baseline;
    store.put_expense(&expense);
    store.push("expense_created", travel_id, Some(expense_id), user_id);
    expense_view(store, expense_id)
}

fn list_expenses(store: &Store, travel_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    require_active_member(store, travel_id, user_id, true)?;
    let mut ids: Vec<i64> = store
        .expenses
        .iter()
        .filter(|expense| expense.travel_id == travel_id)
        .map(|expense| expense.id)
        .collect();
    ids.sort_by(|left, right| right.cmp(left));
    let mut views = Vec::new();
    for id in ids {
        views.push(expense_view(store, id)?);
    }
    Ok(Value::Array(views))
}

fn pending_approvals(store: &Store, travel_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    require_active_member(store, travel_id, user_id, true)?;
    let mut result = Vec::new();
    let edits: Vec<EditRow> = store
        .edits
        .iter()
        .filter(|edit| {
            edit.travel_id == travel_id && (edit.status == "PENDING" || edit.status == "DISPUTED")
        })
        .cloned()
        .collect();
    for edit in edits.into_iter().filter(|edit| edit.status == "PENDING") {
        let Some(expense) = store.expenses.iter().find(|e| e.id == edit.expense_id) else {
            continue;
        };
        if expense.author_id != user_id {
            continue;
        }
        let before = read_snapshot(&edit.before_json)?.to_value();
        let after = read_snapshot(&edit.after_json)?.to_value();
        result.push(json!({
            "editId": edit.id,
            "expenseId": expense.id,
            "editorId": edit.editor_id,
            "before": before,
            "after": after,
            "expense": expense_view(store, expense.id)?,
        }));
    }
    Ok(Value::Array(result))
}

fn update_expense(
    store: &mut Store,
    expense_id: i64,
    req: &Upsert,
    user_id: i64,
) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let expense = expense_row(store, expense_id)?;
    require_active_member(store, expense.travel_id, user_id, false)?;
    let travel = store
        .travels
        .iter()
        .find(|t| t.id == expense.travel_id)
        .ok_or(Failure::Other("NoSuchElementException"))?;
    if travel.status == "ENDED" {
        return Err(api(400, "旅行已结束，记录只读"));
    }
    let is_author = expense.author_id == user_id;
    let account = req.account_edit();
    if !is_author {
        if (req.note.as_deref().is_some()
            && trimmed(req.note.as_deref().unwrap_or_default()) != expense.note)
            || req.image_urls.is_some()
        {
            return Err(api(403, "只有作者可以修改备注和图片"));
        }
        if account_is_empty(&account) {
            return Err(api(400, "没有可修改的内容"));
        }
        let before = read_snapshot(&expense.baseline_json)?
            .to_value()
            .to_string();
        apply_account_edit(store, expense_id, &account)?;
        let after = current_snapshot(store, expense_id)?.to_value().to_string();
        let open = store.open_edit_indexes(expense_id, &["PENDING", "DISPUTED"]);
        if open.is_empty() {
            let travel_id = expense.travel_id;
            store.add_edit(EditRow {
                id: 0,
                expense_id,
                travel_id,
                editor_id: user_id,
                before_json: before,
                after_json: after,
                status: "PENDING".to_owned(),
                resolved: false,
            });
        } else {
            let index = open[0];
            store.edits[index].editor_id = user_id;
            store.edits[index].after_json = after;
            if store.edits[index].status == "DISPUTED" {
                store.edits[index].status = "PENDING".to_owned();
            }
        }
        let mut updated = expense_row(store, expense_id)?;
        updated.updated_at = NOW.to_owned();
        store.put_expense(&updated);
    } else {
        if let Some(note) = &req.note {
            let mut row = expense_row(store, expense_id)?;
            row.note = take_500(&trimmed(note));
            store.put_expense(&row);
        }
        if let Some(urls) = &req.image_urls {
            store.images.retain(|image| image.expense_id != expense_id);
            save_images(store, expense_id, Some(urls.clone()));
        }
        if account_is_empty(&account) {
            let mut row = expense_row(store, expense_id)?;
            row.updated_at = NOW.to_owned();
            store.put_expense(&row);
        } else {
            apply_account_edit(store, expense_id, &account)?;
            let open = store.open_edit_indexes(expense_id, &["PENDING", "DISPUTED"]);
            for index in open {
                store.edits[index].status = "WITHDRAWN".to_owned();
                store.edits[index].resolved = true;
            }
            let baseline = current_snapshot(store, expense_id)?.to_value().to_string();
            let mut row = expense_row(store, expense_id)?;
            row.baseline_json = baseline;
            row.updated_at = NOW.to_owned();
            store.put_expense(&row);
        }
    }
    let travel_id = expense_row(store, expense_id)?.travel_id;
    store.push(
        if is_author {
            "expense_updated"
        } else {
            "expense_edited"
        },
        travel_id,
        Some(expense_id),
        user_id,
    );
    expense_view(store, expense_id)
}

fn owned_expense_for_approval(
    store: &Store,
    expense_id: i64,
    user_id: i64,
) -> Result<ExpenseRow, Failure> {
    let expense = expense_row(store, expense_id)?;
    require_active_member(store, expense.travel_id, user_id, true)?;
    if expense.author_id != user_id {
        return Err(api(403, "只有原作者可以处理追认"));
    }
    Ok(expense)
}

fn approve_expense(store: &mut Store, expense_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let expense = owned_expense_for_approval(store, expense_id, user_id)?;
    for index in store.open_edit_indexes(expense_id, &["PENDING", "DISPUTED"]) {
        store.edits[index].status = "APPROVED".to_owned();
        store.edits[index].resolved = true;
    }
    let baseline = current_snapshot(store, expense_id)?.to_value().to_string();
    let mut row = expense_row(store, expense_id)?;
    row.baseline_json = baseline;
    store.put_expense(&row);
    store.push(
        "expense_approved",
        expense.travel_id,
        Some(expense.id),
        user_id,
    );
    Ok(json!({ "ok": "true" }))
}

fn dispute_expense(store: &mut Store, expense_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let expense = owned_expense_for_approval(store, expense_id, user_id)?;
    let open = store.open_edit_indexes(expense_id, &["PENDING"]);
    if open.is_empty() {
        return Err(api(400, "没有待处理的修改"));
    }
    for index in open {
        store.edits[index].status = "DISPUTED".to_owned();
        store.edits[index].resolved = true;
    }
    store.push(
        "expense_disputed",
        expense.travel_id,
        Some(expense.id),
        user_id,
    );
    Ok(json!({ "ok": "true" }))
}

fn withdraw_expense(store: &mut Store, expense_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let expense = expense_row(store, expense_id)?;
    require_active_member(store, expense.travel_id, user_id, true)?;
    let open = store.open_edit_indexes(expense_id, &["PENDING", "DISPUTED"]);
    if open.is_empty() {
        return Err(api(400, "没有可撤回的修改"));
    }
    if !open
        .iter()
        .any(|index| store.edits[*index].editor_id == user_id)
    {
        return Err(api(403, "只有修改人可以撤回"));
    }
    let baseline = read_snapshot(&expense.baseline_json)?;
    let mut row = expense_row(store, expense_id)?;
    row.amount_cents = baseline.amount_cents;
    row.payer_id = baseline.payer_id;
    row.category = baseline.category.clone();
    row.updated_at = NOW.to_owned();
    store.put_expense(&row);
    clear_shares(store, expense_id);
    for (user_id, share_cents) in baseline.shares {
        store.add_share(expense_id, user_id, share_cents);
    }
    for index in open {
        store.edits[index].status = "WITHDRAWN".to_owned();
        store.edits[index].resolved = true;
    }
    store.push(
        "expense_withdrawn",
        expense.travel_id,
        Some(expense_id),
        user_id,
    );
    Ok(json!({ "ok": "true" }))
}

fn delete_expense(store: &mut Store, expense_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let expense = expense_row(store, expense_id)?;
    require_active_member(store, expense.travel_id, user_id, false)?;
    if expense.author_id != user_id {
        return Err(api(403, "只有作者可以删除这条记录"));
    }
    store.shares.retain(|share| share.expense_id != expense_id);
    store.images.retain(|image| image.expense_id != expense_id);
    for index in store.open_edit_indexes(expense_id, &["PENDING", "DISPUTED"]) {
        store.edits[index].status = "WITHDRAWN".to_owned();
        store.edits[index].resolved = true;
    }
    store.expenses.retain(|item| item.id != expense_id);
    store.push(
        "expense_deleted",
        expense.travel_id,
        Some(expense_id),
        user_id,
    );
    Ok(json!({ "ok": "true" }))
}

fn plan_transfers(net: &[(i64, i64)]) -> Vec<Value> {
    let mut creditors: Vec<(i64, i64)> = net
        .iter()
        .filter(|(_, amount)| *amount > 0)
        .map(|(id, amount)| (*id, *amount))
        .collect();
    let mut debtors: Vec<(i64, i64)> = net
        .iter()
        .filter(|(_, amount)| *amount < 0)
        .map(|(id, amount)| (*id, -*amount))
        .collect();
    let mut result = Vec::new();
    let mut ci = 0;
    let mut di = 0;
    while ci < creditors.len() && di < debtors.len() {
        let amount = creditors[ci].1.min(debtors[di].1);
        if amount > 0 {
            result.push(json!({
                "fromUserId": debtors[di].0,
                "toUserId": creditors[ci].0,
                "amountCents": amount,
            }));
        }
        creditors[ci].1 -= amount;
        debtors[di].1 -= amount;
        if creditors[ci].1 == 0 {
            ci += 1;
        }
        if debtors[di].1 == 0 {
            di += 1;
        }
    }
    result
}

fn settlement(store: &Store, travel_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    if !store
        .members
        .iter()
        .any(|member| member.travel_id == travel_id && member.user_id == user_id)
    {
        return Err(api(403, "你不是该旅行的成员"));
    }
    travel_row(store, travel_id)?;
    let mut members: Vec<(i64, String, Option<String>)> = Vec::new();
    for member in store.members.iter().filter(|m| m.travel_id == travel_id) {
        if let Some(user) = store.users.iter().find(|u| u.id == member.user_id)
            && !members.iter().any(|(id, _, _)| *id == user.id)
        {
            members.push((user.id, user.nickname.clone(), user.avatar_url.clone()));
        }
    }
    let member_ids: Vec<i64> = members.iter().map(|(id, _, _)| *id).collect();
    let expenses: Vec<ExpenseRow> = store
        .expenses
        .iter()
        .filter(|expense| expense.travel_id == travel_id)
        .cloned()
        .collect();
    let expense_ids: HashSet<i64> = expenses.iter().map(|expense| expense.id).collect();
    let shares: Vec<&ShareRow> = store
        .shares
        .iter()
        .filter(|share| expense_ids.contains(&share.expense_id))
        .collect();
    let mut net: Vec<i64> = vec![0; member_ids.len()];
    let mut paid: Vec<Vec<i64>> = vec![vec![0; CATEGORIES.len()]; member_ids.len()];
    let mut owed: Vec<Vec<i64>> = vec![vec![0; CATEGORIES.len()]; member_ids.len()];
    for expense in &expenses {
        if let Some(index) = member_ids.iter().position(|id| *id == expense.payer_id) {
            net[index] += expense.amount_cents;
            if let Some(cat) = CATEGORIES.iter().position(|name| *name == expense.category) {
                paid[index][cat] += expense.amount_cents;
            }
        }
    }
    for share in shares {
        let Some(expense) = expenses.iter().find(|e| e.id == share.expense_id) else {
            continue;
        };
        if let Some(index) = member_ids.iter().position(|id| *id == share.user_id) {
            net[index] -= share.share_cents;
            if let Some(cat) = CATEGORIES.iter().position(|name| *name == expense.category) {
                owed[index][cat] += share.share_cents;
            }
        }
    }
    let mut balances: Vec<usize> = (0..members.len()).collect();
    balances.sort_by(|left, right| net[*right].cmp(&net[*left]));
    let balances: Vec<Value> = balances
        .into_iter()
        .map(|index| {
            json!({
                "userId": members[index].0,
                "nickname": members[index].1,
                "avatarUrl": members[index].2,
                "netCents": net[index],
            })
        })
        .collect();
    let breakdown: Vec<Value> = members
        .iter()
        .enumerate()
        .map(|(index, (id, nickname, _))| {
            let categories: Vec<Value> = CATEGORIES
                .iter()
                .enumerate()
                .map(|(cat, name)| {
                    json!({
                        "category": name,
                        "paidCents": paid[index][cat],
                        "owedCents": owed[index][cat],
                    })
                })
                .filter(|entry| {
                    entry["paidCents"].as_i64().unwrap_or(0) != 0
                        || entry["owedCents"].as_i64().unwrap_or(0) != 0
                })
                .collect();
            json!({ "userId": id, "nickname": nickname, "categories": categories })
        })
        .collect();
    let net_pairs: Vec<(i64, i64)> = member_ids
        .iter()
        .zip(net.iter())
        .map(|(id, amount)| (*id, *amount))
        .collect();
    Ok(json!({
        "members": balances,
        "transfers": plan_transfers(&net_pairs),
        "breakdown": breakdown,
        "totalCents": expenses.iter().map(|expense| expense.amount_cents).sum::<i64>(),
        "expenseCount": expenses.len(),
    }))
}

fn owned_travel(store: &Store, travel_id: i64, user_id: i64) -> Result<TravelRow, Failure> {
    let travel = travel_row(store, travel_id)?;
    if travel.creator_id != user_id {
        return Err(api(403, "只有创建者可以执行此操作"));
    }
    Ok(travel)
}

fn create_travel(
    store: &mut Store,
    name: Option<String>,
    note: Option<String>,
    user_id: i64,
) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let name = name.ok_or(Failure::Other("NullPointerException"))?;
    if name.trim().is_empty() {
        return Err(api(400, "旅行名称不能为空"));
    }
    let note = note
        .map(|value| trimmed(&value))
        .filter(|value| !value.is_empty());
    let travel_id = store.add_travel(TravelRow {
        id: 0,
        name: trimmed(&name),
        note,
        invite_code: String::new(),
        status: "ACTIVE".to_owned(),
        creator_id: user_id,
        created_at: NOW.to_owned(),
        ended_at: None,
    });
    let code = store.generate_unique_code();
    if let Some(travel) = store.travels.iter_mut().find(|t| t.id == travel_id) {
        travel.invite_code = code;
    }
    store.add_member(travel_id, user_id);
    travel_dto(store, travel_id, user_id)
}

fn join_travel(store: &mut Store, code: Option<String>, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let code = code.ok_or(Failure::Other("NullPointerException"))?;
    let normalized = trimmed(&code).to_uppercase();
    let travel = store
        .travels
        .iter()
        .find(|t| t.invite_code == normalized)
        .cloned()
        .ok_or(api(404, "邀请码无效"))?;
    if travel.status == "ENDED" {
        return Err(api(400, "旅行已结束，无法加入"));
    }
    if !store
        .members
        .iter()
        .any(|m| m.travel_id == travel.id && m.user_id == user_id)
    {
        store.add_member(travel.id, user_id);
        store.push("travel_updated", travel.id, None, user_id);
    }
    travel_dto(store, travel.id, user_id)
}

fn my_travels(store: &Store, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    let mut rows: Vec<(TravelRow, Vec<Value>)> = Vec::new();
    for member in store.members.iter().filter(|m| m.user_id == user_id) {
        let travel = store
            .travels
            .iter()
            .find(|t| t.id == member.travel_id)
            .cloned()
            .ok_or(Failure::Other("NoSuchElementException"))?;
        rows.push((
            travel.clone(),
            member_briefs(store, travel.id, travel.creator_id),
        ));
    }
    rows.sort_by(|left, right| {
        let ended_left = left.0.status == "ENDED";
        let ended_right = right.0.status == "ENDED";
        ended_left
            .cmp(&ended_right)
            .then_with(|| instant_key(&left.0.created_at).cmp(&instant_key(&right.0.created_at)))
    });
    let result: Vec<Value> = rows
        .iter()
        .map(|(travel, members)| {
            json!({
                "id": travel.id,
                "name": travel.name,
                "note": travel.note,
                "status": travel.status,
                "inviteCode": travel.invite_code,
                "amCreator": travel.creator_id == user_id,
                "createdAt": travel.created_at,
                "endedAt": travel.ended_at,
                "members": members,
            })
        })
        .collect();
    Ok(Value::Array(result))
}

fn update_travel(
    store: &mut Store,
    travel_id: i64,
    name: Option<String>,
    note: Option<String>,
    user_id: i64,
) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    owned_travel(store, travel_id, user_id)?;
    if let Some(name) = name {
        let trimmed = trimmed(&name);
        if !trimmed.is_empty()
            && let Some(travel) = store.travels.iter_mut().find(|t| t.id == travel_id)
        {
            travel.name = trimmed;
        }
    }
    if let Some(note) = note {
        let trimmed = trimmed(&note);
        if let Some(travel) = store.travels.iter_mut().find(|t| t.id == travel_id) {
            travel.note = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        }
    }
    travel_dto(store, travel_id, user_id)
}

fn regenerate_invite_code(
    store: &mut Store,
    travel_id: i64,
    user_id: i64,
) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    owned_travel(store, travel_id, user_id)?;
    let code = store.generate_unique_code();
    if let Some(travel) = store.travels.iter_mut().find(|t| t.id == travel_id) {
        travel.invite_code = code;
    }
    travel_dto(store, travel_id, user_id)
}

fn end_travel(store: &mut Store, travel_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    owned_travel(store, travel_id, user_id)?;
    if let Some(travel) = store.travels.iter_mut().find(|t| t.id == travel_id) {
        if travel.status == "ENDED" {
            return Err(api(400, "旅行已结束"));
        }
        travel.status = "ENDED".to_owned();
        travel.ended_at = Some(NOW.to_owned());
    }
    store.push("travel_ended", travel_id, None, user_id);
    travel_dto(store, travel_id, user_id)
}

fn delete_travel(store: &mut Store, travel_id: i64, user_id: i64) -> Result<Value, Failure> {
    let user_id = require_user(user_id)?;
    owned_travel(store, travel_id, user_id)?;
    let expense_ids: HashSet<i64> = store
        .expenses
        .iter()
        .filter(|expense| expense.travel_id == travel_id)
        .map(|expense| expense.id)
        .collect();
    if !expense_ids.is_empty() {
        store
            .edits
            .retain(|edit| !expense_ids.contains(&edit.expense_id));
        store
            .images
            .retain(|image| !expense_ids.contains(&image.expense_id));
        store
            .shares
            .retain(|share| !expense_ids.contains(&share.expense_id));
        store
            .expenses
            .retain(|expense| !expense_ids.contains(&expense.id));
    }
    store.members.retain(|member| member.travel_id != travel_id);
    store.travels.retain(|travel| travel.id != travel_id);
    store.push("travel_deleted", travel_id, None, user_id);
    Ok(json!({ "deleted": "true" }))
}

fn execute(action: &str, root: &Value, store: &mut Store) -> Result<Value, Failure> {
    let req = root.get("req").cloned().unwrap_or_else(|| json!({}));
    let travel_id = number(root, "travelId");
    let expense_id = number(root, "expenseId");
    let user_id = number(root, "userId");
    match action {
        "expense.create" => create_expense(store, travel_id, &Upsert::from(&req), user_id),
        "expense.list" => list_expenses(store, travel_id, user_id),
        "expense.detail" => {
            require_user(user_id)?;
            let expense = expense_row(store, expense_id)?;
            require_active_member(store, expense.travel_id, user_id, true)?;
            expense_view(store, expense_id)
        }
        "expense.approvals" => pending_approvals(store, travel_id, user_id),
        "expense.update" => update_expense(store, expense_id, &Upsert::from(&req), user_id),
        "expense.approve" => approve_expense(store, expense_id, user_id),
        "expense.dispute" => dispute_expense(store, expense_id, user_id),
        "expense.withdraw" => withdraw_expense(store, expense_id, user_id),
        "expense.delete" => delete_expense(store, expense_id, user_id),
        "settlement.get" => settlement(store, travel_id, user_id),
        "travel.create" => create_travel(store, text(&req, "name"), text(&req, "note"), user_id),
        "travel.join" => join_travel(store, text(&req, "code"), user_id),
        "travel.list" => my_travels(store, user_id),
        "travel.detail" => {
            require_user(user_id)?;
            if !store
                .members
                .iter()
                .any(|member| member.travel_id == travel_id && member.user_id == user_id)
            {
                return Err(api(403, "你不是该旅行的成员"));
            }
            travel_row(store, travel_id)?;
            travel_dto(store, travel_id, user_id)
        }
        "travel.update" => update_travel(
            store,
            travel_id,
            text(&req, "name"),
            text(&req, "note"),
            user_id,
        ),
        "travel.regenerate" => regenerate_invite_code(store, travel_id, user_id),
        "travel.end" => end_travel(store, travel_id, user_id),
        "travel.delete" => delete_travel(store, travel_id, user_id),
        _ => Ok(json!({ "error": "unknown-action" })),
    }
}

/// Port of `runDomain` (`harness/src/main/kotlin/com/aacheck/domain/DomainFacade.kt`).
pub fn run_domain(scenario: String) -> Result<String, String> {
    let root: Value = match serde_json::from_str(&scenario) {
        Ok(value) => value,
        Err(_) => return Ok(BAD.to_owned()),
    };
    if !root.is_object() {
        return Ok(BAD.to_owned());
    }
    let Some(action) = text(&root, "action") else {
        return Ok(BAD.to_owned());
    };
    if !ACTIONS.contains(&action.as_str()) {
        return Ok(UNKNOWN.to_owned());
    }
    let mut store = Store::from_scenario(&root);
    let output = match execute(&action, &root, &mut store) {
        Ok(result) => json!({
            "result": result,
            "state": store.snapshot(),
            "events": store.events,
            "codeAttempts": store.code_attempts,
        }),
        Err(Failure::Api(status, message)) => {
            json!({ "error": "ApiException", "status": status, "message": message })
        }
        Err(Failure::Other(kind)) => json!({ "error": "other", "type": kind }),
    };
    Ok(output.to_string())
}

/// Rust-only entry point for the HTTP front door: it builds the same scenario from database
/// rows and the request, so the front door takes the ported `result` (or the projected error).
pub fn http_scenario(
    action: &str,
    user_id: i64,
    travel_id: i64,
    expense_id: i64,
    req: Value,
    state: Value,
) -> String {
    json!({
        "action": action,
        "userId": user_id,
        "travelId": travel_id,
        "expenseId": expense_id,
        "req": req,
        "state": state,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_give_the_remainder_to_the_first_user_ids() {
        let mut store = Store::from_scenario(&json!({}));
        write_shares(&mut store, 1, 1001, vec![3, 1, 2]);
        let values: Vec<i64> = store.shares.iter().map(|share| share.share_cents).collect();
        assert_eq!(values, vec![334, 334, 333]);
        assert_eq!(
            store
                .shares
                .iter()
                .map(|share| share.user_id)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn transfers_match_the_greedy_creditor_debtor_order() {
        let transfers = plan_transfers(&[(1, -500), (2, 1000), (3, -500)]);
        assert_eq!(transfers.len(), 2);
        assert_eq!(transfers[0]["fromUserId"], 1);
        assert_eq!(transfers[0]["toUserId"], 2);
        assert_eq!(transfers[0]["amountCents"], 500);
        assert_eq!(transfers[1]["fromUserId"], 3);
    }

    #[test]
    fn note_is_trimmed_and_truncated() {
        let note = format!("  {}  ", "字".repeat(600));
        assert_eq!(take_500(&trimmed(&note)).chars().count(), 500);
    }

    #[test]
    fn unknown_scenarios_are_stable() {
        assert_eq!(run_domain("not json".to_owned()), Ok(BAD.to_owned()));
        assert_eq!(
            run_domain(r#"{"action":"nope"}"#.to_owned()),
            Ok(UNKNOWN.to_owned())
        );
    }
}
