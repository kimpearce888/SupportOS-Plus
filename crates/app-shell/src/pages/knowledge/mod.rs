use std::path::{Path, PathBuf};

use eframe::egui;
use rusqlite::Connection;
use serde_json::Value;
use spp_core::db::DbHandle;
use spp_core::sync_engine::SyncEngine;
use spp_core::textutil::cap_chars;

use super::{ConfirmRequest, NavRequest, i64_field, str_field};
use crate::design::{self, BadgeTone, ButtonVariant};
use crate::icons::Icon;

const VISIBILITIES: [(&str, &str); 2] = [
    ("internal_only", "internal-only (never in customer drafts)"),
    (
        "customer_safe",
        "customer-safe (may support customer drafts)",
    ),
];

pub(crate) fn run_file_import(
    db: &DbHandle,
    data_dir: &Path,
    file: &str,
) -> spp_core::Result<usize> {
    db.with_write(|conn| {
        let results =
            spp_core::knowledge_store::import_file(conn, data_dir, file, None, "internal_only")?;
        post_import_side_effects(conn, &results, "file");
        Ok(results.len())
    })
}

pub(crate) fn run_manual_import(
    db: &DbHandle,
    source_name: &str,
    title: &str,
    content: &str,
    visibility: &str,
) -> spp_core::Result<usize> {
    if title.trim().is_empty() || content.trim().is_empty() {
        return Err(spp_core::error::Error::Validation(
            "A title and content are required.".to_string(),
        ));
    }
    if !VISIBILITIES.iter().any(|(v, _)| *v == visibility) {
        return Err(spp_core::error::Error::Validation(format!(
            "visibility must be {} or {}.",
            VISIBILITIES[0].0, VISIBILITIES[1].0
        )));
    }
    let source = if source_name.trim().is_empty() {
        "Manual import"
    } else {
        source_name.trim()
    };
    let documents = vec![serde_json::json!({
        "title": title,
        "content": content,
        "format": "markdown",
    })];
    db.with_write(|conn| {
        let results =
            spp_core::knowledge_store::import_manual(conn, source, &documents, visibility)?;
        post_import_side_effects(conn, &results, "manual");
        Ok(results.len())
    })
}

