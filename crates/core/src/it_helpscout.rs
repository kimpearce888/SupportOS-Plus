use std::sync::Arc;

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::DbHandle;
use crate::helpscout::HelpScoutProvider;
use crate::helpscout_real::{
    HsApiError, HsCredentials, RealHelpScoutProvider, hs_error, hs_status,
};
use crate::mockserver::{MockResponse, MockServer};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
}

fn secrets_guard() -> std::sync::MutexGuard<'static, ()> {
    crate::settings::SECRETS_TEST_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

const TEST_MASTER_KEY: [u8; 32] = [7u8; 32];

fn fixture_db() -> DbHandle {
    crate::settings::set_master_key_for_tests(TEST_MASTER_KEY);
    let mut conn = Connection::open_in_memory().expect("in-memory connection");
    crate::bootstrap::apply_all(&mut conn).expect("migrations");
    DbHandle::new(conn)
}

fn envelope_tokens(db: &DbHandle) -> (Option<String>, Option<String>) {
    db.with_read(|conn| {
        let read = |key: &str| {
            crate::settings::get_secret(conn, key)
                .expect("envelope read")
                .map(|b| String::from_utf8(b).expect("utf8 token"))
        };
        (
            read(crate::helpscout_real::SECRET_OAUTH_ACCESS),
            read(crate::helpscout_real::SECRET_OAUTH_REFRESH),
        )
    })
}

fn creds(mock: &MockServer) -> HsCredentials {
    HsCredentials {
        client_id: "test-client-id".into(),
        client_secret: "test-client-secret".into(),
        redirect_uri: format!("{}/oauth/callback", mock.url()),
        api_base: mock.url(),
        webhook_secret: "test-webhook-secret".into(),
        docs_api_key: String::new(),
        docs_api_base: mock.url(),
    }
}

fn provider(db: &DbHandle, creds: &HsCredentials) -> RealHelpScoutProvider {
    RealHelpScoutProvider::new(db.clone(), creds.clone()).expect("provider")
}

fn provider_with_token(db: &DbHandle, creds: &HsCredentials) -> RealHelpScoutProvider {
    let p = provider(db, creds);
    p.save_tokens("valid-token", None, Some(3_600), Some("read write"))
        .expect("seed token");
    p
}

fn me_json() -> Value {
    json!({
        "id": 42, "firstName": "Kim", "lastName": "Pearce",
        "email": "kim@example.com", "role": "owner", "type": "user",
        "timezone": "Asia/Dhaka", "mention": "kim"
    })
}

fn token_json(access: &str, refresh: Option<&str>, expires_in: i64) -> Value {
    json!({
        "access_token": access,
        "token_type": "bearer",
        "expires_in": expires_in,
        "scope": "read write",
        "refresh_token": refresh
    })
}

#[test]
fn get_me_roundtrip_sends_bearer_token() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        me_json().to_string(),
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let me = runtime()
        .block_on(async { p.get_me().await })
        .expect("get_me");
    assert_eq!(me.remote_id, 42);
    assert_eq!(me.first_name.as_deref(), Some("Kim"));
    assert_eq!(me.email.as_deref(), Some("kim@example.com"));
    assert_eq!(me.role.as_deref(), Some("owner"));

    let hits = mock.hits();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].method, "GET");
    assert_eq!(hits[0].path, "/v2/users/me");
    assert_eq!(
        hits[0].header("authorization"),
        Some("Bearer valid-token"),
        "requests must carry the stored bearer token"
    );
}

#[test]
fn list_mailboxes_and_dependent_resources_roundtrip() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/mailboxes") => MockResponse::json(
                200,
                json!({"_embedded": {"mailboxes": [
                    {"id": 1, "name": "Support", "slug": "support", "email": "support@example.com"},
                    {"id": 2, "name": "Billing", "slug": "billing", "email": "billing@example.com"}
                ]}}),
            ),
            ("GET", "/v2/mailboxes/1/folders") => MockResponse::json(
                200,
                json!({"_embedded": {"folders": [
                    {"id": 11, "name": "Unassigned", "type": "unassigned", "totalCount": 3, "activeCount": 2}
                ]}}),
            ),
            ("GET", "/v2/mailboxes/1/fields") => MockResponse::json(
                200,
                json!({"_embedded": {"fields": [
                    {"id": 21, "name": "Severity", "type": "dropdown", "required": true, "order": 0,
                     "options": [{"id": 31, "label": "High", "order": 1}]}
                ]},
                 "page": {"number": 1, "size": 50, "totalElements": 1, "totalPages": 1}}),
            ),
            ("GET", "/v2/mailboxes/1/saved-replies") => MockResponse::json(
                200,
                json!([
                    {"id": 51, "name": "Hello", "preview": "Hi there"},
                    {"id": 52, "name": "Chat only", "preview": "Hi from chat", "chatPreview": "Hi from chat"}
                ]),
            ),
            ("GET", "/v2/mailboxes/1/saved-replies/51") => MockResponse::json(
                200,
                json!({"id": 51, "name": "Hello", "text": "Hi there!", "chatText": "Hi there!"}),
            ),
            ("GET", "/v2/mailboxes/1/saved-replies/52") => MockResponse::json(
                200,
                json!({"id": 52, "name": "Chat only", "text": "Hi from chat", "chatText": "Hi from chat"}),
            ),
            ("GET", "/v2/teams") => MockResponse::json(
                200,
                json!({"_embedded": {"teams": [
                    {"id": 61, "name": "Tier 1", "initials": "T1", "mention": "tier1"}
                ]},
                 "page": {"number": 1, "size": 50, "totalElements": 1, "totalPages": 1}}),
            ),
            ("GET", "/v2/teams/61/members") => MockResponse::json(
                200,
                json!({"_embedded": {"users": [{"id": 42}, {"id": 43}]},
                 "page": {"number": 1, "size": 50, "totalElements": 2, "totalPages": 1}}),
            ),
            _ => MockResponse::json(404, r#"{"error":"unexpected path"}"#),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let rt = runtime();

    let mailboxes = rt
        .block_on(async { p.list_mailboxes().await })
        .expect("mailboxes");
    assert_eq!(mailboxes.len(), 2);
    assert_eq!(mailboxes[0].name, "Support");

    let folders = rt
        .block_on(async { p.list_folders(1).await })
        .expect("folders");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].name, "Unassigned");
    assert_eq!(folders[0].total_count, 3);

    let fields = rt
        .block_on(async { p.list_inbox_fields(1).await })
        .expect("inbox fields");
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].options.len(), 1);
    assert_eq!(fields[0].options[0].label, "High");

    let replies = rt
        .block_on(async { p.list_saved_replies(1).await })
        .expect("saved replies");
    assert_eq!(replies.len(), 2, "the list is a bare JSON array");
    assert_eq!(
        replies[0].text.as_deref(),
        Some("Hi there!"),
        "the list carries no text, so each reply is fetched on its own"
    );
    assert_eq!(replies[1].text.as_deref(), Some("Hi from chat"));
    assert_eq!(mock.hit_count("GET", "/v2/mailboxes/1/saved-replies/51"), 1);
    assert_eq!(mock.hit_count("GET", "/v2/mailboxes/1/saved-replies/52"), 1);

    let teams = rt.block_on(async { p.list_teams().await }).expect("teams");
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].name, "Tier 1");
    assert_eq!(
        teams[0].member_user_ids,
        vec![42, 43],
        "members come from the team members endpoint"
    );
    assert_eq!(mock.hit_count("GET", "/v2/teams/61/members"), 1);

    assert!(mock.hit_count("GET", "/v2/mailboxes") >= 1);
}

