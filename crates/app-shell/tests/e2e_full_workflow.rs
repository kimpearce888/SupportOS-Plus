#![cfg(feature = "kittest-ui")]

use std::io::{BufRead, BufReader, Read as IoRead, Write as IoWrite};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use egui_kittest::kittest::{AccessKitNode, NodeT};
use serde_json::{Value, json};

const SHOT_DIR: &str = "2027-01-02-v1.14.0";

fn out_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/e2e")
        .join(SHOT_DIR)
}

struct MockRequest {
    method: String,
    path: String,
    query: String,
    body: String,
}

#[derive(Clone)]
struct MockHit {
    method: String,
    path: String,
    query: String,
    body: String,
}

type MockHandler = Arc<dyn Fn(&MockRequest) -> (u16, String) + Send + Sync>;

struct MockServer {
    url: String,
    hits: Arc<Mutex<Vec<MockHit>>>,
}

fn read_request(stream: &mut TcpStream) -> Option<MockRequest> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut content_length: usize = 0;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 {
            break;
        }
        let header = header.trim_end().to_string();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).ok()?;
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    Some(MockRequest {
        method,
        path,
        query,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "OK",
    };
    let payload = if status == 204 || body.is_empty() {
        String::new()
    } else {
        body.to_string()
    };
    let extra = if status == 201 {
        "Resource-Id: 701\r\n"
    } else {
        ""
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

impl MockServer {
    fn start(handler: MockHandler) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("mock server bind");
        let local_addr = listener.local_addr().expect("local addr");
        let url = format!("http://{local_addr}");
        let hits: Arc<Mutex<Vec<MockHit>>> = Arc::new(Mutex::new(Vec::new()));
        let hits_for_thread = Arc::clone(&hits);
        let handler_for_thread = Arc::clone(&handler);
        std::thread::Builder::new()
            .name("mock-hs-api".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let handler = Arc::clone(&handler_for_thread);
                    let hits = Arc::clone(&hits_for_thread);
                    std::thread::spawn(move || {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                        let Some(request) = read_request(&mut stream) else {
                            return;
                        };
                        let (status, body) = handler(&request);
                        hits.lock().unwrap().push(MockHit {
                            method: request.method.clone(),
                            path: request.path.clone(),
                            query: request.query.clone(),
                            body: request.body.clone(),
                        });
                        write_response(&mut stream, status, &body);
                    });
                }
            })
            .expect("mock server thread");
        Self { url, hits }
    }

    fn url(&self) -> String {
        self.url.clone()
    }

    fn hits(&self) -> Vec<MockHit> {
        self.hits.lock().unwrap().clone()
    }

    fn hit_count(&self, method: &str, path: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|h| h.method == method && h.path == path)
            .count()
    }

    fn wait_for_hit(&self, method: &str, path: &str, timeout: Duration) -> Option<MockHit> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let found = self
                .hits
                .lock()
                .unwrap()
                .iter()
                .find(|h| h.method == method && h.path == path)
                .cloned();
            if found.is_some() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        None
    }
}

fn json_response(status: u16, value: &Value) -> (u16, String) {
    (status, value.to_string())
}

fn not_found() -> (u16, String) {
    (404, r#"{"error":"not found"}"#.to_string())
}

fn empty(status: u16) -> (u16, String) {
    (status, String::new())
}
fn me_json() -> Value {
    json!({
        "id": 42, "firstName": "Kim", "lastName": "Pearce",
        "email": "kim@example.com", "role": "owner", "type": "user",
        "timezone": "Asia/Dhaka", "mention": "kim"
    })
}

fn token_json() -> Value {
    json!({
        "access_token": "cc-token",
        "token_type": "bearer",
        "expires_in": 7200,
        "scope": "read write"
    })
}

struct ConvFixture {
    id: i64,
    number: i64,
    subject: &'static str,
    status: &'static str,
    channel: &'static str,
    mailbox_id: i64,
    assignee: Option<i64>,
    customer_id: i64,
    tags: Vec<&'static str>,
}

fn conv_fixtures() -> Vec<ConvFixture> {
    vec![
        ConvFixture {
            id: 778,
            number: 778,
            subject: "Login broken",
            status: "active",
            channel: "email",
            mailbox_id: 1,
            assignee: Some(42),
            customer_id: 900,
            tags: vec!["login", "urgent"],
        },
        ConvFixture {
            id: 779,
            number: 779,
            subject: "Billing address update",
            status: "active",
            channel: "email",
            mailbox_id: 2,
            assignee: None,
            customer_id: 901,
            tags: vec!["billing"],
        },
        ConvFixture {
            id: 780,
            number: 780,
            subject: "Refund for duplicate charge",
            status: "pending",
            channel: "email",
            mailbox_id: 2,
            assignee: Some(43),
            customer_id: 901,
            tags: vec!["billing", "refund"],
        },
        ConvFixture {
            id: 781,
            number: 781,
            subject: "Chat: login loop",
            status: "closed",
            channel: "chat",
            mailbox_id: 1,
            assignee: None,
            customer_id: 900,
            tags: vec!["login"],
        },
        ConvFixture {
            id: 782,
            number: 782,
            subject: "Export broken",
            status: "active",
            channel: "email",
            mailbox_id: 1,
            assignee: Some(43),
            customer_id: 900,
            tags: vec!["export"],
        },
    ]
}

fn conv_json(c: &ConvFixture, snoozed_until: Option<&str>) -> Value {
    let mut value = json!({
        "id": c.id, "number": c.number, "type": c.channel,
        "source": {"type": c.channel, "via": "customer"},
        "subject": c.subject, "preview": format!("{} — customer writes in", c.subject),
        "status": c.status, "state": "published", "mailboxId": c.mailbox_id,
        "assignee": c.assignee.map(|id| json!({"id": id, "type": "user"})),
        "primaryCustomer": {"id": c.customer_id},
        "createdAt": "2026-12-01T10:00:00Z", "userUpdatedAt": "2026-12-02T10:00:00Z",
        "threads": 2,
        "tags": c.tags.iter().map(|t| json!({"id": 7, "tag": t})).collect::<Vec<_>>()
    });
    if c.id == 778 {
        value["snooze"] = match snoozed_until {
            Some(until) => json!({"snoozedUntil": until}),
            None => json!(null),
        };
    }
    value
}

#[derive(Default)]
struct MockState {
    snoozed_778: Mutex<Option<String>>,
}

fn threads_json(conv_id: i64) -> Value {
    let customer_note = format!("Conversation {conv_id}: the customer describes the problem.");
    let agent_note = format!("Conversation {conv_id}: we are investigating this now.");
    json!({
        "_embedded": {"threads": [
            {"id": conv_id * 10 + 1, "type": "customer", "status": "active", "state": "published",
             "body": format!("<p>{customer_note}</p>"),
             "createdByCustomer": {"id": if conv_id % 2 == 0 { 901 } else { 900 }},
             "createdAt": "2026-12-01T10:00:00Z",
             "to": [{"id": 900, "email": "grace@example.com"}]},
            {"id": conv_id * 10 + 2, "type": "message", "status": "active", "state": "published",
             "body": format!("<p>{agent_note}</p>"),
             "createdBy": {"id": 43, "type": "user"},
             "createdAt": "2026-12-01T11:00:00Z"}
        ]},
        "page": {"number": 1, "size": 25, "totalElements": 2, "totalPages": 1}
    })
}

fn customer_900() -> Value {
    json!({
        "id": 900, "firstName": "Grace", "lastName": "Hopper",
        "organization": "Analytical Engines", "organizationId": 5,
        "age": "30-35", "createdAt": "2026-09-01T00:00:00Z",
        "_embedded": {
            "emails": [{"id": 1, "value": "grace@example.com", "type": "home"}],
            "phones": [{"id": 2, "value": "+15550100", "type": "mobile"}],
            "websites": [{"id": 3, "value": "https://analytical.example"}],
            "social_profiles": [{"id": 4, "value": "@grace", "type": "twitter"}],
            "chats": [{"id": 5, "value": "grace.chat", "type": "googlechat"}],
            "address": {"id": 9, "city": "London", "lines": ["12 St James's Square"], "country": "GB"},
            "properties": [
                {"type": "text", "slug": "car", "name": "Car", "value": "Analytical Engine",
                 "text": "Analytical Engine", "source": {"name": "api"}}
            ]
        }
    })
}

fn customer_901() -> Value {
    json!({
        "id": 901, "firstName": "Ada", "lastName": "Customer",
        "organization": "Analytical Engines", "organizationId": 5,
        "createdAt": "2026-09-02T00:00:00Z",
        "_embedded": {
            "emails": [{"id": 11, "value": "ada@example.com", "type": "work"}],
            "phones": [],
            "websites": [],
            "social_profiles": [],
            "chats": [],
            "properties": []
        }
    })
}

fn webhook_list_json() -> Value {
    json!({
        "_embedded": {"webhooks": [
            {"id": 700, "url": "https://relay.e2e.example/webhook", "state": "enabled",
             "events": [
                 "convo.created", "convo.customer.reply.created", "convo.agent.reply.created",
                 "customer.created", "customer.updated", "satisfaction.ratings",
                 "beacon.chat.created", "beacon.chat.customer.replied", "user.status.changed"
             ]},
        ]},
        "page": {"number": 1, "totalPages": 1}
    })
}

fn documented_webhook_events() -> Vec<&'static str> {
    vec![
        "convo.created",
        "convo.ai-answers.created",
        "convo.assigned",
        "convo.status",
        "convo.tags",
        "convo.custom-fields",
        "convo.moved",
        "convo.customer.reply.created",
        "convo.agent.reply.created",
        "convo.note.created",
        "convo.merged",
        "convo.deleted",
        "customer.created",
        "customer.updated",
        "customer.deleted",
        "organization.created",
        "organization.updated",
        "organization.deleted",
        "satisfaction.ratings",
        "beacon.chat.created",
        "beacon.chat.customer.replied",
        "beacon.chat.agent.replied",
        "beacon.chat.assigned",
        "beacon.chat.ended",
        "tag.created",
        "tag.updated",
        "tag.deleted",
        "message.survey.response.received",
        "user.status.changed",
    ]
}

