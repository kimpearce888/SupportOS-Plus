use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::error::{Error, Result};
use crate::migrations::add_column_if_missing;
use crate::textutil::cap_chars;

pub(crate) const MAX_ROWS_PER_CONNECTOR: usize = 5000;
const MAX_ROW_BYTES: usize = 32_000;
const HTTP_TIMEOUT_MS: u64 = 10_000;
const HTTP_MAX_BYTES: u64 = 10 * 1024 * 1024;

pub(crate) fn apply_m038(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS connector_rows (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            connector_id INTEGER NOT NULL REFERENCES connectors (id) ON DELETE CASCADE,
            row_key      TEXT NOT NULL,
            data         TEXT NOT NULL,
            fetched_at   TEXT NOT NULL,
            UNIQUE (connector_id, row_key)
        );
        CREATE INDEX IF NOT EXISTS idx_connector_rows_connector
            ON connector_rows (connector_id);",
    )?;
    crate::log_failure(
        add_column_if_missing(conn, "connectors", "auth", "TEXT NOT NULL DEFAULT '{}'"),
        "add the missing column",
    );
    crate::log_failure(
        add_column_if_missing(
            conn,
            "connectors",
            "refresh_method",
            "TEXT NOT NULL DEFAULT 'manual'",
        ),
        "add the missing column",
    );
    add_column_if_missing(
        conn,
        "connectors",
        "refresh_seconds",
        "INTEGER NOT NULL DEFAULT 300",
    )?;
    add_column_if_missing(
        conn,
        "connectors",
        "allowed_ai",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "connectors", "enabled", "INTEGER NOT NULL DEFAULT 1")?;
    add_column_if_missing(conn, "connectors", "schema_json", "TEXT")?;
    add_column_if_missing(conn, "connectors", "last_sync_at", "TEXT")?;
    add_column_if_missing(conn, "connectors", "last_sync_status", "TEXT")?;
    add_column_if_missing(conn, "connectors", "last_sync_error", "TEXT")?;
    add_column_if_missing(conn, "connectors", "last_sync_rows", "INTEGER")?;
    add_column_if_missing(
        conn,
        "connectors",
        "health",
        "TEXT NOT NULL DEFAULT 'never'",
    )?;
    add_column_if_missing(conn, "connectors", "updated_at", "TEXT")?;
    crate::log_failure(
        add_column_if_missing(
            conn,
            "connectors",
            "provenance",
            "TEXT NOT NULL DEFAULT 'local_ui'",
        ),
        "add the missing column",
    );
    crate::log_failure(
        conn.execute("UPDATE app_state SET schema_version = 38 WHERE id = 1", []),
        "record schema version 38",
    );
    Ok(())
}

fn parse_json_obj(text: Option<String>) -> Map<String, Value> {
    text.and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<Value>> {
    let row = conn
        .query_row(
            "SELECT id, name, kind, config_json, auth, refresh_method, refresh_seconds,
                    allowed_ai, enabled, schema_json, last_sync_at, last_sync_status,
                    last_sync_error, last_sync_rows, health, created_at, updated_at, provenance
             FROM connectors WHERE id = ?1",
            params![id],
            hydrate_row,
        )
        .ok();
    row.map(|connector| present(conn, connector)).transpose()
}

const SECRET_FIELDS: [&str; 2] = ["token", "headerValue"];

fn secret_key(id: i64, field: &str) -> String {
    format!("connector_auth:{id}:{field}")
}

fn credential_field(mode: &str) -> Option<&'static str> {
    match mode {
        "bearer" => Some("token"),
        "header" => Some("headerValue"),
        _ => None,
    }
}

fn inline_secret(auth: &Map<String, Value>, field: &str) -> Option<String> {
    auth.get(field)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn public_auth(auth: &Map<String, Value>) -> Map<String, Value> {
    let mut shown = Map::new();
    for key in ["mode", "headerName"] {
        if let Some(value) = auth.get(key) {
            shown.insert(key.to_string(), value.clone());
        }
    }
    shown
}

fn present(conn: &Connection, mut connector: Value) -> Result<Value> {
    let id = connector
        .get("id")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let Some(auth) = connector.get_mut("auth").and_then(Value::as_object_mut) else {
        return Ok(connector);
    };
    let mut shown = public_auth(auth);
    for field in SECRET_FIELDS {
        let saved = inline_secret(auth, field).is_some()
            || crate::settings::has_secret(conn, &secret_key(id, field))?;
        let flag = if field == "token" {
            "hasToken"
        } else {
            "hasHeaderValue"
        };
        shown.insert(flag.to_string(), Value::Bool(saved));
    }
    *auth = shown;
    Ok(connector)
}

fn hydrate_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let config_json: Option<String> = row.get("config_json")?;
    let auth: Option<String> = row.get("auth")?;
    let schema_json: Option<String> = row.get("schema_json")?;
    let schema = schema_json
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(|v| !v.is_null());
    Ok(json!({
        "id": row.get::<_, i64>("id")?,
        "name": row.get::<_, String>("name")?,
        "kind": row.get::<_, String>("kind")?,
        "config": Value::Object(parse_json_obj(config_json)),
        "auth": Value::Object(parse_json_obj(auth)),
        "refresh_method": row.get::<_, String>("refresh_method")?,
        "refresh_seconds": row.get::<_, i64>("refresh_seconds")?,
        "allowed_ai": row.get::<_, i64>("allowed_ai")?,
        "enabled": row.get::<_, i64>("enabled")?,
        "schema_json": schema.unwrap_or(Value::Null),
        "last_sync_at": row.get::<_, Option<String>>("last_sync_at")?,
        "last_sync_status": row.get::<_, Option<String>>("last_sync_status")?,
        "last_sync_error": row.get::<_, Option<String>>("last_sync_error")?,
        "last_sync_rows": row.get::<_, Option<i64>>("last_sync_rows")?,
        "health": row.get::<_, String>("health")?,
        "created_at": row.get::<_, String>("created_at")?,
        "updated_at": row.get::<_, Option<String>>("updated_at")?,
        "provenance": row.get::<_, String>("provenance")?,
    }))
}

pub fn list(conn: &Connection) -> Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, kind, config_json, auth, refresh_method, refresh_seconds,
                allowed_ai, enabled, schema_json, last_sync_at, last_sync_status,
                last_sync_error, last_sync_rows, health, created_at, updated_at, provenance
         FROM connectors ORDER BY name",
    )?;
    let rows = stmt
        .query_map([], hydrate_row)?
        .filter_map(|r| r.ok())
        .map(|connector| present(conn, connector))
        .collect::<Result<Vec<_>>>()?;
    Ok(rows)
}

fn inline_credential(auth: &Value, field: &str) -> Option<String> {
    inline_secret(auth.as_object()?, field)
}

fn supplied_credential(auth: &Value) -> Option<String> {
    let field = credential_field(auth.get("mode").and_then(Value::as_str).unwrap_or(""))?;
    inline_credential(auth, field)
}

fn refuse_unsealed_credential(auth: &Value, name: &str) -> Result<()> {
    if supplied_credential(auth).is_some() && !crate::settings::master_key_available() {
        return Err(Error::Config(format!(
            "Connector \"{name}\" was not saved: a credential is stored sealed and the secrets \
             master key is unavailable. Restore secrets.key next to the database, restart \
             SupportOS+ and enter the credential again."
        )));
    }
    Ok(())
}

