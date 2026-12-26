use rusqlite::Connection;

use crate::jobs;
use crate::webhook;

#[derive(Debug, PartialEq)]
pub(crate) enum WebhookProcessResult {
    Accepted { row_id: i64 },
    Duplicate { row_id: i64 },
    SignatureInvalid,
    BadRequest,
    SecretNotConfigured,
}

pub(crate) fn process_webhook(
    conn: &Connection,
    secret: &[u8],
    body: &[u8],
    provided_signature: Option<&str>,
    event_type: &str,
) -> WebhookProcessResult {
    if body.is_empty() {
        return WebhookProcessResult::BadRequest;
    }

    if secret.is_empty() {
        return WebhookProcessResult::SecretNotConfigured;
    }
    let valid = match provided_signature {
        Some(sig) => webhook::verify_delivery(secret, body, sig).is_ok(),
        None => false,
    };
    if !valid {
        return WebhookProcessResult::SignatureInvalid;
    }
    if serde_json::from_slice::<serde_json::Value>(body).is_err() {
        return WebhookProcessResult::BadRequest;
    }

    let raw = String::from_utf8_lossy(body).into_owned();
    let (row_id, duplicate) = match webhook::insert_webhook_event(conn, event_type, &raw, None) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "failed to persist webhook event");
            return WebhookProcessResult::BadRequest;
        }
    };
    if duplicate {
        return WebhookProcessResult::Duplicate { row_id };
    }

    if let Err(e) = webhook::prune_webhook_events(conn, 5000) {
        tracing::warn!(error = %e, "failed to prune webhook_events");
    }

    process_event(conn, row_id, event_type, &raw);
    WebhookProcessResult::Accepted { row_id }
}

