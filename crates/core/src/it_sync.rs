use std::sync::Arc;

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::DbHandle;
use crate::helpscout_real::{HsCredentials, RealHelpScoutProvider};
use crate::mockserver::{MockRequest, MockResponse, MockServer};
use crate::sync_engine::SyncEngine;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
}

fn fixture_db() -> DbHandle {
    let mut conn = Connection::open_in_memory().expect("in-memory connection");
    crate::bootstrap::apply_all(&mut conn).expect("migrations");
    DbHandle::new(conn)
}

struct Fixture {
    conversations: Vec<Value>,
    threads: std::collections::HashMap<i64, Vec<Value>>,
}

impl Fixture {
    fn new() -> Self {
        let conv = |id: i64, number: i64, subject: &str, customer: i64, tags: &[&str]| {
            json!({
                "id": id, "number": number, "type": "email",
                "source": {"type": "email", "via": "customer"},
                "subject": subject, "preview": "preview…",
                "status": "active", "state": "published", "mailboxId": 1,
                "assignee": {"id": 42, "type": "user"},
                "primaryCustomer": {"id": customer},
                "createdAt": "2026-10-01T10:00:00Z",
                "userUpdatedAt": "2026-10-02T10:00:00Z",
                "threads": 2,
                "tags": tags.iter().map(|t| json!({"tag": t})).collect::<Vec<_>>()
            })
        };
        let thread = |id: i64, conv: i64, kind: &str, body: &str| {
            json!({
                "id": id, "type": kind, "status": "active", "state": "published",
                "body": body, "conversationId": conv,
                "createdAt": "2026-10-01T11:00:00Z",
                "to": [{"id": 900 + conv, "email": format!("c{conv}@example.com")}]
            })
        };
        let mut threads = std::collections::HashMap::new();
        threads.insert(
            101,
            vec![
                thread(501, 101, "customer", "I cannot log in"),
                thread(502, 101, "message", "We are on it"),
            ],
        );
        threads.insert(102, vec![thread(503, 102, "customer", "Billing question")]);
        threads.insert(103, vec![thread(504, 103, "customer", "Another issue")]);
        Self {
            conversations: vec![
                conv(101, 778, "Login broken", 901, &["login", "urgent"]),
                conv(102, 779, "Invoice wrong", 902, &["billing"]),
                conv(103, 780, "Feature request", 903, &[]),
            ],
            threads,
        }
    }
}

fn user_status_json(remote: i64) -> Value {
    json!({
        "user": {"id": remote},
        "email": {"status": "active", "updatedAt": "2026-10-02T00:00:00Z"},
        "chat": {"status": "away", "mailboxStatuses": {"1": "active"}}
    })
}