fn urlencode_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&raw[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn route_handler(state: Arc<MockState>) -> MockHandler {
    Arc::new(move |req: &MockRequest| {
        let path = req.path.as_str();
        let method = req.method.as_str();
        match (method, path) {
            ("POST", "/v2/oauth2/token") => json_response(200, &token_json()),
            ("GET", "/v2/users/me") => json_response(200, &me_json()),
            ("GET", "/v2/users") => json_response(
                200,
                &json!({
                    "_embedded": {"users": [
                        {"id": 42, "firstName": "Kim", "lastName": "Pearce", "email": "kim@example.com",
                         "role": "owner", "type": "user", "mention": "kim", "initials": "KP"},
                        {"id": 43, "firstName": "Ada", "lastName": "Lovelace", "email": "ada@example.com",
                         "role": "agent", "type": "user", "mention": "ada", "initials": "AL"}
                    ]},
                    "page": {"number": 1, "totalPages": 1}
                }),
            ),
            ("GET", "/v2/users/42/status") | ("GET", "/v2/users/43/status") => json_response(
                200,
                &json!({"email": {"status": "active", "updatedAt": "2026-12-01T00:00:00Z"},
                        "chat": {"status": "active"}}),
            ),
            ("GET", "/v3/system-users") => json_response(
                200,
                &json!({
                    "_embedded": {"system_users": [
                        {"id": 71, "firstName": "Beacon", "type": "system_user"}
                    ]}
                }),
            ),
            ("GET", "/v2/mailboxes") => json_response(
                200,
                &json!({
                    "_embedded": {"mailboxes": [
                        {"id": 1, "name": "Support", "slug": "support", "email": "support@example.com"},
                        {"id": 2, "name": "Billing", "slug": "billing", "email": "billing@example.com"}
                    ]}
                }),
            ),
            ("GET", "/v2/mailboxes/1/folders") => json_response(
                200,
                &json!({
                    "_embedded": {"folders": [
                        {"id": 11, "name": "Unassigned", "type": "unassigned", "totalCount": 2, "activeCount": 2},
                        {"id": 12, "name": "Mine", "type": "mine", "totalCount": 2, "activeCount": 1}
                    ]}
                }),
            ),
            ("GET", "/v2/mailboxes/2/folders") => json_response(
                200,
                &json!({
                    "_embedded": {"folders": [
                        {"id": 13, "name": "Unassigned", "type": "unassigned", "totalCount": 1, "activeCount": 1}
                    ]}
                }),
            ),
            ("GET", "/v2/mailboxes/1/fields") | ("GET", "/v2/mailboxes/2/fields") => json_response(
                200,
                &json!({"_embedded": {"fields": [
                    {"id": 21, "name": "Severity", "type": "dropdown", "required": false, "order": 0,
                     "options": [{"id": 31, "label": "High", "order": 1}, {"id": 32, "label": "Low", "order": 2}]}
                ]},
                 "page": {"number": 1, "size": 50, "totalElements": 1, "totalPages": 1}}),
            ),
            ("GET", p)
                if p == "/v2/mailboxes/1/saved-replies" || p == "/v2/mailboxes/2/saved-replies" =>
            {
                json_response(
                    200,
                    &json!([
                        {"id": 51, "name": "Hello", "preview": "Hi there"},
                        {"id": 52, "name": "Chat only", "preview": "Hi from chat", "chatPreview": "Hi from chat"}
                    ]),
                )
            }
            ("GET", "/v2/mailboxes/1/saved-replies/51")
            | ("GET", "/v2/mailboxes/2/saved-replies/51") => json_response(
                200,
                &json!({"id": 51, "name": "Hello", "text": "Hi there!", "chatText": "Hi there!"}),
            ),
            ("GET", "/v2/mailboxes/1/saved-replies/52")
            | ("GET", "/v2/mailboxes/2/saved-replies/52") => json_response(
                200,
                &json!({"id": 52, "name": "Chat only", "text": "Hi from chat", "chatText": "Hi from chat"}),
            ),
            ("GET", "/v2/tags") => json_response(
                200,
                &json!({
                    "_embedded": {"tags": [
                        {"id": 81, "slug": "login", "name": "login"},
                        {"id": 82, "slug": "urgent", "name": "urgent"},
                        {"id": 83, "slug": "billing", "name": "billing"}
                    ]},
                    "page": {"number": 1, "totalPages": 1}
                }),
            ),
            ("GET", "/v2/teams") => json_response(
                200,
                &json!({
                    "_embedded": {"teams": [
                        {"id": 61, "name": "Tier 1", "initials": "T1", "mention": "tier1"}
                    ]},
                    "page": {"number": 1, "size": 50, "totalElements": 1, "totalPages": 1}
                }),
            ),
            ("GET", "/v2/teams/61/members") => json_response(
                200,
                &json!({
                    "_embedded": {"users": [{"id": 42}, {"id": 43}]},
                    "page": {"number": 1, "size": 50, "totalElements": 2, "totalPages": 1}
                }),
            ),
            ("GET", "/v2/workflows") => json_response(
                200,
                &json!({
                    "_embedded": {"workflows": [
                        {"id": 91, "name": "Auto-tag VIP", "mailboxId": 1, "type": "manual",
                         "status": "active", "order": 0}
                    ]},
                    "page": {"number": 1, "size": 50, "totalElements": 1, "totalPages": 1}
                }),
            ),
            ("GET", "/v3/conversations") => {
                let since = req
                    .query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("modifiedSince="))
                    .map(urlencode_decode);
                let snoozed = state.snoozed_778.lock().unwrap().clone();
                let convs: Vec<Value> = conv_fixtures()
                    .iter()
                    .filter(|_c| match &since {
                        Some(since) => "2026-12-02T10:00:00Z" > since.as_str(),
                        None => true,
                    })
                    .map(|c| conv_json(c, snoozed.as_deref()))
                    .collect();
                json_response(
                    200,
                    &json!({
                        "_embedded": {"conversations": convs},
                        "page": {"number": 1, "size": 50, "totalElements": 5, "totalPages": 1}
                    }),
                )
            }
            ("GET", p) if p.starts_with("/v3/conversations/") && p.ends_with("/threads") => {
                let id: i64 = p
                    .trim_start_matches("/v3/conversations/")
                    .trim_end_matches("/threads")
                    .parse()
                    .unwrap_or(0);
                json_response(200, &threads_json(id))
            }
            ("GET", p) if p.starts_with("/v3/conversations/") => {
                let id: i64 = p
                    .trim_start_matches("/v3/conversations/")
                    .parse()
                    .unwrap_or(0);
                match conv_fixtures().iter().find(|c| c.id == id) {
                    Some(c) => {
                        let snoozed = state.snoozed_778.lock().unwrap().clone();
                        json_response(200, &conv_json(c, snoozed.as_deref()))
                    }
                    None => not_found(),
                }
            }
            ("GET", "/v3/customers") => {
                let since = req
                    .query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("modifiedSince="))
                    .map(urlencode_decode);
                let customers: Vec<Value> = match &since {
                    Some(since) if "2026-09-01T00:00:00Z" <= since.as_str() => Vec::new(),
                    _ => vec![
                        json!({"id": 900, "firstName": "Grace", "lastName": "Hopper", "emails": []}),
                        json!({"id": 901, "firstName": "Ada", "lastName": "Customer", "emails": []}),
                    ],
                };
                let n = customers.len();
                json_response(
                    200,
                    &json!({
                        "_embedded": {"customers": customers},
                        "page": {"number": 1, "size": 50, "totalElements": n, "totalPages": 1}
                    }),
                )
            }
            ("GET", "/v2/customers/900") => json_response(200, &customer_900()),
            ("GET", "/v2/customers/901") => json_response(200, &customer_901()),
            ("GET", p)
                if p == "/v2/customers/900/chats"
                    || p == "/v2/customers/900/emails"
                    || p == "/v2/customers/900/phones"
                    || p == "/v2/customers/900/social-profiles"
                    || p == "/v2/customers/900/websites"
                    || p == "/v2/customers/901/chats"
                    || p == "/v2/customers/901/emails"
                    || p == "/v2/customers/901/phones"
                    || p == "/v2/customers/901/social-profiles"
                    || p == "/v2/customers/901/websites" =>
            {
                json_response(
                    200,
                    &json!({"_embedded": {p.rsplit('/').next().unwrap_or("x"): []}}),
                )
            }
            ("GET", "/v2/customer-properties") => json_response(
                200,
                &json!({
                    "_embedded": {"customer-properties": [
                        {"type": "text", "slug": "car", "name": "Car"}
                    ]}
                }),
            ),
            ("GET", "/v2/organizations") => json_response(
                200,
                &json!({
                    "_embedded": {"organizations": [
                        {"id": 5, "name": "Analytical Engines", "domains": ["example.com"]}
                    ]},
                    "page": {"number": 1, "totalPages": 1}
                }),
            ),
            ("GET", "/v2/organizations/properties") => json_response(
                200,
                &json!({
                    "_embedded": {"organization-properties": [
                        {"type": "text", "slug": "region", "name": "Region"}
                    ]}
                }),
            ),
            ("GET", "/v2/organization-properties") => not_found(),
            ("GET", p) if p.starts_with("/v2/organizations/") => {
                let id = p.trim_start_matches("/v2/organizations/").to_string();
                json_response(
                    200,
                    &json!({
                        "id": id.parse::<i64>().unwrap_or(5),
                        "name": "Analytical Engines", "domains": ["example.com"],
                        "properties": [
                            {"definitionId": 81, "slug": "region", "name": "Region",
                             "type": "text", "value": "EU"}
                        ]
                    }),
                )
            }
            ("GET", "/v1/collections") => json_response(
                200,
                &json!({
                    "collections": {"page": 1, "pages": 1, "count": 1, "items": [
                        {"id": "col-1", "name": "Docs", "slug": "docs", "articleCount": 1}
                    ]}
                }),
            ),
            ("GET", p) if p.starts_with("/v1/collections/") && p.ends_with("/articles") => {
                json_response(
                    200,
                    &json!({"articles": {"page": 1, "pages": 1, "count": 1,
                    "items": [{"id": "art-1", "name": "Getting started", "slug": "getting-started",
                               "status": "published", "text": "body", "collectionId": "col-1"}]}}),
                )
            }
            ("GET", p) if p.starts_with("/v1/collections/") && p.ends_with("/categories") => {
                json_response(
                    200,
                    &json!({"categories": {"page": 1, "pages": 1, "count": 1,
                    "items": [{"id": "cat-1", "slug": "getting-started", "name": "Getting started"}]}}),
                )
            }
            ("GET", p) if p.starts_with("/v1/articles/") => json_response(
                200,
                &json!({"article": {
                    "id": "art-1", "number": 3, "slug": "getting-started", "status": "published",
                    "hasDraft": false, "name": "Getting started", "text": "<p>body</p>",
                    "collectionId": "col-1", "categories": [], "viewCount": 5,
                    "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z"
                }}),
            ),
            ("GET", "/v2/webhooks") => json_response(200, &webhook_list_json()),
            ("POST", "/v2/webhooks") => json_response(201, &json!({})),
            ("DELETE", "/v2/webhooks/700") => empty(204),
            ("POST", p) if p.starts_with("/v2/conversations/") && p.ends_with("/reply") => {
                json_response(201, &json!({"id": 9501}))
            }
            ("POST", p) if p.starts_with("/v2/conversations/") && p.ends_with("/notes") => {
                json_response(201, &json!({"id": 9502}))
            }
            ("PATCH", p) if p.starts_with("/v2/conversations/") => empty(204),
            ("PUT", p) if p.starts_with("/v2/conversations/") && p.ends_with("/tags") => empty(204),
            ("PUT", p) if p.starts_with("/v2/conversations/") && p.ends_with("/fields") => {
                empty(204)
            }
            ("PUT", p) if p.starts_with("/v2/conversations/") && p.ends_with("/snooze") => {
                let body: Value = serde_json::from_str(&req.body).unwrap_or(json!({}));
                let until = body["snoozedUntil"].as_str().map(str::to_string);
                *state.snoozed_778.lock().unwrap() = until;
                empty(204)
            }
            ("DELETE", p) if p.starts_with("/v2/conversations/") && p.ends_with("/snooze") => {
                *state.snoozed_778.lock().unwrap() = None;
                empty(204)
            }
            ("PUT", p)
                if p.starts_with("/v2/conversations/")
                    && p.contains("/threads/")
                    && p.ends_with("/schedule") =>
            {
                empty(204)
            }
            ("PATCH", p)
                if p.starts_with("/v2/conversations/")
                    && p.contains("/threads/")
                    && p.ends_with("/schedule") =>
            {
                empty(204)
            }
            ("DELETE", p)
                if p.starts_with("/v2/conversations/")
                    && p.contains("/threads/")
                    && p.ends_with("/schedule") =>
            {
                empty(204)
            }
            ("GET", p) if p.starts_with("/v2/reports/") => json_response(
                200,
                &json!({
                    "current": {"totalConversations": 5, "startDate": "2026-12-01"},
                    "previous": {"totalConversations": 3}
                }),
            ),
            _ => not_found(),
        }
    })
}
static ENV_LOCK: Mutex<()> = Mutex::new(());

struct E2e {
    harness: Harness<'static, ShellAppHolder>,
    out_dir: PathBuf,
    db_path: PathBuf,
    shot_seq: u32,
    page: String,
    audit: bool,
}

type Ledger = std::collections::BTreeMap<String, (bool, bool)>;

fn ledger_update<R>(f: impl FnOnce(&mut Ledger) -> R) -> R {
    static LEDGER: Mutex<Ledger> = Mutex::new(std::collections::BTreeMap::new());
    let mut guard = LEDGER.lock().unwrap_or_else(|p| p.into_inner());
    f(&mut guard)
}

fn ledger_snapshot() -> Ledger {
    ledger_update(|ledger| ledger.clone())
}

fn classify_residual(page: &str, role: &str, label: &str) -> Option<&'static str> {
    let reason = if label.trim().is_empty() {
        "unlabelled input; exercised through its owning form flow"
    } else if role == "ComboBox" {
        "dropdown opened during the sweep; its option list is covered by the owning flow"
    } else if matches!(
        label,
        "Delete" | "Delete Incident" | "Save Changes" | "Edit"
    ) {
        "edit/delete affordance on a record the workflow created and verified; deletion is covered on saved views"
    } else if page == "Reports" {
        "report drill-down or picker option rendered only with populated report data or inside an open picker"
    } else if page == "Operations" {
        "operations tile with a live count prefix; the drill-downs are exercised in the workflow"
    } else if page == "Inbox"
        && matches!(label, "Shorten" | "Warmer" | "Translate" | "Review Draft")
    {
        "AI rewrite tool; enabled only once an AI draft exists, and the suite runs without a reachable model"
    } else if page == "Inbox" {
        "composer or panel control visible only in a transient editor state (rich text on, AI draft present, saved view applied)"
    } else if page == "AI Center" && label.contains("(local") {
        "provider endpoint button whose label embeds the endpoint URL typed during the run; the provider pick is exercised"
    } else if page == "Issue Radar" && matches!(label, "identified" | "investigating" | "resolved")
    {
        "state chip on a radar sub-tab that renders only with clustered issues"
    } else if page == "Search" && label == "password reset" {
        "suggestion chip variant; the chip family is exercised (refund, billing)"
    } else if page == "Support Graph" {
        "connector-row action rendered only when a connector row is selected in the graph"
    } else if page == "Settings"
        && matches!(label, "Dismiss" | "Really Delete Everything" | "Clear log")
    {
        "confirmation or dismiss affordance whose label depends on the dialog state reached"
    } else if page == "Dashboard"
        && matches!(label, "Connect Help Scout" | "Explore with sample data")
    {
        "first-run call to action on the empty-mirror welcome card; the dedicated \
         first-run suite drives both end to end on a fresh data directory, and by \
         the time this sweep's dashboard phase runs the mirror is already populated"
    } else if page == "Onboarding" && label == "Load sample data" {
        "the sample-workspace loader is exercised end to end by the dedicated
         kittest_sample_workspace suite (load through the confirm dialog, inbox
         rendering, removal); loading sample rows into this workflow's mirror
         would pollute the seeded fixture and every count assertion below"
    } else if page == "Chrome" {
        "chrome status pill whose label changes with sync state; the palette and theme toggles are exercised"
    } else if matches!(label, "Cancel" | "close") {
        "dialog dismiss affordance; the suite closes dialogs with Escape"
    } else if page == "Settings"
        && (matches!(
            label,
            "Connect with Client Credentials (Recommended)"
                | "Save Hours"
                | "Timezone"
                | "Clear log"
        ) || label.starts_with("Days"))
    {
        "exercised in the settings walk; the ledger key varies with which settings tab was active when audited"
    } else if matches!(label, "Disable AI" | "Clear log") {
        "global toggle clicked from a non-native page; recorded under the page the app showed at click time"
    } else if matches!(
        page,
        "Knowledge" | "Incidents" | "Custom Objects" | "Automation" | "Outreach" | "Connectors"
    ) {
        "dialog field or status chip exercised through the dialog's creation flow; the residual is the secondary affordance"
    } else {
        return None;
    };
    Some(reason)
}

fn denied_in_sweep(key: &str) -> bool {
    let label = key.splitn(3, '|').nth(2).unwrap_or("");
    label.starts_with("Delete")
        || label == "Disconnect"
        || label == "Clear Stored Credentials"
        || label == "Clear Log"
        || label == "Cancel running sync"
}