#[test]
fn conversations_threads_and_customers_roundtrip() {
    let _secrets = secrets_guard();
    let conv = json!({
        "id": 101, "number": 778, "type": "email",
        "source": {"type": "email", "via": "customer"},
        "subject": "Login broken", "preview": "I cannot log in…",
        "status": "active", "state": "published", "mailboxId": 1,
        "assignee": {"id": 42, "type": "user"},
        "primaryCustomer": {"id": 900},
        "createdAt": "2026-10-01T10:00:00Z", "userUpdatedAt": "2026-10-02T10:00:00Z",
        "threads": 2, "tags": [{"id": 7, "tag": "login"}, {"id": 8, "tag": "urgent"}],
        "customFields": [{"id": 21, "name": "Severity", "value": "31", "text": "High"}]
    });
    let mock = MockServer::start(Arc::new(move |req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v3/conversations/101") => MockResponse::json(200, conv.to_string()),
            ("GET", "/v3/conversations/101/threads") => MockResponse::json(
                200,
                json!({"_embedded": {"threads": [
                    {"id": 501, "type": "customer", "status": "active", "state": "published",
                     "body": "<p>I cannot log in</p>", "createdByCustomer": {"id": 900},
                     "createdAt": "2026-10-01T10:00:00Z",
                     "to": [{"id": 900, "email": "cust@example.com"}],
                     "_embedded": {"attachments": [
                         {"id": 601, "filename": "log.txt", "mimeType": "text/plain", "size": 512}
                     ]}}
                ]},
                 "page": {"number": 1, "size": 25, "totalElements": 1, "totalPages": 1}}),
            ),
            ("GET", "/v2/customers/900") => MockResponse::json(
                200,
                json!({
                    "id": 900, "firstName": "Ada", "lastName": "Lovelace",
                    "organization": "Analytical Engines", "organizationId": 5,
                    "age": "30-35", "createdAt": "2026-09-01T00:00:00Z",
                    "_embedded": {
                        "emails": [{"id": 1, "value": "cust@example.com", "type": "home"}],
                        "phones": [{"id": 2, "value": "+15550100", "type": "mobile"}],
                        "websites": [{"id": 3, "value": "https://analytical.example"}],
                        "social_profiles": [{"id": 4, "value": "@ada", "type": "twitter"}],
                        "chats": [{"id": 5, "value": "ada.chat", "type": "googlechat"}],
                        "address": {"id": 9, "city": "London", "lines": ["12 St James's Square"], "country": "GB"},
                        "properties": [
                            {"type": "text", "slug": "car", "name": "Car", "value": "Analytical Engine", "text": "Analytical Engine",
                             "source": {"name": "api"}}
                        ]
                    }
                }),
            ),
            _ => MockResponse::json(404, r#"{"error":"unexpected path"}"#),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let rt = runtime();

    let conv = rt
        .block_on(async { p.get_conversation(101).await })
        .expect("get_conversation")
        .expect("some conversation");
    assert_eq!(conv.remote_id, 101);
    assert_eq!(conv.number, 778);
    assert_eq!(conv.subject.as_deref(), Some("Login broken"));
    assert_eq!(conv.status, "active");
    assert_eq!(conv.mailbox_id, 1);
    assert_eq!(conv.customer_id, 900);
    assert_eq!(conv.assignee_id, Some(42));
    assert_eq!(conv.tags, vec!["login".to_string(), "urgent".to_string()]);
    assert_eq!(conv.thread_count, 2);
    assert_eq!(conv.custom_fields.len(), 1);
    assert_eq!(conv.custom_fields[0].field_id, 21);
    assert_eq!(
        conv.custom_fields[0].text.as_deref(),
        Some("High"),
        "v3 custom fields carry the label in text"
    );

    let threads = rt
        .block_on(async { p.list_threads(101).await })
        .expect("list_threads");
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].remote_id, 501);
    assert_eq!(threads[0].conversation_id, 101);
    assert_eq!(threads[0].body.as_deref(), Some("<p>I cannot log in</p>"));
    assert_eq!(threads[0].to.len(), 1);
    assert_eq!(threads[0].to[0].email.as_deref(), Some("cust@example.com"));
    assert_eq!(threads[0].attachments.len(), 1);
    assert_eq!(threads[0].attachments[0].size, Some(512));

    let customer = rt
        .block_on(async { p.get_customer(900).await })
        .expect("get_customer")
        .expect("some customer");
    assert_eq!(customer.remote_id, 900);
    assert_eq!(customer.first_name.as_deref(), Some("Ada"));
    assert_eq!(customer.emails.len(), 1);
    assert_eq!(customer.email.as_deref(), Some("cust@example.com"));
    assert_eq!(customer.organization.as_deref(), Some("Analytical Engines"));
    assert_eq!(customer.organization_id, Some(5));
    assert_eq!(customer.age.as_deref(), Some("30-35"));
    assert_eq!(customer.phones[0].value.as_deref(), Some("+15550100"));
    assert_eq!(customer.phone.as_deref(), Some("+15550100"));
    assert_eq!(customer.websites.len(), 1);
    assert_eq!(customer.social_profiles[0].value.as_deref(), Some("@ada"));
    assert_eq!(customer.chats.len(), 1);
    assert_eq!(customer.properties.len(), 1);
    assert_eq!(customer.properties[0].key.as_deref(), Some("car"));
    assert_eq!(
        customer.properties[0].value.as_deref(),
        Some("Analytical Engine")
    );
    assert!(
        customer.properties[0].definition_remote_id.is_some(),
        "a slug identifies the definition when the wire carries no numeric id"
    );
    assert_eq!(
        customer.address.as_ref().and_then(|a| a.city.as_deref()),
        Some("London")
    );

    let missing = rt
        .block_on(async { p.get_conversation(999).await })
        .expect("404 is not a hard error");
    assert!(missing.is_none());
}

#[test]
fn create_conversation_and_thread_roundtrips() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("POST", "/v2/conversations") => {
                MockResponse::json(201, json!({"threadIds": [503]})).with_header("Resource-Id", "101")
            }
            ("GET", "/v3/conversations/101") => MockResponse::json(
                200,
                json!({"id": 101, "status": "active", "mailboxId": 1, "primaryCustomer": {"id": 900}}),
            ),
            ("POST", "/v2/conversations/101/reply") => MockResponse::json(201, json!({"id": 503})),
            ("POST", "/v2/conversations/101/notes") => MockResponse::json(201, json!({"id": 504})),
            ("PATCH", "/v2/conversations/101") => MockResponse::empty(204),
            ("PUT", "/v2/conversations/101/tags") => MockResponse::empty(204),
            _ => MockResponse::json(404, r#"{"error":"unexpected path"}"#),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let rt = runtime();

    use crate::helpscout::{CreateConversationInput, CreateThreadInput};

    let created = rt
        .block_on(async {
            p.create_conversation(CreateConversationInput {
                mailbox_id: 1,
                customer_id: 900,
                subject: "New issue".into(),
                body: "Something broke".into(),
                tags: vec!["bug".into()],
                status: None,
                channel: None,
            })
            .await
        })
        .expect("create_conversation");
    assert_eq!(created.conversation_id, 101);
    assert_eq!(created.number, 0);
    assert_eq!(
        created.thread_id, 503,
        "the created thread id comes back in the threadIds array"
    );
    let body: Value = serde_json::from_str(&mock.hits()[0].body).expect("request body json");
    assert_eq!(body["subject"], "New issue");
    assert_eq!(body["mailboxId"], 1);
    assert_eq!(body["threads"][0]["customer"]["id"], 900);
    assert_eq!(body["type"], "email");
    assert_eq!(
        body["status"], "active",
        "a new conversation is created active, never with the unsupported open status"
    );

    let reply = rt
        .block_on(async {
            p.create_reply_thread(CreateThreadInput {
                conversation_id: 101,
                text: "We are on it".into(),
                cc: vec!["boss@example.com".into()],
                bcc: Vec::new(),
                draft: false,
                status_after: Some("active".into()),
                assign_to: None,
                customer_id: Some(900),
            })
            .await
        })
        .expect("create_reply_thread");
    assert_eq!(reply.thread_id, 503);
    let body: Value = serde_json::from_str(&mock.hits()[1].body).expect("reply body json");
    assert_eq!(body["cc"][0], "boss@example.com");
    assert_eq!(body["status"], "active");
    assert_eq!(
        mock.hit_count("GET", "/v3/conversations/101"),
        0,
        "an explicit customer id needs no lookup"
    );

    let resolved = rt
        .block_on(async {
            p.create_reply_thread(CreateThreadInput {
                conversation_id: 101,
                text: "Replying to whoever wrote in".into(),
                cc: Vec::new(),
                bcc: Vec::new(),
                draft: false,
                status_after: None,
                assign_to: None,
                customer_id: None,
            })
            .await
        })
        .expect("create_reply_thread without a customer id");
    assert_eq!(resolved.thread_id, 503);
    assert_eq!(mock.hit_count("GET", "/v3/conversations/101"), 1);
    let replies: Vec<crate::mockserver::MockRequest> = mock
        .hits()
        .into_iter()
        .filter(|h| h.method == "POST" && h.path == "/v2/conversations/101/reply")
        .collect();
    assert_eq!(replies.len(), 2);
    let body: Value = serde_json::from_str(&replies[1].body).expect("resolved reply body");
    assert_eq!(
        body["customer"]["id"], 900,
        "the reply customer is resolved from the conversation's primaryCustomer"
    );

    let note = rt
        .block_on(async {
            p.create_note_thread(CreateThreadInput {
                conversation_id: 101,
                text: "internal note".into(),
                draft: false,
                cc: Vec::new(),
                bcc: Vec::new(),
                status_after: None,
                assign_to: None,
                customer_id: None,
            })
            .await
        })
        .expect("create_note_thread");
    assert_eq!(note.thread_id, 504);

    let updated = rt
        .block_on(async {
            use crate::helpscout::ConversationPatch;
            p.update_conversation(
                101,
                ConversationPatch {
                    subject: Some("Updated subject".into()),
                    status: Some("pending".into()),
                    mailbox_id: None,
                    assign_to: Some(Some(42)),
                },
            )
            .await
        })
        .expect("update_conversation");
    assert!(updated);

    rt.block_on(async { p.update_tags(101, vec!["new-tag".into()]).await })
        .expect("update_tags");

    let patch_hits: Vec<_> = mock
        .hits()
        .iter()
        .filter(|h| h.method == "PATCH")
        .cloned()
        .collect();
    assert_eq!(patch_hits.len(), 3, "subject + status + assignTo patches");
    let bodies: Vec<Value> = patch_hits
        .iter()
        .map(|h| serde_json::from_str(&h.body).expect("patch body"))
        .collect();
    assert_eq!(bodies[0]["path"], "/subject");
    assert_eq!(bodies[1]["path"], "/status");
    assert_eq!(bodies[2]["path"], "/assignTo");
    assert_eq!(bodies[2]["value"], 42);
}

#[test]
fn v2_pagination_follows_page_numbers_until_total_pages() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        let page: u32 = req
            .query_param("page")
            .and_then(|p| p.parse().ok())
            .unwrap_or(0);
        let tag = |id: i64, slug: &str| json!({"id": id, "slug": slug, "name": slug});
        match page {
            1 => MockResponse::json(
                200,
                json!({"_embedded": {"tags": [tag(1, "alpha"), tag(2, "beta")]},
                       "page": {"number": 1, "totalPages": 3}}),
            ),
            2 => MockResponse::json(
                200,
                json!({"_embedded": {"tags": [tag(3, "gamma"), tag(4, "delta")]},
                       "page": {"number": 2, "totalPages": 3}}),
            ),
            3 => MockResponse::json(
                200,
                json!({"_embedded": {"tags": [tag(5, "epsilon")]},
                       "page": {"number": 3, "totalPages": 3}}),
            ),
            _ => MockResponse::json(200, json!({"_embedded": {"tags": []}})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let tags = runtime()
        .block_on(async { p.list_tags().await })
        .expect("list_tags");
    let names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, vec!["alpha", "beta", "gamma", "delta", "epsilon"]);

    let tag_pages: Vec<String> = mock
        .hits()
        .iter()
        .filter(|h| h.path == "/v2/tags")
        .filter_map(|h| h.query_param("page"))
        .collect();
    assert_eq!(tag_pages, vec!["1", "2", "3"], "must walk every page once");
}

#[test]
fn v2_pagination_stops_on_empty_page_safely() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|_req: &crate::mockserver::MockRequest| {
        MockResponse::json(
            200,
            json!({"_embedded": {"users": []}, "page": {"number": 1, "totalPages": 5}}),
        )
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let users = runtime()
        .block_on(async { p.list_users().await })
        .expect("list_users");
    assert!(users.is_empty());
    assert_eq!(mock.hit_count("GET", "/v2/users"), 1);
}

#[test]
fn v3_conversation_pagination_follows_hal_next_links() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        let conv = |id: i64| {
            json!({"id": id, "number": id + 100, "type": "email", "status": "active",
                   "mailboxId": 1, "primaryCustomer": {"id": 900}, "threads": 0})
        };
        if req.path == "/v3/conversations" && req.query_param("cursor").is_none() {
            return MockResponse::json(
                200,
                json!({
                    "_embedded": {"conversations": [conv(101), conv(102)]},
                    "_links": {"next": {"href": "/v3/conversations?cursor=page2token"}}
                }),
            );
        }
        if req.path == "/v3/conversations"
            && req.query_param("cursor").as_deref() == Some("page2token")
        {
            return MockResponse::json(200, json!({"_embedded": {"conversations": [conv(103)]}}));
        }
        MockResponse::json(404, r#"{"error":"unexpected"}"#)
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    use crate::helpscout::ConversationQuery;
    let first = runtime()
        .block_on(async {
            p.list_conversations(&ConversationQuery {
                status: Some("all".into()),
                ..Default::default()
            })
            .await
        })
        .expect("first page");
    assert_eq!(first.items.len(), 2);
    assert_eq!(
        first.next_cursor.as_deref(),
        Some("/v3/conversations?cursor=page2token")
    );

    let second = runtime()
        .block_on(async {
            p.list_conversations(&ConversationQuery {
                status: Some("all".into()),
                cursor: first.next_cursor.clone(),
                ..Default::default()
            })
            .await
        })
        .expect("second page");
    assert_eq!(second.items.len(), 1);
    assert!(second.next_cursor.is_none());
    assert_eq!(second.items[0].remote_id, 103);

    let followed = mock
        .hits()
        .iter()
        .any(|h| h.query_param("cursor").as_deref() == Some("page2token"));
    assert!(followed, "cursor must be forwarded to the next request");
}

#[test]
fn v3_customer_pagination_follows_next_cursor_field() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        let cust = |id: i64, name: &str| {
            json!({"id": id, "firstName": name, "lastName": "Doe", "emails": []})
        };
        if req.path == "/v3/customers" && req.query_param("cursor").is_none() {
            return MockResponse::json(
                200,
                json!({
                    "_embedded": {"customers": [cust(901, "Ann")]},
                    "page": {"nextCursor": "c2"}
                }),
            );
        }
        if req.path == "/v3/customers" && req.query_param("cursor").as_deref() == Some("c2") {
            return MockResponse::json(
                200,
                json!({"_embedded": {"customers": [cust(902, "Bob")]}}),
            );
        }
        MockResponse::json(404, r#"{"error":"unexpected"}"#)
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    use crate::helpscout::CustomerQuery;
    let page = runtime()
        .block_on(async {
            p.list_customers(&CustomerQuery {
                modified_since: None,
                cursor: None,
                ..Default::default()
            })
            .await
        })
        .expect("first customers page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].first_name.as_deref(), Some("Ann"));
    assert_eq!(page.next_cursor.as_deref(), Some("c2"));

    let page2 = runtime()
        .block_on(async {
            p.list_customers(&CustomerQuery {
                cursor: page.next_cursor.clone(),
                ..Default::default()
            })
            .await
        })
        .expect("second customers page");
    assert_eq!(page2.items.len(), 1);
    assert!(page2.next_cursor.is_none());
}

#[test]
fn system_users_follows_next_links() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        if req.path == "/v3/system-users" && req.query.is_empty() {
            return MockResponse::json(
                200,
                json!({
                    "_embedded": {"system_users": [{"id": 7, "firstName": "Sys", "type": "system_user"}]},
                    "_links": {"next": {"href": "/v3/system-users?page=2"}}
                }),
            );
        }
        if req.path == "/v3/system-users" && req.query.contains("page=2") {
            return MockResponse::json(
                200,
                json!({"_embedded": {"system_users": [{"id": 8, "firstName": "Ops", "type": "system_user"}]}}),
            );
        }
        MockResponse::json(404, r#"{"error":"unexpected"}"#)
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let users = runtime()
        .block_on(async { p.list_system_users().await })
        .expect("list_system_users");
    assert_eq!(users.len(), 2);
    assert_eq!(users[1].remote_id, 8);
}

#[test]
fn error_statuses_map_to_friendly_non_retryable_errors() {
    let _secrets = secrets_guard();
    for status in [400u16, 403, 404, 409, 423] {
        let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
            status,
            r#"{"error":"nope"}"#,
        )))
        .expect("mock server");
        let db = fixture_db();
        let p = provider_with_token(&db, &creds(&mock));

        let err = runtime()
            .block_on(async { p.get_me().await })
            .expect_err("must fail");
        let hs = hs_error(&err).expect("HsApiError").clone();
        assert_eq!(hs.status_code, status);
        assert!(!hs.retryable, "status {status} must not be retryable");
        assert!(!hs.friendly.is_empty(), "friendly text required");
        assert!(
            hs.message.contains("/v2/users/me"),
            "message: {}",
            hs.message
        );
    }
}

