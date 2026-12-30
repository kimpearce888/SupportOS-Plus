#![cfg(feature = "kittest-ui")]

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spp_core::db::DbHandle;
use spp_core::event_bus::EventBus;
use spp_shell::design;
use spp_shell::pages::inbox::InboxPage;

struct InboxPageState {
    installed: bool,
    page: InboxPage,
    db: DbHandle,
    bus: EventBus,
}

fn seeded_page() -> (InboxPage, DbHandle, EventBus) {
    let mut conn = rusqlite::Connection::open_in_memory().expect("in-memory db");
    spp_core::bootstrap::apply_all(&mut conn).expect("bootstrap");
    seed_users(&conn);
    seed_mailboxes(&conn);
    seed_customers(&conn);
    seed_conversation(
        &conn,
        1,
        "Export broken",
        "active",
        "email",
        1,
        5,
        9,
        "2026-02-16T10:10:00.000Z",
    );
    seed_conversation(
        &conn,
        2,
        "Billing address update",
        "pending",
        "email",
        2,
        6,
        10,
        "2026-02-16T09:52:00.000Z",
    );
    seed_conversation(
        &conn,
        3,
        "Chat: login loop",
        "active",
        "chat",
        1,
        0,
        9,
        "2026-02-16T09:31:00.000Z",
    );
    seed_conversation(
        &conn,
        4,
        "Refund for duplicate charge",
        "active",
        "email",
        2,
        5,
        10,
        "2026-02-16T09:05:00.000Z",
    );
    seed_conversation(
        &conn,
        5,
        "Data export format question",
        "closed",
        "email",
        1,
        6,
        9,
        "2026-02-15T18:44:00.000Z",
    );
    seed_conversation(
        &conn,
        6,
        "Mobile app crashes on start",
        "pending",
        "chat",
        1,
        5,
        9,
        "2026-02-14T08:12:00.000Z",
    );
    for (id, at) in [
        (2i64, "2026-02-16T09:50:00.000Z"),
        (3, "2026-02-16T09:29:00.000Z"),
        (4, "2026-02-16T09:03:00.000Z"),
        (5, "2026-02-15T18:40:00.000Z"),
        (6, "2026-02-14T08:10:00.000Z"),
    ] {
        seed_thread(
            &conn,
            id,
            "customer_message",
            "customer",
            None,
            Some(9),
            "Opening message from the customer.",
            at,
        );
    }
    seed_thread(
        &conn,
        1,
        "customer_message",
        "customer",
        None,
        Some(9),
        "The export button does nothing on the dashboard — I click Export and nothing happens.",
        "2026-02-16T09:41:00.000Z",
    );
    seed_thread(
        &conn,
        1,
        "reply",
        "user",
        Some(5),
        None,
        "Thanks for the report — reproducing now. Could you share the report id?",
        "2026-02-16T09:45:00.000Z",
    );
    seed_thread(
        &conn,
        1,
        "note",
        "user",
        Some(5),
        None,
        "Likely the v2 export path — flagged for the data track.",
        "2026-02-16T09:46:00.000Z",
    );
    seed_thread(
        &conn,
        1,
        "ai_draft",
        "Support AI",
        None,
        None,
        "Draft: this matches the known export regression fixed in v1.8.4.",
        "2026-02-16T09:47:00.000Z",
    );

    conn.execute(
        "INSERT INTO inbox_fields (remote_id, mailbox_id, name, type, sort_order)
         VALUES (21, (SELECT id FROM mailboxes WHERE remote_id = 101), 'Severity',
                 'single-line-list', 0)",
        [],
    )
    .expect("inbox field");
    conn.execute(
        "INSERT INTO inbox_field_options (remote_id, field_id, label, sort_order)
         VALUES (31, (SELECT id FROM inbox_fields WHERE remote_id = 21), 'High', 0),
                (32, (SELECT id FROM inbox_fields WHERE remote_id = 21), 'Low', 1)",
        [],
    )
    .expect("field options");
    conn.execute(
        "INSERT INTO conversation_field_values (conversation_id, field_id, value, text)
         VALUES ((SELECT id FROM conversations WHERE id = 1),
                 (SELECT id FROM inbox_fields WHERE remote_id = 21), '31', 'High')",
        [],
    )
    .expect("field values");
    conn.execute(
        "INSERT INTO conversation_threads (conversation_id, type, body_text, from_type,
             created_by_user_id, created_at, remote_id, state, scheduled_for)
         VALUES (1, 'reply', 'Thanks — I will follow up on the export bug tomorrow morning.',
                 'user', 5, '2026-02-16T09:48:00.000Z', 5005, 'scheduled',
                 '2026-02-17T09:00:00Z')",
        [],
    )
    .expect("scheduled thread");

    let db = DbHandle::new(conn);
    let mut page = InboxPage::new();
    page.select(&db, 1);
    (page, db, EventBus::new(8))
}