fn fixture_handler(fix: &Fixture) -> crate::mockserver::Handler {
    let conversations = fix.conversations.clone();
    let threads = fix.threads.clone();
    let me_json = json!({
        "id": 42, "firstName": "Kim", "lastName": "Pearce",
        "email": "kim@example.com", "role": "owner", "type": "user"
    });
    let users_json = json!({"_embedded": {"users": [
        me_json.clone(),
        {"id": 43, "firstName": "Ada", "lastName": "Byron", "type": "user"}
    ]}, "page": {"number": 1, "totalPages": 1}});
    let system_users = json!({
        "_embedded": {"system_users": [{"id": 44, "firstName": "Sys", "type": "system_user"}]}
    });
    let teams = json!({"_embedded": {"teams": [
        {"id": 61, "name": "Tier 1", "initials": "T1", "mention": "tier1"}
    ]}});
    let mailboxes = json!({"_embedded": {"mailboxes": [
        {"id": 1, "name": "Support", "slug": "support", "email": "support@example.com"},
        {"id": 2, "name": "Billing", "slug": "billing", "email": "billing@example.com"}
    ]}});
    let tag = |id: i64, t: &str| json!({"id": id, "slug": t, "name": t});
    let customer = |id: i64, first: &str| {
        json!({"id": id, "firstName": first, "lastName": "Doe",
               "emails": [{"value": format!("{first}@example.com")}],
               "organization": "Analytical Engines", "organizationId": 5})
    };
    Arc::new(move |req: &MockRequest| {
        let query_page = req.query_param("page").unwrap_or_default();
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/users/me") => MockResponse::json(200, me_json.to_string()),
            ("GET", "/v2/users") => MockResponse::json(200, users_json.to_string()),
            ("GET", "/v3/system-users") => MockResponse::json(200, system_users.to_string()),
            ("GET", "/v2/teams") => MockResponse::json(200, teams.to_string()),
            ("GET", "/v2/teams/61/members") => MockResponse::json(
                200,
                json!({"_embedded": {"users": [{"id": 42}, {"id": 43}]},
                       "page": {"number": 1, "totalPages": 1}}),
            ),
            ("GET", "/v2/mailboxes") => MockResponse::json(200, mailboxes.to_string()),
            ("GET", "/v2/mailboxes/1/folders") => MockResponse::json(
                200,
                json!({"_embedded": {"folders": [
                    {"id": 11, "name": "Unassigned", "type": "unassigned", "totalCount": 3}
                ]}}),
            ),
            ("GET", "/v2/mailboxes/2/folders") => {
                MockResponse::json(200, json!({"_embedded": {"folders": []}}))
            }
            ("GET", "/v2/tags") if query_page == "1" => MockResponse::json(
                200,
                json!({"_embedded": {"tags": [tag(1, "alpha"), tag(2, "beta")]},
                       "page": {"number": 1, "totalPages": 2}}),
            ),
            ("GET", "/v2/tags") if query_page == "2" => MockResponse::json(
                200,
                json!({"_embedded": {"tags": [tag(3, "gamma"), tag(4, "delta")]},
                       "page": {"number": 2, "totalPages": 2}}),
            ),
            ("GET", "/v2/mailboxes/1/fields") => MockResponse::json(
                200,
                json!({"_embedded": {"fields": [
                    {"id": 21, "name": "Severity", "type": "dropdown", "order": 0,
                     "options": [{"id": 31, "label": "High", "order": 1}]}
                ]}}),
            ),
            ("GET", "/v2/mailboxes/2/fields") => {
                MockResponse::json(200, json!({"_embedded": {"fields": []}}))
            }
            ("GET", "/v2/customer-properties") => MockResponse::json(
                200,
                json!({"_embedded": {"customer-properties": [{"id": 71, "name": "Plan", "slug": "plan", "type": "text"}]}}),
            ),
            ("GET", "/v2/organizations/properties") => MockResponse::json(
                200,
                json!({"_embedded": {"organization-properties": [{"name": "Region", "slug": "region", "type": "text"}]}}),
            ),
            ("GET", "/v2/organizations") => MockResponse::json(
                200,
                json!({"_embedded": {"organizations": [
                    {"id": 5, "name": "Analytical Engines", "domains": ["example.com"]}
                ]}, "page": {"number": 1, "totalPages": 1}}),
            ),
            ("GET", "/v2/organizations/5") => MockResponse::json(
                200,
                json!({"id": 5, "name": "Analytical Engines", "domains": ["example.com"],
                "properties": [
                 {"definitionId": 81, "slug": "region", "name": "Region", "type": "text", "value": "EU"}
                ]}),
            ),
            ("GET", "/v3/customers") if req.query_param("cursor").is_none() => MockResponse::json(
                200,
                json!({
                    "_embedded": {"customers": [customer(901, "Ann"), customer(902, "Bob")]},
                    "page": {"nextCursor": "c2"}
                }),
            ),
            ("GET", "/v3/customers") => MockResponse::json(
                200,
                json!({"_embedded": {"customers": [customer(903, "Cid")]}}),
            ),
            ("GET", "/v2/mailboxes/1/saved-replies") => {
                MockResponse::json(200, json!([{"id": 51, "name": "Hello", "preview": "Hi"}]))
            }
            ("GET", "/v2/mailboxes/1/saved-replies/51") => MockResponse::json(
                200,
                json!({"id": 51, "name": "Hello", "text": "Hi there!", "chatText": "Hi there!"}),
            ),
            ("GET", "/v2/mailboxes/2/saved-replies") => MockResponse::json(200, json!([])),
            ("GET", "/v2/workflows") => MockResponse::json(
                200,
                json!({"_embedded": {"workflows": [
                    {"id": 71, "name": "Auto-tag", "type": "manual", "status": "active", "mailboxId": 1},
                    {"id": 72, "name": "Escalate", "type": "automatic", "status": "active", "mailboxId": 1}
                ]}, "page": {"number": 1, "totalPages": 1}}),
            ),
            ("GET", "/v3/conversations") if req.query_param("cursor").is_none() => {
                let first_two: Vec<Value> = conversations.iter().take(2).cloned().collect();
                MockResponse::json(
                    200,
                    json!({
                        "_embedded": {"conversations": first_two},
                        "_links": {"next": {"href": "/v3/conversations?cursor=p2"}}
                    }),
                )
            }
            ("GET", "/v3/conversations") => {
                let rest: Vec<Value> = conversations.iter().skip(2).cloned().collect();
                MockResponse::json(200, json!({"_embedded": {"conversations": rest}}))
            }
            ("GET", p) if p.starts_with("/v3/conversations/") && p.ends_with("/threads") => {
                let conv: i64 = p
                    .trim_start_matches("/v3/conversations/")
                    .trim_end_matches("/threads")
                    .parse()
                    .unwrap_or(0);
                let list: Vec<Value> = threads.get(&conv).cloned().unwrap_or_default();
                MockResponse::json(200, json!({"_embedded": {"threads": list}}))
            }
            ("GET", p) if p.starts_with("/v3/conversations/") => {
                let conv: i64 = p
                    .trim_start_matches("/v3/conversations/")
                    .parse()
                    .unwrap_or(0);
                match conversations
                    .iter()
                    .find(|c| c["id"].as_i64() == Some(conv))
                {
                    Some(c) => MockResponse::json(200, c.to_string()),
                    None => MockResponse::json(404, r#"{"error":"not found"}"#),
                }
            }
            ("GET", p) if p.starts_with("/v2/users/") && p.ends_with("/status") => {
                let remote: i64 = p
                    .trim_start_matches("/v2/users/")
                    .trim_end_matches("/status")
                    .parse()
                    .unwrap_or(0);
                MockResponse::json(200, user_status_json(remote).to_string())
            }
            _ => MockResponse::json(404, json!({"error": "unexpected path"}).to_string()),
        }
    })
}

