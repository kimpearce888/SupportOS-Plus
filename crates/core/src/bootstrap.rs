use crate::error::Result;
use rusqlite::Connection;

struct BootStep {
    version: u32,
    label: &'static str,
    apply: fn(&Connection) -> Result<()>,
}

fn apply_m007_full(conn: &Connection) -> Result<()> {
    crate::automation::apply_m007(conn)?;
    crate::automation::ensure_main_rule_columns(conn)
}

fn apply_runtime_guards(conn: &Connection) -> Result<()> {
    crate::saved_views::ensure_inbox_views_table(conn)?;
    crate::oauth_state::ensure_oauth_states_table(conn)?;
    crate::jobs::ensure_jobs_table(conn)?;
    crate::interaction_signals::ensure_client_current_signals_table(conn)?;
    crate::interaction_signals::ensure_interaction_evidence_table(conn)?;
    crate::interaction_engine::ensure_schema(conn)?;
    crate::sla::ensure_sla_schema(conn)?;
    crate::ai_pipeline::ensure_pipeline_schema(conn)?;
    crate::copilot::ensure_copilot_schema(conn)?;
    crate::quality::ensure_quality_tables(conn)
}

const BOOT_STEPS: &[BootStep] = &[
    BootStep {
        version: 3,
        label: "fts5_reference_004",
        apply: crate::search::apply_fts_migration,
    },
    BootStep {
        version: 4,
        label: "m003_activity",
        apply: crate::activity::apply_m003,
    },
    BootStep {
        version: 5,
        label: "m004_ticket_states",
        apply: crate::ticket_states::apply_m004,
    },
    BootStep {
        version: 6,
        label: "m005_notifications",
        apply: crate::notifications::apply_m005,
    },
    BootStep {
        version: 7,
        label: "m006_side_threads",
        apply: crate::side_threads::apply_m006,
    },
    BootStep {
        version: 8,
        label: "m007_automation_rules",
        apply: apply_m007_full,
    },
    BootStep {
        version: 9,
        label: "m008_embeddings",
        apply: crate::embeddings::apply_m008,
    },
    BootStep {
        version: 10,
        label: "m009_ai_center",
        apply: crate::ai_center::apply_m009,
    },
    BootStep {
        version: 11,
        label: "m010_ai_analysis",
        apply: crate::ai_analysis::apply_m010,
    },
    BootStep {
        version: 12,
        label: "m011_to_m013_ai_features",
        apply: crate::ai_features::apply_m011_to_m013,
    },
    BootStep {
        version: 13,
        label: "m014_intelligence",
        apply: crate::intelligence::apply_m014,
    },
    BootStep {
        version: 14,
        label: "m015_to_m019_intelligence_features",
        apply: crate::intelligence_features::apply_m015_to_m019,
    },
    BootStep {
        version: 15,
        label: "m020_to_m022_reports",
        apply: crate::reports::apply_m020_to_m022,
    },
    BootStep {
        version: 16,
        label: "m023_to_m025_outreach",
        apply: crate::outreach::apply_m023_to_m025,
    },
    BootStep {
        version: 17,
        label: "m026_to_m027_data_tools",
        apply: crate::data_tools::apply_m026_to_m027,
    },
    BootStep {
        version: 18,
        label: "m028_inbox",
        apply: crate::inbox::apply_m028,
    },
    BootStep {
        version: 19,
        label: "m029_sync_schema",
        apply: crate::sync_schema::apply_m029,
    },
    BootStep {
        version: 20,
        label: "m030_conversation_ops",
        apply: crate::conversation_ops::apply_m030,
    },
    BootStep {
        version: 21,
        label: "m031_outreach",
        apply: crate::outreach::apply_m031,
    },
    BootStep {
        version: 22,
        label: "m032_ticket_states",
        apply: crate::ticket_states::apply_m032,
    },
    BootStep {
        version: 23,
        label: "m033_ai_attributes",
        apply: crate::ai_attributes::apply_m033,
    },
    BootStep {
        version: 24,
        label: "m034_reports",
        apply: crate::reports::apply_m034,
    },
    BootStep {
        version: 25,
        label: "m035_incidents",
        apply: crate::intelligence_features::apply_m035,
    },
    BootStep {
        version: 26,
        label: "m036_customer_events",
        apply: crate::customer_events::apply_m036,
    },
    BootStep {
        version: 27,
        label: "m037_maintenance",
        apply: crate::maintenance::apply_m037,
    },
    BootStep {
        version: 28,
        label: "m038_connectors",
        apply: crate::connectors::apply_m038,
    },
    BootStep {
        version: 29,
        label: "m039_mirror_tables",
        apply: crate::mirror_tables::apply_m039,
    },
    BootStep {
        version: 30,
        label: "m040_db_breadth",
        apply: crate::db_breadth::apply_m040,
    },
    BootStep {
        version: 31,
        label: "m041_incident_workspace",
        apply: crate::intelligence_features::apply_m041,
    },
    BootStep {
        version: 32,
        label: "runtime_table_guards",
        apply: apply_runtime_guards,
    },
    BootStep {
        version: 33,
        label: "m042_sync_cursors_reference",
        apply: crate::sync_schema::apply_m042,
    },
    BootStep {
        version: 34,
        label: "m043_hs_rate_limit",
        apply: crate::helpscout_real::apply_m043,
    },
    BootStep {
        version: 35,
        label: "m044_mirror_schema_completion",
        apply: crate::mirror_parity::apply_m044,
    },
    BootStep {
        version: 36,
        label: "m045_threads_actor_model",
        apply: crate::mirror_parity::apply_m045,
    },
    BootStep {
        version: 37,
        label: "m046_base_mirror_fks",
        apply: crate::mirror_parity::apply_m046,
    },
    BootStep {
        version: 38,
        label: "m047_conversations_reference_shape",
        apply: crate::mirror_parity::apply_m047,
    },
    BootStep {
        version: 39,
        label: "m048_webhook_events_schema",
        apply: crate::webhook::apply_m048_webhook_events,
    },
    BootStep {
        version: 40,
        label: "m049_secret_envelope",
        apply: crate::settings::apply_m049_secret_envelope,
    },
    BootStep {
        version: 41,
        label: "m050_diagnostics_log",
        apply: crate::audit::apply_m050,
    },
    BootStep {
        version: 42,
        label: "m051_outbound_dispatch",
        apply: crate::outbound::apply_m051,
    },
    BootStep {
        version: 43,
        label: "m052_sweep_stage_cleanup",
        apply: crate::sync_schema::apply_m052,
    },
    BootStep {
        version: 44,
        label: "m053_oauth_token_envelope",
        apply: crate::helpscout_real::apply_m053_oauth_token_envelope,
    },
    BootStep {
        version: 45,
        label: "m054_ai_runs_endpoint",
        apply: crate::ai_hub::apply_m054_ai_runs_endpoint,
    },
    BootStep {
        version: 46,
        label: "m055_chunk_kind",
        apply: crate::embeddings::apply_m055_chunk_kind,
    },
    BootStep {
        version: 47,
        label: "m056_article_drafts",
        apply: crate::knowledge_store::apply_m056_article_drafts,
    },
    BootStep {
        version: 48,
        label: "m057_ai_digests",
        apply: crate::digest::apply_m057_ai_digests,
    },
    BootStep {
        version: 49,
        label: "m058_hs_report_cache",
        apply: crate::reports_api::apply_m058_hs_report_cache,
    },
    BootStep {
        version: 50,
        label: "m059_beacon_chats",
        apply: crate::chats::apply_m059_beacon_chats,
    },
    BootStep {
        version: 51,
        label: "m060_automation_once_guard",
        apply: crate::automation::apply_m060_automation_once_guard,
    },
    BootStep {
        version: 52,
        label: "m061_knowledge_chunk_attempts",
        apply: crate::embeddings::apply_m061_knowledge_chunk_attempts,
    },
    BootStep {
        version: 53,
        label: "m062_customer_chats_upgrade_guard",
        apply: crate::mirror_tables::apply_m062_customer_chats,
    },
    BootStep {
        version: 54,
        label: "m063_drop_orphan_tables",
        apply: crate::migrations::cleanup::apply_m063_drop_orphan_tables,
    },
    BootStep {
        version: 55,
        label: "m064_vector_index_setting_key",
        apply: crate::settings::apply_m064_vector_index_setting_key,
    },
    BootStep {
        version: 56,
        label: "m065_provider_surface",
        apply: crate::mirror_tables::apply_m065_provider_surface,
    },
    BootStep {
        version: 57,
        label: "m066_secret_binding",
        apply: crate::settings::apply_m066_secret_binding,
    },
    BootStep {
        version: 58,
        label: "m067_drop_orphan_tables",
        apply: crate::migrations::cleanup::apply_m067_drop_orphan_tables,
    },
    BootStep {
        version: 59,
        label: "m068_drop_orphan_scaffolding",
        apply: crate::migrations::cleanup::apply_m068_drop_orphan_scaffolding,
    },
    BootStep {
        version: 60,
        label: "m069_restore_wired_tables",
        apply: crate::migrations::cleanup::apply_m069_restore_wired_tables,
    },
];