fn existing_auth(conn: &Connection, id: i64) -> Result<Option<Map<String, Value>>> {
    let text: Option<String> = conn
        .query_row(
            "SELECT auth FROM connectors WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text.map(|t| parse_json_obj(Some(t))))
}

fn stored_auth(auth: &Value, existing: Option<&Map<String, Value>>) -> String {
    let mut stored = auth.as_object().map(public_auth).unwrap_or_default();
    if !crate::settings::master_key_available() {
        for field in SECRET_FIELDS {
            let inline = auth
                .get(field)
                .or_else(|| existing.and_then(|e| e.get(field)));
            if let Some(value) = inline {
                stored.insert(field.to_string(), value.clone());
            }
        }
    }
    serde_json::to_string(&stored).unwrap_or_else(|_| "{}".into())
}

fn store_credentials(
    conn: &Connection,
    id: i64,
    auth: &Value,
    existing: Option<&Map<String, Value>>,
) -> Result<()> {
    let active = credential_field(auth.get("mode").and_then(Value::as_str).unwrap_or(""));
    for field in SECRET_FIELDS {
        if active == Some(field) {
            let value = inline_credential(auth, field)
                .or_else(|| existing.and_then(|e| inline_secret(e, field)));
            let Some(value) = value else {
                continue;
            };
            if crate::settings::master_key_available() {
                crate::settings::set_secret(conn, &secret_key(id, field), value.as_bytes())?;
            }
        } else {
            crate::settings::delete_secret(conn, &secret_key(id, field))?;
        }
    }
    Ok(())
}

fn attach_credentials(conn: &Connection, connector: &mut Value) -> Result<()> {
    let Some(id) = connector.get("id").and_then(Value::as_i64) else {
        return Ok(());
    };
    let Some(auth) = connector.get_mut("auth").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    let mode = auth.get("mode").and_then(Value::as_str).unwrap_or("");
    let Some(field) = credential_field(mode) else {
        return Ok(());
    };
    if inline_secret(auth, field).is_some() {
        return Ok(());
    }
    let sealed = crate::settings::get_secret(conn, &secret_key(id, field))?;
    let Some(sealed) = sealed else {
        return Err(Error::Config(format!(
            "connector {id} has no saved credential; open it and enter the credential again"
        )));
    };
    auth.insert(
        field.to_string(),
        Value::String(String::from_utf8_lossy(&sealed).into_owned()),
    );
    Ok(())
}

fn seal_plaintext_row(conn: &Connection, id: i64, auth: &Map<String, Value>) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for field in SECRET_FIELDS {
        if let Some(value) = inline_secret(auth, field) {
            crate::settings::set_secret(&tx, &secret_key(id, field), value.as_bytes())?;
        }
    }
    let stored = Value::Object(public_auth(auth));
    tx.execute(
        "UPDATE connectors SET auth = ?1 WHERE id = ?2",
        params![serde_json::to_string(&stored)?, id],
    )?;
    tx.commit()?;
    Ok(())
}

fn flush_wal_after_sealing(conn: &Connection) {
    match conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
        row.get::<_, i64>(0)
    }) {
        Ok(0) => {}
        Ok(_) => tracing::warn!(
            "the write-ahead log is in use; the page from before the sealing stays in it until \
                         the next flush"
        ),
        Err(e) => tracing::warn!(
            error = %e,
            "flushing the write-ahead log after sealing credentials failed"
        ),
    }
}

pub(crate) fn seal_plaintext_credentials(conn: &Connection) -> Result<usize> {
    if !crate::settings::master_key_available() {
        return Ok(0);
    }
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, auth FROM connectors")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let plaintext: Vec<(i64, Map<String, Value>)> = rows
        .into_iter()
        .map(|(id, text)| (id, parse_json_obj(Some(text))))
        .filter(|(_, auth)| {
            SECRET_FIELDS
                .iter()
                .any(|field| inline_secret(auth, field).is_some())
        })
        .collect();
    if plaintext.is_empty() {
        return Ok(0);
    }
    let previous = conn.pragma_query_value(None, "secure_delete", |row| row.get::<_, i64>(0))?;
    conn.pragma_update(None, "secure_delete", "ON")?;
    let sealed = plaintext.iter().try_fold(0usize, |count, (id, auth)| {
        seal_plaintext_row(conn, *id, auth).map(|()| count + 1)
    });
    crate::log_failure(
        conn.pragma_update(None, "secure_delete", previous),
        "restore the secure_delete setting",
    );
    sealed?;
    flush_wal_after_sealing(conn);
    Ok(plaintext.len())
}

#[allow(clippy::too_many_arguments)]
pub fn create(
    conn: &Connection,
    name: &str,
    kind: &str,
    config: &Value,
    auth: &Value,
    refresh_method: &str,
    refresh_seconds: i64,
    allowed_ai: bool,
) -> Result<Value> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM connectors WHERE name = ?1",
            params![name],
            |r| r.get(0),
        )
        .ok();
    if exists.is_some() {
        return Err(Error::Config(format!(
            "Connector \"{name}\" already exists"
        )));
    }
    refuse_unsealed_credential(auth, name)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO connectors (name, kind, config_json, auth, refresh_method, refresh_seconds, allowed_ai, enabled)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
        params![
            name,
            kind,
            serde_json::to_string(config).unwrap_or_else(|_| "{}".into()),
            stored_auth(auth, None),
            refresh_method,
            refresh_seconds,
            i64::from(allowed_ai),
        ],
    )?;
    let id = tx.last_insert_rowid();
    store_credentials(&tx, id, auth, None)?;
    tx.commit()?;
    get(conn, id)?.ok_or_else(|| Error::Config("connector vanished".into()))
}

pub fn delete(conn: &Connection, id: i64) -> Result<bool> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM connector_rows WHERE connector_id = ?1",
        params![id],
    )?;
    let n = tx.execute("DELETE FROM connectors WHERE id = ?1", params![id])?;
    for field in SECRET_FIELDS {
        crate::settings::delete_secret(&tx, &secret_key(id, field))?;
    }
    tx.commit()?;
    Ok(n > 0)
}

#[allow(clippy::too_many_arguments)]
pub fn update(
    conn: &Connection,
    id: i64,
    name: &str,
    kind: &str,
    config: &Value,
    auth: &Value,
    refresh_method: &str,
    refresh_seconds: i64,
    allowed_ai: bool,
) -> Result<Value> {
    let duplicate: Option<i64> = conn
        .query_row(
            "SELECT id FROM connectors WHERE name = ?1 AND id != ?2",
            params![name, id],
            |r| r.get(0),
        )
        .ok();
    if duplicate.is_some() {
        return Err(Error::Config(format!(
            "Connector \"{name}\" already exists"
        )));
    }
    let existing = existing_auth(conn, id)?;
    let Some(existing) = existing else {
        return Err(Error::Config(format!("Connector {id} not found")));
    };
    refuse_unsealed_credential(auth, name)?;
    let tx = conn.unchecked_transaction()?;
    let rows = tx.execute(
        "UPDATE connectors
         SET name = ?1, kind = ?2, config_json = ?3, auth = ?4,
             refresh_method = ?5, refresh_seconds = ?6, allowed_ai = ?7,
             updated_at = datetime('now')
         WHERE id = ?8",
        params![
            name,
            kind,
            serde_json::to_string(config).unwrap_or_else(|_| "{}".into()),
            stored_auth(auth, Some(&existing)),
            refresh_method,
            refresh_seconds,
            i64::from(allowed_ai),
            id,
        ],
    )?;
    if rows == 0 {
        return Err(Error::Config(format!("Connector {id} not found")));
    }
    store_credentials(&tx, id, auth, Some(&existing))?;
    tx.commit()?;
    get(conn, id)?.ok_or_else(|| Error::Config("connector vanished".into()))
}

fn connector_row_json(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let data: String = row.get(3)?;
    Ok(json!({
        "id": row.get::<_, i64>(0)?,
        "connector_id": row.get::<_, i64>(1)?,
        "row_key": row.get::<_, String>(2)?,
        "data": serde_json::from_str::<Value>(&data).unwrap_or(Value::Null),
        "fetched_at": row.get::<_, String>(4)?,
    }))
}

