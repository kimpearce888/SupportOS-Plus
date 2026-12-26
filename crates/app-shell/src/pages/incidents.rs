use eframe::egui;
use spp_core::db::DbHandle;
use spp_core::incident_workspace::IncidentListFilters;
use spp_core::intelligence_features::ManualIncident;

use super::inbox::assignable_users;
use super::{ConfirmRequest, NavRequest, i64_field, opt_str_field, str_field};
use crate::design::{self, BadgeTone, ButtonVariant};
use crate::icons::Icon;

pub(crate) const INCIDENT_STATUSES: [&str; 5] = [
    "investigating",
    "identified",
    "fix_in_progress",
    "monitoring",
    "resolved",
];

pub(crate) const INCIDENT_SEVERITIES: [&str; 4] = ["sev1", "sev2", "sev3", "sev4"];

pub struct IncidentsPage {
    filter_status: Option<String>,
    filter_severity: Option<String>,
    filter_open_only: bool,
    filter_query: String,
    applied_query: String,
    rows: Vec<serde_json::Value>,
    loaded: bool,
    total: i64,
    selected: Option<i64>,
    detail: Option<serde_json::Value>,
    conversations: Vec<serde_json::Value>,
    customers: Vec<serde_json::Value>,
    notes: Vec<serde_json::Value>,
    releases: Vec<serde_json::Value>,
    impact: Option<serde_json::Value>,
    show_new: bool,
    new_title: String,
    new_status: String,
    new_severity: String,
    new_description: String,
    new_conversation_ids: String,
    new_note: String,
    link_conversation: String,
    users: Vec<(i64, String)>,
    owner_pick: Option<i64>,
    edit_description: String,
    edit_customer_safe: String,
    edit_workaround: String,
    edit_resolution: String,
    ref_system: String,
    ref_reference: String,
    ref_url: String,
    ref_title: String,
    ref_status: String,
    ref_notes: String,
    error: Option<String>,
    notice: Option<String>,
    panel_open: bool,
}

fn severity_tone(severity: &str) -> BadgeTone {
    match severity {
        "sev1" => BadgeTone::Destructive,
        "sev2" => BadgeTone::Warning,
        _ => BadgeTone::Neutral,
    }
}

fn incident_status_tone(status: &str) -> BadgeTone {
    match status {
        "resolved" => BadgeTone::Success,
        "investigating" | "monitoring" => BadgeTone::Warning,
        "identified" | "fix_in_progress" => BadgeTone::Info,
        _ => BadgeTone::Neutral,
    }
}

impl IncidentsPage {
    #[must_use]
    pub fn new() -> Self {
        Self {
            filter_status: None,
            filter_severity: None,
            filter_open_only: false,
            filter_query: String::new(),
            applied_query: String::new(),
            rows: Vec::new(),
            loaded: false,
            total: 0,
            selected: None,
            detail: None,
            conversations: Vec::new(),
            customers: Vec::new(),
            notes: Vec::new(),
            releases: Vec::new(),
            impact: None,
            show_new: false,
            new_title: String::new(),
            new_status: "investigating".into(),
            new_severity: "sev3".into(),
            new_description: String::new(),
            new_conversation_ids: String::new(),
            new_note: String::new(),
            link_conversation: String::new(),
            users: Vec::new(),
            owner_pick: None,
            edit_description: String::new(),
            edit_customer_safe: String::new(),
            edit_workaround: String::new(),
            edit_resolution: String::new(),
            ref_system: String::new(),
            ref_reference: String::new(),
            ref_url: String::new(),
            ref_title: String::new(),
            ref_status: String::new(),
            ref_notes: String::new(),
            error: None,
            notice: None,
            panel_open: false,
        }
    }

    pub(crate) fn invalidate(&mut self) {
        self.loaded = false;
        self.rows.clear();
        self.detail = None;
        self.impact = None;
    }