#[test]
fn server_error_5xx_is_retried_and_then_recovers() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::scripted(vec![
        MockResponse::json(503, r#"{"error":"maintenance"}"#),
        MockResponse::json(200, me_json().to_string()),
    ]))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let me = runtime()
        .block_on(async { p.get_me().await })
        .expect("recovers after 503");
    assert_eq!(me.remote_id, 42);
    assert_eq!(mock.hit_count("GET", "/v2/users/me"), 2);
}

#[test]
fn rate_limit_429_is_honored_retried_and_recorded() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::scripted(vec![
        MockResponse::json(429, r#"{"error":"rate limited"}"#)
            .with_header("x-ratelimit-limit-minute", "100")
            .with_header("x-ratelimit-remaining-minute", "0")
            .with_header("x-ratelimit-retry-after", "1"),
        MockResponse::json(200, me_json().to_string())
            .with_header("x-ratelimit-limit-minute", "100")
            .with_header("x-ratelimit-remaining-minute", "99"),
    ]))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let started = std::time::Instant::now();
    let me = runtime()
        .block_on(async { p.get_me().await })
        .expect("recovers after 429");
    assert_eq!(me.remote_id, 42);
    assert_eq!(mock.hit_count("GET", "/v2/users/me"), 2);
    assert!(
        started.elapsed() >= std::time::Duration::from_millis(1000),
        "the retry must actually wait out the 1 s retry-after window"
    );

    let snapshot = p.limiter.snapshot();
    assert_eq!(snapshot["limitPerMinute"], json!(100));
    assert_eq!(snapshot["remaining"], json!(99));
}

#[test]
fn rate_limit_headers_on_success_are_recorded() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        me_json().to_string(),
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    runtime()
        .block_on(async { p.get_me().await })
        .expect("get_me");
    let snapshot = p.limiter.snapshot();
    assert!(snapshot["limitPerMinute"].as_i64().unwrap_or(0) > 0);
}

#[test]
fn unreachable_server_reports_offline_friendly_error() {
    let _secrets = secrets_guard();
    let dead = MockServer::start(crate::mockserver::not_found()).expect("mock server");
    let dead_url = dead.url();
    let dead_port = dead_url.rsplit(':').next().unwrap_or_default().to_string();
    drop(dead);

    let mut creds = HsCredentials::default();
    creds.client_id = "test-client-id".into();
    creds.client_secret = "test-client-secret".into();
    creds.api_base = format!("http://127.0.0.1:{dead_port}");
    creds.docs_api_base = creds.api_base.clone();
    let db = fixture_db();
    let p = RealHelpScoutProvider::new(db, creds).expect("provider");
    p.save_tokens("offline-token", None, Some(3_600), None)
        .expect("seed token");

    let err = runtime()
        .block_on(async { p.get_me().await })
        .expect_err("offline");
    let hs = hs_error(&err).cloned().expect("HsApiError");
    assert_eq!(hs.status_code, 0, "transport failure has no HTTP status");
    assert!(hs.retryable, "offline must be retryable");
    assert!(
        hs.friendly.contains("unreachable") || hs.friendly.contains("offline"),
        "friendly text should explain offline mode: {}",
        hs.friendly
    );
}

#[test]
fn invalid_json_from_success_response_is_reported() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        "this is not json",
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let err = runtime()
        .block_on(async { p.get_me().await })
        .expect_err("bad json");
    let hs = hs_error(&err).cloned().expect("HsApiError");
    assert!(!hs.retryable);
    assert!(hs.friendly.contains("unexpected response format"));
}