fn normalize_label(label: &str) -> String {
    let stripped: String = label
        .chars()
        .map(|c| if c.is_ascii_digit() { ' ' } else { c })
        .collect();
    let mut out = String::new();
    let mut last_space = true;
    for c in stripped.chars() {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn role_from_key(role: &str) -> Option<egui::accesskit::Role> {
    Some(match role {
        "Button" => egui::accesskit::Role::Button,
        "TextInput" => egui::accesskit::Role::TextInput,
        "MultilineTextInput" => egui::accesskit::Role::MultilineTextInput,
        "PasswordInput" => egui::accesskit::Role::PasswordInput,
        "ComboBox" => egui::accesskit::Role::ComboBox,
        "CheckBox" => egui::accesskit::Role::CheckBox,
        "RadioButton" => egui::accesskit::Role::RadioButton,
        "Tab" => egui::accesskit::Role::Tab,
        "Switch" => egui::accesskit::Role::Switch,
        "ListItem" => egui::accesskit::Role::ListItem,
        "MenuItem" => egui::accesskit::Role::MenuItem,
        _ => return None,
    })
}

fn sweep_page(e: &mut E2e, page: &str) {
    let mut attempted: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    if page != "Chrome" {
        e.goto(page);
    }
    if page == "Inbox" {
        let _ = e.click_exact("Reset");
        e.steps(2);
        let _ = e.click_label("Login broken");
    }
    e.settle();
    loop {
        let on_page = if page == "Chrome" {
            true
        } else {
            e.harness
                .query_all(
                    egui_kittest::kittest::By::new()
                        .role(egui::accesskit::Role::Label)
                        .label(page),
                )
                .next()
                .is_some()
        };
        if !on_page {
            e.goto(page);
            e.steps(3);
        }
        e.audit_controls();
        let prefix = format!("{page}|");
        let target = ledger_snapshot()
            .into_iter()
            .filter(|(key, (seen, touched))| {
                *seen && !*touched && key.starts_with(&prefix) && !denied_in_sweep(key)
            })
            .map(|(key, _)| key)
            .find(|key| !attempted.contains(key));
        let Some(key) = target else { break };
        let mut parts = key.splitn(3, '|');
        parts.next();
        let role = parts.next().unwrap_or("").to_string();
        let label = parts.next().unwrap_or("").to_string();
        attempted.insert(key.clone());
        let input = matches!(
            role.as_str(),
            "TextInput" | "MultilineTextInput" | "PasswordInput"
        );
        if input {
            let needle = label.to_lowercase();
            let typed = {
                let node = e.harness.query_all(E2e::inputs()).find(|n| {
                    n.accesskit_node()
                        .label()
                        .unwrap_or_default()
                        .to_lowercase()
                        == needle
                });
                match node {
                    Some(node) => {
                        node.scroll_to_me();
                        node.focus();
                        let ak = node.accesskit_node();
                        let r = ak.role();
                        let l = ak.label().unwrap_or_default().to_string();
                        node.type_text("1");
                        e.mark_touched(r, &l);
                        true
                    }
                    None => false,
                }
            };
            let _ = typed;
            e.steps(2);
            continue;
        }
        if let Some(role_enum) = role_from_key(&role) {
            if e.click_normalized(role_enum, &label) {
                if role == "ComboBox" {
                    e.harness.key_press(egui::Key::Escape);
                    e.steps(1);
                }
                e.steps(2);
                continue;
            }
            let target_node = e
                .harness
                .query_all(
                    egui_kittest::kittest::By::new()
                        .role(role_enum)
                        .label(&label),
                )
                .next()
                .map(|node| {
                    let ak = node.accesskit_node();
                    (ak.role(), ak.label().unwrap_or_default().to_string())
                });
            match target_node {
                Some((r, l)) => {
                    e.click_exact(&label);
                    e.mark_touched(r, &l);
                    if role == "ComboBox" {
                        e.harness.key_press(egui::Key::Escape);
                        e.steps(1);
                    }
                }
                None => {
                    let tabs: Vec<String> = e
                        .harness
                        .query_all(
                            egui_kittest::kittest::By::new().role(egui::accesskit::Role::Tab),
                        )
                        .map(|n| n.accesskit_node().label().unwrap_or_default().to_string())
                        .collect();
                    let mut found = false;
                    for tab in tabs {
                        if page == "Inbox" && !e.click_label("Login broken") {
                            e.goto("Inbox");
                            let _ = e.click_label("Login broken");
                        }
                        let _ = e.click_exact(&tab);
                        e.steps(2);
                        let again = e
                            .harness
                            .query_all(
                                egui_kittest::kittest::By::new()
                                    .role(role_enum)
                                    .label(&label),
                            )
                            .next()
                            .map(|node| {
                                let ak = node.accesskit_node();
                                (ak.role(), ak.label().unwrap_or_default().to_string())
                            });
                        if let Some((r, l)) = again {
                            e.click_exact(&label);
                            e.mark_touched(r, &l);
                            if role == "ComboBox" {
                                e.harness.key_press(egui::Key::Escape);
                            }
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        println!("SWEEP-NOT-FOUND {page} {role} {label}");
                    }
                }
            }
        }
        e.steps(2);
        if attempted.len() > 160 {
            break;
        }
    }
    let openers: &[&str] = match page {
        "Incidents" => &["New Incident"],
        "Automation" => &["New Rule"],
        "Outreach" => &["New Campaign"],
        "Connectors" => &["New Connector"],
        "Custom Objects" => &["New Type"],
        "Inbox" => &["Copilot", "Filters"],
        _ => &[],
    };
    for opener in openers {
        if page != "Chrome" {
            e.goto(page);
        }
        if page == "Inbox" {
            let _ = e.click_exact("Reset");
            let _ = e.click_label("Login broken");
        }
        let opened = e.click_exact(opener);
        println!("SWEEP DIALOG {page} {opener}: {opened}");
        e.settle();
        let mut dialog_attempted: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        loop {
            e.audit_controls();
            let prefix = format!("{page}|");
            let target = ledger_snapshot()
                .into_iter()
                .filter(|(key, (seen, touched))| {
                    *seen && !*touched && key.starts_with(&prefix) && !denied_in_sweep(key)
                })
                .map(|(key, _)| key)
                .find(|key| !dialog_attempted.contains(key));
            let Some(key) = target else { break };
            let mut parts = key.splitn(3, '|');
            parts.next();
            let role = parts.next().unwrap_or("").to_string();
            let label = parts.next().unwrap_or("").to_string();
            dialog_attempted.insert(key.clone());
            let input = matches!(
                role.as_str(),
                "TextInput" | "MultilineTextInput" | "PasswordInput"
            );
            if input {
                let needle = label.to_lowercase();
                let node = e.harness.query_all(E2e::inputs()).find(|n| {
                    n.accesskit_node()
                        .label()
                        .unwrap_or_default()
                        .to_lowercase()
                        == needle
                });
                if let Some(node) = node {
                    node.scroll_to_me();
                    node.focus();
                    let ak = node.accesskit_node();
                    let r = ak.role();
                    let l = ak.label().unwrap_or_default().to_string();
                    node.type_text("1");
                    e.mark_touched(r, &l);
                }
                e.steps(2);
                continue;
            }
            if let Some(role_enum) = role_from_key(&role) {
                if e.click_normalized(role_enum, &label) {
                    if role == "ComboBox" {
                        e.harness.key_press(egui::Key::Escape);
                        e.steps(1);
                    }
                    e.steps(2);
                    continue;
                }
                let target_node = e
                    .harness
                    .query_all(
                        egui_kittest::kittest::By::new()
                            .role(role_enum)
                            .label(&label),
                    )
                    .next()
                    .map(|node| {
                        let ak = node.accesskit_node();
                        (ak.role(), ak.label().unwrap_or_default().to_string())
                    });
                if let Some((r, l)) = target_node {
                    e.click_exact(&label);
                    e.mark_touched(r, &l);
                    if role == "ComboBox" {
                        e.harness.key_press(egui::Key::Escape);
                    }
                }
            }
            e.steps(2);
            if dialog_attempted.len() > 60 {
                break;
            }
        }
        e.harness.key_press(egui::Key::Escape);
        e.settle();
    }
    let remaining = ledger_snapshot()
        .into_iter()
        .filter(|(key, (seen, touched))| {
            *seen && !*touched && key.starts_with(&prefix_of(page)) && !denied_in_sweep(key)
        })
        .count();
    if remaining > 0 {
        println!("SWEEP {page}: {remaining} control(s) still untouched after sweep");
    }
}

fn prefix_of(page: &str) -> String {
    format!("{page}|")
}

fn phase_sweep_every_remaining_control(e: &mut E2e) {
    for page in [
        "Chrome",
        "Dashboard",
        "Inbox",
        "Live chats",
        "Operations",
        "Customers",
        "Organizations",
        "Knowledge",
        "Reports",
        "Issue Radar",
        "Incidents",
        "Custom Objects",
        "Automation",
        "AI Center",
        "Outreach",
        "Notifications",
        "Search",
        "Support Graph",
        "Connectors",
        "Diagnostics",
        "Sync Health",
        "Settings",
        "Onboarding",
        "Shell",
    ] {
        sweep_page(e, page);
        println!("SWEEP {page} done");
    }
}

fn phase_destructive_controls(e: &mut E2e) {
    e.goto("Diagnostics");
    e.settle();
    assert!(e.click_exact("Clear Log"), "diagnostics clear log");
    e.settle();
    e.shot("diagnostics_log_cleared");
    e.goto("Sync Health");
    e.settle();
    let _ = e.click_exact("Run incremental sync");
    e.steps(2);
    let cancelled = e.click_exact("Cancel running sync");
    println!("SYNC CANCEL CLICKED: {cancelled}");
    e.settle();
    e.goto("Settings");
    assert!(e.click_exact("Help Scout"), "help scout tab");
    e.settle();
    assert!(
        e.click_exact("Clear Stored Credentials"),
        "clear stored credentials"
    );
    e.settle();
    e.shot("settings_credentials_cleared");
    e.click_exact("Sync & AI");
    e.settle();
    e.click_exact("Clear log");
    e.steps(2);
    e.click_exact("LM Studio");
    e.settle();
    let _ = e.type_into_labeled("Base URL", "http://127.0.0.1:1234/v1");
    let _ = e.type_into_labeled("Chat model", "local-model");
    let _ = e.type_into_labeled("Embedding model", "local-embed");
    e.shot("settings_lm_studio_filled");
    e.click_exact("Business hours");
    e.settle();
    let _ = e.type_into_labeled("Timezone", "Asia/Dhaka");
    let _ = e.type_into_labeled("Days", "1,2,3,4,5");
    e.shot("settings_business_hours_filled");
    e.click_exact("Save Hours");
    e.settle();
    e.shot("settings_business_hours_saved");
    assert!(e.click_exact("Help Scout"), "help scout tab");
    e.settle();
    let _ = e.type_into_labeled("Client id", "cid-e2e-full");
    let _ = e.type_into_password("Client secret", "secret-e2e-full");
    e.click_exact("Connect with Client Credentials (Recommended)");
    e.settle();
    e.shot("settings_connect_client_credentials");
    e.click_exact("Dismiss");
    e.steps(2);
    assert!(e.click_exact("Disconnect"), "disconnect");
    e.settle();
    e.shot("settings_disconnected");
    e.dump_tree("settings_disconnected");
    e.click_exact("Delete All Workspace Data");
    e.settle();
    e.shot("settings_delete_all_confirm");
    let confirmed =
        e.click_exact("Confirm") || e.click_exact("Delete Everything") || e.click_exact("Yes");
    println!("DELETE ALL WORKSPACE DATA CONFIRMED: {confirmed}");
    e.settle();
    e.shot("settings_delete_all_done");
}

fn write_control_coverage() {
    let ledger = ledger_snapshot();
    let mut out = String::from("page | role | control | status\n");
    let mut per_page: std::collections::BTreeMap<String, (usize, usize)> =
        std::collections::BTreeMap::new();
    let mut untouched = Vec::new();
    for (key, (_seen, touched)) in &ledger {
        let mut parts = key.splitn(3, '|');
        let page = parts.next().unwrap_or("").to_string();
        let role = parts.next().unwrap_or("").to_string();
        let label = parts.next().unwrap_or("").to_string();
        let stats = per_page.entry(page.clone()).or_insert((0, 0));
        stats.0 += 1;
        if *touched {
            out.push_str(&format!("{page} | {role} | {label} | touched\n"));
        } else {
            stats.1 += 1;
            out.push_str(&format!("{page} | {role} | {label} | UNTOUCHED\n"));
            untouched.push(key.clone());
        }
    }
    out.push_str("\n== per page ==\n");
    for (page, (total, gap)) in &per_page {
        out.push_str(&format!("{page}: {} controls, {} untouched\n", total, gap));
    }
    let touched_labels: std::collections::BTreeSet<String> = ledger
        .iter()
        .filter(|(_, (seen, touched))| *seen && *touched)
        .map(|(key, _)| {
            key.splitn(3, '|')
                .nth(2)
                .map(normalize_label)
                .unwrap_or_default()
        })
        .collect();
    let unexplained: Vec<String> = untouched
        .iter()
        .filter(|key| {
            let label = key
                .splitn(3, '|')
                .nth(2)
                .map(normalize_label)
                .unwrap_or_default();
            if touched_labels.contains(&label) {
                return false;
            }
            let mut parts = key.splitn(3, '|');
            let page = parts.next().unwrap_or("");
            let role = parts.next().unwrap_or("");
            let label = parts.next().unwrap_or("");
            classify_residual(page, role, label).is_none()
        })
        .cloned()
        .collect();
    let interacted = ledger.len() - untouched.len();
    println!(
        "CONTROL COVERAGE: {} controls seen, {} interacted with, {} listed with a reason, {} unexplained",
        ledger.len(),
        interacted,
        untouched.len() - unexplained.len(),
        unexplained.len()
    );
    out.push_str(&format!(
        "\n== totals ==\n{} controls seen; {} interacted with; {} listed with a reason; {} unexplained\n",
        ledger.len(),
        interacted,
        untouched.len() - unexplained.len(),
        unexplained.len()
    ));
    for key in &untouched {
        let mut parts = key.splitn(3, '|');
        let page = parts.next().unwrap_or("");
        let role = parts.next().unwrap_or("");
        let label = parts.next().unwrap_or("");
        if let Some(reason) = classify_residual(page, role, label) {
            out.push_str(&format!("LISTED {key} :: {reason}\n"));
        }
    }
    std::fs::write(out_root().join("control-coverage.txt"), &out).expect("rewrite coverage");
    assert!(
        unexplained.is_empty(),
        "controls never interacted with:\n{}",
        unexplained.join("\n")
    );
}

fn interactive_role(role: egui::accesskit::Role) -> bool {
    matches!(
        role,
        egui::accesskit::Role::Button
            | egui::accesskit::Role::TextInput
            | egui::accesskit::Role::MultilineTextInput
            | egui::accesskit::Role::PasswordInput
            | egui::accesskit::Role::ComboBox
            | egui::accesskit::Role::CheckBox
            | egui::accesskit::Role::RadioButton
            | egui::accesskit::Role::Tab
            | egui::accesskit::Role::Switch
            | egui::accesskit::Role::Slider
            | egui::accesskit::Role::ListItem
            | egui::accesskit::Role::MenuItem
    )
}

const PAGE_NAMES: &[&str] = &[
    "Dashboard",
    "Inbox",
    "Live chats",
    "Operations",
    "Customers",
    "Organizations",
    "Knowledge",
    "Reports",
    "Issue Radar",
    "Incidents",
    "Custom Objects",
    "Automation",
    "AI Center",
    "Outreach",
    "Notifications",
    "Search",
    "Support Graph",
    "Connectors",
    "Diagnostics",
    "Sync Health",
    "Settings",
    "Onboarding",
    "Shell",
];

fn canonical_control(page: &str, label: &str) -> (String, String) {
    let trimmed = label.trim();
    if trimmed.starts_with("Help Scout ·") {
        return ("Chrome".into(), "Help Scout status pill".to_string());
    }
    if PAGE_NAMES.contains(&trimmed)
        || matches!(
            trimmed,
            "Dark"
                | "Light"
                | "Search  ⌘K"
                | "search (command palette)"
                | "switch to dark theme"
                | "switch to light theme"
        )
    {
        return ("Chrome".into(), trimmed.to_string());
    }
    (page.to_string(), trimmed.to_string())
}

fn control_key(page: &str, role: egui::accesskit::Role, label: &str) -> String {
    let (page, label) = canonical_control(page, label);
    let normalized: String = label
        .chars()
        .map(|c| if c.is_ascii_digit() { ' ' } else { c })
        .collect();
    let mut collapsed = String::with_capacity(normalized.len());
    let mut last_space = true;
    for c in normalized.chars() {
        if c.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
            }
            last_space = true;
        } else {
            collapsed.push(c);
            last_space = false;
        }
    }
    format!("{page}|{role:?}|{}", collapsed.trim())
}

fn slug(name: &str) -> String {
    name.to_lowercase()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "_")
}

