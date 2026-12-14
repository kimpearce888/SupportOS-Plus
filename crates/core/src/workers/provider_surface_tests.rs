use super::*;
use crate::conversation_ops::create_outbound_job_keyed;
use crate::helpscout::{
    ConversationPatch, ConversationQuery, CreateThreadInput, CustomerQuery, HelpScoutProvider,
    HsBeaconChat, HsDocArticle, HsMailbox, HsRating, HsTag, HsTeam, HsUser, Page, ThreadCreated,
};
use std::sync::Mutex;

type RecordedFieldUpdates = Vec<(i64, Vec<(i64, Option<String>)>)>;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
struct RecordingProvider {
    replies_created: Mutex<Vec<CreateThreadInput>>,
    scheduled: Mutex<Vec<(i64, i64, String, bool)>>,
    published: Mutex<Vec<(i64, i64)>>,
    schedule_deletions: Mutex<Vec<(i64, i64)>>,
    custom_fields: Mutex<RecordedFieldUpdates>,
    submitted_ratings: Mutex<Vec<(i64, String, Option<String>)>>,
    customer_replies_seen: Mutex<Vec<(i64, String)>>,
    resets: AtomicUsize,
}

#[async_trait::async_trait]
impl HelpScoutProvider for RecordingProvider {
    fn kind(&self) -> &'static str {
        "real"
    }

    async fn get_me(&self) -> Result<HsUser> {
        Ok(HsUser::default())
    }

    async fn list_mailboxes(&self) -> Result<Vec<HsMailbox>> {
        Ok(Vec::new())
    }

    async fn list_users(&self) -> Result<Vec<HsUser>> {
        Ok(Vec::new())
    }

    async fn list_teams(&self) -> Result<Vec<HsTeam>> {
        Ok(Vec::new())
    }

    async fn list_tags(&self) -> Result<Vec<HsTag>> {
        Ok(Vec::new())
    }

    async fn list_conversations(
        &self,
        _query: &ConversationQuery,
    ) -> Result<Page<crate::helpscout::HsConversation>> {
        Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        })
    }

    async fn list_customers(
        &self,
        _query: &CustomerQuery,
    ) -> Result<Page<crate::helpscout::HsCustomer>> {
        Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        })
    }

    async fn list_beacon_chats(&self) -> Result<Vec<HsBeaconChat>> {
        Ok(Vec::new())
    }

    async fn list_docs(&self) -> Result<Vec<HsDocArticle>> {
        Ok(Vec::new())
    }

    async fn list_ratings(&self) -> Result<Vec<HsRating>> {
        Ok(Vec::new())
    }

    async fn create_reply_thread(&self, input: CreateThreadInput) -> Result<ThreadCreated> {
        let conversation_id = input.conversation_id;
        self.replies_created
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(input);
        Ok(ThreadCreated {
            thread_id: 555,
            conversation_id,
        })
    }

    async fn create_note_thread(&self, _input: CreateThreadInput) -> Result<ThreadCreated> {
        Err(Error::Other("not needed".into()))
    }

    async fn update_conversation(
        &self,
        _conversation_id: i64,
        _patch: ConversationPatch,
    ) -> Result<bool> {
        Ok(true)
    }

    async fn create_conversation(
        &self,
        _input: crate::helpscout::CreateConversationInput,
    ) -> Result<crate::helpscout::ConversationCreated> {
        Err(Error::Other("not needed".into()))
    }

    async fn schedule_thread(
        &self,
        conversation_id: i64,
        thread_id: i64,
        scheduled_for: String,
        unschedule_on_customer_reply: bool,
    ) -> Result<bool> {
        self.scheduled
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((
                conversation_id,
                thread_id,
                scheduled_for,
                unschedule_on_customer_reply,
            ));
        Ok(true)
    }

    async fn publish_scheduled_thread(&self, conversation_id: i64, thread_id: i64) -> Result<bool> {
        self.published
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((conversation_id, thread_id));
        Ok(true)
    }

    async fn delete_thread_schedule(&self, conversation_id: i64, thread_id: i64) -> Result<bool> {
        self.schedule_deletions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((conversation_id, thread_id));
        Ok(true)
    }

    async fn update_custom_fields(
        &self,
        conversation_id: i64,
        fields: Vec<(i64, Option<String>)>,
    ) -> Result<bool> {
        self.custom_fields
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((conversation_id, fields));
        Ok(true)
    }

    fn submit_rating(
        &self,
        conversation_remote_id: i64,
        rating: &str,
        comments: Option<&str>,
    ) -> Option<HsRating> {
        self.submitted_ratings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((
                conversation_remote_id,
                rating.to_string(),
                comments.map(str::to_string),
            ));
        None
    }

    fn customer_replies(&self, conversation_remote_id: i64, text: &str) {
        self.customer_replies_seen
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((conversation_remote_id, text.to_string()));
    }

    fn reset(&self) {
        self.resets.fetch_add(1, Ordering::SeqCst);
    }
}

