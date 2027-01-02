use rusqlite::Connection;

use crate::error::{Error, Result};
use crate::helpscout::{
    HsChat, HsChatParticipant, HsConversation, HsCustomer, HsCustomerEmail, HsMailbox,
    HsOrganization, HsTag, HsTeam, HsThread, HsThreadRecipient, HsUser,
};

const SETTINGS_KEY: &str = "sample_workspace";
pub(crate) const SAMPLE_ID_BASE: i64 = 8_500_000_000;
pub(crate) const SAMPLE_ID_MAX: i64 = 8_599_999_999;
const SAMPLE_SOURCE_NAME: &str = "Sample workspace";
pub const SAMPLE_TAG: &str = "sample";

pub struct SampleStats {
    pub conversations: usize,
    pub customers: usize,
    pub documents: usize,
    pub chats: usize,
    pub threads: usize,
}

impl SampleStats {
    pub fn summary(&self) -> String {
        format!(
            "loaded {} conversations ({} threads), {} customers, {} knowledge documents, {} live chats",
            self.conversations, self.threads, self.customers, self.documents, self.chats
        )
    }
}

pub struct SampleRemovalStats {
    pub conversations: usize,
    pub jobs: usize,
    pub tables_swept: usize,
}

fn iso(ts: jiff::Timestamp) -> String {
    crate::timefmt::rfc3339(ts)
}

fn days_ago(days: i64, hours: i64) -> String {
    minutes_ago((days.max(0) * 24 + hours.max(0)) * 60)
}

fn hours_ago(hours: i64) -> String {
    minutes_ago(hours.max(0) * 60)
}

fn minutes_ago(minutes: i64) -> String {
    let now = jiff::Timestamp::now();
    let shifted = now
        .checked_sub(jiff::Span::new().minutes(minutes.max(0)))
        .unwrap_or(now);
    iso(shifted)
}

pub fn is_loaded(conn: &Connection) -> bool {
    let Ok(flag) = crate::settings::get_string(conn, SETTINGS_KEY) else {
        return false;
    };
    if flag.as_deref() != Some("loaded") {
        return false;
    }
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM conversations WHERE remote_id BETWEEN ?1 AND ?2",
            rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX],
            |r| r.get(0),
        )
        .unwrap_or(0);
    count > 0
}

pub fn conversation_count(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM conversations WHERE remote_id BETWEEN ?1 AND ?2",
        rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

fn conversation_local(conn: &Connection, remote_id: i64) -> Option<i64> {
    conn.query_row(
        "SELECT id FROM conversations WHERE remote_id = ?1",
        rusqlite::params![remote_id],
        |r| r.get(0),
    )
    .ok()
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        rusqlite::params![table],
        |r| r.get::<_, i64>(0),
    )
    .is_ok()
}

fn tables_with_column(conn: &Connection, column: &str) -> Vec<String> {
    let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'") else {
        return Vec::new();
    };
    let names: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default();
    let shadow_suffixes = ["_data", "_idx", "_content", "_docsize", "_config"];
    names
        .into_iter()
        .filter(|name| {
            !name.starts_with("sqlite_")
                && !shadow_suffixes.iter().any(|suffix| name.ends_with(suffix))
        })
        .filter(|name| {
            conn.prepare(&format!("SELECT {column} FROM {name} LIMIT 1"))
                .is_ok()
        })
        .collect()
}

fn mailbox(i: i64, name: &str, email: &str, created: String) -> HsMailbox {
    HsMailbox {
        remote_id: SAMPLE_ID_BASE + 10_000 + i,
        name: name.to_string(),
        slug: Some(name.to_lowercase().replace(' ', "-")),
        email: Some(email.to_string()),
        created_at: Some(created.clone()),
        updated_at: Some(created),
    }
}

fn user(i: i64, first: &str, last: &str, email: &str, role: &str, created: String) -> HsUser {
    HsUser {
        remote_id: SAMPLE_ID_BASE + 20_000 + i,
        first_name: Some(first.to_string()),
        last_name: Some(last.to_string()),
        email: Some(email.to_string()),
        role: Some(role.to_string()),
        user_type: "team".to_string(),
        timezone: Some("America/New_York".to_string()),
        photo_url: None,
        initials: Some(format!(
            "{}{}",
            first.chars().next().unwrap_or('?'),
            last.chars().next().unwrap_or('?')
        )),
        mention: Some(format!(
            "{}{}",
            first.to_lowercase(),
            last.chars().next().unwrap_or('?').to_lowercase()
        )),
        job_title: Some("Support engineer".to_string()),
        phone: None,
        alternate_emails: Vec::new(),
        created_at: Some(created.clone()),
        updated_at: Some(created),
    }
}

fn org(i: i64, name: &str, domains: &[&str]) -> HsOrganization {
    HsOrganization {
        remote_id: SAMPLE_ID_BASE + 30_000 + i,
        name: name.to_string(),
        domains: domains.iter().map(|d| (*d).to_string()).collect(),
        created_at: Some(days_ago(60, 0)),
        updated_at: Some(days_ago(20, 0)),
        properties: Vec::new(),
    }
}

struct SampleCustomer {
    remote_id: i64,
    first: &'static str,
    last: &'static str,
    email: &'static str,
    organization: &'static str,
    organization_id: i64,
    job_title: &'static str,
}