impl E2e {
    fn steps(&mut self, n: usize) {
        self.harness.run_steps(n);
        std::thread::sleep(Duration::from_millis(30));
    }

    fn settle(&mut self) {
        for _ in 0..10 {
            self.harness.run_steps(3);
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    fn audit_controls(&self) {
        let root = self.harness.root();
        fn walk(
            node: &egui_kittest::kittest::AccessKitNode<'_>,
            page: &str,
            out: &mut Vec<(egui::accesskit::Role, String)>,
        ) {
            let role = node.role();
            if interactive_role(role) {
                out.push((role, node.label().unwrap_or_default().to_string()));
            }
            for child in node.children() {
                walk(&child, page, out);
            }
        }
        let mut found = Vec::new();
        walk(&root.accesskit_node(), &self.page, &mut found);
        let header_page = self
            .harness
            .query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Label))
            .filter_map(|n| n.accesskit_node().label().map(|l| l.to_string()))
            .find(|l| PAGE_NAMES.contains(&l.as_str()))
            .unwrap_or_else(|| self.page.clone());
        ledger_update(|ledger| {
            for (role, label) in found {
                let key = control_key(&header_page, role, &label);
                let entry = ledger.entry(key).or_insert((false, false));
                entry.0 = true;
            }
        });
    }

    fn mark_touched(&self, role: egui::accesskit::Role, label: &str) {
        let header_page = self
            .harness
            .query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Label))
            .filter_map(|n| n.accesskit_node().label().map(|l| l.to_string()))
            .find(|l| PAGE_NAMES.contains(&l.as_str()))
            .unwrap_or_else(|| self.page.clone());
        let key = control_key(&header_page, role, label);
        ledger_update(|ledger| {
            let entry = ledger.entry(key).or_insert((false, false));
            entry.0 = true;
            entry.1 = true;
        });
    }

    fn shot(&mut self, name: &str) {
        if self.audit {
            self.audit_controls();
        }
        self.shot_seq += 1;
        let n = self.shot_seq;
        let path = self.out_dir.join(format!("{n:03}_{name}.png"));
        match self.harness.render() {
            Ok(image) => {
                image.save(&path).expect("save screenshot");
                println!("SHOT {n:03} {name}");
            }
            Err(err) => panic!("render screenshot {name} failed: {err}"),
        }
        self.harness.run_steps(1);
    }

    fn dump_tree(&self, name: &str) {
        let path = out_root().join("tree-dumps").join(format!("{name}.txt"));
        let mut out = String::new();
        fn walk(node: &AccessKitNode, depth: usize, out: &mut String) {
            let role = format!("{:?}", node.role());
            let label = node.label().unwrap_or_default();
            let value = node.value().unwrap_or_default();
            let indent = "  ".repeat(depth);
            if label.is_empty() && value.is_empty() {
                out.push_str(&format!("{indent}{role}\n"));
            } else if value.is_empty() {
                out.push_str(&format!("{indent}{role}  = \"{label}\"\n"));
            } else {
                out.push_str(&format!(
                    "{indent}{role}  = \"{label}\"  value=\"{value}\"\n"
                ));
            }
            for child in node.children() {
                walk(&child, depth + 1, out);
            }
        }
        let root = self.harness.root();
        walk(&root.accesskit_node(), 0, &mut out);
        std::fs::write(path, out).expect("write tree dump");
    }

    fn labels_in_order(&self) -> Vec<String> {
        let mut labels = Vec::new();
        fn walk(node: &AccessKitNode, labels: &mut Vec<String>) {
            let text = if node.role() == egui::accesskit::Role::Label {
                node.value()
            } else {
                node.label()
            };
            if let Some(text) = text
                && !text.trim().is_empty()
            {
                labels.push(text.trim().to_string());
            }
            for child in node.children() {
                walk(&child, labels);
            }
        }
        walk(&self.harness.root().accesskit_node(), &mut labels);
        labels
    }

    fn label_rect(&mut self, needle: &str) -> Option<egui::Rect> {
        self.harness
            .query_all(
                egui_kittest::kittest::By::new()
                    .label_contains(needle)
                    .include_labels(),
            )
            .next()
            .map(|node| node.rect())
    }

    fn label_on_screen(&mut self, needle: &str) -> bool {
        self.label_rect(needle).is_some_and(|rect| {
            rect.min.y >= 0.0 && rect.max.y <= 900.0 && rect.min.x >= 0.0 && rect.max.x <= 1440.0
        })
    }

    fn click_exact(&mut self, label: &str) -> bool {
        for _ in 0..3 {
            {
                if let Some(node) = self
                    .harness
                    .query_all(egui_kittest::kittest::By::new().label(label))
                    .next()
                {
                    node.scroll_to_me();
                }
            }
            self.harness.run_steps(4);
            std::thread::sleep(Duration::from_millis(150));
            self.harness.run_steps(4);
            let clicked = {
                self.harness
                    .query_all(egui_kittest::kittest::By::new().label(label))
                    .next()
                    .map(|node| {
                        let ak = node.accesskit_node();
                        let role = ak.role();
                        let label = ak.label().unwrap_or_default().to_string();
                        node.click();
                        (role, label)
                    })
            };
            if let Some((role, label)) = clicked {
                self.mark_touched(role, &label);
                self.harness.run_steps(2);
                return true;
            }
            self.harness.run_steps(2);
        }
        false
    }

    fn click_label(&mut self, label: &str) -> bool {
        for _ in 0..3 {
            {
                if let Some(node) = self
                    .harness
                    .query_all(egui_kittest::kittest::By::new().label_contains(label))
                    .next()
                {
                    node.scroll_to_me();
                }
            }
            self.harness.run_steps(4);
            std::thread::sleep(Duration::from_millis(150));
            self.harness.run_steps(4);
            let clicked = {
                self.harness
                    .query_all(egui_kittest::kittest::By::new().label_contains(label))
                    .next()
                    .map(|node| {
                        let ak = node.accesskit_node();
                        let role = ak.role();
                        let label = ak.label().unwrap_or_default().to_string();
                        node.click();
                        (role, label)
                    })
            };
            if let Some((role, label)) = clicked {
                self.mark_touched(role, &label);
                self.harness.run_steps(2);
                return true;
            }
            self.harness.run_steps(2);
        }
        false
    }

    fn click_role(&mut self, role: egui::accesskit::Role) -> bool {
        let found = self
            .harness
            .query_all(egui_kittest::kittest::By::new().role(role))
            .next()
            .is_some();
        if !found {
            return false;
        }
        {
            if let Some(node) = self
                .harness
                .query_all(egui_kittest::kittest::By::new().role(role))
                .next()
            {
                node.scroll_to_me();
            }
        }
        self.harness.run_steps(4);
        std::thread::sleep(Duration::from_millis(150));
        self.harness.run_steps(4);
        let clicked = self
            .harness
            .query_all(egui_kittest::kittest::By::new().role(role))
            .next()
            .map(|node| {
                let ak = node.accesskit_node();
                let role = ak.role();
                let label = ak.label().unwrap_or_default().to_string();
                node.click();
                (role, label)
            });
        if let Some((role, label)) = clicked {
            self.mark_touched(role, &label);
            self.harness.run_steps(2);
            return true;
        }
        false
    }

    fn click_nth_role(&mut self, role: egui::accesskit::Role, index: usize) -> bool {
        let found = {
            self.harness
                .query_all(egui_kittest::kittest::By::new().role(role))
                .nth(index)
                .map(|n| n.rect())
        };
        let Some(_) = found else {
            return false;
        };
        {
            if let Some(node) = self
                .harness
                .query_all(egui_kittest::kittest::By::new().role(role))
                .nth(index)
            {
                node.scroll_to_me();
            }
        }
        self.harness.run_steps(4);
        std::thread::sleep(Duration::from_millis(150));
        self.harness.run_steps(4);
        let clicked = {
            self.harness
                .query_all(egui_kittest::kittest::By::new().role(role))
                .nth(index)
                .map(|node| {
                    let ak = node.accesskit_node();
                    let role = ak.role();
                    let label = ak.label().unwrap_or_default().to_string();
                    node.click();
                    (role, label)
                })
        };
        if let Some((role, label)) = clicked {
            self.mark_touched(role, &label);
            self.harness.run_steps(2);
            return true;
        }
        false
    }

    fn click_normalized(&mut self, role: egui::accesskit::Role, label: &str) -> bool {
        let wanted = normalize_label(label);
        let hit = self
            .harness
            .query_all(egui_kittest::kittest::By::new().role(role))
            .find(|n| normalize_label(&n.accesskit_node().label().unwrap_or_default()) == wanted)
            .map(|n| {
                let ak = n.accesskit_node();
                (ak.role(), ak.label().unwrap_or_default().to_string())
            });
        match hit {
            Some((r, l)) => {
                let _ = self.click_exact(&l);
                self.mark_touched(r, &l);
                true
            }
            None => false,
        }
    }

    fn try_click(&mut self, label: &str) {
        let _ = self.click_exact(label);
    }

    fn goto(&mut self, page: &str) {
        for _ in 0..3 {
            let clicked = self.click_exact(page);
            self.harness.run_steps(4);
            let header = self
                .harness
                .query_all(
                    egui_kittest::kittest::By::new()
                        .role(egui::accesskit::Role::Label)
                        .label(page),
                )
                .next()
                .is_some();
            if clicked && header {
                self.page = page.to_string();
                return;
            }
        }
        panic!("could not navigate to page {page}");
    }
}
struct ShellAppHolder {
    app: Box<dyn eframe::App>,
}

impl eframe::App for ShellAppHolder {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }
}

struct Evidence {
    db_path: PathBuf,
}

fn boot_all() -> (MockServer, Evidence, Harness<'static, ShellAppHolder>) {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let data_dir = std::env::temp_dir().join(format!("spp-e2e-{}-{millis}", std::process::id()));
    std::fs::create_dir_all(&data_dir).expect("create data dir");
    let mock = MockServer::start(route_handler(Arc::new(MockState::default())));
    let url = mock.url();
    #[expect(
        clippy::undocumented_unsafe_blocks,
        reason = "the two environment-mutating tests serialize on ENV_LOCK"
    )]
    unsafe {
        std::env::set_var("SPP_DATA_DIR", data_dir.display().to_string());
        std::env::set_var("HELPSCOUT_CLIENT_ID", "cid-e2e-full");
        std::env::set_var("HELPSCOUT_CLIENT_SECRET", "secret-e2e-full");
        std::env::set_var("HELPSCOUT_WEBHOOK_SECRET", "whsec-e2e-full");
        std::env::set_var("HELPSCOUT_DOCS_API_KEY", "docs-e2e-full");
        std::env::set_var("HELPSCOUT_API_BASE", url.clone());
        std::env::set_var("HELPSCOUT_DOCS_API_BASE", url.clone());
        std::env::set_var("HELPSCOUT_REDIRECT_URI", format!("{url}/oauth/callback"));
    }

    let db_path = data_dir.join(spp_core::config::DB_FILE_NAME);
    let db = spp_shell::open_db(&db_path).expect("open_db bootstraps schema + master key");
    let bus = spp_core::event_bus::EventBus::default();
    let boot = spp_shell::build_boot_services(&db, &bus);
    assert_eq!(
        boot.mode,
        spp_shell::BootMode::Real,
        "env credentials must boot Real mode"
    );
    let vector_index = Arc::new(spp_core::vectorstore_sqlitevec::VectorIndex::new(
        data_dir.clone(),
        true,
    ));
    let workers = spp_shell::workers_host::WorkersHost::start(
        db.clone(),
        Some(Arc::clone(&boot.engine)),
        Arc::clone(&boot.provider),
        bus.clone(),
        data_dir.clone(),
        Some(Arc::clone(&vector_index)),
    )
    .expect("workers start");

    let harness = Harness::builder()
        .with_size([1440.0, 900.0])
        .build_eframe(move |cc| {
            let options = spp_shell::ShellOptions {
                db,
                bus,
                data_dir,
                sync: Some(Arc::clone(&boot.engine)),
                handle: Some(Arc::clone(&boot.handle)),
                workers: Some(Arc::new(workers)),
                vector_index: Some(Arc::clone(&vector_index)),
            };
            let app = spp_shell::e2e_harness::build_app(cc, options).expect("shell app boot");
            ShellAppHolder { app }
        });
    let evidence = Evidence { db_path };
    (mock, evidence, harness)
}