fn post_import_side_effects(conn: &Connection, results: &[Value], mode: &str) {
    spp_core::log_failure(
        spp_core::jobs::enqueue_on(conn, "embeddings", "embed_knowledge_chunks", "{}", 4, 2),
        "enqueue the job",
    );
    let after = serde_json::json!({
        "imported": results.len(),
        "mode": mode,
    });
    spp_core::log_failure(
        spp_core::jobs::audit_entry(
            conn,
            "user",
            "knowledge_imported",
            None,
            None,
            Some(&after.to_string()),
            None,
            None,
            false,
            None,
            None,
        ),
        "write the audit entry",
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Documents,
    Sources,
    Freshness,
    HelpCenter,
    Drafts,
}

impl Tab {
    const ALL: [Self; 5] = [
        Self::Documents,
        Self::Sources,
        Self::Freshness,
        Self::HelpCenter,
        Self::Drafts,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Documents => "Documents",
            Self::Sources => "Sources",
            Self::Freshness => "Freshness",
            Self::HelpCenter => "Help center",
            Self::Drafts => "Article drafts",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DocsStats {
    pub collections: i64,
    pub articles: i64,
    pub published: i64,
    pub draft: i64,
    pub internal: i64,
    pub views: i64,
    pub last_synced: Option<String>,
}

#[must_use]
pub(crate) fn docs_stats(conn: &Connection) -> DocsStats {
    conn.query_row(
        "SELECT (SELECT COUNT(*) FROM docs_collections),
                (SELECT COUNT(*) FROM docs_articles),
                (SELECT COUNT(*) FROM docs_articles WHERE status = 'published'),
                (SELECT COUNT(*) FROM docs_articles WHERE status = 'draft'),
                (SELECT COUNT(*) FROM docs_articles WHERE status = 'internal'),
                (SELECT COALESCE(SUM(views), 0) FROM docs_articles),
                (SELECT MAX(remote_updated_at) FROM docs_articles)",
        [],
        |r| {
            Ok(DocsStats {
                collections: r.get(0)?,
                articles: r.get(1)?,
                published: r.get(2)?,
                draft: r.get(3)?,
                internal: r.get(4)?,
                views: r.get(5)?,
                last_synced: r.get(6)?,
            })
        },
    )
    .unwrap_or_default()
}

#[must_use]
fn docs_collections(conn: &Connection) -> Vec<(i64, String)> {
    conn.prepare("SELECT id, name FROM docs_collections ORDER BY name")
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(|rows| rows.filter_map(|r| r.ok()).collect())
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DocArticle {
    pub id: i64,
    pub collection_name: Option<String>,
    pub name: String,
    pub status: String,
    pub preview: String,
    pub words: i64,
    pub views: i64,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DocsFilter {
    pub collection: Option<i64>,
    pub status: Option<String>,
    pub query: Option<String>,
}

const ARTICLE_SELECT: &str = "SELECT a.id,
       c.name, a.name, COALESCE(a.status, 'draft'), a.preview,
       COALESCE(a.words, 0), COALESCE(a.views, 0), a.remote_updated_at
  FROM docs_articles a
  LEFT JOIN docs_collections c ON c.id = a.collection_local_id";

fn article_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DocArticle> {
    Ok(DocArticle {
        id: r.get(0)?,
        collection_name: r.get(1)?,
        name: r.get(2)?,
        status: r.get(3)?,
        preview: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
        words: r.get(5)?,
        views: r.get(6)?,
        updated_at: r.get(7)?,
    })
}

#[must_use]
pub(crate) fn fts_article_ids(conn: &Connection, q: &str) -> Vec<i64> {
    let tokens = spp_core::search::tokenize(q, 2, 8);
    if tokens.is_empty() {
        return Vec::new();
    }
    let pattern = tokens
        .iter()
        .map(|t| format!("\"{t}\"*"))
        .collect::<Vec<_>>()
        .join(" ");
    conn.prepare("SELECT article_id FROM docs_fts WHERE docs_fts MATCH ?1 ORDER BY rank LIMIT 40")
        .and_then(|mut stmt| {
            stmt.query_map(rusqlite::params![pattern], |r| r.get::<_, i64>(0))
                .map(|rows| {
                    let mut seen = std::collections::HashSet::new();
                    rows.filter_map(|r| r.ok())
                        .filter(|id| seen.insert(*id))
                        .collect()
                })
        })
        .unwrap_or_default()
}

#[must_use]
pub(crate) fn list_articles(conn: &Connection, filter: &DocsFilter) -> Vec<DocArticle> {
    let fts_ids = filter
        .query
        .as_deref()
        .filter(|q| !q.trim().is_empty())
        .map(|q| fts_article_ids(conn, q))
        .unwrap_or_default();
    if filter
        .query
        .as_deref()
        .is_some_and(|q| !q.trim().is_empty())
        && fts_ids.is_empty()
    {
        return Vec::new();
    }

    let mut where_parts: Vec<String> = Vec::new();
    let mut binds: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(collection) = filter.collection {
        where_parts.push(format!("a.collection_local_id = ?{}", binds.len() + 1));
        binds.push(collection.into());
    }
    if let Some(status) = &filter.status {
        where_parts.push(format!("a.status = ?{}", binds.len() + 1));
        binds.push(status.clone().into());
    }
    if !fts_ids.is_empty() {
        let list = fts_ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        where_parts.push(format!("a.id IN ({list})"));
    }
    let where_sql = if where_parts.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_parts.join(" AND "))
    };
    let sql = format!("{ARTICLE_SELECT} {where_sql} ORDER BY a.name LIMIT 200");
    conn.prepare(&sql)
        .and_then(|mut stmt| {
            stmt.query_map(rusqlite::params_from_iter(binds), article_from_row)
                .map(|rows| rows.filter_map(|r| r.ok()).collect())
        })
        .unwrap_or_default()
}

#[must_use]
pub(crate) fn article_detail(conn: &Connection, id: i64) -> Option<(DocArticle, String)> {
    let sql = format!("{ARTICLE_SELECT} WHERE a.id = ?1");
    let summary = conn
        .query_row(&sql, rusqlite::params![id], article_from_row)
        .ok()?;
    let text: Option<String> = conn
        .query_row(
            "SELECT text FROM docs_articles WHERE id = ?1",
            rusqlite::params![id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    Some((summary, text.unwrap_or_default()))
}

#[derive(Debug, Default)]
pub(crate) struct ImportPanel {
    title: String,
    content: String,
    source_name: String,
    visibility: String,
    files: Option<Vec<String>>,
    import_dir: Option<String>,
}

impl ImportPanel {
    fn new() -> Self {
        Self {
            visibility: "internal_only".to_string(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone)]
struct DocEditPanel {
    id: i64,
    title: String,
    content: String,
    visibility: String,
    visibility_note: Option<String>,
}

pub struct KnowledgePage {
    tab: Tab,
    documents: Vec<Value>,
    loaded: bool,
    sources: Vec<Value>,
    freshness: Option<Value>,
    stats: DocsStats,
    collections: Vec<(i64, String)>,
    articles: Vec<DocArticle>,
    filter: DocsFilter,
    search_edit: String,
    collection_pick: Option<i64>,
    status_pick: Option<String>,
    reader: Option<i64>,
    reader_text: Option<(DocArticle, String)>,
    doc_reader: Option<Value>,
    pending_doc: Option<i64>,
    doc_edit: Option<DocEditPanel>,
    status_message: Option<String>,
    error: Option<String>,
    reindex_task: crate::bg_task::BgTask<Result<String, String>>,
    import_task: crate::bg_task::BgTask<Result<String, String>>,
    data_dir: Option<PathBuf>,
    import: ImportPanel,
    drafts: Vec<spp_core::knowledge_store::ArticleDraftRow>,
    gaps: Vec<(i64, String)>,
    draft_pick: Option<i64>,
    gap_pick: Option<i64>,
    publish_collection_pick: Option<i64>,
    query_gaps: Vec<(String, i64)>,
    stale_docs_tracked: u32,
    import_force_open: bool,
}

impl KnowledgePage {
    #[must_use]
    pub fn new() -> Self {
        Self {
            tab: Tab::Documents,
            documents: Vec::new(),
            loaded: false,
            sources: Vec::new(),
            freshness: None,
            stats: DocsStats::default(),
            collections: Vec::new(),
            articles: Vec::new(),
            filter: DocsFilter::default(),
            search_edit: String::new(),
            collection_pick: None,
            status_pick: None,
            reader: None,
            reader_text: None,
            doc_reader: None,
            pending_doc: None,
            doc_edit: None,
            status_message: None,
            error: None,
            data_dir: None,
            import: ImportPanel::new(),
            drafts: Vec::new(),
            gaps: Vec::new(),
            draft_pick: None,
            gap_pick: None,
            publish_collection_pick: None,
            query_gaps: Vec::new(),
            stale_docs_tracked: 0,
            import_force_open: false,
            reindex_task: crate::bg_task::BgTask::new(),
            import_task: crate::bg_task::BgTask::new(),
        }
    }

    pub(crate) fn set_data_dir(&mut self, data_dir: PathBuf) {
        self.data_dir = Some(data_dir);
    }

    fn reload_importable(&mut self) {
        let Some(dir) = self.data_dir.clone() else {
            return;
        };
        let v = spp_core::knowledge_store::importable_files(&dir);
        self.import.files = v.get("files").and_then(Value::as_array).map(|a| {
            a.iter()
                .filter_map(|f| f.as_str().map(str::to_string))
                .collect()
        });
        self.import.import_dir = v.get("dir").and_then(Value::as_str).map(str::to_string);
    }

    pub(crate) fn import_file_action(&mut self, db: &DbHandle, file: &str) {
        let Some(dir) = self.data_dir.clone() else {
            self.error = Some("Import is unavailable (no data directory).".to_string());
            return;
        };
        if self.import_task.is_running() {
            self.error = Some("Another import is already running.".to_string());
            return;
        }
        let handle = db.clone();
        let file = file.to_string();
        if !self.import_task.start("Import", move || {
            run_file_import(&handle, &dir, &file)
                .map(|n| format!("Imported {n} document(s) from file."))
                .map_err(|e| format!("Import failed: {e}"))
        }) {
            self.error = Some("Could not start the import task.".to_string());
        }
    }

    fn apply_import_outcome(&mut self, db: &DbHandle, outcome: Result<String, String>) {
        match outcome {
            Ok(message) => self.status_message = Some(message),
            Err(message) => self.error = Some(message),
        }
        self.reload_all(db);
        self.reload_importable();
    }

    #[cfg(test)]
    pub(crate) fn wait_for_import(&mut self, db: &DbHandle) {
        if let Some(outcome) = self.import_task.wait() {
            self.apply_import_outcome(db, outcome);
        }
    }

    pub(crate) fn manual_import_action(&mut self, db: &DbHandle) {
        match run_manual_import(
            db,
            &self.import.source_name,
            &self.import.title,
            &self.import.content,
            &self.import.visibility,
        ) {
            Ok(n) => {
                self.status_message = Some(format!("Imported {n} document(s)."));
                self.import.title.clear();
                self.import.content.clear();
                self.reload_all(db);
            }
            Err(e) => self.error = Some(format!("Import failed: {e}")),
        }
    }

    pub(crate) fn invalidate(&mut self) {
        self.loaded = false;
        self.documents.clear();
        self.sources.clear();
        self.freshness = None;
        self.articles.clear();
        self.stats = DocsStats::default();
        self.drafts.clear();
        self.gaps.clear();
    }

    fn reload_all(&mut self, db: &DbHandle) {
        let (documents, sources, freshness, stats, collections, articles) = db.with_read(|conn| {
            (
                spp_core::knowledge_store::list_documents(conn, None),
                spp_core::knowledge_store::list_sources(conn),
                Some(spp_core::knowledge_store::freshness_report(conn)),
                docs_stats(conn),
                docs_collections(conn),
                list_articles(conn, &self.filter),
            )
        });
        self.documents = documents;
        self.sources = sources;
        self.freshness = freshness;
        self.stats = stats;
        self.collections = collections;
        self.articles = articles;
        self.loaded = true;
    }

    fn reload_docs(&mut self, db: &DbHandle) {
        let (articles, query_gaps, stale) = db.with_read(|conn| {
            (
                list_articles(conn, &self.filter),
                spp_core::intelligence_features::list_knowledge_gaps(conn, 10).unwrap_or_default(),
                spp_core::intelligence_features::count_stale_docs(conn).unwrap_or(0),
            )
        });
        self.articles = articles;
        self.query_gaps = query_gaps;
        self.stale_docs_tracked = stale;
    }

    pub(crate) fn mark_reviewed(&mut self, db: &DbHandle, id: i64) {
        let ok = db.with_write(|conn| spp_core::knowledge_store::mark_reviewed(conn, id));
        self.status_message = Some(match ok {
            Ok(true) => format!("Document {id} marked reviewed."),
            Ok(false) => format!("Document {id} not found."),
            Err(e) => format!("Could not mark reviewed: {e}"),
        });
        self.reload_all(db);
    }

    pub(crate) fn mark_verified(&mut self, db: &DbHandle, id: i64) {
        let ok = db.with_write(|conn| spp_core::knowledge_store::mark_verified(conn, id));
        self.status_message = Some(match ok {
            Ok(true) => format!("Document {id} marked verified."),
            Ok(false) => format!("Document {id} not found."),
            Err(e) => format!("Could not mark verified: {e}"),
        });
        self.reload_all(db);
    }

    pub(crate) fn delete_document(&mut self, db: &DbHandle, id: i64) -> spp_core::Result<()> {
        db.with_write(|conn| {
            let removed = spp_core::knowledge_store::delete_document(conn, id)?;
            if removed {
                spp_core::log_failure(
                    spp_core::jobs::enqueue_on(
                        conn,
                        "embeddings",
                        "embed_knowledge_chunks",
                        "{}",
                        4,
                        2,
                    ),
                    "enqueue the job",
                );
            }
            Ok::<_, spp_core::error::Error>(removed)
        })?;
        self.status_message = Some(format!("Document {id} deleted."));
        self.reload_all(db);
        Ok(())
    }

    pub(crate) fn reindex_document_action(&mut self, db: &DbHandle, id: i64) {
        let handle = db.clone();
        if self.reindex_task.is_running() {
            return;
        }
        if !self.reindex_task.start("Re-index", move || {
            handle.with_write(|conn| {
                spp_core::knowledge_store::reindex_document(conn, id)
                    .map(|n| {
                        if n == 0 {
                            format!("Document {id} has no chunks to re-index yet.")
                        } else {
                            format!("{n} chunks re-queued for embedding.")
                        }
                    })
                    .map_err(|e| format!("Could not re-index document {id}: {e}"))
            })
        }) {
            self.error = Some(format!("Could not start re-indexing document {id}."));
        }
    }

    fn apply_reindex_outcome(&mut self, db: &DbHandle, outcome: Result<String, String>) {
        match outcome {
            Ok(message) => self.status_message = Some(message),
            Err(message) => self.error = Some(message),
        }
        self.refresh_doc_reader(db);
        self.reload_all(db);
    }

    #[cfg(test)]
    pub(crate) fn wait_for_reindex(&mut self, db: &DbHandle) {
        if let Some(outcome) = self.reindex_task.wait() {
            self.apply_reindex_outcome(db, outcome);
        }
    }

    fn refresh_doc_reader(&mut self, db: &DbHandle) {
        let Some(id) = self.doc_reader.as_ref().map(|d| i64_field(d, "id")) else {
            return;
        };
        self.doc_reader = db.with_read(|conn| spp_core::knowledge_store::get_document(conn, id));
    }

    fn start_doc_edit(&mut self, db: &DbHandle, id: i64) {
        let Some(record) = db.with_read(|conn| spp_core::knowledge_store::get_document(conn, id))
        else {
            self.error = Some(format!("Document {id} was not found."));
            return;
        };
        let stored = str_field(&record, "visibility");
        let (visibility, visibility_note) = if VISIBILITIES.iter().any(|(v, _)| *v == stored) {
            (stored, None)
        } else {
            (
                VISIBILITIES[0].0.to_string(),
                Some(format!(
                    "the stored visibility “{stored}” is not one of the pickable values — \
                     saving applies the selected one"
                )),
            )
        };
        self.doc_edit = Some(DocEditPanel {
            id,
            title: str_field(&record, "title"),
            content: str_field(&record, "content"),
            visibility,
            visibility_note,
        });
        self.error = None;
    }

    fn save_doc_edit(&mut self, db: &DbHandle) {
        let Some(edit) = self.doc_edit.clone() else {
            return;
        };
        let title = edit.title.trim().to_string();
        if title.is_empty() {
            self.error = Some("A title is required.".to_string());
            return;
        }
        if !VISIBILITIES.iter().any(|(v, _)| *v == edit.visibility) {
            self.error = Some(format!(
                "Visibility must be {} or {}.",
                VISIBILITIES[0].0, VISIBILITIES[1].0
            ));
            return;
        }
        let result = db.with_write(|conn| {
            let record =
                spp_core::knowledge_store::get_document(conn, edit.id).ok_or_else(|| {
                    spp_core::error::Error::Validation("document not found".to_string())
                })?;
            if str_field(&record, "title") != title {
                conn.execute(
                    "UPDATE knowledge_documents SET title = ?1, updated_at = datetime('now')
                      WHERE id = ?2",
                    rusqlite::params![title, edit.id],
                )?;
                conn.execute(
                    "UPDATE fts_knowledge SET title = ?1 WHERE document_id = ?2",
                    rusqlite::params![title, edit.id],
                )?;
            }
            let (version, changed) = spp_core::knowledge_store::update_document(
                conn,
                edit.id,
                &title,
                &edit.content,
                &edit.visibility,
            )?;
            if str_field(&record, "visibility") != edit.visibility {
                conn.execute(
                    "UPDATE knowledge_documents
                        SET visibility = ?1, updated_at = datetime('now') WHERE id = ?2",
                    rusqlite::params![edit.visibility, edit.id],
                )?;
                conn.execute(
                    "UPDATE fts_knowledge SET visibility = ?1 WHERE document_id = ?2",
                    rusqlite::params![edit.visibility, edit.id],
                )?;
            }
            Ok::<_, spp_core::error::Error>((version, changed))
        });
        match result {
            Ok((version, changed)) => {
                self.doc_edit = None;
                self.status_message = Some(if changed {
                    format!(
                        "Document saved — version {version}, chunks and search index refreshed."
                    )
                } else {
                    format!("Document saved — no content change, version stays at {version}.")
                });
                self.refresh_doc_reader(db);
                self.reload_all(db);
            }
            Err(e) => self.error = Some(format!("Could not save the document: {e}")),
        }
    }

    fn import_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let mut file_action: Option<String> = None;
        let mut manual_submit = false;
        let mut refresh = false;
        let header_id = ui.make_persistent_id(egui::IdSalt::new("Import documents"));
        if self.import_force_open {
            let mut state =
                egui::containers::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    header_id,
                    self.documents.is_empty(),
                );
            state.set_open(true);
            state.store(ui.ctx());
            self.import_force_open = false;
        }
        egui::CollapsingHeader::new("Import documents")
            .default_open(self.documents.is_empty())
            .show(ui, |ui| {
                self.importable_files_ui(ui, &mut refresh, &mut file_action);
                self.paste_document_form_ui(ui);
                let ready =
                    !self.import.title.trim().is_empty() && !self.import.content.trim().is_empty();
                if ready {
                    if design::button(ui, "Import document", ButtonVariant::Primary).clicked() {
                        manual_submit = true;
                    }
                } else {
                    let _ = ui.add_enabled(false, egui::Button::new("Import document"));
                }
            });
        if refresh {
            self.reload_importable();
        }
        if let Some(file) = file_action {
            self.import_file_action(db, &file);
        }
        if manual_submit {
            self.manual_import_action(db);
        }
    }

    fn importable_files_ui(
        &mut self,
        ui: &mut egui::Ui,
        refresh: &mut bool,
        file_action: &mut Option<String>,
    ) {
        if self.import.files.is_none() {
            self.reload_importable();
        }
        design::section_title(ui, "Import from the knowledge-import folder");
        let dir = self
            .import
            .import_dir
            .clone()
            .unwrap_or_else(|| "<data dir>/knowledge-import".to_string());
        design::hint_text(
            ui,
            &format!(
                "Copy documents into {dir} (supported: .md .txt .csv .json .html .pdf .docx). \
                 For safety, file imports must live inside that folder."
            ),
        );
        if design::button_with_icon(ui, Icon::Refresh, "Refresh", ButtonVariant::Outline).clicked()
        {
            *refresh = true;
        }
        let files = self.import.files.clone().unwrap_or_default();
        if files.is_empty() {
            design::hint_text(ui, "No importable files in the folder");
        }
        for file in files {
            ui.horizontal(|ui| {
                ui.monospace(
                    egui::RichText::new(file.clone()).color(design::tokens(ui).foreground),
                );
                if design::button(ui, "Import", ButtonVariant::Primary).clicked() {
                    *file_action = Some(file);
                }
            });
        }
        design::divider(ui);
    }

    fn paste_document_form_ui(&mut self, ui: &mut egui::Ui) {
        design::section_title(ui, "Paste a document");
        design::form_grid(ui, "knowledge-import-form", |ui| {
            let title_label = design::field_label(ui, "Title");
            ui.add_sized(
                [260.0, design::scale::CONTROL_H],
                egui::TextEdit::singleline(&mut self.import.title),
            )
            .labelled_by(title_label.id);
            ui.end_row();
            design::field_label(ui, "Visibility");
            ui.horizontal(|ui| {
                for (value, label) in VISIBILITIES {
                    let selected = self.import.visibility == value;
                    if design::chip(ui, selected, label).clicked() {
                        self.import.visibility = value.to_string();
                    }
                }
            });
            ui.end_row();
            let source_label = design::field_label(ui, "Source name");
            ui.add_sized(
                [260.0, design::scale::CONTROL_H],
                egui::TextEdit::singleline(&mut self.import.source_name),
            )
            .labelled_by(source_label.id);
            ui.end_row();
            let content_label = design::field_label(ui, "Content (Markdown)");
            ui.add(
                egui::TextEdit::multiline(&mut self.import.content)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(content_label.id);
            ui.end_row();
        });
    }

    pub(crate) fn open_article(&mut self, db: &DbHandle, id: i64) {
        self.reader = Some(id);
        self.reader_text = db.with_read(|conn| article_detail(conn, id));
    }

    pub(crate) fn go_to_documents(&mut self, id: i64) {
        self.tab = Tab::Documents;
        self.pending_doc = Some(id);
        self.doc_reader = None;
        self.doc_edit = None;
        self.reader = None;
        self.reader_text = None;
    }

    pub(crate) fn open_document(&mut self, db: &DbHandle, id: i64) {
        self.doc_reader = db.with_read(|conn| spp_core::knowledge_store::get_document(conn, id));
        self.doc_edit = None;
    }

    pub(crate) fn close_document(&mut self) {
        self.doc_reader = None;
    }

    pub(crate) fn open_help_article(&mut self, db: &DbHandle, id: i64) {
        self.tab = Tab::HelpCenter;
        self.open_article(db, id);
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        db: &DbHandle,
        engine: Option<&std::sync::Arc<SyncEngine>>,
    ) -> Option<NavRequest> {
        if let Some(outcome) = self.reindex_task.take_finished() {
            self.apply_reindex_outcome(db, outcome);
        }
        if let Some(outcome) = self.import_task.take_finished() {
            self.apply_import_outcome(db, outcome);
        }
        design::page_header(
            ui,
            "Knowledge",
            Some("Documents, sources, freshness, and the Help Center"),
            |ui| {
                if design::button_with_icon(
                    ui,
                    Icon::Refresh,
                    "Sync Help Center now",
                    ButtonVariant::Outline,
                )
                .on_hover_text("pull Help Scout Docs collections and articles (v1 API)")
                .clicked()
                    && let Some(engine) = engine
                {
                    self.status_message =
                        Some(if crate::pages::sync_health::spawn_docs_sync(db, engine) {
                            "Help Center sync started…".into()
                        } else {
                            "A sync is already running — the Help Center sync was not started."
                                .into()
                        });
                }
                if design::button_with_icon(
                    ui,
                    Icon::Refresh,
                    "Reconcile all docs",
                    ButtonVariant::Outline,
                )
                .on_hover_text(
                    "pull every article across all collections in one flat pass and \
                     remove mirror rows whose article no longer exists remotely",
                )
                .clicked()
                    && let Some(engine) = engine
                {
                    self.status_message = Some(
                        if crate::pages::sync_health::spawn_docs_reconcile(db, engine) {
                            "Help Center reconcile started…".into()
                        } else {
                            "A sync is already running — the reconcile was not started.".into()
                        },
                    );
                }
            },
        );
        let docs_key_missing = db.with_read(|conn| {
            spp_core::settings::get_secret(conn, spp_core::helpscout_real::SECRET_DOCS_API_KEY)
                .ok()
                .flatten()
                .is_none_or(|v| v.is_empty())
        }) && std::env::var("HELPSCOUT_DOCS_API_KEY")
            .map(|v| v.trim().is_empty())
            .unwrap_or(true);
        if docs_key_missing {
            design::hint_text(
                ui,
                "Help Center sync needs a Docs API key (Help Scout Profile → Security & Access \
                 → Docs API). Add it in Settings → Help Scout, then press \"Sync Help Center now\".",
            );
        }
        let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
        if let Some(i) = design::tabs(
            ui,
            &labels,
            Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0),
        ) && let Some(tab) = Tab::ALL.get(i)
        {
            self.tab = *tab;
        }
        if let Some(msg) = &self.status_message {
            design::success_text(ui, msg);
        }
        if let Some(err) = &self.error {
            design::error_text(ui, err);
        }

        match self.tab {
            Tab::Documents => self.documents_ui(ui, db),
            Tab::Sources => {
                self.sources_ui(ui, db);
                None
            }
            Tab::Freshness => {
                self.freshness_ui(ui, db);
                None
            }
            Tab::HelpCenter => {
                self.help_center_ui(ui, db);
                None
            }
            Tab::Drafts => {
                self.drafts_ui(ui, db);
                None
            }
        }
    }

    fn ensure_loaded(&mut self, db: &DbHandle) {
        if !self.loaded {
            self.reload_all(db);
        }
    }

    fn documents_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) -> Option<NavRequest> {
        self.ensure_loaded(db);
        if let Some(id) = self.pending_doc.take() {
            self.open_document(db, id);
        }
        if self.doc_edit.is_some() {
            self.doc_edit_ui(ui, db);
            ui.add_space(8.0);
        }
        if self.doc_reader.is_some() {
            self.doc_reader_ui(ui, db);
            return None;
        }
        design::hint_text(
            ui,
            "Local knowledge documents used by search and AI answers",
        );
        self.import_ui(ui, db);
        ui.add_space(8.0);
        if self.documents.is_empty() {
            if design::empty_state_cta(
                ui,
                Icon::BookOpen,
                "No documents yet",
                "Import a file, paste text, or sync the Help Center — imported \
                 documents power search and AI answers.",
                "Import Documents",
            ) {
                self.import_force_open = true;
            }
            return None;
        }
        self.documents_table_ui(ui, db)
    }

    fn documents_table_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) -> Option<NavRequest> {
        let mut action: Option<(i64, String, &str)> = None;
        let mut read: Option<i64> = None;
        let mut edit: Option<i64> = None;
        let mut reindex: Option<i64> = None;
        let documents = &self.documents;
        design::data_table(
            ui,
            "knowledge-documents",
            &["Title", "Source", "Visibility", "Chunks", "Actions"],
            documents.len(),
            34.0,
            |ui, i| {
                let t = design::tokens(ui);
                let doc = &documents[i];
                let id = i64_field(doc, "id");
                ui.label(
                    egui::RichText::new(str_field(doc, "title"))
                        .size(13.0)
                        .color(t.foreground),
                );
                ui.label(
                    egui::RichText::new(format!("#{}", i64_field(doc, "source_id")))
                        .size(13.0)
                        .color(t.foreground),
                );
                ui.label(
                    egui::RichText::new(str_field(doc, "visibility"))
                        .size(13.0)
                        .color(t.foreground),
                );
                design::td_num(ui, &i64_field(doc, "chunk_count").to_string());
                ui.horizontal(|ui| {
                    if design::button(ui, "Read", ButtonVariant::Outline)
                        .on_hover_text("open this document in the reader")
                        .clicked()
                    {
                        read = Some(id);
                    }
                    if design::button(ui, design::EDIT_LABEL, ButtonVariant::Outline)
                        .on_hover_text("edit title, visibility and content in place")
                        .clicked()
                    {
                        edit = Some(id);
                    }
                    document_more_menu_ui(ui, doc, id, &mut reindex, &mut action);
                });
            },
        );
        if let Some(id) = read {
            self.open_document(db, id);
        }
        if let Some(id) = edit {
            self.start_doc_edit(db, id);
        }
        if let Some(id) = reindex {
            self.reindex_document_action(db, id);
        }
        if let Some((id, title, what)) = action {
            match what {
                "reviewed" => self.mark_reviewed(db, id),
                "verify" => self.mark_verified(db, id),
                _ => {
                    return Some(NavRequest::Confirm(ConfirmRequest::delete_knowledge_doc(
                        id, &title,
                    )));
                }
            }
        }
        None
    }

    fn sources_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        self.ensure_loaded(db);
        if self.sources.is_empty() {
            design::empty_state(
                ui,
                Icon::BookOpen,
                "No sources yet",
                "Sources appear when documents are imported.",
            );
            return;
        }
        let sources = &self.sources;
        design::card_titled_wide(ui, "Sources", None, |ui| {
            design::data_table(
                ui,
                "knowledge-sources",
                &["Name", "Kind", "Visibility", "Documents", "Created"],
                sources.len(),
                26.0,
                |ui, i| {
                    let t = design::tokens(ui);
                    let source = &sources[i];
                    ui.label(
                        egui::RichText::new(str_field(source, "name"))
                            .size(13.0)
                            .color(t.foreground),
                    );
                    ui.label(
                        egui::RichText::new(str_field(source, "kind"))
                            .size(13.0)
                            .color(t.foreground),
                    );
                    ui.label(
                        egui::RichText::new(str_field(source, "visibility"))
                            .size(13.0)
                            .color(t.foreground),
                    );
                    design::td_num(ui, &i64_field(source, "document_count").to_string());
                    ui.label(
                        egui::RichText::new(str_field(source, "created_at"))
                            .size(13.0)
                            .color(t.muted_foreground),
                    );
                },
            );
        });
    }

    fn reload_drafts(&mut self, db: &DbHandle) {
        let (drafts, gaps) = db.with_read(|conn| {
            let gaps: Vec<(i64, String)> = conn
                .prepare(
                    "SELECT id, query_text FROM knowledge_gap_candidates
                      WHERE status = 'open' ORDER BY occurrence_count DESC, id DESC LIMIT 50",
                )
                .and_then(|mut stmt| {
                    stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                        .map(|rows| rows.filter_map(|r| r.ok()).collect())
                })
                .unwrap_or_default();
            (
                spp_core::knowledge_store::list_article_drafts(conn, None),
                gaps,
            )
        });
        self.drafts = drafts;
        self.gaps = gaps;
    }

    fn drafts_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        if self.drafts.is_empty() && self.gaps.is_empty() {
            self.reload_drafts(db);
        }
        design::hint_text(
            ui,
            "AI drafts knowledge articles from real resolutions; a human review is the only \
             path to publishing. Approved drafts publish to Help Scout through the Docs API.",
        );
        ui.add_space(8.0);

        if !self.gaps.is_empty() {
            self.gap_draft_card_ui(ui, db);
            ui.add_space(10.0);
        }

        if self.drafts.is_empty() {
            design::empty_state(
                ui,
                Icon::BookOpen,
                "no drafts yet",
                "Drafted articles wait here for a human decision.",
            );
            return;
        }

        let mut reloaded = false;
        self.drafts_list_ui(ui);

        let Some(pick) = self.draft_pick else {
            return;
        };
        let Some(draft) = self.drafts.iter().find(|d| d.id == pick).cloned() else {
            return;
        };
        self.draft_detail_card_ui(ui, db, &draft, &mut reloaded);
        if reloaded {
            self.reload_drafts(db);
        }
    }

    fn gap_draft_card_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        design::card_titled(ui, "Draft an article from a gap", None, |ui| {
            let gap_label = self
                .gap_pick
                .and_then(|id| {
                    self.gaps
                        .iter()
                        .find(|(gid, _)| *gid == id)
                        .map(|(_, q)| cap_chars(q, 60))
                })
                .unwrap_or_else(|| "Select a gap…".into());
            egui::ComboBox::from_id_salt("k2-gap-pick")
                .selected_text(gap_label.clone())
                .width(ui.available_width() - 140.0)
                .show_ui(ui, |ui| {
                    for (id, question) in &self.gaps {
                        let label: String = cap_chars(question, 80);
                        ui.selectable_value(&mut self.gap_pick, Some(*id), label);
                    }
                })
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        ui.is_enabled(),
                        format!("gap: {gap_label}"),
                    )
                });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.gap_pick.is_some(), egui::Button::new("Draft article"))
                    .on_hover_text(
                        "The AI grounds the article in the best resolutions of the gap's \
                         evidence conversations, with citations. It lands here for review.",
                    )
                    .clicked()
                    && let Some(candidate) = self.gap_pick
                {
                    let payload = format!(r#"{{"candidateId": {candidate}}}"#);
                    let enqueued = db.with_write(|conn| {
                        spp_core::jobs::enqueue_on(conn, "ai", "draft_article", &payload, 3, 2)
                    });
                    match enqueued {
                        Ok(_) => {
                            self.status_message = Some(
                                "Article draft requested — it appears in the queue \
                                     when the model finishes."
                                    .into(),
                            );
                        }
                        Err(e) => self.error = Some(format!("Could not queue the draft: {e}")),
                    }
                }
            });
        });
    }

    fn drafts_list_ui(&mut self, ui: &mut egui::Ui) {
        for draft in &self.drafts {
            let selected = self.draft_pick == Some(draft.id);
            let status_chip = match draft.status.as_str() {
                "approved" => "approved",
                "rejected" => "rejected",
                _ => "awaiting review",
            };
            let publish_chip = match draft.publish_state.as_str() {
                "verified" => "published + verified",
                "published" => "published",
                "draft_upserted" => "draft in Help Scout",
                "publish_failed" => "publish failed",
                _ => "",
            };
            let row = egui::Frame::default()
                .fill(if selected {
                    ui.visuals().faint_bg_color
                } else {
                    egui::Color32::TRANSPARENT
                })
                .inner_margin(egui::Margin::same(design::scale::space::CLUSTER as i8));
            row.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} — {}", draft.id, draft.title)).strong(),
                    );
                    match draft.status.as_str() {
                        "approved" => {
                            design::badge(ui, status_chip, BadgeTone::Success);
                        }
                        "rejected" => {
                            design::badge(ui, status_chip, BadgeTone::Destructive);
                        }
                        _ => {
                            design::badge(ui, status_chip, BadgeTone::Neutral);
                        }
                    }
                    if !publish_chip.is_empty() {
                        let tone = if draft.publish_state == "publish_failed" {
                            BadgeTone::Destructive
                        } else if matches!(draft.publish_state.as_str(), "published" | "verified") {
                            BadgeTone::Success
                        } else {
                            BadgeTone::Info
                        };
                        design::badge(ui, publish_chip, tone);
                    }
                    if design::button(ui, "Open", ButtonVariant::Outline).clicked() {
                        self.draft_pick = Some(draft.id);
                    }
                });
            });
        }
        ui.add_space(8.0);
    }

    fn draft_detail_card_ui(
        &mut self,
        ui: &mut egui::Ui,
        db: &DbHandle,
        draft: &spp_core::knowledge_store::ArticleDraftRow,
        reloaded: &mut bool,
    ) {
        ui.separator();
        design::card_titled(
            ui,
            &draft.title,
            Some("AI-drafted — review before anything else"),
            |ui| {
                draft_body_ui(ui, draft);
                if draft.status == "drafted" {
                    self.draft_decide_ui(ui, db, draft, reloaded);
                } else if draft.status == "approved" {
                    self.draft_publish_ui(ui, db, draft, reloaded);
                }
            },
        );
    }

    fn draft_decide_ui(
        &mut self,
        ui: &mut egui::Ui,
        db: &DbHandle,
        draft: &spp_core::knowledge_store::ArticleDraftRow,
        reloaded: &mut bool,
    ) {
        ui.horizontal(|ui| {
            if design::button_with_icon(ui, Icon::Check, "Approve", ButtonVariant::Primary)
                .on_hover_text("Approving unlocks the publish path — it never publishes by itself.")
                .clicked()
            {
                let decided = db.with_write(|conn| {
                    spp_core::knowledge_store::decide_article_draft(
                        conn, draft.id, "approved", None,
                    )
                });
                match decided {
                    Some(_) => {
                        self.status_message = Some(
                            "Draft approved. Publishing needs the explicit publish \
                         action below."
                                .into(),
                        );
                        *reloaded = true;
                    }
                    None => self.error = Some("The draft was already decided.".into()),
                }
            }
            if design::button(ui, "Reject", ButtonVariant::Outline).clicked() {
                let decided = db.with_write(|conn| {
                    spp_core::knowledge_store::decide_article_draft(
                        conn, draft.id, "rejected", None,
                    )
                });
                match decided {
                    Some(_) => {
                        self.status_message = Some("Draft rejected.".into());
                        *reloaded = true;
                    }
                    None => self.error = Some("The draft was already decided.".into()),
                }
            }
        });
    }

    fn draft_publish_ui(
        &mut self,
        ui: &mut egui::Ui,
        db: &DbHandle,
        draft: &spp_core::knowledge_store::ArticleDraftRow,
        reloaded: &mut bool,
    ) {
        ui.separator();
        ui.label(egui::RichText::new("Publish to Help Scout (Docs API)").strong());
        if self.publish_collection_pick.is_none() && !self.collections.is_empty() {
            self.publish_collection_pick = self.collections.first().map(|(id, _)| *id);
        }
        if self.collections.is_empty() {
            design::hint_text(
                ui,
                "No Help Center collections are synced yet - sync the Help Center \
             (top right) or configure a Docs API key in Settings first.",
            );
        } else {
            let collection_label = self
                .publish_collection_pick
                .and_then(|id| {
                    self.collections
                        .iter()
                        .find(|(cid, _)| *cid == id)
                        .map(|(_, name)| name.clone())
                })
                .unwrap_or_else(|| "Select collection…".into());
            egui::ComboBox::from_id_salt("k2-publish-collection")
                .selected_text(collection_label.clone())
                .show_ui(ui, |ui| {
                    for (id, name) in &self.collections {
                        ui.selectable_value(
                            &mut self.publish_collection_pick,
                            Some(*id),
                            name.clone(),
                        );
                    }
                })
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        ui.is_enabled(),
                        format!("collection: {collection_label}"),
                    )
                });
            ui.add_space(4.0);
            if ui
                .add_enabled(
                    draft.publish_state != "verified",
                    egui::Button::new("Publish to Help Center"),
                )
                .on_hover_text(
                    "Upserts the draft into the Docs API, publishes the approved text, \
                 then verifies by re-syncing the article here.",
                )
                .clicked()
                && let Some(collection) = self.publish_collection_pick
            {
                let payload = serde_json::json!({
                    "draftId": draft.id,
                    "collectionLocalId": collection,
                })
                .to_string();
                let enqueued = db.with_write(|conn| {
                    spp_core::jobs::enqueue(conn, "publish_article_draft", &payload)
                });
                match enqueued {
                    Ok(_) => {
                        self.status_message =
                            Some("Publishing — upsert draft, publish, verify re-sync…".into());
                        *reloaded = true;
                    }
                    Err(e) => self.error = Some(format!("Could not queue the publish: {e}")),
                }
            }
        }
    }

    fn freshness_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        if self.freshness.is_none() {
            self.reload_all(db);
        }
        let Some(report) = self.freshness.clone() else {
            return;
        };
        design::hint_text(
            ui,
            "Documents by review state (stale / unreviewed / unverified / low usage)",
        );
        ui.add_space(8.0);
        for flag in ["stale", "unreviewed_long", "unverified", "low_usage"] {
            let Some(rows) = report
                .get("flags")
                .and_then(|f| f.get(flag))
                .and_then(Value::as_array)
            else {
                continue;
            };
            design::card_titled(ui, &format!("{flag} ({})", rows.len()), None, |ui| {
                let t = design::tokens(ui);
                for row in rows.iter().take(20) {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {}",
                            str_field(row, "title"),
                            str_field(row, "updated_at")
                        ))
                        .size(13.0)
                        .color(t.foreground),
                    );
                }
            });
            ui.add_space(8.0);
        }
    }

    fn help_center_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        if self.articles.is_empty() && self.reader.is_none() {
            self.reload_all(db);
        }

        docs_stats_grid_ui(ui, &self.stats);
        design::divider(ui);

        if let Some(id) = self.reader {
            self.reader_ui(ui, db, id);
            return;
        }

        self.collection_status_filters_ui(ui, db);
        self.search_row_ui(ui, db);
        design::divider(ui);

        if !self.query_gaps.is_empty() || self.stale_docs_tracked > 0 {
            self.knowledge_gaps_card_ui(ui);
            ui.add_space(8.0);
        }

        if self.articles.is_empty() {
            design::empty_state(
                ui,
                Icon::BookOpen,
                "No articles match",
                "Adjust the collection, status, or search terms.",
            );
            return;
        }
        self.articles_table_ui(ui, db);
    }

    fn collection_status_filters_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        ui.horizontal(|ui| {
            design::field_label(ui, "Collection");
            let collection_label = self
                .collection_pick
                .and_then(|id| {
                    self.collections
                        .iter()
                        .find(|(cid, _)| *cid == id)
                        .map(|(_, name)| name.clone())
                })
                .unwrap_or_else(|| "All".into());
            egui::ComboBox::from_id_salt("docs-collection")
                .selected_text(collection_label.clone())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.collection_pick, None, "All");
                    for (id, name) in self.collections.clone() {
                        ui.selectable_value(&mut self.collection_pick, Some(id), name);
                    }
                })
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        ui.is_enabled(),
                        format!("collection: {collection_label}"),
                    )
                });
            design::field_label(ui, "Status");
            let status_label = self.status_pick.clone().unwrap_or_else(|| "Any".into());
            egui::ComboBox::from_id_salt("docs-status")
                .selected_text(status_label.clone())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.status_pick, None, "Any");
                    ui.selectable_value(
                        &mut self.status_pick,
                        Some("published".into()),
                        "published",
                    );
                    ui.selectable_value(&mut self.status_pick, Some("draft".into()), "draft");
                    ui.selectable_value(&mut self.status_pick, Some("internal".into()), "internal");
                })
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        ui.is_enabled(),
                        format!("status: {status_label}"),
                    )
                });
            if design::button(ui, "Apply", ButtonVariant::Outline).clicked() {
                self.filter.collection = self.collection_pick;
                self.filter.status = self.status_pick.clone();
                self.filter.query = None;
                self.search_edit.clear();
                self.reload_docs(db);
            }
        });
    }

    fn search_row_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        ui.horizontal(|ui| {
            let mut search = self.search_edit.clone();
            let response = ui.add_sized(
                [320.0, design::scale::CONTROL_H],
                egui::TextEdit::singleline(&mut search).hint_text("Search help center…"),
            );
            if response.changed() {
                self.search_edit = search;
            }
            if design::button(ui, "Search", ButtonVariant::Primary).clicked() {
                let trimmed = self.search_edit.trim();
                self.filter.query = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                };
                self.filter.collection = self.collection_pick;
                self.filter.status = self.status_pick.clone();
                self.reload_docs(db);
                if self.filter.query.is_some()
                    && self.articles.is_empty()
                    && let Some(q) = self.filter.query.clone()
                {
                    let recorded = db
                        .with_write(|conn| {
                            spp_core::intelligence_features::record_knowledge_gap(conn, &q)
                        })
                        .is_ok();
                    self.status_message = Some(if recorded {
                        format!("No hits — “{q}” was tracked as a knowledge gap.")
                    } else {
                        "Search returned no hits.".into()
                    });
                    self.reload_docs(db);
                }
            }
        });
    }

    fn knowledge_gaps_card_ui(&mut self, ui: &mut egui::Ui) {
        design::card_titled(
            ui,
            "Knowledge gaps (tracked)",
            Some("zero-hit searches recorded as gaps; stale count from the tracked freshness rows"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.query_gaps.is_empty() {
                        design::hint_text(ui, "No zero-hit searches recorded");
                    }
                    for (q, hits) in &self.query_gaps {
                        design::badge(ui, &format!("{q} ×{hits}"), BadgeTone::Warning);
                    }
                });
                if self.stale_docs_tracked > 0 {
                    ui.add_space(4.0);
                    design::badge(
                        ui,
                        &format!(
                            "{} stale doc(s) tracked — re-ingest to refresh",
                            self.stale_docs_tracked
                        ),
                        BadgeTone::Warning,
                    );
                }
            },
        );
    }

    fn articles_table_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let mut open: Option<i64> = None;
        let articles = &self.articles;
        design::data_table(
            ui,
            "docs-articles",
            &["Article", "Collection", "Status", "Views", ""],
            articles.len(),
            26.0,
            |ui, i| {
                let t = design::tokens(ui);
                let article = &articles[i];
                ui.label(
                    egui::RichText::new(article.name.as_str())
                        .size(13.0)
                        .strong()
                        .color(t.foreground),
                );
                ui.label(
                    egui::RichText::new(
                        article
                            .collection_name
                            .as_deref()
                            .unwrap_or(design::MISSING_VALUE),
                    )
                    .size(13.0)
                    .color(t.foreground),
                );
                let tone = match article.status.as_str() {
                    "published" => BadgeTone::Success,
                    "draft" => BadgeTone::Neutral,
                    "internal" => BadgeTone::Info,
                    _ => BadgeTone::Neutral,
                };
                design::badge(ui, article.status.as_str(), tone);
                design::td_num(ui, &article.views.to_string());
                if design::button(ui, "Read", ButtonVariant::Outline).clicked() {
                    open = Some(article.id);
                }
            },
        );
        if let Some(id) = open {
            self.open_article(db, id);
        }
    }

    fn reader_ui(&mut self, ui: &mut egui::Ui, _db: &DbHandle, id: i64) {
        let back = design::centered_column(ui, design::scale::READER_MEASURE, |ui| {
            let back = design::button(ui, "← back to list", ButtonVariant::Ghost).clicked();
            let Some((article, text)) = self.reader_text.clone() else {
                design::hint_text(ui, &format!("Article {id} not found."));
                return back;
            };
            design::section_title(ui, article.name.as_str());
            design::hint_text(
                ui,
                &format!(
                    "{} · {} · updated {}",
                    article
                        .collection_name
                        .as_deref()
                        .unwrap_or(design::MISSING_VALUE),
                    article.status,
                    article
                        .updated_at
                        .as_deref()
                        .unwrap_or(design::MISSING_VALUE)
                ),
            );
            design::divider(ui);
            egui::ScrollArea::vertical()
                .id_salt("docs-reader")
                .show(ui, |ui| {
                    article_body_ui(ui, &text);
                });
            back
        })
        .inner;
        if back {
            self.reader = None;
            self.reader_text = None;
        }
    }

    fn doc_reader_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let doc = self.doc_reader.clone();
        let mut edit: Option<i64> = None;
        let mut reindex: Option<i64> = None;
        let back = design::centered_column(ui, design::scale::READER_MEASURE, |ui| {
            let back = design::button(ui, "← back to list", ButtonVariant::Ghost).clicked();
            let Some(doc) = &doc else {
                design::hint_text(ui, "This document is no longer available.");
                return back;
            };
            let id = i64_field(doc, "id");
            design::section_title(ui, &str_field(doc, "title"));
            let mut meta = format!(
                "{} · v{} · updated {}",
                str_field(doc, "visibility"),
                i64_field(doc, "version"),
                str_field(doc, "updated_at")
            );
            let chunks = i64_field(doc, "chunk_count");
            if chunks > 0 {
                meta.push_str(&format!(
                    " · {}/{} chunks indexed",
                    i64_field(doc, "indexed_count"),
                    chunks
                ));
                let exhausted = i64_field(doc, "exhausted_count");
                if exhausted > 0 {
                    meta.push_str(&format!(
                        " · {exhausted} chunk(s) gave up after 5 failed attempts"
                    ));
                }
            }
            design::hint_text(ui, &meta);
            design::divider(ui);
            egui::ScrollArea::vertical()
                .id_salt("docs-document-reader")
                .show(ui, |ui| {
                    article_body_ui(ui, &str_field(doc, "content"));
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if design::button(ui, design::EDIT_LABEL, ButtonVariant::Outline)
                    .on_hover_text("edit title, visibility and content in place")
                    .clicked()
                {
                    edit = Some(id);
                }
                if design::button(ui, "Re-index", ButtonVariant::Outline)
                    .on_hover_text("re-embed this document's chunks — resets failed attempts")
                    .clicked()
                {
                    reindex = Some(id);
                }
            });
            back
        })
        .inner;
        if back {
            self.close_document();
        }
        if let Some(id) = edit {
            self.start_doc_edit(db, id);
        }
        if let Some(id) = reindex {
            self.reindex_document_action(db, id);
        }
    }

    fn doc_edit_ui(&mut self, ui: &mut egui::Ui, db: &DbHandle) {
        let Some(mut form) = self.doc_edit.clone() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        design::card_titled_wide(
            ui,
            "Edit document",
            Some("saving re-chunks the document and refreshes the search index"),
            |ui| {
                design::form_grid(ui, "knowledge-doc-edit-form", |ui| {
                    let title_label = design::field_label(ui, "Title");
                    ui.add_sized(
                        [260.0, design::scale::CONTROL_H],
                        egui::TextEdit::singleline(&mut form.title),
                    )
                    .labelled_by(title_label.id);
                    ui.end_row();
                    design::field_label(ui, "Visibility");
                    ui.horizontal(|ui| {
                        for (value, label) in VISIBILITIES {
                            if design::chip(ui, form.visibility == value, label).clicked() {
                                form.visibility = value.to_string();
                            }
                        }
                    });
                    ui.end_row();
                    let content_label = design::field_label(ui, "Content");
                    ui.add(
                        egui::TextEdit::multiline(&mut form.content)
                            .desired_rows(8)
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(content_label.id);
                    ui.end_row();
                });
                if let Some(note) = &form.visibility_note {
                    design::hint_text(ui, note);
                    ui.add_space(4.0);
                }
                let ready = !form.title.trim().is_empty() && !form.content.trim().is_empty();
                ui.horizontal(|ui| {
                    if ready {
                        if design::button(ui, "Save Changes", ButtonVariant::Primary).clicked() {
                            save = true;
                        }
                    } else {
                        let _ = ui.add_enabled(false, egui::Button::new("Save Changes"));
                    }
                    if design::button(ui, design::CANCEL_LABEL, ButtonVariant::Outline).clicked() {
                        cancel = true;
                    }
                });
            },
        );
        self.doc_edit = Some(form);
        if cancel {
            self.doc_edit = None;
        }
        if save {
            self.save_doc_edit(db);
        }
    }
}

