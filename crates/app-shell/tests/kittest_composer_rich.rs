#![cfg(feature = "kittest-ui")]

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spp_shell::design::{self, ComposerState};

struct ComposerHarness {
    installed: bool,
    state: ComposerState,
}

#[test]
fn rich_toggle_reveals_the_toolbar_and_markers_land_in_the_draft() {
    let mut h = Harness::builder()
        .with_size(egui::vec2(680.0, 420.0))
        .build_ui_state(
            |ui, s: &mut ComposerHarness| {
                if !s.installed {
                    design::install(ui.ctx());
                    s.installed = true;
                }
                design::composer(
                    ui,
                    "test",
                    &mut s.state,
                    &["Hello template".to_string()],
                    |_| {},
                    |_| {},
                );
            },
            ComposerHarness {
                installed: false,
                state: ComposerState::new(),
            },
        );
    h.run_ok();

    assert!(
        h.get_all_by_label("Rich text").next().is_some(),
        "the opt-in toggle must always be visible"
    );
    assert!(
        h.get_all_by_label("• List").next().is_none(),
        "the format toolbar stays hidden while rich text is off"
    );

    h.get_by_label("Rich text").click();
    h.run_ok();
    assert!(
        h.get_all_by_label("B").next().is_some(),
        "the format toolbar appears once rich text is on"
    );

    h.get_by_label("B").click();
    h.run_ok();
    assert!(
        h.state().state.draft.contains("**bold**"),
        "the bold marker lands in the draft, got: {:?}",
        h.state().state.draft
    );

    h.get_by_label("• List").click();
    h.run_ok();
    assert!(
        h.state().state.draft.contains("- item"),
        "the list marker lands in the draft, got: {:?}",
        h.state().state.draft
    );

    h.snapshot("r3_composer_rich_light");
}