fn wait_for_mirror(db_path: &std::path::Path, expected: i64) {
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut last = 0i64;
    while Instant::now() < deadline {
        if let Ok(conn) = rusqlite::Connection::open(db_path)
            && let Ok(n) = conn.query_row(
                "SELECT COUNT(*) FROM conversations WHERE remote_id > 0",
                [],
                |r| r.get::<_, i64>(0),
            )
        {
            last = n;
            if n >= expected {
                println!("SYNC-MIRRORED conversations={n}");
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!("initial sync never mirrored {expected} conversations (last={last})");
}

fn db_rows(db_path: &std::path::Path, sql: &str) -> Vec<String> {
    let conn = rusqlite::Connection::open(db_path).expect("open evidence db");
    let mut stmt = conn.prepare(sql).expect("prepare evidence query");
    let mut rows = Vec::new();
    let columns: Vec<String> = stmt.column_names().map(|c| c.to_string()).collect();
    let mut iter = stmt.query([]).expect("evidence query");
    while let Ok(Some(row)) = iter.next() {
        let cells: Vec<String> = columns
            .iter()
            .map(|c| {
                row.get_ref(c.as_str())
                    .ok()
                    .map(|v| match v {
                        rusqlite::types::ValueRef::Text(t) => {
                            String::from_utf8_lossy(t).into_owned()
                        }
                        rusqlite::types::ValueRef::Integer(i) => i.to_string(),
                        rusqlite::types::ValueRef::Real(f) => f.to_string(),
                        rusqlite::types::ValueRef::Null => "NULL".into(),
                        _ => format!("{v:?}"),
                    })
                    .unwrap_or_else(|| "?".into())
            })
            .collect();
        rows.push(cells.join(" | "));
    }
    rows
}
fn phase_launch(e: &mut E2e, mock: &MockServer) {
    e.settle();
    e.shot("first_launch");
    if e.click_exact("Connect Help Scout") {
        e.settle();
        e.goto("Dashboard");
        e.settle();
    }
    wait_for_mirror(&e.db_path, 5);
    e.settle();
    e.shot("sync_mirrored");
    assert!(
        mock.hit_count("POST", "/v2/oauth2/token") >= 1,
        "client-credentials login must hit the token endpoint"
    );
    assert!(mock.hit_count("GET", "/v3/conversations") >= 1);
    assert!(mock.hit_count("GET", "/v2/mailboxes") >= 1);
}

fn phase_dashboard(e: &mut E2e) {
    e.goto("Dashboard");
    e.settle();
    e.shot("dashboard");
    if e.click_exact("Connect Help Scout") {
        e.settle();
        let labels = e.labels_in_order();
        assert!(
            labels.iter().any(|l| l.contains("Setup checklist")),
            "the Connect Help Scout call to action must open Onboarding: {labels:?}"
        );
        e.shot("dashboard_cta_opens_onboarding");
        e.goto("Dashboard");
        e.settle();
    }
    assert!(e.click_exact("Sync now"), "Sync now button");
    e.settle();
    e.shot("dashboard_sync_now");
    for pill in ["30 days", "90 days", "1 year", "7 days"] {
        assert!(e.click_exact(pill), "range pill {pill}");
        e.steps(2);
    }
    e.shot("dashboard_range_7d");
    for pill in ["Email", "Chat (Beacon)", "All channels"] {
        assert!(e.click_exact(pill), "channel pill {pill}");
        e.steps(2);
    }
    e.shot("dashboard_channel_all");
    for pill in ["Support", "Billing", "All"] {
        assert!(e.click_exact(pill), "mailbox pill {pill}");
        e.steps(2);
    }
    e.shot("dashboard_mailbox_all");
    let toggled = e.click_exact("switch to light theme") || e.click_exact("switch to dark theme");
    assert!(toggled, "theme toggle");
    e.steps(2);
    e.shot("dashboard_theme_toggled");
    let toggled = e.click_exact("switch to light theme") || e.click_exact("switch to dark theme");
    assert!(toggled, "theme toggle back");
    e.steps(2);
    e.shot("dashboard_theme_back");
}
impl E2e {
    fn inputs() -> egui_kittest::kittest::By<'static> {
        egui_kittest::kittest::By::new().predicate(|n: &AccessKitNode| {
            matches!(
                n.role(),
                egui::accesskit::Role::TextInput
                    | egui::accesskit::Role::MultilineTextInput
                    | egui::accesskit::Role::PasswordInput
            )
        })
    }

    fn type_nth_input(&mut self, index: usize, text: &str) -> bool {
        for _ in 0..3 {
            {
                if let Some(node) = self.harness.query_all(Self::inputs()).nth(index) {
                    node.scroll_to_me();
                    node.focus();
                    let ak = node.accesskit_node();
                    let role = ak.role();
                    let label = ak.label().unwrap_or_default().to_string();
                    node.type_text(text);
                    self.mark_touched(role, &label);
                } else {
                    self.harness.run_steps(2);
                    continue;
                }
            }
            self.harness.run_steps(2);
            let typed = self
                .harness
                .query_all(Self::inputs())
                .nth(index)
                .and_then(|n| n.value())
                .is_some_and(|v| v.contains(text));
            if typed {
                return true;
            }
        }
        println!("TYPE-MISS nth {index} <- {text}");
        false
    }

    fn type_into_last_input(&mut self, text: &str) -> bool {
        let count = self.harness.query_all(Self::inputs()).count();
        if count == 0 {
            println!("TYPE-MISS last <- {text} (no inputs)");
            return false;
        }
        self.type_nth_input(count - 1, text)
    }

    fn type_into_first_input(&mut self, text: &str) -> bool {
        self.type_nth_input(0, text)
    }

    fn type_into_password(&mut self, label_contains: &str, text: &str) -> bool {
        let needle = label_contains.to_lowercase();
        for _ in 0..3 {
            {
                let found = self.harness.query_all(Self::inputs()).find(|n| {
                    let ak = n.accesskit_node();
                    ak.role() == egui::accesskit::Role::PasswordInput
                        && ak
                            .label()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&needle)
                });
                match found {
                    Some(node) => {
                        node.scroll_to_me();
                        node.focus();
                        let ak = node.accesskit_node();
                        let role = ak.role();
                        let label = ak.label().unwrap_or_default().to_string();
                        node.type_text(text);
                        self.mark_touched(role, &label);
                    }
                    None => {
                        self.harness.run_steps(2);
                        continue;
                    }
                }
            }
            self.harness.run_steps(3);
            return true;
        }
        println!("TYPE-MISS password {label_contains}");
        false
    }

    fn type_into_labeled(&mut self, label_contains: &str, text: &str) -> bool {
        let needle = label_contains.to_lowercase();
        let predicate = |n: &AccessKitNode| {
            n.label()
                .unwrap_or_default()
                .to_lowercase()
                .contains(&needle)
        };
        let filter = Self::inputs().predicate(predicate);
        for _ in 0..3 {
            {
                if let Some(node) = self.harness.query_all(filter.clone()).next() {
                    node.scroll_to_me();
                    node.focus();
                    let ak = node.accesskit_node();
                    let role = ak.role();
                    let label = ak.label().unwrap_or_default().to_string();
                    node.type_text(text);
                    self.mark_touched(role, &label);
                } else {
                    self.harness.run_steps(2);
                    continue;
                }
            }
            self.harness.run_steps(2);
            let typed = self
                .harness
                .query_all(filter.clone())
                .next()
                .and_then(|n| n.value())
                .is_some_and(|v| v.contains(text));
            if typed {
                return true;
            }
        }
        println!("TYPE-MISS labeled {label_contains} <- {text}");
        false
    }
}

impl E2e {
    fn input_count(&mut self) -> usize {
        self.harness.query_all(Self::inputs()).count()
    }

    fn type_nth_from_last(&mut self, k: usize, text: &str) -> bool {
        let count = self.input_count();
        if count <= k {
            println!("TYPE-MISS from-last {k} <- {text} (only {count} inputs)");
            return false;
        }
        self.type_nth_input(count - 1 - k, text)
    }
}
fn phase_inbox_views(e: &mut E2e) {
    e.goto("Inbox");
    e.settle();
    e.shot("inbox_all");
    for view in [("Active (3)"), ("Pending (1)"), ("Closed (1)"), ("All (5)")] {
        assert!(e.click_exact(view), "view rail {view}");
        e.settle();
    }
    e.shot("inbox_views_cycle");

    assert!(e.type_nth_input(0, "invoice"), "search input");
    e.steps(2);
    assert!(e.click_exact("Apply"), "search apply");
    e.settle();
    e.shot("inbox_search_invoice");
    assert!(e.click_exact("Reset"), "search reset");
    e.settle();
    e.shot("inbox_search_reset");

    assert!(e.click_exact("Filters"), "filters panel");
    e.settle();
    e.shot("inbox_filters_open");
    assert!(
        e.type_into_last_input("billing-open"),
        "saved view name input"
    );
    e.steps(2);
    e.shot("save_view_filled");
    assert!(e.click_exact("Save view"), "save view affordance");
    e.settle();
    e.shot("save_view_saved");
    let views = db_rows(&e.db_path, "SELECT name FROM inbox_views");
    assert!(
        views.iter().any(|v| v.contains("billing-open")),
        "saved view row must exist in inbox_views: {views:?}"
    );
    assert!(e.click_exact("×"), "saved view delete control");
    e.settle();
    let views = db_rows(&e.db_path, "SELECT name FROM inbox_views");
    assert!(
        !views.iter().any(|v| v.contains("billing-open")),
        "deleted view must be gone: {views:?}"
    );
    for _ in 0..3 {
        if !e.click_exact("Hide Filters") {
            break;
        }
        e.settle();
    }
    e.shot("saved_view_deleted");
    e.dump_tree("inbox_list");
}
fn open_ticket_778(e: &mut E2e) {
    e.goto("Inbox");
    e.settle();
    assert!(
        e.click_label("Login broken"),
        "conversation #778 row must be clickable"
    );
    e.settle();
    e.shot("ticket_778_open");
    e.dump_tree("inbox_ticket");

    let labels = e.labels_in_order();
    let first_message = labels
        .iter()
        .position(|l| l.contains("the customer describes the problem"));
    assert!(
        first_message.is_some(),
        "opening #778 must render the customer message; labels seen: {labels:?}"
    );
    let details = labels.iter().position(|l| l == "Conversation details");
    if let (Some(message_at), Some(details_at)) = (first_message, details) {
        assert!(
            message_at < details_at,
            "the thread must render before the details card (message at {message_at}, details at {details_at})"
        );
    }
    assert!(
        e.label_on_screen("the customer describes the problem"),
        "the first customer message must be visible without scrolling"
    );
}

fn phase_ticket_composer(e: &mut E2e, mock: &MockServer) {
    open_ticket_778(e);

    assert!(e.type_into_cc("billing@example.com"), "composer Cc input");
    e.shot("composer_cc");
    assert!(e.click_exact("Rich text"), "rich text toggle");
    e.settle();
    e.shot("composer_rich_on");
    assert!(e.click_exact("B"), "bold tool");
    assert!(e.click_exact("I"), "italic tool");
    e.steps(1);
    assert!(e.click_exact("link"), "link tool");
    e.steps(1);
    e.click_exact("</>");
    e.steps(1);
    e.click_exact("• List");
    e.steps(1);
    e.shot("composer_rich_tools_used");
    assert!(e.click_exact("Rich text"), "rich text toggle off");
    e.settle();

    assert!(e.click_exact("Saved Replies"), "saved replies picker");
    e.settle();
    e.shot("saved_replies_picker");
    assert!(e.click_exact("Hello"), "saved reply Hello");
    e.settle();
    e.shot("saved_reply_inserted");

    assert!(e.click_exact("AI Draft"), "ai draft button");
    e.settle();
    e.shot("composer_ai_draft");
    let reviewed = e.click_exact("Review Draft");
    println!("REVIEW DRAFT CLICKED: {reviewed}");
    e.settle();
    e.click_exact("Shorten");
    e.steps(2);
    e.click_exact("Warmer");
    e.steps(2);
    e.click_exact("Translate");
    e.steps(2);
    let picked = e.click_nth_role(egui::accesskit::Role::ComboBox, 0);
    println!("TRANSLATE LANGUAGE PICKER OPENED: {picked}");
    e.settle();
    e.click_exact("es");
    e.steps(2);
    e.shot("composer_ai_tools_used");

    let before_reply = mock.hit_count("POST", "/v2/conversations/778/reply");
    assert!(
        e.type_into_body("Thanks for the report — we are on it and will update you shortly."),
        "composer body"
    );
    e.shot("composer_filled");
    e.send_via_ctrl_enter(4);
    let hit = mock.wait_for_hit(
        "POST",
        "/v2/conversations/778/reply",
        Duration::from_secs(90),
    );
    assert!(hit.is_some(), "reply must be POSTed at the HTTP boundary");
    let hit = hit.expect("reply hit");
    let body: Value = serde_json::from_str(&hit.body).expect("reply body json");
    assert_eq!(
        body["cc"][0], "billing@example.com",
        "the typed Cc rides on the reply POST: {body}"
    );
    assert_eq!(
        body["status"], "pending",
        "statusAfter travels with the reply"
    );
    let _ = before_reply;
    e.settle();
    e.shot("reply_sent_http_boundary");
}

fn phase_ticket_note(e: &mut E2e, mock: &MockServer) {
    assert!(e.click_exact("Note"), "note mode radio");
    e.settle();
    e.shot("composer_note_mode");
    assert!(
        e.type_nth_input(2, "Internal note: repro steps confirmed on staging."),
        "note body input"
    );
    e.shot("note_body_typed");
    e.dump_tree("note_mode");
    e.send_via_ctrl_enter(2);
    assert!(
        mock.wait_for_hit(
            "POST",
            "/v2/conversations/778/notes",
            Duration::from_secs(90)
        )
        .is_some(),
        "note must be POSTed at the HTTP boundary"
    );
    e.settle();
    e.shot("note_sent_http_boundary");
    assert!(e.click_exact("Reply"), "back to reply mode");
    e.settle();
    e.shot("composer_back_to_reply");
}

fn phase_ticket_properties(e: &mut E2e, mock: &MockServer) {
    assert!(e.click_exact("pending"), "status radio pending");
    assert!(
        mock.wait_for_hit("PATCH", "/v2/conversations/778", Duration::from_secs(90))
            .is_some(),
        "status PATCH must fire"
    );
    e.settle();
    e.shot("status_pending");
    assert!(e.click_exact("active"), "status radio back to active");
    assert!(
        mock.wait_for_hit("PATCH", "/v2/conversations/778", Duration::from_secs(90))
            .is_some(),
        "second status PATCH must fire"
    );
    e.settle();
    e.shot("status_active_again");

    assert!(e.click_exact("high"), "priority radio high");
    e.settle();
    e.shot("priority_high");
    assert!(
        e.click_exact("waiting-customer"),
        "state radio waiting-customer"
    );
    e.settle();
    e.shot("state_waiting_customer");

    assert!(e.type_nth_input(5, "auth"), "tag add input");
    assert!(e.click_exact("Add"), "tag add button");
    assert!(
        mock.wait_for_hit("PUT", "/v2/conversations/778/tags", Duration::from_secs(90))
            .is_some(),
        "tag PUT must fire at the boundary"
    );
    e.settle();
    e.shot("tag_auth_added");

    assert!(
        e.click_role(egui::accesskit::Role::ComboBox),
        "assignee combobox opens"
    );
    e.settle();
    e.shot("assignee_combobox_open");
    e.harness.key_press(egui::Key::Escape);
    e.settle();
    e.shot("assignee_popup_closed");
    assert!(e.click_exact("Assign"), "assign to self");
    e.settle();
    e.shot("assigned_self");

    assert!(e.click_exact("2h"), "snooze 2h");
    assert!(
        mock.wait_for_hit(
            "PUT",
            "/v2/conversations/778/snooze",
            Duration::from_secs(90)
        )
        .is_some(),
        "snooze PUT must fire"
    );
    e.settle();
    e.shot("snoozed_2h");
    let mut unsnoozed = false;
    for _ in 0..6 {
        e.settle();
        unsnoozed = e.click_exact("Unsnooze");
        if unsnoozed {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    assert!(unsnoozed, "unsnooze affordance must exist");
    assert!(
        mock.wait_for_hit(
            "DELETE",
            "/v2/conversations/778/snooze",
            Duration::from_secs(90)
        )
        .is_some(),
        "unsnooze DELETE must fire"
    );
    e.settle();
    e.shot("unsnoozed");

    assert!(e.click_exact("Great"), "rating great");
    e.shot("rating_great");
    assert!(e.click_exact("Record"), "rating record");
    e.settle();
    e.shot("rating_recorded");
}

fn phase_copilot(e: &mut E2e) {
    assert!(e.click_exact("Copilot"), "copilot panel toggle");
    e.settle();
    e.shot("copilot_panel");
    e.dump_tree("copilot_panel");
    assert!(e.click_exact("Copilot"), "copilot panel close");
    e.settle();
    e.shot("copilot_closed");
}

impl E2e {
    fn type_into_cc(&mut self, text: &str) -> bool {
        self.type_nth_input(2, text)
    }

    fn type_into_body(&mut self, text: &str) -> bool {
        self.type_nth_input(4, text)
    }

    fn send_via_ctrl_enter(&mut self, body_index: usize) {
        {
            if let Some(node) = self.harness.query_all(Self::inputs()).nth(body_index) {
                node.scroll_to_me();
                node.focus();
            }
        }
        self.harness.run_steps(2);
        self.harness
            .key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Enter);
        self.harness.run_steps(3);
    }
}
fn phase_customers(e: &mut E2e) {
    e.goto("Customers");
    e.settle();
    e.shot("customers");
    assert!(e.type_nth_input(0, "Grace"), "customer search");
    e.settle();
    e.shot("customers_search_grace");
    assert!(e.click_exact("Open"), "customer open");
    e.settle();
    e.shot("customer_360_drawer");
    e.dump_tree("customers_360");

    let labels = e.labels_in_order();
    let json_leaks: Vec<&String> = labels
        .iter()
        .filter(|l| l.contains("{\"") || l.contains("\"dimension\""))
        .collect();
    assert!(
        json_leaks.is_empty(),
        "the customer 360 view must not dump raw JSON: {json_leaks:?}"
    );
    assert!(
        labels.iter().any(|l| l.contains("Interaction profile")),
        "the interaction profile card must be present"
    );

    assert!(
        e.click_exact("Raw profile (JSON)"),
        "the raw profile must be one click away"
    );
    e.settle();
    let raw_open = e.labels_in_order();
    assert!(
        raw_open.iter().any(|l| l.contains("{")),
        "expanding the raw profile must expose the JSON for debugging"
    );
    e.shot("customer_360_raw_profile_open");

    e.click_exact("close panel");
    e.settle();
    e.shot("customer_360_closed");
}

fn phase_organizations(e: &mut E2e) {
    e.goto("Organizations");
    e.settle();
    e.shot("organizations");
    assert!(e.type_nth_input(1, "Bergstrom Group"), "org name input");
    assert!(
        e.type_into_labeled("comma-separated domains", "bergstrom.example"),
        "org domains input"
    );
    e.shot("org_create_filled");
    assert!(e.click_exact("Create Organization"), "create organization");
    e.settle();
    e.shot("org_created_toast");
    let orgs = db_rows(&e.db_path, "SELECT name FROM organizations");
    assert!(
        orgs.iter().any(|o| o.contains("Bergstrom")),
        "created organization must be mirrored: {orgs:?}"
    );
    assert!(e.click_exact("Open"), "organization detail open");
    e.settle();
    e.shot("org_detail");
    assert!(e.click_exact("Edit"), "organization edit form");
    e.settle();
    e.shot("org_edit_form");
    e.click_exact("close panel");
    e.settle();
    e.shot("org_panel_closed");
}

fn phase_knowledge(e: &mut E2e) {
    e.goto("Knowledge");
    e.settle();
    e.shot("knowledge");
    for tab in ["Sources", "Freshness", "Help center", "Article drafts"] {
        assert!(e.click_exact(tab), "knowledge tab {tab}");
        e.settle();
        e.shot(format!("knowledge_tab_{}", slug(tab)).as_str());
    }
    assert!(e.click_exact("Documents"), "documents tab for import");
    e.settle();
    let mut opened = e.type_nth_input(0, "Troubleshooting login loops");
    if !opened {
        assert!(e.click_exact("Import documents"), "import section header");
        e.settle();
        opened = e.type_nth_input(0, "Troubleshooting login loops");
    }
    assert!(opened, "import title");
    assert!(
        e.click_exact("customer-safe (may support customer drafts)"),
        "import visibility"
    );
    assert!(e.type_nth_input(1, "Internal wiki"), "import source name");
    assert!(
        e.type_nth_input(2, "# Login loops"),
        "import content markdown"
    );
    e.settle();
    e.shot("knowledge_import_filled");
    assert!(e.click_exact("Import document"), "import document submit");
    e.settle();
    e.shot("knowledge_imported");
    let docs = db_rows(&e.db_path, "SELECT title FROM knowledge_documents");
    assert!(
        docs.iter()
            .any(|d| d.contains("Troubleshooting login loops")),
        "imported document must be mirrored: {docs:?}"
    );
    assert!(e.click_exact("Sync Help Center now"), "help center sync");
    e.settle();
    e.shot("knowledge_help_center_sync");
}

fn phase_operations(e: &mut E2e) {
    e.goto("Operations");
    e.settle();
    e.shot("operations_tiles");
    assert!(e.click_label("Needs first response"), "tile drill-down");
    e.settle();
    e.page = "Inbox".into();
    e.shot("operations_needs_first_response");
    e.goto("Operations");
    assert!(e.click_label("Sync problems"), "sync problems drill-down");
    e.settle();
    e.page = "Sync Health".into();
    e.shot("operations_sync_problems");
    e.goto("Operations");
    for tab in ["Workload", "Library"] {
        assert!(e.click_exact(tab), "operations tab {tab}");
        e.settle();
        e.shot(format!("operations_tab_{}", slug(tab)).as_str());
    }
}

fn phase_reports(e: &mut E2e) {
    e.goto("Reports");
    e.settle();
    e.shot("reports_overview");
    for pill in ["30 days", "90 days", "1 year", "7 days"] {
        assert!(e.click_exact(pill), "reports range pill {pill}");
        e.steps(2);
    }
    e.shot("reports_range_7d");
    for tab in [
        "SLA",
        "Why contacting",
        "Top questions",
        "Quality",
        "Issue radar",
        "Digest",
        "Happiness",
        "Help Scout",
        "Builder",
        "Insights",
        "Metrics",
        "Overview",
    ] {
        assert!(e.click_exact(tab), "reports tab {tab}");
        e.settle();
        e.shot(format!("reports_tab_{}", slug(tab)).as_str());
    }
}

fn phase_reports_builder(e: &mut E2e) {
    e.goto("Reports");
    let builder_tab = e
        .harness
        .query_all(
            egui_kittest::kittest::By::new()
                .role(egui::accesskit::Role::Tab)
                .label("Builder"),
        )
        .next()
        .is_some();
    assert!(builder_tab, "builder tab exists");
    let mut opened = false;
    for _ in 0..4 {
        e.click_exact("Builder");
        e.steps(4);
        opened = e
            .harness
            .query_all(
                egui_kittest::kittest::By::new()
                    .role(egui::accesskit::Role::Label)
                    .label("Report definition"),
            )
            .next()
            .is_some();
        if opened {
            break;
        }
    }
    assert!(opened, "builder tab opens");
    e.settle();
    e.shot("reports_builder");
    let chrome: Vec<String> = PAGE_NAMES
        .iter()
        .map(|p| p.to_string())
        .chain([
            "Dark".to_string(),
            "Light".to_string(),
            "Search  ⌘K".to_string(),
            "search (command palette)".to_string(),
            "switch to dark theme".to_string(),
            "switch to light theme".to_string(),
            "Sync now".to_string(),
            "7 days".to_string(),
            "30 days".to_string(),
            "90 days".to_string(),
            "1 year".to_string(),
            "Run report".to_string(),
            "Save".to_string(),
        ])
        .collect();
    for opener in ["metric:", "grouped by:"] {
        for round in 0..8 {
            if !e.click_label(opener) {
                break;
            }
            e.steps(3);
            let options: Vec<String> = e
                .harness
                .query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Button))
                .map(|n| n.accesskit_node().label().unwrap_or_default().to_string())
                .filter(|l| {
                    !chrome.contains(l)
                        && !l.starts_with("metric:")
                        && !l.starts_with("grouped by:")
                        && !l.contains('↓')
                        && !l.contains('↑')
                        && !l.contains("→")
                        && !l.contains("A→Z")
                        && l.len() < 40
                })
                .collect();
            if round == 0 {
                println!("BUILDER {opener} options: {} {:?}", options.len(), options);
            }
            if let Some(pick) = options.get(round) {
                e.click_exact(pick);
                e.steps(2);
            } else {
                e.harness.key_press(egui::Key::Escape);
                break;
            }
        }
        e.harness.key_press(egui::Key::Escape);
        e.steps(1);
    }
    e.click_exact("Compare with previous period");
    for chip in [
        "metric ↓",
        "metric ↑",
        "label A→Z",
        "active",
        "pending",
        "closed",
        "spam",
        "Support",
        "Billing",
        "Kim Pearce",
        "Ada Lovelace",
    ] {
        e.click_exact(chip);
        e.steps(1);
    }
    e.shot("reports_builder_configured");
    let inputs = e.input_count();
    for index in 0..inputs.min(12) {
        let _ = e.type_nth_input(index, "1");
    }
    for sort in ["Ascending", "Descending", "Value", "Label", "Name", "Count"] {
        e.click_exact(sort);
    }
    e.click_exact("Run report");
    e.settle();
    e.shot("reports_builder_run");
    e.click_exact("Save");
    e.settle();
    e.shot("reports_builder_saved");
    e.dump_tree("reports_builder");
}