pub fn list_rows(
    conn: &Connection,
    connector_id: i64,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<Value>, i64)> {
    let limit = limit.clamp(1, 200);
    let offset = offset.max(0);
    let like: Option<String> = q.filter(|q| !q.is_empty()).map(|q| format!("%{q}%"));
    let rows: Vec<Value> = match &like {
        Some(like) => {
            let mut stmt = conn.prepare(
                "SELECT id, connector_id, row_key, data, fetched_at FROM connector_rows
                  WHERE connector_id = ?1 AND data LIKE ?2 ORDER BY id LIMIT ?3 OFFSET ?4",
            )?;
            let mapped: Vec<Value> = stmt
                .query_map(
                    params![connector_id, like, limit, offset],
                    connector_row_json,
                )?
                .filter_map(|r| r.ok())
                .collect();
            mapped
        }
        None => {
            let mut stmt = conn.prepare(
                "SELECT id, connector_id, row_key, data, fetched_at FROM connector_rows
                  WHERE connector_id = ?1 ORDER BY id LIMIT ?2 OFFSET ?3",
            )?;
            let mapped: Vec<Value> = stmt
                .query_map(params![connector_id, limit, offset], connector_row_json)?
                .filter_map(|r| r.ok())
                .collect();
            mapped
        }
    };
    let total: i64 = match &like {
        Some(like) => conn.query_row(
            "SELECT COUNT(*) FROM connector_rows WHERE connector_id = ?1 AND data LIKE ?2",
            params![connector_id, like],
            |r| r.get(0),
        )?,
        None => conn.query_row(
            "SELECT COUNT(*) FROM connector_rows WHERE connector_id = ?1",
            params![connector_id],
            |r| r.get(0),
        )?,
    };
    Ok((rows, total))
}

#[derive(Debug, Clone)]
pub struct RefreshResult {
    pub ok: bool,
    pub rows: usize,
    pub pruned: usize,
    pub schema: Option<Value>,
    pub error: Option<String>,
}

pub(crate) fn due_for_refresh(conn: &Connection) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT id, enabled, refresh_method, refresh_seconds, last_sync_at FROM connectors",
    )?;
    let rows: Vec<(i64, i64, String, i64, Option<String>)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .filter_map(|r| r.ok())
        .collect();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Ok(rows
        .into_iter()
        .filter(|(_, enabled, method, seconds, last_sync_at)| {
            if *enabled == 0 || method != "interval" {
                return false;
            }
            match last_sync_at {
                None => true,
                Some(at) => match parse_sqlite_ts(at) {
                    Some(ts) => now - ts >= *seconds,
                    None => true,
                },
            }
        })
        .map(|(id, ..)| id)
        .collect())
}

fn parse_sqlite_ts(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let mo: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    let h: i64 = s.get(11..13)?.parse().ok()?;
    let mi: i64 = s.get(14..16)?.parse().ok()?;
    let se: i64 = s.get(17..19)?.parse().ok()?;
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = if mo > 2 { mo - 3 } else { mo + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + se)
}

fn sqlite_now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

pub async fn refresh(
    conn: &crate::db::DbHandle,
    bus: Option<&crate::event_bus::EventBus>,
    connector_id: i64,
    data_dir: &Path,
) -> std::result::Result<RefreshResult, Error> {
    let record = {
        let c = conn.write_guard();
        get(&c, connector_id)?
    };
    let Some(connector) = record else {
        let result = RefreshResult {
            ok: false,
            rows: 0,
            pruned: 0,
            schema: None,
            error: Some("connector not found".into()),
        };
        if let Some(bus) = bus {
            bus.emit(&crate::events::ServerEvent::connector_refreshed(
                connector_id,
                "(deleted)",
                false,
                0,
                result.error.as_deref(),
            ));
        }
        return Ok(result);
    };
    let name = connector
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let result = match refresh_inner(conn, &connector, data_dir).await {
        Ok(result) => result,
        Err(e) => {
            let message = cap_chars(&e.to_string(), 500);
            let c = conn.write_guard();
            record_sync(&c, connector_id, "error", None, Some(&message), None)?;
            RefreshResult {
                ok: false,
                rows: 0,
                pruned: 0,
                schema: None,
                error: Some(message),
            }
        }
    };
    if let Some(bus) = bus {
        bus.emit(&crate::events::ServerEvent::connector_refreshed(
            connector_id,
            &name,
            result.ok,
            u32::try_from(result.rows).unwrap_or(u32::MAX),
            result.error.as_deref(),
        ));
    }
    Ok(result)
}

async fn refresh_inner(
    conn: &crate::db::DbHandle,
    connector: &Value,
    data_dir: &Path,
) -> Result<RefreshResult> {
    refresh_inner_with(conn, connector, data_dir, &checked_client).await
}

async fn refresh_inner_with(
    conn: &crate::db::DbHandle,
    connector: &Value,
    data_dir: &Path,
    client_for: ClientSource<'_>,
) -> Result<RefreshResult> {
    let connector = {
        let c = conn.write_guard();
        let mut prepared = connector.clone();
        attach_credentials(&c, &mut prepared)?;
        prepared
    };
    let rows = fetch_rows(&connector, data_dir, client_for).await?;
    let fetched_at = sqlite_now();
    let schema = infer_schema(&rows);
    let connector_id = connector.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let keys: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let pruned = {
        let mut c = conn.write_guard();
        let tx = c.transaction()?;
        for (row_key, data) in &rows {
            tx.execute(
                "INSERT INTO connector_rows (connector_id, row_key, data, fetched_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (connector_id, row_key) DO UPDATE SET
                    data = excluded.data, fetched_at = excluded.fetched_at",
                params![
                    connector_id,
                    row_key,
                    serde_json::to_string(data).unwrap_or_else(|_| "{}".into()),
                    fetched_at,
                ],
            )?;
        }
        let mut pruned = 0usize;
        {
            let mut stmt =
                tx.prepare("SELECT row_key FROM connector_rows WHERE connector_id = ?1")?;
            let existing: Vec<String> = stmt
                .query_map(params![connector_id], |r| r.get(0))?
                .filter_map(|r| r.ok())
                .collect();
            drop(stmt);
            for key in existing {
                if !keys.contains(&key) {
                    pruned += tx.execute(
                        "DELETE FROM connector_rows WHERE connector_id = ?1 AND row_key = ?2",
                        params![connector_id, key],
                    )?;
                }
            }
        }
        let schema_json = schema
            .as_ref()
            .map(|s| serde_json::to_string(s).unwrap_or_default());
        tx.execute(
            "UPDATE connectors SET last_sync_at = ?1, last_sync_status = 'ok',
                last_sync_error = NULL, last_sync_rows = ?2, health = 'ok',
                schema_json = COALESCE(?3, schema_json), updated_at = ?1
              WHERE id = ?4",
            params![fetched_at, rows.len() as i64, schema_json, connector_id],
        )?;
        tx.commit()?;
        pruned
    };
    Ok(RefreshResult {
        ok: true,
        rows: rows.len(),
        pruned,
        schema,
        error: None,
    })
}

fn record_sync(
    conn: &Connection,
    id: i64,
    status: &str,
    rows: Option<usize>,
    error: Option<&str>,
    schema: Option<&Value>,
) -> Result<()> {
    conn.execute(
        "UPDATE connectors SET last_sync_at = ?1, last_sync_status = ?2, last_sync_error = ?3,
            last_sync_rows = ?4, health = ?5,
            schema_json = COALESCE(?6, schema_json), updated_at = ?1
          WHERE id = ?7",
        params![
            sqlite_now(),
            status,
            error,
            rows.map(|n| n as i64),
            status,
            schema.map(|s| serde_json::to_string(s).unwrap_or_default()),
            id,
        ],
    )?;
    Ok(())
}

fn connectors_root(data_dir: &Path) -> PathBuf {
    data_dir.join("connectors")
}