fn customer_rows() -> Vec<SampleCustomer> {
    vec![
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_001,
            first: "Priya",
            last: "Patel",
            email: "priya.patel@northwind-logistics.test",
            organization: "Northwind Logistics",
            organization_id: SAMPLE_ID_BASE + 30_001,
            job_title: "Ops analyst",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_002,
            first: "Marcus",
            last: "Webb",
            email: "marcus.webb@acme.test",
            organization: "Acme Corp",
            organization_id: SAMPLE_ID_BASE + 30_002,
            job_title: "IT manager",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_003,
            first: "Elena",
            last: "Sokolova",
            email: "elena@globex.test",
            organization: "Globex Foods",
            organization_id: SAMPLE_ID_BASE + 30_003,
            job_title: "Warehouse lead",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_004,
            first: "Tom",
            last: "Nguyen",
            email: "tom.nguyen@initech.test",
            organization: "Initech",
            organization_id: SAMPLE_ID_BASE + 30_004,
            job_title: "Developer",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_005,
            first: "Sara",
            last: "Ibrahim",
            email: "sara.ibrahim@acme.test",
            organization: "Acme Corp",
            organization_id: SAMPLE_ID_BASE + 30_002,
            job_title: "Billing admin",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_006,
            first: "Jonas",
            last: "Weber",
            email: "jonas.weber@northwind-logistics.test",
            organization: "Northwind Logistics",
            organization_id: SAMPLE_ID_BASE + 30_001,
            job_title: "Fleet coordinator",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_007,
            first: "Amelie",
            last: "Laurent",
            email: "amelie@globex.test",
            organization: "Globex Foods",
            organization_id: SAMPLE_ID_BASE + 30_003,
            job_title: "Procurement",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_008,
            first: "Diego",
            last: "Fuentes",
            email: "diego.fuentes@initech.test",
            organization: "Initech",
            organization_id: SAMPLE_ID_BASE + 30_004,
            job_title: "QA engineer",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_009,
            first: "Hana",
            last: "Kim",
            email: "hana.kim@acme.test",
            organization: "Acme Corp",
            organization_id: SAMPLE_ID_BASE + 30_002,
            job_title: "Support lead",
        },
        SampleCustomer {
            remote_id: SAMPLE_ID_BASE + 40_010,
            first: "Oscar",
            last: "Lindqvist",
            email: "oscar@northwind-logistics.test",
            organization: "Northwind Logistics",
            organization_id: SAMPLE_ID_BASE + 30_001,
            job_title: "Dispatcher",
        },
    ]
}

struct SampleThread {
    kind: &'static str,
    body: &'static str,
    by_customer: bool,
    minutes_after_creation: i64,
}

struct SampleConversation {
    remote_id: i64,
    number: i64,
    kind: &'static str,
    subject: &'static str,
    preview: &'static str,
    status: &'static str,
    mailbox: i64,
    assignee: Option<i64>,
    customer: i64,
    priority: Option<&'static str>,
    created_hours_ago: i64,
    closed_hours_ago: Option<i64>,
    snoozed_hours: Option<i64>,
    state: Option<&'static str>,
    tags: &'static [&'static str],
    threads: Vec<SampleThread>,
}

fn sample_thread(
    kind: &'static str,
    body: &'static str,
    by_customer: bool,
    mins: i64,
) -> SampleThread {
    SampleThread {
        kind,
        body,
        by_customer,
        minutes_after_creation: mins,
    }
}

fn conversation_checkout_android() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_001,
        number: 9001,
        kind: "email",
        subject: "Checkout fails on Android 14",
        preview: "Since the 2.4 update the checkout screen crashes when Google Pay is enabled.",
        status: "active",
        mailbox: 0,
        assignee: Some(0),
        customer: 0,
        priority: Some("urgent"),
        created_hours_ago: 26,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("waiting-engineering"),
        tags: &["bug", "android", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Since the 2.4 update the checkout screen crashes when Google Pay is enabled. Stack trace attached in the beacon session.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Thanks for the report — I can reproduce it on a Pixel 8 with Android 14. Engineering is looking at the billing client handshake.",
                false,
                95,
            ),
            sample_thread(
                "email",
                "Any ETA? This blocks every order for our Android users.",
                true,
                220,
            ),
            sample_thread(
                "note",
                "Root cause candidate: Play Billing 7 response handled as v6. Patch in review.",
                false,
                260,
            ),
            sample_thread(
                "reply",
                "The fix is in review and will ship in 2.4.2. I will confirm here the moment it is live.",
                false,
                400,
            ),
        ],
    }
}

fn conversation_export_csv_timeout() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_002,
        number: 9002,
        kind: "email",
        subject: "Export to CSV times out for large teams",
        preview: "Exporting the last 90 days aborts at about 40k rows.",
        status: "active",
        mailbox: 0,
        assignee: Some(1),
        customer: 1,
        priority: Some("high"),
        created_hours_ago: 50,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("investigating"),
        tags: &["bug", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Exporting the last 90 days aborts at about 40k rows. The job stays 'running' forever after that.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Confirmed — the export worker hits the 5 minute limit. We are moving exports to a background job with a download link.",
                false,
                140,
            ),
            sample_thread("email", "Is there a workaround meanwhile?", true, 300),
            sample_thread(
                "reply",
                "You can split the range into 30 day windows for now; each window finishes in under a minute.",
                false,
                380,
            ),
        ],
    }
}

fn conversation_invite_teammates() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_003,
        number: 9003,
        kind: "email",
        subject: "How do I invite teammates?",
        preview: "I cannot find the invite button in the new settings layout.",
        status: "active",
        mailbox: 0,
        assignee: None,
        customer: 6,
        priority: None,
        created_hours_ago: 72,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("new"),
        tags: &["onboarding", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "I cannot find the invite button in the new settings layout. Where did it move?",
                true,
                0,
            ),
            sample_thread(
                "email",
                "Also — is there a seat limit on the Growth plan?",
                true,
                30,
            ),
        ],
    }
}

fn conversation_sso_login_loop() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_004,
        number: 9004,
        kind: "email",
        subject: "SSO login loop after password change",
        preview: "After the password change the SSO redirect bounces between two pages.",
        status: "active",
        mailbox: 0,
        assignee: Some(2),
        customer: 3,
        priority: Some("high"),
        created_hours_ago: 96,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("investigating"),
        tags: &["bug", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "After the password change the SSO redirect bounces between the IdP and the app forever.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Could you send the SAML response ID from the browser console? The relay state looks truncated on our side.",
                false,
                80,
            ),
            sample_thread("email", "Sent — the ID ends in 4f2c.", true, 150),
            sample_thread(
                "note",
                "RelayState exceeds the cookie limit when the return URL carries the full workspace path. Fix: shorten the state token.",
                false,
                200,
            ),
            sample_thread(
                "reply",
                "We found the cause — a cookie size limit. A fix is scheduled for 2.4.2.",
                false,
                340,
            ),
            sample_thread("email", "Great, please ping me when it lands.", true, 420),
        ],
    }
}