fn temp_db() -> (crate::db::DbHandle, crate::testkit::TempDir) {
    let dir = crate::testkit::TempDir::new("spp-workers-surface");
    let mut conn = crate::db::open(&dir.join("workers.db")).expect("open db");
    crate::bootstrap::apply_all(&mut conn).expect("migrations");
    (crate::db::DbHandle::new(conn), dir)
}

fn manager_with(
    db: &crate::db::DbHandle,
    provider: Arc<dyn HelpScoutProvider>,
) -> Arc<WorkerManager> {
    Arc::new(WorkerManager::new(
        db.clone(),
        None,
        provider,
        crate::event_bus::EventBus::default(),
        std::env::temp_dir(),
        None,
    ))
}

fn run_one_tick(manager: &Arc<WorkerManager>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async { manager.tick().await });
}

fn seeded_conversation(db: &crate::db::DbHandle) -> i64 {
    db.with_write(|conn| {
        conn.execute(
            "INSERT INTO customers (remote_id, first_name, email)
             VALUES (909, 'Kim', 'kim@example.com')",
            [],
        )
        .expect("customer");
        conn.execute(
            "INSERT INTO conversations (remote_id, number, subject, status, customer_local_id)
             VALUES (101, 779, 'Scheduling', 'active',
                     (SELECT id FROM customers WHERE remote_id = 909))",
            [],
        )
        .expect("conversation");
        conn.query_row(
            "SELECT id FROM conversations WHERE remote_id = 101",
            [],
            |r| r.get::<_, i64>(0),
        )
        .expect("local id")
    })
}

fn queue_outbound(
    db: &crate::db::DbHandle,
    kind: &str,
    payload: &serde_json::Value,
    conversation_local: i64,
) -> i64 {
    db.with_write(|conn| {
        let id = create_outbound_job_keyed(conn, kind, payload, Some(conversation_local), None)
            .expect("outbound job");
        conn.execute(
            "UPDATE outbound_jobs SET status = 'queued' WHERE id = ?1",
            rusqlite::params![id],
        )
        .expect("queued");
        id
    })
}

fn outbound_status(db: &crate::db::DbHandle, id: i64) -> (String, Option<String>) {
    db.with_read(|conn| {
        conn.query_row(
            "SELECT status, COALESCE(remote_result, '') FROM outbound_jobs WHERE id = ?1",
            rusqlite::params![id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, String>(1).ok().filter(|s| !s.is_empty()),
                ))
            },
        )
        .expect("job row")
    })
}

fn audit_actions(db: &crate::db::DbHandle, conversation_local: i64) -> Vec<String> {
    db.with_read(|conn| {
        crate::db::query_rows(
            conn,
            "SELECT action FROM audit_log WHERE conversation_id = ?1 ORDER BY id ASC",
            rusqlite::params![conversation_local],
            |r| r.get::<_, String>(0),
        )
        .expect("audit rows")
    })
}

#[test]
fn schedule_reply_outbound_creates_draft_then_schedules() {
    let (db, _scratch) = temp_db();
    let provider = Arc::new(RecordingProvider::default());
    let manager = manager_with(&db, provider.clone());
    let conv_local = seeded_conversation(&db);

    let job_id = queue_outbound(
        &db,
        "schedule_reply",
        &serde_json::json!({
            "conversationId": conv_local,
            "text": "scheduled answer",
            "cc": [],
            "bcc": [],
            "scheduledFor": "2026-12-15T09:00:00Z",
            "unscheduleOnCustomerReply": true,
        }),
        conv_local,
    );
    run_one_tick(&manager);

    let (status, result) = outbound_status(&db, job_id);
    assert_eq!(
        status, "confirmed",
        "the scheduled send is confirmed: {result:?}"
    );
    assert!(
        result
            .clone()
            .unwrap_or_default()
            .contains("2026-12-15T09:00:00Z"),
        "the remote result names the schedule time: {result:?}"
    );

    let replies = provider
        .replies_created
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert_eq!(replies.len(), 1, "exactly one draft reply is created");
    assert!(replies[0].draft, "the created reply must be a draft");
    assert_eq!(replies[0].text, "scheduled answer");
    assert_eq!(replies[0].conversation_id, 101);

    let scheduled = provider
        .scheduled
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert_eq!(
        scheduled,
        vec![(101, 555, "2026-12-15T09:00:00Z".to_string(), true)],
        "the created thread is scheduled with unschedule-on-customer-reply"
    );

    let actions = audit_actions(&db, conv_local);
    assert!(
        actions.iter().any(|a| a == "reply_scheduled"),
        "the audit trail records the scheduling: {actions:?}"
    );
}