fn jail_resolve(data_dir: &Path, file_name: &str) -> Result<PathBuf> {
    let root = connectors_root(data_dir);
    let abs = root.join(file_name);
    let abs = abs.clean_path();
    if abs != root && !abs.starts_with(&root) {
        return Err(Error::Other(
            "File must live inside the connectors folder".into(),
        ));
    }
    Ok(abs)
}

trait CleanPath {
    fn clean_path(&self) -> PathBuf;
}
impl CleanPath for Path {
    fn clean_path(&self) -> PathBuf {
        let mut out = PathBuf::new();
        for comp in self.components() {
            match comp {
                std::path::Component::ParentDir => {
                    out.pop();
                }
                std::path::Component::CurDir => {}
                other => out.push(other),
            }
        }
        out
    }
}

type NormalizedRow = (String, Map<String, Value>);

async fn read_capped(data_dir: &Path, file: &str) -> Result<String> {
    let abs = jail_resolve(data_dir, file)?;
    let stat = tokio::fs::metadata(&abs)
        .await
        .map_err(|e| Error::Config(format!("file error: {e}")))?;
    if stat.len() > HTTP_MAX_BYTES {
        return Err(Error::Config(format!(
            "file too large ({}MB > 10MB cap)",
            stat.len() / 1024 / 1024
        )));
    }
    tokio::fs::read_to_string(&abs)
        .await
        .map_err(|e| Error::Config(format!("read error: {e}")))
}

fn url_port(url: &str) -> Option<u16> {
    url::Url::parse(url).ok()?.port_or_known_default()
}

fn connector_client(pinned: Option<(&str, u16, &[String])>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy();
    if let Some((host, port, addresses)) = pinned {
        let pinned: Vec<std::net::SocketAddr> = addresses
            .iter()
            .filter_map(|ip| ip.parse::<std::net::IpAddr>().ok())
            .map(|ip| std::net::SocketAddr::new(ip, port))
            .collect();
        builder = builder.resolve_to_addrs(host, &pinned);
    }
    builder
        .build()
        .map_err(|e| Error::Config(format!("http client: {e}")))
}

async fn pinned_client(url: &str) -> Result<reqwest::Client> {
    let checked = crate::security::check_url_resolved(url).await;
    if !checked.ok {
        return Err(Error::Config(format!(
            "SSRF guard: {}",
            checked.reason.unwrap_or_else(|| "refused".into())
        )));
    }
    let pinned = match (checked.host.as_deref(), url_port(url)) {
        (Some(host), Some(port)) if !checked.resolved.is_empty() => {
            Some((host, port, checked.resolved.as_slice()))
        }
        _ => None,
    };
    connector_client(pinned)
}

type ClientFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<reqwest::Client>> + Send>>;
type ClientSource<'a> = &'a (dyn Fn(String) -> ClientFuture + Send + Sync);

fn checked_client(url: String) -> ClientFuture {
    Box::pin(async move { pinned_client(&url).await })
}

async fn fetch_rows(
    connector: &Value,
    data_dir: &Path,
    client_for: ClientSource<'_>,
) -> Result<Vec<NormalizedRow>> {
    let kind = connector.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let config = connector.get("config").cloned().unwrap_or(Value::Null);
    let key_column = config
        .get("keyColumn")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    match kind {
        "local_json" => {
            let file = config.get("file").and_then(|v| v.as_str()).unwrap_or("");
            let text = read_capped(data_dir, file).await?;
            let payload: Value = serde_json::from_str(&text)
                .map_err(|e| Error::Config(format!("invalid JSON: {e}")))?;
            normalize_rows(payload, key_column.as_deref(), "the JSON root")
        }
        "csv" => {
            let file = config.get("file").and_then(|v| v.as_str()).unwrap_or("");
            let text = read_capped(data_dir, file).await?;
            let rows = parse_csv(&text, MAX_ROWS_PER_CONNECTOR);
            normalize_rows(Value::Array(rows), key_column.as_deref(), "CSV rows")
        }
        "sqlite" => {
            let file = config.get("file").and_then(|v| v.as_str()).unwrap_or("");
            let table = config.get("table").and_then(|v| v.as_str()).unwrap_or("");
            let abs = jail_resolve(data_dir, file)?;
            let valid = !table.is_empty()
                && table
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
                && table.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !valid {
                return Err(Error::Config("invalid table name".into()));
            }
            let table = table.to_string();
            let rows: Vec<Value> = tokio::task::spawn_blocking(move || -> Result<Vec<Value>> {
                let sqlite =
                    Connection::open_with_flags(&abs, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                        .map_err(|e| Error::Config(format!("sqlite open: {e}")))?;
                let count: i64 = sqlite
                    .query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |r| {
                        r.get(0)
                    })
                    .map_err(|e| Error::Config(format!("sqlite read: {e}")))?;
                let limit = count.min(MAX_ROWS_PER_CONNECTOR as i64);
                let mut stmt =
                    sqlite.prepare(&format!("SELECT * FROM \"{table}\" LIMIT {limit}"))?;
                let col_count = stmt.column_count();
                let names: Vec<String> = (0..col_count)
                    .filter_map(|i| stmt.column_name(i).ok().map(str::to_string))
                    .collect();
                Ok(stmt
                    .query_map([], |row| {
                        let mut obj = Map::new();
                        for (i, name) in names.iter().enumerate() {
                            let v: Value = match row.get_ref(i) {
                                Ok(rusqlite::types::ValueRef::Null) => Value::Null,
                                Ok(rusqlite::types::ValueRef::Integer(n)) => json!(n),
                                Ok(rusqlite::types::ValueRef::Real(f)) => json!(f),
                                Ok(rusqlite::types::ValueRef::Text(t)) => {
                                    json!(String::from_utf8_lossy(t))
                                }
                                Ok(rusqlite::types::ValueRef::Blob(b)) => {
                                    json!(String::from_utf8_lossy(b))
                                }
                                Err(_) => Value::Null,
                            };
                            obj.insert(name.clone(), v);
                        }
                        Ok(Value::Object(obj))
                    })?
                    .filter_map(|r| r.ok())
                    .collect())
            })
            .await
            .map_err(|e| Error::Other(e.to_string().into()))??;
            normalize_rows(Value::Array(rows), key_column.as_deref(), "table rows")
        }
        "http" => {
            let auth = connector.get("auth").cloned().unwrap_or(Value::Null);
            fetch_http(&config, &auth, key_column.as_deref(), client_for).await
        }
        _ => Err(Error::Config(format!(
            "unsupported connector kind: {}",
            if kind.is_empty() { "unknown" } else { kind }
        ))),
    }
}

