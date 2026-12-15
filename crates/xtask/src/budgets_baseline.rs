use super::{Discard, LongFunction};

pub(super) const LONG_FUNCTIONS: &[LongFunction] = &[
    LongFunction {
        file: "crates/app-shell/src/app/chrome.rs",
        name: "nav_row",
        lines: 113,
    },
    LongFunction {
        file: "crates/app-shell/src/app/mod.rs",
        name: "execute_confirmed",
        lines: 122,
    },
    LongFunction {
        file: "crates/app-shell/src/app/mod.rs",
        name: "sidebar_ui",
        lines: 116,
    },
    LongFunction {
        file: "crates/app-shell/src/app/mod.rs",
        name: "ui_pass",
        lines: 157,
    },
    LongFunction {
        file: "crates/app-shell/src/app/mod.rs",
        name: "seed_fixture_for_screenshots",
        lines: 231,
    },
    LongFunction {
        file: "crates/app-shell/src/chart.rs",
        name: "line_chart_axes",
        lines: 137,
    },
    LongFunction {
        file: "crates/app-shell/src/design/mod.rs",
        name: "metric_tile",
        lines: 113,
    },
    LongFunction {
        file: "crates/app-shell/src/design/mod.rs",
        name: "message_card_with",
        lines: 110,
    },
    LongFunction {
        file: "crates/app-shell/src/icons.rs",
        name: "draw",
        lines: 396,
    },
    LongFunction {
        file: "crates/app-shell/src/main.rs",
        name: "main",
        lines: 126,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/ai_center/mod.rs",
        name: "copilot_ui",
        lines: 176,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/ai_center/mod.rs",
        name: "usage_ui",
        lines: 190,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/ai_center/mod.rs",
        name: "ai_record_ui",
        lines: 105,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/ai_center/mod.rs",
        name: "hub_roles_card_ui",
        lines: 119,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/automation.rs",
        name: "ui",
        lines: 224,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/automation.rs",
        name: "new_rule_ui",
        lines: 124,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/connectors.rs",
        name: "ui",
        lines: 141,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/connectors.rs",
        name: "new_connector_ui",
        lines: 133,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/custom_objects.rs",
        name: "ui",
        lines: 103,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/custom_objects.rs",
        name: "objects_ui",
        lines: 325,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/custom_objects.rs",
        name: "new_type_ui",
        lines: 131,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/customers.rs",
        name: "ui",
        lines: 242,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/dashboard.rs",
        name: "load_dashboard",
        lines: 296,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/dashboard.rs",
        name: "ui",
        lines: 202,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/diagnostics.rs",
        name: "event_log_card_ui",
        lines: 110,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/inbox/composer.rs",
        name: "composer_pane_ui",
        lines: 121,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/inbox/copilot.rs",
        name: "copilot_cards_ui",
        lines: 150,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/inbox/copilot.rs",
        name: "assistant_ui",
        lines: 108,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/inbox/list.rs",
        name: "conversation_rows_ui",
        lines: 133,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/inbox/list.rs",
        name: "action_bar_ui",
        lines: 304,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/inbox/mod.rs",
        name: "reload_detail",
        lines: 111,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/inbox/mod.rs",
        name: "ui",
        lines: 185,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/incidents.rs",
        name: "ui",
        lines: 150,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/issue_radar.rs",
        name: "ui",
        lines: 129,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/issue_radar.rs",
        name: "gap_candidate_ui",
        lines: 124,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/issue_radar.rs",
        name: "alerts_ui",
        lines: 117,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/issue_radar.rs",
        name: "known_ui",
        lines: 171,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/knowledge/mod.rs",
        name: "import_ui",
        lines: 111,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/knowledge/mod.rs",
        name: "documents_ui",
        lines: 147,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/knowledge/mod.rs",
        name: "drafts_ui",
        lines: 321,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/knowledge/mod.rs",
        name: "help_center_ui",
        lines: 209,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/live_chats.rs",
        name: "ui",
        lines: 106,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/live_chats.rs",
        name: "chat_row_ui",
        lines: 103,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/live_chats.rs",
        name: "chat_detail_ui",
        lines: 195,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/notifications.rs",
        name: "ui",
        lines: 140,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/onboarding.rs",
        name: "ui",
        lines: 133,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/operations.rs",
        name: "workload_ui",
        lines: 151,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/operations.rs",
        name: "library_ui",
        lines: 280,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/organizations.rs",
        name: "ui",
        lines: 173,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/outreach.rs",
        name: "campaigns_ui",
        lines: 141,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/outreach.rs",
        name: "new_campaign_ui",
        lines: 152,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/outreach.rs",
        name: "segments_ui",
        lines: 110,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/outreach.rs",
        name: "dnc_ui",
        lines: 110,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/reports/insights.rs",
        name: "insights_ui",
        lines: 288,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/reports/mod.rs",
        name: "reload",
        lines: 117,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/reports/mod.rs",
        name: "digest_ui",
        lines: 160,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/reports/mod.rs",
        name: "happiness_ui",
        lines: 102,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/reports/mod.rs",
        name: "help_scout_ui",
        lines: 107,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/reports/sla.rs",
        name: "sla_ui",
        lines: 182,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/reports/sla.rs",
        name: "builder_ui",
        lines: 291,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/search.rs",
        name: "ui",
        lines: 159,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/settings/helpscout_cards.rs",
        name: "hs_connection_card_ui",
        lines: 141,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/settings/helpscout_cards.rs",
        name: "hs_credentials_card_ui",
        lines: 108,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/settings/mod.rs",
        name: "general_ui",
        lines: 268,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/settings/mod.rs",
        name: "vector_index_ui",
        lines: 130,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/settings/mod.rs",
        name: "hours_ui",
        lines: 119,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/settings/mod.rs",
        name: "backups_ui",
        lines: 130,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/support_graph.rs",
        name: "ui",
        lines: 161,
    },
    LongFunction {
        file: "crates/app-shell/src/pages/sync_health.rs",
        name: "ui",
        lines: 267,
    },
    LongFunction {
        file: "crates/app-shell/src/palette.rs",
        name: "ui",
        lines: 150,
    },
    LongFunction {
        file: "crates/app-shell/src/palette.rs",
        name: "palette_hit_row",
        lines: 117,
    },
    LongFunction {
        file: "crates/core/src/ai_attributes/extraction.rs",
        name: "derive_signals",
        lines: 149,
    },
    LongFunction {
        file: "crates/core/src/ai_attributes/extraction.rs",
        name: "deterministic_records",
        lines: 153,
    },
    LongFunction {
        file: "crates/core/src/ai_eval.rs",
        name: "run_case",
        lines: 101,
    },
    LongFunction {
        file: "crates/core/src/ai_evidence.rs",
        name: "build",
        lines: 231,
    },
    LongFunction {
        file: "crates/core/src/ai_evidence.rs",
        name: "find_similar",
        lines: 181,
    },
    LongFunction {
        file: "crates/core/src/ai_local.rs",
        name: "analyze",
        lines: 111,
    },
    LongFunction {
        file: "crates/core/src/ai_pipeline/interaction.rs",
        name: "analyze_interaction",
        lines: 398,
    },
    LongFunction {
        file: "crates/core/src/ai_pipeline/mod.rs",
        name: "ensure_pipeline_schema",
        lines: 119,
    },
    LongFunction {
        file: "crates/core/src/ai_pipeline/mod.rs",
        name: "analyze_ticket",
        lines: 108,
    },
    LongFunction {
        file: "crates/core/src/ai_pipeline/mod.rs",
        name: "generate_draft",
        lines: 153,
    },
    LongFunction {
        file: "crates/core/src/ai_pipeline/mod.rs",
        name: "extract_memories",
        lines: 122,
    },
    LongFunction {
        file: "crates/core/src/ai_pipeline/mod.rs",
        name: "cluster_issues",
        lines: 166,
    },
    LongFunction {
        file: "crates/core/src/ai_pipeline/mod.rs",
        name: "draft_article",
        lines: 107,
    },
    LongFunction {
        file: "crates/core/src/ai_tools/execute.rs",
        name: "tool_get_customer_memory",
        lines: 118,
    },
    LongFunction {
        file: "crates/core/src/ai_tools/mod.rs",
        name: "definitions",
        lines: 224,
    },
    LongFunction {
        file: "crates/core/src/analytics.rs",
        name: "issue_radar_impl",
        lines: 132,
    },
    LongFunction {
        file: "crates/core/src/analytics.rs",
        name: "radar_clusters",
        lines: 124,
    },
    LongFunction {
        file: "crates/core/src/analytics.rs",
        name: "radar_extensions",
        lines: 294,
    },
    LongFunction {
        file: "crates/core/src/automation.rs",
        name: "execute_non_destructive",
        lines: 122,
    },
    LongFunction {
        file: "crates/core/src/automation.rs",
        name: "execute_approved_action",
        lines: 104,
    },
    LongFunction {
        file: "crates/core/src/automation.rs",
        name: "fire_trigger_for_conversation",
        lines: 158,
    },
    LongFunction {
        file: "crates/core/src/coaching/checks.rs",
        name: "check_internal_leakage",
        lines: 149,
    },
    LongFunction {
        file: "crates/core/src/coaching/mod.rs",
        name: "compute_ai_layer",
        lines: 130,
    },
    LongFunction {
        file: "crates/core/src/coaching/mod.rs",
        name: "review_draft",
        lines: 119,
    },
    LongFunction {
        file: "crates/core/src/connection_doctor.rs",
        name: "run_doctor",
        lines: 135,
    },
    LongFunction {
        file: "crates/core/src/connectors.rs",
        name: "fetch_rows",
        lines: 170,
    },
    LongFunction {
        file: "crates/core/src/copilot.rs",
        name: "chat",
        lines: 322,
    },
    LongFunction {
        file: "crates/core/src/embeddings.rs",
        name: "chunk_conversation",
        lines: 155,
    },
    LongFunction {
        file: "crates/core/src/embeddings.rs",
        name: "embed_pending_chunks",
        lines: 112,
    },
    LongFunction {
        file: "crates/core/src/helpscout_real/http.rs",
        name: "request_inner",
        lines: 164,
    },
    LongFunction {
        file: "crates/core/src/helpscout_real/mod.rs",
        name: "list_doc_articles",
        lines: 102,
    },
    LongFunction {
        file: "crates/core/src/inbox.rs",
        name: "list_conversations",
        lines: 136,
    },
    LongFunction {
        file: "crates/core/src/inbox.rs",
        name: "get_conversation",
        lines: 184,
    },
    LongFunction {
        file: "crates/core/src/interaction_engine/baseline.rs",
        name: "compute_outcome",
        lines: 140,
    },
    LongFunction {
        file: "crates/core/src/interaction_engine/baseline.rs",
        name: "heuristic_recommendation",
        lines: 139,
    },
    LongFunction {
        file: "crates/core/src/interaction_signals.rs",
        name: "heuristic_signals",
        lines: 194,
    },
    LongFunction {
        file: "crates/core/src/issue_impact.rs",
        name: "compute",
        lines: 211,
    },
    LongFunction {
        file: "crates/core/src/knowledge_store.rs",
        name: "freshness_report",
        lines: 118,
    },
    LongFunction {
        file: "crates/core/src/loopback.rs",
        name: "handle_callback",
        lines: 134,
    },
    LongFunction {
        file: "crates/core/src/mentions.rs",
        name: "parse_mentions",
        lines: 123,
    },
    LongFunction {
        file: "crates/core/src/migrations/db_breadth.rs",
        name: "create_missing_reference_tables",
        lines: 342,
    },
    LongFunction {
        file: "crates/core/src/migrations/db_breadth.rs",
        name: "add_missing_reference_columns",
        lines: 489,
    },
    LongFunction {
        file: "crates/core/src/migrations/db_breadth.rs",
        name: "create_missing_reference_indexes",
        lines: 133,
    },
    LongFunction {
        file: "crates/core/src/migrations/mirror_parity.rs",
        name: "apply_m047",
        lines: 146,
    },
    LongFunction {
        file: "crates/core/src/migrations/mirror_tables.rs",
        name: "apply_m039",
        lines: 233,
    },
    LongFunction {
        file: "crates/core/src/mirror.rs",
        name: "upsert_conversation",
        lines: 229,
    },
    LongFunction {
        file: "crates/core/src/mirror.rs",
        name: "upsert_customer_with",
        lines: 202,
    },
    LongFunction {
        file: "crates/core/src/notification_sweep.rs",
        name: "sweep_conversation_events",
        lines: 150,
    },
    LongFunction {
        file: "crates/core/src/operations.rs",
        name: "snapshot",
        lines: 233,
    },
    LongFunction {
        file: "crates/core/src/outreach/mod.rs",
        name: "campaign_validate",
        lines: 140,
    },
    LongFunction {
        file: "crates/core/src/outreach/mod.rs",
        name: "reconcile_recipient_states",
        lines: 206,
    },
    LongFunction {
        file: "crates/core/src/outreach/send.rs",
        name: "send_batch",
        lines: 253,
    },
    LongFunction {
        file: "crates/core/src/people_store/mod.rs",
        name: "get_customer_detail",
        lines: 208,
    },
    LongFunction {
        file: "crates/core/src/quality/mod.rs",
        name: "rebuild_gaps",
        lines: 196,
    },
    LongFunction {
        file: "crates/core/src/quality/mod.rs",
        name: "compute_qa_deterministic",
        lines: 138,
    },
    LongFunction {
        file: "crates/core/src/quality/qa_ai.rs",
        name: "compute_qa_ai_layer",
        lines: 126,
    },
    LongFunction {
        file: "crates/core/src/reports/config.rs",
        name: "parse_report_config_inner",
        lines: 191,
    },
    LongFunction {
        file: "crates/core/src/reports/config.rs",
        name: "parse_report_filters",
        lines: 191,
    },
    LongFunction {
        file: "crates/core/src/reports/mod.rs",
        name: "metric_spec",
        lines: 233,
    },
    LongFunction {
        file: "crates/core/src/reports/mod.rs",
        name: "execute_builder_query",
        lines: 136,
    },
    LongFunction {
        file: "crates/core/src/reports/mod.rs",
        name: "run_builder_report",
        lines: 113,
    },
    LongFunction {
        file: "crates/core/src/search/mod.rs",
        name: "apply_fts_migration",
        lines: 180,
    },
    LongFunction {
        file: "crates/core/src/search/mod.rs",
        name: "search_with_semantics",
        lines: 129,
    },
    LongFunction {
        file: "crates/core/src/segment/eval.rs",
        name: "tickets_for_customer_matching",
        lines: 110,
    },
    LongFunction {
        file: "crates/core/src/segment/eval.rs",
        name: "eval_customer_property",
        lines: 165,
    },
    LongFunction {
        file: "crates/core/src/segment/eval.rs",
        name: "eval_contact",
        lines: 194,
    },
    LongFunction {
        file: "crates/core/src/segment/eval.rs",
        name: "eval_ticket",
        lines: 306,
    },
    LongFunction {
        file: "crates/core/src/segment/eval.rs",
        name: "eval_organization_property",
        lines: 200,
    },
    LongFunction {
        file: "crates/core/src/segment/mod.rs",
        name: "node_to_json",
        lines: 146,
    },
    LongFunction {
        file: "crates/core/src/segment/mod.rs",
        name: "parse_segment_node",
        lines: 144,
    },
    LongFunction {
        file: "crates/core/src/segment/mod.rs",
        name: "build_rows",
        lines: 136,
    },
    LongFunction {
        file: "crates/core/src/segment/mod.rs",
        name: "explain_for",
        lines: 260,
    },
    LongFunction {
        file: "crates/core/src/segment/mod.rs",
        name: "walk",
        lines: 255,
    },
    LongFunction {
        file: "crates/core/src/sla.rs",
        name: "sla_alerts",
        lines: 165,
    },
    LongFunction {
        file: "crates/core/src/support_graph/derived.rs",
        name: "conversation_edges",
        lines: 149,
    },
    LongFunction {
        file: "crates/core/src/support_graph/mod.rs",
        name: "graph_stats",
        lines: 149,
    },
    LongFunction {
        file: "crates/core/src/support_graph/mod.rs",
        name: "graph_search",
        lines: 130,
    },
    LongFunction {
        file: "crates/core/src/support_graph/mod.rs",
        name: "neighbors_json",
        lines: 169,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/loops.rs",
        name: "reconcile",
        lines: 222,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/loops.rs",
        name: "sync_customers",
        lines: 163,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/loops.rs",
        name: "sync_conversations",
        lines: 145,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/loops.rs",
        name: "ingest_conversation",
        lines: 169,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/mod.rs",
        name: "sync_docs_only",
        lines: 105,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/mod.rs",
        name: "reconcile_docs_flat",
        lines: 119,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/mod.rs",
        name: "initial_sync",
        lines: 265,
    },
    LongFunction {
        file: "crates/core/src/sync_engine/mod.rs",
        name: "incremental_sync",
        lines: 179,
    },
    LongFunction {
        file: "crates/core/src/sync_schema.rs",
        name: "apply_inner",
        lines: 396,
    },
    LongFunction {
        file: "crates/core/src/translation.rs",
        name: "detect_language",
        lines: 138,
    },
    LongFunction {
        file: "crates/core/src/translation.rs",
        name: "translate",
        lines: 128,
    },
    LongFunction {
        file: "crates/core/src/webhook_handler.rs",
        name: "process_event",
        lines: 208,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/ai.rs",
        name: "run_ai_job",
        lines: 211,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/ai.rs",
        name: "run_translate_job",
        lines: 137,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/mod.rs",
        name: "execute_job",
        lines: 409,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/mod.rs",
        name: "on_after_initial_sync",
        lines: 105,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/mod.rs",
        name: "on_conversation_changed",
        lines: 145,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/ops.rs",
        name: "record_rating_job",
        lines: 106,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/ops.rs",
        name: "run_publish_article_draft_job",
        lines: 195,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/ops.rs",
        name: "run_saved_reply_write_job",
        lines: 130,
    },
    LongFunction {
        file: "crates/core/src/workers/execute/ops.rs",
        name: "run_webhook_health_job",
        lines: 138,
    },
    LongFunction {
        file: "crates/core/src/workers/mod.rs",
        name: "start",
        lines: 235,
    },
    LongFunction {
        file: "crates/core/src/workers/mod.rs",
        name: "execute_outbound",
        lines: 229,
    },
    LongFunction {
        file: "crates/core/src/workers/mod.rs",
        name: "maintenance",
        lines: 175,
    },
    LongFunction {
        file: "crates/core/src/workload.rs",
        name: "snapshot",
        lines: 113,
    },
];