fn mock_with_fixture(fix: &Fixture) -> MockServer {
    MockServer::start(fixture_handler(fix)).expect("mock server")
}

fn engine(db: &DbHandle, mock: &MockServer) -> SyncEngine {
    let creds = HsCredentials {
        client_id: "test-client-id".into(),
        client_secret: "test-client-secret".into(),
        redirect_uri: String::new(),
        api_base: mock.url(),
        webhook_secret: "test-webhook-secret".into(),
        docs_api_key: String::new(),
        docs_api_base: mock.url(),
    };
    let provider = RealHelpScoutProvider::new(db.clone(), creds).expect("provider");
    provider
        .save_tokens("sync-token", None, Some(3_600), None)
        .expect("seed token");
    SyncEngine::new(db.clone(), Arc::new(provider))
}

fn count(db: &DbHandle, sql: &str) -> i64 {
    db.with_read(|conn| conn.query_row(sql, [], |r| r.get(0)))
        .unwrap_or(-1)
}

fn install_master_key() -> std::sync::MutexGuard<'static, ()> {
    let guard = crate::settings::SECRETS_TEST_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    crate::settings::set_master_key_for_tests([7u8; 32]);
    guard
}

#[test]
fn initial_sync_round_trips_the_full_fixture_into_the_mirror() {
    let fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let bus = crate::event_bus::EventBus::default();
    let mut rx = bus.subscribe();
    let engine = engine(&db, &mock).with_bus(bus.clone());

    let results = runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("initial_sync");

    let failed: Vec<String> = results
        .iter()
        .filter(|r| r.error.is_some())
        .map(|r| format!("{}: {:?}", r.resource, r.error))
        .collect();
    assert!(failed.is_empty(), "failed resources: {failed:?}");
    assert_eq!(results.len(), crate::sync_engine::INITIAL_SYNC_ORDER.len());

    assert_eq!(count(&db, "SELECT COUNT(*) FROM accounts"), 1);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM users"),
        2,
        "me (42) + agent (43); the system user mirrors into system_users"
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM system_users WHERE remote_id = 44"
        ),
        1,
        "system user (44) mirrors into the dedicated system_users table"
    );
    assert_eq!(count(&db, "SELECT COUNT(*) FROM teams"), 1);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM mailboxes"), 2);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM folders"), 1);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM tags"),
        7,
        "4 fixture tags (two pages) + login/urgent/billing from conversation ingestion"
    );
    assert_eq!(count(&db, "SELECT COUNT(*) FROM inbox_fields"), 1);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM organizations"), 1);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM customer_property_definitions"),
        1
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM organization_property_definitions"
        ),
        1
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM organization_properties"),
        1
    );
    let org_region: String = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT op.value FROM organization_properties op
                 JOIN organizations o ON o.id = op.organization_id
                 WHERE o.remote_id = 5",
                [],
                |r| r.get(0),
            )
        })
        .expect("organization property value");
    assert_eq!(org_region, "EU");
    assert_eq!(count(&db, "SELECT COUNT(*) FROM saved_replies"), 1);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM workflows"), 2);

    assert_eq!(count(&db, "SELECT COUNT(*) FROM customers"), 3);
    let ann_email: String = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT email FROM customers WHERE remote_id = 901",
                [],
                |r| r.get(0),
            )
        })
        .unwrap_or_default();
    assert_eq!(ann_email, "Ann@example.com");

    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversations"), 3);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversation_threads"), 4);
    let thread_body: String = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT body_text FROM conversation_threads WHERE remote_id = 501",
                [],
                |r| r.get(0),
            )
        })
        .unwrap_or_default();
    assert_eq!(thread_body, "I cannot log in");

    let mut tag_names: Vec<String> = db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT t.name FROM conversation_tags ct
                     JOIN tags t ON t.id = ct.tag_id
                     JOIN conversations c ON c.id = ct.conversation_id
                     WHERE c.remote_id = 101",
            )
            .expect("tag query");
        let rows: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .expect("tag rows")
            .filter_map(|r| r.ok())
            .collect();
        rows
    });
    tag_names.sort();
    assert_eq!(tag_names, vec!["login".to_string(), "urgent".to_string()]);

    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM user_statuses"),
        2,
        "statuses sweep only real users; the system user is not swept"
    );

    assert_eq!(crate::sync_engine::get_state(&db.write_guard()), "LIVE");
    let (run_state, finished_at, errors): (String, Option<String>, i64) = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT state, finished_at, errors FROM sync_runs ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
        })
        .expect("sync run row");
    assert_eq!(run_state, "LIVE");
    assert!(finished_at.is_some(), "the run must be marked finished");
    assert_eq!(errors, 0);

    let checkpointed: i64 = count(
        &db,
        "SELECT COUNT(*) FROM sync_checkpoints WHERE last_success_at IS NOT NULL",
    );
    assert_eq!(
        checkpointed,
        crate::sync_engine::INITIAL_SYNC_ORDER.len() as i64,
        "checkpoints recorded: {checkpointed}"
    );

    let mut saw_sync_completed = false;
    while let Ok(event) = rx.try_recv() {
        if let crate::events::ServerEvent::SyncCompleted(e) = event {
            saw_sync_completed = true;
            assert_eq!(
                e.trigger,
                crate::events::SyncTrigger::Manual,
                "the event must carry who asked for the run"
            );
        }
    }
    assert!(saw_sync_completed, "sync_completed must be broadcast");

    for hit in mock.hits() {
        assert_eq!(
            hit.header("authorization"),
            Some("Bearer sync-token"),
            "unauthenticated request to {}",
            hit.path
        );
    }
}