fn conversation_wayland_flicker() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_005,
        number: 9005,
        kind: "email",
        subject: "Dark mode flickers on Linux Wayland",
        preview: "Switching themes makes the whole window flash white for a frame.",
        status: "active",
        mailbox: 2,
        assignee: Some(0),
        customer: 9,
        priority: None,
        created_hours_ago: 118,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("waiting-customer"),
        tags: &["bug", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Switching themes makes the whole window flash white for a frame on GNOME Wayland.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Known rendering quirk — does it happen every toggle or only the first one?",
                false,
                90,
            ),
        ],
    }
}

fn conversation_webhook_retries() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_006,
        number: 9006,
        kind: "email",
        subject: "API rate limit for webhook retries?",
        preview: "Our gateway re-delivers on 5xx and we hit 429s during spikes.",
        status: "active",
        mailbox: 0,
        assignee: None,
        customer: 7,
        priority: None,
        created_hours_ago: 6,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("new"),
        tags: &["feature-request", SAMPLE_TAG],
        threads: vec![sample_thread(
            "email",
            "Our gateway re-delivers webhook events on any 5xx and we hit 429s during spikes. Is there a documented retry budget?",
            true,
            0,
        )],
    }
}

fn conversation_invoice_address() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_007,
        number: 9007,
        kind: "email",
        subject: "Invoice #2048 address correction",
        preview: "The VAT number on invoice 2048 is missing the country prefix.",
        status: "pending",
        mailbox: 1,
        assignee: Some(1),
        customer: 4,
        priority: None,
        created_hours_ago: 74,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("waiting-customer"),
        tags: &["billing", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "The VAT number on invoice 2048 is missing the country prefix, so accounting bounced it.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "I reissued the invoice with the corrected VAT ID — please confirm the new PDF looks right.",
                false,
                110,
            ),
            sample_thread("email", "Checking with accounting now.", true, 250),
        ],
    }
}

fn conversation_duplicate_refund() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_008,
        number: 9008,
        kind: "email",
        subject: "Refund for duplicate charge",
        preview: "Card was charged twice for the March renewal.",
        status: "pending",
        mailbox: 1,
        assignee: Some(3),
        customer: 8,
        priority: Some("high"),
        created_hours_ago: 120,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("waiting-customer"),
        tags: &["billing", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Our card was charged twice for the March renewal — statement shows two identical amounts.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "I see both charges. The duplicate is reversed; it takes 5-10 business days to appear.",
                false,
                100,
            ),
            sample_thread(
                "email",
                "Can you send a confirmation letter for our books?",
                true,
                210,
            ),
            sample_thread(
                "reply",
                "Confirmation letter attached to this thread.",
                false,
                240,
            ),
        ],
    }
}

fn conversation_push_delayed() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_009,
        number: 9009,
        kind: "chat",
        subject: "Mobile push notifications delayed",
        preview: "Push alerts arrive in batches, up to 20 minutes late.",
        status: "pending",
        mailbox: 2,
        assignee: Some(2),
        customer: 5,
        priority: None,
        created_hours_ago: 48,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: Some("waiting-engineering"),
        tags: &["android", "ios", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Push alerts arrive in batches, up to 20 minutes late, on both platforms.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "The push broker switches to batch mode under load. We are tuning the batching window.",
                false,
                120,
            ),
            sample_thread(
                "email",
                "Is there anything we can change on our side?",
                true,
                200,
            ),
        ],
    }
}

fn conversation_password_reset() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_010,
        number: 9010,
        kind: "email",
        subject: "Password reset email not arriving",
        preview: "Reset mails to our domain never arrive, not even in spam.",
        status: "closed",
        mailbox: 0,
        assignee: Some(0),
        customer: 1,
        priority: None,
        created_hours_ago: 8 * 24,
        closed_hours_ago: Some(7 * 24),
        snoozed_hours: None,
        state: None,
        tags: &["bug", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Reset mails to our domain never arrive, not even in spam. Other senders work.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Your SPF had a soft-fail for our relay. I walked your admin through the include record and the next test delivered.",
                false,
                60,
            ),
            sample_thread("email", "The test user received it. Thank you!", true, 300),
            sample_thread(
                "reply",
                "Marking this solved — reach out if it regresses.",
                false,
                320,
            ),
        ],
    }
}

fn conversation_card_update() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_011,
        number: 9011,
        kind: "email",
        subject: "Billing: update card details",
        preview: "The card on file expired and the renewal failed.",
        status: "closed",
        mailbox: 1,
        assignee: Some(1),
        customer: 4,
        priority: None,
        created_hours_ago: 9 * 24,
        closed_hours_ago: Some(8 * 24),
        snoozed_hours: None,
        state: None,
        tags: &["billing", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "The card on file expired and the renewal failed silently.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "I resent the payment link and the new card went through. Subscription re-activated.",
                false,
                90,
            ),
            sample_thread("email", "All good now, thanks.", true, 200),
        ],
    }
}

fn conversation_zendesk_import() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_012,
        number: 9012,
        kind: "email",
        subject: "Onboarding question about imports",
        preview: "Can we import tickets from Zendesk with attachments?",
        status: "closed",
        mailbox: 0,
        assignee: Some(3),
        customer: 2,
        priority: None,
        created_hours_ago: 10 * 24,
        closed_hours_ago: Some(9 * 24),
        snoozed_hours: None,
        state: None,
        tags: &["onboarding", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Can we import tickets from Zendesk with attachments preserved?",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Yes — attachments up to 20 MB each are carried over by the importer.",
                false,
                240,
            ),
            sample_thread(
                "email",
                "Ran the import overnight; everything came through. Took a while but it worked.",
                true,
                600,
            ),
        ],
    }
}

