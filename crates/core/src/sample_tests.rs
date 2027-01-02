use rusqlite::Connection;

use crate::bootstrap::apply_all;
use crate::sample::*;

fn conn() -> Connection {
    let mut c = Connection::open_in_memory().unwrap_or_else(|e| panic!("in-memory db: {e}"));
    apply_all(&mut c).unwrap_or_else(|e| panic!("bootstrap: {e}"));
    c
}

#[test]
fn sample_workspace_loads_removes_and_loads_again() {
    let c = conn();
    assert!(!is_loaded(&c), "fresh db has no sample workspace");
    let stats = load(&c).unwrap_or_else(|e| panic!("sample load: {e}"));
    assert_eq!(stats.conversations, 16, "sixteen sample conversations");
    assert_eq!(stats.customers, 10, "ten sample customers");
    assert_eq!(stats.documents, 6, "six knowledge documents");
    assert_eq!(stats.chats, 2, "one open and one ended chat");
    assert!(stats.threads >= 30, "threads seeded, got {}", stats.threads);
    assert!(is_loaded(&c));

    let total: i64 = c
        .query_row("SELECT COUNT(*) FROM conversations", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(total, 16, "sample conversations are the only ones");

    let active: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM conversations WHERE status = 'active'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert!(active >= 6, "active conversations present: {active}");

    let closed: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM conversations WHERE status = 'closed'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert!(closed >= 5, "closed conversations present: {closed}");

    let ratings: i64 = c
        .query_row("SELECT COUNT(*) FROM ratings", [], |r| r.get(0))
        .unwrap_or(0);
    assert!(ratings >= 5, "ratings present: {ratings}");

    let fts: i64 = c
        .query_row("SELECT COUNT(*) FROM fts_threads", [], |r| r.get(0))
        .unwrap_or(0);
    assert!(fts >= 30, "fts rows indexed: {fts}");

    let tags: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM conversation_tags ct
              JOIN tags t ON t.id = ct.tag_id WHERE t.name = 'sample'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(tags, 16, "every sample conversation carries the sample tag");

    let removed = remove(&c).unwrap_or_else(|e| panic!("sample remove: {e}"));
    assert_eq!(removed.conversations, 16);
    assert!(!is_loaded(&c));

    let left_conversations: i64 = c
        .query_row("SELECT COUNT(*) FROM conversations", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_conversations, 0, "conversations removed");

    let left_threads: i64 = c
        .query_row("SELECT COUNT(*) FROM conversation_threads", [], |r| {
            r.get(0)
        })
        .unwrap_or(0);
    assert_eq!(left_threads, 0, "threads removed");

    let left_ratings: i64 = c
        .query_row("SELECT COUNT(*) FROM ratings", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_ratings, 0, "ratings removed");

    let left_customers: i64 = c
        .query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_customers, 0, "customers removed");

    let left_mailboxes: i64 = c
        .query_row("SELECT COUNT(*) FROM mailboxes", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_mailboxes, 0, "mailboxes removed");

    let left_tags: i64 = c
        .query_row("SELECT COUNT(*) FROM tags", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_tags, 0, "tags removed");

    let left_chats: i64 = c
        .query_row("SELECT COUNT(*) FROM beacon_chats", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_chats, 0, "beacon chats removed");

    let left_docs: i64 = c
        .query_row("SELECT COUNT(*) FROM knowledge_documents", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_docs, 0, "knowledge documents removed");

    let left_sources: i64 = c
        .query_row("SELECT COUNT(*) FROM knowledge_sources", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_sources, 0, "knowledge sources removed");

    let left_jobs: i64 = c
        .query_row("SELECT COUNT(*) FROM outbound_jobs", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(left_jobs, 0, "outbound jobs removed");

    let second = load(&c).unwrap_or_else(|e| panic!("sample reload: {e}"));
    assert_eq!(second.conversations, 16, "reload works after removal");
}

#[test]
fn queued_reply_to_sample_ticket_is_removed_with_the_workspace() {
    let c = conn();
    load(&c).unwrap_or_else(|e| panic!("sample load: {e}"));
    let conv_local: i64 = c
        .query_row(
            "SELECT id FROM conversations WHERE remote_id = ?1",
            rusqlite::params![SAMPLE_ID_BASE + 50_001],
            |r| r.get(0),
        )
        .unwrap_or(0);
    c.execute(
        "INSERT INTO outbound_jobs (kind, conversation_id, payload)
         VALUES ('create_reply', ?1, '{\"sample\": true}')",
        rusqlite::params![conv_local],
    )
    .unwrap_or_else(|e| panic!("insert job: {e}"));
    remove(&c).unwrap_or_else(|e| panic!("sample remove: {e}"));
    let jobs: i64 = c
        .query_row("SELECT COUNT(*) FROM outbound_jobs", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(jobs, 0, "queued sample replies must not survive removal");
}

#[test]
fn sample_times_are_in_the_past_and_charts_have_points() {
    let c = conn();
    load(&c).unwrap_or_else(|e| panic!("sample load: {e}"));
    let future: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM conversations
              WHERE remote_id BETWEEN ?1 AND ?2
                AND created_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(future, 0, "no sample conversation is created in the future");

    let in_last_14d: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM conversations
              WHERE remote_id BETWEEN ?1 AND ?2
                AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-14 days')",
            rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert!(
        in_last_14d >= 14,
        "chart range covers sample history: {in_last_14d}"
    );
}

#[test]
fn double_load_is_rejected() {
    let c = conn();
    load(&c).unwrap_or_else(|e| panic!("sample load: {e}"));
    let second = load(&c);
    assert!(second.is_err(), "second load must be rejected");
}
