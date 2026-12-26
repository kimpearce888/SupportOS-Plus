use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::catalog::NotificationType;
use crate::error::Result;
use crate::textutil::truncate_chars;

pub(crate) fn apply_m005(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS notifications (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            type            TEXT NOT NULL,
            severity        TEXT NOT NULL DEFAULT 'info',
            title           TEXT NOT NULL DEFAULT '',
            body            TEXT,
            target_user_id  INTEGER,
            actor_user_local_id INTEGER,
            conversation_id INTEGER,
            conversation_number INTEGER,
            customer_local_id   INTEGER,
            issue_id        INTEGER,
            campaign_id     INTEGER,
            job_id          INTEGER,
            side_thread_id  INTEGER,
            dedup_key       TEXT NOT NULL DEFAULT '',
            payload         TEXT,
            read_at         TEXT,
            created_at      TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE UNIQUE INDEX IF NOT EXISTS idx_notifications_dedup
            ON notifications (dedup_key);
        CREATE INDEX IF NOT EXISTS idx_notifications_target_unread
            ON notifications (target_user_id, read_at);
        CREATE INDEX IF NOT EXISTS idx_notifications_type_created_at
            ON notifications (type, created_at);
        CREATE INDEX IF NOT EXISTS idx_notifications_created_at
            ON notifications (created_at);",
    )?;
    for (column, decl) in [
        ("title", "TEXT NOT NULL DEFAULT ''"),
        ("body", "TEXT"),
        ("actor_user_local_id", "INTEGER"),
        ("conversation_number", "INTEGER"),
        ("customer_local_id", "INTEGER"),
        ("issue_id", "INTEGER"),
        ("campaign_id", "INTEGER"),
        ("job_id", "INTEGER"),
        ("side_thread_id", "INTEGER"),
        ("dedup_key", "TEXT NOT NULL DEFAULT ''"),
    ] {
        let sql = format!("ALTER TABLE notifications ADD COLUMN {column} {decl}");
        if let Err(e) = conn.execute(&sql, []) {
            let msg = e.to_string();
            if !msg.contains("duplicate column name") {
                return Err(crate::error::Error::Sqlite(e));
            }
        }
    }
    crate::log_failure(
        conn.execute("UPDATE app_state SET schema_version = 5 WHERE id = 1", []),
        "record schema version 5",
    );
    Ok(())
}

#[derive(Debug, Clone)]
pub struct NotificationInput<'a> {
    pub notification_type: NotificationType,
    pub severity: Option<&'a str>,
    pub title: String,
    pub body: Option<String>,
    pub payload: Option<String>,
    pub target_user_local_id: Option<i64>,
    pub actor_user_local_id: Option<i64>,
    pub conversation_id: Option<i64>,
    pub conversation_number: Option<i64>,
    pub customer_local_id: Option<i64>,
    pub issue_id: Option<i64>,
    pub campaign_id: Option<i64>,
    pub job_id: Option<i64>,
    pub side_thread_id: Option<i64>,
    pub dedup_key: String,
}