#[test]
fn initial_sync_is_idempotent_on_rerun() {
    let fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    let _ = runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("first sync");
    let before = count(&db, "SELECT COUNT(*) FROM conversation_threads");
    assert_eq!(before, 4);

    let _ = runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("second sync");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM conversations"),
        3,
        "re-sync must not duplicate conversations"
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM conversation_threads"),
        4,
        "re-sync must not duplicate threads"
    );
}

#[test]
fn sync_single_conversation_updates_and_soft_deletes() {
    let fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    let ok = runtime()
        .block_on(async { engine.sync_single_conversation(101).await })
        .expect("sync_single_conversation");
    assert!(ok);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversations"), 1);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversation_threads"), 2);

    mock.set_handler(Arc::new(|req: &MockRequest| {
        if req.path == "/v3/conversations/101" {
            return MockResponse::json(404, r#"{"error":"gone"}"#);
        }
        if req.path == "/v3/conversations/101/threads" {
            return MockResponse::json(200, json!({"_embedded": {"threads": []}}).to_string());
        }
        MockResponse::json(404, r#"{"error":"gone"}"#)
    }));
    let ok = runtime()
        .block_on(async { engine.sync_single_conversation(101).await })
        .expect("404 handled");
    assert!(ok);
    let deleted: i64 = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM conversations WHERE remote_id = 101 AND deleted_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
        })
        .unwrap_or(-1);
    assert_eq!(deleted, 1, "missing upstream conversation is soft-deleted");
}