fn seed_users(conn: &rusqlite::Connection) {
    conn.execute(
        "INSERT INTO users (id, remote_id, first_name, last_name, email, mention)
         VALUES (5, 505, 'Ada', 'Lovelace', 'ada@example.com', 'ada'),
                (6, 506, 'Grace', 'Hopper', 'grace@example.com', NULL)",
        [],
    )
    .expect("users");
}

fn seed_mailboxes(conn: &rusqlite::Connection) {
    conn.execute(
        "INSERT INTO mailboxes (id, remote_id, name, email)
         VALUES (1, 101, 'Support', 'support@example.com'),
                (2, 102, 'Billing', 'billing@example.com')",
        [],
    )
    .expect("mailboxes");
}

fn seed_customers(conn: &rusqlite::Connection) {
    conn.execute(
        "INSERT INTO customers (id, remote_id, first_name, last_name, email)
         VALUES (9, 909, 'Kim', 'Pearce', 'kim@example.com'),
                (10, 910, 'Ada', 'Customer', 'adac@example.com')",
        [],
    )
    .expect("customers");
    conn.execute(
        "INSERT INTO customer_emails (customer_id, value, type)
         VALUES (9, 'kim@example.com', 'work'),
                (10, 'adac@example.com', 'work')",
        [],
    )
    .expect("customer emails");
}

#[allow(clippy::too_many_arguments)]
fn seed_conversation(
    conn: &rusqlite::Connection,
    id: i64,
    subject: &str,
    status: &str,
    channel: &str,
    mailbox_id: i64,
    assignee_id: i64,
    customer_id: i64,
    at: &str,
) {
    conn.execute(
        "INSERT INTO conversations (id, remote_id, number, subject, preview, status, type,
             mailbox_local_id, assignee_local_id, customer_local_id, priority,
             created_at, updated_at, closed_at, first_customer_message_at, local_created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                 CASE WHEN ?9 = 0 THEN NULL ELSE ?9 END,
                 ?10, 'none', ?11, ?11,
                 CASE WHEN ?6 = 'closed' THEN ?11 ELSE NULL END,
                 ?11, ?11)",
        rusqlite::params![
            id,
            1000 + id,
            500 + id,
            subject,
            format!("{subject} preview"),
            status,
            channel,
            mailbox_id,
            assignee_id,
            customer_id,
            at,
        ],
    )
    .expect("conversation");
}

#[allow(clippy::too_many_arguments)]
fn seed_thread(
    conn: &rusqlite::Connection,
    conversation_id: i64,
    kind: &str,
    from_type: &str,
    created_by_user_id: Option<i64>,
    created_by_customer_id: Option<i64>,
    body: &str,
    at: &str,
) {
    conn.execute(
        "INSERT INTO conversation_threads (conversation_id, type, body_text, from_type, state,
             created_by_user_id, created_by_customer_id, created_at)
         VALUES (?1, ?2, ?3, ?4, 'published', ?5, ?6, ?7)",
        rusqlite::params![
            conversation_id,
            kind,
            body,
            from_type,
            created_by_user_id,
            created_by_customer_id,
            at,
        ],
    )
    .expect("thread");
}

fn render_inbox_page(dark: bool, width: f32, name: &str) {
    let (page, db, bus) = seeded_page();
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .with_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        })
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_inbox_page(ui, |ui| {
                    s.page.ui(ui, &s.db, &s.bus, None);
                });
            },
            InboxPageState {
                installed: false,
                page,
                db,
                bus,
            },
        );
    h.run_ok();
    h.snapshot(name);
}

