use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::helpscout::{HsChat, HsChatEvent, HsChatParticipant};

const FETCHED_CHAT_EVENT: &str = "chat.fetched";

pub(crate) fn apply_m059_beacon_chats(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS beacon_chats (
            chat_id            TEXT PRIMARY KEY,
            beacon_id          TEXT,
            mailbox_remote_id  INTEGER NOT NULL DEFAULT 0,
            customer_remote_id INTEGER,
            customer_name      TEXT,
            assignee_remote_id INTEGER,
            assignee_name      TEXT,
            preview            TEXT,
            state              TEXT NOT NULL DEFAULT 'open',
            created_at         TEXT,
            ended_at           TEXT,
            last_event_at      TEXT,
            raw_json           TEXT,
            conversation_remote_id INTEGER,
            conversation_number    INTEGER
        );
        CREATE TABLE IF NOT EXISTS beacon_chat_messages (
            chat_id     TEXT NOT NULL,
            message_id  TEXT NOT NULL,
            direction   TEXT NOT NULL DEFAULT 'customer',
            sender_name TEXT,
            text        TEXT,
            created_at  TEXT,
            PRIMARY KEY (chat_id, message_id)
        );
        CREATE INDEX IF NOT EXISTS idx_beacon_chats_state
            ON beacon_chats (state, last_event_at DESC);",
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct MirrorChat {
    pub chat_id: String,
    pub beacon_id: Option<String>,
    pub mailbox_remote_id: i64,
    pub customer_remote_id: Option<i64>,
    pub customer_name: Option<String>,
    pub assignee_remote_id: Option<i64>,
    pub assignee_name: Option<String>,
    pub preview: Option<String>,
    pub state: String,
    pub created_at: Option<String>,
    pub ended_at: Option<String>,
    pub last_event_at: Option<String>,
    pub conversation_remote_id: Option<i64>,
    pub conversation_number: Option<i64>,
}

impl MirrorChat {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.state != "ended"
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MirrorMessage {
    pub chat_id: String,
    pub message_id: String,
    pub direction: String,
    pub sender_name: Option<String>,
    pub text: Option<String>,
    pub created_at: Option<String>,
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(str::to_string)
}

fn parse_participant(v: &Value) -> Option<HsChatParticipant> {
    let remote_id = v.get("id").and_then(|x| x.as_i64())?;
    Some(HsChatParticipant {
        remote_id,
        first: opt_str(v, "first").or_else(|| opt_str(v, "firstName")),
        last: opt_str(v, "last").or_else(|| opt_str(v, "lastName")),
        email: opt_str(v, "email"),
    })
}

fn event_list(v: &Value) -> Vec<Value> {
    v.pointer("/_embedded/events")
        .or_else(|| v.get("events"))
        .or_else(|| v.get("threads"))
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default()
}

fn event_action(event: &Value) -> &str {
    event
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn chat_ended_at(v: &Value, events: &[Value]) -> Option<String> {
    opt_str(v, "endedAt").or_else(|| {
        events
            .iter()
            .rev()
            .find(|e| event_action(e) == "chat-ended")
            .and_then(|e| opt_str(e, "createdAt"))
    })
}

fn chat_is_ended(v: &Value, events: &[Value]) -> bool {
    opt_str(v, "state").as_deref() == Some("ended")
        || events.iter().any(|e| event_action(e) == "chat-ended")
}

#[must_use]
pub(crate) fn parse_chat_object(v: &Value) -> Option<HsChat> {
    let id = v.get("id").and_then(|x| x.as_str())?.to_string();
    if id.is_empty() {
        return None;
    }
    let events = event_list(v);
    Some(HsChat {
        id,
        beacon_id: opt_str(v, "beaconId"),
        mailbox_id: v.get("mailboxId").and_then(|x| x.as_i64()).unwrap_or(0),
        customer: v.get("customer").and_then(parse_participant),
        assignee: v.get("assignee").and_then(parse_participant),
        state: if chat_is_ended(v, &events) {
            "ended".to_string()
        } else {
            opt_str(v, "state").unwrap_or_else(|| "open".to_string())
        },
        preview: opt_str(v, "preview"),
        created_at: opt_str(v, "createdAt"),
        ended_at: chat_ended_at(v, &events),
        conversation_remote_id: v
            .get("conversationId")
            .or_else(|| v.get("conversation").and_then(|c| c.get("id")))
            .and_then(|x| x.as_i64()),
        events,
    })
}

#[must_use]
pub(crate) fn parse_chat_event(event_type: &str, payload: &Value) -> Option<HsChatEvent> {
    let chat_value = payload
        .get("chat")
        .filter(|c| c.get("id").is_some_and(|i| i.as_str().is_some()))
        .unwrap_or(payload);
    parse_chat_object(chat_value).map(|chat| HsChatEvent {
        event_type: event_type.to_string(),
        chat,
    })
}

pub fn ingest_event(conn: &Connection, event_type: &str, payload: &Value) -> Result<()> {
    let Some(event) = parse_chat_event(event_type, payload) else {
        return Err(Error::Validation(format!(
            "{event_type}: payload carries no chat object (string id)"
        )));
    };
    store_chat(conn, &event)
}

pub fn store_fetched_chat(conn: &Connection, chat: &HsChat) -> Result<()> {
    store_chat(
        conn,
        &HsChatEvent {
            event_type: FETCHED_CHAT_EVENT.to_string(),
            chat: chat.clone(),
        },
    )
}

fn store_chat(conn: &Connection, event: &HsChatEvent) -> Result<()> {
    let chat = &event.chat;
    let ended = event.event_type == "beacon.chat.ended" || chat.state == "ended";
    let state = if ended { "ended" } else { "open" };
    let preview = chat
        .preview
        .clone()
        .or_else(|| last_message_text(chat))
        .or_else(|| chat.customer.as_ref().map(|c| c.name()));
    let last_event_at = chat
        .events
        .iter()
        .rev()
        .find_map(|e| opt_str(e, "createdAt"))
        .or_else(|| chat.ended_at.clone())
        .or_else(|| chat.created_at.clone())
        .unwrap_or_else(|| crate::timefmt::rfc3339(jiff::Timestamp::now()));
    conn.execute(
        "INSERT INTO beacon_chats (
            chat_id, beacon_id, mailbox_remote_id, customer_remote_id, customer_name,
            assignee_remote_id, assignee_name, preview, state, created_at, ended_at,
            last_event_at, raw_json, conversation_remote_id, conversation_number
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
        ON CONFLICT(chat_id) DO UPDATE SET
            beacon_id = excluded.beacon_id,
            mailbox_remote_id = excluded.mailbox_remote_id,
            customer_remote_id = excluded.customer_remote_id,
            customer_name = excluded.customer_name,
            assignee_remote_id = excluded.assignee_remote_id,
            assignee_name = excluded.assignee_name,
            preview = excluded.preview,
            state = CASE WHEN excluded.state = 'ended' THEN 'ended'
                         ELSE beacon_chats.state END,
            ended_at = COALESCE(excluded.ended_at, beacon_chats.ended_at),
            last_event_at = excluded.last_event_at,
            raw_json = excluded.raw_json,
            conversation_remote_id =
                COALESCE(excluded.conversation_remote_id, beacon_chats.conversation_remote_id),
            conversation_number =
                COALESCE(excluded.conversation_number, beacon_chats.conversation_number)",
        params![
            chat.id,
            chat.beacon_id,
            chat.mailbox_id,
            chat.customer.as_ref().map(|c| c.remote_id),
            chat.customer.as_ref().map(|c| c.name()),
            chat.assignee.as_ref().map(|a| a.remote_id),
            chat.assignee.as_ref().map(|a| a.name()),
            preview,
            state,
            chat.created_at,
            chat.ended_at,
            last_event_at,
            serde_json::to_string(chat).unwrap_or_default(),
            chat.conversation_remote_id,
            Option::<i64>::None,
        ],
    )?;
    record_event_messages(conn, chat)
}

fn event_text(event: &Value) -> Option<String> {
    opt_str(event, "body")
        .or_else(|| opt_str(event, "text"))
        .filter(|t| !t.trim().is_empty())
}

fn last_message_text(chat: &HsChat) -> Option<String> {
    chat.events.iter().rev().find_map(event_text)
}

fn event_message_id(event: &Value) -> Option<String> {
    opt_str(event, "id")
        .or_else(|| {
            event
                .get("id")
                .and_then(|x| x.as_i64())
                .map(|n| n.to_string())
        })
        .filter(|s| !s.is_empty())
}

fn event_direction(event: &Value) -> &'static str {
    let kind = format!(
        "{} {}",
        opt_str(event, "type").unwrap_or_default(),
        opt_str(event, "action").unwrap_or_default()
    );
    if kind.contains("customer") {
        return "customer";
    }
    if kind.contains("agent") {
        return "agent";
    }
    if opt_str(event, "type").as_deref() == Some("note") {
        return "note";
    }
    match event.pointer("/author/type").and_then(Value::as_str) {
        Some("customer") => "customer",
        Some("user") | Some("agent") => "agent",
        _ => "system",
    }
}

fn event_author_name(event: &Value) -> Option<String> {
    let author = event.get("author").and_then(|author| match author {
        Value::String(_) => opt_str(event, "author"),
        participant => parse_participant(participant).map(|p| p.name()),
    });
    author.filter(|name| !name.is_empty())
}

fn record_event_messages(conn: &Connection, chat: &HsChat) -> Result<()> {
    for event in &chat.events {
        let Some(text) = event_text(event) else {
            continue;
        };
        let Some(message_id) = event_message_id(event) else {
            continue;
        };
        conn.execute(
            "INSERT OR IGNORE INTO beacon_chat_messages
                (chat_id, message_id, direction, sender_name, text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                chat.id,
                message_id,
                event_direction(event),
                event_author_name(event),
                text,
                opt_str(event, "createdAt"),
            ],
        )?;
    }
    Ok(())
}

pub fn list_chats(conn: &Connection, include_ended: bool) -> Result<Vec<MirrorChat>> {
    let filter = if include_ended {
        String::new()
    } else {
        "WHERE state != 'ended'".to_string()
    };
    let sql = format!(
        "SELECT chat_id, beacon_id, mailbox_remote_id, customer_remote_id, customer_name,
                assignee_remote_id, assignee_name, preview, state, created_at, ended_at,
                last_event_at, conversation_remote_id, conversation_number
           FROM beacon_chats {filter}
          ORDER BY (state = 'ended'), last_event_at DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(MirrorChat {
                chat_id: r.get(0)?,
                beacon_id: r.get(1)?,
                mailbox_remote_id: r.get(2)?,
                customer_remote_id: r.get(3)?,
                customer_name: r.get(4)?,
                assignee_remote_id: r.get(5)?,
                assignee_name: r.get(6)?,
                preview: r.get(7)?,
                state: r.get(8)?,
                created_at: r.get(9)?,
                ended_at: r.get(10)?,
                last_event_at: r.get(11)?,
                conversation_remote_id: r.get(12)?,
                conversation_number: r.get(13)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(crate) fn chat_by_id(conn: &Connection, chat_id: &str) -> Result<Option<MirrorChat>> {
    let chat = conn
        .query_row(
            "SELECT chat_id, beacon_id, mailbox_remote_id, customer_remote_id, customer_name,
                    assignee_remote_id, assignee_name, preview, state, created_at, ended_at,
                    last_event_at, conversation_remote_id, conversation_number
               FROM beacon_chats WHERE chat_id = ?1",
            params![chat_id],
            |r| {
                Ok(MirrorChat {
                    chat_id: r.get(0)?,
                    beacon_id: r.get(1)?,
                    mailbox_remote_id: r.get(2)?,
                    customer_remote_id: r.get(3)?,
                    customer_name: r.get(4)?,
                    assignee_remote_id: r.get(5)?,
                    assignee_name: r.get(6)?,
                    preview: r.get(7)?,
                    state: r.get(8)?,
                    created_at: r.get(9)?,
                    ended_at: r.get(10)?,
                    last_event_at: r.get(11)?,
                    conversation_remote_id: r.get(12)?,
                    conversation_number: r.get(13)?,
                })
            },
        )
        .optional()?;
    Ok(chat)
}

pub fn messages_for(conn: &Connection, chat_id: &str) -> Result<Vec<MirrorMessage>> {
    let mut stmt = conn.prepare(
        "SELECT chat_id, message_id, direction, sender_name, text, created_at
           FROM beacon_chat_messages WHERE chat_id = ?1
          ORDER BY created_at, rowid",
    )?;
    let rows = stmt
        .query_map(params![chat_id], |r| {
            Ok(MirrorMessage {
                chat_id: r.get(0)?,
                message_id: r.get(1)?,
                direction: r.get(2)?,
                sender_name: r.get(3)?,
                text: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

static MESSAGE_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

#[must_use]
pub fn new_message_id() -> String {
    let nanos = i64::try_from(jiff::Timestamp::now().as_nanosecond())
        .unwrap_or_default()
        .unsigned_abs();
    let pid = u64::from(std::process::id());
    let seq = MESSAGE_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let raw = (nanos.rotate_left(13) ^ (pid << 40) ^ seq.rotate_left(7)) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}",
        (raw >> 32) as u32,
        ((raw >> 16) & 0xffff) as u16,
        ((raw >> 4) & 0xfff) as u16,
        (raw & 0xfff) as u16,
        seq
    )
}

pub(crate) fn record_outgoing_message(
    conn: &Connection,
    chat_id: &str,
    message_id: &str,
    text: &str,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO beacon_chat_messages
            (chat_id, message_id, direction, sender_name, text, created_at)
         VALUES (?1, ?2, 'agent', NULL, ?3, ?4)",
        params![
            chat_id,
            message_id,
            text,
            crate::timefmt::rfc3339(jiff::Timestamp::now())
        ],
    )?;
    conn.execute(
        "UPDATE beacon_chats SET preview = ?2, last_event_at = ?3 WHERE chat_id = ?1",
        params![
            chat_id,
            text,
            crate::timefmt::rfc3339(jiff::Timestamp::now())
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct SendBlock {
    pub can_send: bool,
    pub chat_open: bool,
    pub held_by_other: bool,
    pub hint: String,
}

pub fn end_chat(
    conn: &Connection,
    chat_id: &str,
    me_remote_id: Option<i64>,
) -> Result<EndChatOutcome> {
    let state: Option<String> = conn
        .query_row(
            "SELECT state FROM beacon_chats WHERE chat_id = ?1",
            params![chat_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let Some(state) = state else {
        return Ok(EndChatOutcome::Missing);
    };
    if state == "ended" {
        return Ok(EndChatOutcome::AlreadyEnded);
    }
    let block = send_block(conn, chat_id, me_remote_id)?;
    if block.held_by_other {
        return Ok(EndChatOutcome::HeldByOther(block.hint));
    }
    conn.execute(
        "UPDATE beacon_chats
            SET state = 'ended', ended_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
          WHERE chat_id = ?1 AND state != 'ended'",
        params![chat_id],
    )?;
    tracing::info!(chat_id, "chat ended locally by the agent");
    Ok(EndChatOutcome::Ended)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndChatOutcome {
    Ended,
    AlreadyEnded,
    Missing,
    HeldByOther(String),
}

pub fn send_block(
    conn: &Connection,
    chat_id: &str,
    me_remote_id: Option<i64>,
) -> Result<SendBlock> {
    let Some(chat) = chat_by_id(conn, chat_id)? else {
        return Ok(SendBlock {
            can_send: false,
            chat_open: false,
            held_by_other: false,
            hint: "this chat is not in the mirror (yet)".to_string(),
        });
    };
    if chat.state == "ended" {
        let link = match (chat.conversation_number, chat.conversation_remote_id) {
            (Some(number), _) => format!("it became conversation #{number}"),
            (None, Some(remote)) => format!("it became conversation {remote}"),
            (None, None) => {
                "the conversation it became has not arrived in the mirror yet".to_string()
            }
        };
        return Ok(SendBlock {
            can_send: false,
            chat_open: false,
            held_by_other: false,
            hint: format!("this chat ended — {link}"),
        });
    }
    match (chat.assignee_remote_id, me_remote_id) {
        (Some(assignee), Some(me)) if assignee != me => Ok(SendBlock {
            can_send: false,
            chat_open: true,
            held_by_other: true,
            hint: format!(
                "held by {} — only the assigned agent can message; Help Scout answers 400",
                chat.assignee_name.as_deref().unwrap_or("another agent")
            ),
        }),
        (Some(_), None) => Ok(SendBlock {
            can_send: false,
            chat_open: true,
            held_by_other: true,
            hint: format!(
                "held by {} — only the assigned agent can message; Help Scout answers 400",
                chat.assignee_name.as_deref().unwrap_or("another agent")
            ),
        }),
        _ => {
            let hint = if chat.assignee_remote_id.is_some() {
                String::new()
            } else {
                "no agent is assigned — sending accepts this chat automatically".to_string()
            };
            Ok(SendBlock {
                can_send: true,
                chat_open: true,
                held_by_other: false,
                hint,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn fresh_conn() -> Connection {
        let mut conn = Connection::open_in_memory().expect("in-memory connection");
        crate::bootstrap::apply_all(&mut conn).expect("migrations");
        conn
    }

    pub(super) fn chat_payload(chat_id: &str) -> Value {
        serde_json::json!({
            "id": chat_id,
            "beaconId": "b-1",
            "mailboxId": 3,
            "state": "open",
            "createdAt": "2026-10-21T10:00:00Z",
            "customer": {"id": 77, "first": "Kim", "last": "One", "email": "kim@example.com"},
        })
    }

    fn replied_payload(chat_id: &str, message_id: &str, text: &str) -> Value {
        serde_json::json!({
            "id": chat_id,
            "mailboxId": 3,
            "state": "open",
            "events": [{
                "id": message_id,
                "type": "customer.message.created",
                "text": text,
                "createdAt": "2026-10-21T10:01:00Z",
                "author": "Kim One"
            }]
        })
    }

    #[test]
    fn m059_is_idempotent_and_creates_both_tables() {
        let conn = super::tests::fresh_conn();
        let before: i64 = conn
            .query_row("SELECT COUNT(*) FROM beacon_chats", [], |r| r.get(0))
            .expect("beacon_chats exists");
        assert_eq!(before, 0);
        apply_m059_beacon_chats(&conn).expect("re-apply m059");
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM beacon_chat_messages", [], |r| {
                r.get(0)
            })
            .expect("beacon_chat_messages exists");
        assert_eq!(n, 0);
    }

    #[test]
    fn created_event_upserts_the_mirror() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-1")).expect("ingest created");
        let chat = chat_by_id(&conn, "c-1").expect("read").expect("row");
        assert_eq!(chat.state, "open");
        assert_eq!(chat.customer_remote_id, Some(77));
        assert_eq!(chat.customer_name.as_deref(), Some("Kim One"));
        assert_eq!(chat.mailbox_remote_id, 3);
    }

    #[test]
    fn reply_event_stores_the_message_and_dedupes() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-1")).expect("created");
        let payload = replied_payload("c-1", "m-1", "hello there");
        ingest_event(&conn, "beacon.chat.customer.replied", &payload).expect("replied");
        ingest_event(&conn, "beacon.chat.customer.replied", &payload).expect("replayed");

        let messages = messages_for(&conn, "c-1").expect("messages");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].message_id, "m-1");
        assert_eq!(messages[0].direction, "customer");
        assert_eq!(messages[0].text.as_deref(), Some("hello there"));

        let chat = chat_by_id(&conn, "c-1").expect("read").expect("row");
        assert_eq!(chat.preview.as_deref(), Some("hello there"));
    }

    #[test]
    fn assigned_event_moves_the_assignee() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-1")).expect("created");
        let assigned = serde_json::json!({
            "id": "c-1",
            "mailboxId": 3,
            "state": "open",
            "assignee": {"id": 9, "first": "Ada", "last": "Byron"}
        });
        ingest_event(&conn, "beacon.chat.assigned", &assigned).expect("assigned");
        let chat = chat_by_id(&conn, "c-1").expect("read").expect("row");
        assert_eq!(chat.assignee_remote_id, Some(9));
        assert_eq!(chat.assignee_name.as_deref(), Some("Ada Byron"));
    }

    #[test]
    fn ended_event_closes_the_chat_and_keeps_it() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-1")).expect("created");
        let ended = serde_json::json!({
            "id": "c-1",
            "mailboxId": 3,
            "state": "ended",
            "endedAt": "2026-10-21T10:05:00Z",
            "conversationId": 12345
        });
        ingest_event(&conn, "beacon.chat.ended", &ended).expect("ended");

        let chat = chat_by_id(&conn, "c-1").expect("read").expect("row");
        assert_eq!(chat.state, "ended");
        assert_eq!(chat.conversation_remote_id, Some(12345));

        let late = serde_json::json!({"id": "c-1", "mailboxId": 3, "state": "open"});
        ingest_event(&conn, "beacon.chat.customer.replied", &late).expect("late event");
        let chat = chat_by_id(&conn, "c-1").expect("read").expect("row");
        assert_eq!(chat.state, "ended");
    }

    #[test]
    fn list_orders_open_chats_first() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-open")).expect("open");
        let ended = serde_json::json!({
            "id": "c-done", "mailboxId": 3, "state": "ended",
            "endedAt": "2026-10-21T10:05:00Z"
        });
        ingest_event(&conn, "beacon.chat.ended", &ended).expect("ended");

        let all = list_chats(&conn, true).expect("list all");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].chat_id, "c-open");

        let open_only = list_chats(&conn, false).expect("list open");
        assert_eq!(open_only.len(), 1);
        assert_eq!(open_only[0].chat_id, "c-open");
    }

    #[test]
    fn payload_without_a_chat_object_is_a_validation_error() {
        let conn = super::tests::fresh_conn();
        let err = ingest_event(&conn, "beacon.chat.created", &serde_json::json!({"id": 1}))
            .expect_err("numeric id is not a chat uuid object");
        assert!(err.to_string().contains("no chat object"), "{err}");
        assert!(chat_by_id(&conn, "1").expect("read").is_none());
    }

    #[test]
    fn send_block_enforces_the_assigned_agent_rule() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-1")).expect("created");
        let assigned = serde_json::json!({
            "id": "c-1", "mailboxId": 3, "state": "open",
            "assignee": {"id": 9, "first": "Ada"}
        });
        ingest_event(&conn, "beacon.chat.assigned", &assigned).expect("assigned");

        let held = send_block(&conn, "c-1", Some(42)).expect("block");
        assert!(!held.can_send);
        assert!(held.held_by_other);
        assert!(held.hint.contains("400"), "{}", held.hint);

        let mine = send_block(&conn, "c-1", Some(9)).expect("block");
        assert!(mine.can_send);
        assert!(mine.hint.is_empty());

        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-2")).expect("second");
        let free = send_block(&conn, "c-2", Some(9)).expect("block");
        assert!(free.can_send);
        assert!(free.hint.contains("accepts"), "{}", free.hint);

        let ended = serde_json::json!({
            "id": "c-2", "mailboxId": 3, "state": "ended",
            "conversationId": 777
        });
        ingest_event(&conn, "beacon.chat.ended", &ended).expect("ended");
        let closed = send_block(&conn, "c-2", Some(9)).expect("block");
        assert!(!closed.can_send);
        assert!(closed.hint.contains("conversation 777"), "{}", closed.hint);
    }

    #[test]
    fn outgoing_messages_share_the_webhook_echo_key() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("c-1")).expect("created");
        let mid = new_message_id();
        record_outgoing_message(&conn, "c-1", &mid, "we are on it").expect("record");

        let echo = serde_json::json!({
            "id": "c-1", "mailboxId": 3, "state": "open",
            "events": [{"id": mid, "type": "agent.message.created",
                        "text": "we are on it", "createdAt": "2026-10-21T10:02:00Z"}]
        });
        ingest_event(&conn, "beacon.chat.agent.replied", &echo).expect("echo");
        let messages = messages_for(&conn, "c-1").expect("messages");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].direction, "agent");
    }

    #[test]
    fn message_ids_are_unique_and_uuid_shaped() {
        let a = new_message_id();
        let b = new_message_id();
        assert_ne!(a, b);
        for id in [a, b] {
            let groups: Vec<usize> = id.split('-').map(str::len).collect();
            assert_eq!(groups, vec![8, 4, 4, 4, 12], "id {id} is not uuid-shaped");
        }
    }

    #[test]
    fn a_chat_missing_from_the_mirror_answers_none_and_guards_honestly() {
        let conn = super::tests::fresh_conn();
        assert!(chat_by_id(&conn, "ghost-chat").expect("read").is_none());
        assert!(
            messages_for(&conn, "ghost-chat")
                .expect("messages")
                .is_empty()
        );
        let guard = send_block(&conn, "ghost-chat", Some(9)).expect("guard");
        assert!(!guard.can_send);
        assert!(guard.hint.contains("not in the mirror"), "{}", guard.hint);
    }

    pub(super) fn documented_chat(chat_id: &str, with_end_event: bool) -> Value {
        let mut events = vec![
            serde_json::json!({
                "id": "80af4089-7157-3df3-b4a0-3453ad6bb244", "chatId": chat_id,
                "type": "message", "action": "message-added",
                "author": {"id": 498746, "type": "customer", "first": "Vernon", "last": "Bear"},
                "createdAt": "2026-10-21T10:01:00Z", "body": "Whoa there!"
            }),
            serde_json::json!({
                "id": "2427d95b-7a4e-3be4-b8a6-a6ce89b5a7e2", "chatId": chat_id,
                "type": "line_item", "action": "chat-accepted",
                "author": {"id": 4440, "type": "user", "first": "Jack", "last": "Sprout"},
                "createdAt": "2026-10-21T10:02:00Z"
            }),
            serde_json::json!({
                "id": "9d4a6c2e-1b3f-4c5d-8e7a-0f1e2d3c4b5a", "chatId": chat_id,
                "type": "note", "action": "note-added",
                "author": {"id": 4440, "type": "user", "first": "Jack", "last": "Sprout"},
                "createdAt": "2026-10-21T10:03:00Z", "body": "check the export logs"
            }),
            serde_json::json!({
                "id": "5b1e7c9a-2d4f-4a6b-8c3d-9e0f1a2b3c4d", "chatId": chat_id,
                "type": "message", "action": "message-added",
                "author": {"id": 4440, "type": "user", "first": "Jack", "last": "Sprout"},
                "createdAt": "2026-10-21T10:04:00Z", "body": "Looking now."
            }),
        ];
        if with_end_event {
            events.push(serde_json::json!({
                "id": "c2f8a1d6-3e4b-4f5a-9b6c-7d8e9f0a1b2c", "chatId": chat_id,
                "type": "line_item", "action": "chat-ended",
                "createdAt": "2026-10-21T10:05:00Z"
            }));
        }
        serde_json::json!({
            "id": chat_id,
            "beaconId": "ed8e9fe0-acf4-4b44-b1fc-a5bff956e7a8",
            "mailboxId": 2599,
            "createdAt": "2026-10-21T10:00:00.982028Z",
            "assignee": {"id": 4440, "type": "agent", "first": "Jack", "last": "Sprout"},
            "customer": {"id": 498746, "type": "customer", "first": "Vernon", "last": "Bear"},
            "preview": "Whoa there!",
            "_embedded": {"events": events}
        })
    }

    #[test]
    fn documented_chat_object_reads_embedded_events_and_the_end_event() {
        let chat = parse_chat_object(&documented_chat("chat-9", true)).expect("chat object");
        assert_eq!(chat.id, "chat-9");
        assert_eq!(chat.mailbox_id, 2599);
        assert_eq!(chat.customer.expect("customer").remote_id, 498746);
        assert_eq!(chat.assignee.expect("assignee").remote_id, 4440);
        assert_eq!(chat.events.len(), 5);
        assert_eq!(chat.state, "ended");
        assert_eq!(chat.ended_at.as_deref(), Some("2026-10-21T10:05:00Z"));

        let open = parse_chat_object(&documented_chat("chat-9", false)).expect("chat object");
        assert_eq!(open.state, "open");
        assert_eq!(open.ended_at, None);
    }

    #[test]
    fn a_fetched_chat_merges_its_transcript_into_the_mirror() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("chat-9")).expect("created");
        let fetched = parse_chat_object(&documented_chat("chat-9", true)).expect("chat object");
        store_fetched_chat(&conn, &fetched).expect("store fetched chat");

        let chat = chat_by_id(&conn, "chat-9").expect("read").expect("row");
        assert_eq!(
            chat.state, "ended",
            "the chat-ended event closes the mirror row"
        );
        assert_eq!(chat.ended_at.as_deref(), Some("2026-10-21T10:05:00Z"));
        assert_eq!(
            chat.customer_remote_id,
            Some(498746),
            "the platform object wins"
        );
        assert_eq!(chat.assignee_remote_id, Some(4440));

        let messages = messages_for(&conn, "chat-9").expect("messages");
        let transcript: Vec<(&str, Option<&str>, Option<&str>)> = messages
            .iter()
            .map(|m| {
                (
                    m.direction.as_str(),
                    m.sender_name.as_deref(),
                    m.text.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            transcript,
            vec![
                ("customer", Some("Vernon Bear"), Some("Whoa there!")),
                ("note", Some("Jack Sprout"), Some("check the export logs")),
                ("agent", Some("Jack Sprout"), Some("Looking now.")),
            ],
            "line items carry no body and are not transcript rows"
        );

        store_fetched_chat(&conn, &fetched).expect("replayed fetch");
        assert_eq!(
            messages_for(&conn, "chat-9").expect("messages").len(),
            3,
            "a replayed fetch never duplicates a message"
        );
    }

    #[test]
    fn a_documented_webhook_payload_stores_message_bodies() {
        let conn = super::tests::fresh_conn();
        ingest_event(
            &conn,
            "beacon.chat.customer.replied",
            &documented_chat("chat-9", false),
        )
        .expect("ingest documented payload");
        let chat = chat_by_id(&conn, "chat-9").expect("read").expect("row");
        assert_eq!(chat.state, "open");
        let messages = messages_for(&conn, "chat-9").expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].text.as_deref(), Some("Whoa there!"));
        assert_eq!(messages[0].sender_name.as_deref(), Some("Vernon Bear"));
    }

    #[test]
    fn an_open_fetch_never_reopens_a_chat_the_mirror_closed() {
        let conn = super::tests::fresh_conn();
        ingest_event(&conn, "beacon.chat.created", &chat_payload("chat-9")).expect("created");
        end_chat(&conn, "chat-9", None).expect("end locally");
        let fetched = parse_chat_object(&documented_chat("chat-9", false)).expect("chat object");
        store_fetched_chat(&conn, &fetched).expect("store fetched chat");
        let chat = chat_by_id(&conn, "chat-9").expect("read").expect("row");
        assert_eq!(chat.state, "ended");
    }
}