    fn reload_list(&mut self, db: &DbHandle) {
        let filters = IncidentListFilters {
            status: self.filter_status.clone(),
            severity: self.filter_severity.clone(),
            open: self.filter_open_only,
            query: Some(self.applied_query.clone()).filter(|q| !q.is_empty()),
            limit: 100,
            offset: 0,
        };
        let result =
            db.with_read(|conn| spp_core::incident_workspace::list_incident_rows(conn, &filters));
        match result {
            Ok((rows, total)) => {
                self.rows = rows;
                self.total = total;
                self.error = None;
                if let Some(id) = self.selected
                    && !self.rows.iter().any(|r| i64_field(r, "id") == id)
                {
                    self.reload_detail(db, id);
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.loaded = true;
    }

    fn reload_detail(&mut self, db: &DbHandle, id: i64) {
        let (detail, conversations, customers, notes, releases, impact) = db.with_read(|conn| {
            (
                spp_core::incident_workspace::incident_detail(conn, id),
                spp_core::incident_workspace::list_conversations(conn, id, 100),
                spp_core::incident_workspace::affected_customers(conn, id, 100),
                spp_core::incident_workspace::list_notes(conn, id, 100),
                spp_core::incident_workspace::list_releases(conn, id),
                spp_core::issue_impact::for_incident(conn, id),
            )
        });
        self.detail = detail;
        self.conversations = conversations;
        self.customers = customers;
        self.notes = notes;
        self.releases = releases;
        self.impact = impact;
        self.sync_editors();
    }

    fn sync_editors(&mut self) {
        let Some(detail) = &self.detail else { return };
        let incident = detail
            .get("incident")
            .cloned()
            .unwrap_or_else(|| detail.clone());
        self.edit_description = opt_str_field(&incident, "description").unwrap_or_default();
        self.edit_customer_safe =
            opt_str_field(&incident, "customer_safe_explanation").unwrap_or_default();
        self.edit_workaround = opt_str_field(&incident, "workaround").unwrap_or_default();
        self.edit_resolution = opt_str_field(&incident, "resolution").unwrap_or_default();
        self.owner_pick = incident.get("owner_user_local_id").and_then(|v| v.as_i64());
    }

    fn ensure_loaded(&mut self, db: &DbHandle) {
        if !self.loaded {
            self.reload_list(db);
        }
    }

    fn select(&mut self, db: &DbHandle, id: i64) {
        self.selected = Some(id);
        self.reload_detail(db, id);
    }

    pub(crate) fn open_incident(&mut self, db: &DbHandle, id: i64) {
        self.ensure_loaded(db);
        self.panel_open = true;
        self.select(db, id);
    }

    fn create(&mut self, db: &DbHandle) {
        let title = self.new_title.trim().to_string();
        if title.is_empty() || title.chars().count() > 200 {
            self.error = Some("Title is required (max 200 characters).".into());
            return;
        }
        if !INCIDENT_STATUSES.contains(&self.new_status.as_str()) {
            self.error = Some("Invalid status.".into());
            return;
        }
        if !INCIDENT_SEVERITIES.contains(&self.new_severity.as_str()) {
            self.error = Some("Invalid severity.".into());
            return;
        }
        let parsed: Vec<(Option<i64>, String)> = self
            .new_conversation_ids
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                (
                    s.trim().parse::<i64>().ok().filter(|v| *v > 0),
                    s.trim().to_string(),
                )
            })
            .collect();
        let unparseable: Vec<String> = parsed
            .iter()
            .filter(|(v, _)| v.is_none())
            .map(|(_, s)| s.clone())
            .collect();
        let conversation_ids: Vec<i64> = parsed.iter().filter_map(|(v, _)| *v).collect();
        let mut valid_ids = Vec::new();
        let mut missing = unparseable;
        for id in conversation_ids {
            let exists = db.with_read(|conn| {
                conn.query_row(
                    "SELECT id FROM conversations WHERE id = ?1 AND deleted_at IS NULL",
                    rusqlite::params![id],
                    |r| r.get::<_, i64>(0),
                )
                .is_ok()
            });
            if exists {
                valid_ids.push(id);
            } else {
                missing.push(id.to_string());
            }
        }
        let linked_count = valid_ids.len();
        let incident = ManualIncident {
            title,
            status: self.new_status.clone(),
            severity: self.new_severity.clone(),
            owner_user_local_id: None,
            product: None,
            feature: None,
            description: if self.new_description.trim().is_empty() {
                None
            } else {
                Some(self.new_description.trim().to_string())
            },
            internal_explanation: None,
            customer_safe_explanation: None,
            known_cause: None,
            workaround: None,
            resolution: None,
            started_at: None,
            conversation_ids: valid_ids,
        };
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::create_manual_incident(conn, &incident)
        });
        match result {
            Ok(id) => {
                self.show_new = false;
                self.new_title.clear();
                self.new_description.clear();
                self.new_conversation_ids.clear();
                self.notice = if missing.is_empty() {
                    None
                } else {
                    Some(format!(
                        "incident created; linked {} conversation{} — unknown or \
                         nonexistent id{} skipped: {}",
                        linked_count,
                        if linked_count == 1 { "" } else { "s" },
                        if missing.len() == 1 { "" } else { "s" },
                        missing.join(", ")
                    ))
                };
                self.reload_list(db);
                self.panel_open = true;
                self.select(db, id);
            }
            Err(e) => self.error = Some(format!("Could not create incident: {e}")),
        }
    }

    fn add_note(&mut self, db: &DbHandle) {
        let Some(incident_id) = self.selected else {
            return;
        };
        let note = self.new_note.trim();
        if note.is_empty() || note.chars().count() > 4000 {
            self.error = Some("A non-empty note body is required.".into());
            return;
        }
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::add_incident_note(conn, incident_id, None, note)
        });
        match result {
            Ok(_) => {
                self.new_note.clear();
                self.reload_detail(db, incident_id);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn link(&mut self, db: &DbHandle) {
        let Some(incident_id) = self.selected else {
            return;
        };
        let Some(conversation_id) = self
            .link_conversation
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|v| *v > 0)
        else {
            self.error = Some("Conversation id must be a positive integer.".into());
            return;
        };
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::link_incident_conversation(
                conn,
                incident_id,
                conversation_id,
                "manual",
            )
        });
        match result {
            Ok(_) => {
                self.link_conversation.clear();
                self.reload_detail(db, incident_id);
                self.reload_list(db);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn set_status(&mut self, db: &DbHandle, status: &str) {
        let Some(incident_id) = self.selected else {
            return;
        };
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::set_incident_status(conn, incident_id, status)
        });
        match result {
            Ok(true) => {
                self.reload_detail(db, incident_id);
                self.reload_list(db);
            }
            Ok(false) => self.error = Some("incident not found".into()),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn set_severity(&mut self, db: &DbHandle, severity: &str) {
        let Some(incident_id) = self.selected else {
            return;
        };
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::set_incident_severity(conn, incident_id, severity)
        });
        match result {
            Ok(true) => {
                self.reload_detail(db, incident_id);
                self.reload_list(db);
            }
            Ok(false) => self.error = Some("incident not found".into()),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn set_owner(&mut self, db: &DbHandle, owner: Option<i64>) {
        let Some(incident_id) = self.selected else {
            return;
        };
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::set_incident_owner(conn, incident_id, owner)
        });
        match result {
            Ok(true) => {
                self.reload_detail(db, incident_id);
                self.reload_list(db);
            }
            Ok(false) => self.error = Some("incident not found".into()),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn save_field(&mut self, db: &DbHandle, field: &str, value: &str) {
        let Some(incident_id) = self.selected else {
            return;
        };
        let trimmed = value.trim();
        let payload = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::set_incident_text(conn, incident_id, field, payload)
        });
        match result {
            Ok(true) => {
                self.reload_detail(db, incident_id);
                self.reload_list(db);
            }
            Ok(false) => self.error = Some("incident not found".into()),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn unlink(&mut self, db: &DbHandle, conversation_id: i64) {
        let Some(incident_id) = self.selected else {
            return;
        };
        let result = db.with_write(|conn| {
            spp_core::intelligence_features::unlink_incident_conversation(
                conn,
                incident_id,
                conversation_id,
            )
        });
        match result {
            Ok(_) => {
                self.reload_detail(db, incident_id);
                self.reload_list(db);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) -> Option<NavRequest> {
        self.ensure_loaded(db);
        if self.users.is_empty() {
            self.users = db.with_read(assignable_users);
        }

        let subtitle = if (self.rows.len() as i64) < self.total {
            format!("Showing the first {} of {}", self.rows.len(), self.total)
        } else {
            "Track outages and recurring problems across conversations".to_string()
        };

        design::page_header(ui, "Incidents", Some(&subtitle), |ui| {
            if design::button_with_icon(ui, Icon::Plus, "New Incident", ButtonVariant::Primary)
                .on_hover_text("open the new-incident form")
                .clicked()
            {
                self.show_new = !self.show_new;
            }
            design::page_counter(ui, &format!("{} incidents", self.rows.len()));
        });
        if let Some(err) = &self.error {
            design::error_note(ui, err);
        }
        if let Some(note) = &self.notice {
            design::hint_text(ui, note);
        }

        let apply = design::filter_bar(ui, |ui| self.filter_controls(ui, db), "Apply");
        if apply.clicked() {
            self.applied_query = self.filter_query.trim().to_string();
            self.reload_list(db);
        }
        ui.add_space(design::scale::space::SP2);

        if self.show_new {
            self.new_incident_ui(ui, db);
            ui.add_space(design::scale::space::SP2);
        }

        self.incidents_list_ui(ui, db);
        self.detail_panel_ui(ui, db)
    }

    fn incidents_list_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let rows = self.rows.clone();
        let mut pick: Option<i64> = None;
        if rows.is_empty() {
            self.empty_list_ui(ui, db);
        } else {
            design::data_table(
                ui,
                "incidents",
                &["Code", "Title", "Severity", "Status", "Conversations", ""],
                rows.len(),
                design::scale::ROW_H,
                |ui, i| {
                    if let Some(id) = incident_row(ui, &rows[i]) {
                        pick = Some(id);
                    }
                },
            );
        }

        if let Some(id) = pick {
            self.panel_open = true;
            self.select(db, id);
        }

        if !rows.is_empty() {
            design::list_end_note(
                ui,
                &format!(
                    "{} incident{} · select a row to open its workspace",
                    rows.len(),
                    if rows.len() == 1 { "" } else { "s" }
                ),
            );
        }
    }

    fn detail_panel_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) -> Option<NavRequest> {
        let detail = self.detail.clone();
        let title = detail
            .as_ref()
            .map(|d| format!("{} · {}", str_field(d, "code"), str_field(d, "title")))
            .filter(|t| !t.is_empty() && t != " · ")
            .unwrap_or_else(|| "Incident".to_string());
        let mut panel_open = self.panel_open;
        let mut panel_nav: Option<NavRequest> = None;
        design::detail_panel(
            ui.ctx(),
            "incidents-detail",
            &mut panel_open,
            &title,
            |_ui| {},
            |ui| {
                let Some(detail) = detail else {
                    design::empty_state_slim(
                        ui,
                        Icon::AlertTriangle,
                        "Select an incident",
                        "Pick an incident from the list to open its workspace.",
                    );
                    return;
                };
                let incident = detail
                    .get("incident")
                    .cloned()
                    .unwrap_or_else(|| detail.clone());
                let t = design::tokens(ui);
                incident_detail_header(ui, &incident, t);
                design::divider(ui);

                self.impact_card_ui(ui, t);
                ui.add_space(design::scale::space::SP2);

                let refs = detail
                    .get("refs")
                    .and_then(serde_json::Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let incident_id = incident
                    .get("id")
                    .and_then(serde_json::Value::as_i64)
                    .or_else(|| detail.get("id").and_then(serde_json::Value::as_i64));
                if let Some(incident_id) = incident_id {
                    self.refs_card_ui(ui, db, &refs, incident_id, t);
                    ui.add_space(design::scale::space::SP2);
                }

                let nav = self.lifecycle_card_ui(ui, db, &incident);
                if panel_nav.is_none() {
                    panel_nav = nav;
                }
                ui.add_space(design::scale::space::SP2);

                self.workspace_text_cards(ui, db);

                ui.columns(2, |columns| {
                    let nav = self.linked_column_ui(&mut columns[0], db, t);
                    if panel_nav.is_none() {
                        panel_nav = nav;
                    }
                    self.info_column_ui(&mut columns[1], db, t);
                });
            },
        );
        self.panel_open = panel_open;
        panel_nav
    }

    fn refs_card_ui(
        &mut self,
        ui: &mut egui::Ui,
        db: &DbHandle,
        refs: &[serde_json::Value],
        incident_id: i64,
        t: &'static design::Tokens,
    ) {
        design::card_titled(ui, "External references", None, |ui| {
            if refs.is_empty() {
                design::hint_text(ui, "(no references yet)");
            }
            for r in refs {
                ui.horizontal(|ui| {
                    let system = str_field(r, "system");
                    let reference = str_field(r, "reference");
                    ui.label(
                        egui::RichText::new(format!("{system}: {reference}"))
                            .size(design::scale::text::CONTROL)
                            .color(t.foreground),
                    );
                    let title = str_field(r, "title");
                    if !title.is_empty() {
                        design::hint_text(ui, &title);
                    }
                    let status = str_field(r, "status");
                    if !status.is_empty() {
                        design::badge(ui, &status, BadgeTone::Info);
                    }
                    if let Some(id) = r.get("id").and_then(serde_json::Value::as_i64)
                        && design::button(ui, "Delete", ButtonVariant::Ghost)
                            .on_hover_text("remove this reference")
                            .clicked()
                    {
                        match db.with_write(|conn| {
                            spp_core::incident_workspace::delete_incident_ref(conn, id)
                        }) {
                            Ok(true) => self.reload_detail(db, incident_id),
                            Ok(false) => {}
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    }
                });
                let notes = str_field(r, "notes");
                if !notes.is_empty() {
                    design::hint_text(ui, &notes);
                }
                if let Some(url) = r.get("url").and_then(serde_json::Value::as_str) {
                    design::hint_text(ui, url);
                }
            }
            ui.add_space(6.0);
            self.ref_form_ui(ui, db, incident_id);
        });
    }

    fn ref_form_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle, incident_id: i64) {
        self.ref_identity_form_ui(ui);
        self.ref_meta_form_ui(ui, db, incident_id);
    }

    fn ref_identity_form_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            design::field_label(ui, "system");
            let mut system = self.ref_system.clone();
            if ui
                .add_sized(
                    [90.0, 22.0],
                    egui::TextEdit::singleline(&mut system).hint_text("system"),
                )
                .changed()
            {
                self.ref_system = system;
            }
            design::field_label(ui, "reference");
            let mut reference = self.ref_reference.clone();
            if ui
                .add_sized(
                    [110.0, 22.0],
                    egui::TextEdit::singleline(&mut reference).hint_text("reference"),
                )
                .changed()
            {
                self.ref_reference = reference;
            }
            design::field_label(ui, "url");
            let mut url = self.ref_url.clone();
            if ui
                .add_sized(
                    [140.0, 22.0],
                    egui::TextEdit::singleline(&mut url).hint_text("https://…"),
                )
                .changed()
            {
                self.ref_url = url;
            }
        });
    }

    fn ref_meta_form_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle, incident_id: i64) {
        ui.horizontal_wrapped(|ui| {
            design::field_label(ui, "title");
            let mut title = self.ref_title.clone();
            if ui
                .add_sized(
                    [120.0, 22.0],
                    egui::TextEdit::singleline(&mut title).hint_text("title"),
                )
                .changed()
            {
                self.ref_title = title;
            }
            design::field_label(ui, "status");
            let mut status = self.ref_status.clone();
            if ui
                .add_sized(
                    [90.0, 22.0],
                    egui::TextEdit::singleline(&mut status).hint_text("status"),
                )
                .changed()
            {
                self.ref_status = status;
            }
            design::field_label(ui, "notes");
            let mut notes = self.ref_notes.clone();
            if ui
                .add_sized(
                    [140.0, 22.0],
                    egui::TextEdit::singleline(&mut notes).hint_text("notes"),
                )
                .changed()
            {
                self.ref_notes = notes;
            }
            let can_add =
                !self.ref_system.trim().is_empty() && !self.ref_reference.trim().is_empty();
            if can_add && design::button(ui, "Add reference", ButtonVariant::Secondary).clicked() {
                let system = self.ref_system.trim().to_string();
                let reference = self.ref_reference.trim().to_string();
                let url = self.ref_url.trim().to_string();
                let title = self.ref_title.trim().to_string();
                let status = self.ref_status.trim().to_string();
                let notes = self.ref_notes.trim().to_string();
                match db.with_write(|conn| {
                    spp_core::incident_workspace::add_incident_ref(
                        conn,
                        incident_id,
                        &system,
                        &reference,
                        (!url.is_empty()).then_some(url.as_str()),
                        (!title.is_empty()).then_some(title.as_str()),
                        (!status.is_empty()).then_some(status.as_str()),
                        (!notes.is_empty()).then_some(notes.as_str()),
                    )
                }) {
                    Ok(_) => {
                        self.ref_system.clear();
                        self.ref_reference.clear();
                        self.ref_url.clear();
                        self.ref_title.clear();
                        self.ref_status.clear();
                        self.ref_notes.clear();
                        self.reload_detail(db, incident_id);
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
        });
    }

    fn impact_card_ui(&mut self, ui: &mut egui::Ui, t: &'static design::Tokens) {
        let Some(impact) = self.impact.clone() else {
            return;
        };
        let trend = str_field(&impact, "trend");
        let growth = impact.get("growth_rate_7d").cloned().unwrap_or_default();
        let direction = str_field(&growth, "direction");
        design::card_titled(ui, "Impact", None, |ui| {
            ui.horizontal(|ui| {
                impact_stat(ui, t, "Conversations", &impact, "affected_conversations");
                ui.separator();
                impact_stat(ui, t, "Customers", &impact, "affected_customers");
                ui.separator();
                impact_stat(ui, t, "Organizations", &impact, "affected_organizations");
                ui.separator();
                impact_stat(ui, t, "Waiting", &impact, "customer_waiting_count");
            });
            ui.add_space(design::scale::space::SP1);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("7-day growth: {direction}"))
                        .size(design::scale::text::SMALL)
                        .color(t.muted_foreground),
                );
                ui.separator();
                ui.label(
                    egui::RichText::new(format!("trend: {trend}"))
                        .size(design::scale::text::SMALL)
                        .color(t.muted_foreground),
                );
            });
            let products = impact
                .get("products")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if !products.is_empty() {
                ui.add_space(design::scale::space::SP1);
                let names: Vec<String> = products
                    .iter()
                    .map(|p| {
                        format!(
                            "{} ({})",
                            str_field(p, "product"),
                            i64_field(p, "conversations")
                        )
                    })
                    .collect();
                ui.label(
                    egui::RichText::new(format!("Products: {}", names.join(", ")))
                        .size(design::scale::text::SMALL)
                        .color(t.muted_foreground),
                );
            }
            ui.add_space(design::scale::space::SP1);
            design::hint_text(ui, &str_field(&impact, "note"));
        });
    }

    fn workspace_text_cards(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        for (label, key) in [
            ("Description", "description"),
            ("Customer-safe summary", "customer_safe_explanation"),
            ("Workaround", "workaround"),
            ("Resolution", "resolution"),
        ] {
            let mut save_clicked = false;
            {
                let slot = self.edit_slot(key);
                design::card_titled(ui, label, None, |ui| {
                    ui.add_sized(
                        [ui.available_width(), 70.0],
                        egui::TextEdit::multiline(slot).hint_text("not set — type to add"),
                    );
                    save_clicked = design::button(ui, "Save", ButtonVariant::Secondary).clicked();
                });
            }
            if save_clicked {
                let value = self.edit_slot(key).clone();
                self.save_field(db, key, &value);
            }
            ui.add_space(design::scale::space::SP2);
        }
    }

    fn filter_controls(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        design::field_label(ui, "Status:");
        let prev_status = self.filter_status.clone();
        let status_label = self.filter_status.clone().unwrap_or_else(|| "Any".into());
        egui::ComboBox::from_id_salt("incident-filter-status")
            .width(150.0)
            .selected_text(status_label.clone())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.filter_status, None, "Any");
                for status in INCIDENT_STATUSES {
                    ui.selectable_value(&mut self.filter_status, Some(status.into()), status);
                }
            })
            .response
            .widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    ui.is_enabled(),
                    format!("status: {status_label}"),
                )
            });
        if self.filter_status != prev_status {
            self.reload_list(db);
        }
        design::field_label(ui, "Severity:");
        let prev_severity = self.filter_severity.clone();
        let severity_label = self.filter_severity.clone().unwrap_or_else(|| "Any".into());
        egui::ComboBox::from_id_salt("incident-filter-severity")
            .width(130.0)
            .selected_text(severity_label.clone())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.filter_severity, None, "Any");
                for severity in INCIDENT_SEVERITIES {
                    ui.selectable_value(&mut self.filter_severity, Some(severity.into()), severity);
                }
            })
            .response
            .widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    ui.is_enabled(),
                    format!("severity: {severity_label}"),
                )
            });
        if self.filter_severity != prev_severity {
            self.reload_list(db);
        }
        let prev_open_only = self.filter_open_only;
        ui.checkbox(&mut self.filter_open_only, "Open only");
        if self.filter_open_only != prev_open_only {
            self.reload_list(db);
        }
        let mut q = self.filter_query.clone();
        ui.add_sized(
            [180.0, design::scale::CONTROL_H],
            egui::TextEdit::singleline(&mut q).hint_text("search incidents…"),
        );
        self.filter_query = q;
    }

    fn empty_list_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let filters_active = self.filter_status.is_some()
            || self.filter_severity.is_some()
            || self.filter_open_only
            || !self.applied_query.trim().is_empty();
        if filters_active {
            design::empty_state(
                ui,
                Icon::AlertTriangle,
                "No incidents match these filters",
                "Adjust or clear the filters, or create a new incident.",
            );
            ui.vertical_centered(|ui| {
                if design::button(ui, "Clear Filters", ButtonVariant::Outline).clicked() {
                    self.filter_status = None;
                    self.filter_severity = None;
                    self.filter_open_only = false;
                    self.filter_query.clear();
                    self.applied_query.clear();
                    self.reload_list(db);
                }
                ui.add_space(4.0);
            });
        } else if design::empty_state_cta(
            ui,
            Icon::AlertTriangle,
            "No incidents yet",
            "Track outages and recurring problems — create your first incident.",
            "New Incident",
        ) {
            self.show_new = true;
        }
    }

    fn lifecycle_card_ui(
        &mut self,
        ui: &mut egui::Ui,
        db: &DbHandle,
        incident: &serde_json::Value,
    ) -> Option<NavRequest> {
        let status = str_field(incident, "status");
        let severity = str_field(incident, "severity");
        let code = str_field(incident, "code");
        let incident_title = str_field(incident, "title");
        let incident_id = i64_field(incident, "id");
        let mut nav: Option<NavRequest> = None;
        design::card_titled(
            ui,
            "Lifecycle",
            Some("update this incident as it develops"),
            |ui| {
                ui.horizontal(|ui| {
                    design::field_label(ui, "Status");
                    let active = INCIDENT_STATUSES
                        .iter()
                        .position(|s| *s == status)
                        .unwrap_or(0);
                    if let Some(i) =
                        design::segmented(ui, "incident-status-edit", &INCIDENT_STATUSES, active)
                    {
                        self.set_status(db, INCIDENT_STATUSES[i]);
                    }
                });
                ui.horizontal(|ui| {
                    design::field_label(ui, "Severity");
                    let active = INCIDENT_SEVERITIES
                        .iter()
                        .position(|s| *s == severity)
                        .unwrap_or(0);
                    if let Some(i) = design::segmented(
                        ui,
                        "incident-severity-edit",
                        &INCIDENT_SEVERITIES,
                        active,
                    ) {
                        self.set_severity(db, INCIDENT_SEVERITIES[i]);
                    }
                });
                ui.horizontal(|ui| {
                    design::field_label(ui, "Owner");
                    let owner_label = self
                        .owner_pick
                        .and_then(|id| {
                            self.users
                                .iter()
                                .find(|(uid, _)| *uid == id)
                                .map(|(_, name)| name.clone())
                        })
                        .or_else(|| opt_str_field(incident, "owner_name"))
                        .unwrap_or_else(|| "Unassigned".into());
                    design::select(ui, "incident-owner", &owner_label, 200.0, |ui| {
                        ui.selectable_value(&mut self.owner_pick, None, "Unassigned");
                        for (id, name) in self.users.clone() {
                            ui.selectable_value(&mut self.owner_pick, Some(id), &name);
                        }
                    });
                    if design::button(ui, "Set Owner", ButtonVariant::Secondary)
                        .on_hover_text("the owner shows in the header line and the list")
                        .clicked()
                    {
                        self.set_owner(db, self.owner_pick);
                    }
                });
                if design::button(ui, "Delete Incident", ButtonVariant::Destructive)
                    .on_hover_text(
                        "asks for confirmation — the incident and its links, \
                         notes and events are removed",
                    )
                    .clicked()
                    && nav.is_none()
                {
                    nav = Some(NavRequest::Confirm(ConfirmRequest::delete_incident(
                        incident_id,
                        &code,
                        &incident_title,
                    )));
                }
            },
        );
        nav
    }

    fn linked_column_ui(
        &mut self,
        column: &mut egui::Ui,
        db: &DbHandle,
        t: &'static design::Tokens,
    ) -> Option<NavRequest> {
        let conversations = self.conversations.clone();
        let releases = self.releases.clone();
        let link_conversation = self.link_conversation.clone();
        let mut nav: Option<NavRequest> = None;
        design::card_titled(
            column,
            &format!("Linked conversations ({})", conversations.len()),
            None,
            |ui| {
                for conv in &conversations {
                    let conv_id = i64_field(conv, "conversation_id");
                    ui.horizontal(|ui| {
                        let response = ui
                            .add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "#{} · {}",
                                        i64_field(conv, "number"),
                                        str_field(conv, "subject")
                                    ))
                                    .size(design::scale::text::SMALL)
                                    .color(t.primary),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_text("open this conversation in the Inbox");
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if response.clicked() && nav.is_none() {
                            nav = Some(NavRequest::OpenConversation(conv_id));
                        }
                        if design::button(ui, "Unlink", ButtonVariant::Text)
                            .on_hover_text(
                                "remove the link — the conversation itself \
                                 is untouched",
                            )
                            .clicked()
                        {
                            self.unlink(db, conv_id);
                        }
                    });
                }
                ui.add_space(design::scale::space::SP1);
                design::form_row(ui, "link #", |ui| {
                    let mut link = link_conversation;
                    let response = ui.add_sized(
                        [90.0, design::scale::CONTROL_H],
                        egui::TextEdit::singleline(&mut link).hint_text("id"),
                    );
                    if response.changed() {
                        self.link_conversation = link;
                    }
                });
                if design::button(ui, "Link", ButtonVariant::Primary).clicked() {
                    self.link(db);
                }
            },
        );
        column.add_space(design::scale::space::SP2);
        if !releases.is_empty() {
            design::card_titled(
                column,
                &format!("Releases ({})", releases.len()),
                None,
                |ui| {
                    for release in &releases {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {}",
                                str_field(release, "version_label"),
                                str_field(release, "released_at")
                            ))
                            .size(design::scale::text::SMALL)
                            .color(t.foreground),
                        );
                    }
                },
            );
            column.add_space(design::scale::space::SP2);
        }
        nav
    }

    fn info_column_ui(&mut self, column: &mut egui::Ui, db: &DbHandle, t: &'static design::Tokens) {
        let customers = self.customers.clone();
        let notes = self.notes.clone();
        design::card_titled(
            column,
            &format!("Affected customers ({})", customers.len()),
            None,
            |ui| {
                for customer in &customers {
                    ui.label(
                        egui::RichText::new(str_field(customer, "name"))
                            .size(design::scale::text::SMALL)
                            .color(t.foreground),
                    );
                }
            },
        );
        column.add_space(design::scale::space::SP2);
        design::card_titled(column, &format!("Notes ({})", notes.len()), None, |ui| {
            for note in &notes {
                design::card(ui, |ui| {
                    ui.label(
                        egui::RichText::new(str_field(note, "created_at"))
                            .size(design::scale::text::META)
                            .color(t.muted_foreground),
                    );
                    ui.label(
                        egui::RichText::new(str_field(note, "body"))
                            .size(design::scale::text::SMALL)
                            .color(t.foreground),
                    );
                });
            }
            ui.add_space(design::scale::space::SP1);
            ui.add_sized(
                [ui.available_width(), 70.0],
                egui::TextEdit::multiline(&mut self.new_note).hint_text("write an incident note…"),
            );
            if design::button(ui, "Add Note", ButtonVariant::Primary).clicked() {
                self.add_note(db);
            }
        });
    }

    fn edit_slot(&mut self, field: &str) -> &mut String {
        match field {
            "description" => &mut self.edit_description,
            "customer_safe_explanation" => &mut self.edit_customer_safe,
            "workaround" => &mut self.edit_workaround,
            "resolution" => &mut self.edit_resolution,
            _ => &mut self.edit_description,
        }
    }

    pub(crate) fn close_panel(&mut self) {
        self.panel_open = false;
        self.selected = None;
        self.detail = None;
        self.impact = None;
    }

    fn new_incident_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        design::card_titled(ui, "New Incident", None, |ui| {
            design::form_grid(ui, "incident-new", |ui| {
                design::field_label(ui, "Title");
                ui.add_sized(
                    [260.0, design::scale::CONTROL_H],
                    egui::TextEdit::singleline(&mut self.new_title).hint_text("incident title"),
                );
                ui.end_row();
                design::field_label(ui, "Status");
                egui::ComboBox::from_id_salt("incident-new-status")
                    .width(170.0)
                    .selected_text(self.new_status.clone())
                    .show_ui(ui, |ui| {
                        for status in INCIDENT_STATUSES {
                            ui.selectable_value(&mut self.new_status, status.into(), status);
                        }
                    });
                ui.end_row();
                design::field_label(ui, "Severity");
                egui::ComboBox::from_id_salt("incident-new-severity")
                    .width(170.0)
                    .selected_text(self.new_severity.clone())
                    .show_ui(ui, |ui| {
                        for severity in INCIDENT_SEVERITIES {
                            ui.selectable_value(&mut self.new_severity, severity.into(), severity);
                        }
                    });
                ui.end_row();
                design::field_label(ui, "Description");
                ui.add_sized(
                    [320.0, 70.0],
                    egui::TextEdit::multiline(&mut self.new_description)
                        .hint_text("what is happening"),
                );
                ui.end_row();
                design::field_label(ui, "Conversation ids");
                ui.add_sized(
                    [260.0, design::scale::CONTROL_H],
                    egui::TextEdit::singleline(&mut self.new_conversation_ids)
                        .hint_text("comma-separated ids"),
                )
                .on_hover_text("comma-separated local conversation ids");
                ui.end_row();
            });
            ui.add_space(design::scale::space::SP1);
            if design::button(ui, "Create Incident", ButtonVariant::Primary)
                .on_hover_text("create with the fields above")
                .clicked()
            {
                self.create(db);
            }
        });
    }
}