fn apply_boot_steps(conn: &mut Connection, steps: &[BootStep]) -> Result<()> {
    let current = crate::db::latest_version(conn)?;
    for step in steps {
        if step.version <= current {
            continue;
        }
        tracing::info!(
            version = step.version,
            label = step.label,
            "applying migration"
        );
        conn.pragma_update(None, "foreign_keys", "OFF")?;
        let applied = apply_one_step(conn, step);
        conn.pragma_update(None, "foreign_keys", "ON")?;
        applied?;
    }
    Ok(())
}

fn apply_one_step(conn: &mut Connection, step: &BootStep) -> Result<()> {
    let tx = conn.transaction()?;
    (step.apply)(&tx).map_err(|e| crate::error::Error::Migration {
        version: step.version,
        message: e.to_string(),
    })?;
    let violations: i64 =
        tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })?;
    if violations > 0 {
        let first: Option<(String, i64, String)> = tx
            .query_row(
                "SELECT \"table\", rowid, \"parent\" FROM pragma_foreign_key_check LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        return Err(crate::error::Error::Migration {
            version: step.version,
            message: format!(
                "foreign_key_check reports {violations} dangling reference(s), \
                 e.g. {first:?}"
            ),
        });
    }
    tx.execute(
        "INSERT INTO _migrations (version, label) VALUES (?1, ?2)",
        rusqlite::params![i64::from(step.version), step.label],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn apply_all(conn: &mut Connection) -> Result<()> {
    crate::db::ensure_migrations_table(conn)?;
    if let Some(db_path) = crate::db::db_file_path(conn) {
        let key_path = crate::settings::key_file_for(&db_path);
        crate::settings::init_master_key_for_db(&key_path, conn)?;
    }
    crate::migrations::run_all(conn)?;
    apply_boot_steps(conn, BOOT_STEPS)?;
    crate::log_failure(
        crate::settings::apply_m066_secret_binding(conn),
        "bind stored secrets to their setting names",
    );
    crate::log_failure(
        crate::connectors::seal_plaintext_credentials(conn),
        "seal connector credentials",
    );
    Ok(())
}