#[test]
fn publish_and_cancel_scheduled_reply_outbound() {
    let (db, _scratch) = temp_db();
    let provider = Arc::new(RecordingProvider::default());
    let manager = manager_with(&db, provider.clone());
    let conv_local = seeded_conversation(&db);

    let publish_id = queue_outbound(
        &db,
        "publish_scheduled_thread",
        &serde_json::json!({ "threadRemoteId": 555 }),
        conv_local,
    );
    run_one_tick(&manager);
    assert_eq!(outbound_status(&db, publish_id).0, "confirmed");
    assert_eq!(
        provider
            .published
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        vec![(101, 555)]
    );
    assert!(
        audit_actions(&db, conv_local)
            .iter()
            .any(|a| a == "scheduled_reply_sent")
    );

    let cancel_id = queue_outbound(
        &db,
        "delete_thread_schedule",
        &serde_json::json!({ "threadRemoteId": 555 }),
        conv_local,
    );
    run_one_tick(&manager);
    assert_eq!(outbound_status(&db, cancel_id).0, "confirmed");
    assert_eq!(
        provider
            .schedule_deletions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        vec![(101, 555)]
    );
    assert!(
        audit_actions(&db, conv_local)
            .iter()
            .any(|a| a == "schedule_cancelled")
    );
}

#[test]
fn update_custom_fields_outbound_sends_the_field_pairs() {
    let (db, _scratch) = temp_db();
    let provider = Arc::new(RecordingProvider::default());
    let manager = manager_with(&db, provider.clone());
    let conv_local = seeded_conversation(&db);

    let job_id = queue_outbound(
        &db,
        "update_custom_fields",
        &serde_json::json!({
            "conversationId": conv_local,
            "fields": [
                { "id": 21, "value": "High" },
                { "id": 22, "value": "" }
            ]
        }),
        conv_local,
    );
    run_one_tick(&manager);

    assert_eq!(outbound_status(&db, job_id).0, "confirmed");
    let calls = provider
        .custom_fields
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, 101);
    assert_eq!(
        calls[0].1,
        vec![(21, Some("High".to_string())), (22, Some(String::new()))]
    );
    assert!(
        audit_actions(&db, conv_local)
            .iter()
            .any(|a| a == "custom_fields_updated")
    );
}

#[test]
fn update_custom_fields_without_ids_fails_honestly() {
    let (db, _scratch) = temp_db();
    let provider = Arc::new(RecordingProvider::default());
    let manager = manager_with(&db, provider.clone());
    let conv_local = seeded_conversation(&db);

    let job_id = queue_outbound(
        &db,
        "update_custom_fields",
        &serde_json::json!({ "conversationId": conv_local, "fields": [] }),
        conv_local,
    );
    run_one_tick(&manager);

    let (status, _) = outbound_status(&db, job_id);
    assert_eq!(
        status, "failed",
        "an empty field list must not reach the API"
    );
    assert!(
        provider
            .custom_fields
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_empty(),
        "no field ids means nothing is sent to the provider"
    );
}

