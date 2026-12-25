use rusqlite::Connection;

use crate::error::Result;

pub(crate) fn apply_m063_drop_orphan_tables(conn: &Connection) -> Result<()> {
    const ORPHAN_TABLES: &[&str] = &[
        "campaign_recipients",
        "campaigns",
        "side_thread_mentions",
        "side_thread_messages",
        "side_thread_participants",
        "side_threads",
        "state_transitions",
        "verified_drafts",
        "interaction_signals",
        "support_cases",
        "known_issue_refs",
        "thread_participants",
        "notification_prefs",
        "knowledge_doc_usage",
        "report_snapshots",
        "daily_metrics",
        "release_events",
        "routing_configurations",
        "encrypted_sync_log",
    ];
    for table in ORPHAN_TABLES {
        conn.execute(&format!("DROP TABLE IF EXISTS \"{table}\""), [])?;
    }
    crate::log_failure(
        conn.execute("UPDATE app_state SET schema_version = 54 WHERE id = 1", []),
        "record schema version 54",
    );
    Ok(())
}

pub(crate) fn apply_m067_drop_orphan_tables(conn: &Connection) -> Result<()> {
    const ORPHAN_TABLES: &[&str] = &["webhook_configs", "known_issue_conversations", "docs"];
    for table in ORPHAN_TABLES {
        conn.execute(&format!("DROP TABLE IF EXISTS \"{table}\""), [])?;
    }
    conn.execute("DROP INDEX IF EXISTS idx_docs_collection", [])?;
    conn.execute(
        "DROP INDEX IF EXISTS idx_known_issue_conversations_conversation",
        [],
    )?;
    crate::log_failure(
        conn.execute("UPDATE app_state SET schema_version = 58 WHERE id = 1", []),
        "record schema version 58",
    );
    Ok(())
}

pub(crate) fn apply_m068_drop_orphan_scaffolding(conn: &Connection) -> Result<()> {
    const ORPHAN_TABLES: &[&str] = &[
        "inbox_views",
        "conversation_fields",
        "client_human_overrides",
        "interaction_overrides",
        "incident_refs",
        "metric_definitions",
    ];
    for table in ORPHAN_TABLES {
        conn.execute(&format!("DROP TABLE IF EXISTS \"{table}\""), [])?;
    }
    conn.execute("DROP INDEX IF EXISTS idx_conversation_fields_conv", [])?;
    conn.execute("DROP INDEX IF EXISTS idx_client_overrides_customer", [])?;
    conn.execute("DROP INDEX IF EXISTS idx_incident_refs_incident", [])?;
    crate::log_failure(
        conn.execute("UPDATE app_state SET schema_version = 59 WHERE id = 1", []),
        "record schema version 59",
    );
    Ok(())
}

pub(crate) fn apply_m069_restore_wired_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS inbox_views (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            description TEXT,
            definition TEXT NOT NULL,
            sort_order INTEGER NOT NULL DEFAULT 0,
            folder TEXT,
            version INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE TABLE IF NOT EXISTS client_human_overrides (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            customer_id INTEGER NOT NULL,
            field TEXT NOT NULL,
            ai_value TEXT,
            human_value TEXT NOT NULL,
            reason TEXT,
            created_by TEXT NOT NULL DEFAULT 'user',
            active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_client_overrides_customer
            ON client_human_overrides(customer_id, active);
        CREATE TABLE IF NOT EXISTS interaction_overrides (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            customer_id INTEGER NOT NULL,
            field       TEXT NOT NULL,
            value       TEXT NOT NULL,
            reason      TEXT,
            created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
            updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
            UNIQUE (customer_id, field)
        );
        CREATE TABLE IF NOT EXISTS incident_refs (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            incident_id INTEGER NOT NULL REFERENCES incidents (id) ON DELETE CASCADE,
            system      TEXT NOT NULL,
            reference   TEXT NOT NULL,
            url         TEXT,
            title       TEXT,
            status      TEXT,
            notes       TEXT,
            created_at  TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_incident_refs_incident
            ON incident_refs(incident_id);
        CREATE TABLE IF NOT EXISTS metric_definitions (
            key          TEXT PRIMARY KEY,
            name         TEXT NOT NULL,
            description  TEXT,
            formula      TEXT,
            source       TEXT NOT NULL DEFAULT 'local',
            limitations  TEXT
        );",
    )?;
    conn.execute("UPDATE app_state SET schema_version = 60 WHERE id = 1", [])?;
    Ok(())
}