#[cfg(test)]
mod audp2_tests {
    use super::*;

    #[test]
    fn audp2_end_chat_closes_open_chats_and_guards_assignment() {
        let conn = super::tests::fresh_conn();
        ingest_event(
            &conn,
            "beacon.chat.created",
            &super::tests::chat_payload("chat-1"),
        )
        .expect("c1");
        let assigned_5 = serde_json::json!({
            "id": "chat-1",
            "assignee": {"id": 5, "first": "Ada", "last": "Lovelace"},
        });
        ingest_event(&conn, "beacon.chat.assigned", &assigned_5).expect("assign 5");
        ingest_event(
            &conn,
            "beacon.chat.created",
            &super::tests::chat_payload("chat-2"),
        )
        .expect("c2");
        let assigned_9 = serde_json::json!({
            "id": "chat-2",
            "assignee": {"id": 9, "first": "Grace", "last": "Hopper"},
        });
        ingest_event(&conn, "beacon.chat.assigned", &assigned_9).expect("assign 9");

        assert_eq!(
            end_chat(&conn, "chat-1", Some(5)).expect("end"),
            EndChatOutcome::Ended
        );
        let (state, ended_at): (String, Option<String>) = conn
            .query_row(
                "SELECT state, ended_at FROM beacon_chats WHERE chat_id = 'chat-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("row");
        assert_eq!(state, "ended");
        assert!(ended_at.is_some(), "the ended timestamp lands");

        assert_eq!(
            end_chat(&conn, "chat-1", Some(5)).expect("already"),
            EndChatOutcome::AlreadyEnded
        );

        match end_chat(&conn, "chat-2", Some(5)).expect("held") {
            EndChatOutcome::HeldByOther(hint) => {
                assert!(hint.contains("only the assigned agent"), "{hint}");
            }
            other => panic!("expected HeldByOther, got {other:?}"),
        }

        let block = send_block(&conn, "chat-1", Some(5)).expect("block");
        assert!(!block.can_send);

        assert_eq!(
            end_chat(&conn, "chat-404", Some(5)).expect("missing"),
            EndChatOutcome::Missing
        );
    }
}