pub(crate) fn process_event(conn: &Connection, row_id: i64, event_type: &str, raw: &str) {
    if let Err(e) = webhook::set_webhook_event_state(conn, row_id, "processing", None) {
        tracing::error!(error = %e, "failed to mark webhook event processing");
        return;
    }

    let payload: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => {
            crate::log_failure(
                webhook::set_webhook_event_state(
                    conn,
                    row_id,
                    "failed",
                    Some("Unparseable payload"),
                ),
                "update the webhook event state",
            );
            return;
        }
    };

    let conversation_id = positive_number(payload.get("objectID"))
        .or_else(|| positive_number(payload.get("id")))
        .or_else(|| positive_number(payload.get("conversationId")));

    let mut enqueued: Option<(&str, serde_json::Value)> = None;
    let mut extra_jobs: Vec<(&str, serde_json::Value)> = Vec::new();
    match event_type {
        "convo.created"
        | "convo.updated"
        | "convo.assigned"
        | "convo.status"
        | "convo.tags"
        | "convo.custom-fields"
        | "convo.moved"
        | "convo.customer.reply.created"
        | "convo.agent.reply.created"
        | "convo.note.created"
        | "convo.ai-answers.created" => {
            if let Some(id) = conversation_id {
                enqueued = Some((
                    "sync_conversation",
                    serde_json::json!({"remoteId": id, "source": "webhook"}),
                ));
            }
        }
        "convo.merged" => {
            if let Some(id) = conversation_id {
                enqueued = Some((
                    "sync_conversation_merge",
                    serde_json::json!({"remoteId": id}),
                ));
            }
        }
        "convo.deleted" => {
            if let Some(id) = conversation_id {
                enqueued = Some(("delete_conversation", serde_json::json!({"remoteId": id})));
            }
        }
        "customer.created" | "customer.updated" => {
            if let Some(id) = conversation_id {
                enqueued = Some(("sync_customer", serde_json::json!({"remoteId": id})));
            }
        }
        "customer.deleted" => {
            if let Some(id) = conversation_id {
                enqueued = Some(("delete_customer", serde_json::json!({"remoteId": id})));
            }
        }
        "organization.created" | "organization.updated" | "organization.deleted" => {
            enqueued = Some(("sync_organizations", serde_json::json!({})));
        }
        "satisfaction.ratings" => {
            let rating_id = positive_number(payload.get("ratingId"))
                .or_else(|| positive_number(payload.get("rating_id")))
                .or_else(|| positive_number(payload.get("id")));
            enqueued = Some((
                "sync_conversation_ratings",
                serde_json::json!({"conversationId": conversation_id, "ratingId": rating_id}),
            ));
        }
        "tag.created" | "tag.updated" | "tag.deleted" => {
            enqueued = Some(("sync_tags", serde_json::json!({})));
        }
        "message.survey.response.received" => {
            let rating = payload
                .get("rating")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    payload
                        .get("rating")
                        .and_then(|r| r.get("rating"))
                        .and_then(|v| v.as_str())
                })
                .or_else(|| payload.get("score").and_then(|v| v.as_str()))
                .unwrap_or_default()
                .to_string();
            let comments = payload
                .get("comments")
                .or_else(|| payload.get("comment"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            match (conversation_id, rating.is_empty()) {
                (Some(_), false) => {
                    extra_jobs.push((
                        "record_rating",
                        serde_json::json!({
                            "remoteId": conversation_id,
                            "rating": rating,
                            "comments": comments,
                        }),
                    ));
                }
                _ => {
                    let note =
                        "survey response carried no rating value or no conversation — ignored";
                    crate::log_failure(
                        webhook::set_webhook_event_state(conn, row_id, "ignored", Some(note)),
                        "update the webhook event state",
                    );
                    return;
                }
            }
        }
        "user.status.changed" => {
            enqueued = Some(("sync_user_statuses", serde_json::json!({})));
        }
        "beacon.chat.created"
        | "beacon.chat.customer.replied"
        | "beacon.chat.agent.replied"
        | "beacon.chat.assigned"
        | "beacon.chat.ended" => {
            let chat_id = payload
                .get("chat")
                .and_then(|c| c.get("id"))
                .or_else(|| payload.get("id"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            match crate::chats::ingest_event(conn, event_type, &payload) {
                Ok(()) => tracing::info!(event_type, chat_id, "beacon chat ingested"),
                Err(e) => {
                    tracing::error!(error = %e, event_type, "failed to ingest beacon chat");
                    crate::log_failure(
                        webhook::set_webhook_event_state(
                            conn,
                            row_id,
                            "failed",
                            Some(&e.to_string()),
                        ),
                        "update the webhook event state",
                    );
                    return;
                }
            }
        }
        _ => {
            let note = format!("unknown event type {event_type:?} — stored, not processed");
            tracing::info!(event_type, "webhook event type is unknown; marking ignored");
            crate::log_failure(
                webhook::set_webhook_event_state(conn, row_id, "ignored", Some(&note)),
                "update the webhook event state",
            );
            return;
        }
    }

    if event_type == "convo.customer.reply.created"
        && let Some(remote) = conversation_id
    {
        let text = payload
            .get("text")
            .or_else(|| payload.get("body"))
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        extra_jobs.push((
            "customer_replied",
            serde_json::json!({ "remoteId": remote, "text": text }),
        ));
    }

    if let Some((kind, payload)) = enqueued
        && let Err(e) = jobs::enqueue(conn, kind, &payload.to_string())
    {
        tracing::error!(error = %e, kind, "failed to enqueue webhook job");
        crate::log_failure(
            webhook::set_webhook_event_state(conn, row_id, "failed", Some(&e.to_string())),
            "update the webhook event state",
        );
        return;
    }

    for (kind, payload) in extra_jobs {
        if let Err(e) = jobs::enqueue(conn, kind, &payload.to_string()) {
            tracing::error!(error = %e, kind, "failed to enqueue webhook job");
            crate::log_failure(
                webhook::set_webhook_event_state(conn, row_id, "failed", Some(&e.to_string())),
                "update the webhook event state",
            );
            return;
        }
    }

    crate::log_failure(
        webhook::set_webhook_event_state(conn, row_id, "processed", None),
        "update the webhook event state",
    );
}

pub(crate) fn drain_pending(conn: &Connection) -> usize {
    match webhook::get_pending_webhook_events(conn, 50) {
        Ok(pending) => {
            let count = pending.len();
            for ev in pending {
                process_event(conn, ev.id, &ev.event_type, &ev.payload);
            }
            count
        }
        Err(e) => {
            tracing::error!(error = %e, "failed to query pending webhook events");
            0
        }
    }
}

fn positive_number(v: Option<&serde_json::Value>) -> Option<i64> {
    let n = v?.as_f64()?;
    if n.is_finite() && n > 0.0 && n.fract() == 0.0 {
        Some(n as i64)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn fresh_conn() -> Connection {
        let mut conn = Connection::open_in_memory().expect("in-memory connection");
        crate::bootstrap::apply_all(&mut conn).expect("migrations");
        conn
    }

    fn signed(secret: &[u8], body: &[u8]) -> String {
        crate::webhook::compute_signature(secret, body)
    }

    #[test]
    fn accepts_valid_signature_and_persists_processed_event() {
        let conn = fresh_conn();
        let secret = b"top-secret";
        let body = br#"{"objectID":123}"#;
        let sig = signed(secret, body);

        let row_id = match process_webhook(&conn, secret, body, Some(&sig), "convo.created") {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected Accepted, got {other:?}"),
        };

        let state: String = conn
            .query_row(
                "SELECT processing_state FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| r.get(0),
            )
            .expect("event row");
        assert_eq!(state, "processed");

        let jobs: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE type = 'sync_conversation'",
                [],
                |r| r.get(0),
            )
            .expect("jobs table readable");
        assert_eq!(jobs, 1);
    }

    #[test]
    fn rejects_empty_body() {
        let conn = fresh_conn();
        let result = process_webhook(&conn, b"secret", b"", None, "convo.created");
        assert!(matches!(result, WebhookProcessResult::BadRequest));
    }

    #[test]
    fn rejects_non_json_body() {
        let conn = fresh_conn();
        let body = b"not-json";
        let sig = signed(b"secret", body);
        let result = process_webhook(&conn, b"secret", body, Some(&sig), "convo.created");
        assert!(matches!(result, WebhookProcessResult::BadRequest));
    }

    #[test]
    fn rejects_wrong_signature() {
        let conn = fresh_conn();
        let result = process_webhook(
            &conn,
            b"secret",
            br#"{"id":1}"#,
            Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
            "convo.created",
        );
        assert!(matches!(result, WebhookProcessResult::SignatureInvalid));
    }

    #[test]
    fn rejects_missing_signature_when_secret_set() {
        let conn = fresh_conn();
        let result = process_webhook(&conn, b"secret", br#"{"id":1}"#, None, "convo.created");
        assert!(matches!(result, WebhookProcessResult::SignatureInvalid));
    }

    #[test]
    fn empty_secret_hard_rejects_without_a_secret() {
        let conn = fresh_conn();
        let result = process_webhook(&conn, b"", br#"{"id":1}"#, None, "convo.created");
        assert!(matches!(result, WebhookProcessResult::SecretNotConfigured));

        let result = process_webhook(
            &conn,
            b"",
            br#"{"id":1}"#,
            Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
            "convo.created",
        );
        assert!(matches!(result, WebhookProcessResult::SecretNotConfigured));
    }

    #[test]
    fn unsigned_body_is_rejected_before_it_is_parsed() {
        let conn = fresh_conn();
        let result = process_webhook(
            &conn,
            b"secret",
            b"not-json",
            Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
            "convo.created",
        );
        assert!(
            matches!(result, WebhookProcessResult::SignatureInvalid),
            "authentication must come before parsing: {result:?}"
        );
    }

    #[test]
    fn duplicate_event_returns_same_row() {
        let conn = fresh_conn();
        let secret = b"secret";
        let body = br#"{"objectID":7}"#;
        let sig = signed(secret, body);

        let first_id = match process_webhook(&conn, secret, body, Some(&sig), "convo.created") {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected first Accepted, got {other:?}"),
        };
        let second = process_webhook(&conn, secret, body, Some(&sig), "convo.created");
        assert!(matches!(
            second,
            WebhookProcessResult::Duplicate { row_id } if row_id == first_id
        ));
    }

    #[test]
    fn drain_pending_processes_stored_events() {
        let conn = fresh_conn();
        for id in 1..=2 {
            let payload = format!(r#"{{"objectID":{id}}}"#);
            crate::webhook::insert_webhook_event(&conn, "convo.created", &payload, None)
                .expect("insert pending event");
        }
        assert_eq!(
            crate::webhook::pending_event_count(&conn).expect("pending count"),
            2
        );
        assert_eq!(drain_pending(&conn), 2);
        assert_eq!(
            crate::webhook::pending_event_count(&conn).expect("pending count"),
            0
        );
    }

    #[test]
    fn beacon_chat_events_ingest_into_the_mirror() {
        let conn = fresh_conn();
        let secret = b"chat-secret";
        let body = br#"{"chat": {"id": "chat-1", "mailboxId": 3, "state": "open",
            "customer": {"id": 7, "first": "Kim", "last": "One"},
            "events": [{"id": "m-1", "type": "customer.message.created", "text": "hi",
                        "createdAt": "2026-10-21T10:00:00Z"}]}}"#;
        let sig = signed(secret, body);

        let row_id = match process_webhook(&conn, secret, body, Some(&sig), "beacon.chat.created") {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected Accepted, got {other:?}"),
        };

        let (state, chats): (String, i64) = conn
            .query_row(
                "SELECT processing_state,
                        (SELECT COUNT(*) FROM beacon_chats WHERE chat_id = 'chat-1')
                 FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("event row");
        assert_eq!(state, "processed");
        assert_eq!(chats, 1, "the chat payload must land in the m059 mirror");
    }

    #[test]
    fn beacon_chat_without_a_chat_object_marks_the_event_failed() {
        let conn = fresh_conn();
        let secret = b"chat-secret";
        let body = br#"{"id": 123}"#;
        let sig = signed(secret, body);
        let row_id = match process_webhook(&conn, secret, body, Some(&sig), "beacon.chat.assigned")
        {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected Accepted, got {other:?}"),
        };
        let state: String = conn
            .query_row(
                "SELECT processing_state FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| r.get(0),
            )
            .expect("event row");
        assert_eq!(state, "failed");
        let mirrored: i64 = conn
            .query_row("SELECT COUNT(*) FROM beacon_chats", [], |r| r.get(0))
            .expect("mirror readable");
        assert_eq!(mirrored, 0);
    }
    #[test]
    fn unknown_event_type_is_marked_ignored_with_a_note() {
        let conn = fresh_conn();
        let secret = b"top-secret";
        let body = br#"{"objectID":777}"#;
        let sig = signed(secret, body);

        let row_id = match process_webhook(&conn, secret, body, Some(&sig), "convo.pinned") {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected Accepted, got {other:?}"),
        };

        let (state, note): (String, Option<String>) = conn
            .query_row(
                "SELECT processing_state, processing_error FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("event row");
        assert_eq!(
            state, "ignored",
            "an unknown type is accepted-and-stored, but must not claim processed"
        );
        let note = note.unwrap_or_default();
        assert!(
            note.contains("unknown event type"),
            "the note must say why it was skipped: {note:?}"
        );
        assert!(
            note.contains("convo.pinned"),
            "the note must name the type: {note:?}"
        );

        let payload: String = conn
            .query_row(
                "SELECT payload FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| r.get(0),
            )
            .expect("payload row");
        assert!(payload.contains("777"));

        let jobs: i64 = conn
            .query_row("SELECT COUNT(*) FROM jobs", [], |r| r.get(0))
            .expect("jobs count");
        assert_eq!(jobs, 0, "an unknown type must not enqueue work");

        let dup = process_webhook(&conn, secret, body, Some(&sig), "convo.pinned");
        assert!(
            matches!(dup, WebhookProcessResult::Duplicate { .. }),
            "repeat delivery dedupes: {dup:?}"
        );
        let states: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM webhook_events WHERE event_type = 'convo.pinned'",
                [],
                |r| r.get(0),
            )
            .expect("count");
        assert_eq!(states, 1);
    }

    #[test]
    fn survey_response_enqueues_a_local_rating_record() {
        let conn = fresh_conn();
        let secret = b"survey-secret";
        let body = br#"{"objectID": 101, "rating": "Great", "comments": "loved the help"}"#;
        let sig = signed(secret, body);

        let row_id = match process_webhook(
            &conn,
            secret,
            body,
            Some(&sig),
            "message.survey.response.received",
        ) {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected Accepted, got {other:?}"),
        };
        drain_pending(&conn);

        let (state, job_count, job_type): (String, i64, String) = conn
            .query_row(
                "SELECT processing_state,
                        (SELECT COUNT(*) FROM jobs WHERE type = 'record_rating'),
                        (SELECT payload FROM jobs WHERE type = 'record_rating' LIMIT 1)
                 FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("event row");
        assert_eq!(state, "processed");
        assert_eq!(
            job_count, 1,
            "the survey response queues one record_rating job"
        );
        let payload: serde_json::Value = serde_json::from_str(&job_type).expect("job payload");
        assert_eq!(payload["remoteId"], 101);
        assert_eq!(payload["rating"], "Great");
        assert_eq!(payload["comments"], "loved the help");
    }

    #[test]
    fn survey_response_without_a_rating_is_ignored() {
        let conn = fresh_conn();
        let secret = b"survey-secret";
        let body = br#"{"objectID": 101}"#;
        let sig = signed(secret, body);

        let row_id = match process_webhook(
            &conn,
            secret,
            body,
            Some(&sig),
            "message.survey.response.received",
        ) {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected Accepted, got {other:?}"),
        };
        drain_pending(&conn);

        let (state, jobs): (String, i64) = conn
            .query_row(
                "SELECT processing_state,
                        (SELECT COUNT(*) FROM jobs WHERE type = 'record_rating')
                 FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("event row");
        assert_eq!(state, "ignored");
        assert_eq!(jobs, 0, "nothing is recorded without a rating value");
    }

    #[test]
    fn customer_reply_also_notifies_the_provider_hook() {
        let conn = fresh_conn();
        let secret = b"reply-secret";
        let body = br#"{"objectID": 101, "text": "customer wrote back"}"#;
        let sig = signed(secret, body);

        let row_id = match process_webhook(
            &conn,
            secret,
            body,
            Some(&sig),
            "convo.customer.reply.created",
        ) {
            WebhookProcessResult::Accepted { row_id } => row_id,
            other => panic!("expected Accepted, got {other:?}"),
        };
        drain_pending(&conn);

        let (state, sync_jobs, hook_jobs): (String, i64, i64) = conn
            .query_row(
                "SELECT processing_state,
                        (SELECT COUNT(*) FROM jobs WHERE type = 'sync_conversation'),
                        (SELECT COUNT(*) FROM jobs WHERE type = 'customer_replied')
                 FROM webhook_events WHERE id = ?1",
                rusqlite::params![row_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("event row");
        assert_eq!(state, "processed");
        assert_eq!(sync_jobs, 1, "the conversation still re-syncs as before");
        assert_eq!(
            hook_jobs, 1,
            "the provider hook learns about the customer reply"
        );
    }
}