#[test]
fn incremental_sync_picks_up_changed_conversations() {
    let mut fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("initial sync");

    fix.conversations[0]["subject"] = json!("Login broken — URGENT");
    fix.threads.get_mut(&101).unwrap().push(json!({
        "id": 505, "type": "customer", "status": "active", "state": "published",
        "body": "Still cannot log in", "createdAt": "2026-10-03T10:00:00Z"
    }));
    mock.set_handler(fixture_handler(&fix));

    let results = runtime()
        .block_on(async {
            engine
                .incremental_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("incremental sync");
    let failed: Vec<String> = results
        .iter()
        .filter(|r| r.error.is_some())
        .map(|r| format!("{}: {:?}", r.resource, r.error))
        .collect();
    assert!(failed.is_empty(), "failed resources: {failed:?}");

    let subject: String = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT subject FROM conversations WHERE remote_id = 101",
                [],
                |r| r.get(0),
            )
        })
        .unwrap_or_default();
    assert_eq!(subject, "Login broken — URGENT");
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM conversation_threads WHERE conversation_id = \
                    (SELECT id FROM conversations WHERE remote_id = 101)"
        ),
        3,
        "the new thread must be ingested"
    );
}

#[test]
fn hard_upstream_failure_is_reported_not_swallowed() {
    let fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    mock.set_handler(crate::mockserver::fixed(MockResponse::json(
        400,
        r#"{"error":"bad request"}"#,
    )));

    let results = runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("run completes structurally");
    let account = results
        .iter()
        .find(|r| r.resource == "account")
        .expect("account result");
    assert!(
        account.error.is_some(),
        "a hard upstream failure must be reported in the resource result"
    );

    let state = crate::sync_engine::get_state(&db.write_guard());
    assert_eq!(state, "ERROR");
}

fn quiet_conversations(fix: &Fixture) -> crate::mockserver::Handler {
    let inner = fixture_handler(fix);
    Arc::new(move |req: &MockRequest| {
        if req.method == "GET" && req.path == "/v3/conversations" {
            return MockResponse::json(
                200,
                json!({"_embedded": {"conversations": []}}).to_string(),
            );
        }
        inner(req)
    })
}

