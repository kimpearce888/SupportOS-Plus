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