impl Default for NotificationInput<'_> {
    fn default() -> Self {
        Self {
            notification_type: NotificationType::CustomerReplied,
            severity: None,
            title: String::new(),
            body: None,
            payload: None,
            target_user_local_id: None,
            actor_user_local_id: None,
            conversation_id: None,
            conversation_number: None,
            customer_local_id: None,
            issue_id: None,
            campaign_id: None,
            job_id: None,
            side_thread_id: None,
            dedup_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NotificationRecord {
    pub id: i64,
    #[serde(rename = "type")]
    pub notification_type: NotificationType,
    pub severity: String,
    pub title: String,
    pub body: Option<String>,
    pub target_user_local_id: Option<i64>,
    pub actor_user_local_id: Option<i64>,
    pub conversation_id: Option<i64>,
    pub conversation_number: Option<i64>,
    pub customer_local_id: Option<i64>,
    pub issue_id: Option<i64>,
    pub campaign_id: Option<i64>,
    pub job_id: Option<i64>,
    pub side_thread_id: Option<i64>,
    pub created_at: String,
    pub read_at: Option<String>,
    pub payload: Option<String>,
}

impl NotificationRecord {
    #[must_use]
    pub fn technical_detail(&self) -> Option<String> {
        let payload = self.payload.as_deref()?;
        let value: serde_json::Value = serde_json::from_str(payload).ok()?;
        value
            .get("raw")
            .and_then(|r| r.as_str())
            .filter(|r| !r.is_empty())
            .map(str::to_string)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NotificationListResult {
    pub notifications: Vec<NotificationRecord>,
    pub total: i64,
    pub unread: i64,
}

fn parse_type(type_str: &str) -> Option<NotificationType> {
    NotificationType::ALL
        .iter()
        .copied()
        .find(|t| t.as_str() == type_str)
}

pub fn me_user_local_id(conn: &Connection) -> Result<Option<i64>> {
    let raw = crate::settings::get_string(conn, "me_remote_id")?;
    if let Some(raw) = raw {
        let trimmed = raw.trim_matches('"');
        if let Ok(remote_id) = trimmed.parse::<i64>() {
            let row: Option<i64> = conn
                .query_row(
                    "SELECT id FROM users WHERE remote_id = ?1",
                    params![remote_id],
                    |r| r.get(0),
                )
                .ok();
            if let Some(id) = row {
                return Ok(Some(id));
            }
        }
    }
    let live_users: i64 = conn.query_row(
        "SELECT COUNT(*) FROM users WHERE deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    if live_users > 1 {
        return Ok(None);
    }
    let fallback: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE deleted_at IS NULL ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();
    if fallback.is_none() {
        return Ok(conn
            .query_row("SELECT id FROM users ORDER BY id LIMIT 1", [], |r| r.get(0))
            .ok());
    }
    Ok(fallback)
}

pub(crate) fn pref_for(conn: &Connection, notif_type: NotificationType) -> Result<bool> {
    let key = format!("notifications.{}.enabled", notif_type.as_str());
    crate::settings::get_bool(conn, &key, notif_type.default_enabled())
}

pub fn insert(
    conn: &Connection,
    input: &NotificationInput<'_>,
) -> Result<Option<NotificationRecord>> {
    let severity = input
        .severity
        .unwrap_or_else(|| input.notification_type.severity());
    let inserted = conn.execute(
        "INSERT INTO notifications
            (type, severity, title, body, target_user_id, actor_user_local_id,
             conversation_id, conversation_number, customer_local_id, issue_id,
             campaign_id, job_id, side_thread_id, dedup_key, payload)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT(dedup_key) DO NOTHING",
        params![
            input.notification_type.as_str(),
            severity,
            truncate_chars(&input.title, 300),
            input.body.as_deref().map(|b| truncate_chars(b, 2000)),
            input.target_user_local_id,
            input.actor_user_local_id,
            input.conversation_id,
            input.conversation_number,
            input.customer_local_id,
            input.issue_id,
            input.campaign_id,
            input.job_id,
            input.side_thread_id,
            input.dedup_key,
            input.payload,
        ],
    )?;
    if inserted == 0 {
        return Ok(None);
    }
    get(conn, conn.last_insert_rowid())
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<NotificationRecord>> {
    let row = conn
        .query_row(
            "SELECT id, type, severity, title, body, target_user_id, actor_user_local_id,
                    conversation_id, conversation_number, customer_local_id, issue_id,
                    campaign_id, job_id, side_thread_id, created_at, read_at, payload
             FROM notifications WHERE id = ?1",
            params![id],
            row_to_notification,
        )
        .ok();
    Ok(row)
}

pub fn record_notification(
    conn: &Connection,
    bus: Option<&crate::event_bus::EventBus>,
    input: &NotificationInput<'_>,
) -> Result<Option<NotificationRecord>> {
    if !pref_for(conn, input.notification_type)? {
        return Ok(None);
    }
    let Some(created) = insert(conn, input)? else {
        return Ok(None);
    };
    if let Some(bus) = bus {
        let unread = unread_count(conn, me_user_local_id(conn)?)?;
        crate::event_bus::notify_notification_received(
            bus,
            created.id,
            created.notification_type.as_str(),
            &created.severity,
            &created.title,
            created.conversation_id,
            created.conversation_number,
            created.customer_local_id,
            created.target_user_local_id,
            unread.max(0) as u32,
        );
    }
    Ok(Some(created))
}

#[derive(Debug, Clone, Default)]
pub struct ListOptions<'a> {
    pub me_user_local_id: Option<i64>,
    pub unread_only: bool,
    pub notif_type: Option<&'a str>,
    pub limit: i64,
    pub offset: i64,
}

pub fn list(conn: &Connection, opts: &ListOptions<'_>) -> Result<NotificationListResult> {
    let limit = opts.limit.clamp(1, 200);
    let offset = opts.offset.max(0);
    let me = opts.me_user_local_id.unwrap_or(-1);
    let mut where_sql = String::from("(n.target_user_id IS NULL OR n.target_user_id = ?1)");
    if opts.unread_only {
        where_sql.push_str(" AND n.read_at IS NULL");
    }
    let notif_type = opts.notif_type;
    let mut filter_params: Vec<&dyn rusqlite::ToSql> = vec![&me];
    if notif_type.is_some() {
        where_sql.push_str(" AND n.type = ?2");
        filter_params.push(&notif_type);
    }
    let limit_slot = filter_params.len() + 1;
    let offset_slot = limit_slot + 1;
    let mut page_params = filter_params.clone();
    page_params.push(&limit);
    page_params.push(&offset);
    let rows: Vec<NotificationRecord> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT n.id, n.type, n.severity, n.title, n.body, n.target_user_id,
                    n.actor_user_local_id, n.conversation_id, n.conversation_number,
                    n.customer_local_id, n.issue_id, n.campaign_id, n.job_id,
                    n.side_thread_id, n.created_at, n.read_at, n.payload
             FROM notifications n WHERE {where_sql}
             ORDER BY n.created_at DESC, n.id DESC LIMIT ?{limit_slot} OFFSET ?{offset_slot}"
        ))?;

        stmt.query_map(page_params.as_slice(), row_to_notification)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM notifications n WHERE {where_sql}"),
        filter_params.as_slice(),
        |r| r.get(0),
    )?;
    let unread: i64 = conn.query_row(
        "SELECT COUNT(*) FROM notifications
          WHERE (target_user_id IS NULL OR target_user_id = ?1) AND read_at IS NULL",
        params![me],
        |r| r.get(0),
    )?;
    Ok(NotificationListResult {
        notifications: rows,
        total,
        unread,
    })
}

pub fn mentions_for_me(conn: &Connection, me: i64, limit: i64) -> Result<Vec<NotificationRecord>> {
    let limit = limit.clamp(1, 200);
    let mut stmt = conn.prepare(
        "SELECT id, type, severity, title, body, target_user_id, actor_user_local_id,
                conversation_id, conversation_number, customer_local_id, issue_id,
                campaign_id, job_id, side_thread_id, created_at, read_at, payload
         FROM notifications
         WHERE type IN ('mentioned', 'team_mentioned') AND target_user_id = ?1
         ORDER BY created_at DESC, id DESC LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![me, limit], row_to_notification)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn unread_count(conn: &Connection, me: Option<i64>) -> Result<i64> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM notifications
         WHERE (target_user_id IS NULL OR target_user_id = ?1) AND read_at IS NULL",
        params![me.unwrap_or(-1)],
        |r| r.get(0),
    )?;
    Ok(n)
}