fn conversation_calendar_sync() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_013,
        number: 9013,
        kind: "email",
        subject: "Calendar sync missing events",
        preview: "Some all-day events never appear in the calendar view.",
        status: "closed",
        mailbox: 0,
        assignee: Some(2),
        customer: 5,
        priority: None,
        created_hours_ago: 12 * 24,
        closed_hours_ago: Some(11 * 24),
        snoozed_hours: None,
        state: None,
        tags: &["bug", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Some all-day events never appear in the calendar view.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Reproduced with multi-day events spanning a month boundary — we are fixing the range clamp.",
                false,
                150,
            ),
            sample_thread("email", "Any workaround?", true, 260),
            sample_thread(
                "reply",
                "Setting the event end to 23:59 instead of midnight avoids the clamp until the patch ships.",
                false,
                300,
            ),
            sample_thread(
                "email",
                "Workaround works, but please fix the real issue.",
                true,
                500,
            ),
        ],
    }
}

fn conversation_welcome_getting_started() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_014,
        number: 9014,
        kind: "email",
        subject: "Welcome and getting started",
        preview: "Looking forward to trying the workspace mirror.",
        status: "closed",
        mailbox: 0,
        assignee: None,
        customer: 9,
        priority: None,
        created_hours_ago: 14 * 24,
        closed_hours_ago: Some(13 * 24),
        snoozed_hours: None,
        state: None,
        tags: &[SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "Hi! Looking forward to trying the workspace mirror this week.",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Welcome aboard — the quick-start guide is in the Help Center and I am here if anything is unclear.",
                false,
                120,
            ),
        ],
    }
}

fn conversation_laptop_spam() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_015,
        number: 9015,
        kind: "email",
        subject: "WIN A FREE LAPTOP CLICK NOW",
        preview: "Congratulations!!! You have been selected...",
        status: "spam",
        mailbox: 0,
        assignee: None,
        customer: 2,
        priority: None,
        created_hours_ago: 20,
        closed_hours_ago: None,
        snoozed_hours: None,
        state: None,
        tags: &[SAMPLE_TAG],
        threads: vec![sample_thread(
            "email",
            "Congratulations!!! You have been selected to receive a brand new laptop...",
            true,
            0,
        )],
    }
}

fn conversation_trial_extension() -> SampleConversation {
    SampleConversation {
        remote_id: SAMPLE_ID_BASE + 50_016,
        number: 9016,
        kind: "email",
        subject: "Trial extension request",
        preview: "We need two more weeks to finish the pilot.",
        status: "active",
        mailbox: 1,
        assignee: Some(0),
        customer: 6,
        priority: None,
        created_hours_ago: 10,
        closed_hours_ago: None,
        snoozed_hours: Some(48),
        state: Some("waiting-customer"),
        tags: &["billing", SAMPLE_TAG],
        threads: vec![
            sample_thread(
                "email",
                "We need two more weeks to finish the pilot — can the trial be extended?",
                true,
                0,
            ),
            sample_thread(
                "reply",
                "Extended the trial by 14 days. I will check in on Friday.",
                false,
                45,
            ),
        ],
    }
}

fn conversations_arriving() -> Vec<SampleConversation> {
    vec![
        conversation_checkout_android(),
        conversation_export_csv_timeout(),
        conversation_invite_teammates(),
        conversation_sso_login_loop(),
        conversation_wayland_flicker(),
        conversation_webhook_retries(),
    ]
}

fn conversations_awaiting_reply() -> Vec<SampleConversation> {
    vec![
        conversation_invoice_address(),
        conversation_duplicate_refund(),
        conversation_push_delayed(),
    ]
}

fn conversations_resolved() -> Vec<SampleConversation> {
    vec![
        conversation_password_reset(),
        conversation_card_update(),
        conversation_zendesk_import(),
        conversation_calendar_sync(),
        conversation_welcome_getting_started(),
    ]
}

fn conversations_misc() -> Vec<SampleConversation> {
    vec![conversation_laptop_spam(), conversation_trial_extension()]
}

fn conversations() -> Vec<SampleConversation> {
    let mut all = conversations_arriving();
    all.extend(conversations_awaiting_reply());
    all.extend(conversations_resolved());
    all.extend(conversations_misc());
    all
}