#[test]
fn client_credentials_login_exchanges_and_persists() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        if req.path == "/v2/oauth2/token" {
            return MockResponse::json(200, token_json("cc-token", None, 7200).to_string());
        }
        MockResponse::json(200, me_json().to_string())
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider(&db, &creds(&mock));

    let token = runtime()
        .block_on(async { p.client_credentials_login().await })
        .expect("client_credentials_login");
    assert_eq!(token, "cc-token");

    let token_req = {
        let hits = mock.hits();
        hits.iter()
            .find(|h| h.path == "/v2/oauth2/token")
            .expect("token request recorded")
            .clone()
    };
    assert_eq!(token_req.method, "POST");
    assert_eq!(
        token_req.form_value("grant_type").as_deref(),
        Some("client_credentials")
    );
    assert_eq!(
        token_req.form_value("client_id").as_deref(),
        Some("test-client-id")
    );
    assert_eq!(
        token_req.form_value("client_secret").as_deref(),
        Some("test-client-secret")
    );
    assert_eq!(
        token_req.header("content-type"),
        Some("application/x-www-form-urlencoded"),
        "token request is form-encoded"
    );

    let status = p.oauth_status();
    assert_eq!(status["configured"], json!(true));
    assert_eq!(status["authenticated"], json!(true));
    let (envelope_access, envelope_refresh) = envelope_tokens(&db);
    assert_eq!(envelope_access.as_deref(), Some("cc-token"));
    assert_eq!(envelope_refresh, None);
    let (access_column, refresh_column, revoked): (String, Option<String>, i64) = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT access_token, refresh_token, revoked FROM oauth_tokens WHERE account = 'default'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
        })
        .expect("token metadata row");
    assert_eq!(access_column, "", "the column must stay empty");
    assert_eq!(refresh_column, None, "the column must stay empty");
    assert_eq!(revoked, 0);

    let me = runtime()
        .block_on(async { p.get_me().await })
        .expect("get_me with new token");
    assert_eq!(me.remote_id, 42);
    assert_eq!(
        mock.hits()
            .iter()
            .find(|h| h.path == "/v2/users/me")
            .and_then(|h| h.header("authorization")),
        Some("Bearer cc-token")
    );
}

#[test]
fn authorization_code_exchange_persists_refresh_token() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        token_json("auth-code-token", Some("auth-refresh-token"), 86_400).to_string(),
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider(&db, &creds(&mock));

    let token = runtime()
        .block_on(async { p.exchange_code("the-auth-code").await })
        .expect("exchange_code");
    assert_eq!(token, "auth-code-token");

    let token_req = mock.hits().first().cloned().expect("token request");
    assert_eq!(
        token_req.form_value("grant_type").as_deref(),
        Some("authorization_code")
    );
    assert_eq!(
        token_req.form_value("code").as_deref(),
        Some("the-auth-code")
    );
    assert_eq!(
        token_req.form_value("client_id").as_deref(),
        Some("test-client-id")
    );

    let (envelope_access, envelope_refresh) = envelope_tokens(&db);
    assert_eq!(envelope_access.as_deref(), Some("auth-code-token"));
    assert_eq!(
        envelope_refresh.as_deref(),
        Some("auth-refresh-token"),
        "the refresh token must persist through the authorization-code grant"
    );
    let (access_column, refresh_column): (String, Option<String>) = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT access_token, refresh_token FROM oauth_tokens WHERE account = 'default'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .expect("token metadata row");
    assert_eq!(access_column, "", "the column must stay empty (R7/D13)");
    assert_eq!(refresh_column, None, "the column must stay empty (R7/D13)");
}

#[test]
fn expired_token_refreshes_via_token_endpoint_and_retries() {
    let _secrets = secrets_guard();
    let token_requests = Arc::new(std::sync::Mutex::new(0usize));
    let counter = Arc::clone(&token_requests);
    let mock = MockServer::start(Arc::new(move |req: &crate::mockserver::MockRequest| {
        if req.path == "/v2/oauth2/token" {
            *counter.lock().unwrap() += 1;
            return MockResponse::json(
                200,
                token_json("fresh-token", Some("fresh-refresh"), 3_600).to_string(),
            );
        }
        if req.path == "/v2/users/me" {
            let n = *counter.lock().unwrap();
            if n == 0 {
                return MockResponse::json(401, r#"{"error":"invalid token"}"#);
            }
            return MockResponse::json(200, me_json().to_string());
        }
        MockResponse::json(404, r#"{"error":"unexpected"}"#)
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider(&db, &creds(&mock));
    p.save_tokens("stale-token", Some("stale-refresh"), Some(-300), None)
        .expect("seed stale token");

    let me = runtime()
        .block_on(async { p.get_me().await })
        .expect("refresh + retry");
    assert_eq!(me.remote_id, 42);
    assert_eq!(*token_requests.lock().unwrap(), 1, "exactly one refresh");

    let fresh_call = mock
        .hits()
        .iter()
        .find(|h| h.path == "/v2/users/me")
        .cloned()
        .expect("me call");
    assert_eq!(
        fresh_call.header("authorization"),
        Some("Bearer fresh-token"),
        "the retried request must use the refreshed token"
    );
}

#[test]
fn refresh_token_grant_roundtrip() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        token_json("new-access", Some("new-refresh"), 600).to_string(),
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider(&db, &creds(&mock));

    let token = runtime()
        .block_on(async { p.refresh_tokens("r-tok").await })
        .expect("refresh_tokens");
    assert_eq!(token, "new-access");
    let token_req = mock.hits().first().cloned().expect("token request");
    assert_eq!(
        token_req.form_value("grant_type").as_deref(),
        Some("refresh_token")
    );
    assert_eq!(
        token_req.form_value("refresh_token").as_deref(),
        Some("r-tok")
    );
    let (envelope_access, _) = envelope_tokens(&db);
    assert_eq!(envelope_access.as_deref(), Some("new-access"));
    let access_column: String = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT access_token FROM oauth_tokens WHERE account = 'default'",
                [],
                |r| r.get(0),
            )
        })
        .expect("row");
    assert_eq!(access_column, "", "the column must stay empty (R7/D13)");
}

#[test]
fn token_endpoint_rejection_is_friendly() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        400,
        r#"{"error":"invalid_client"}"#,
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider(&db, &creds(&mock));

    let err = runtime()
        .block_on(async { p.exchange_code("bad-code").await })
        .expect_err("exchange must fail");
    let hs = hs_error(&err).cloned().expect("HsApiError");
    assert_eq!(hs.status_code, 400);
    assert!(
        hs.friendly.contains("Check your Client ID/Secret"),
        "friendly: {}",
        hs.friendly
    );
}

#[test]
fn docs_api_skipped_entirely_without_key() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::not_found()).expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let cols = runtime()
        .block_on(async { p.list_doc_collections().await })
        .expect("collections");
    assert!(cols.is_empty());
    assert!(
        mock.hits().is_empty(),
        "no docs request may be made without a docs key"
    );
}

#[test]
fn docs_api_uses_basic_auth_on_its_own_base() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        json!({"collections": {"page": 1, "pages": 1, "count": 1,
               "items": [{"id": "6adf725b922c92c2dd6ce7d7", "name": "Docs", "slug": "docs", "articleCount": 2}]}}),
    )))
    .expect("mock server");
    let db = fixture_db();
    let mut c = creds(&mock);
    c.docs_api_key = "docs-key".into();
    let p = provider_with_token(&db, &c);

    let cols = runtime()
        .block_on(async { p.list_doc_collections().await })
        .expect("collections");
    assert_eq!(cols.len(), 1);
    assert_eq!(cols[0].name, "Docs");
    assert_eq!(cols[0].remote_id, "6adf725b922c92c2dd6ce7d7");

    let token_req = {
        let hits = mock.hits();
        hits.first().cloned().expect("docs request")
    };
    assert!(
        token_req.path.starts_with("/v1/collections"),
        "docs must use the v1 API, got {}",
        token_req.path
    );
    let expected = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("docs-key:X")
    };
    assert_eq!(
        token_req.header("authorization"),
        Some(format!("Basic {expected}").as_str())
    );
}

#[test]
fn hs_status_and_error_helpers_downcast() {
    let _secrets = secrets_guard();
    let e: crate::error::Error = HsApiError {
        status_code: 429,
        message: "m".into(),
        friendly: "f".into(),
        retryable: true,
    }
    .into();
    assert_eq!(hs_status(&e), Some(429));
    assert!(hs_error(&e).is_some());
    assert_eq!(e.to_string(), "f", "Display renders the friendly text");
}