#[test]
fn audit88_cancelled_initial_sync_is_not_live() {
    use std::sync::mpsc;

    let _secrets = install_master_key();
    let fix = Fixture::new();
    let inner = fixture_handler(&fix);
    let (signal_tx, signal_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = std::sync::Mutex::new(release_rx);
    let outer: crate::mockserver::Handler = Arc::new(move |req: &MockRequest| {
        if req.method == "GET"
            && req.path == "/v2/tags"
            && req.query_param("page").unwrap_or_default() == "1"
        {
            let _ = signal_tx.send(());
            let Ok(rx) = release_rx.lock() else {
                return inner(req);
            };
            let _ = rx.recv_timeout(std::time::Duration::from_secs(30));
        }
        inner(req)
    });
    let mock = crate::mockserver::MockServer::start(outer).expect("mock server");
    let db = fixture_db();
    let engine = Arc::new(engine(&db, &mock));

    let task_engine = Arc::clone(&engine);
    let results = runtime().block_on(async {
        let task = tokio::spawn(async move {
            task_engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        });
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            if signal_rx.try_recv().is_ok() {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "the sync never reached the tags stage"
            );
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        engine.request_cancellation();
        release_tx.send(()).expect("release the tags response");
        task.await.expect("sync task joins").expect("cancelled run")
    });
    assert!(
        results.len() < crate::sync_engine::INITIAL_SYNC_ORDER.len(),
        "the cancel broke the loop partway ({} of {} resources done)",
        results.len(),
        crate::sync_engine::INITIAL_SYNC_ORDER.len()
    );
    assert!(
        results.iter().all(|r| r.error.is_none()),
        "the completed resources themselves are clean — the pre-fix verdict was LIVE"
    );

    let state = crate::sync_engine::get_state(&db.write_guard());
    assert_eq!(
        state, "CATCHING_UP",
        "a cancelled initial sync must not claim the mirror is LIVE"
    );
    let run_state: String = db.with_read(|conn| {
        conn.query_row(
            "SELECT state FROM sync_runs ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .expect("run row")
    });
    assert_eq!(run_state, "CANCELLED", "the run row records the cancel");

    db.with_write(|conn| {
        crate::sync_engine::set_state(conn, "INITIALIZING");
    });
    let recovered = crate::sync_engine::recover_interrupted_state(&db.write_guard());
    assert!(recovered, "recovery fires on the stranded state");
    assert_eq!(
        crate::sync_engine::get_state(&db.write_guard()),
        "CATCHING_UP",
        "a CANCELLED run on record means the mirror holds data"
    );
}

#[test]
fn audit88_incremental_runs_the_threads_backfill() {
    let _secrets = install_master_key();
    let mut fix = Fixture::new();
    fix.threads.remove(&102);
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("initial sync");
    let threads_102: i64 = db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM conversation_threads
              WHERE conversation_id = (SELECT id FROM conversations WHERE remote_id = 102)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    });
    assert_eq!(threads_102, 0, "conv 102 landed thread-less");
    assert_eq!(
        crate::sync_engine::get_state(&db.write_guard()),
        "LIVE",
        "the initial sync itself succeeded (its threads pass was clean)"
    );

    let full = Fixture::new();
    mock.set_handler(quiet_conversations(&full));
    runtime()
        .block_on(async {
            engine
                .incremental_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("incremental sync");

    let threads_102: i64 = db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM conversation_threads
              WHERE conversation_id = (SELECT id FROM conversations WHERE remote_id = 102)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    });
    assert_eq!(
        threads_102, 1,
        "the incremental's threads backfill drained the thread-less conversation \
         (the pre-fix incremental never re-ran it)"
    );
}