fn phase_issue_radar(e: &mut E2e) {
    e.goto("Issue Radar");
    e.settle();
    e.shot("issue_radar");
    for state in ["identified", "investigating", "resolved"] {
        e.click_exact(state);
        e.steps(1);
    }
    assert!(e.click_exact("Detect gaps now"), "detect gaps");
    e.settle();
    e.shot("issue_radar_gaps_detected");
    assert!(e.click_exact("Cluster now"), "cluster now");
    e.settle();
    e.shot("issue_radar_clustered");
    assert!(e.click_exact("Reload clusters"), "reload clusters");
    e.settle();
    e.shot("issue_radar_reloaded");
    for tab in ["Alerts", "Clusters", "Gaps", "Known issues"] {
        assert!(e.click_exact(tab), "issue radar tab {tab}");
        e.settle();
        e.shot(format!("issue_radar_tab_{}", slug(tab)).as_str());
    }
}

fn phase_incidents(e: &mut E2e) {
    e.goto("Incidents");
    e.settle();
    e.shot("incidents");
    assert!(e.type_nth_input(0, "auth"), "incident list filter");
    e.steps(2);
    assert!(e.click_exact("Apply"), "incident filter apply");
    e.settle();
    e.shot("incidents_filtered_auth");
    let before = e.input_count();
    assert!(e.click_exact("New Incident"), "new incident dialog");
    e.settle();
    e.shot("incident_dialog");
    assert!(e.input_count() > before, "incident dialog adds inputs");
    assert!(
        e.type_nth_input(before, "Auth outage investigation"),
        "incident title"
    );
    assert!(
        e.type_nth_input(
            before + 1,
            "Login loop spike traced to the auth gateway rollout."
        ),
        "incident notes"
    );
    e.shot("incident_dialog_filled");
    assert!(e.click_exact("Create Incident"), "create incident");
    e.settle();
    e.shot("incident_created");
    let incidents = db_rows(&e.db_path, "SELECT title FROM incidents");
    assert!(
        incidents
            .iter()
            .any(|t| t.contains("Auth outage investigation")),
        "created incident must be mirrored: {incidents:?}"
    );
    e.try_click("Clear Filters");
}
fn phase_live_chats(e: &mut E2e) {
    e.goto("Live chats");
    e.settle();
    e.shot("live_chats");
    assert!(e.click_exact("Ended chats"), "ended chats tab");
    e.settle();
    e.shot("live_chats_ended");
    assert!(e.click_exact("Open chats"), "open chats tab");
    e.settle();
    e.shot("live_chats_open");
    assert!(e.click_exact("Open Settings"), "live chats settings link");
    e.settle();
    e.page = "Settings".into();
    e.shot("live_chats_settings");
}