fn seeded_page_overflow() -> (InboxPage, DbHandle, EventBus) {
    let (page, db, bus) = seeded_page();
    let mut entries: Vec<(&str, &str, String)> = Vec::new();
    for round in 0..3 {
        for (kind, from) in [
            ("customer_message", "customer"),
            ("reply", "user"),
            ("note", "user"),
            ("ai_draft", "Support AI"),
        ] {
            let n = entries.len();
            entries.push((
                kind,
                from,
                format!("2026-02-15T{:02}:{:02}:00.000Z", 8 + round, n * 3),
            ));
        }
    }
    db.with_write(|conn| {
        for (i, (kind, from, at)) in entries.iter().enumerate() {
            conn.execute(
                "INSERT INTO conversation_threads (conversation_id, type, body_text, from_type,
                     state, created_by_user_id, created_by_customer_id, created_at)
                 VALUES (1, ?1, ?2, ?3, 'published',
                     CASE WHEN ?3 = 'user' THEN 5 ELSE NULL END,
                     CASE WHEN ?3 = 'customer' THEN 9 ELSE NULL END, ?4)",
                rusqlite::params![
                    kind,
                    format!("Overflow entry {}: {} from {}.", i + 1, kind, from),
                    from,
                    at,
                ],
            )
            .expect("overflow thread");
        }
    });
    (page, db, bus)
}

fn render_inbox_page_overflow(dark: bool, width: f32, name: &str) {
    let (page, db, bus) = seeded_page_overflow();
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .with_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        })
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_inbox_page(ui, |ui| {
                    s.page.ui(ui, &s.db, &s.bus, None);
                });
            },
            InboxPageState {
                installed: false,
                page,
                db,
                bus,
            },
        );
    h.run_ok();
    h.snapshot(name);
}

#[test]
fn r5_inbox_reader_overflow_800_light() {
    render_inbox_page_overflow(false, 800.0, "r5_inbox_reader_overflow_800_light");
}

#[test]
fn r3_inbox_page_1440_light() {
    render_inbox_page(false, 1440.0, "r3_inbox_page_1440_light");
}

#[test]
fn r3_inbox_page_1024_light() {
    render_inbox_page(false, 1024.0, "r3_inbox_page_1024_light");
}

#[test]
fn r3_inbox_page_800_light() {
    render_inbox_page(false, 800.0, "r3_inbox_page_800_light");
}

#[test]
fn r3_inbox_page_1440_dark() {
    render_inbox_page(true, 1440.0, "r3_inbox_page_1440_dark");
}

#[test]
fn r3_inbox_page_1024_dark() {
    render_inbox_page(true, 1024.0, "r3_inbox_page_1024_dark");
}

#[test]
fn r3_inbox_page_800_dark() {
    render_inbox_page(true, 800.0, "r3_inbox_page_800_dark");
}

use std::sync::Arc;
use std::sync::Mutex;

use spp_shell::pages::inbox::InboxPanelGeometry;
use spp_shell::pages::inbox::inbox_geo;

const EPS: f32 = 0.75;

fn rects_disjoint(a: egui::Rect, b: egui::Rect) -> bool {
    let separate = a.max.x <= b.min.x + EPS
        || b.max.x <= a.min.x + EPS
        || a.max.y <= b.min.y + EPS
        || b.max.y <= a.min.y + EPS;
    let overlap_area = a.intersect(b).area();
    separate && overlap_area < 1.0
}

fn assert_composition(w: f32, g: &InboxPanelGeometry) {
    if let (Some(rail), Some(list)) = (g.rail, g.list) {
        assert!(rects_disjoint(rail, list), "{w}px: rail overlaps list");
    }
    if let (Some(list), Some(reader)) = (g.list, g.reader) {
        assert!(
            rects_disjoint(list, reader),
            "{w}px: list overlaps reader — list right {}, reader left {}",
            list.max.x,
            reader.min.x
        );
    }
    if let (Some(copilot), Some(reader)) = (g.copilot, g.reader) {
        assert!(
            rects_disjoint(copilot, reader),
            "{w}px: copilot overlaps reader"
        );
    }
    if let (Some(composer), Some(list)) = (g.composer, g.list) {
        assert!(
            rects_disjoint(composer, list),
            "{w}px: composer intrudes into the list column"
        );
    }
    if let (Some(reader), Some(composer)) = (g.reader, g.composer) {
        assert!(
            reader.max.y <= composer.min.y + EPS,
            "{w}px: reader runs beneath the composer (reader bottom {}, composer top {})",
            reader.max.y,
            composer.min.y
        );
    }
    if let (Some(copilot), Some(composer), Some(reader)) = (g.copilot, g.composer, g.reader) {
        let cop_bottom_edge = copilot.max.y + inbox_geo::COPILOT_INSET;
        let comp_top_edge = composer.min.y - inbox_geo::COMPOSER_TOP_INSET;
        assert!(
            (cop_bottom_edge - comp_top_edge).abs() <= 1.5,
            "{w}px: L1 REGRESSION — the sidebar does not end at the reply's \
             top edge (copilot bottom edge {}, composer top edge {})",
            cop_bottom_edge,
            comp_top_edge
        );
        let comp_right_edge = composer.max.x + inbox_geo::COMPOSER_X_INSET;
        let cop_right_edge = copilot.max.x + inbox_geo::COPILOT_INSET;
        assert!(
            (comp_right_edge - cop_right_edge).abs() <= 1.5,
            "{w}px: composer does not span under the copilot (composer \
             right edge {}, copilot right edge {})",
            comp_right_edge,
            cop_right_edge
        );
        assert!(
            reader.width() >= inbox_geo::READER_FLOOR - EPS,
            "{w}px: reader collapsed below the floor ({}px)",
            reader.width()
        );
    }
    if let Some(composer) = g.composer {
        assert!(
            composer.height() >= inbox_geo::COMPOSER_MIN_H - EPS,
            "{w}px: composer sliver ({})",
            composer.height()
        );
    }
    if let Some(copilot) = g.copilot {
        assert!(
            (copilot.width() + 2.0 * inbox_geo::COPILOT_INSET - inbox_geo::COPILOT_W).abs() <= 2.0,
            "{w}px: copilot panel width {} drifts from the declared {}",
            copilot.width() + 2.0 * inbox_geo::COPILOT_INSET,
            inbox_geo::COPILOT_W
        );
    }
}