impl Default for IncidentsPage {
    fn default() -> Self {
        Self::new()
    }
}

fn incident_row(ui: &mut egui::Ui, row: &serde_json::Value) -> Option<i64> {
    let id = i64_field(row, "id");
    let code = str_field(row, "code");
    let title = str_field(row, "title");
    let status = str_field(row, "status");
    let severity = str_field(row, "severity");
    let convs = i64_field(row, "conversation_count");
    let t = design::tokens(ui);
    design::dt_cell(
        ui,
        90.0,
        egui::RichText::new(&code)
            .size(design::scale::text::BODY)
            .strong()
            .color(t.foreground),
        false,
    );
    design::dt_cell(
        ui,
        240.0,
        egui::RichText::new(&title)
            .size(design::scale::text::BODY)
            .color(t.foreground),
        false,
    );
    ui.allocate_ui_with_layout(
        egui::vec2(110.0, design::scale::ROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            design::badge(ui, &severity, severity_tone(&severity));
        },
    );
    ui.allocate_ui_with_layout(
        egui::vec2(120.0, design::scale::ROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            design::badge(ui, &status, incident_status_tone(&status));
        },
    );
    design::dt_cell(
        ui,
        110.0,
        egui::RichText::new(convs.to_string())
            .size(design::scale::text::SMALL_HALF)
            .monospace()
            .color(t.foreground),
        true,
    );
    let mut picked: Option<i64> = None;
    ui.allocate_ui_with_layout(
        egui::vec2(70.0, design::scale::ROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            if design::button(ui, "Open", ButtonVariant::Outline)
                .on_hover_text(format!(
                    "open {code} — linked conversations, notes, releases"
                ))
                .clicked()
            {
                picked = Some(id);
            }
        },
    );
    picked
}

