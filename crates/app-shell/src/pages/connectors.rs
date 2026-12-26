use std::path::PathBuf;

use eframe::egui;
use spp_core::db::DbHandle;
use spp_core::event_bus::EventBus;

use super::{ConfirmRequest, NavRequest, i64_field, opt_str_field, str_field};
use crate::design::{self, BadgeTone, ButtonVariant};
use crate::icons::Icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Http,
    Csv,
}

impl Kind {
    const ALL: [Self; 2] = [Self::Http, Self::Csv];

    fn label(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Csv => "csv",
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Csv => "csv",
        }
    }

    fn parse(s: &str) -> Self {
        if s == "http" { Self::Http } else { Self::Csv }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    None,
    Header,
    Bearer,
}

impl AuthMode {
    const ALL: [Self; 3] = [Self::None, Self::Header, Self::Bearer];

    fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Header => "header",
            Self::Bearer => "bearer",
        }
    }
}

fn auth_json(
    mode: AuthMode,
    header_name: &str,
    header_value: &str,
    token: &str,
) -> serde_json::Value {
    let mut auth = serde_json::Map::new();
    match mode {
        AuthMode::None => {}
        AuthMode::Header => {
            auth.insert("mode".into(), "header".into());
            auth.insert("headerName".into(), header_name.trim().into());
            if !header_value.trim().is_empty() {
                auth.insert("headerValue".into(), header_value.trim().into());
            }
        }
        AuthMode::Bearer => {
            auth.insert("mode".into(), "bearer".into());
            if !token.trim().is_empty() {
                auth.insert("token".into(), token.trim().into());
            }
        }
    }
    serde_json::Value::Object(auth)
}

struct AuthPrefill {
    mode: AuthMode,
    header_name: String,
    saved_header_value: bool,
    saved_token: bool,
}