async fn fetch_http(
    config: &Value,
    auth: &Value,
    key_column: Option<&str>,
    client_for: ClientSource<'_>,
) -> Result<Vec<NormalizedRow>> {
    let url = config.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let client = client_for(url.to_string()).await?;
    let mut request = client
        .get(url)
        .header("Accept", "application/json, text/csv, text/plain")
        .timeout(std::time::Duration::from_millis(HTTP_TIMEOUT_MS));
    let mode = auth.get("mode").and_then(|v| v.as_str()).unwrap_or("");
    if mode == "header"
        && let (Some(name), Some(value)) = (
            auth.get("headerName").and_then(|v| v.as_str()),
            auth.get("headerValue").and_then(|v| v.as_str()),
        )
    {
        request = request.header(name, value);
    }
    if mode == "bearer"
        && let Some(token) = auth.get("token").and_then(|v| v.as_str())
    {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let response = request
        .send()
        .await
        .map_err(|e| Error::Config(format!("http: {e}")))?;
    if !response.status().is_success() {
        return Err(Error::Config(format!(
            "HTTP {}",
            response.status().as_u16()
        )));
    }
    if let Some(len) = response.content_length()
        && len > HTTP_MAX_BYTES
    {
        return Err(Error::Config(format!(
            "response too large ({}MB > 10MB cap)",
            len / 1024 / 1024
        )));
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    let mut body: Vec<u8> = Vec::new();
    let mut stream = response;
    while let Some(chunk) = stream
        .chunk()
        .await
        .map_err(|e| Error::Config(format!("read: {e}")))?
    {
        if body.len() + chunk.len() > HTTP_MAX_BYTES as usize {
            return Err(Error::Config(
                "response exceeded the 10MB cap mid-stream".into(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    let body_text = String::from_utf8_lossy(&body).to_string();
    let trimmed = body_text.trim_start();
    if content_type.contains("json") || trimmed.starts_with('{') || trimmed.starts_with('[') {
        let payload: Value = serde_json::from_str(&body_text)
            .map_err(|e| Error::Config(format!("invalid JSON: {e}")))?;
        normalize_rows(payload, key_column, "the JSON response")
    } else if content_type.contains("csv") || content_type.contains("plain") {
        let rows = parse_csv(&body_text, MAX_ROWS_PER_CONNECTOR);
        normalize_rows(Value::Array(rows), key_column, "CSV rows")
    } else {
        Err(Error::Config(format!(
            "unsupported content type: {}",
            if content_type.is_empty() {
                "(none)"
            } else {
                &content_type
            }
        )))
    }
}
pub(crate) fn parse_csv(text: &str, max_rows: usize) -> Vec<Value> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut field = String::new();
    let mut record: Vec<String> = Vec::new();
    let mut in_quotes = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    field.push('"');
                    i += 1;
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            i += 1;
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            ',' => {
                record.push(std::mem::take(&mut field));
            }
            '\r' | '\n' => {
                if ch == '\r' && chars.get(i + 1) == Some(&'\n') {
                    i += 1;
                }
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
                if records.len() > max_rows {
                    break;
                }
            }
            _ => field.push(ch),
        }
        i += 1;
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    if let Some(last) = records.last()
        && last.len() == 1
        && last[0].is_empty()
    {
        records.pop();
    }
    let Some(headers) = records.first() else {
        return Vec::new();
    };
    let headers: Vec<Option<&str>> = headers
        .iter()
        .map(|h| {
            let t = h.trim();
            (!t.is_empty()).then_some(t)
        })
        .collect();
    let mut rows = Vec::new();
    for rec in records.iter().take(max_rows + 1).skip(1) {
        let mut obj = Map::new();
        for (idx, h) in headers.iter().enumerate() {
            if let Some(h) = h {
                obj.insert(
                    (*h).to_string(),
                    json!(rec.get(idx).map(String::as_str).unwrap_or("")),
                );
            }
        }
        if !obj.is_empty() {
            rows.push(Value::Object(obj));
        }
    }
    rows
}

fn stable_key(data: &Map<String, Value>) -> String {
    let json = serde_json::to_string(data).unwrap_or_default();
    let mut h1: u32 = 0x811c_9dc5;
    for b in json.as_bytes() {
        h1 ^= u32::from(*b);
        h1 = h1.wrapping_mul(0x0100_0193);
    }
    format!("h{:x}-{}", h1, json.len())
}

fn normalize_rows(
    payload: Value,
    key_column: Option<&str>,
    source_label: &str,
) -> Result<Vec<NormalizedRow>> {
    let list: Vec<Value> = match &payload {
        Value::Array(items) => items.clone(),
        Value::Object(obj) => {
            if let Some(Value::Array(items)) = obj.get("data") {
                items.clone()
            } else if let Some(Value::Array(items)) = obj.get("rows") {
                items.clone()
            } else {
                vec![payload.clone()]
            }
        }
        _ => {
            return Err(Error::Config(format!(
                "{source_label} must be an array of objects (or {{ data: [...] }} / {{ rows: [...] }})"
            )));
        }
    };
    let list: Vec<Value> = list.into_iter().take(MAX_ROWS_PER_CONNECTOR).collect();
    let mut out = Vec::new();
    for item in list {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let mut data = Map::new();
        for (k, v) in obj {
            if v.is_null() {
                continue;
            }
            data.insert(k.clone(), v.clone());
        }
        let json = serde_json::to_string(&data).unwrap_or_default();
        if json.len() > MAX_ROW_BYTES {
            continue;
        }
        let row_key = key_column
            .and_then(|kc| data.get(kc))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| stable_key(&data));
        out.push((row_key, data));
    }
    Ok(out)
}

fn guess_type(values: &[&Value]) -> &'static str {
    let non_null: Vec<&&Value> = values
        .iter()
        .filter(|v| !v.is_null() && !matches!(**v, Value::String(s) if s.is_empty()))
        .collect();
    if non_null.is_empty() {
        return "text";
    }
    if non_null.iter().all(|v| v.is_number()) {
        return "number";
    }
    if non_null.iter().all(|v| v.is_boolean()) {
        return "boolean";
    }
    "text"
}

fn infer_schema(rows: &[NormalizedRow]) -> Option<Value> {
    if rows.is_empty() {
        return None;
    }
    let mut columns: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (_, data) in rows {
        for (k, v) in data {
            columns.entry(k.clone()).or_default().push(v.clone());
        }
    }
    let schema: Vec<Value> = columns
        .iter()
        .take(60)
        .map(|(name, values)| {
            let refs: Vec<&Value> = values.iter().collect();
            json!({ "name": name, "type": guess_type(&refs) })
        })
        .collect();
    Some(Value::Array(schema))
}

#[cfg(test)]
mod batch31_tests {
    use super::*;

    #[test]
    fn parse_csv_keeps_positional_alignment_across_empty_headers() {
        let rows = parse_csv("a,,c\n1,2,3\n", 100);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["a"], "1");
        assert_eq!(rows[0]["c"], "3", "c must receive the THIRD field");
        assert!(
            rows[0].get("").is_none(),
            "the unnamed column produces no key"
        );

        let plain = parse_csv("x,y\n10,20\n", 100);
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0]["x"], "10");
        assert_eq!(plain[0]["y"], "20");
    }
}

#[cfg(test)]
mod test_server {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    pub(super) fn serve_once(
        status: &'static str,
        content_type: &'static str,
        body: &'static str,
    ) -> (u16, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let port = listener.local_addr().expect("local address").port();
        listener
            .set_nonblocking(true)
            .expect("non-blocking listener");
        let thread = std::thread::spawn(move || {
            let started = Instant::now();
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if started.elapsed() > Duration::from_secs(10) {
                            return String::new();
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("accept: {error}"),
                }
            };
            stream.set_nonblocking(false).expect("blocking stream");
            let mut request = Vec::new();
            let mut buffer = [0u8; 2048];
            loop {
                let read = stream.read(&mut buffer).unwrap_or(0);
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if request.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
            stream
                .write_all(response.as_bytes())
                .expect("write the response");
            String::from_utf8_lossy(&request).into_owned()
        });
        (port, thread)
    }
}

#[cfg(test)]
mod pinned_client_tests {
    use super::test_server::serve_once;
    use super::*;

    #[test]
    fn a_pinned_client_reaches_the_checked_addresses_only() {
        let (port, server) = serve_once("200 OK", "text/csv", "a,b\n1,2\n");
        let addresses = vec!["127.0.0.1".to_string()];
        let url = format!("http://connector.test:{port}/rows.csv");
        let body = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime")
            .block_on(async {
                let client = connector_client(Some(("connector.test", port, &addresses)))
                    .expect("the pinned client is built");
                client
                    .get(&url)
                    .timeout(std::time::Duration::from_secs(10))
                    .send()
                    .await
                    .expect("the request goes to the pinned address")
                    .text()
                    .await
                    .expect("the response body")
            });
        let request = server.join().expect("the server thread");
        assert_eq!(body, "a,b\n1,2\n");
        assert!(
            request.starts_with("GET /rows.csv HTTP/1.1"),
            "the server saw {request:?}"
        );
    }