#[test]
fn reply_dispatch_resolves_the_customer_from_the_api_and_repairs_the_mirror() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v3/conversations/77") => MockResponse::json(
                200,
                json!({
                    "id": 77, "number": 9001, "status": "active",
                    "mailboxId": 1,
                    "primaryCustomer": {"id": 900, "email": "kim@example.com"},
                    "threads": 2,
                    "createdBy": {"type": "customer"},
                    "source": {"type": "email", "via": "customer"}
                }),
            ),
            ("POST", "/v2/conversations/77/reply") => {
                MockResponse::json(201, json!({"id": 950})).with_header("Resource-Id", "950")
            }
            _ => MockResponse::json(404, r#"{"error":"unexpected path"}"#),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let creds = creds(&mock);
    let provider = provider_with_token(&db, &creds);

    db.with_write(|conn| {
        conn.execute(
            "INSERT INTO conversations (remote_id, number, status, mailbox_local_id,
                 subject, created_at, updated_at)
             VALUES (77, 9001, 'active', NULL, 'Customer missing?', 'now', 'now')",
            [],
        )
        .expect("seed conversation");
        let conv_local = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO customers (remote_id, email) VALUES (900, 'kim@example.com')",
            [],
        )
        .expect("seed customer");
        let cust_local = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO outbound_jobs (kind, conversation_id, payload, status, attempts,
                 created_at, updated_at)
             VALUES ('create_reply', ?1, ?2, 'queued', 0, datetime('now'), datetime('now'))",
            rusqlite::params![
                conv_local,
                serde_json::to_string(&json!({
                    "conversationId": conv_local,
                    "text": "We fixed it",
                    "draft": false,
                    "cc": [],
                    "bcc": [],
                    "statusAfter": "pending",
                    "assignTo": null
                }))
                .expect("payload"),
            ],
        )
        .expect("seed outbound job");
        Ok::<(i64, i64), rusqlite::Error>((conv_local, cust_local))
    })
    .expect("seed mirror");
    let (_, seeded_customer_local) = db
        .with_read(|conn| {
            conn.query_row("SELECT id FROM customers WHERE remote_id = 900", [], |r| {
                r.get::<_, i64>(0)
            })
        })
        .map(|id| ((), id))
        .expect("seeded customer read");

    let engine = Arc::new(crate::sync_engine::SyncEngine::new(
        db.clone(),
        Arc::new(provider),
    ));
    let rt = runtime();
    let _enter = rt.enter();
    let manager = crate::workers::start_workers(
        db.clone(),
        Some(engine),
        Arc::new(
            crate::helpscout_real::RealHelpScoutProvider::new(db.clone(), creds).expect("provider"),
        ),
        crate::event_bus::EventBus::default(),
        std::env::temp_dir(),
        None,
    );

    rt.block_on(manager.tick());
    rt.block_on(manager.tick());
    manager.stop();

    let (status, error, mirror_customer) = db.with_read(|conn| {
        let (status, error): (String, Option<String>) = conn
            .query_row(
                "SELECT status, error FROM outbound_jobs ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("job row");
        let mirror_customer: Option<i64> = conn
            .query_row(
                "SELECT c.customer_local_id FROM conversations c WHERE c.remote_id = 77",
                [],
                |r| r.get(0),
            )
            .expect("conversation row");
        (status, error, mirror_customer)
    });
    let reply_hits: Vec<_> = mock
        .hits()
        .iter()
        .filter(|h| h.path.contains("/reply"))
        .cloned()
        .collect();
    assert_eq!(
        reply_hits.len(),
        1,
        "exactly one reply POST (no retries): {:?}",
        mock.hits()
            .iter()
            .map(|h| h.path.clone())
            .collect::<Vec<_>>()
    );
    let body: Value = serde_json::from_str(&reply_hits[0].body).expect("reply body json");
    assert_eq!(
        body["customer"]["id"], 900,
        "D7: the fallback resolved the customer onto the POST body"
    );
    assert_eq!(
        body["status"], "pending",
        "D9: the configured statusAfter rides along"
    );
    assert_eq!(status, "confirmed", "the reply landed; error: {error:?}");
    assert_eq!(
        mirror_customer,
        Some(seeded_customer_local),
        "D7: the mirror row is repaired — the customer link points at the \
         seeded customer"
    );
}