pub(super) const DISCARDS: &[Discard] = &[
    Discard {
        file: "crates/app-shell/src/design/mod.rs",
        text: "let _ = t;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/design/mod.rs",
        text: "let _ = id_salt;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/design/mod.rs",
        text: "let _ = id;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/design/mod.rs",
        text: "let _ = id;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/design/mod.rs",
        text: "let _ = id;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/design/mod.rs",
        text: "let _ = scrim;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/design/mod.rs",
        text: "let _ = id;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/fatal.rs",
        text: "let _ = file.write_all(line.as_bytes());",
        why: "crash log write: the last-resort writer has nowhere else to report",
    },
    Discard {
        file: "crates/app-shell/src/fatal.rs",
        text: "let _ = std::process::Command::new(\"notify-send\")",
        why: "desktop notification on the fatal path: best effort",
    },
    Discard {
        file: "crates/app-shell/src/pages/inbox/list.rs",
        text: "let _ = head;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/single_instance.rs",
        text: "let _ = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) };",
        why: "raw FFI return code, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/single_instance.rs",
        text: "let _ = unsafe { UnlockFileEx(handle, 0, 1, 0, &raw mut overlapped) };",
        why: "raw FFI return code, not a Result",
    },
    Discard {
        file: "crates/app-shell/src/workers_host.rs",
        text: "let _ = thread.join();",
        why: "thread join after the worker stored its own result",
    },
    Discard {
        file: "crates/app-shell/src/workers_host.rs",
        text: "let _ = shutdown.send(());",
        why: "channel send: a dropped receiver is an expected shutdown",
    },
    Discard {
        file: "crates/app-shell/src/workers_host.rs",
        text: "let _ = thread.join();",
        why: "thread join after the worker stored its own result",
    },
    Discard {
        file: "crates/core/src/coaching/mod.rs",
        text: "let _ = HashMap::<String, String>::new();",
        why: "infallible constructor",
    },
    Discard {
        file: "crates/core/src/crypto.rs",
        text: "let _ = path;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/embeddings.rs",
        text: "let _ = ix.ensure_collection(points[0].vector.len());",
        why: "vector index maintenance returning a bool flag, not a Result",
    },
    Discard {
        file: "crates/core/src/embeddings.rs",
        text: "let _ = ix.ensure_collection(points[0].vector.len());",
        why: "vector index maintenance returning a bool flag, not a Result",
    },
    Discard {
        file: "crates/core/src/embeddings.rs",
        text: "let _ = ix.upsert(&points);",
        why: "vector index maintenance returning a bool flag, not a Result",
    },
    Discard {
        file: "crates/core/src/embeddings.rs",
        text: "let _ = index.drop_collection();",
        why: "vector index maintenance returning a bool flag, not a Result",
    },
    Discard {
        file: "crates/core/src/helpscout/inert.rs",
        text: "let _ = conversation_id;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/helpscout/inert.rs",
        text: "let _ = conversation_id;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/helpscout/inert.rs",
        text: "let _ = conversation_id;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/helpscout/inert.rs",
        text: "let _ = att;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/intelligence_features.rs",
        text: "let _ = record_incident_event(",
        why: "Result propagated with `?`; the value left over is ()",
    },
    Discard {
        file: "crates/core/src/intelligence_features.rs",
        text: "let _ = record_incident_event(",
        why: "Result propagated with `?`; the value left over is ()",
    },
    Discard {
        file: "crates/core/src/knowledge_store.rs",
        text: "let _ = old_content;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/logging.rs",
        text: "let _ = FILTER.set(installed.then_some(handle));",
        why: "logging internals: the logger cannot report its own failure",
    },
    Discard {
        file: "crates/core/src/logging.rs",
        text: "let _ = handle.modify(|f| *f = EnvFilter::new(directive_for(&level)));",
        why: "logging internals: the logger cannot report its own failure",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = retry.join();",
        why: "thread join after the worker stored its own result",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));",
        why: "loopback client socket: a vanished peer is not an error",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));",
        why: "loopback client socket: a vanished peer is not an error",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = method;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = std::net::TcpStream::connect((\"127.0.0.1\", self.port));",
        why: "loopback client socket: a vanished peer is not an error",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = thread.join();",
        why: "thread join after the worker stored its own result",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = stream.set_read_timeout(Some(READ_TIMEOUT));",
        why: "loopback client socket: a vanished peer is not an error",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = stream.set_write_timeout(Some(READ_TIMEOUT));",
        why: "loopback client socket: a vanished peer is not an error",
    },
    Discard {
        file: "crates/core/src/loopback.rs",
        text: "let _ = stream.shutdown(std::net::Shutdown::Write);",
        why: "loopback client socket: a vanished peer is not an error",
    },
    Discard {
        file: "crates/core/src/notification_sweep.rs",
        text: "let _ = completed;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/notification_sweep.rs",
        text: "let _ = created_at;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/notification_sweep.rs",
        text: "let _ = updated_at;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/notification_sweep.rs",
        text: "let _ = created_at;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/outreach/mod.rs",
        text: "let _ = email;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/outreach/send.rs",
        text: "let _ = reconcile_recipient_states(&c, campaign_id);",
        why: "tuple of recipient counts, not a Result",
    },
    Discard {
        file: "crates/core/src/outreach/send.rs",
        text: "let _ = skip_ineligible_recipients(&c, campaign_id);",
        why: "count of skipped recipients, not a Result",
    },
    Discard {
        file: "crates/core/src/outreach/send.rs",
        text: "let _ = campaign;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/outreach/send.rs",
        text: "let _ = error_or_remote;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/quality/qa_ai.rs",
        text: "let _ = get_qa(conn, conversation_id, false);",
        why: "optional read: None is a valid answer, not a failure",
    },
    Discard {
        file: "crates/core/src/quality/qa_ai.rs",
        text: "let _ = get_qa(conn, conversation_id, true);",
        why: "optional read: None is a valid answer, not a failure",
    },
    Discard {
        file: "crates/core/src/quality/qa_ai.rs",
        text: "let _ = get_qa(conn, conversation_id, true);",
        why: "optional read: None is a valid answer, not a failure",
    },
    Discard {
        file: "crates/core/src/quality/qa_ai.rs",
        text: "let _ = get_qa(conn, conversation_id, true);",
        why: "optional read: None is a valid answer, not a failure",
    },
    Discard {
        file: "crates/core/src/quality/qa_ai.rs",
        text: "let _ = (conv, &response_style, follow_up_count, clarification_count);",
        why: "tuple of plain values, not a Result",
    },
    Discard {
        file: "crates/core/src/sandbox.rs",
        text: "let _ = thread.join();",
        why: "thread join after the worker stored its own result",
    },
    Discard {
        file: "crates/core/src/segment/eval.rs",
        text: "let _ = b;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/sync_engine/loops.rs",
        text: "let _ = marked;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/sync_engine/mod.rs",
        text: "let _ = r;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/sync_engine/mod.rs",
        text: "let _ = self.finish_resource(\"customers\", r, &mut results);",
        why: "per-resource sync summary struct, not a Result",
    },
    Discard {
        file: "crates/core/src/sync_engine/mod.rs",
        text: "let _ = self.finish_resource(\"conversations\", r, &mut results);",
        why: "per-resource sync summary struct, not a Result",
    },
    Discard {
        file: "crates/core/src/sync_engine/mod.rs",
        text: "let _ = self.finish_resource(\"threads\", r, &mut results);",
        why: "per-resource sync summary struct, not a Result",
    },
    Discard {
        file: "crates/core/src/translation.rs",
        text: "let _ = start;",
        why: "plain value without a call, not a Result",
    },
    Discard {
        file: "crates/core/src/translation.rs",
        text: "let _ = dot;",
        why: "plain value without a call, not a Result",
    },
];
