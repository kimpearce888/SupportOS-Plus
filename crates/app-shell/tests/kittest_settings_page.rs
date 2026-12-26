#![cfg(feature = "kittest-ui")]

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::SnapshotOptions;
use egui_kittest::kittest::Queryable;
use spp_core::db::DbHandle;
use spp_shell::design;
use spp_shell::pages::settings::SettingsPage;

struct SettingsPageState {
    installed: bool,
    page: SettingsPage,
    db: DbHandle,
}

fn seeded_page() -> (SettingsPage, DbHandle) {
    let mut conn = rusqlite::Connection::open_in_memory().expect("in-memory db");
    spp_core::bootstrap::apply_all(&mut conn).expect("bootstrap");
    conn.execute(
        "INSERT INTO users (id, remote_id, first_name, last_name, email, mention)
         VALUES (5, 505, 'Ada', 'Lovelace', 'ada@example.com', 'ada')",
        [],
    )
    .expect("user");
    conn.execute(
        "INSERT INTO mailboxes (id, remote_id, name, email)
         VALUES (1, 101, 'Support', 'support@example.com')",
        [],
    )
    .expect("mailbox");
    (SettingsPage::new(), DbHandle::new(conn))
}

fn render_settings_page(dark: bool, width: f32, name: &str) {
    let (page, db) = seeded_page();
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
                design::host_standard_page(ui, |ui| s.page.ui(ui, &s.db));
            },
            SettingsPageState {
                installed: false,
                page,
                db,
            },
        );
    h.run_ok();
    h.snapshot_options(name, &SnapshotOptions::new().max_failed_pixels(32));
}

#[test]
fn r3_settings_page_1440_light() {
    render_settings_page(false, 1440.0, "r3_settings_page_1440_light");
}

#[test]
fn r3_settings_page_1024_light() {
    render_settings_page(false, 1024.0, "r3_settings_page_1024_light");
}

#[test]
fn r3_settings_page_800_light() {
    render_settings_page(false, 800.0, "r3_settings_page_800_light");
}

#[test]
fn r3_settings_page_1440_dark() {
    render_settings_page(true, 1440.0, "r3_settings_page_1440_dark");
}

#[test]
fn r3_settings_page_1024_dark() {
    render_settings_page(true, 1024.0, "r3_settings_page_1024_dark");
}

#[test]
fn r3_settings_page_800_dark() {
    render_settings_page(true, 800.0, "r3_settings_page_800_dark");
}

#[test]
fn r3_settings_helpscout_tab_light() {
    let (page, db) = seeded_page();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_standard_page(ui, |ui| s.page.ui(ui, &s.db));
            },
            SettingsPageState {
                installed: false,
                page,
                db,
            },
        );
    h.run_ok();
    h.get_all_by_label("Help Scout")
        .next()
        .expect("the tab")
        .click();
    h.run_ok();
    h.run_steps(2);
    assert!(
        h.get_all_by_label("Save Credentials").next().is_some(),
        "the credentials form must carry its save act"
    );
    h.snapshot("r3_settings_helpscout_tab_light");
}

#[test]
fn audp1_settings_vector_reindex_light() {
    let (page, db) = seeded_page();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_standard_page(ui, |ui| s.page.ui(ui, &s.db));
            },
            SettingsPageState {
                installed: false,
                page,
                db,
            },
        );
    h.run_ok();
    h.get_all_by_label("Vector index")
        .next()
        .expect("the Vector index tab")
        .click();
    h.run_ok();
    h.run_steps(2);
    assert!(
        h.get_all_by_label("Rebuild vector index").next().is_some(),
        "the re-index act must be on the Vector index tab"
    );
    h.snapshot_options(
        "audp1_settings_vector_reindex_light",
        &SnapshotOptions::new().max_failed_pixels(32),
    );
}