#[test]
fn chat_get_and_send_roundtrip_the_documented_wire_contract() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/chats/chat-9") => MockResponse::json(
                200,
                json!({
                    "id": "chat-9", "beaconId": "b-1", "mailboxId": 3,
                    "createdAt": "2026-10-21T10:00:00Z", "preview": "hi",
                    "customer": {"id": 7, "type": "customer", "first": "Kim", "last": "One"},
                    "_embedded": {"events": [
                        {"id": "m-1", "chatId": "chat-9", "type": "message",
                         "action": "message-added",
                         "author": {"id": 7, "type": "customer", "first": "Kim", "last": "One"},
                         "createdAt": "2026-10-21T10:00:00Z", "body": "hi"}
                    ]}
                }),
            ),
            ("PUT", p) if p.starts_with("/v2/chats/chat-9/messages/") => {
                MockResponse::json(201, json!({"ok": true}))
            }
            _ => MockResponse::json(404, json!({"message": "no route"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let chat = runtime()
        .block_on(async { p.get_chat("chat-9").await })
        .expect("get_chat")
        .expect("chat object");
    assert_eq!(chat.id, "chat-9");
    assert_eq!(chat.mailbox_id, 3);
    assert_eq!(chat.state, "open");
    assert_eq!(chat.customer.expect("customer").remote_id, 7);
    assert_eq!(chat.events[0]["body"], "hi", "the documented event body");

    runtime()
        .block_on(async {
            p.send_chat_message("chat-9", "m-uuid-1", "we are on it")
                .await
        })
        .expect("send");

    let hits = mock.hits();
    let send = hits
        .iter()
        .find(|h| h.method == "PUT")
        .expect("the PUT happened");
    assert!(
        send.path.starts_with("/v2/chats/chat-9/messages/m-uuid-1"),
        "the caller-generated message id rides in the path: {}",
        send.path
    );
    let body: Value = serde_json::from_str(&send.body).expect("send body json");
    assert_eq!(body["body"], "we are on it", "the documented request field");
    assert_eq!(
        body.get("text"),
        None,
        "a `text` field would be rejected as a missing body"
    );
}

#[test]
fn chat_send_422_already_in_use_is_treated_as_delivered() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        422,
        json!({"message": "id value is already in use", "code": 422}),
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let outcome =
        runtime().block_on(async { p.send_chat_message("chat-9", "m-uuid-2", "retry me").await });
    assert!(
        outcome.is_ok(),
        "422 must be Ok (already delivered): {outcome:?}"
    );
}

#[test]
fn refresh_chat_job_pulls_the_chat_and_its_transcript_into_the_mirror() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/chats/chat-9") => MockResponse::json(
                200,
                json!({
                    "id": "chat-9", "beaconId": "b-1", "mailboxId": 3,
                    "createdAt": "2026-10-21T10:00:00Z", "preview": "hi",
                    "customer": {"id": 7, "type": "customer", "first": "Kim", "last": "One"},
                    "_embedded": {"events": [
                        {"id": "m-1", "chatId": "chat-9", "type": "message",
                         "action": "message-added",
                         "author": {"id": 7, "type": "customer", "first": "Kim", "last": "One"},
                         "createdAt": "2026-10-21T10:00:00Z", "body": "hi"}
                    ]}
                }),
            ),
            _ => MockResponse::json(404, json!({"message": "no route"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let provider: Arc<dyn crate::helpscout::HelpScoutProvider> =
        Arc::new(provider_with_token(&db, &creds(&mock)));
    let manager = Arc::new(crate::workers::WorkerManager::new(
        db.clone(),
        None,
        provider,
        crate::event_bus::EventBus::default(),
        std::env::temp_dir(),
        None,
    ));
    let job_id = db
        .with_write(|conn| {
            crate::jobs::enqueue_on(
                conn,
                "sync",
                "refresh_chat",
                &json!({"chatId": "chat-9"}).to_string(),
                1,
                2,
            )
        })
        .expect("enqueue refresh");

    runtime().block_on(async { manager.tick().await });

    let (status, error): (String, Option<String>) = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT status, error FROM jobs WHERE id = ?1",
                rusqlite::params![job_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .expect("job row");
    assert_eq!(status, "completed", "refresh job error: {error:?}");
    assert!(
        mock.hits().iter().any(|hit| hit.path == "/v2/chats/chat-9"),
        "the job fetches the chat by id"
    );
    db.with_read(|conn| {
        let chat = crate::chats::chat_by_id(conn, "chat-9")
            .expect("mirror read")
            .expect("the fetched chat is mirrored");
        assert_eq!(chat.state, "open");
        assert_eq!(chat.customer_remote_id, Some(7));
        assert_eq!(chat.mailbox_remote_id, 3);
        let messages = crate::chats::messages_for(conn, "chat-9").expect("messages");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text.as_deref(), Some("hi"));
        assert_eq!(messages[0].direction, "customer");
    });
}

#[test]
fn saved_reply_crud_roundtrips_the_platforms_wire_contract() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        let path = req.path.as_str();
        match req.method.as_str() {
            "POST" if path.ends_with("/saved-replies") => MockResponse::json(
                201,
                json!({"id": 91, "name": "Refund path", "preview": "…"}),
            )
            .with_header("Resource-Id", "91"),
            "PUT" if path.ends_with("/saved-replies/91") => {
                MockResponse::json(200, json!({"id": 91}))
            }
            "DELETE" if path.ends_with("/saved-replies/91") => MockResponse::empty(204),
            _ => MockResponse::json(404, json!({"message": "no route"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let created = runtime()
        .block_on(async { p.create_saved_reply(3, "Refund path", "<p>how</p>").await })
        .expect("create saved reply");
    assert_eq!(
        created, 91,
        "the new remote id comes from the Resource-Id header"
    );

    runtime()
        .block_on(async {
            p.update_saved_reply(3, 91, "Refund path v2", "<p>how v2</p>")
                .await
        })
        .expect("update saved reply");
    runtime()
        .block_on(async { p.delete_saved_reply(3, 91).await })
        .expect("delete saved reply");

    let hits = mock.hits();
    let post = hits
        .iter()
        .find(|h| h.method == "POST")
        .expect("POST happened");
    let body: Value = serde_json::from_str(&post.body).expect("create body json");
    assert_eq!(body["name"], "Refund path", "the platform's required name");
    assert_eq!(body["text"], "<p>how</p>");
    let put = hits
        .iter()
        .find(|h| h.method == "PUT")
        .expect("PUT happened");
    assert!(
        put.path.ends_with("/v2/mailboxes/3/saved-replies/91"),
        "{}",
        put.path
    );
    let delete = hits
        .iter()
        .find(|h| h.method == "DELETE")
        .expect("DELETE happened");
    assert!(
        delete.path.ends_with("/saved-replies/91"),
        "{}",
        delete.path
    );
}

#[test]
fn workflow_run_roundtrips_the_documented_contract() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("POST", "/v2/workflows/7/run") => MockResponse::json(200, json!({})),
            _ => MockResponse::json(404, json!({"message": "no route"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let ran = runtime()
        .block_on(async { p.run_workflow(7, 900).await })
        .expect("run workflow");
    assert!(ran);

    let hits = mock.hits();
    assert_eq!(hits.len(), 1);
    let body: Value = serde_json::from_str(&hits[0].body).expect("run body json");
    assert_eq!(
        body["conversationIds"],
        json!([900]),
        "the resolved conversation remote id rides in conversationIds"
    );
}

#[test]
fn create_webhook_reads_the_resource_id_header_on_the_201_answer() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("POST", "/v2/webhooks") => MockResponse::empty(201).with_header("Resource-Id", "55"),
            _ => MockResponse::json(404, json!({"message": "no route"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let events = vec![
        "convo.created".to_string(),
        "beacon.chat.created".to_string(),
    ];
    let hook_id = runtime()
        .block_on(async {
            p.create_webhook("https://relay/hook", &events, "s", "lbl")
                .await
        })
        .expect("create webhook");

    assert_eq!(hook_id, 55, "the Resource-Id header must be the answer");

    let hits = mock.hits();
    let body: Value = serde_json::from_str(&hits[0].body).expect("create body json");
    assert_eq!(body["url"], "https://relay/hook");
    assert_eq!(body["label"], "lbl");
    assert_eq!(
        body["events"],
        json!(["convo.created", "beacon.chat.created"])
    );
    assert_eq!(
        body["payloadVersion"], "V3",
        "registration must opt into the V3 payload (V2 is the deprecated default)"
    );
}

#[test]
fn webhook_list_reads_the_documented_state_field() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/webhooks") => MockResponse::json(
                200,
                json!({
                    "_embedded": {"webhooks": [
                        {"id": 55, "url": "https://relay/hook", "state": "disabled",
                         "events": ["convo.created"]},
                        {"id": 56, "url": "https://relay/hook", "state": "enabled",
                         "events": ["convo.created"]}
                    ]},
                    "page": {"number": 1, "totalPages": 1}
                }),
            ),
            _ => MockResponse::json(404, json!({"message": "no route"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let hooks = runtime()
        .block_on(async { p.list_webhooks().await })
        .expect("list webhooks");
    assert_eq!(hooks.len(), 2);
    assert_eq!(hooks[0].status, "disabled", "state must be honored");
    assert_eq!(hooks[1].status, "enabled");
}

#[test]
fn list_threads_follows_hal_pagination_to_the_last_page() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v3/conversations/101/threads") if req.query_param("page").is_none() => {
                MockResponse::json(
                    200,
                    json!({
                        "_embedded": {"threads": [
                            {"id": 501, "type": "customer", "status": "active",
                             "state": "published", "body": "<p>one</p>",
                             "createdByCustomer": {"id": 900},
                             "createdAt": "2026-10-01T10:00:00Z"}
                        ]},
                        "_links": {"next": {"href": "/v3/conversations/101/threads?page=2"}}
                    }),
                )
            }
            ("GET", "/v3/conversations/101/threads")
                if req.query_param("page").as_deref() == Some("2") =>
            {
                MockResponse::json(
                    200,
                    json!({
                        "_embedded": {"threads": [
                            {"id": 502, "type": "customer", "status": "active",
                             "state": "published", "body": "<p>two</p>",
                             "createdByCustomer": {"id": 900},
                             "createdAt": "2026-10-01T11:00:00Z"},
                            {"id": 503, "type": "message", "status": "active",
                             "state": "published", "body": "<p>three</p>",
                             "createdBy": {"id": 42, "type": "user"},
                             "createdAt": "2026-10-01T12:00:00Z"}
                        ]}
                    }),
                )
            }
            _ => MockResponse::json(404, json!({"error": "unexpected path"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let threads = runtime()
        .block_on(async { p.list_threads(101).await })
        .expect("list_threads");
    assert_eq!(
        threads.iter().map(|t| t.remote_id).collect::<Vec<_>>(),
        vec![501, 502, 503],
        "both pages must arrive — page 1 alone is not the thread set"
    );

    assert_eq!(mock.hit_count("GET", "/v3/conversations/101/threads"), 2);
    let page2 = mock
        .hits()
        .iter()
        .any(|h| h.query_param("page").as_deref() == Some("2"));
    assert!(page2, "the HAL next link must be followed exactly once");
}

#[test]
fn retried_saved_reply_create_never_reposts() {
    let _secrets = secrets_guard();
    let gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&gets);
    let mock = MockServer::start(Arc::new(move |req: &crate::mockserver::MockRequest| {
        let path = req.path.as_str();
        match req.method.as_str() {
            "GET" if path.ends_with("/saved-replies") => {
                let n = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                match n {
                    1 => MockResponse::json(200, json!({"_embedded": {"savedReplies": []}})),
                    2 => MockResponse::json(404, json!({"message": "re-read 404"})),
                    _ => MockResponse::json(
                        200,
                        json!({"_embedded": {"savedReplies": [
                            {"id": 91, "name": "Refund path", "text": "<p>how</p>"}
                        ]}}),
                    ),
                }
            }
            "POST" if path.ends_with("/saved-replies") => {
                MockResponse::json(201, json!({"id": 91, "name": "Refund path"}))
                    .with_header("Resource-Id", "91")
            }
            _ => MockResponse::json(404, json!({"message": "no route"})),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let manager = crate::workers::WorkerManager::new(
        db.clone(),
        None,
        Arc::new(p) as Arc<dyn HelpScoutProvider>,
        crate::event_bus::EventBus::default(),
        std::env::temp_dir(),
        None,
    );

    let payload = json!({
        "action": "create",
        "mailboxRemoteId": 3,
        "name": "Refund path",
        "text": "<p>how</p>"
    })
    .to_string();
    db.with_write(|conn| {
        crate::jobs::enqueue_on(conn, "sync", "saved_reply_write", &payload, 1, 3)
    })
    .expect("enqueue");

    runtime().block_on(async { manager.tick().await });
    let posts_after_first = mock.hits().iter().filter(|h| h.method == "POST").count();
    assert_eq!(posts_after_first, 1, "the first attempt POSTs once");
    let status: String = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT status FROM jobs WHERE type = 'saved_reply_write'",
                [],
                |r| r.get(0),
            )
        })
        .expect("job row");
    assert_eq!(status, "queued", "the failed re-read must requeue the job");

    db.with_write(|conn| {
        conn.execute(
            "UPDATE jobs SET run_at = NULL WHERE type = 'saved_reply_write'",
            [],
        )
        .expect("clear backoff")
    });
    runtime().block_on(async { manager.tick().await });

    let posts_after_retry = mock.hits().iter().filter(|h| h.method == "POST").count();
    assert_eq!(
        posts_after_retry, 1,
        "the retried create must NOT re-POST — the platform already holds the twin"
    );
    let status: String = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT status FROM jobs WHERE type = 'saved_reply_write'",
                [],
                |r| r.get(0),
            )
        })
        .expect("job row");
    assert_eq!(status, "completed", "the retry completes via the re-read");
    let mirrored: i64 = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM saved_replies WHERE remote_id = 91",
                [],
                |r| r.get(0),
            )
        })
        .expect("mirror row");
    assert_eq!(
        mirrored, 1,
        "the re-read still lands the reply in the mirror"
    );
}

#[test]
fn audit92_get_rating_maps_404_to_none_not_an_error() {
    let _secrets = secrets_guard();
    let db = fixture_db();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        if req.method == "GET" && req.path == "/v2/ratings/404" {
            MockResponse::json(404, r#"{"error":"not found"}"#)
        } else {
            MockResponse::json(400, r#"{"error":"bad request"}"#)
        }
    }))
    .expect("mock server");
    let creds = creds(&mock);
    let provider = provider_with_token(&db, &creds);

    let gone = runtime()
        .block_on(async { provider.get_rating(404).await })
        .expect("a 404 rating is Ok(None), not an error");
    assert!(gone.is_none(), "the absent rating maps to None");

    let err = runtime()
        .block_on(async { provider.get_rating(400).await })
        .expect_err("a hard 400 stays an error");
    assert_eq!(hs_status(&err), Some(400), "the error keeps its status");
}

#[test]
fn audp0_malformed_sync_job_payloads_fail_loudly() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|_req: &crate::mockserver::MockRequest| {
        MockResponse::json(500, r#"{"error":"unreachable"}"#)
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let manager = crate::workers::WorkerManager::new(
        db.clone(),
        None,
        Arc::new(p) as Arc<dyn HelpScoutProvider>,
        crate::event_bus::EventBus::default(),
        std::env::temp_dir(),
        None,
    );

    for kind in [
        "sync_conversation",
        "delete_conversation",
        "sync_customer",
        "delete_customer",
    ] {
        db.with_write(|conn| crate::jobs::enqueue_on(conn, "sync", kind, "{}", 1, 3))
            .expect("enqueue malformed");
    }

    runtime().block_on(async { manager.tick().await });

    let outcomes: Vec<(String, String, Option<String>)> = db.with_read(|conn| {
        crate::db::query_rows(
            conn,
            "SELECT type, status, error FROM jobs
                      WHERE type IN ('sync_conversation','delete_conversation',
                                    'sync_customer','delete_customer')
                      ORDER BY id ASC",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("jobs query")
    });
    assert_eq!(outcomes.len(), 4, "all four jobs ran: {outcomes:?}");
    for (kind, status, error) in &outcomes {
        assert_eq!(
            status, "failed",
            "{kind} with a malformed payload must fail, not complete: {outcomes:?}"
        );
        assert!(
            error
                .as_deref()
                .unwrap_or_default()
                .contains("missing remoteId"),
            "{kind} must say why it failed: {error:?}"
        );
    }
    assert_eq!(
        mock.hits().len(),
        0,
        "no provider call happens for a malformed payload"
    );
}

#[test]
fn schedule_thread_publish_and_delete_roundtrip() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("PUT", "/v2/conversations/77/threads/88/schedule") => MockResponse::empty(204),
            ("PATCH", "/v2/conversations/77/threads/88/schedule") => MockResponse::empty(204),
            ("DELETE", "/v2/conversations/77/threads/88/schedule") => MockResponse::empty(204),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let rt = runtime();

    rt.block_on(async {
        p.schedule_thread(77, 88, "2026-12-15T09:00:00Z".to_string(), true)
            .await
    })
    .expect("schedule_thread");
    rt.block_on(async { p.publish_scheduled_thread(77, 88).await })
        .expect("publish_scheduled_thread");
    rt.block_on(async { p.delete_thread_schedule(77, 88).await })
        .expect("delete_thread_schedule");

    let hits = mock.hits();
    assert_eq!(hits.len(), 3, "one request per schedule operation");
    assert_eq!(hits[0].method, "PUT");
    let put_body: Value = serde_json::from_str(&hits[0].body).expect("the schedule body is JSON");
    assert_eq!(put_body["scheduledFor"], "2026-12-15T09:00:00Z");
    assert_eq!(put_body["unscheduleOnCustomerReply"], true);
    assert_eq!(put_body["sendAsCreator"], false);
    assert_eq!(hits[1].method, "PATCH");
    let patch_body: Value = serde_json::from_str(&hits[1].body).expect("the publish body is JSON");
    assert_eq!(patch_body["op"], "replace");
    assert_eq!(patch_body["path"], "/state");
    assert_eq!(patch_body["value"], "published");
    assert_eq!(hits[2].method, "DELETE");
    assert!(
        hits[2].body.is_empty(),
        "the schedule deletion carries no body"
    );
}

#[test]
fn update_custom_fields_roundtrip() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        if req.method == "PUT" && req.path == "/v2/conversations/77/fields" {
            MockResponse::empty(204)
        } else {
            crate::mockserver::not_found()(req)
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let updated = runtime()
        .block_on(async {
            p.update_custom_fields(77, vec![(21, Some("High".into())), (22, None)])
                .await
        })
        .expect("update_custom_fields");
    assert!(updated);

    let hits = mock.hits();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].method, "PUT");
    let body: Value = serde_json::from_str(&hits[0].body).expect("fields body");
    let fields = body["fields"].as_array().expect("fields array");
    assert_eq!(fields[0]["id"], 21);
    assert_eq!(fields[0]["value"], "High");
    assert_eq!(
        fields[1]["value"], "",
        "a cleared field is sent as an empty value, matching the API contract"
    );
}

#[test]
fn get_routing_configuration_roundtrip_and_absence() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        if req.method == "GET" && req.path == "/v2/mailboxes/1/routing" {
            MockResponse::json(
                200,
                json!({
                    "state": "enabled",
                    "assignmentMethod": "round_robin",
                    "assignmentLimit": 10,
                    "userIds": [5, 6],
                    "mailboxId": 1
                }),
            )
        } else if req.method == "GET" && req.path == "/v2/mailboxes/2/routing" {
            MockResponse::json(404, json!({"message": "no routing on this mailbox"}))
        } else {
            crate::mockserver::not_found()(req)
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let rt = runtime();

    let configured = rt
        .block_on(async { p.get_routing_configuration(1).await })
        .expect("routing lookup");
    let configured = configured.expect("mailbox 1 has routing");
    assert_eq!(configured["state"], "enabled");
    assert_eq!(configured["assignmentMethod"], "round_robin");
    assert_eq!(configured["assignmentLimit"], 10);

    let absent = rt
        .block_on(async { p.get_routing_configuration(2).await })
        .expect("routing lookup must not fail on 404");
    assert!(
        absent.is_none(),
        "a mailbox without routing yields None, not an error"
    );
}

#[test]
fn ping_roundtrip_answers_true_after_get_me() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        me_json().to_string(),
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let reachable = runtime().block_on(async { p.ping().await }).expect("ping");
    assert!(reachable);

    let hits = mock.hits();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].method, "GET");
    assert_eq!(hits[0].path, "/v2/users/me");
}