fn document_more_menu_ui(
    ui: &mut egui::Ui,
    doc: &Value,
    id: i64,
    reindex: &mut Option<i64>,
    action: &mut Option<(i64, String, &str)>,
) {
    let more = design::button_with_icon(
        ui,
        crate::icons::Icon::ChevronDown,
        "More",
        ButtonVariant::Ghost,
    )
    .on_hover_text("re-index, review state, verify, or delete this document");
    let popup_id = ui.make_persistent_id(("spp-doc-more", id));
    egui::Popup::menu(&more)
        .id(popup_id)
        .width(220.0)
        .show(|ui| {
            ui.set_min_width(210.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if ui
                .button(egui::RichText::new("Re-index").size(13.0))
                .on_hover_text("re-embed this document's chunks — resets failed attempts")
                .clicked()
            {
                *reindex = Some(id);
            }
            if ui
                .button(egui::RichText::new("Mark Reviewed").size(13.0))
                .clicked()
            {
                *action = Some((id, str_field(doc, "title"), "reviewed"));
            }
            if ui
                .button(egui::RichText::new("Verify").size(13.0))
                .clicked()
            {
                *action = Some((id, str_field(doc, "title"), "verify"));
            }
            if ui
                .button(
                    egui::RichText::new(design::DELETE_LABEL)
                        .size(13.0)
                        .color(design::tokens(ui).destructive),
                )
                .clicked()
            {
                *action = Some((id, str_field(doc, "title"), "delete"));
            }
        });
}

fn draft_body_ui(ui: &mut egui::Ui, draft: &spp_core::knowledge_store::ArticleDraftRow) {
    egui::ScrollArea::vertical()
        .id_salt("k2-draft-body")
        .max_height(320.0)
        .show(ui, |ui| {
            ui.label(&draft.body);
        });
    if let Some(err) = &draft.publish_error {
        ui.add_space(4.0);
        design::error_text(ui, err);
    }
    ui.add_space(6.0);
    let citations = draft
        .citations
        .as_array()
        .map(|a| a.to_vec())
        .unwrap_or_default();
    if !citations.is_empty() {
        ui.collapsing(
            egui::RichText::new(format!("Citations ({})", citations.len())).small(),
            |ui| {
                for (i, c) in citations.iter().enumerate() {
                    let number = c["number"].as_i64().unwrap_or_default();
                    let subject = c["subject"]
                        .as_str()
                        .unwrap_or(spp_core::catalog::NO_SUBJECT);
                    let excerpt = c["excerpt"].as_str().unwrap_or("");
                    ui.label(
                        egui::RichText::new(format!(
                            "[^{}] Conversation #{number} — {subject}",
                            i + 1
                        ))
                        .small()
                        .strong(),
                    );
                    ui.label(
                        egui::RichText::new(cap_chars(excerpt, 220))
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(4.0);
                }
            },
        );
    }
    ui.add_space(6.0);
}

fn docs_stats_grid_ui(ui: &mut egui::Ui, stats: &DocsStats) {
    egui::Grid::new("docs-stats")
        .num_columns(3)
        .spacing(egui::vec2(10.0, 10.0))
        .show(ui, |ui| {
            design::metric_card(ui, "collections", &stats.collections.to_string(), None);
            design::metric_card(
                ui,
                "articles",
                &stats.articles.to_string(),
                Some(&format!(
                    "published {} · draft {} · internal {}",
                    stats.published, stats.draft, stats.internal
                )),
            );
            design::metric_card(ui, "views", &stats.views.to_string(), None);
        });
}

fn article_blocks(spans: &[spp_core::richtext::Span]) -> Vec<(usize, &[spp_core::richtext::Span])> {
    let mut blocks: Vec<(usize, &[spp_core::richtext::Span])> = Vec::new();
    let mut start = 0usize;
    let mut gap = 0usize;
    for (i, span) in spans.iter().enumerate() {
        let separator = span.style == spp_core::richtext::SpanStyle::default()
            && span.text.chars().all(|c| c == '\n');
        if separator {
            if i > start {
                blocks.push((gap, &spans[start..i]));
                gap = 0;
            }
            gap = gap.max(span.text.chars().count());
            start = i + 1;
        }
    }
    if spans.len() > start {
        blocks.push((gap, &spans[start..]));
    }
    blocks
}

fn article_body_ui(ui: &mut egui::Ui, body: &str) {
    let spans = spp_core::richtext::html_to_spans(body);
    let blocks = article_blocks(&spans);
    if blocks.is_empty() {
        design::hint_text(ui, "This article has no body text yet.");
        return;
    }
    let mut first = true;
    for (gap, spans) in blocks {
        if !first && gap >= 2 {
            ui.add_space(design::scale::space::SP3);
        }
        first = false;
        article_block_ui(ui, spans);
    }
}

fn article_block_ui(ui: &mut egui::Ui, spans: &[spp_core::richtext::Span]) {
    ui.horizontal_wrapped(|ui| {
        for span in spans {
            let mut rich =
                egui::RichText::new(spp_core::richtext::break_long_tokens(&span.text, 40));
            let style = &span.style;
            if style.bold {
                rich = rich.strong();
            }
            if style.italic {
                rich = rich.italics();
            }
            if style.underline {
                rich = rich.underline();
            }
            if style.strikethrough {
                rich = rich.strikethrough();
            }
            if style.code {
                rich = rich.monospace();
            }
            if style.quote {
                rich = rich.weak();
            }
            if let Some(level) = style.heading {
                let size = if level <= 2 {
                    design::scale::text::LEAD
                } else {
                    design::scale::text::BODY
                };
                rich = rich.size(size).strong();
            }
            if let Some(href) = &style.link {
                ui.hyperlink_to(rich, href.clone());
            } else {
                ui.label(rich);
            }
        }
    });
}

impl Default for KnowledgePage {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