#[test]
fn record_rating_job_keeps_the_rating_locally_when_the_provider_declines() {
    let (db, _scratch) = temp_db();
    let provider = Arc::new(RecordingProvider::default());
    let manager = manager_with(&db, provider.clone());
    let conv_local = seeded_conversation(&db);

    let job_id = db.with_write(|conn| {
        jobs::enqueue(
            conn,
            "record_rating",
            &serde_json::json!({
                "conversationId": conv_local,
                "rating": "Great",
                "comments": "customer called it in"
            })
            .to_string(),
        )
        .expect("enqueue")
    });
    run_one_tick(&manager);

    let status = db.with_read(|conn| {
        conn.query_row(
            "SELECT status FROM jobs WHERE id = ?1",
            rusqlite::params![job_id],
            |r| r.get::<_, String>(0),
        )
        .expect("job row")
    });
    assert_eq!(status, "completed", "the rating job completes");

    let (remote_id, rating, comments): (i64, String, Option<String>) = db.with_read(|conn| {
        conn.query_row(
            "SELECT remote_id, rating, comments FROM ratings WHERE conversation_id = ?1",
            rusqlite::params![conv_local],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("one rating row")
    });
    assert!(remote_id < 0, "locally recorded ratings use negative ids");
    assert_eq!(rating, "Great");
    assert_eq!(comments.as_deref(), Some("customer called it in"));

    assert_eq!(
        provider
            .submitted_ratings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        vec![(
            101,
            "Great".to_string(),
            Some("customer called it in".to_string())
        )],
        "the provider is asked first and declines honestly"
    );
    assert!(
        audit_actions(&db, conv_local)
            .iter()
            .any(|a| a == "rating_recorded")
    );
}

#[test]
fn customer_replied_job_notifies_the_provider_and_audits() {
    let (db, _scratch) = temp_db();
    let provider = Arc::new(RecordingProvider::default());
    let manager = manager_with(&db, provider.clone());
    let conv_local = seeded_conversation(&db);

    let job_id = db.with_write(|conn| {
        jobs::enqueue(
            conn,
            "customer_replied",
            &serde_json::json!({ "remoteId": 101, "text": "customer wrote back" }).to_string(),
        )
        .expect("enqueue")
    });
    run_one_tick(&manager);

    let status = db.with_read(|conn| {
        conn.query_row(
            "SELECT status FROM jobs WHERE id = ?1",
            rusqlite::params![job_id],
            |r| r.get::<_, String>(0),
        )
        .expect("job row")
    });
    assert_eq!(status, "completed");
    assert_eq!(
        provider
            .customer_replies_seen
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        vec![(101, "customer wrote back".to_string())]
    );
    assert!(
        audit_actions(&db, conv_local)
            .iter()
            .any(|a| a == "customer_replied")
    );
}

#[test]
fn upsert_conversation_mirrors_custom_field_values_once() {
    let (db, _scratch) = temp_db();
    db.with_write(|conn| {
        conn.execute(
            "INSERT INTO mailboxes (remote_id, name) VALUES (101, 'Support')",
            [],
        )
        .expect("mailbox");
        conn.execute(
            "INSERT INTO inbox_fields (remote_id, mailbox_id, name, type, sort_order)
             VALUES (21, (SELECT id FROM mailboxes WHERE remote_id = 101), 'Severity',
                     'single-line-list', 0)",
            [],
        )
        .expect("inbox field");
    });

    let conv = crate::helpscout::HsConversation {
        remote_id: 101,
        number: 779,
        status: "active".into(),
        mailbox_id: 101,
        customer_id: 0,
        custom_fields: vec![crate::helpscout::HsCustomFieldValue {
            field_id: 21,
            value: Some("31".into()),
            text: Some("High".into()),
            system_type: None,
        }],
        ..Default::default()
    };

    db.with_write(|conn| crate::mirror::upsert_conversation(conn, &conv))
        .expect("first upsert");

    let (value, text, stamped) = db.with_read(|conn| {
        let (value, text): (String, String) = conn
            .query_row(
                "SELECT COALESCE(value, ''), COALESCE(text, '')
                   FROM conversation_field_values
                  WHERE conversation_id = (SELECT id FROM conversations WHERE remote_id = 101)
                    AND field_id = (SELECT id FROM inbox_fields WHERE remote_id = 21)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("field value row");
        let stamped: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM conversations
              WHERE remote_id = 101 AND last_custom_field_change_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .expect("stamp count");
        (value, text, stamped)
    });
    assert_eq!(value, "31");
    assert_eq!(text, "High");
    assert_eq!(
        stamped, 1,
        "last_custom_field_change_at finally gets a writer"
    );

    db.with_write(|conn| crate::mirror::upsert_conversation(conn, &conv))
        .expect("second upsert");
    let (stamped_again, stamp_shape): (i64, bool) = db.with_read(|conn| {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM conversations
                  WHERE remote_id = 101 AND last_custom_field_change_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .expect("stamp count");
        let stamp: String = conn
            .query_row(
                "SELECT last_custom_field_change_at FROM conversations WHERE remote_id = 101",
                [],
                |r| r.get(0),
            )
            .expect("stamp");
        (count, stamp.len() >= 19)
    });
    assert_eq!(stamped_again, 1);
    assert!(stamp_shape, "the stamp keeps a real timestamp shape");
}