pub fn mark_read(conn: &Connection, id: i64, me: Option<i64>, read: bool) -> Result<bool> {
    let stamp = if read { "datetime('now')" } else { "NULL" };
    let rows = conn.execute(
        &format!(
            "UPDATE notifications SET read_at = {stamp}
             WHERE id = ?1 AND (target_user_id IS NULL OR target_user_id = ?2)"
        ),
        params![id, me.unwrap_or(-1)],
    )?;
    Ok(rows > 0)
}

pub fn mark_all_read(conn: &Connection, me: Option<i64>) -> Result<usize> {
    let rows = conn.execute(
        "UPDATE notifications SET read_at = datetime('now')
         WHERE read_at IS NULL AND (target_user_id IS NULL OR target_user_id = ?1)",
        params![me.unwrap_or(-1)],
    )?;
    Ok(rows)
}

fn row_to_notification(r: &rusqlite::Row<'_>) -> rusqlite::Result<NotificationRecord> {
    let type_str: String = r.get(1)?;
    let notification_type = parse_type(&type_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            format!("unknown notification type: {type_str}").into(),
        )
    })?;
    Ok(NotificationRecord {
        id: r.get(0)?,
        notification_type,
        severity: r.get(2)?,
        title: r.get(3)?,
        body: r.get(4)?,
        target_user_local_id: r.get(5)?,
        actor_user_local_id: r.get(6)?,
        conversation_id: r.get(7)?,
        conversation_number: r.get(8)?,
        customer_local_id: r.get(9)?,
        issue_id: r.get(10)?,
        campaign_id: r.get(11)?,
        job_id: r.get(12)?,
        side_thread_id: r.get(13)?,
        created_at: r.get(14)?,
        read_at: r.get(15)?,
        payload: r.get(16)?,
    })
}