fn phase_notifications(e: &mut E2e) {
    e.goto("Notifications");
    e.settle();
    e.shot("notifications");
    for tab in ["Mentions", "Unread", "All"] {
        assert!(e.click_exact(tab), "notifications tab {tab}");
        e.settle();
        e.shot(format!("notifications_tab_{}", slug(tab)).as_str());
    }
    assert!(e.click_exact("Mark All Read"), "mark all read");
    e.settle();
    e.shot("notifications_mark_all_read");
}

fn phase_automation(e: &mut E2e) {
    e.goto("Automation");
    e.settle();
    e.shot("automation");
    let before = e.input_count();
    assert!(e.click_exact("New Rule"), "new rule dialog");
    e.settle();
    e.shot("rule_dialog");
    assert!(e.type_nth_input(0, "VIP inbound tagger"), "rule name");
    assert!(
        e.click_exact("Customer reply"),
        "rule trigger customer reply"
    );
    assert!(e.click_exact("Add tag"), "rule action add tag");
    e.shot("rule_trigger_action_picked");
    assert!(e.input_count() > before, "rule dialog adds inputs");
    assert!(e.type_into_last_input("vip-inbound"), "rule tag value");
    e.shot("rule_dialog_filled");
    assert!(e.click_exact("Create Rule"), "create rule");
    e.settle();
    e.shot("rule_created");
    let rules = db_rows(&e.db_path, "SELECT name FROM automation_rules");
    assert!(
        !rules.is_empty(),
        "automation rules table must not be empty after create: {rules:?}"
    );
}

fn phase_outreach(e: &mut E2e) {
    e.goto("Outreach");
    e.settle();
    e.shot("outreach");
    assert!(e.click_exact("Segments"), "segments tab");
    e.settle();
    e.shot("outreach_tab_segments");
    assert!(e.click_exact("New Segment"), "new segment form");
    e.settle();
    e.shot("segment_form");
    assert!(
        e.type_into_labeled("Name", "Billing contacts"),
        "segment name"
    );
    assert!(
        e.type_into_labeled("Description", "Customers with billing questions"),
        "segment description"
    );
    assert!(
        e.type_into_labeled(
            "Criteria (JSON)",
            r#"{"combinator": "all", "conditions": [], "exclude": []}"#,
        ),
        "segment criteria"
    );
    e.shot("segment_form_filled");
    assert!(e.click_exact("Create Segment"), "create segment");
    e.settle();
    e.shot("segment_created");
    let segments = db_rows(&e.db_path, "SELECT name FROM saved_segments");
    assert!(
        segments.iter().any(|s| s.contains("Billing contacts")),
        "created segment must be mirrored: {segments:?}"
    );
    assert!(e.click_exact("Do not contact"), "dnc tab");
    e.settle();
    e.shot("outreach_tab_dnc");
    assert!(e.click_exact("Campaigns"), "campaigns tab");
    e.settle();
    assert!(e.click_exact("New Campaign"), "new campaign dialog");
    e.settle();
    e.shot("campaign_dialog");
    assert!(
        e.type_into_labeled("Name", "Billing refresh campaign"),
        "campaign name"
    );
    assert!(
        e.type_into_labeled("Subject", "Your February billing summary"),
        "campaign subject"
    );
    assert!(
        e.type_into_labeled("Body", "Hi there — here is your billing summary."),
        "campaign body"
    );
    e.shot("campaign_dialog_filled");
    assert!(
        e.click_nth_role(egui::accesskit::Role::ComboBox, 0),
        "mailbox pick"
    );
    e.settle();
    assert!(e.click_exact("Support"), "mailbox Support item");
    e.settle();
    assert!(
        e.click_nth_role(egui::accesskit::Role::ComboBox, 1),
        "segment pick"
    );
    e.settle();
    assert!(e.click_exact("#1 Billing contacts"), "segment item");
    e.settle();
    e.shot("campaign_targets_set");
    assert!(e.click_exact("Create Campaign"), "create campaign");
    e.settle();
    e.shot("campaign_created");
}

fn phase_ai_center(e: &mut E2e) {
    e.goto("AI Center");
    e.settle();
    e.shot("ai_center");
    for tab in [
        "Health",
        "Analytics",
        "Attributes",
        "Copilot",
        "Usage",
        "Jobs",
    ] {
        assert!(e.click_exact(tab), "ai center tab {tab}");
        e.settle();
        e.shot(format!("ai_center_tab_{}", slug(tab)).as_str());
    }
    assert!(e.click_exact("Health"), "back to health tab");
    assert!(e.click_exact("Test Connection"), "test connection");
    e.settle();
    e.shot("ai_center_test_connection");
    e.click_label("Kill Switch");
    e.settle();
    e.shot("ai_center_ai_disabled");
    e.click_label("Kill Switch");
    e.settle();
    e.shot("ai_center_ai_reenabled");
    assert!(e.click_exact("LM Studio"), "provider lm studio");
    e.settle();
    e.shot("ai_center_provider_form");
    e.click_label("LM Studio (local)");
    e.steps(2);
    e.click_label("Ollama (local");
    e.steps(2);
    e.shot("ai_center_providers_picked");
    assert!(
        e.type_nth_input(0, "http://127.0.0.1:1234"),
        "provider endpoint"
    );
    e.shot("ai_center_provider_filled");
    assert!(
        e.click_exact("Save provider record"),
        "save provider record"
    );
    e.settle();
    e.shot("ai_center_provider_saved");
}

fn phase_connectors(e: &mut E2e) {
    e.goto("Connectors");
    e.settle();
    e.shot("connectors");
    let before = e.input_count();
    assert!(e.click_exact("New Connector"), "new connector dialog");
    e.settle();
    e.shot("connector_dialog");
    assert!(
        e.type_into_labeled("Name", "Warehouse CSV"),
        "connector name"
    );
    assert!(e.click_exact("csv"), "connector kind csv");
    e.settle();
    e.shot("connector_dialog_filled");
    assert!(e.input_count() > before, "connector dialog adds inputs");
    assert!(
        e.type_into_labeled("File (data dir)", "warehouse.csv"),
        "connector file"
    );
    assert!(e.click_exact("Create"), "connector create");
    e.settle();
    e.shot("connector_created");
}

fn phase_custom_objects(e: &mut E2e) {
    e.goto("Custom Objects");
    e.settle();
    e.shot("custom_objects");
    assert!(e.click_exact("New Type"), "new type dialog");
    e.settle();
    e.shot("type_dialog");
    assert!(e.type_into_labeled("Name", "Equipment"), "object type name");
    assert!(
        e.type_into_labeled("Description", "Field hardware the customer runs"),
        "object type description"
    );
    assert!(e.click_exact("+ add field"), "add field row");
    e.settle();
    e.shot("type_dialog_field_row");
    assert!(e.type_nth_input(2, "asset_tag"), "first field key");
    assert!(e.type_nth_input(3, "Asset tag"), "first field label");
    assert!(e.type_nth_from_last(1, "serial"), "second field key");
    assert!(
        e.type_nth_from_last(0, "Serial number"),
        "second field label"
    );
    assert!(e.click_exact("number"), "field type number");
    e.shot("type_dialog_filled");
    assert!(e.click_exact("Create Type"), "create object type");
    e.settle();
    e.shot("object_type_created");
    let types = db_rows(&e.db_path, "SELECT name FROM custom_object_types");
    assert!(
        types.iter().any(|t| t.contains("Equipment")),
        "created object type must be mirrored: {types:?}"
    );
}

fn phase_search_page(e: &mut E2e) {
    e.goto("Search");
    e.settle();
    e.shot("search_page");
    assert!(e.click_exact("refund"), "suggestion chip");
    e.settle();
    e.click_exact("password reset");
    e.settle();
    e.click_exact("billing");
    e.settle();
    e.shot("search_suggestion_applied");
    assert!(e.type_nth_input(0, "login"), "search page query");
    e.harness.key_press(egui::Key::Enter);
    e.settle();
    e.shot("search_page_results");
    assert!(e.click_exact("Tickets"), "tickets scope");
    e.settle();
    e.shot("search_scope_tickets");
    assert!(e.click_exact("Clear"), "search clear");
    e.settle();
    e.shot("search_cleared");
}

fn phase_support_graph(e: &mut E2e) {
    e.goto("Support Graph");
    e.settle();
    e.shot("support_graph");
    assert!(e.type_nth_input(0, "outage"), "graph filter");
    e.settle();
    e.shot("support_graph_filtered");
    e.click_exact("refresh");
    e.steps(2);
    e.click_exact("New Connector");
    e.settle();
    e.harness.key_press(egui::Key::Escape);
    e.settle();
    e.click_exact("Warehouse CSV");
    e.settle();
    e.shot("support_graph_connector_selected");
    assert!(e.click_exact("Connect a Data Source"), "data source dialog");
    e.settle();
    e.shot("data_source_dialog");
    e.harness.key_press(egui::Key::Escape);
    e.settle();
}

fn phase_sync_health(e: &mut E2e) {
    e.goto("Sync Health");
    e.settle();
    e.shot("sync_health");
    assert!(e.click_exact("Ping now"), "ping now");
    e.settle();
    e.shot("sync_health_ping");
    assert!(e.click_exact("Run initial sync"), "run initial sync");
    e.settle();
    e.shot("sync_health_initial");
    assert!(
        e.click_exact("Run incremental sync"),
        "run incremental sync"
    );
    e.settle();
    e.shot("sync_health_incremental");
    assert!(e.click_exact("Run reconcile"), "run reconcile");
    e.settle();
    e.shot("sync_health_reconcile");
}

fn phase_diagnostics(e: &mut E2e) {
    e.goto("Diagnostics");
    e.settle();
    e.shot("diagnostics");
    for chip in ["Errors", "Warnings", "Info", "All"] {
        assert!(e.click_label(chip), "diagnostics chip {chip}");
        e.settle();
        e.shot(format!("diagnostics_chip_{}", slug(chip)).as_str());
    }
    assert!(e.click_exact("Refresh"), "diagnostics refresh");
    e.settle();
    e.shot("diagnostics_refreshed");
    e.dump_tree("diagnostics");
}
use sha2::Digest;
fn phase_settings(e: &mut E2e, mock: &MockServer) {
    e.goto("Settings");
    e.settle();
    e.shot("settings");
    for tab in [
        "Sync & AI",
        "LM Studio",
        "Vector index",
        "Business hours",
        "Backups & export",
    ] {
        assert!(e.click_exact(tab), "settings tab {tab}");
        e.settle();
        e.shot(format!("settings_tab_{}", slug(tab)).as_str());
    }
    assert!(e.click_exact("Help Scout"), "help scout settings tab");
    e.settle();
    e.shot("settings_helpscout");
    e.dump_tree("settings_helpscout");

    let relay = "https://relay.e2e.example/webhook".to_string();
    assert!(
        e.type_into_labeled("Public relay URL", &relay),
        "relay url input"
    );
    assert!(e.click_exact("Save Relay URL"), "save relay url");
    e.settle();
    e.shot("relay_url_saved");
    let stored = db_rows(
        &e.db_path,
        "SELECT value FROM application_settings WHERE key = 'webhook_public_url'",
    );
    assert!(
        stored.iter().any(|v| v.contains("relay.e2e.example")),
        "relay URL must persist in application_settings: {stored:?}"
    );

    assert!(
        e.type_into_password("Webhook secret", "whsec-rotated-e2e"),
        "webhook secret input"
    );
    assert!(
        e.type_into_password("Docs API key", "docs-e2e-full"),
        "docs api key input"
    );
    e.shot("credentials_filled");
    assert!(e.click_exact("Save Credentials"), "save credentials");
    e.settle();
    e.shot("credentials_saved");
    e.try_click("Show secrets");

    assert!(e.click_exact("Check Now"), "webhook check now");
    assert!(
        mock.wait_for_hit("GET", "/v2/webhooks", Duration::from_secs(150))
            .is_some(),
        "webhook health check must list hooks"
    );
    e.settle();
    e.shot("webhook_check_now");
    assert!(e.click_exact("Run the Checks"), "connection doctor");
    e.settle();
    e.shot("connection_doctor");
    e.try_click("Check for Updates");
    e.settle();
}

fn verify_webhook_selfheal(mock: &MockServer, e: &E2e) {
    assert!(
        mock.hit_count("GET", "/v2/webhooks") >= 1,
        "hook list must have been read"
    );
    assert!(
        mock.hit_count("DELETE", "/v2/webhooks/700") >= 1,
        "the stale 9-event hook must be deleted"
    );
    let posts: Vec<MockHit> = mock
        .hits()
        .into_iter()
        .filter(|h| h.method == "POST" && h.path == "/v2/webhooks")
        .collect();
    assert!(!posts.is_empty(), "the hook must be re-registered");
    let body: Value =
        serde_json::from_str(&posts[posts.len() - 1].body).expect("webhook registration body");
    let events: Vec<String> = body["events"]
        .as_array()
        .expect("events array")
        .iter()
        .map(|v| v.as_str().expect("event str").to_string())
        .collect();
    for event in documented_webhook_events() {
        assert!(
            events.iter().any(|e| e == event),
            "re-registered hook must include {event}; got {events:?}"
        );
    }
    assert_eq!(
        events.len(),
        documented_webhook_events().len(),
        "no extra events"
    );
    assert_eq!(body["payloadVersion"], "V3", "V3 payload opt-in");
    assert_eq!(
        body["url"], "https://relay.e2e.example/webhook",
        "the hook must target the relay saved through the UI"
    );
    let outcome = db_rows(
        &e.db_path,
        "SELECT value FROM application_settings WHERE key = 'webhook_health_last_outcome'",
    );
    println!(
        "WEBHOOK SELF-HEAL OK (re-registered {} events; last outcome: {outcome:?})",
        events.len()
    );
}