fn load_sample_conversations(conn: &Connection, agent_remote: &[i64]) -> Result<(usize, usize)> {
    let mut thread_count = 0usize;
    let mut conv_count = 0usize;
    for conv in conversations() {
        let created_h = conv.created_hours_ago;
        let created = days_ago(created_h / 24, created_h % 24);
        let closed = conv.closed_hours_ago.map(|h| days_ago(h / 24, h % 24));
        let mailbox_remote = SAMPLE_ID_BASE + 10_000 + conv.mailbox;
        let assignee_remote = conv.assignee.map(|slot| agent_remote[slot as usize]);
        let hs = HsConversation {
            remote_id: conv.remote_id,
            number: conv.number,
            kind: Some(conv.kind.to_string()),
            source_type: Some(if conv.kind == "chat" { "chat" } else { "email" }.to_string()),
            source_via: Some("customer".to_string()),
            subject: Some(conv.subject.to_string()),
            preview: Some(conv.preview.to_string()),
            status: conv.status.to_string(),
            state: conv.state.map(|s| s.to_string()),
            mailbox_id: mailbox_remote,
            assignee_id: assignee_remote,
            assignee_type: assignee_remote.map(|_| "user".to_string()),
            assigned_team_id: None,
            customer_id: SAMPLE_ID_BASE + 40_001 + conv.customer,
            priority: conv.priority.map(|p| p.to_string()),
            created_at: Some(created.clone()),
            updated_at: Some(hours_ago(
                ((conv.threads.len() as i64 + 1) * 3 + 1) % 24 + 1,
            )),
            closed_at: closed,
            snoozed_until: conv.snoozed_hours.map(|h| {
                let now = jiff::Timestamp::now();
                iso(now.checked_add(jiff::Span::new().hours(h)).unwrap_or(now))
            }),
            thread_count: conv.threads.len() as i64,
            merged_into: None,
            tags: conv.tags.iter().map(|t| (*t).to_string()).collect(),
            custom_fields: Vec::new(),
        };
        crate::mirror::upsert_conversation(conn, &hs)?;
        let local = conversation_local(conn, conv.remote_id)
            .ok_or_else(|| Error::Config("sample conversation did not persist".to_string()))?;
        conv_count += 1;
        for t in &conv.threads {
            let remote_thread = SAMPLE_ID_BASE + 60_000 + thread_count as i64 + 1;
            let created_at = minutes_ago(created_h * 60 + t.minutes_after_creation);
            let thread = HsThread {
                remote_id: remote_thread,
                conversation_id: conv.remote_id,
                kind: t.kind.to_string(),
                status: Some("replied".to_string()),
                state: Some("published".to_string()),
                body: Some(t.body.to_string()),
                created_by_customer_id: t
                    .by_customer
                    .then(|| SAMPLE_ID_BASE + 40_001 + conv.customer),
                created_by_user_id: (!t.by_customer && t.kind != "note").then(|| {
                    conv.assignee
                        .map(|slot| agent_remote[slot as usize])
                        .unwrap_or(agent_remote[0])
                }),
                created_by_system_user_id: (!t.by_customer && t.kind == "note")
                    .then(|| agent_remote[conv.assignee.unwrap_or(0) as usize]),
                assigned_to_id: None,
                created_at: Some(created_at),
                to: vec![HsThreadRecipient {
                    id: None,
                    email: Some(format!("customer{}@sample.test", conv.customer + 1)),
                }],
                cc: Vec::new(),
                attachments: Vec::new(),
                scheduled_for: None,
            };
            upsert_sample_thread(conn, local, &thread)?;
            thread_count += 1;
        }
    }
    Ok((conv_count, thread_count))
}

fn upsert_sample_thread(conn: &Connection, conversation_local: i64, t: &HsThread) -> Result<()> {
    crate::sync_engine::upsert_thread(conn, conversation_local, t)
}

fn index_sample_threads_fts(conn: &Connection) -> Result<()> {
    if !table_exists(conn, "fts_threads") {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO fts_threads (body, thread_id, conversation_id)
         SELECT t.body_text, t.id, t.conversation_id FROM conversation_threads t
          WHERE t.conversation_id IN (SELECT id FROM conversations
                                       WHERE remote_id BETWEEN ?1 AND ?2)
            AND t.body_text IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM fts_threads f WHERE f.thread_id = t.id)",
        rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX],
    )?;
    Ok(())
}

fn load_sample_ratings(conn: &Connection) -> Result<usize> {
    let rows: [(i64, &str, &str); 5] = [
        (SAMPLE_ID_BASE + 50_010, "great", "Very quick help, thanks!"),
        (SAMPLE_ID_BASE + 50_011, "great", ""),
        (
            SAMPLE_ID_BASE + 50_012,
            "okay",
            "Resolved, but it took a while.",
        ),
        (
            SAMPLE_ID_BASE + 50_013,
            "not-good",
            "Still seeing gaps in the calendar.",
        ),
        (SAMPLE_ID_BASE + 50_014, "great", ""),
    ];
    let mut inserted = 0usize;
    for (i, (conv_remote, rating, comment)) in rows.into_iter().enumerate() {
        let Some(conv_local) = conversation_local(conn, conv_remote) else {
            continue;
        };
        let already: i64 = conn.query_row(
            "SELECT COUNT(*) FROM ratings WHERE remote_id = ?1",
            rusqlite::params![SAMPLE_ID_BASE + 70_000 + i as i64],
            |r| r.get(0),
        )?;
        if already == 0 {
            conn.execute(
                "INSERT INTO ratings (remote_id, conversation_id, rating, comments, remote_created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    SAMPLE_ID_BASE + 70_000 + i as i64,
                    conv_local,
                    rating,
                    if comment.is_empty() { None } else { Some(comment) },
                    days_ago(6, i as i64)
                ],
            )?;
        }
        inserted += 1;
    }
    Ok(inserted)
}

fn load_sample_chats(conn: &Connection) -> Result<usize> {
    let open_chat = HsChat {
        id: "sample-chat-001".to_string(),
        beacon_id: Some("sample-beacon".to_string()),
        mailbox_id: SAMPLE_ID_BASE + 10_000,
        customer: Some(HsChatParticipant {
            remote_id: SAMPLE_ID_BASE + 40_001,
            first: Some("Priya".to_string()),
            last: Some("Patel".to_string()),
            email: Some("priya.patel@northwind-logistics.test".to_string()),
        }),
        assignee: Some(HsChatParticipant {
            remote_id: SAMPLE_ID_BASE + 20_001,
            first: Some("Ava".to_string()),
            last: Some("Mercer".to_string()),
            email: Some("ava@sample.test".to_string()),
        }),
        state: "open".to_string(),
        preview: Some("The app crashed when I upload a photo — here is the screen".to_string()),
        created_at: Some(minutes_ago(35)),
        ended_at: None,
        conversation_remote_id: None,
        events: Vec::new(),
    };
    crate::chats::store_fetched_chat(conn, &open_chat)?;
    let ended_chat = HsChat {
        id: "sample-chat-002".to_string(),
        beacon_id: Some("sample-beacon".to_string()),
        mailbox_id: SAMPLE_ID_BASE + 10_000,
        customer: Some(HsChatParticipant {
            remote_id: SAMPLE_ID_BASE + 40_002,
            first: Some("Marcus".to_string()),
            last: Some("Webb".to_string()),
            email: Some("marcus.webb@acme.test".to_string()),
        }),
        assignee: Some(HsChatParticipant {
            remote_id: SAMPLE_ID_BASE + 20_002,
            first: Some("Liam".to_string()),
            last: Some("Chen".to_string()),
            email: Some("liam@sample.test".to_string()),
        }),
        state: "ended".to_string(),
        preview: Some("Ended — answered in chat".to_string()),
        created_at: Some(days_ago(1, 4)),
        ended_at: Some(days_ago(1, 2)),
        conversation_remote_id: None,
        events: Vec::new(),
    };
    crate::chats::store_fetched_chat(conn, &ended_chat)?;
    Ok(2)
}