    #[test]
    fn a_pinned_client_is_refused_for_a_private_address() {
        let refused = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime")
            .block_on(pinned_client("http://192.168.1.10/rows.csv"))
            .expect_err("a private address must be refused before any request is made");
        let refused = refused.to_string();
        assert!(
            refused.contains("SSRF guard:") && refused.contains("RFC1918 private"),
            "{refused}"
        );
    }
}

#[cfg(test)]
mod audp12_tests {
    use super::test_server::serve_once;
    use super::*;
    use crate::db::DbHandle;
    use crate::event_bus::EventBus;

    fn db() -> DbHandle {
        let mut conn = rusqlite::Connection::open_in_memory().expect("in-memory db");
        crate::bootstrap::apply_all(&mut conn).expect("bootstrap");
        DbHandle::new(conn)
    }

    fn key_guard() -> std::sync::MutexGuard<'static, ()> {
        crate::settings::SECRETS_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    fn create_http(conn: &Connection, name: &str, auth: &Value) -> Value {
        create(
            conn,
            name,
            "http",
            &json!({"kind": "http", "url": "https://example.com/rows"}),
            auth,
            "manual",
            3600,
            false,
        )
        .expect("connector")
    }

    fn stored_auth_text(conn: &Connection, id: i64) -> String {
        conn.query_row(
            "SELECT auth FROM connectors WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .expect("auth column")
    }

    fn saved(conn: &Connection, key: &str) -> Option<String> {
        crate::settings::get_secret(conn, key)
            .expect("secret readable")
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn sync_error(conn: &Connection, id: i64) -> String {
        conn.query_row(
            "SELECT last_sync_error FROM connectors WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .expect("sync error")
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
    }

    #[test]
    fn sealed_credentials_are_never_returned_with_the_connector() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let handle = db();
        let (id, token_key) = handle.with_write(|conn| {
            let record = create_http(
                conn,
                "Ledger",
                &json!({"mode": "bearer", "token": "tok-secret"}),
            );
            let id = record["id"].as_i64().expect("id");
            (id, secret_key(id, "token"))
        });

        handle.with_read(|conn| {
            let stored = stored_auth_text(conn, id);
            assert_eq!(stored, r#"{"mode":"bearer"}"#);
            let blob: Vec<u8> = conn
                .query_row(
                    "SELECT value FROM secrets WHERE key = ?1",
                    params![token_key],
                    |r| r.get(0),
                )
                .expect("sealed row");
            assert!(
                !blob
                    .windows(b"tok-secret".len())
                    .any(|w| w == b"tok-secret"),
                "the envelope must not hold the plaintext"
            );
            let shown = [
                get(conn, id).expect("get").expect("row"),
                list(conn).expect("list").remove(0),
            ];
            for connector in shown {
                assert_eq!(connector["auth"]["mode"], "bearer");
                assert_eq!(connector["auth"]["token"], Value::Null);
                assert_eq!(connector["auth"]["hasToken"], true);
                assert_eq!(connector["auth"]["hasHeaderValue"], false);
            }
            assert_eq!(saved(conn, &token_key).as_deref(), Some("tok-secret"));
        });
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn an_update_without_a_credential_keeps_the_saved_one() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let handle = db();
        let config = json!({"kind": "http", "url": "https://example.com/rows"});
        let id = handle.with_write(|conn| {
            create_http(
                conn,
                "Ledger",
                &json!({"mode": "bearer", "token": "tok-secret"}),
            )["id"]
                .as_i64()
                .expect("id")
        });
        let token_key = secret_key(id, "token");
        let header_key = secret_key(id, "headerValue");

        let shown = handle
            .with_write(|conn| {
                update(
                    conn,
                    id,
                    "Ledger v2",
                    "http",
                    &config,
                    &json!({"mode": "bearer"}),
                    "manual",
                    60,
                    true,
                )
            })
            .expect("rename keeps the credential");
        assert_eq!(shown["name"], "Ledger v2");
        assert_eq!(shown["auth"]["hasToken"], true);
        handle.with_read(|conn| {
            assert_eq!(saved(conn, &token_key).as_deref(), Some("tok-secret"));
        });

        handle
            .with_write(|conn| {
                update(
                    conn,
                    id,
                    "Ledger v2",
                    "http",
                    &config,
                    &json!({"mode": "header", "headerName": "X-Api-Key", "headerValue": "k"}),
                    "manual",
                    60,
                    true,
                )
            })
            .expect("switch to header auth");
        handle.with_read(|conn| {
            assert_eq!(
                saved(conn, &token_key),
                None,
                "the other mode's credential goes"
            );
            assert_eq!(saved(conn, &header_key).as_deref(), Some("k"));
            let shown = get(conn, id).expect("get").expect("row");
            assert_eq!(shown["auth"]["headerName"], "X-Api-Key");
            assert_eq!(shown["auth"]["hasHeaderValue"], true);
            assert_eq!(shown["auth"]["hasToken"], false);
        });

        handle
            .with_write(|conn| {
                update(
                    conn,
                    id,
                    "Ledger v2",
                    "http",
                    &config,
                    &json!({}),
                    "manual",
                    60,
                    true,
                )
            })
            .expect("switch to no auth");
        handle.with_read(|conn| {
            assert_eq!(saved(conn, &token_key), None);
            assert_eq!(saved(conn, &header_key), None);
        });
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn plaintext_credentials_are_sealed_at_the_next_start() {
        let _g = key_guard();
        crate::settings::clear_master_key_for_tests();
        let handle = db();
        let id = handle
            .with_write(|conn| {
                conn.execute(
                    "INSERT INTO connectors (name, kind, config_json, auth, refresh_method,
                                            refresh_seconds, allowed_ai, enabled)
                     VALUES ('Legacy', 'http', '{\"kind\":\"http\",\"url\":\"https://example.com\"}',
                             '{\"mode\":\"header\",\"headerName\":\"X-Api-Key\",
                               \"headerValue\":\"legacy-key\"}', 'manual', 3600, 0, 1)",
                    [],
                )
                .expect("legacy row");
                conn.last_insert_rowid()
            });

        handle.with_read(|conn| {
            assert_eq!(seal_plaintext_credentials(conn).expect("no key"), 0);
            assert!(stored_auth_text(conn, id).contains("legacy-key"));
            let shown = get(conn, id).expect("get").expect("row");
            assert_eq!(shown["auth"]["hasHeaderValue"], true);
        });

        crate::settings::set_master_key_for_tests([7u8; 32]);
        handle.with_read(|conn| {
            assert_eq!(seal_plaintext_credentials(conn).expect("seal"), 1);
            assert_eq!(seal_plaintext_credentials(conn).expect("seal again"), 0);
            let stored = stored_auth_text(conn, id);
            assert!(!stored.contains("legacy-key"), "{stored}");
            assert_eq!(stored, r#"{"headerName":"X-Api-Key","mode":"header"}"#);
            let shown = get(conn, id).expect("get").expect("row");
            assert_eq!(shown["auth"]["headerName"], "X-Api-Key");
            assert_eq!(shown["auth"]["hasHeaderValue"], true);
            assert_eq!(
                saved(conn, &secret_key(id, "headerValue")).as_deref(),
                Some("legacy-key")
            );
        });
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn sealing_leaves_no_plaintext_copy_in_the_database_files() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let dir = crate::testkit::TempDir::new("spp-seal-scrub");
        let mut conn = Connection::open(dir.join("app.db")).expect("database file");
        conn.pragma_update(None, "journal_mode", "WAL")
            .expect("write-ahead logging");
        crate::bootstrap::apply_all(&mut conn).expect("bootstrap");
        let token = b"legacy-token-6d1e4b9c";
        conn.execute(
            "INSERT INTO connectors (name, kind, config_json, auth, refresh_method,
                                    refresh_seconds, allowed_ai, enabled)
             VALUES ('Legacy', 'http', '{\"kind\":\"http\",\"url\":\"https://example.com\"}',
                     '{\"mode\":\"bearer\",\"token\":\"legacy-token-6d1e4b9c\"}',
                     'manual', 3600, 0, 1)",
            [],
        )
        .expect("legacy row");
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .expect("move the legacy row into the database file");
        let files_with_token = || -> Vec<String> {
            std::fs::read_dir(dir.path())
                .expect("data folder")
                .flatten()
                .filter(|entry| {
                    entry.metadata().is_ok_and(|meta| meta.is_file())
                        && std::fs::read(entry.path()).is_ok_and(|bytes| {
                            bytes.windows(token.len()).any(|window| window == token)
                        })
                })
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        };
        assert!(
            !files_with_token().is_empty(),
            "the row written by the earlier version must be in the files before sealing"
        );

        assert_eq!(seal_plaintext_credentials(&conn).expect("seal"), 1);
        assert!(
            files_with_token().is_empty(),
            "a copy of the credential stayed behind in {:?}",
            files_with_token()
        );
        let restored: i64 = conn
            .pragma_query_value(None, "secure_delete", |row| row.get(0))
            .expect("secure_delete setting");
        assert_eq!(restored, 0);
        assert_eq!(
            get(&conn, 1).expect("get").expect("row")["auth"]["hasToken"],
            true
        );
        drop(conn);
        assert!(files_with_token().is_empty());
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn without_a_master_key_a_new_credential_is_refused_and_nothing_is_stored() {
        let _g = key_guard();
        crate::settings::clear_master_key_for_tests();
        let handle = db();
        let config = json!({"kind": "http", "url": "https://example.com/rows"});

        let refused = handle
            .with_write(|conn| {
                create(
                    conn,
                    "Ledger",
                    "http",
                    &config,
                    &json!({"mode": "bearer", "token": "tok-secret"}),
                    "manual",
                    3600,
                    false,
                )
            })
            .expect_err("refused without the key");
        let message = refused.to_string();
        assert!(
            message.contains("secrets master key is unavailable"),
            "{message}"
        );
        handle.with_read(|conn| {
            let rows: i64 = conn
                .query_row("SELECT COUNT(*) FROM connectors", [], |r| r.get(0))
                .expect("count");
            let secrets: i64 = conn
                .query_row("SELECT COUNT(*) FROM secrets", [], |r| r.get(0))
                .expect("count");
            assert_eq!((rows, secrets), (0, 0));
        });

        let id = handle
            .with_write(|conn| {
                conn.execute(
                    "INSERT INTO connectors (name, kind, config_json, auth, refresh_method,
                                            refresh_seconds, allowed_ai, enabled)
                     VALUES ('Legacy', 'http', '{\"kind\":\"http\",\"url\":\"https://example.com\"}',
                             '{\"mode\":\"header\",\"headerName\":\"X-Api-Key\",
                               \"headerValue\":\"legacy-key\"}', 'manual', 3600, 0, 1)",
                    [],
                )
                .expect("legacy row");
                conn.last_insert_rowid()
            });
        handle
            .with_write(|conn| {
                update(
                    conn,
                    id,
                    "Legacy v2",
                    "http",
                    &config,
                    &json!({"mode": "header", "headerName": "X-Api-Key"}),
                    "manual",
                    3600,
                    false,
                )
            })
            .expect("editing other fields still works");
        handle.with_read(|conn| {
            assert!(stored_auth_text(conn, id).contains("legacy-key"));
            let shown = get(conn, id).expect("get").expect("row");
            assert_eq!(shown["name"], "Legacy v2");
            assert_eq!(shown["auth"]["hasHeaderValue"], true);
        });
    }

    #[test]
    fn a_sealed_credential_cannot_be_moved_to_another_connector() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let handle = db();
        let (first, second) = handle.with_write(|conn| {
            let first = create_http(conn, "One", &json!({"mode": "bearer", "token": "tok-one"}));
            let second = create_http(conn, "Two", &json!({"mode": "bearer", "token": "tok-two"}));
            (
                first["id"].as_i64().expect("id"),
                second["id"].as_i64().expect("id"),
            )
        });
        handle.with_read(|conn| {
            let mut connector = get(conn, second).expect("get").expect("row");
            attach_credentials(conn, &mut connector).expect("attach");
            assert_eq!(connector["auth"]["token"], "tok-two");
        });

        handle.with_write(|conn| {
            conn.execute(
                "UPDATE secrets SET value = (SELECT value FROM secrets WHERE key = ?1)
                     WHERE key = ?2",
                params![secret_key(first, "token"), secret_key(second, "token")],
            )
            .expect("copy the envelope")
        });

        let dir = crate::testkit::TempDir::new("spp-sealed-refresh");
        let result = runtime().block_on(refresh(&handle, None, second, &dir));
        let result = result.expect("refresh call");
        assert!(!result.ok);
        let error = result.error.expect("error");
        assert!(error.contains("could not be decrypted"), "{error}");
        assert!(
            handle
                .with_read(|conn| sync_error(conn, second))
                .contains("could not be decrypted")
        );
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn a_refresh_without_a_saved_credential_reports_it() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let handle = db();
        let id = handle.with_write(|conn| {
            create_http(
                conn,
                "Ledger",
                &json!({"mode": "bearer", "token": "tok-secret"}),
            )
        })["id"]
            .as_i64()
            .expect("id");
        handle.with_write(|conn| {
            conn.execute("DELETE FROM secrets", [])
                .expect("the stored secrets are discarded");
        });

        let dir = crate::testkit::TempDir::new("spp-missing-credential");
        let result = runtime().block_on(refresh(&handle, None, id, &dir));
        let result = result.expect("refresh call");
        assert!(!result.ok);
        let error = result.error.expect("error");
        assert!(error.contains("no saved credential"), "{error}");
        assert!(error.contains(&format!("connector {id}")), "{error}");
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn deleting_a_connector_deletes_its_sealed_credentials() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let handle = db();
        let id = handle.with_write(|conn| {
            create_http(
                conn,
                "Ledger",
                &json!({"mode": "bearer", "token": "tok-secret"}),
            )
        })["id"]
            .as_i64()
            .expect("id");

        let deleted = handle.with_write(|conn| delete(conn, id)).expect("delete");
        assert!(deleted);

        handle.with_read(|conn| {
            assert_eq!(saved(conn, &secret_key(id, "token")), None);
            assert_eq!(saved(conn, &secret_key(id, "headerValue")), None);
            let left: i64 = conn
                .query_row("SELECT COUNT(*) FROM secrets", [], |r| r.get(0))
                .expect("count");
            assert_eq!(left, 0);
        });
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn audp12_update_edits_fields_and_guards_duplicate_names() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let handle = db();
        handle
            .with_write(|conn| {
                create(
                    conn,
                    "One",
                    "csv",
                    &json!({"kind": "csv", "file": "one.csv"}),
                    &json!({}),
                    "manual",
                    3600,
                    false,
                )?;
                create(
                    conn,
                    "Two",
                    "http",
                    &json!({"kind": "http", "url": "https://example.com"}),
                    &json!({"mode": "bearer", "token": "tok"}),
                    "manual",
                    600,
                    true,
                )
            })
            .expect("seed");

        let two_id = handle
            .with_read(|conn| {
                list(conn).map(|rows| {
                    rows.iter()
                        .find(|r| r["name"] == "Two")
                        .and_then(|r| r["id"].as_i64())
                })
            })
            .expect("list")
            .expect("two");
        let updated = handle
            .with_write(|conn| {
                update(
                    conn,
                    two_id,
                    "Two",
                    "http",
                    &json!({"kind": "http", "url": "https://example.com/v2"}),
                    &json!({"mode": "header", "headerName": "X-Api-Key", "headerValue": "k"}),
                    "manual",
                    120,
                    false,
                )
            })
            .expect("update");
        assert_eq!(updated["config"]["url"], "https://example.com/v2");
        assert_eq!(updated["auth"]["mode"], "header");
        assert_eq!(updated["allowed_ai"], 0);

        let err = handle
            .with_write(|conn| {
                update(
                    conn,
                    two_id,
                    "One",
                    "http",
                    &json!({"kind": "http", "url": "https://example.com/v2"}),
                    &json!({}),
                    "manual",
                    120,
                    false,
                )
            })
            .expect_err("duplicate name rejected");
        assert!(err.to_string().contains("already exists"), "got: {err}");

        let err = handle
            .with_write(|conn| {
                update(
                    conn,
                    999,
                    "Whatever",
                    "csv",
                    &json!({"kind": "csv", "file": "x.csv"}),
                    &json!({}),
                    "manual",
                    120,
                    false,
                )
            })
            .expect_err("missing id rejected");
        assert!(err.to_string().contains("not found"), "got: {err}");
        crate::settings::clear_master_key_for_tests();
    }

    fn pinned_source(port: u16) -> impl Fn(String) -> ClientFuture + Send + Sync {
        move |_: String| -> ClientFuture {
            Box::pin(async move {
                let addresses = vec!["127.0.0.1".to_string()];
                connector_client(Some(("connector.test", port, &addresses)))
            })
        }
    }

    fn refresh_over_http(handle: &DbHandle, id: i64, port: u16) -> Result<RefreshResult> {
        let dir = crate::testkit::TempDir::new("spp-http-refresh");
        let connector = handle
            .with_read(|conn| get(conn, id))
            .expect("the connector is readable")
            .expect("the connector exists");
        runtime().block_on(refresh_inner_with(
            handle,
            &connector,
            &dir,
            &pinned_source(port),
        ))
    }

    fn create_http_at(conn: &Connection, port: u16, auth: &Value) -> i64 {
        create(
            conn,
            "Ledger",
            "http",
            &json!({"kind": "http", "url": format!("http://connector.test:{port}/rows.csv")}),
            auth,
            "manual",
            3600,
            false,
        )
        .expect("the connector is created")["id"]
            .as_i64()
            .expect("id")
    }

    fn sync_state(conn: &Connection, id: i64) -> (Option<String>, Option<String>, Option<i64>) {
        conn.query_row(
            "SELECT last_sync_status, last_sync_error, last_sync_rows FROM connectors
             WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("the sync state")
    }

    fn stored_row_count(conn: &Connection, id: i64) -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM connector_rows WHERE connector_id = ?1",
            params![id],
            |r| r.get(0),
        )
        .expect("the stored rows")
    }

    #[test]
    fn a_refresh_sends_the_sealed_bearer_token_to_the_pinned_server() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let (port, server) = serve_once("200 OK", "text/csv", "sku,amount\nA-1,10\nA-2,20\n");
        let handle = db();
        let id = handle.with_write(|conn| {
            create_http_at(
                conn,
                port,
                &json!({"mode": "bearer", "token": "tok-secret"}),
            )
        });

        let result = refresh_over_http(&handle, id, port).expect("the fetch completes");

        assert!(result.ok, "{:?}", result.error);
        assert_eq!(result.rows, 2);
        let request = server.join().expect("the server thread");
        assert!(request.starts_with("GET /rows.csv HTTP/1.1"), "{request:?}");
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer tok-secret\r\n"),
            "{request:?}"
        );
        handle.with_read(|conn| {
            assert_eq!(
                sync_state(conn, id),
                (Some("ok".to_string()), None, Some(2))
            );
            assert_eq!(stored_row_count(conn, id), 2);
            assert!(!stored_auth_text(conn, id).contains("tok-secret"));
        });
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn a_refresh_sends_the_sealed_header_value_under_its_header_name() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let (port, server) = serve_once(
            "200 OK",
            "application/json",
            r#"{"data":[{"sku":"A-1","amount":10},{"sku":"A-2","amount":20}]}"#,
        );
        let handle = db();
        let id = handle.with_write(|conn| {
            create_http_at(
                conn,
                port,
                &json!({"mode": "header", "headerName": "X-Api-Key", "headerValue": "hv-secret"}),
            )
        });

        let result = refresh_over_http(&handle, id, port).expect("the fetch completes");

        assert!(result.ok, "{:?}", result.error);
        assert_eq!(result.rows, 2);
        let request = server.join().expect("the server thread");
        let headers = request.to_ascii_lowercase();
        assert!(headers.contains("x-api-key: hv-secret\r\n"), "{request:?}");
        assert!(!headers.contains("authorization:"), "{request:?}");
        handle.with_read(|conn| {
            assert_eq!(
                sync_state(conn, id),
                (Some("ok".to_string()), None, Some(2))
            );
            assert_eq!(stored_row_count(conn, id), 2);
            let stored = stored_auth_text(conn, id);
            assert_eq!(stored, r#"{"headerName":"X-Api-Key","mode":"header"}"#);
        });
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn a_refresh_reports_the_status_of_a_refusing_server() {
        let _g = key_guard();
        crate::settings::set_master_key_for_tests([7u8; 32]);
        let (port, server) = serve_once("401 Unauthorized", "text/plain", "denied\n");
        let handle = db();
        let id = handle.with_write(|conn| {
            create_http_at(
                conn,
                port,
                &json!({"mode": "bearer", "token": "tok-secret"}),
            )
        });

        let refused =
            refresh_over_http(&handle, id, port).expect_err("a refusing server fails the refresh");

        assert!(refused.to_string().contains("HTTP 401"), "{refused}");
        let request = server.join().expect("the server thread");
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer tok-secret\r\n"),
            "{request:?}"
        );
        handle.with_read(|conn| {
            assert_eq!(stored_row_count(conn, id), 0);
            assert_eq!(sync_state(conn, id), (None, None, None));
        });
        crate::settings::clear_master_key_for_tests();
    }

    #[test]
    fn audp12_refresh_emits_the_completion_event() {
        let handle = db();
        let dir = crate::testkit::TempDir::new("spp-audp12-refresh");
        std::fs::create_dir_all(dir.join("connectors")).expect("dir");
        std::fs::write(
            dir.join("connectors/ledger.csv"),
            "sku,amount\nA-1,10\nA-2,20\n",
        )
        .expect("csv");

        let record = handle
            .with_write(|conn| {
                create(
                    conn,
                    "Ledger",
                    "csv",
                    &json!({"kind": "csv", "file": "ledger.csv"}),
                    &json!({}),
                    "manual",
                    3600,
                    false,
                )
            })
            .expect("create");
        let id = record["id"].as_i64().expect("id");

        let bus = EventBus::default();
        let mut rx = bus.subscribe();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let result = rt
            .block_on(refresh(&handle, Some(&bus), id, &dir))
            .expect("refresh");
        assert!(result.ok, "csv refresh succeeds: {:?}", result.error);
        assert_eq!(result.rows, 2);

        let event = rx.try_recv().expect("ConnectorRefreshed emitted");
        match event {
            crate::events::ServerEvent::ConnectorRefreshed(e) => {
                assert_eq!(e.connector_id, id);
                assert_eq!(e.name, "Ledger");
                assert!(e.ok);
                assert_eq!(e.rows, 2);
            }
            other => panic!("wrong event: {other:?}"),
        }

        handle
            .with_write(|conn| {
                update(
                    conn,
                    id,
                    "Ledger",
                    "csv",
                    &json!({"kind": "csv", "file": "missing.csv"}),
                    &json!({}),
                    "manual",
                    3600,
                    false,
                )
            })
            .expect("break it");
        let result = rt
            .block_on(refresh(&handle, Some(&bus), id, &dir))
            .expect("refresh call");
        assert!(!result.ok);
        let event = rx.try_recv().expect("failure event emitted");
        match event {
            crate::events::ServerEvent::ConnectorRefreshed(e) => {
                assert_eq!(e.name, "Ledger");
                assert!(!e.ok);
                assert!(e.error.is_some());
            }
            other => panic!("wrong event: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