fn run_geometry(width: f32, open_copilot: bool) -> InboxPanelGeometry {
    let (page, db, bus) = seeded_page();
    let geo_out: Arc<Mutex<InboxPanelGeometry>> = Arc::new(Mutex::new(Default::default()));
    let sink = geo_out.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_inbox_page(ui, |ui| {
                    s.page.ui(ui, &s.db, &s.bus, None);
                });
                *sink.lock().unwrap() = s.page.panel_geometry();
            },
            InboxPageState {
                installed: false,
                page,
                db,
                bus,
            },
        );
    h.run_ok();
    if open_copilot {
        h.get_by_label("Copilot").click();
        h.run_ok();
        h.run_ok();
        h.run_ok();
    } else {
        h.run_ok();
        h.run_ok();
    }
    *geo_out.lock().unwrap()
}

#[test]
fn aud_geo_composition_copilot_closed_all_monitor_classes() {
    for width in [800.0, 1024.0, 1280.0, 1440.0, 1920.0, 2560.0] {
        let g = run_geometry(width, false);
        assert!(g.reader.is_some(), "{width}px: no reader rect");
        assert!(g.composer.is_some(), "{width}px: no composer rect");
        assert!(g.copilot.is_none(), "{width}px: copilot must not be docked");
        assert_composition(width, &g);
    }
}

#[test]
fn aud_geo_composition_copilot_docked_wide_monitors() {
    for width in [1440.0, 1625.0, 1920.0, 2560.0] {
        let g = run_geometry(width, true);
        assert!(g.copilot.is_some(), "{width}px: copilot should dock here");
        assert!(g.composer.is_some(), "{width}px: no composer rect");
        assert_composition(width, &g);
    }
}

#[test]
fn aud_geo_composition_copilot_narrow_small_monitors() {
    for width in [800.0, 1024.0] {
        let g = run_geometry(width, true);
        assert!(g.copilot.is_none(), "{width}px: copilot must not dock");
        assert!(g.composer.is_none(), "{width}px: composer must step aside");
        assert!(g.reader.is_some(), "{width}px: no reader rect");
    }
}

#[test]
fn note_mode_toggle_persists_across_frames() {
    let (page, db, bus) = seeded_page();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_inbox_page(ui, |ui| {
                    s.page.ui(ui, &s.db, &s.bus, None);
                });
            },
            InboxPageState {
                installed: false,
                page,
                db,
                bus,
            },
        );
    h.run_ok();

    assert!(
        h.get_all_by_label("Send").next().is_some(),
        "reply mode shows the plain Send button"
    );

    h.get_by_label("Note").click();
    h.run_ok();
    h.run_ok();
    assert!(
        h.get_all_by_label("Send Note").next().is_some(),
        "note mode must persist across frames so Send Note is reachable"
    );

    h.get_by_label("Reply").click();
    h.run_ok();
    h.run_ok();
    assert!(
        h.get_all_by_label("Send").next().is_some(),
        "reply mode must come back after toggling Reply"
    );
}