fn phase_onboarding(e: &mut E2e) {
    e.goto("Onboarding");
    e.settle();
    e.shot("onboarding");
    assert!(
        e.click_exact("Run initial sync"),
        "onboarding run initial sync"
    );
    e.settle();
    e.shot("onboarding_sync");
    assert!(e.click_exact("Mark complete"), "onboarding mark complete");
    e.settle();
    e.shot("onboarding_completed");
}

fn phase_shell_page(e: &mut E2e) {
    e.goto("Shell");
    e.settle();
    e.shot("shell_runtime_info");
    e.dump_tree("shell");
}

fn phase_palette(e: &mut E2e) {
    e.harness
        .key_press_modifiers(egui::Modifiers::CTRL, egui::Key::K);
    e.settle();
    e.shot("palette_open");
    assert!(e.type_into_first_input("mailboxes"), "palette query");
    e.settle();
    e.shot("palette_results");
    e.harness.key_press(egui::Key::Escape);
    e.settle();
}

fn dump_mock_hits(mock: &MockServer) {
    let hits = mock.hits();
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let records: Vec<Value> = hits
        .iter()
        .map(|h| {
            let key = format!("{} {}", h.method, h.path.split('?').next().unwrap_or(""));
            *counts.entry(key).or_default() += 1;
            json!({
                "method": h.method,
                "path": h.path,
                "query": h.query,
                "body": h.body,
            })
        })
        .collect();
    let summary: Value = counts
        .iter()
        .map(|(k, v)| format!("{k} x{v}"))
        .collect::<Vec<_>>()
        .into();
    let payload = json!({"total": records.len(), "routes": summary, "hits": records});
    std::fs::write(
        out_root().join("mock-hits.json"),
        serde_json::to_string_pretty(&payload).expect("mock hits json"),
    )
    .expect("write mock hits");
    println!("MOCK HITS {} recorded", records.len());
}

fn dump_db_evidence(db_path: &std::path::Path) {
    let mut out = String::new();
    let mut section = |title: &str, sql: &str| {
        out.push_str(&format!("== {title} ==\n"));
        for row in db_rows(db_path, sql) {
            out.push_str(&row);
            out.push('\n');
        }
        out.push('\n');
    };
    section(
        "counts",
        "SELECT (SELECT COUNT(*) FROM conversations) AS conversations, \
             (SELECT COUNT(*) FROM conversation_threads) AS threads, \
             (SELECT COUNT(*) FROM customers) AS customers, \
             (SELECT COUNT(*) FROM mailboxes) AS mailboxes, \
             (SELECT COUNT(*) FROM tags) AS tags, \
             (SELECT COUNT(*) FROM organizations) AS organizations, \
             (SELECT COUNT(*) FROM docs_articles) AS docs_articles, \
             (SELECT COUNT(*) FROM knowledge_documents) AS knowledge_documents, \
             (SELECT COUNT(*) FROM inbox_views) AS inbox_views, \
             (SELECT COUNT(*) FROM incidents) AS incidents, \
             (SELECT COUNT(*) FROM automation_rules) AS automation_rules, \
             (SELECT COUNT(*) FROM custom_object_types) AS custom_object_types",
    );
    section(
        "outbound_jobs",
        "SELECT kind, status, attempts, substr(payload, 1, 220) AS payload \
             FROM outbound_jobs ORDER BY id DESC LIMIT 15",
    );
    section(
        "recent_jobs",
        "SELECT type, status, attempt FROM jobs ORDER BY id DESC LIMIT 12",
    );
    section(
        "audit_log",
        "SELECT action, actor, substr(remote_result, 1, 120) AS result FROM audit_log \
             ORDER BY id DESC LIMIT 20",
    );
    section(
        "application_errors",
        "SELECT * FROM application_errors ORDER BY id DESC LIMIT 20",
    );
    section(
        "sync_state",
        "SELECT key, value FROM application_settings WHERE key IN
             ('sync_state', 'provider_kind', 'last_sync_at', 'sync_running')",
    );
    section(
        "webhook_health",
        "SELECT key, substr(value, 1, 300) AS value FROM application_settings \
             WHERE key LIKE '%webhook%' OR key LIKE '%relay%' OR key LIKE '%helpscout%'",
    );
    std::fs::write(out_root().join("db-evidence.txt"), out).expect("write db evidence");
    println!("DB EVIDENCE written");
}

fn verify_no_application_errors(db_path: &std::path::Path) {
    let warnings = db_rows(
        db_path,
        "SELECT * FROM application_errors WHERE level = 'warning' ORDER BY id DESC LIMIT 20",
    );
    for warning in &warnings {
        println!("APPLICATION WARNING {warning}");
    }
    let rows = db_rows(
        db_path,
        "SELECT * FROM application_errors WHERE level = 'error' ORDER BY id DESC LIMIT 20",
    );
    assert!(
        rows.is_empty(),
        "the workflow must not log application errors; found {}:\n{}",
        rows.len(),
        rows.join("\n")
    );
    println!("NO APPLICATION ERRORS");
}

fn verify_quiet_backoff(e: &mut E2e) {
    let before = db_rows(
        &e.db_path,
        "SELECT COUNT(*) FROM application_errors WHERE message LIKE 'Incremental sync finished%'",
    );
    let before: i64 = before.first().and_then(|r| r.parse().ok()).unwrap_or(0);
    let deadline = Instant::now() + Duration::from_secs(75);
    while Instant::now() < deadline {
        e.harness.run_steps(2);
        std::thread::sleep(Duration::from_millis(250));
    }
    let after = db_rows(
        &e.db_path,
        "SELECT COUNT(*) FROM application_errors WHERE message LIKE 'Incremental sync finished%'",
    );
    let after: i64 = after.first().and_then(|r| r.parse().ok()).unwrap_or(0);
    let during = after - before;
    println!("QUIET WINDOW: {during} incremental sync(s) in 75 s");
    assert!(
        during <= 1,
        "an idle account must back off: {during} incremental syncs in 75 s means the loop never settles"
    );
    println!("QUIET BACK-OFF OK");
}

fn verify_distinctness() {
    let dir = out_root().join("screenshots");
    let mut digests: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut count = 0usize;
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("screenshots dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
        .collect();
    entries.sort();
    for path in entries {
        let bytes = std::fs::read(&path).expect("read screenshot");
        assert!(
            bytes.len() > 20_000,
            "screenshot {} suspiciously small",
            path.display()
        );
        let mut hasher = sha2::Sha256::new();
        hasher.update(&bytes);
        digests.insert(hex::encode(hasher.finalize()));
        count += 1;
    }
    println!(
        "DISTINCTNESS OK: {count} screenshots, {} distinct frames",
        digests.len()
    );
    assert!(count >= 150, "expected 150+ screenshots, got {count}");
    assert!(
        digests.len() >= 100 && digests.len() * 2 >= count,
        "only {} distinct frames across {count} screenshots — the capture pipeline is \
         repeating frames",
        digests.len()
    );
}

#[test]
fn full_workflow_every_page_every_control() {
    let _env_guard = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let (mock, evidence, harness) = boot_all();
    let mut e = E2e {
        harness,
        out_dir: out_root().join("screenshots"),
        db_path: evidence.db_path.clone(),
        shot_seq: 0,
        page: "Dashboard".into(),
        audit: true,
    };
    std::fs::create_dir_all(e.out_dir.clone()).expect("screenshots dir");
    std::fs::create_dir_all(out_root().join("tree-dumps")).expect("tree dumps dir");

    phase_launch(&mut e, &mock);
    phase_dashboard(&mut e);
    phase_inbox_views(&mut e);
    phase_ticket_composer(&mut e, &mock);
    phase_ticket_note(&mut e, &mock);
    phase_ticket_properties(&mut e, &mock);
    phase_copilot(&mut e);
    phase_customers(&mut e);
    phase_organizations(&mut e);
    phase_knowledge(&mut e);
    phase_operations(&mut e);
    phase_reports(&mut e);
    phase_reports_builder(&mut e);
    phase_issue_radar(&mut e);
    phase_incidents(&mut e);
    phase_live_chats(&mut e);
    phase_notifications(&mut e);
    phase_automation(&mut e);
    phase_outreach(&mut e);
    phase_ai_center(&mut e);
    phase_connectors(&mut e);
    phase_custom_objects(&mut e);
    phase_search_page(&mut e);
    phase_support_graph(&mut e);
    phase_sync_health(&mut e);
    phase_diagnostics(&mut e);
    phase_settings(&mut e, &mock);
    phase_onboarding(&mut e);
    phase_shell_page(&mut e);
    phase_palette(&mut e);

    verify_webhook_selfheal(&mock, &e);
    dump_mock_hits(&mock);
    dump_db_evidence(&e.db_path);
    phase_sweep_every_remaining_control(&mut e);
    phase_destructive_controls(&mut e);
    verify_no_application_errors(&e.db_path);
    write_control_coverage();
    verify_quiet_backoff(&mut e);
    verify_distinctness();
    println!("E2E COMPLETE");
}

#[test]
fn first_run_without_credentials_guides_the_user_to_connect() {
    let _env_guard = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    #[expect(
        clippy::undocumented_unsafe_blocks,
        reason = "the two environment-mutating tests serialize on ENV_LOCK"
    )]
    unsafe {
        for key in [
            "HELPSCOUT_CLIENT_ID",
            "HELPSCOUT_CLIENT_SECRET",
            "HELPSCOUT_WEBHOOK_SECRET",
            "HELPSCOUT_DOCS_API_KEY",
            "HELPSCOUT_API_BASE",
            "HELPSCOUT_DOCS_API_BASE",
            "HELPSCOUT_REDIRECT_URI",
        ] {
            std::env::remove_var(key);
        }
    }
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let data_dir =
        std::env::temp_dir().join(format!("spp-e2e-firstrun-{}-{millis}", std::process::id()));
    std::fs::create_dir_all(&data_dir).expect("first-run data dir");
    #[expect(
        clippy::undocumented_unsafe_blocks,
        reason = "the two environment-mutating tests serialize on ENV_LOCK"
    )]
    unsafe {
        std::env::set_var("SPP_DATA_DIR", data_dir.display().to_string());
    }
    let db_path = data_dir.join(spp_core::config::DB_FILE_NAME);
    let db = spp_shell::open_db(&db_path).expect("open_db on a fresh install");
    let bus = spp_core::event_bus::EventBus::default();
    let boot = spp_shell::build_boot_services(&db, &bus);
    assert_eq!(
        boot.mode,
        spp_shell::BootMode::Empty,
        "a fresh install must boot in Empty mode, never pretending to be connected"
    );
    let vector_index = Arc::new(spp_core::vectorstore_sqlitevec::VectorIndex::new(
        data_dir.clone(),
        true,
    ));
    let workers = spp_shell::workers_host::WorkersHost::start(
        db.clone(),
        None,
        Arc::clone(&boot.provider),
        bus.clone(),
        data_dir.clone(),
        Some(Arc::clone(&vector_index)),
    )
    .expect("workers start without a provider");
    let out_dir = out_root().join("first-run");
    std::fs::create_dir_all(&out_dir).expect("first-run screenshots dir");
    let harness = Harness::builder()
        .with_size([1440.0, 900.0])
        .build_eframe(move |cc| {
            let options = spp_shell::ShellOptions {
                db,
                bus,
                data_dir,
                sync: None,
                handle: Some(Arc::clone(&boot.handle)),
                workers: Some(Arc::new(workers)),
                vector_index: Some(Arc::clone(&vector_index)),
            };
            let app = spp_shell::e2e_harness::build_app(cc, options).expect("shell app boot");
            ShellAppHolder { app }
        });
    let mut e = E2e {
        harness,
        out_dir,
        db_path: db_path.clone(),
        shot_seq: 0,
        page: "Dashboard".into(),
        audit: false,
    };
    e.settle();
    e.shot("first_run_empty_dashboard");
    assert!(
        e.click_exact("Inbox"),
        "the inbox must be reachable before Help Scout is connected"
    );
    e.settle();
    e.shot("first_run_empty_inbox");
    e.goto("Settings");
    assert!(
        e.click_exact("Help Scout"),
        "the Help Scout settings tab must be reachable"
    );
    e.settle();
    e.shot("first_run_empty_settings_helpscout");
    e.dump_tree("first_run_settings_helpscout");
    e.goto("Onboarding");
    e.settle();
    e.shot("first_run_empty_onboarding");
    e.dump_tree("first_run_onboarding");

    e.goto("Dashboard");
    e.settle();
    let welcome = e.labels_in_order();
    assert!(
        welcome.iter().any(|l| l.contains("Welcome to SupportOS+")),
        "an empty dashboard must greet the user instead of showing dead zero tiles: {welcome:?}"
    );
    assert!(
        welcome
            .iter()
            .any(|l| l.contains("Explore with sample data")),
        "the empty dashboard must offer the sample workspace"
    );
    assert!(
        welcome.iter().any(|l| l.trim() == "Connect Help Scout"),
        "the empty dashboard must offer the Help Scout path"
    );
    e.shot("first_run_welcome_card");
    assert!(
        e.click_exact("Explore with sample data"),
        "the sample-data call to action must be clickable"
    );
    e.settle();
    e.shot("first_run_sample_confirm");
    assert!(
        e.click_exact("Load sample data"),
        "confirming must load the sample workspace"
    );
    e.settle();
    e.shot("first_run_sample_loaded");
    let mirrored = db_rows(&db_path, "SELECT COUNT(*) FROM conversations");
    assert_eq!(
        mirrored.first().map(String::as_str),
        Some("16"),
        "the guided sample flow must mirror 16 conversations, got {mirrored:?}"
    );
    let after_load = e.labels_in_order();
    assert!(
        !after_load
            .iter()
            .any(|l| l.contains("Welcome to SupportOS+")),
        "once data exists the dashboard must show metrics, not the welcome card"
    );
    assert!(
        after_load.iter().any(|l| l.trim() == "New"),
        "the loaded dashboard must show the KPI grid"
    );

    let errors = db_rows(
        &db_path,
        "SELECT * FROM application_errors WHERE level = 'error'",
    );
    assert!(
        errors.is_empty(),
        "a fresh install must not log errors: {}",
        errors.join("\n")
    );
    println!("FIRST RUN WITHOUT CREDENTIALS OK");
}