fn load_sample_saved_replies(conn: &Connection) -> Result<usize> {
    let greeting = crate::helpscout::HsSavedReply {
        remote_id: SAMPLE_ID_BASE + 80_001,
        name: "Greeting".to_string(),
        preview: Some("Hi {name}, thanks for reaching out".to_string()),
        text: Some("Hi {name},\n\nThanks for reaching out — I will take a look right away and get back to you shortly.\n\nBest,\nThe Support team".to_string()),
    };
    let followup = crate::helpscout::HsSavedReply {
        remote_id: SAMPLE_ID_BASE + 80_002,
        name: "Follow-up".to_string(),
        preview: Some("Quick check-in on your ticket".to_string()),
        text: Some("Hi {name},\n\nQuick check-in — did the last suggestion solve it? If not, tell me what you see and I will dig deeper.\n\nBest,\nThe Support team".to_string()),
    };
    crate::sync_engine::upsert_saved_reply(conn, None, &greeting)?;
    crate::sync_engine::upsert_saved_reply(conn, None, &followup)?;
    Ok(2)
}

fn load_sample_knowledge(conn: &Connection) -> Result<usize> {
    let docs: [(&str, &str); 6] = [
        (
            "Getting started with SupportOS+",
            "# Getting started\n\nSupportOS+ mirrors your Help Scout workspace into a local SQLite database. Connect credentials in Settings, run the initial sync, and every page fills with your own history.\n\n## First steps\n\n1. Add credentials in Settings → Help Scout.\n2. Run the initial sync from Onboarding or Sync Health.\n3. Watch the mirror counters climb in the header pill.",
        ),
        (
            "Inviting teammates",
            "# Inviting teammates\n\nTeammates are invited from Help Scout itself; SupportOS+ mirrors users read-only. Assignments, mentions and workload view all resolve against the mirrored user list.\n\n## Mentions\n\nType @ followed by a name in a note to mention a teammate; mentions create notifications.",
        ),
        (
            "Importing tickets from another help desk",
            "# Importing tickets\n\nThe importer carries conversations, customers and attachments (up to 20 MB each) from a CSV export. Run it from Settings → Backups & export → Import.\n\n## Scheduling\n\nLarge imports run as background jobs; the Operations page shows progress and retries.",
        ),
        (
            "API keys and scopes",
            "# API keys\n\nCreate a Help Scout app in the developer portal, then store the client ID and secret in Settings → Help Scout. The app requests only the scopes it needs: conversations, customers, tags and mailboxes.\n\n## Webhooks\n\nRegister the webhook URL shown in Settings; the app self-heals a stale registration on the next check.",
        ),
        (
            "Billing and plans FAQ",
            "# Billing FAQ\n\n**How is a seat counted?** Every mirrored user with a login counts as one seat.\n\n**Can I export invoices?** Yes — Settings → Backups & export lists every issued invoice as a PDF.\n\n**Refunds?** Duplicated charges are reversed within 5-10 business days.",
        ),
        (
            "Troubleshooting sync",
            "# Troubleshooting sync\n\nIf the header pill shows a stale age:\n\n1. Open Sync Health and press Check now.\n2. Look at recent runs for HTTP errors.\n3. Check Diagnostics for the listener state.\n\nThe Connection Doctor in Settings → Help Scout verifies the whole chain end to end.",
        ),
    ];
    let values: Vec<serde_json::Value> = docs
        .iter()
        .map(|(title, content)| {
            serde_json::json!({ "title": title, "content": content, "format": "markdown" })
        })
        .collect();
    let results =
        crate::knowledge_store::import_manual(conn, SAMPLE_SOURCE_NAME, &values, "customer_safe")?;
    Ok(results.len())
}

fn load_sample_notifications(conn: &Connection) -> Result<usize> {
    let conv_remote = SAMPLE_ID_BASE + 50_001;
    let Some(conv_local) = conversation_local(conn, conv_remote) else {
        return Ok(0);
    };
    let number: i64 = conn
        .query_row(
            "SELECT number FROM conversations WHERE id = ?1",
            rusqlite::params![conv_local],
            |r| r.get(0),
        )
        .unwrap_or(9001);
    let assigned = crate::notifications::record_notification(
        conn,
        None,
        &crate::notifications::NotificationInput {
            notification_type: crate::catalog::NotificationType::TicketAssigned,
            severity: Some("info"),
            title: "Sample: checkout ticket assigned to Ava".to_string(),
            body: Some("Ava Mercer took the urgent Android checkout report.".to_string()),
            payload: None,
            dedup_key: String::new(),
            target_user_local_id: None,
            actor_user_local_id: None,
            conversation_id: Some(conv_local),
            conversation_number: Some(number),
            customer_local_id: None,
            issue_id: None,
            campaign_id: None,
            job_id: None,
            side_thread_id: None,
        },
    )?;
    let replied = crate::notifications::record_notification(
        conn,
        None,
        &crate::notifications::NotificationInput {
            notification_type: crate::catalog::NotificationType::CustomerReplied,
            severity: Some("info"),
            title: "Sample: Priya replied in chat".to_string(),
            body: Some("The app crashed when I upload a photo — here is the screen".to_string()),
            payload: None,
            dedup_key: String::new(),
            target_user_local_id: None,
            actor_user_local_id: None,
            conversation_id: Some(conv_local),
            conversation_number: Some(number),
            customer_local_id: None,
            issue_id: None,
            campaign_id: None,
            job_id: None,
            side_thread_id: None,
        },
    )?;
    Ok(usize::from(assigned.is_some()) + usize::from(replied.is_some()))
}