fn impact_stat(
    ui: &mut egui::Ui,
    t: &'static design::Tokens,
    label: &str,
    impact: &serde_json::Value,
    key: &str,
) {
    ui.vertical(|ui| {
        ui.label(
            egui::RichText::new(label)
                .size(design::scale::text::META)
                .color(t.muted_foreground),
        );
        ui.label(
            egui::RichText::new(i64_field(impact, key).to_string())
                .size(design::scale::text::BODY)
                .strong()
                .color(t.foreground),
        );
    });
}

fn incident_detail_header(
    ui: &mut egui::Ui,
    incident: &serde_json::Value,
    t: &'static design::Tokens,
) {
    let status = str_field(incident, "status");
    let severity = str_field(incident, "severity");

    let code = str_field(incident, "code");
    let incident_title = str_field(incident, "title");
    ui.vertical(|ui| {
        ui.label(
            egui::RichText::new(format!("{code} · {incident_title}"))
                .size(design::scale::text::LEAD)
                .strong()
                .color(t.foreground),
        );
        let started = opt_str_field(incident, "started_at")
            .map(|s| format!("started: {s}"))
            .unwrap_or_else(|| "not started".into());
        let owner = opt_str_field(incident, "owner_name")
            .map(|o| format!(" · owner: {o}"))
            .unwrap_or_default();
        design::hint_text(ui, &format!("{started}{owner}"));
        ui.horizontal(|ui| {
            design::badge(ui, &status, incident_status_tone(&status));
            design::badge(ui, &severity, severity_tone(&severity));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testsupport::fixture;

    #[test]
    fn create_incident_lists_and_details() {
        let db = fixture(vec![(
            "conv",
            1,
            "Export broken",
            "active",
            "email",
            1,
            5,
            9,
        )]);
        let mut page = IncidentsPage::new();
        page.reload_list(&db);
        assert_eq!(page.total, 0);

        page.new_title = "Checkout outage".into();
        page.new_status = "investigating".into();
        page.new_severity = "sev2".into();
        page.new_description = "Payments failing since deploy".into();
        page.new_conversation_ids = "1, 999".into();
        page.create(&db);

        assert!(page.error.is_none(), "{:?}", page.error);
        assert_eq!(page.total, 1);
        let row = page.rows[0].clone();
        assert_eq!(str_field(&row, "title"), "Checkout outage");
        assert_eq!(str_field(&row, "status"), "investigating");
        assert_eq!(str_field(&row, "severity"), "sev2");
        assert_eq!(i64_field(&row, "conversation_count"), 1, "id 999 skipped");
        assert!(page.detail.is_some(), "creation selects the incident");
        assert!(page.panel_open, "creation opens the detail panel");
        assert_eq!(page.conversations.len(), 1);
    }

    #[test]
    fn create_names_the_skipped_conversation_ids() {
        let db = fixture(vec![(
            "conv",
            1,
            "Export broken",
            "active",
            "email",
            1,
            5,
            9,
        )]);
        let mut page = IncidentsPage::new();
        page.new_title = "Checkout outage".into();
        page.new_status = "investigating".into();
        page.new_severity = "sev2".into();
        page.new_conversation_ids = "1, abc, 999".into();
        page.create(&db);

        assert!(page.error.is_none(), "{:?}", page.error);
        let note = page.notice.as_deref().expect("the skips are named");
        assert!(note.contains("999"), "the nonexistent id is named: {note}");
        assert!(note.contains("abc"), "the unparseable id is named: {note}");
        assert!(
            note.contains("linked 1 conversation —"),
            "the kept count is stated: {note}"
        );
        assert_eq!(page.conversations.len(), 1, "the valid id still links");
    }

    #[test]
    fn create_requires_a_title() {
        let db = fixture(Vec::new());
        let mut page = IncidentsPage::new();
        page.create(&db);
        let error = page.error.clone().expect("title required");
        assert!(error.contains("Title"));
    }

    #[test]
    fn notes_append_through_the_workspace() {
        let db = fixture(Vec::new());
        let mut page = IncidentsPage::new();
        page.new_title = "Radar down".into();
        page.create(&db);
        let id = page.selected.expect("selected");

        page.new_note = "Mitigated by rolling back".into();
        page.add_note(&db);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert_eq!(page.notes.len(), 1);
        assert_eq!(
            str_field(&page.notes[0], "body"),
            "Mitigated by rolling back"
        );

        page.new_note = "   ".into();
        page.add_note(&db);
        assert!(page.error.is_some(), "empty note rejected");
        assert_eq!(page.notes.len(), 1);
        let _ = id;
    }

    #[test]
    fn filters_narrow_the_list() {
        let db = fixture(Vec::new());
        db.with_write(|conn| {
            for (title, status) in [("Alpha", "resolved"), ("Beta", "investigating")] {
                spp_core::intelligence_features::create_manual_incident(
                    conn,
                    &ManualIncident {
                        title: title.into(),
                        status: status.into(),
                        severity: "sev3".into(),
                        owner_user_local_id: None,
                        product: None,
                        feature: None,
                        description: None,
                        internal_explanation: None,
                        customer_safe_explanation: None,
                        known_cause: None,
                        workaround: None,
                        resolution: None,
                        started_at: None,
                        conversation_ids: Vec::new(),
                    },
                )
                .expect("incident");
            }
        });
        let mut page = IncidentsPage::new();
        page.reload_list(&db);
        assert_eq!(page.total, 2);

        page.filter_open_only = true;
        page.reload_list(&db);
        assert_eq!(page.total, 1);
        assert_eq!(str_field(&page.rows[0], "title"), "Beta");

        page.filter_open_only = false;
        page.applied_query = "Alpha".into();
        page.reload_list(&db);
        assert_eq!(page.total, 1);
        assert_eq!(str_field(&page.rows[0], "title"), "Alpha");
    }

    fn lifecycle_db() -> (spp_core::db::DbHandle, i64) {
        let db = fixture(vec![(
            "conv",
            1,
            "Checkout broken",
            "active",
            "email",
            1,
            5,
            9,
        )]);
        let id = db
            .with_write(|conn| {
                spp_core::intelligence_features::create_manual_incident(
                    conn,
                    &ManualIncident {
                        title: "Checkout down".into(),
                        status: "investigating".into(),
                        severity: "sev3".into(),
                        owner_user_local_id: None,
                        product: None,
                        feature: None,
                        description: None,
                        internal_explanation: None,
                        customer_safe_explanation: None,
                        known_cause: None,
                        workaround: None,
                        resolution: None,
                        started_at: None,
                        conversation_ids: Vec::new(),
                    },
                )
            })
            .expect("incident");
        (db, id)
    }

    #[test]
    fn audp13_status_severity_and_owner_round_trip() {
        let (db, id) = lifecycle_db();
        let mut page = IncidentsPage::new();
        page.reload_list(&db);
        page.select(&db, id);

        page.set_status(&db, "resolved");
        let incident = page.detail.as_ref().expect("detail");
        let incident = incident.get("incident").unwrap_or(incident);
        assert_eq!(str_field(incident, "status"), "resolved");
        assert!(opt_str_field(incident, "resolved_at").is_some());
        page.reload_list(&db);
        assert_eq!(
            str_field(page.rows.last().expect("rows"), "status"),
            "resolved",
            "resolved incidents sort last"
        );

        page.set_status(&db, "investigating");
        let incident = page.detail.as_ref().expect("detail");
        let incident = incident.get("incident").unwrap_or(incident);
        assert!(opt_str_field(incident, "resolved_at").is_none());

        page.set_severity(&db, "sev1");
        page.set_owner(&db, Some(5));
        let incident = page.detail.as_ref().expect("detail");
        let incident = incident.get("incident").unwrap_or(incident);
        assert_eq!(str_field(incident, "severity"), "sev1");
        assert_eq!(
            incident.get("owner_user_local_id").and_then(|v| v.as_i64()),
            Some(5)
        );
        assert_eq!(
            opt_str_field(incident, "owner_name").as_deref(),
            Some("Ada Lovelace")
        );

        page.set_owner(&db, None);
        let incident = page.detail.as_ref().expect("detail");
        let incident = incident.get("incident").unwrap_or(incident);
        assert!(
            incident
                .get("owner_user_local_id")
                .and_then(|v| v.as_i64())
                .is_none()
        );

        page.set_status(&db, "extinguished");
        assert!(
            page.error
                .as_deref()
                .unwrap_or("")
                .contains("unknown incident status")
        );
        page.error = None;
        page.set_severity(&db, "sev9");
        assert!(
            page.error
                .as_deref()
                .unwrap_or("")
                .contains("unknown incident severity")
        );
    }

    #[test]
    fn audp13_lifecycle_text_fields_save_and_clear() {
        let (db, id) = lifecycle_db();
        let mut page = IncidentsPage::new();
        page.reload_list(&db);
        page.select(&db, id);

        page.edit_workaround = "Clear the cache".into();
        page.save_field(&db, "workaround", &page.edit_workaround.clone());
        let incident = page.detail.as_ref().expect("detail");
        let incident = incident.get("incident").unwrap_or(incident);
        assert_eq!(
            opt_str_field(incident, "workaround").as_deref(),
            Some("Clear the cache")
        );
        assert_eq!(page.edit_workaround, "Clear the cache");

        page.edit_resolution = "   ".into();
        page.save_field(&db, "resolution", &page.edit_resolution.clone());
        let incident = page.detail.as_ref().expect("detail");
        let incident = incident.get("incident").unwrap_or(incident);
        assert!(opt_str_field(incident, "resolution").is_none());

        page.save_field(&db, "title", "nope");
        assert!(page.error.as_deref().unwrap_or("").contains("not editable"));
    }

    #[test]
    fn audp13_unlink_and_events() {
        let (db, id) = lifecycle_db();
        let conv_id = 1;
        db.with_write(|conn| {
            spp_core::intelligence_features::link_incident_conversation(conn, id, conv_id, "manual")
        })
        .expect("link");

        let mut page = IncidentsPage::new();
        page.reload_list(&db);
        page.select(&db, id);
        assert_eq!(page.conversations.len(), 1);

        page.unlink(&db, conv_id);
        assert!(page.conversations.is_empty(), "the link is gone");
        let events: i64 = db
            .with_read(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM incident_events WHERE event_type = 'conversation_unlinked'",
                    [],
                    |r| r.get(0),
                )
            })
            .expect("events");
        assert_eq!(events, 1, "the unlink is audited");
    }
}