#[test]
fn audp2_3_settings_retention_horizon_light() {
    let (page, db) = seeded_page();
    db.with_write(|conn| spp_core::settings::set_i64(conn, "retention_days", 30))
        .expect("arm retention");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_standard_page(ui, |ui| s.page.ui(ui, &s.db));
            },
            SettingsPageState {
                installed: false,
                page,
                db,
            },
        );
    h.run_ok();
    h.run_steps(2);
    assert!(
        h.get_all_by_label("Data retention").next().is_some(),
        "the Data retention card must live on the Sync & AI tab"
    );
    assert!(
        h.get_all_by_label("Retention horizon (days, 0 = keep everything)")
            .next()
            .is_some(),
        "the horizon control must be present"
    );
    h.snapshot_options(
        "audp2_3_settings_retention_horizon_light",
        &SnapshotOptions::new().max_failed_pixels(32),
    );
}

fn click_switch_in_row(h: &mut Harness<'_, SettingsPageState>, row_label: &str) {
    let Some(label) = h.get_all_by_label(row_label).next() else {
        panic!("the '{row_label}' row must be on the page");
    };
    let row = label.rect().center().y;
    let label_left = label.rect().left();
    let image = h.render().expect("render the page");
    assert!(
        row >= 0.0 && row < image.height() as f32,
        "the '{row_label}' row must be inside the rendered page (y {row}, height {})",
        image.height()
    );
    let y = row.round() as u32;
    let card_background = image.get_pixel((label_left.round() as i64 - 3).max(0) as u32, y);
    let last = image.width() - 1;
    let mut x = (label_left.round() as i64 - 3).max(0) as u32;
    let mut track = None;
    while x < last {
        if image.get_pixel(x, y) == card_background {
            x += 1;
            continue;
        }
        let start = x;
        while x < last && image.get_pixel(x, y) != card_background {
            x += 1;
        }
        if x < last && x - start >= 8 {
            track = Some((start, x - 1));
        }
    }
    let Some((track_left, track_right)) = track else {
        panic!("no switch was painted to the right of '{row_label}'");
    };
    let pos = egui::pos2((track_left + track_right) as f32 / 2.0, row);
    h.hover_at(pos);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
    }
    h.run_ok();
}

fn show_whole_tab(h: &mut Harness<'_, SettingsPageState>) {
    h.set_size(egui::vec2(1440.0, 1600.0));
    h.run_ok();
    h.run_steps(2);
}

#[test]
fn the_ai_evaluation_mode_switch_writes_the_setting() {
    let (page, db) = seeded_page();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            move |ui, s| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::host_standard_page(ui, |ui| s.page.ui(ui, &s.db));
            },
            SettingsPageState {
                installed: false,
                page,
                db,
            },
        );
    h.run_ok();
    h.run_steps(2);
    show_whole_tab(&mut h);
    assert!(
        !h.state()
            .db
            .with_read(spp_core::conversation_ops::eval_mode_on),
        "a fresh database must not be in evaluation mode"
    );
    assert!(
        h.get_all_by_label("AI evaluation mode").next().is_some(),
        "the switch must be on the Sync & AI tab"
    );
    assert!(
        h.query_all_by_label_contains("AI evaluation mode is ON")
            .next()
            .is_none(),
        "no warning while the mode is off"
    );

    click_switch_in_row(&mut h, "AI evaluation mode");
    h.get_all_by_label("Save Changes")
        .next()
        .expect("switching must leave unsaved changes")
        .click();
    h.run_ok();
    h.run_steps(2);
    show_whole_tab(&mut h);

    assert!(
        h.state()
            .db
            .with_read(spp_core::conversation_ops::eval_mode_on),
        "saving the switch must switch the evaluation mode on"
    );
    assert!(
        h.query_all_by_label_contains("AI evaluation mode is ON")
            .next()
            .is_some(),
        "the on state must be visible on the tab"
    );
    h.snapshot_options(
        "settings_ai_evaluation_mode_on_light",
        &SnapshotOptions::new().max_failed_pixels(32),
    );

    click_switch_in_row(&mut h, "AI evaluation mode");
    h.get_all_by_label("Save Changes")
        .next()
        .expect("switching back must leave unsaved changes")
        .click();
    h.run_ok();
    h.run_steps(2);

    assert!(
        !h.state()
            .db
            .with_read(spp_core::conversation_ops::eval_mode_on),
        "saving the switched-off state must end the evaluation mode"
    );
    assert!(
        h.query_all_by_label_contains("AI evaluation mode is ON")
            .next()
            .is_none(),
        "the warning must go with the mode"
    );
}