fn auth_prefill(record: &serde_json::Value) -> AuthPrefill {
    let auth = record.get("auth").cloned().unwrap_or(serde_json::json!({}));
    let flag = |name: &str| auth.get(name).and_then(|v| v.as_bool()).unwrap_or(false);
    let header_name = |name: &str| {
        auth.get(name)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let mode = auth.get("mode").and_then(|m| m.as_str()).unwrap_or("");
    let mode = match mode {
        "header" => AuthMode::Header,
        "bearer" => AuthMode::Bearer,
        _ => AuthMode::None,
    };
    AuthPrefill {
        mode,
        header_name: header_name("headerName"),
        saved_header_value: flag("hasHeaderValue"),
        saved_token: flag("hasToken"),
    }
}

fn health_tone(health: &str) -> BadgeTone {
    match health {
        "ok" => BadgeTone::Success,
        "stale" => BadgeTone::Warning,
        "error" => BadgeTone::Destructive,
        _ => BadgeTone::Neutral,
    }
}

pub struct ConnectorsPage {
    connectors: Vec<serde_json::Value>,
    selected: Option<i64>,
    rows: Vec<serde_json::Value>,
    rows_total: i64,
    rows_query: String,
    show_new: bool,
    edit_id: Option<i64>,
    new_name: String,
    new_kind: Kind,
    new_file: String,
    new_url: String,
    new_auth_mode: AuthMode,
    new_header_name: String,
    new_header_value: String,
    new_token: String,
    saved_header_value: bool,
    saved_token: bool,
    new_refresh_seconds: String,
    new_allowed_ai: bool,
    message: Option<String>,
    error: Option<String>,
    data_dir: Option<PathBuf>,
    loaded: bool,
}

impl ConnectorsPage {
    #[must_use]
    pub fn new() -> Self {
        Self {
            connectors: Vec::new(),
            loaded: false,
            selected: None,
            rows: Vec::new(),
            rows_total: 0,
            rows_query: String::new(),
            show_new: false,
            edit_id: None,
            new_name: String::new(),
            new_kind: Kind::Csv,
            new_file: String::new(),
            new_url: String::new(),
            new_auth_mode: AuthMode::None,
            new_header_name: String::new(),
            new_header_value: String::new(),
            new_token: String::new(),
            saved_header_value: false,
            saved_token: false,
            new_refresh_seconds: "3600".into(),
            new_allowed_ai: false,
            message: None,
            error: None,
            data_dir: None,
        }
    }

    pub(crate) fn set_data_dir(&mut self, data_dir: PathBuf) {
        self.data_dir = Some(data_dir);
    }

    pub(crate) fn invalidate(&mut self) {
        self.loaded = false;
        self.connectors.clear();
        self.rows.clear();
    }

    fn reload(&mut self, db: &DbHandle) {
        let connectors = db.with_read(spp_core::connectors::list);
        match connectors {
            Ok(connectors) => {
                self.connectors = connectors;
                self.error = None;
                if let Some(id) = self.selected
                    && !self.connectors.iter().any(|c| i64_field(c, "id") == id)
                {
                    self.selected = None;
                    self.rows.clear();
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.loaded = true;
        if let Some(id) = self.selected {
            self.reload_rows(db, id);
        }
    }

    fn reload_rows(&mut self, db: &DbHandle, id: i64) {
        let q = self.rows_query.trim().to_string();
        let result = db.with_read(|conn| {
            spp_core::connectors::list_rows(
                conn,
                id,
                if q.is_empty() { None } else { Some(q.as_str()) },
                50,
                0,
            )
        });
        match result {
            Ok((rows, total)) => {
                self.rows = rows;
                self.rows_total = total;
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn ensure_loaded(&mut self, db: &DbHandle) {
        if !self.loaded {
            self.reload(db);
        }
    }

    fn validate_form(&mut self) -> Option<(String, i64, serde_json::Value, serde_json::Value)> {
        let name = self.new_name.trim().to_string();
        if name.is_empty() {
            self.error = Some("name required".into());
            return None;
        }
        let refresh_seconds: i64 = match self.new_refresh_seconds.trim().parse::<i64>() {
            Ok(v) if (60..=86_400).contains(&v) => v,
            _ => {
                self.error =
                    Some("refresh seconds must be a whole number between 60 and 86400".into());
                return None;
            }
        };
        let (file, url) = match self.new_kind {
            Kind::Csv => {
                if self.new_file.trim().is_empty() {
                    self.error = Some("file path required for a csv connector".into());
                    return None;
                }
                (self.new_file.trim().to_string(), String::new())
            }
            Kind::Http => {
                if self.new_url.trim().is_empty() {
                    self.error = Some("url required for an http connector".into());
                    return None;
                }
                (String::new(), self.new_url.trim().to_string())
            }
        };
        if self.new_kind == Kind::Http {
            match self.new_auth_mode {
                AuthMode::Header
                    if self.new_header_name.trim().is_empty()
                        || (self.new_header_value.trim().is_empty()
                            && !self.saved_header_value) =>
                {
                    self.error = Some("header auth needs both a header name and a value".into());
                    return None;
                }
                AuthMode::Bearer if self.new_token.trim().is_empty() && !self.saved_token => {
                    self.error = Some("bearer auth needs a token".into());
                    return None;
                }
                _ => {}
            }
        }
        let config = serde_json::json!({
            "kind": self.new_kind.as_str(),
            "file": file,
            "url": url,
        });
        let auth = if self.new_kind == Kind::Http {
            auth_json(
                self.new_auth_mode,
                &self.new_header_name,
                &self.new_header_value,
                &self.new_token,
            )
        } else {
            serde_json::json!({})
        };
        Some((name, refresh_seconds, config, auth))
    }

    fn create(&mut self, db: &DbHandle) {
        let Some((name, refresh_seconds, config, auth)) = self.validate_form() else {
            return;
        };
        let result = db.with_write(|conn| {
            spp_core::connectors::create(
                conn,
                &name,
                self.new_kind.as_str(),
                &config,
                &auth,
                "manual",
                refresh_seconds,
                self.new_allowed_ai,
            )
        });
        match result {
            Ok(record) => {
                self.show_new = false;
                self.new_name.clear();
                self.new_header_value.clear();
                self.new_token.clear();
                self.saved_header_value = false;
                self.saved_token = false;
                self.selected = Some(i64_field(&record, "id"));
                self.message = Some(format!("connector {name} created"));
                self.reload(db);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn save_edit(&mut self, db: &DbHandle) {
        let Some(id) = self.edit_id else { return };
        let Some((name, refresh_seconds, config, auth)) = self.validate_form() else {
            return;
        };
        let result = db.with_write(|conn| {
            spp_core::connectors::update(
                conn,
                id,
                &name,
                self.new_kind.as_str(),
                &config,
                &auth,
                "manual",
                refresh_seconds,
                self.new_allowed_ai,
            )
        });
        match result {
            Ok(record) => {
                self.edit_id = None;
                self.show_new = false;
                self.new_header_value.clear();
                self.new_token.clear();
                self.saved_header_value = false;
                self.saved_token = false;
                self.selected = Some(i64_field(&record, "id"));
                self.message = Some(format!("connector {name} updated"));
                self.reload(db);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn start_edit(&mut self, record: &serde_json::Value) {
        self.edit_id = Some(i64_field(record, "id"));
        self.show_new = true;
        self.error = None;
        self.message = None;
        self.new_name = str_field(record, "name");
        self.new_kind = Kind::parse(&str_field(record, "kind"));
        let config = record
            .get("config")
            .cloned()
            .unwrap_or(serde_json::json!({}));
        self.new_file = config
            .get("file")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        self.new_url = config
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        self.new_refresh_seconds = i64_field(record, "refresh_seconds").to_string();
        self.new_allowed_ai = i64_field(record, "allowed_ai") != 0;
        let prefill = auth_prefill(record);
        self.new_auth_mode = prefill.mode;
        self.new_header_name = prefill.header_name;
        self.new_header_value = String::new();
        self.new_token = String::new();
        self.saved_header_value = prefill.saved_header_value;
        self.saved_token = prefill.saved_token;
    }

    fn close_form(&mut self) {
        self.show_new = false;
        self.edit_id = None;
        self.error = None;
        self.saved_header_value = false;
        self.saved_token = false;
    }

    pub fn delete(&mut self, db: &DbHandle, id: i64) -> spp_core::Result<()> {
        let result = db.with_write(|conn| spp_core::connectors::delete(conn, id));
        match &result {
            Ok(_) => {
                if self.selected == Some(id) {
                    self.selected = None;
                    self.rows.clear();
                }
                self.message = Some("connector deleted".into());
                self.reload(db);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        result.map(|_| ())
    }

    pub fn refresh(&mut self, db: &DbHandle, bus: &EventBus, id: i64) {
        let db = db.clone();
        let bus = bus.clone();
        let data_dir = self.data_dir.clone().unwrap_or_else(std::env::temp_dir);
        spp_core::log_failure(
            std::thread::Builder::new()
                .name("spp-connector-refresh".to_string())
                .spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build();
                    if let Ok(rt) = runtime {
                        rt.block_on(async move {
                            spp_core::log_failure(
                                spp_core::connectors::refresh(&db, Some(&bus), id, &data_dir).await,
                                "refresh the connector",
                            );
                        });
                    }
                }),
            "spawn the background thread",
        );
        self.message = Some("refresh started".into());
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, db: &DbHandle, bus: &EventBus) -> Option<NavRequest> {
        self.ensure_loaded(db);

        design::page_header(
            ui,
            "Connectors",
            Some(
                "Attach external data sources (HTTP endpoints, CSV files inside the data \
                 directory) as read-only tables; the AI tools can query them when allowed.",
            ),
            |ui| {
                if design::button_with_icon(ui, Icon::Plus, "New Connector", ButtonVariant::Primary)
                    .clicked()
                {
                    self.show_new = !self.show_new;
                    if self.show_new && self.edit_id.is_none() {
                        self.saved_header_value = false;
                        self.saved_token = false;
                    }
                }
                design::page_counter(ui, &format!("{} connectors", self.connectors.len()));
            },
        );
        if let Some(message) = &self.message {
            design::success_text(ui, &format!("status: {message}"));
        }
        if let Some(err) = &self.error {
            design::error_note(ui, err);
        }
        design::divider(ui);

        if self.show_new {
            self.new_connector_ui(ui, db);
            ui.add_space(10.0);
        }

        let connectors = self.connectors.clone();
        let mut picked: Option<i64> = None;
        let mut deleted: Option<(i64, String)> = None;
        let mut refreshed: Option<i64> = None;
        let mut edit_requested: Option<serde_json::Value> = None;
        connectors_table(
            ui,
            &connectors,
            self.selected,
            &mut picked,
            &mut deleted,
            &mut refreshed,
            &mut edit_requested,
        );
        if let Some(id) = picked {
            self.selected = Some(id);
            self.reload_rows(db, id);
        }
        if let Some(record) = edit_requested {
            self.start_edit(&record);
        }
        if let Some(id) = refreshed {
            self.refresh(db, bus, id);
        }
        let nav = deleted
            .map(|(id, name)| NavRequest::Confirm(ConfirmRequest::delete_connector(id, &name)));

        if self.selected.is_some() {
            ui.add_space(10.0);
            self.rows_ui(ui, db);
        }
        if !connectors.is_empty() {
            design::list_end_note(
                ui,
                &format!(
                    "{} connector{} · read-only tables the AI tools can query",
                    connectors.len(),
                    if connectors.len() == 1 { "" } else { "s" }
                ),
            );
        }
        nav
    }

    fn rows_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let t = design::tokens(ui);
        let rows = self.rows.clone();
        let rows_query = self.rows_query.clone();
        let rows_total = self.rows_total;
        design::card(ui, |ui| {
            design::section_title(ui, &format!("Rows ({rows_total})"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let mut q = rows_query;
                let response = ui.add_sized(
                    [220.0, design::scale::CONTROL_H],
                    egui::TextEdit::singleline(&mut q).hint_text("search rows…"),
                );
                if response.changed() {
                    self.rows_query = q;
                }
                if design::button_with_icon(ui, Icon::Search, "Search", ButtonVariant::Primary)
                    .clicked()
                    && let Some(id) = self.selected
                {
                    self.reload_rows(db, id);
                }
            });
            if rows.is_empty() {
                design::empty_state(
                    ui,
                    Icon::Plug,
                    "No rows",
                    "Create the connector with data or run a refresh.",
                );
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("connector-rows")
                .show(ui, |ui| {
                    for row in &rows {
                        let data = row.get("data").and_then(|d| d.as_str()).unwrap_or("");
                        ui.monospace(
                            egui::RichText::new(format!("{} {data}", i64_field(row, "id")))
                                .color(t.foreground),
                        );
                    }
                });
        });
    }

    fn new_connector_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let editing = self.edit_id.is_some();
        design::card(ui, |ui| {
            design::section_title(
                ui,
                if editing {
                    "Edit Connector"
                } else {
                    "New Connector"
                },
            );
            design::form_grid(ui, "connector-new", |ui| {
                let name_label = design::field_label(ui, "Name");
                ui.add_sized(
                    [220.0, design::scale::CONTROL_H],
                    egui::TextEdit::singleline(&mut self.new_name).hint_text("connector name"),
                )
                .labelled_by(name_label.id);
                ui.end_row();
                design::field_label(ui, "Kind");
                ui.horizontal(|ui| {
                    for kind in Kind::ALL {
                        if design::chip(ui, self.new_kind == kind, kind.label()).clicked() {
                            self.new_kind = kind;
                        }
                    }
                });
                ui.end_row();
                match self.new_kind {
                    Kind::Csv => {
                        let file_label = design::field_label(ui, "File (data dir)");
                        ui.add_sized(
                            [260.0, design::scale::CONTROL_H],
                            egui::TextEdit::singleline(&mut self.new_file).hint_text("billing.csv"),
                        )
                        .on_hover_text("relative to the app data directory")
                        .labelled_by(file_label.id);
                        ui.end_row();
                    }
                    Kind::Http => {
                        let url_label = design::field_label(ui, "Url");
                        ui.add_sized(
                            [280.0, design::scale::CONTROL_H],
                            egui::TextEdit::singleline(&mut self.new_url).hint_text("https://…"),
                        )
                        .labelled_by(url_label.id);
                        ui.end_row();
                    }
                }
                let refresh_label = design::field_label(ui, "Refresh seconds");
                ui.add_sized(
                    [140.0, design::scale::CONTROL_H],
                    egui::TextEdit::singleline(&mut self.new_refresh_seconds).hint_text("3600"),
                )
                .labelled_by(refresh_label.id);
                ui.end_row();
                design::field_label(ui, "Allow AI");
                ui.checkbox(&mut self.new_allowed_ai, "AI tools may query");
                ui.end_row();
            });
            self.connector_auth_fields(ui);
            ui.horizontal(|ui| {
                if design::button(
                    ui,
                    if editing { "Save Changes" } else { "Create" },
                    ButtonVariant::Primary,
                )
                .clicked()
                {
                    if editing {
                        self.save_edit(db);
                    } else {
                        self.create(db);
                    }
                }
                if editing
                    && design::button(ui, design::CANCEL_LABEL, ButtonVariant::Outline).clicked()
                {
                    self.close_form();
                }
            });
        });
    }

    fn connector_auth_fields(&mut self, ui: &mut egui::Ui) {
        if self.new_kind == Kind::Http {
            ui.add_space(4.0);
            design::form_grid(ui, "connector-auth", |ui| {
                design::field_label(ui, "Credentials");
                ui.horizontal(|ui| {
                    for mode in AuthMode::ALL {
                        if design::chip(ui, self.new_auth_mode == mode, mode.label()).clicked() {
                            self.new_auth_mode = mode;
                        }
                    }
                })
                .response
                .on_hover_text(
                    "http connectors only — a custom header (e.g. an API key) \
                     or a bearer token; csv connectors read local files",
                );
                ui.end_row();
                match self.new_auth_mode {
                    AuthMode::None => {}
                    AuthMode::Header => {
                        let hn_label = design::field_label(ui, "Header name");
                        ui.add_sized(
                            [180.0, design::scale::CONTROL_H],
                            egui::TextEdit::singleline(&mut self.new_header_name)
                                .hint_text("X-Api-Key"),
                        )
                        .labelled_by(hn_label.id);
                        ui.end_row();
                        let hv_label = design::field_label(ui, "Header value");
                        let hint = if self.saved_header_value {
                            "saved — enter a new value to replace it"
                        } else {
                            "the API key value"
                        };
                        ui.add_sized(
                            [260.0, design::scale::CONTROL_H],
                            egui::TextEdit::singleline(&mut self.new_header_value)
                                .password(true)
                                .hint_text(hint),
                        )
                        .labelled_by(hv_label.id);
                        ui.end_row();
                    }
                    AuthMode::Bearer => {
                        let token_label = design::field_label(ui, "Bearer token");
                        let hint = if self.saved_token {
                            "saved — enter a new token to replace it"
                        } else {
                            "the bearer token"
                        };
                        ui.add_sized(
                            [280.0, design::scale::CONTROL_H],
                            egui::TextEdit::singleline(&mut self.new_token)
                                .password(true)
                                .hint_text(hint),
                        )
                        .labelled_by(token_label.id);
                        ui.end_row();
                    }
                }
            });
        }
    }
}

impl Default for ConnectorsPage {
    fn default() -> Self {
        Self::new()
    }
}

fn connectors_table(
    ui: &mut egui::Ui,
    connectors: &[serde_json::Value],
    selected: Option<i64>,
    picked: &mut Option<i64>,
    deleted: &mut Option<(i64, String)>,
    refreshed: &mut Option<i64>,
    edit_requested: &mut Option<serde_json::Value>,
) {
    if connectors.is_empty() {
        design::empty_state(
            ui,
            Icon::Plug,
            "No connectors yet",
            "Create a connector with \"New Connector\" above — HTTP endpoints \
             and CSV files attach as read-only tables the AI tools can query.",
        );
    } else {
        design::data_table(
            ui,
            "connector-table",
            &["name", "kind", "health", "refresh", "last sync", ""],
            connectors.len(),
            26.0,
            |ui, i| {
                connector_row(
                    ui,
                    &connectors[i],
                    selected,
                    picked,
                    refreshed,
                    edit_requested,
                    deleted,
                );
            },
        );
    }
}

fn connector_row(
    ui: &mut egui::Ui,
    record: &serde_json::Value,
    selected: Option<i64>,
    picked: &mut Option<i64>,
    refreshed: &mut Option<i64>,
    edit_requested: &mut Option<serde_json::Value>,
    deleted: &mut Option<(i64, String)>,
) {
    let t = design::tokens(ui);
    let id = i64_field(record, "id");
    let name = str_field(record, "name");
    let kind = str_field(record, "kind");
    let health = str_field(record, "health");
    let refresh_method = str_field(record, "refresh_method");
    let last_sync =
        opt_str_field(record, "last_sync_at").unwrap_or_else(|| design::MISSING_VALUE.into());
    let last_sync_rows = record.get("last_sync_rows").and_then(|v| v.as_i64());
    let sync_label = match last_sync_rows {
        Some(n) => format!("{last_sync} · {n} rows"),
        None => last_sync.clone(),
    };
    let sync_hover = opt_str_field(record, "last_sync_error")
        .or_else(|| opt_str_field(record, "last_sync_status"));
    if design::chip(ui, selected == Some(id), &name).clicked() {
        *picked = Some(id);
    }
    ui.monospace(egui::RichText::new(kind).color(t.muted_foreground));
    ui.horizontal(|ui| {
        design::status_dot(ui, health_tone(&health), false);
        design::badge(ui, &health, health_tone(&health));
    });
    ui.label(
        egui::RichText::new(refresh_method)
            .size(13.0)
            .color(t.foreground),
    );
    ui.monospace(egui::RichText::new(sync_label).color(t.muted_foreground))
        .on_hover_text(
            sync_hover.unwrap_or_else(|| "the last refresh outcome for this connector".into()),
        );
    ui.horizontal(|ui| {
        if design::button_with_icon(ui, Icon::Refresh, "refresh", ButtonVariant::Outline)
            .on_hover_text("fetch once now — the outcome lands as a toast and here")
            .clicked()
        {
            *refreshed = Some(id);
        }
        if design::button(ui, design::EDIT_LABEL, ButtonVariant::Outline).clicked() {
            *edit_requested = Some(record.clone());
        }
        if design::button(ui, design::DELETE_LABEL, ButtonVariant::Destructive).clicked() {
            *deleted = Some((id, name.clone()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testsupport::fixture;

    #[test]
    fn create_lists_and_deletes_connectors() {
        let db = fixture(Vec::new());
        let mut page = ConnectorsPage::new();
        page.set_data_dir(std::env::temp_dir());
        page.reload(&db);
        assert!(page.connectors.is_empty());

        page.new_name = "Billing export".into();
        page.new_kind = Kind::Csv;
        page.new_file = "billing.csv".into();
        page.create(&db);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert_eq!(page.connectors.len(), 1);
        let record = page.connectors[0].clone();
        assert_eq!(str_field(&record, "name"), "Billing export");
        assert_eq!(str_field(&record, "kind"), "csv");
        assert_eq!(str_field(&record, "refresh_method"), "manual");
        let id = i64_field(&record, "id");

        let _ = page.delete(&db, id);
        assert!(page.connectors.is_empty());
        assert!(page.selected.is_none());
    }

    #[test]
    fn duplicate_names_are_rejected() {
        let db = fixture(Vec::new());
        let mut page = ConnectorsPage::new();
        page.set_data_dir(std::env::temp_dir());
        page.new_name = "Same".into();
        page.new_file = "a.csv".into();
        page.create(&db);
        assert!(page.error.is_none());

        page.new_name = "Same".into();
        page.create(&db);
        let error = page.error.clone().expect("duplicate rejected");
        assert!(error.contains("already exists"), "got: {error}");
    }

    #[test]
    fn rows_view_reads_seeded_connector_rows() {
        let db = fixture(Vec::new());
        db.with_write(|conn| {
            let record = spp_core::connectors::create(
                conn,
                "Products",
                "csv",
                &serde_json::json!({"kind": "csv", "file": "products.csv"}),
                &serde_json::json!({}),
                "manual",
                3600,
                false,
            )
            .expect("create");
            let id = i64_field(&record, "id");
            conn.execute(
                "INSERT INTO connector_rows (connector_id, row_key, data, fetched_at)
                 VALUES (?1, 'a', '{\"sku\":\"A-1\"}', datetime('now')),
                        (?1, 'b', '{\"sku\":\"B-2\"}', datetime('now'))",
                rusqlite::params![id],
            )
            .expect("rows");
        });
        let mut page = ConnectorsPage::new();
        page.reload(&db);
        assert_eq!(page.connectors.len(), 1);
        let id = i64_field(&page.connectors[0], "id");
        page.selected = Some(id);
        page.reload_rows(&db, id);
        assert_eq!(page.rows_total, 2);
        assert_eq!(page.rows.len(), 2);
    }

    #[test]
    fn audp12_http_credentials_ride_the_create_path() {
        crate::testsupport::install_master_key();
        let db = fixture(Vec::new());
        let mut page = ConnectorsPage::new();
        page.set_data_dir(std::env::temp_dir());
        page.new_name = "Ledger API".into();
        page.new_kind = Kind::Http;
        page.new_url = "https://example.com/ledger".into();
        page.new_auth_mode = AuthMode::Header;
        page.new_header_name = "X-Api-Key".into();
        page.new_header_value = "sekrit".into();
        page.create(&db);
        assert!(page.error.is_none(), "{:?}", page.error);
        let record = page.connectors[0].clone();
        let auth = record.get("auth").cloned().unwrap_or_default();
        assert_eq!(auth.get("mode").and_then(|m| m.as_str()), Some("header"));
        assert_eq!(
            auth.get("headerName").and_then(|v| v.as_str()),
            Some("X-Api-Key")
        );
        assert_eq!(auth.get("headerValue"), None, "the value is never returned");
        assert_eq!(auth.get("hasHeaderValue"), Some(&serde_json::json!(true)));
        assert_eq!(page.new_header_value, "", "the typed value leaves the form");
        let sealed = db.with_read(|conn| {
            spp_core::settings::get_secret(
                conn,
                &format!("connector_auth:{}:headerValue", i64_field(&record, "id")),
            )
        });
        assert_eq!(
            sealed.expect("secret readable").as_deref(),
            Some(b"sekrit".as_slice())
        );
    }

    #[test]
    fn saving_an_edit_without_retyping_the_credential_keeps_it() {
        crate::testsupport::install_master_key();
        let db = fixture(Vec::new());
        let mut page = ConnectorsPage::new();
        page.set_data_dir(std::env::temp_dir());
        page.new_name = "Ledger".into();
        page.new_kind = Kind::Http;
        page.new_url = "https://example.com/a".into();
        page.new_auth_mode = AuthMode::Bearer;
        page.new_token = "tok-1".into();
        page.create(&db);
        assert!(page.error.is_none(), "{:?}", page.error);
        let id = i64_field(&page.connectors[0], "id");
        let token_key = format!("connector_auth:{id}:token");

        page.start_edit(&page.connectors[0].clone());
        assert!(page.saved_token, "the form knows a token is stored");
        assert_eq!(page.new_token, "", "the stored token is not shown");
        page.new_url = "https://example.com/b".into();
        page.save_edit(&db);
        assert!(page.error.is_none(), "{:?}", page.error);

        let sealed = db.with_read(|conn| spp_core::settings::get_secret(conn, &token_key));
        assert_eq!(
            sealed.expect("secret readable").as_deref(),
            Some(b"tok-1".as_slice())
        );
        assert_eq!(page.connectors[0]["auth"]["hasToken"], true);

        page.start_edit(&page.connectors[0].clone());
        page.new_auth_mode = AuthMode::None;
        page.save_edit(&db);
        assert!(page.error.is_none(), "{:?}", page.error);
        let sealed = db.with_read(|conn| spp_core::settings::get_secret(conn, &token_key));
        assert_eq!(
            sealed.expect("secret readable"),
            None,
            "switching it off removes it"
        );
        assert_eq!(page.connectors[0]["auth"]["hasToken"], false);
    }

    #[test]
    fn audp12_incomplete_credentials_are_rejected() {
        let db = fixture(Vec::new());
        let mut page = ConnectorsPage::new();
        page.set_data_dir(std::env::temp_dir());
        page.new_name = "Broken".into();
        page.new_kind = Kind::Http;
        page.new_url = "https://example.com".into();
        page.new_auth_mode = AuthMode::Header;
        page.new_header_name = "X-Api-Key".into();
        page.create(&db);
        let error = page.error.clone().expect("rejected");
        assert!(error.contains("header auth"), "got: {error}");
        assert!(page.connectors.is_empty());

        page.error = None;
        page.new_auth_mode = AuthMode::Bearer;
        page.create(&db);
        let error = page.error.clone().expect("rejected");
        assert!(error.contains("bearer auth"), "got: {error}");
    }

    #[test]
    fn audp12_edit_round_trips_name_source_and_credentials() {
        crate::testsupport::install_master_key();
        let db = fixture(Vec::new());
        let mut page = ConnectorsPage::new();
        page.set_data_dir(std::env::temp_dir());
        page.new_name = "Ledger".into();
        page.new_kind = Kind::Http;
        page.new_url = "https://example.com/a".into();
        page.new_auth_mode = AuthMode::Bearer;
        page.new_token = "tok-1".into();
        page.create(&db);
        assert!(page.error.is_none(), "{:?}", page.error);

        let record = page.connectors[0].clone();
        page.start_edit(&record);
        assert_eq!(page.edit_id, Some(i64_field(&record, "id")));
        assert_eq!(page.new_name, "Ledger");
        assert_eq!(page.new_kind, Kind::Http);
        assert_eq!(page.new_url, "https://example.com/a");
        assert_eq!(page.new_auth_mode, AuthMode::Bearer);
        assert_eq!(
            page.new_token, "",
            "a stored token is never put back on screen"
        );
        assert!(page.saved_token);

        page.new_url = "https://example.com/b".into();
        page.new_auth_mode = AuthMode::Header;
        page.new_header_name = "X-Api-Key".into();
        page.new_header_value = "sekrit".into();
        page.new_token.clear();
        page.save_edit(&db);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert!(page.edit_id.is_none(), "edit mode closes on save");

        let updated = page.connectors[0].clone();
        assert_eq!(
            updated
                .get("config")
                .and_then(|c| c.get("url"))
                .and_then(|v| v.as_str()),
            Some("https://example.com/b")
        );
        let auth = updated.get("auth").cloned().unwrap_or_default();
        assert_eq!(auth.get("mode").and_then(|m| m.as_str()), Some("header"));
        assert_eq!(
            auth.get("headerName").and_then(|v| v.as_str()),
            Some("X-Api-Key")
        );
        assert_eq!(auth.get("hasHeaderValue"), Some(&serde_json::json!(true)));
        assert_eq!(auth.get("hasToken"), Some(&serde_json::json!(false)));
    }

    #[test]
    fn audp12_edit_keeps_its_own_name_but_rejects_a_duplicate() {
        let db = fixture(Vec::new());
        let mut page = ConnectorsPage::new();
        page.set_data_dir(std::env::temp_dir());
        page.new_name = "One".into();
        page.new_file = "one.csv".into();
        page.create(&db);
        page.new_name = "Two".into();
        page.new_file = "two.csv".into();
        page.create(&db);
        assert!(page.error.is_none(), "{:?}", page.error);

        let one = page
            .connectors
            .iter()
            .find(|c| str_field(c, "name") == "One")
            .cloned()
            .expect("one");
        page.start_edit(&one);
        page.new_file = "one-v2.csv".into();
        page.save_edit(&db);
        assert!(page.error.is_none(), "{:?}", page.error);

        let one = page
            .connectors
            .iter()
            .find(|c| str_field(c, "name") == "One")
            .cloned()
            .expect("one");
        page.start_edit(&one);
        page.new_name = "Two".into();
        page.save_edit(&db);
        let error = page.error.clone().expect("duplicate rejected");
        assert!(error.contains("already exists"), "got: {error}");
    }
}