fn load_reference_tables(conn: &Connection) -> Result<Vec<i64>> {
    let base = days_ago(60, 0);
    crate::mirror::upsert_mailbox(
        conn,
        &mailbox(0, "Support", "support@sample.test", base.clone()),
    )?;
    crate::mirror::upsert_mailbox(
        conn,
        &mailbox(1, "Billing", "billing@sample.test", base.clone()),
    )?;
    crate::mirror::upsert_mailbox(
        conn,
        &mailbox(2, "Mobile App", "mobile@sample.test", base.clone()),
    )?;
    let agents: [(&str, &str, &str); 4] = [
        ("Ava", "Mercer", "ava@sample.test"),
        ("Liam", "Chen", "liam@sample.test"),
        ("Noor", "Haddad", "noor@sample.test"),
        ("Diego", "Costa", "diego@sample.test"),
    ];
    let mut agent_remote = Vec::with_capacity(agents.len());
    for (i, (first, last, email)) in agents.iter().enumerate() {
        let u = user(
            i as i64 + 1,
            first,
            last,
            email,
            if i == 0 { "owner" } else { "user" },
            days_ago(90, 0),
        );
        crate::mirror::upsert_user(conn, &u)?;
        agent_remote.push(u.remote_id);
    }
    crate::mirror::upsert_team(
        conn,
        &HsTeam {
            remote_id: SAMPLE_ID_BASE + 21_000,
            name: "Tier 1".to_string(),
            member_user_ids: agent_remote.clone(),
        },
    )?;
    let tags: [(&str, &str); 8] = [
        ("bug", "ef4444"),
        ("billing", "eab308"),
        ("onboarding", "38bdf8"),
        ("feature-request", "a78bfa"),
        ("urgent", "f97316"),
        ("android", "22c55e"),
        ("ios", "0ea5e9"),
        (SAMPLE_TAG, "7c3aed"),
    ];
    for (i, (name, color)) in tags.iter().enumerate() {
        crate::mirror::upsert_tag(
            conn,
            &HsTag {
                remote_id: SAMPLE_ID_BASE + 22_000 + i as i64,
                name: (*name).to_string(),
                slug: Some((*name).to_string()),
                color: Some((*color).to_string()),
                ticket_count: None,
                created_at: Some(base.clone()),
                updated_at: Some(base.clone()),
            },
        )?;
    }
    let orgs: [(&str, &[&str]); 4] = [
        ("Northwind Logistics", &["northwind-logistics.test"]),
        ("Acme Corp", &["acme.test"]),
        ("Globex Foods", &["globex.test"]),
        ("Initech", &["initech.test"]),
    ];
    for (i, (name, domains)) in orgs.iter().enumerate() {
        crate::sync_engine::upsert_organization(conn, &org(i as i64 + 1, name, domains))?;
    }
    Ok(agent_remote)
}

fn load_customers(conn: &Connection) -> Result<usize> {
    let mut customer_count = 0usize;
    for c in customer_rows() {
        let hs = HsCustomer {
            remote_id: c.remote_id,
            first_name: Some(c.first.to_string()),
            last_name: Some(c.last.to_string()),
            email: Some(c.email.to_string()),
            organization: Some(c.organization.to_string()),
            job_title: Some(c.job_title.to_string()),
            phone: None,
            created_at: Some(days_ago(45, 0)),
            updated_at: Some(days_ago(2, 0)),
            photo_url: None,
            organization_id: Some(c.organization_id),
            background: None,
            age: None,
            gender: None,
            location: None,
            emails: vec![HsCustomerEmail {
                value: Some(c.email.to_string()),
                kind: Some("work".to_string()),
            }],
            phones: Vec::new(),
            chats: Vec::new(),
            websites: Vec::new(),
            social_profiles: Vec::new(),
            address: None,
            properties: Vec::new(),
        };
        crate::mirror::upsert_customer(conn, &hs)?;
        customer_count += 1;
    }
    Ok(customer_count)
}

pub fn load(conn: &Connection) -> Result<SampleStats> {
    if is_loaded(conn) {
        return Err(Error::Config(
            "the sample workspace is already loaded".to_string(),
        ));
    }
    remove_sample_band(conn)?;
    let agent_remote = load_reference_tables(conn)?;
    let customer_count = load_customers(conn)?;
    let (conv_count, thread_count) = load_sample_conversations(conn, &agent_remote)?;
    load_sample_ratings(conn)?;
    index_sample_threads(conn)?;
    let chats = load_sample_chats(conn)?;
    load_sample_saved_replies(conn)?;
    let docs = load_sample_knowledge(conn)?;
    load_sample_notifications(conn)?;
    crate::settings::set_string(conn, SETTINGS_KEY, "loaded")?;
    Ok(SampleStats {
        conversations: conv_count,
        customers: customer_count,
        documents: docs,
        chats,
        threads: thread_count,
    })
}

fn index_sample_threads(conn: &Connection) -> Result<()> {
    index_sample_threads_fts(conn)
}

pub fn remove(conn: &Connection) -> Result<SampleRemovalStats> {
    let stats = remove_sample_band(conn)?;
    crate::settings::set_string(conn, SETTINGS_KEY, "removed")?;
    Ok(stats)
}

struct BandIds {
    conversation_locals: Vec<i64>,
    customer_locals: Vec<i64>,
}

