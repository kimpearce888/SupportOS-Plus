#![cfg(feature = "kittest-ui")]

use std::sync::{Arc, Mutex};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spp_core::db::DbHandle;
use spp_shell::design;
use spp_shell::pages::inbox::InboxPage;
use spp_shell::pages::onboarding::OnboardingPage;
use spp_shell::pages::{DestructiveAction, NavRequest};

struct OnboardingState {
    installed: bool,
    page: OnboardingPage,
    db: DbHandle,
    out_seen: Arc<Mutex<Option<DestructiveAction>>>,
    out_reload: Arc<Mutex<bool>>,
}

struct InboxState {
    installed: bool,
    page: InboxPage,
    db: DbHandle,
    bus: spp_core::event_bus::EventBus,
}

fn fresh_db() -> DbHandle {
    let mut conn = rusqlite::Connection::open_in_memory().expect("in-memory db");
    spp_core::bootstrap::apply_all(&mut conn).expect("bootstrap");
    DbHandle::new(conn)
}

#[test]
fn sample_workspace_lifecycle_from_onboarding() {
    let db = fresh_db();
    let seen: Arc<Mutex<Option<DestructiveAction>>> = Arc::new(Mutex::new(None));
    let reload: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));

    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            move |ui, s: &mut OnboardingState| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                if *s.out_reload.lock().unwrap() {
                    s.page.invalidate();
                    *s.out_reload.lock().unwrap() = false;
                }
                let nav = design::host_standard_page(ui, |ui| s.page.ui(ui, &s.db, None)).inner;
                if let Some(NavRequest::Confirm(request)) = nav {
                    *s.out_seen.lock().unwrap() = Some(request.action.clone());
                    match request.action {
                        DestructiveAction::LoadSampleWorkspace => {
                            s.db.with_write(|conn| spp_core::sample::load(conn))
                                .expect("sample load must succeed");
                        }
                        DestructiveAction::RemoveSampleWorkspace => {
                            s.db.with_write(|conn| spp_core::sample::remove(conn))
                                .expect("sample remove must succeed");
                        }
                        _ => {}
                    }
                    s.page.invalidate();
                }
            },
            OnboardingState {
                installed: false,
                page: OnboardingPage::new(),
                db: db.clone(),
                out_seen: seen.clone(),
                out_reload: reload.clone(),
            },
        );

    harness.run_ok();
    let loaded_before = db.with_read(|conn| spp_core::sample::is_loaded(conn));
    assert!(!loaded_before, "fresh install must not carry sample data");

    harness.get_by_label("Explore with sample data").click();
    harness.run_ok();
    harness.run_ok();
    assert!(matches!(
        *seen.lock().unwrap(),
        Some(DestructiveAction::LoadSampleWorkspace)
    ));
    let loaded = db.with_read(|conn| spp_core::sample::is_loaded(conn));
    assert!(loaded, "confirming the dialog loads the sample workspace");
    let count = db.with_read(spp_core::sample::conversation_count);
    assert_eq!(count, 16, "sixteen sample conversations");

    *reload.lock().unwrap() = true;
    harness.run_ok();
    harness.run_ok();

    harness.get_by_label("Remove sample data").click();
    harness.run_ok();
    harness.run_ok();
    assert!(matches!(
        *seen.lock().unwrap(),
        Some(DestructiveAction::RemoveSampleWorkspace)
    ));
    let still_loaded = db.with_read(|conn| spp_core::sample::is_loaded(conn));
    assert!(!still_loaded, "confirming removal empties the sample band");
    let empty = db.with_read(spp_core::sample::conversation_count);
    assert_eq!(empty, 0, "no sample conversations remain");

    *reload.lock().unwrap() = true;
    harness.run_ok();
    harness.run_ok();
    harness.get_by_label("Explore with sample data").click();
    harness.run_ok();
}

#[test]
fn sample_conversations_render_in_the_inbox() {
    let db = fresh_db();
    db.with_write(|conn| spp_core::sample::load(conn))
        .expect("sample load");

    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            move |ui, s: &mut InboxState| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_inbox_page(ui, |ui| {
                    s.page.ui(ui, &s.db, &s.bus, None);
                    None::<spp_shell::pages::NavRequest>
                });
            },
            InboxState {
                installed: false,
                page: InboxPage::new(),
                db,
                bus: spp_core::event_bus::EventBus::default(),
            },
        );

    harness.run_ok();
    harness.run_ok();
    let urgent: usize = harness
        .get_all_by_label("#9001  Checkout fails on Android 14")
        .count();
    assert!(urgent >= 1, "the urgent sample conversation must be listed");
    let second: usize = harness
        .get_all_by_label("#9002  Export to CSV times out for large teams")
        .count();
    assert!(second >= 1, "a second sample conversation must be listed");
}

#[test]
fn sample_charts_and_reports_have_data() {
    let db = fresh_db();
    db.with_write(|conn| spp_core::sample::load(conn))
        .expect("sample load");
    let in_range: i64 = db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM conversations
              WHERE created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-30 days')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    });
    assert!(
        in_range >= 14,
        "the 30-day dashboard range must contain sample history, got {in_range}"
    );
    let rated: i64 = db.with_read(|conn| {
        conn.query_row("SELECT COUNT(*) FROM ratings", [], |r| r.get(0))
            .unwrap_or(0)
    });
    assert_eq!(rated, 5, "five satisfaction ratings for the reports");
    let threads: i64 = db.with_read(|conn| {
        conn.query_row("SELECT COUNT(*) FROM conversation_threads", [], |r| {
            r.get(0)
        })
        .unwrap_or(0)
    });
    assert!(threads >= 30, "threads give the reader and search content");
}