#[test]
fn list_docs_flattens_every_collection() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        if req.method == "GET" && req.path == "/v1/collections" {
            MockResponse::json(
                200,
                json!({"collections": {"page": 1, "pages": 1, "count": 2,
                "items": [
                    {"id": "col-1", "name": "Docs", "slug": "docs", "articleCount": 1},
                    {"id": "col-2", "name": "Guides", "slug": "guides", "articleCount": 1}
                ]}}),
            )
        } else if req.method == "GET"
            && req.path.starts_with("/v1/collections/")
            && req.path.ends_with("/articles")
        {
            let collection = req.path.trim_start_matches("/v1/collections/");
            let collection = collection.trim_end_matches("/articles");
            MockResponse::json(
                200,
                json!({"articles": {"page": 1, "pages": 1, "count": 1,
                       "items": [{"id": format!("art-{collection}"), "name": "An article",
                                  "slug": "an-article", "status": "published",
                                  "text": "body", "collectionId": collection}]}}),
            )
        } else {
            crate::mockserver::not_found()(req)
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let mut c = creds(&mock);
    c.docs_api_key = "docs-key".into();
    let p = provider_with_token(&db, &c);

    let docs = runtime()
        .block_on(async { p.list_docs().await })
        .expect("list_docs");
    let mut ids: Vec<&str> = docs.iter().map(|a| a.remote_id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, vec!["art-col-1", "art-col-2"]);
    assert!(
        docs.iter()
            .all(|a| a.collection_id == a.remote_id.trim_start_matches("art-"))
    );
}

#[test]
fn customer_property_values_join_their_slug_identified_definitions() {
    let _secrets = secrets_guard();
    let customer = json!({
        "id": 900, "firstName": "Ada", "lastName": "Lovelace",
        "_embedded": {
            "emails": [{"id": 1, "value": "ada@example.com", "type": "home"}],
            "properties": [
                {"type": "text", "slug": "car", "name": "Car", "value": "Analytical Engine",
                 "text": "Analytical Engine", "source": {"name": "api"}},
                {"type": "dropdown", "slug": "plan", "name": "Plan", "value": "opt-1",
                 "text": "Standard", "source": {"name": "api"}}
            ]
        }
    });
    let mock = MockServer::start(Arc::new(
        move |req: &crate::mockserver::MockRequest| match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/customer-properties") => MockResponse::json(
                200,
                json!({"_embedded": {"customer-properties": [
                    {"type": "text", "slug": "car", "name": "Car"},
                    {"type": "dropdown", "slug": "plan", "name": "Plan",
                     "options": [{"id": "opt-1", "label": "Standard"}]}
                ]}}),
            ),
            ("GET", "/v2/customers/900") => MockResponse::json(200, customer.to_string()),
            _ => crate::mockserver::not_found()(req),
        },
    ))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let rt = runtime();

    let defs = rt
        .block_on(async { p.list_customer_property_definitions().await })
        .expect("definitions");
    assert_eq!(defs.len(), 2);
    assert_eq!(defs[0].slug.as_deref(), Some("car"));
    assert_eq!(defs[1].slug.as_deref(), Some("plan"));
    assert_ne!(
        defs[0].remote_id, defs[1].remote_id,
        "property definitions carry no numeric id, so the slug keys them"
    );

    let customer = rt
        .block_on(async { p.get_customer(900).await })
        .expect("get_customer")
        .expect("some customer");
    assert_eq!(customer.properties.len(), 2);
    for value in &customer.properties {
        let definition = defs
            .iter()
            .find(|d| d.slug == value.key)
            .expect("every value has a definition");
        assert_eq!(
            value.definition_remote_id,
            Some(definition.remote_id),
            "a value joins its definition through the slug"
        );
    }
    let plan = customer
        .properties
        .iter()
        .find(|v| v.key.as_deref() == Some("plan"))
        .expect("plan value");
    assert_eq!(
        plan.value.as_deref(),
        Some("Standard"),
        "a dropdown value is mirrored by its label, the form segment rules compare against"
    );
}

#[test]
fn organization_property_definitions_prefer_the_documented_path() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/organizations/properties") => MockResponse::json(
                200,
                json!({"_embedded": {"organization-properties": [
                    {"type": "text", "slug": "customer-tier", "name": "Customer Tier"}
                ]}}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let defs = runtime()
        .block_on(async { p.list_organization_property_definitions().await })
        .expect("definitions");
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].slug.as_deref(), Some("customer-tier"));
    assert_eq!(mock.hit_count("GET", "/v2/organizations/properties"), 1);
    assert_eq!(mock.hit_count("GET", "/v2/organization-properties"), 0);
}

#[test]
fn organization_property_definitions_fall_back_to_the_legacy_path() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/organization-properties") => MockResponse::json(
                200,
                json!({"_embedded": {"organization-properties": [
                    {"type": "number", "slug": "seats", "name": "Seats"}
                ]}}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let defs = runtime()
        .block_on(async { p.list_organization_property_definitions().await })
        .expect("definitions");
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].slug.as_deref(), Some("seats"));
    assert_eq!(mock.hit_count("GET", "/v2/organization-properties"), 1);
}

#[test]
fn missing_organization_property_definitions_are_an_empty_list_not_an_error() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/organizations/properties") | ("GET", "/v2/organization-properties") => {
                MockResponse::json(404, r#"{"error":"not found"}"#)
            }
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let defs = runtime()
        .block_on(async { p.list_organization_property_definitions().await })
        .expect("a 404 on both paths means the account has no definitions");
    assert!(defs.is_empty());
}

#[test]
fn organizations_without_property_definitions_are_not_fetched_one_by_one() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/organizations") => MockResponse::json(
                200,
                json!({"_embedded": {"organizations": [
                    {"id": 5, "name": "Analytical Engines", "domains": ["example.com"]},
                    {"id": 6, "name": "Another Company", "domains": ["another.com"]}
                ]}, "page": {"number": 1, "totalPages": 1}}),
            ),
            ("GET", "/v2/organizations/properties") | ("GET", "/v2/organization-properties") => {
                MockResponse::json(404, r#"{"error":"not found"}"#)
            }
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let orgs = runtime()
        .block_on(async { p.list_organizations().await })
        .expect("organizations");
    assert_eq!(orgs.len(), 2);
    assert!(orgs.iter().all(|o| o.properties.is_empty()));
    assert_eq!(
        mock.hit_count("GET", "/v2/organizations/5"),
        0,
        "without definitions there is nothing to fetch per organization"
    );
}