fn sample_band_ids(conn: &Connection) -> Result<BandIds> {
    let conversation_locals: Vec<i64> = {
        let mut stmt =
            conn.prepare("SELECT id FROM conversations WHERE remote_id BETWEEN ?1 AND ?2")?;
        let rows = stmt.query_map(rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX], |r| {
            r.get(0)
        })?;
        rows.filter_map(|r| r.ok()).collect()
    };
    let customer_locals: Vec<i64> = {
        let mut stmt =
            conn.prepare("SELECT id FROM customers WHERE remote_id BETWEEN ?1 AND ?2")?;
        let rows = stmt.query_map(rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX], |r| {
            r.get(0)
        })?;
        rows.filter_map(|r| r.ok()).collect()
    };
    Ok(BandIds {
        conversation_locals,
        customer_locals,
    })
}

fn sweep_tables_with_column(
    conn: &Connection,
    column: &str,
    ids: &[i64],
) -> Result<(usize, usize)> {
    let mut swept_tables = 0usize;
    let mut removed_jobs = 0usize;
    if ids.is_empty() {
        return Ok((swept_tables, removed_jobs));
    }
    let placeholders = ids
        .iter()
        .map(|_| "?".to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let params: Vec<&dyn rusqlite::ToSql> =
        ids.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
    for table in tables_with_column(conn, column) {
        if table == "conversations" || table == "customers" || table == "ratings" {
            continue;
        }
        let mut stmt = conn.prepare(&format!(
            "DELETE FROM {table} WHERE {column} IN ({placeholders})"
        ))?;
        let removed = stmt.execute(params.as_slice())?;
        if table == "outbound_jobs" {
            removed_jobs += removed;
        }
        swept_tables += usize::from(removed > 0);
    }
    Ok((swept_tables, removed_jobs))
}

fn delete_band_rows(conn: &Connection, table: &str, column: &str) -> Result<()> {
    let mut stmt = conn.prepare(&format!(
        "DELETE FROM {table} WHERE {column} BETWEEN ?1 AND ?2"
    ))?;
    stmt.execute(rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX])?;
    Ok(())
}

fn remove_sample_band(conn: &Connection) -> Result<SampleRemovalStats> {
    let band = sample_band_ids(conn)?;
    let conv_count = band.conversation_locals.len();
    let (mut swept_tables, removed_jobs) =
        sweep_tables_with_column(conn, "conversation_id", &band.conversation_locals)?;
    let (swept_remote, remote_jobs) = sweep_conversation_remote(conn)?;
    swept_tables += swept_remote;
    let removed_jobs = removed_jobs + remote_jobs;
    if !band.conversation_locals.is_empty() {
        let placeholders = band
            .conversation_locals
            .iter()
            .map(|_| "?".to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let params: Vec<&dyn rusqlite::ToSql> = band
            .conversation_locals
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        let mut stmt = conn.prepare(&format!(
            "DELETE FROM conversations WHERE id IN ({placeholders})"
        ))?;
        stmt.execute(params.as_slice())?;
    }
    delete_orphan_threads(conn)?;
    for table in ["customers", "ratings"] {
        delete_band_rows(conn, table, "remote_id")?;
    }
    let (swept_customer, _) = sweep_tables_with_column(conn, "customer_id", &band.customer_locals)?;
    swept_tables += swept_customer;
    for table in [
        "mailboxes",
        "users",
        "teams",
        "tags",
        "organizations",
        "saved_replies",
    ] {
        if !table_exists(conn, table) {
            continue;
        }
        delete_band_rows(conn, table, "remote_id")?;
    }
    if table_exists(conn, "beacon_chats") {
        let mut stmt =
            conn.prepare("DELETE FROM beacon_chats WHERE chat_id LIKE 'sample-chat-%'")?;
        stmt.execute([])?;
        if table_exists(conn, "beacon_chat_messages") {
            let mut stmt = conn
                .prepare("DELETE FROM beacon_chat_messages WHERE chat_id LIKE 'sample-chat-%'")?;
            stmt.execute([])?;
        }
    }
    remove_sample_knowledge(conn)?;
    Ok(SampleRemovalStats {
        conversations: conv_count,
        jobs: removed_jobs,
        tables_swept: swept_tables,
    })
}

fn sweep_conversation_remote(conn: &Connection) -> Result<(usize, usize)> {
    let mut swept_tables = 0usize;
    let mut removed_jobs = 0usize;
    for table in tables_with_column(conn, "conversation_remote_id") {
        let mut stmt = conn.prepare(&format!(
            "DELETE FROM {table} WHERE conversation_remote_id BETWEEN ?1 AND ?2"
        ))?;
        let removed = stmt.execute(rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX])?;
        if table == "outbound_jobs" {
            removed_jobs += removed;
        }
        swept_tables += usize::from(removed > 0);
    }
    Ok((swept_tables, removed_jobs))
}

fn delete_orphan_threads(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare(
        "DELETE FROM conversation_threads WHERE conversation_id NOT IN
             (SELECT id FROM conversations) AND remote_id BETWEEN ?1 AND ?2",
    )?;
    stmt.execute(rusqlite::params![SAMPLE_ID_BASE, SAMPLE_ID_MAX])?;
    Ok(())
}

fn remove_sample_knowledge(conn: &Connection) -> Result<()> {
    let source_id: Option<i64> = conn
        .prepare("SELECT id FROM knowledge_sources WHERE name = ?1")
        .and_then(|mut stmt| stmt.query_row(rusqlite::params![SAMPLE_SOURCE_NAME], |r| r.get(0)))
        .ok();
    let Some(source_id) = source_id else {
        return Ok(());
    };
    conn.execute(
        "DELETE FROM docs_chunks WHERE article_id IN
             (SELECT id FROM knowledge_documents WHERE source_id = ?1)",
        rusqlite::params![source_id],
    )?;
    conn.execute(
        "DELETE FROM knowledge_chunks WHERE document_id IN
             (SELECT id FROM knowledge_documents WHERE source_id = ?1)",
        rusqlite::params![source_id],
    )?;
    conn.execute(
        "DELETE FROM knowledge_documents WHERE source_id = ?1",
        rusqlite::params![source_id],
    )?;
    conn.execute(
        "DELETE FROM knowledge_sources WHERE id = ?1",
        rusqlite::params![source_id],
    )?;
    Ok(())
}