#[cfg(test)]
mod audp2_tests {
    use super::*;
    use rusqlite::Connection;

    fn db() -> Connection {
        let mut conn = Connection::open_in_memory().expect("db");
        crate::bootstrap::apply_all(&mut conn).expect("migrations");
        conn
    }

    fn seed_user(conn: &Connection, remote_id: i64, first: &str) -> i64 {
        conn.execute(
            "INSERT INTO users (remote_id, first_name, last_name, email)
             VALUES (?1, ?2, 'Agent', ?3)",
            params![remote_id, first, format!("{first}@example.test")],
        )
        .expect("user");
        conn.last_insert_rowid()
    }

    #[test]
    fn audp24_single_user_mirror_still_falls_back_to_that_user() {
        let conn = db();
        let only = seed_user(&conn, 501, "Solo");
        assert_eq!(
            me_user_local_id(&conn).expect("resolve"),
            Some(only),
            "one user on the mirror: the only user is me (D5 keeps this)"
        );
    }

    #[test]
    fn audp24_multi_user_mirror_does_not_pretend_the_first_user_is_me() {
        let conn = db();
        let _first = seed_user(&conn, 601, "Ada");
        let _second = seed_user(&conn, 602, "Grace");
        assert_eq!(
            me_user_local_id(&conn).expect("resolve"),
            None,
            "several users and no me_remote_id: stay unresolved instead of \
             silently becoming the first agent (D5)"
        );

        crate::settings::set_string(&conn, "me_remote_id", "602").expect("set me");
        let grace: i64 = conn
            .query_row("SELECT id FROM users WHERE remote_id = 602", [], |r| {
                r.get(0)
            })
            .expect("grace id");
        assert_eq!(
            me_user_local_id(&conn).expect("resolve"),
            Some(grace),
            "a resolved me_remote_id wins regardless of user count"
        );
    }

    #[test]
    fn audp24_deleted_users_do_not_inflate_the_live_count() {
        let conn = db();
        let solo = seed_user(&conn, 701, "Live");
        let gone = seed_user(&conn, 702, "Gone");
        conn.execute(
            "UPDATE users SET deleted_at = datetime('now') WHERE id = ?1",
            params![gone],
        )
        .expect("soft delete");
        assert_eq!(
            me_user_local_id(&conn).expect("resolve"),
            Some(solo),
            "one LIVE user (the deleted one doesn't count) — the fallback is safe"
        );
    }
}

#[cfg(test)]
mod list_filter_tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn the_type_filter_is_a_bound_parameter_not_quoted_text() {
        let mut conn = Connection::open_in_memory().expect("db");
        crate::bootstrap::apply_all(&mut conn).expect("migrations");
        let mentioned = NotificationInput {
            notification_type: NotificationType::Mentioned,
            title: "Ada mentioned you".to_string(),
            dedup_key: "filter-test-mentioned".to_string(),
            ..NotificationInput::default()
        };
        insert(&conn, &mentioned).expect("mentioned row");
        let replied = NotificationInput {
            dedup_key: "filter-test-replied".to_string(),
            ..NotificationInput::default()
        };
        insert(&conn, &replied).expect("replied row");

        let of_type = |notif_type: Option<&str>| {
            list(
                &conn,
                &ListOptions {
                    notif_type,
                    ..ListOptions::default()
                },
            )
            .expect("list")
            .total
        };
        assert_eq!(of_type(Some(NotificationType::Mentioned.as_str())), 1);
        assert_eq!(
            of_type(Some("mentioned' OR 1=1 --")),
            0,
            "a quote in the type must not widen the filter"
        );
        assert_eq!(
            of_type(Some("it's")),
            0,
            "a lone quote is matched literally"
        );
        assert_eq!(of_type(None), 2);
    }
}