#[test]
fn organizations_carry_property_values_from_the_include_properties_request() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/organizations") => MockResponse::json(
                200,
                json!({"_embedded": {"organizations": [
                    {"id": 5, "name": "Analytical Engines", "domains": ["example.com"]},
                    {"id": 6, "name": "Another Company", "domains": ["another.com"]}
                ]}, "page": {"number": 1, "totalPages": 1}}),
            ),
            ("GET", "/v2/organizations/properties") => MockResponse::json(
                200,
                json!({"_embedded": {"organization-properties": [
                    {"type": "text", "slug": "region", "name": "Region"}
                ]}}),
            ),
            ("GET", "/v2/organizations/5") => MockResponse::json(
                200,
                json!({"id": 5, "name": "Analytical Engines", "domains": ["example.com"],
                "properties": [
                 {"definitionId": 81, "slug": "region", "name": "Region",
                  "type": "text", "value": "EU"}
                ]}),
            ),
            ("GET", "/v2/organizations/6") => MockResponse::json(
                200,
                json!({"id": 6, "name": "Another Company", "domains": ["another.com"],
                       "properties": []}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));
    let rt = runtime();

    let defs = rt
        .block_on(async { p.list_organization_property_definitions().await })
        .expect("definitions");
    let orgs = rt
        .block_on(async { p.list_organizations().await })
        .expect("organizations");
    assert_eq!(orgs.len(), 2);
    let region = &orgs[0].properties;
    assert_eq!(region.len(), 1);
    assert_eq!(region[0].key.as_deref(), Some("region"));
    assert_eq!(region[0].value.as_deref(), Some("EU"));
    assert_eq!(
        region[0].definition_remote_id,
        Some(defs[0].remote_id),
        "the value joins its slug-keyed definition"
    );
    assert!(orgs[1].properties.is_empty());
    for org in &orgs {
        let hit = mock
            .hits()
            .into_iter()
            .find(|h| h.path == format!("/v2/organizations/{}", org.remote_id))
            .expect("each organization is fetched on its own");
        assert_eq!(hit.query, "includeProperties=true");
    }
}

#[test]
fn list_threads_follows_the_page_object_when_no_next_link_is_present() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        let thread = |id: i64| {
            json!({"id": id, "type": "customer", "status": "active", "state": "published",
                   "body": format!("body {id}"), "createdAt": "2026-10-01T10:00:00Z"})
        };
        match req.query_param("page").unwrap_or_default().as_str() {
            "" => MockResponse::json(
                200,
                json!({"_embedded": {"threads": [thread(501)]},
                       "page": {"number": 1, "size": 1, "totalElements": 2, "totalPages": 2}}),
            ),
            "2" => MockResponse::json(
                200,
                json!({"_embedded": {"threads": [thread(502)]},
                       "page": {"number": 2, "size": 1, "totalElements": 2, "totalPages": 2}}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let threads = runtime()
        .block_on(async { p.list_threads(101).await })
        .expect("list_threads");
    let ids: Vec<i64> = threads.iter().map(|t| t.remote_id).collect();
    assert_eq!(ids, vec![501, 502]);
    let pages: Vec<String> = mock.hits().into_iter().map(|h| h.query).collect();
    assert_eq!(pages, vec!["", "page=2"]);
}

#[test]
fn list_threads_follows_a_zero_based_page_object_without_skipping_a_page() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        let thread = |id: i64| {
            json!({"id": id, "type": "customer", "status": "active", "state": "published",
                   "body": format!("body {id}"), "createdAt": "2026-10-01T10:00:00Z"})
        };
        match req.query_param("page").unwrap_or_default().as_str() {
            "" => MockResponse::json(
                200,
                json!({"_embedded": {"threads": [thread(501)]},
                       "page": {"number": 0, "size": 1, "totalElements": 2, "totalPages": 2}}),
            ),
            "1" => MockResponse::json(
                200,
                json!({"_embedded": {"threads": [thread(502)]},
                       "page": {"number": 1, "size": 1, "totalElements": 2, "totalPages": 2}}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let threads = runtime()
        .block_on(async { p.list_threads(101).await })
        .expect("list_threads");
    let ids: Vec<i64> = threads.iter().map(|t| t.remote_id).collect();
    assert_eq!(ids, vec![501, 502]);
    let pages: Vec<String> = mock.hits().into_iter().map(|h| h.query).collect();
    assert_eq!(pages, vec!["", "page=1"]);
}

#[test]
fn scheduled_threads_read_scheduled_for_from_the_scheduled_object() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v3/conversations/101/threads") => MockResponse::json(
                200,
                json!({"_embedded": {"threads": [
                    {"id": 501, "type": "reply", "status": "active", "state": "draft",
                     "body": "<p>Later</p>", "createdAt": "2026-10-01T10:00:00Z",
                     "scheduled": {"scheduledBy": 7, "createdAt": "2026-10-01T10:00:00Z",
                                   "scheduledFor": "2034-06-10T10:20:30Z",
                                   "unscheduleOnCustomerReply": false}}
                ]}}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let threads = runtime()
        .block_on(async { p.list_threads(101).await })
        .expect("list_threads");
    assert_eq!(threads.len(), 1);
    assert_eq!(
        threads[0].scheduled_for.as_deref(),
        Some("2034-06-10T10:20:30Z")
    );
}

#[test]
fn users_read_alternate_emails_as_plain_strings() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v2/users") => MockResponse::json(
                200,
                json!({"_embedded": {"users": [
                    {"id": 4, "firstName": "Vernon", "lastName": "Bear", "email": "bear@acme.com",
                     "role": "owner", "type": "user", "mention": "vernon", "initials": "VB",
                     "alternateEmails": ["bear@forest.com", "vernon@acme.com"]}
                ]}}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let p = provider_with_token(&db, &creds(&mock));

    let users = runtime()
        .block_on(async { p.list_users().await })
        .expect("users");
    assert_eq!(users.len(), 1);
    assert_eq!(
        users[0].alternate_emails,
        vec!["bear@forest.com".to_string(), "vernon@acme.com".to_string()]
    );
}

#[test]
fn a_refresh_grant_without_a_refresh_token_clears_the_stored_one() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(crate::mockserver::fixed(MockResponse::json(
        200,
        me_json().to_string(),
    )))
    .expect("mock server");
    let db = fixture_db();
    let p = provider(&db, &creds(&mock));

    p.save_tokens(
        "access-1",
        Some("refresh-1"),
        Some(3_600),
        Some("read write"),
    )
    .expect("seed tokens");
    assert_eq!(envelope_tokens(&db).1.as_deref(), Some("refresh-1"));

    p.save_tokens("access-2", None, Some(3_600), Some("read write"))
        .expect("refresh without a rotating token");
    assert_eq!(envelope_tokens(&db).0.as_deref(), Some("access-2"));
    assert_eq!(
        envelope_tokens(&db).1,
        None,
        "the previous refresh token must not survive a grant that returns none"
    );
}

#[test]
fn docs_articles_read_current_timestamps_and_string_categories() {
    let _secrets = secrets_guard();
    let mock = MockServer::start(Arc::new(|req: &crate::mockserver::MockRequest| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v1/collections/c1/articles") => MockResponse::json(
                200,
                json!({"articles": {"page": 1, "pages": 1, "count": 1, "items": [
                    {"id": "a1", "number": 3, "name": "Guide", "slug": "guide", "status": "published",
                     "collectionId": "c1", "updatedAt": "2024-01-10T14:20:00Z"}
                ]}}),
            ),
            ("GET", "/v1/articles/a1") => MockResponse::json(
                200,
                json!({"article": {
                    "id": "a1", "number": 3, "slug": "guide", "status": "published", "hasDraft": false,
                    "name": "Guide", "text": "<p>Body</p>", "collectionId": "c1",
                    "categories": ["cat-1"], "viewCount": 12,
                    "createdAt": "2023-01-15T10:30:00Z", "updatedAt": "2024-01-10T14:20:00Z"
                }}),
            ),
            _ => crate::mockserver::not_found()(req),
        }
    }))
    .expect("mock server");
    let db = fixture_db();
    let mut c = creds(&mock);
    c.docs_api_key = "docs-key".into();
    let p = provider_with_token(&db, &c);
    let rt = runtime();

    let articles = rt
        .block_on(async { p.list_doc_articles("c1".into()).await })
        .expect("articles");
    assert_eq!(articles.len(), 1);
    assert_eq!(articles[0].category_id.as_deref(), Some("cat-1"));
    assert_eq!(articles[0].views, Some(12));
    assert_eq!(
        articles[0].created_at.as_deref(),
        Some("2023-01-15T10:30:00Z")
    );
    assert_eq!(
        articles[0].updated_at.as_deref(),
        Some("2024-01-10T14:20:00Z")
    );
    assert_eq!(mock.hit_count("GET", "/v1/articles/a1"), 1);

    db.with_write(|conn| {
        conn.execute(
            "INSERT INTO docs_articles (remote_id, name, status, remote_updated_at)
             VALUES ('a1', 'Guide', 'published', '2024-01-10T14:20:00Z')",
            [],
        )
        .expect("seed the mirrored article");
    });
    let unchanged = rt
        .block_on(async { p.list_doc_articles("c1".into()).await })
        .expect("articles");
    assert!(
        unchanged.is_empty(),
        "an article whose updatedAt matches the mirror is not fetched again"
    );
    assert_eq!(
        mock.hit_count("GET", "/v1/articles/a1"),
        1,
        "the unchanged article was skipped"
    );
}