#[test]
fn audit89_threads_backfill_counts_unreachable_conversations() {
    let _secrets = install_master_key();
    let fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("initial sync");

    db.with_write(|conn| {
        conn.execute(
            "DELETE FROM conversation_threads
              WHERE conversation_id = (SELECT id FROM conversations WHERE remote_id = 102)",
            [],
        )
        .expect("delete threads");
    });
    let quiet = quiet_conversations(&Fixture::new());
    let blocked: crate::mockserver::Handler = Arc::new(move |req: &MockRequest| {
        if req.method == "GET" && req.path == "/v3/conversations/102" {
            return MockResponse::json(400, r#"{"error":"bad request"}"#);
        }
        quiet(req)
    });
    mock.set_handler(blocked);

    let results = runtime()
        .block_on(async {
            engine
                .incremental_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("incremental sync");

    let threads = results
        .iter()
        .find(|r| r.resource == "threads")
        .expect("the incremental result carries a threads stage");
    assert!(
        threads.failed >= 1,
        "the unreachable conversation is counted, not hardcoded to 0"
    );
    assert!(
        threads.error.is_some(),
        "the resource carries the summarized failure"
    );

    let (status, last_error): (String, Option<String>) = db.with_read(|conn| {
        conn.query_row(
            "SELECT status, last_error FROM sync_checkpoints WHERE resource = 'threads'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or(("missing".into(), None))
    });
    assert_eq!(status, "error", "the threads checkpoint is honestly failed");
    assert!(
        last_error
            .as_deref()
            .is_some_and(|e| e.contains("could not be re-fetched")),
        "the failure summary is on the checkpoint: {last_error:?}"
    );
}

#[test]
fn audit91_platform_deletions_propagate_and_restore() {
    let _secrets = install_master_key();
    let fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("initial sync");
    let deleted_count = |table: &str| -> i64 {
        db.with_read(|conn| {
            conn.query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE deleted_at IS NOT NULL"),
                [],
                |r| r.get(0),
            )
            .unwrap_or(-1)
        })
    };
    assert_eq!(deleted_count("workflows"), 0);
    assert_eq!(deleted_count("saved_replies"), 0);
    assert_eq!(deleted_count("organizations"), 0);

    let quiet = quiet_conversations(&Fixture::new());
    let thinned: crate::mockserver::Handler = Arc::new(move |req: &MockRequest| {
        if req.method == "GET" && req.path == "/v2/workflows" {
            return MockResponse::json(
                200,
                json!({"_embedded": {"workflows": [
                    {"id": 71, "name": "Auto-tag", "type": "manual", "status": "active", "mailboxId": 1}
                ]}}).to_string(),
            );
        }
        if req.method == "GET" && req.path == "/v2/mailboxes/1/saved-replies" {
            return MockResponse::json(
                200,
                json!({"_embedded": {"savedReplies": [
                    {"id": 52, "name": "Bye", "preview": "Ciao", "text": "Ciao!"}
                ]}})
                .to_string(),
            );
        }
        if req.method == "GET" && req.path == "/v2/organizations" {
            return MockResponse::json(
                200,
                json!({"_embedded": {"organizations": [
                    {"id": 6, "name": "Babbage and Sons", "domains": ["babbage.example"]}
                ]}})
                .to_string(),
            );
        }
        quiet(req)
    });
    mock.set_handler(thinned);
    runtime()
        .block_on(async {
            engine
                .incremental_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("incremental sync");

    assert_eq!(
        deleted_count("workflows"),
        1,
        "workflow 72 is gone platform-side"
    );
    assert_eq!(
        deleted_count("saved_replies"),
        1,
        "saved reply 51 is gone platform-side"
    );
    assert_eq!(
        deleted_count("organizations"),
        1,
        "organization 5 is gone platform-side"
    );
    let live_workflow: i64 = db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM workflows WHERE remote_id = 71 AND deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    });
    assert_eq!(live_workflow, 1, "the surviving workflow stays live");

    let visible_replies: i64 = db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM saved_replies WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    });
    assert_eq!(visible_replies, 1, "only replacement reply 52 is visible");

    mock.set_handler(quiet_conversations(&Fixture::new()));
    runtime()
        .block_on(async {
            engine
                .incremental_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("restoration incremental");
    let alive = |table: &str, remote_id: i64| -> bool {
        db.with_read(|conn| {
            conn.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE remote_id = {remote_id} AND deleted_at IS NULL)"),
                [],
                |r| r.get(0),
            )
            .unwrap_or(false)
        })
    };
    assert_eq!(
        deleted_count("workflows"),
        0,
        "workflow 72 is listed again — the soft delete lifts"
    );
    assert!(
        alive("saved_replies", 51),
        "saved reply 51 is listed again — the soft delete lifts"
    );
    assert_eq!(
        deleted_count("saved_replies"),
        1,
        "replacement 52 vanished from the listing and takes the deleted slot"
    );
    assert!(
        alive("organizations", 5),
        "organization 5 is listed again — the soft delete lifts"
    );
    assert_eq!(
        deleted_count("organizations"),
        1,
        "replacement 6 vanished from the listing and takes the deleted slot"
    );
}

#[test]
fn audit91_empty_listing_never_wipes_the_mirror() {
    let _secrets = install_master_key();
    let fix = Fixture::new();
    let mock = mock_with_fixture(&fix);
    let db = fixture_db();
    let engine = engine(&db, &mock);

    runtime()
        .block_on(async {
            engine
                .initial_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("initial sync");

    let quiet = quiet_conversations(&Fixture::new());
    let emptied: crate::mockserver::Handler = Arc::new(move |req: &MockRequest| {
        if req.method == "GET" && req.path == "/v2/workflows" {
            return MockResponse::json(200, json!({"_embedded": {"workflows": []}}).to_string());
        }
        if req.method == "GET" && req.path == "/v2/organizations" {
            return MockResponse::json(
                200,
                json!({"_embedded": {"organizations": []}}).to_string(),
            );
        }
        quiet(req)
    });
    mock.set_handler(emptied);
    runtime()
        .block_on(async {
            engine
                .incremental_sync(crate::events::SyncTrigger::Manual)
                .await
        })
        .expect("incremental sync");

    let live: i64 = db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM workflows WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    });
    assert_eq!(live, 2, "an empty listing deletes nothing");
    let live_orgs: i64 = db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM organizations WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    });
    assert_eq!(live_orgs, 1, "an empty listing deletes nothing");
}
