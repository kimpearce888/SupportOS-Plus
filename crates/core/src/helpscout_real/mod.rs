use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::api_queue::{
    ApiQueue, PRIORITY_ANALYTICS, PRIORITY_INDEXING, PRIORITY_INTERACTIVE, PRIORITY_SYNC,
    PRIORITY_USER_SEND, QueueRateLimiter,
};
use crate::error::{Error, Result};
use crate::json_fields::{json_str, json_string};

use crate::helpscout::{
    ConversationCreated, ConversationPatch, ConversationQuery, CreateConversationInput,
    CreateThreadInput, CustomerQuery, HelpScoutProvider, HsBeaconChat, HsConversation, HsCustomer,
    HsDocArticle, HsDocCategory, HsDocCollection, HsField, HsFieldOption, HsFolder, HsMailbox,
    HsOrganization, HsPropertyDef, HsRating, HsReportRow, HsSavedReply, HsTag, HsTeam, HsThread,
    HsUser, HsUserStatus, HsWebhookConfig, HsWorkflow, Page, ThreadCreated,
};
use crate::textutil::cap_chars;
mod credentials;
mod rate_limiter;
pub use credentials::{
    CredentialSource, CredentialSources, HsCredentials, SECRET_DOCS_API_KEY, SECRET_OAUTH_ACCESS,
    SECRET_OAUTH_REFRESH,
};
use credentials::{
    TOKEN_EXPIRY_MARGIN_SECS, base64_of, stored_api_concurrency, token_row, urlencode,
};
pub use rate_limiter::HsRateLimiter;
use rate_limiter::RateLimitState;

mod http;

pub(crate) const HS_AUTHORIZE_URL: &str =
    "https://secure.helpscout.net/authentication/authorizeClientApplication";

const DOC_ARTICLE_FETCH_CAP: usize = 500;

#[derive(Debug, Clone, thiserror::Error)]
#[error("{friendly}")]
pub(crate) struct HsApiError {
    pub status_code: u16,
    pub message: String,
    pub friendly: String,
    pub retryable: bool,
}

impl From<HsApiError> for Error {
    fn from(e: HsApiError) -> Self {
        Error::Other(Box::new(e))
    }
}

pub(crate) fn friendly_error(status: u16, body: &str, method: &str) -> String {
    let detail = if body.is_empty() {
        String::new()
    } else {
        cap_chars(body, 300)
    };
    let get = method == "GET";
    match status {
        400 => format!("Help Scout rejected the request as invalid{}{}. No changes were made. {}", if get { " (check the filters used)" } else { " (check the values you entered)" }, "", detail),
        401 => "The Help Scout connection is no longer authenticated. Re-connect Help Scout in Settings, then retry. No changes were made.".to_string(),
        403 => format!("Help Scout denied permission for this operation (your user role may not allow it). No changes were made. {detail}"),
        404 => "Help Scout reports this record no longer exists (it may have been deleted or merged into another conversation). Local data was preserved.".to_string(),
        409 => format!("Help Scout reported a conflict - the record changed on the server while we were working. Refresh the conversation and retry. {detail}"),
        412 => "Help Scout rejected this change because the conversation cannot currently accept another thread. No local changes were treated as successful.".to_string(),
        413 => "The request was too large (attachments or message size exceed Help Scout limits). Try smaller content.".to_string(),
        415 => "Help Scout did not accept the format of this request. No changes were made.".to_string(),
        423 => "Help Scout has this conversation locked (another process or user is acting on it right now). Try again in a moment.".to_string(),
        429 => "Help Scout rate limit reached. The operation will be retried automatically when the limit resets.".to_string(),
        500 => "Help Scout reported an internal error. The operation can be retried; no local data was changed.".to_string(),
        503 => "Help Scout is temporarily unavailable. The operation can be retried automatically.".to_string(),
        504 => "The request to Help Scout timed out. It may or may not have completed remotely - verify in Help Scout before retrying a send.".to_string(),
        _ => format!("Help Scout returned status {status}. {detail}"),
    }
}

fn is_retryable(status: u16) -> bool {
    matches!(status, 429 | 500 | 503 | 504)
}

pub(crate) fn apply_m043(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS hs_rate_limit (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            limit_per_minute INTEGER NOT NULL DEFAULT 150,
            remaining INTEGER,
            retry_after_sec INTEGER,
            updated_at TEXT NOT NULL DEFAULT (datetime('now'))
        );",
    )?;
    let have_row: i64 = conn
        .query_row("SELECT COUNT(*) FROM hs_rate_limit", [], |r| r.get(0))
        .unwrap_or(0);
    if have_row == 0 {
        let legacy: Option<String> = conn
            .query_row(
                "SELECT value FROM application_settings WHERE key = 'hs_rate_limit'",
                [],
                |r| r.get(0),
            )
            .ok();
        if let Some(raw) = legacy {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                crate::log_failure(
                    conn.execute(
                        "INSERT OR IGNORE INTO hs_rate_limit
                    (id, limit_per_minute, remaining, retry_after_sec, updated_at)
                    VALUES (1, ?1, ?2, ?3, COALESCE(?4, datetime('now')))",
                        rusqlite::params![
                            v["limitPerMinute"].as_i64().unwrap_or(150),
                            v["remaining"].as_i64(),
                            v["retryAfterSec"].as_i64(),
                            v["updatedAt"].as_str(),
                        ],
                    ),
                    "insert into OR",
                );
            }
            crate::log_failure(
                conn.execute(
                    "DELETE FROM application_settings WHERE key = 'hs_rate_limit'",
                    [],
                ),
                "delete from application_settings",
            );
        }
    }
    Ok(())
}

pub struct RealHelpScoutProvider {
    client: reqwest::Client,
    api_base: String,
    db: crate::db::DbHandle,
    pub credentials: HsCredentials,
    pub limiter: Arc<HsRateLimiter>,
    pub queue: Arc<ApiQueue>,
    docs_queue: Arc<ApiQueue>,
    missing_docs_key_warned: std::sync::atomic::AtomicBool,
    token_renewal: tokio::sync::Mutex<()>,
}

impl RealHelpScoutProvider {
    pub fn new(db: crate::db::DbHandle, credentials: HsCredentials) -> Result<Self> {
        if !credentials.api_base.is_empty() {
            crate::security::validate_endpoint_url(&credentials.api_base, "HELPSCOUT_API_BASE")?;
        }
        if !credentials.docs_api_base.is_empty() {
            crate::security::validate_endpoint_url(
                &credentials.docs_api_base,
                "HELPSCOUT_DOCS_API_BASE",
            )?;
        }
        let limiter = Arc::new(HsRateLimiter::new(Some(db.clone())));
        let concurrency = stored_api_concurrency(&db);
        let queue = ApiQueue::new(
            Arc::clone(&limiter) as Arc<dyn QueueRateLimiter>,
            concurrency,
        );
        let docs_queue = ApiQueue::new(Arc::new(HsRateLimiter::new(None)), concurrency);
        Ok(Self {
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(60))
                .user_agent(concat!("SupportOS-Plus/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|e| {
                    Error::Config(format!("could not build the Help Scout HTTP client: {e}"))
                })?,
            api_base: credentials.api_base.trim_end_matches('/').to_string(),
            db,
            limiter,
            queue,
            docs_queue,
            credentials,
            missing_docs_key_warned: std::sync::atomic::AtomicBool::new(false),
            token_renewal: tokio::sync::Mutex::new(()),
        })
    }

    pub fn set_api_concurrency(&self, n: usize) {
        self.queue.set_concurrency(n);
        self.docs_queue.set_concurrency(n);
    }

    #[must_use]
    pub fn api_concurrency(&self) -> usize {
        self.queue.concurrency()
    }

    #[must_use]
    pub(crate) fn http_client(&self) -> reqwest::Client {
        self.client.clone()
    }

    #[must_use]
    pub(crate) fn rate_limit_snapshot(&self) -> RateLimitState {
        self.limiter.rate_limit_state()
    }

    fn conn_lock(&self) -> crate::db::DbWriteGuard<'_> {
        self.db.write_guard()
    }

    fn log_missing_docs_key(&self) {
        if !self
            .missing_docs_key_warned
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            let conn = self.conn_lock();
            crate::log_failure(
                crate::audit::log_event(
                    &conn,
                    "warn",
                    "docs",
                    "Help Center sync is idle: no Docs API key configured. Add one in Settings (Help Scout Profile -> Security & Access -> Docs API).",
                    None,
                    None,
                ),
                "write the audit event",
            );
            tracing::warn!(
                operation = "docs",
                "Docs API key missing - Help Center articles will not sync until one is configured"
            );
        }
    }

    async fn docs_request(&self, path: &str) -> Result<Value> {
        if self.credentials.docs_api_key.is_empty() {
            return Ok(Value::Null);
        }
        let path = path.to_string();
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let fut = self.docs_request_inner(&path);
            let res = self.docs_queue.enqueue(PRIORITY_SYNC, false, fut).await;
            match res {
                Err(e) if attempt < 3 => {
                    let status = hs_status(&e);
                    if matches!(status, Some(429) | Some(503)) {
                        let wait = (5u64 * u64::from(attempt)).min(60);
                        tracing::warn!(
                            operation = "docs",
                            path = %path,
                            status = ?status,
                            wait_secs = wait,
                            "Docs API throttled — retrying"
                        );
                        tokio::time::sleep(Duration::from_secs(wait)).await;
                        continue;
                    }
                    return Err(e);
                }
                other => return other,
            }
        }
    }

    fn map_conversation(v: &Value) -> HsConversation {
        let assignee_type = v["assignee"]["type"].as_str().map(|s| s.to_string());
        let assignee_is_team = assignee_type.as_deref() == Some("team");
        HsConversation {
            remote_id: v["id"].as_i64().unwrap_or(0),
            number: v["number"].as_i64().unwrap_or(0),
            kind: json_str(v, "type"),
            source_type: v["source"]["type"].as_str().map(|s| s.to_string()),
            source_via: v["source"]["via"].as_str().map(|s| s.to_string()),
            subject: json_str(v, "subject"),
            preview: json_str(v, "preview"),
            status: v["status"].as_str().unwrap_or("active").to_string(),
            state: json_str(v, "state"),
            mailbox_id: v["mailboxId"].as_i64().unwrap_or(0),
            assignee_id: if assignee_is_team {
                None
            } else {
                v["assignee"]["id"].as_i64()
            },
            assignee_type: assignee_type.clone(),
            assigned_team_id: v["assignedTeam"]["id"].as_i64().or(if assignee_is_team {
                v["assignee"]["id"].as_i64()
            } else {
                None
            }),
            customer_id: v["primaryCustomer"]["id"].as_i64().unwrap_or(0),
            priority: None,
            created_at: json_str(v, "createdAt"),
            updated_at: json_str(v, "userUpdatedAt"),
            closed_at: json_str(v, "closedAt"),
            snoozed_until: v["snooze"]["snoozedUntil"].as_str().map(|s| s.to_string()),
            thread_count: v["threads"].as_i64().unwrap_or(0),
            merged_into: None,
            tags: v["tags"]
                .as_array()
                .map(|a| a.iter().filter_map(|t| json_str(t, "tag")).collect())
                .unwrap_or_default(),
            custom_fields: map_custom_fields(v),
        }
    }

    fn map_customer(v: &Value) -> HsCustomer {
        let emails = map_channel(v, &["emails"], |e| crate::helpscout::HsCustomerEmail {
            value: json_str(e, "value"),
            kind: json_str(e, "type"),
        });
        let phones = map_channel(v, &["phones"], |p| crate::helpscout::HsCustomerPhone {
            value: json_str(p, "value"),
            kind: json_str(p, "type"),
        });
        HsCustomer {
            remote_id: v["id"].as_i64().unwrap_or(0),
            first_name: json_str(v, "firstName"),
            last_name: json_str(v, "lastName"),
            email: emails.first().and_then(|e| e.value.clone()),
            organization: v["organization"]
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| v["organization"]["name"].as_str().map(|s| s.to_string())),
            job_title: json_str(v, "jobTitle"),
            phone: phones.first().and_then(|p| p.value.clone()),
            created_at: json_str(v, "createdAt"),
            updated_at: json_str(v, "updatedAt"),
            photo_url: json_str(v, "photoUrl"),
            organization_id: v["organizationId"]
                .as_i64()
                .or_else(|| v["organization"]["id"].as_i64()),
            background: json_str(v, "background"),
            age: v["age"]
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| v["age"].as_i64().map(|a| a.to_string())),
            gender: json_str(v, "gender"),
            location: json_str(v, "location"),
            emails,
            phones,
            chats: map_channel(v, &["chats", "chatHandles"], |ch| {
                crate::helpscout::HsCustomerChat {
                    value: json_str(ch, "value"),
                    kind: json_str(ch, "type"),
                }
            }),
            websites: map_channel(v, &["websites"], |w| crate::helpscout::HsCustomerWebsite {
                value: json_str(w, "value"),
            }),
            social_profiles: map_channel(v, &["social_profiles", "socialProfiles"], |s| {
                crate::helpscout::HsCustomerSocialProfile {
                    value: json_str(s, "value"),
                    kind: json_str(s, "type"),
                }
            }),
            address: map_customer_address(v),
            properties: map_customer_properties(v),
        }
    }

    fn map_thread(v: &Value, conversation_id: i64) -> HsThread {
        let recipients = |key: &str| -> Vec<crate::helpscout::HsThreadRecipient> {
            v[key]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|r| {
                            if r.is_string() {
                                crate::helpscout::HsThreadRecipient {
                                    id: None,
                                    email: r.as_str().map(|s| s.to_string()),
                                }
                            } else {
                                crate::helpscout::HsThreadRecipient {
                                    id: r["id"].as_i64(),
                                    email: json_str(r, "email"),
                                }
                            }
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let attachments = v["_embedded"]["attachments"]
            .as_array()
            .or_else(|| v["attachments"].as_array())
            .map(|a| {
                a.iter()
                    .map(|at| crate::helpscout::HsThreadAttachment {
                        remote_id: at["id"].as_i64().unwrap_or(0),
                        filename: json_str(at, "filename"),
                        mime_type: json_str(at, "mimeType"),
                        size: at["size"].as_i64(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        HsThread {
            remote_id: v["id"].as_i64().unwrap_or(0),
            conversation_id,
            kind: v["type"].as_str().unwrap_or("message").to_string(),
            status: json_str(v, "status"),
            state: json_str(v, "state"),
            body: json_str(v, "body"),
            created_by_customer_id: if v["createdBy"]["type"].as_str() == Some("customer") {
                v["createdBy"]["id"].as_i64()
            } else {
                v["createdByCustomer"]["id"].as_i64()
            },
            created_by_user_id: if v["createdBy"]["type"].as_str() == Some("user") {
                v["createdBy"]["id"].as_i64()
            } else {
                v["createdByUser"]["id"].as_i64()
            },
            created_by_system_user_id: if matches!(
                v["createdBy"]["type"].as_str(),
                Some("system_user") | Some("system-user")
            ) {
                v["createdBy"]["id"].as_i64()
            } else {
                None
            },
            assigned_to_id: v["assignedTo"]["id"].as_i64(),
            created_at: json_str(v, "createdAt"),
            to: recipients("to"),
            cc: recipients("cc"),
            attachments,
            scheduled_for: v["scheduled"]["scheduledFor"]
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| json_str(v, "scheduledFor")),
        }
    }

    fn map_organization(v: &Value) -> HsOrganization {
        HsOrganization {
            remote_id: v["id"].as_i64().unwrap_or(0),
            name: json_string(v, "name"),
            domains: v["domains"]
                .as_array()
                .map(|d| {
                    d.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            created_at: json_str(v, "createdAt"),
            updated_at: json_str(v, "updatedAt"),
            properties: v["properties"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|p| {
                            let slug = json_str(p, "slug");
                            crate::helpscout::HsOrgPropertyValue {
                                definition_remote_id: slug
                                    .as_deref()
                                    .map(property_slug_key)
                                    .or_else(|| p["definitionId"].as_i64())
                                    .or_else(|| p["definitionRemoteId"].as_i64()),
                                key: slug.clone().or_else(|| json_str(p, "key")),
                                name: json_str(p, "name"),
                                value: json_str(p, "value"),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

#[async_trait::async_trait]
impl HelpScoutProvider for RealHelpScoutProvider {
    fn kind(&self) -> &'static str {
        "real"
    }

    fn docs_configured(&self) -> bool {
        !self.credentials.docs_api_key.is_empty()
    }

    async fn get_me(&self) -> Result<HsUser> {
        let v = self
            .request_pri("/v2/users/me", "GET", None, PRIORITY_INTERACTIVE)
            .await?;
        Ok(Self::map_user(&v))
    }

    async fn list_mailboxes(&self) -> Result<Vec<HsMailbox>> {
        self.list_all_v2("/v2/mailboxes", "mailboxes", Self::map_mailbox)
            .await
    }

    async fn list_users(&self) -> Result<Vec<HsUser>> {
        self.list_all_v2("/v2/users", "users", Self::map_user).await
    }

    async fn list_teams(&self) -> Result<Vec<HsTeam>> {
        let mut teams = self
            .list_all_v2("/v2/teams", "teams", |t| HsTeam {
                remote_id: t["id"].as_i64().unwrap_or(0),
                name: json_string(t, "name"),
                member_user_ids: Vec::new(),
            })
            .await?;
        for team in &mut teams {
            team.member_user_ids = self
                .list_all_v2(
                    &format!("/v2/teams/{}/members", team.remote_id),
                    "users",
                    |u| u["id"].as_i64().unwrap_or(0),
                )
                .await?;
        }
        Ok(teams)
    }

    async fn list_tags(&self) -> Result<Vec<HsTag>> {
        self.list_all_v2("/v2/tags", "tags", Self::map_tag).await
    }

    async fn list_conversations(&self, query: &ConversationQuery) -> Result<Page<HsConversation>> {
        let path = if let Some(cursor) = query.cursor.as_deref().filter(|c| c.starts_with('/')) {
            cursor.to_string()
        } else {
            let mut path = String::from("/v3/conversations?status=");
            path.push_str(query.status.as_deref().unwrap_or("all"));
            if let Some(mb) = query.mailbox_id {
                path.push_str(&format!("&inboxId={mb}"));
            }
            if let Some(since) = &query.modified_since {
                path.push_str(&format!("&modifiedSince={}", urlencode(since)));
            }
            if let Some(cursor) = &query.cursor {
                path.push_str(&format!("&cursor={}", urlencode(cursor)));
            }
            path
        };
        let v = self.request(&path, "GET", None).await?;
        Ok(Page {
            items: v["_embedded"]["conversations"]
                .as_array()
                .map(|a| a.iter().map(Self::map_conversation).collect())
                .unwrap_or_default(),
            next_cursor: hal_next_path(&v),
        })
    }

    async fn list_customers(&self, query: &CustomerQuery) -> Result<Page<HsCustomer>> {
        let path = if let Some(cursor) = query.cursor.as_deref().filter(|c| c.starts_with('/')) {
            cursor.to_string()
        } else {
            let mut path = String::from("/v3/customers");
            let mut sep = '?';
            if let Some(since) = &query.modified_since {
                path.push(sep);
                path.push_str(&format!("modifiedSince={}", urlencode(since)));
                sep = '&';
            }
            if let Some(cursor) = &query.cursor {
                path.push(sep);
                path.push_str(&format!("cursor={}", urlencode(cursor)));
            }
            path
        };
        let v = self.request(&path, "GET", None).await?;
        Ok(Page {
            items: v["_embedded"]["customers"]
                .as_array()
                .map(|a| a.iter().map(Self::map_customer).collect())
                .unwrap_or_default(),
            next_cursor: hal_next_path(&v),
        })
    }

    async fn list_beacon_chats(&self) -> Result<Vec<HsBeaconChat>> {
        Err(Error::Other(
            "Help Scout exposes no list endpoint for chats: they arrive via \
             beacon.chat webhooks and are fetched by id"
                .into(),
        ))
    }

    async fn list_docs(&self) -> Result<Vec<HsDocArticle>> {
        let mut out = Vec::new();
        for col in self.list_doc_collections().await? {
            for a in self.list_doc_articles(col.remote_id).await? {
                out.push(a);
            }
        }
        Ok(out)
    }

    async fn list_ratings(&self) -> Result<Vec<HsRating>> {
        Err(Error::Other(
            "Help Scout exposes no list endpoint for ratings: they arrive via \
             the satisfaction.ratings webhook and are fetched by id; the \
             happiness reports require a Plus/Pro plan"
                .into(),
        ))
    }

    async fn get_rating(&self, rating_id: i64) -> Result<Option<HsRating>> {
        let raw = match self
            .request_pri(
                &format!("/v2/ratings/{rating_id}"),
                "GET",
                None,
                PRIORITY_ANALYTICS,
            )
            .await
        {
            Ok(v) => v,
            Err(e) => {
                if is_not_found(&e) {
                    return Ok(None);
                }
                return Err(e);
            }
        };
        let customer = raw.get("customer").cloned().unwrap_or(Value::Null);
        let first = customer.get("firstName").and_then(|v| v.as_str());
        let last = customer.get("lastName").and_then(|v| v.as_str());
        let customer_name = match (first, last) {
            (Some(f), Some(l)) => Some(format!("{f} {l}")),
            (Some(f), None) => Some(f.to_string()),
            (None, Some(l)) => Some(l.to_string()),
            (None, None) => None,
        };
        Ok(Some(HsRating {
            remote_id: raw.get("id").and_then(|v| v.as_i64()).unwrap_or(0),
            conversation_id: raw.get("conversationId").and_then(|v| v.as_i64()),
            thread_id: raw.get("threadId").and_then(|v| v.as_i64()),
            rating: raw
                .get("rating")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            comment: raw
                .get("comments")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            customer_id: customer.get("id").and_then(|v| v.as_i64()),
            customer_name,
            user_id: raw.get("userId").and_then(|v| v.as_i64()).or_else(|| {
                raw.get("user")
                    .and_then(|u| u.get("id"))
                    .and_then(|v| v.as_i64())
            }),
            created_at: raw
                .get("createdAt")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        }))
    }

    async fn get_report(&self, key: &str, start: &str, end: &str) -> Result<Option<HsReportRow>> {
        let Some(spec) = crate::reports_api::report_spec(key) else {
            return Err(Error::Config(format!(
                "Unknown Help Scout report key {key:?}"
            )));
        };
        let data = self
            .request_pri(
                &format!("{}?start={}&end={}", spec.path, start, end),
                "GET",
                None,
                PRIORITY_ANALYTICS,
            )
            .await?;
        Ok(Some(HsReportRow {
            key: spec.key.to_string(),
            name: spec.name.to_string(),
            source: "helpscout".to_string(),
            data,
        }))
    }

    async fn get_doc_article(&self, remote_id: String) -> Result<Option<HsDocArticle>> {
        if self.credentials.docs_api_key.is_empty() {
            return Ok(None);
        }
        let v = self
            .docs_request(&format!("/v1/articles/{remote_id}"))
            .await?;
        let article = v["article"].clone();
        if article.is_null() {
            return Ok(None);
        }
        Ok(Some(Self::doc_article_from_value(remote_id, &article)))
    }

    async fn upsert_doc_article_draft(
        &self,
        input: &crate::helpscout::DocArticleDraftInput,
    ) -> Result<String> {
        if self.credentials.docs_api_key.is_empty() {
            return Err(Error::Config(
                "Docs API publishing is unavailable on this connection - no Docs API key is \
                 configured."
                    .into(),
            ));
        }
        if let Some(remote_id) = &input.remote_id {
            self.docs_request_send(
                "PUT",
                &format!("/v1/articles/{remote_id}/drafts"),
                Some(serde_json::json!({ "text": input.text })),
            )
            .await?;
            return Ok(remote_id.clone());
        }
        let mut body = serde_json::json!({
            "collectionId": input.collection_id,
            "name": input.name,
            "text": input.text,
            "status": "notpublished",
        });
        if let Some(slug) = input.slug.as_deref().filter(|s| !s.trim().is_empty()) {
            body["slug"] = serde_json::json!(slug);
        }
        let v = self
            .docs_request_send("POST", "/v1/articles?reload=true", Some(body))
            .await?;
        let id = v["article"]["id"]
            .as_str()
            .or_else(|| v["id"].as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else::<crate::error::Error, _>(|| {
                HsApiError {
                    status_code: 200,
                    message: "Docs API created the article but returned no id".into(),
                    friendly: "The article was created, but the response did not identify it. \
                               Re-sync the collection before publishing."
                        .into(),
                    retryable: false,
                }
                .into()
            })?;
        Ok(id)
    }

    async fn publish_doc_article(&self, remote_id: String, name: &str, text: &str) -> Result<()> {
        if self.credentials.docs_api_key.is_empty() {
            return Err(Error::Config(
                "Docs API publishing is unavailable on this connection - no Docs API key is \
                 configured."
                    .into(),
            ));
        }
        self.docs_request_send(
            "PUT",
            &format!("/v1/articles/{remote_id}"),
            Some(serde_json::json!({
                "name": name,
                "text": text,
                "status": "published",
            })),
        )
        .await?;
        Ok(())
    }

    async fn list_folders(&self, mailbox_id: i64) -> Result<Vec<HsFolder>> {
        self.list_all_v2(
            &format!("/v2/mailboxes/{mailbox_id}/folders"),
            "folders",
            |f| Self::map_folder(f, mailbox_id),
        )
        .await
    }

    async fn list_inbox_fields(&self, mailbox_id: i64) -> Result<Vec<HsField>> {
        self.list_all_v2(
            &format!("/v2/mailboxes/{mailbox_id}/fields"),
            "fields",
            |f| Self::map_field(f, mailbox_id),
        )
        .await
    }

    async fn list_saved_replies(&self, mailbox_id: i64) -> Result<Vec<HsSavedReply>> {
        let base = format!("/v2/mailboxes/{mailbox_id}/saved-replies");
        let mut replies = self
            .list_all_v2(&base, "savedReplies", |r| HsSavedReply {
                remote_id: r["id"].as_i64().unwrap_or(0),
                name: json_string(r, "name"),
                preview: json_str(r, "preview"),
                text: json_str(r, "text"),
            })
            .await?;
        for reply in &mut replies {
            if reply.text.is_some() {
                continue;
            }
            match self
                .request(&format!("{base}/{}", reply.remote_id), "GET", None)
                .await
            {
                Ok(v) => reply.text = json_str(&v, "text"),
                Err(e) => tracing::debug!(
                    remote_id = reply.remote_id,
                    error = %e,
                    "saved reply text unavailable"
                ),
            }
        }
        Ok(replies)
    }

    async fn create_saved_reply(&self, mailbox_id: i64, name: &str, text: &str) -> Result<i64> {
        let v = self
            .request_pri(
                &format!("/v2/mailboxes/{mailbox_id}/saved-replies"),
                "POST",
                Some(json!({ "name": name, "text": text })),
                PRIORITY_USER_SEND,
            )
            .await?;
        Ok(v["resourceId"]
            .as_i64()
            .or_else(|| v["id"].as_i64())
            .unwrap_or(0))
    }

    async fn update_saved_reply(
        &self,
        mailbox_id: i64,
        saved_reply_id: i64,
        name: &str,
        text: &str,
    ) -> Result<()> {
        self.request_pri(
            &format!("/v2/mailboxes/{mailbox_id}/saved-replies/{saved_reply_id}"),
            "PUT",
            Some(json!({ "name": name, "text": text })),
            PRIORITY_USER_SEND,
        )
        .await?;
        Ok(())
    }

    async fn delete_saved_reply(&self, mailbox_id: i64, saved_reply_id: i64) -> Result<()> {
        self.request_pri(
            &format!("/v2/mailboxes/{mailbox_id}/saved-replies/{saved_reply_id}"),
            "DELETE",
            None,
            PRIORITY_USER_SEND,
        )
        .await?;
        Ok(())
    }

    async fn list_workflows(&self) -> Result<Vec<HsWorkflow>> {
        self.list_all_v2("/v2/workflows", "workflows", |w| HsWorkflow {
            remote_id: w["id"].as_i64().unwrap_or(0),
            mailbox_id: w["mailboxId"].as_i64(),
            name: json_string(w, "name"),
            kind: w["type"].as_str().unwrap_or("manual").to_string(),
            status: w["status"].as_str().unwrap_or("inactive").to_string(),
            sort_order: w["order"].as_i64().unwrap_or(0),
        })
        .await
    }

    async fn list_webhooks(&self) -> Result<Vec<HsWebhookConfig>> {
        let mut out: Vec<HsWebhookConfig> = Vec::new();
        let mut page_no: u32 = 1;
        loop {
            let v = self
                .request(&format!("/v2/webhooks?page={page_no}"), "GET", None)
                .await?;
            let embedded = v["_embedded"]["webhooks"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let n = embedded.len();
            for w in &embedded {
                out.push(HsWebhookConfig {
                    remote_id: w["id"].as_i64().unwrap_or(0),
                    url: json_string(w, "url"),
                    events: w["events"]
                        .as_array()
                        .map(|e| {
                            e.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    status: w["state"]
                        .as_str()
                        .or_else(|| w["status"].as_str())
                        .unwrap_or("enabled")
                        .to_string(),
                });
            }
            let total_pages = v["page"]["totalPages"].as_u64().unwrap_or(1);
            let number = v["page"]["number"].as_u64().unwrap_or(1);
            if n == 0 || number >= total_pages {
                break;
            }
            page_no += 1;
            if page_no > 1_000 {
                break;
            }
        }
        Ok(out)
    }

    async fn create_webhook(
        &self,
        url: &str,
        events: &[String],
        secret: &str,
        label: &str,
    ) -> Result<i64> {
        let v = self
            .request(
                "/v2/webhooks",
                "POST",
                Some(json!({
                    "url": url,
                    "events": events,
                    "secret": secret,
                    "label": label,
                    "payloadVersion": "V3",
                })),
            )
            .await?;
        Ok(v["resourceId"]
            .as_i64()
            .or_else(|| v["id"].as_i64())
            .or_else(|| v["webhook"]["id"].as_i64())
            .unwrap_or(0))
    }

    async fn delete_webhook(&self, remote_id: i64) -> Result<bool> {
        self.request(&format!("/v2/webhooks/{remote_id}"), "DELETE", None)
            .await?;
        Ok(true)
    }

    async fn get_chat(&self, chat_id: &str) -> Result<Option<crate::helpscout::HsChat>> {
        let res = self
            .request_pri(
                &format!("/v2/chats/{chat_id}"),
                "GET",
                None,
                PRIORITY_INTERACTIVE,
            )
            .await;
        match res {
            Ok(v) => Ok(crate::chats::parse_chat_object(&v)),
            Err(e) => {
                if is_not_found(&e) {
                    return Ok(None);
                }
                Err(e)
            }
        }
    }

    async fn send_chat_message(&self, chat_id: &str, message_id: &str, text: &str) -> Result<()> {
        let res = self
            .request_pri(
                &format!("/v2/chats/{chat_id}/messages/{message_id}"),
                "PUT",
                Some(json!({ "body": text })),
                PRIORITY_USER_SEND,
            )
            .await;
        match res {
            Ok(_) => Ok(()),
            Err(e) => {
                if let crate::error::Error::Other(boxed) = &e
                    && boxed
                        .downcast_ref::<HsApiError>()
                        .is_some_and(|hs| hs.status_code == 422)
                {
                    return Ok(());
                }
                Err(e)
            }
        }
    }

    async fn list_customer_property_definitions(&self) -> Result<Vec<HsPropertyDef>> {
        let mut out: Vec<HsPropertyDef> = Vec::new();
        let mut page_no: u32 = 1;
        loop {
            let v = self
                .request(
                    &format!("/v2/customer-properties?page={page_no}"),
                    "GET",
                    None,
                )
                .await?;
            let embedded = v["_embedded"]["customer-properties"]
                .as_array()
                .or_else(|| v["_embedded"]["customerProperties"].as_array())
                .or_else(|| v["_embedded"]["properties"].as_array())
                .cloned()
                .unwrap_or_default();
            let n = embedded.len();
            out.extend(embedded.iter().map(Self::map_property_def));
            let total_pages = v["page"]["totalPages"].as_u64().unwrap_or(1);
            let number = v["page"]["number"].as_u64().unwrap_or(1);
            if n == 0 || number >= total_pages {
                break;
            }
            page_no += 1;
            if page_no > 1_000 {
                break;
            }
        }
        Ok(out)
    }

    async fn list_organization_property_definitions(&self) -> Result<Vec<HsPropertyDef>> {
        let v = match self
            .request("/v2/organizations/properties", "GET", None)
            .await
        {
            Ok(v) => Some(v),
            Err(e) if is_not_found(&e) => {
                match self
                    .request("/v2/organization-properties", "GET", None)
                    .await
                {
                    Ok(v) => Some(v),
                    Err(e) if is_not_found(&e) => None,
                    Err(e) => return Err(e),
                }
            }
            Err(e) => return Err(e),
        };
        let Some(v) = v else {
            return Ok(Vec::new());
        };
        Ok(v["_embedded"]["organization-properties"]
            .as_array()
            .or_else(|| v["_embedded"]["organizationProperties"].as_array())
            .or_else(|| v["_embedded"]["properties"].as_array())
            .map(|a| a.iter().map(Self::map_property_def).collect())
            .unwrap_or_default())
    }

    async fn list_organizations(&self) -> Result<Vec<HsOrganization>> {
        let mut orgs = self
            .list_all_v2("/v2/organizations", "organizations", Self::map_organization)
            .await?;
        if orgs.is_empty() {
            return Ok(orgs);
        }
        let has_definitions = !self
            .list_organization_property_definitions()
            .await?
            .is_empty();
        if !has_definitions {
            return Ok(orgs);
        }
        for org in &mut orgs {
            let path = format!("/v2/organizations/{}?includeProperties=true", org.remote_id);
            match self.request(&path, "GET", None).await {
                Ok(v) => org.properties = Self::map_organization(&v).properties,
                Err(e) => tracing::debug!(
                    remote_id = org.remote_id,
                    error = %e,
                    "organization property values unavailable"
                ),
            }
        }
        Ok(orgs)
    }

    async fn get_conversation(&self, conversation_id: i64) -> Result<Option<HsConversation>> {
        let res = self
            .request_pri(
                &format!("/v3/conversations/{conversation_id}"),
                "GET",
                None,
                PRIORITY_INTERACTIVE,
            )
            .await;
        match res {
            Ok(v) => Ok(Some(Self::map_conversation(&v))),
            Err(e) => {
                if is_not_found(&e) {
                    return Ok(None);
                }
                Err(e)
            }
        }
    }

    async fn list_threads(&self, conversation_id: i64) -> Result<Vec<HsThread>> {
        let mut out: Vec<HsThread> = Vec::new();
        let base = format!("/v3/conversations/{conversation_id}/threads");
        let mut path = base.clone();
        let mut pages = 0u32;
        let mut zero_based = false;
        loop {
            pages += 1;
            let v = self.request(&path, "GET", None).await?;
            let embedded = v["_embedded"]["threads"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let n = embedded.len();
            out.extend(
                embedded
                    .iter()
                    .map(|t| Self::map_thread(t, conversation_id)),
            );
            match hal_next_path(&v) {
                Some(next) if n > 0 => {
                    if pages >= 200 {
                        tracing::warn!(
                            conversation_id,
                            pages,
                            "threads pagination cap reached — keeping the threads fetched so far"
                        );
                        break;
                    }
                    path = next;
                }
                _ => {
                    if pages == 1 {
                        zero_based = v["page"]["number"].as_u64() == Some(0);
                    }
                    match page_object_next(&v, zero_based) {
                        Some(next_page) if n > 0 && next_page <= 200 => {
                            let sep = if base.contains('?') { '&' } else { '?' };
                            path = format!("{base}{sep}page={next_page}");
                        }
                        _ => break,
                    }
                }
            }
        }
        Ok(out)
    }

    async fn get_customer(&self, customer_id: i64) -> Result<Option<HsCustomer>> {
        let res = self
            .request(&format!("/v2/customers/{customer_id}"), "GET", None)
            .await;
        match res {
            Ok(v) => {
                let mut c = Self::map_customer(&v);
                if c.channels_all_empty()
                    && let Some(ch) = self.get_customer_channels(customer_id).await?
                {
                    c.emails = ch.emails;
                    c.phones = ch.phones;
                    c.chats = ch.chats;
                    c.websites = ch.websites;
                    c.social_profiles = ch.social_profiles;
                }
                Ok(Some(c))
            }
            Err(e) => {
                if is_not_found(&e) {
                    return Ok(None);
                }
                Err(e)
            }
        }
    }

    async fn get_customer_channels(&self, customer_id: i64) -> Result<Option<HsCustomer>> {
        let mut emails: Vec<Value> = Vec::new();
        let mut phones: Vec<Value> = Vec::new();
        let mut chats: Vec<Value> = Vec::new();
        let mut websites: Vec<Value> = Vec::new();
        let mut social: Vec<Value> = Vec::new();
        for (sub, slot) in [
            ("emails", 0usize),
            ("phones", 1),
            ("chats", 2),
            ("websites", 3),
            ("social-profiles", 4),
        ] {
            let res = self
                .request(&format!("/v2/customers/{customer_id}/{sub}"), "GET", None)
                .await;
            match res {
                Ok(v) => {
                    let arr = v["_embedded"][sub.replace('-', "_").as_str()]
                        .as_array()
                        .or_else(|| v["_embedded"][sub].as_array())
                        .cloned()
                        .unwrap_or_default();
                    match slot {
                        0 => emails = arr,
                        1 => phones = arr,
                        2 => chats = arr,
                        3 => websites = arr,
                        _ => social = arr,
                    }
                }
                Err(e) if is_not_found(&e) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(Some(HsCustomer {
            remote_id: customer_id,
            emails: emails
                .iter()
                .map(|e| crate::helpscout::HsCustomerEmail {
                    value: json_str(e, "value"),
                    kind: json_str(e, "type"),
                })
                .collect(),
            phones: phones
                .iter()
                .map(|p| crate::helpscout::HsCustomerPhone {
                    value: json_str(p, "value"),
                    kind: json_str(p, "type"),
                })
                .collect(),
            chats: chats
                .iter()
                .map(|c| crate::helpscout::HsCustomerChat {
                    value: json_str(c, "value"),
                    kind: json_str(c, "type"),
                })
                .collect(),
            websites: websites
                .iter()
                .map(|w| crate::helpscout::HsCustomerWebsite {
                    value: json_str(w, "value"),
                })
                .collect(),
            social_profiles: social
                .iter()
                .map(|s| crate::helpscout::HsCustomerSocialProfile {
                    value: json_str(s, "value"),
                    kind: json_str(s, "type"),
                })
                .collect(),
            ..HsCustomer::placeholder()
        }))
    }

    async fn get_user_status(&self, user_id: i64) -> Result<Option<HsUserStatus>> {
        let res = self
            .request(&format!("/v2/users/{user_id}/status"), "GET", None)
            .await;
        match res {
            Ok(v) => Ok(Some(HsUserStatus {
                user_id,
                email_status: v["email"]["status"].as_str().map(|s| s.to_string()),
                email_updated_at: v["email"]["updatedAt"].as_str().map(|s| s.to_string()),
                chat_status: v["chat"]["status"].as_str().map(|s| s.to_string()),
                mailbox_statuses: v["chat"]["mailboxStatuses"].clone(),
            })),
            Err(e) => {
                if is_not_found(&e) {
                    return Ok(None);
                }
                Err(e)
            }
        }
    }

    async fn list_system_users(&self) -> Result<Vec<HsUser>> {
        let mut out = Vec::new();
        let mut path = String::from("/v3/system-users");
        let mut pages = 0u32;
        loop {
            pages += 1;
            let v = self.request(&path, "GET", None).await?;
            let embedded = v["_embedded"]["system_users"]
                .as_array()
                .or_else(|| v["_embedded"]["system-users"].as_array())
                .or_else(|| v["_embedded"]["users"].as_array())
                .cloned()
                .unwrap_or_default();
            let n = embedded.len();
            out.extend(embedded.iter().map(Self::map_user));
            match hal_next_path(&v) {
                Some(next) if n > 0 => {
                    if pages >= 50 {
                        tracing::warn!(pages, "system-users pagination cap reached");
                        break;
                    }
                    path = next;
                }
                _ => break,
            }
        }
        Ok(out)
    }

    async fn list_doc_collections(&self) -> Result<Vec<HsDocCollection>> {
        if self.credentials.docs_api_key.is_empty() {
            self.log_missing_docs_key();
            return Ok(Vec::new());
        }
        let mut out: Vec<HsDocCollection> = Vec::new();
        let mut page = 1u32;
        loop {
            let v = self
                .docs_request(&format!("/v1/collections?page={page}"))
                .await?;
            let (items, pages) = docs_list(&v, "collections");
            if items.is_empty() {
                break;
            }
            for c in &items {
                out.push(HsDocCollection {
                    remote_id: json_string(c, "id"),
                    slug: json_str(c, "slug"),
                    name: json_string(c, "name"),
                    description: json_str(c, "description"),
                    visibility: json_str(c, "visibility"),
                    article_count: c["articleCount"].as_i64(),
                });
            }
            if page as u64 >= pages {
                break;
            }
            page += 1;
        }
        Ok(out)
    }

    async fn list_doc_categories(&self, collection_id: String) -> Result<Vec<HsDocCategory>> {
        if self.credentials.docs_api_key.is_empty() {
            self.log_missing_docs_key();
            return Ok(Vec::new());
        }
        let mut out: Vec<HsDocCategory> = Vec::new();
        let mut page = 1u32;
        loop {
            let v = self
                .docs_request(&format!(
                    "/v1/collections/{collection_id}/categories?page={page}"
                ))
                .await?;
            let (items, pages) = docs_list(&v, "categories");
            if items.is_empty() {
                break;
            }
            for c in &items {
                out.push(HsDocCategory {
                    remote_id: json_string(c, "id"),
                    collection_id: collection_id.clone(),
                    slug: json_str(c, "slug"),
                    name: json_string(c, "name"),
                    sort_order: c["order"].as_i64(),
                });
            }
            if page as u64 >= pages {
                break;
            }
            page += 1;
        }
        Ok(out)
    }

    async fn list_doc_articles(&self, collection_id: String) -> Result<Vec<HsDocArticle>> {
        if self.credentials.docs_api_key.is_empty() {
            self.log_missing_docs_key();
            return Ok(Vec::new());
        }
        let mut refs: Vec<(String, Value)> = Vec::new();
        let mut page = 1u32;
        loop {
            let v = self
                .docs_request(&format!(
                    "/v1/collections/{collection_id}/articles?page={page}&pageSize=100&status=all"
                ))
                .await?;
            let (items, pages) = docs_list(&v, "articles");
            if items.is_empty() {
                break;
            }
            for art in &items {
                let Some(id) = json_str(art, "id").filter(|s| !s.is_empty()) else {
                    continue;
                };
                refs.push((id, art.clone()));
            }
            if page as u64 >= pages {
                break;
            }
            page += 1;
        }
        let mut changed: Vec<(String, Value)> = Vec::new();
        let mut unchanged_count = 0usize;
        {
            let conn = self.conn_lock();
            for (id, r) in refs {
                let remote_mod = r["updatedAt"]
                    .as_str()
                    .or_else(|| r["modifiedDate"].as_str());
                let stored: Option<String> = conn
                    .query_row(
                        "SELECT remote_updated_at FROM docs_articles WHERE remote_id = ?1",
                        rusqlite::params![id],
                        |row| row.get(0),
                    )
                    .ok();
                let unchanged =
                    matches!((remote_mod, stored.as_deref()), (Some(a), Some(b)) if a == b);
                if unchanged {
                    unchanged_count += 1;
                } else {
                    changed.push((id, r));
                }
            }
        }
        if unchanged_count > 0 {
            tracing::debug!(
                operation = "docs_articles",
                unchanged = unchanged_count,
                to_fetch = changed.len(),
                "Docs articles: skipping already-synced unchanged articles"
            );
        }
        let mut refs = changed;
        if refs.len() > DOC_ARTICLE_FETCH_CAP {
            tracing::warn!(
                count = refs.len(),
                cap = DOC_ARTICLE_FETCH_CAP,
                operation = "docs_articles",
                "New/changed article count exceeds the per-pass fetch cap; the remainder syncs next pass (frontier advances each pass)"
            );
            refs.truncate(DOC_ARTICLE_FETCH_CAP);
        }
        let mut out: Vec<HsDocArticle> = Vec::new();
        for (id, r) in &refs {
            let full = match self.docs_request(&format!("/v1/articles/{id}")).await {
                Ok(v) => v["article"].clone(),
                Err(e) => {
                    tracing::warn!(article = id, error = %e, "Docs article fetch failed");
                    r.clone()
                }
            };
            out.push(HsDocArticle {
                remote_id: id.clone(),
                collection_id: collection_id.clone(),
                category_id: doc_category_id(&full),
                number: full["number"].as_i64().or_else(|| r["number"].as_i64()),
                slug: json_str(&full, "slug"),
                name: full["name"]
                    .as_str()
                    .or_else(|| r["name"].as_str())
                    .unwrap_or_default()
                    .to_string(),
                status: json_str(&full, "status"),
                text: json_str(&full, "text"),
                views: full["viewCount"]
                    .as_i64()
                    .or_else(|| r["viewCount"].as_i64()),
                created_at: doc_timestamp(&full, "createdAt", "createdDate"),
                updated_at: doc_timestamp(&full, "updatedAt", "modifiedDate"),
            });
        }
        Ok(out)
    }

    async fn create_reply_thread(&self, input: CreateThreadInput) -> Result<ThreadCreated> {
        let customer_id = match input.customer_id {
            Some(id) => Some(id),
            None => {
                let conversation = self
                    .request_pri(
                        &format!("/v3/conversations/{}", input.conversation_id),
                        "GET",
                        None,
                        PRIORITY_INTERACTIVE,
                    )
                    .await?;
                conversation["primaryCustomer"]["id"].as_i64()
            }
        };
        let mut body = json!({ "text": input.text, "draft": input.draft });
        if let Some(customer_id) = customer_id {
            body["customer"] = json!({ "id": customer_id });
        }
        if !input.cc.is_empty() {
            body["cc"] = json!(input.cc);
        }
        if !input.bcc.is_empty() {
            body["bcc"] = json!(input.bcc);
        }
        if let Some(status_after) = &input.status_after {
            body["status"] = json!(status_after);
        }
        if let Some(assign_to) = input.assign_to {
            body["assignTo"] = json!(assign_to);
        }
        let res = self
            .request_pri(
                &format!("/v2/conversations/{}/reply", input.conversation_id),
                "POST",
                Some(body),
                PRIORITY_USER_SEND,
            )
            .await?;
        Ok(ThreadCreated {
            thread_id: res["resourceId"]
                .as_i64()
                .or_else(|| res["id"].as_i64())
                .unwrap_or_default(),
            conversation_id: input.conversation_id,
        })
    }

    async fn create_note_thread(&self, input: CreateThreadInput) -> Result<ThreadCreated> {
        let res = self
            .request_pri(
                &format!("/v2/conversations/{}/notes", input.conversation_id),
                "POST",
                Some(json!({ "text": input.text })),
                PRIORITY_USER_SEND,
            )
            .await?;
        Ok(ThreadCreated {
            thread_id: res["resourceId"]
                .as_i64()
                .or_else(|| res["id"].as_i64())
                .unwrap_or_default(),
            conversation_id: input.conversation_id,
        })
    }

    async fn update_conversation(
        &self,
        conversation_id: i64,
        patch: ConversationPatch,
    ) -> Result<bool> {
        let path = format!("/v2/conversations/{conversation_id}");
        if let Some(subject) = patch.subject {
            self.request(
                &path,
                "PATCH",
                Some(json!({ "op": "replace", "path": "/subject", "value": subject })),
            )
            .await?;
        }
        if let Some(status) = patch.status {
            self.request(
                &path,
                "PATCH",
                Some(json!({ "op": "replace", "path": "/status", "value": status })),
            )
            .await?;
        }
        if let Some(mailbox_id) = patch.mailbox_id {
            self.request(
                &path,
                "PATCH",
                Some(json!({ "op": "move", "path": "/mailboxId", "value": mailbox_id })),
            )
            .await?;
        }
        match patch.assign_to {
            Some(None) => {
                self.request(
                    &path,
                    "PATCH",
                    Some(json!({ "op": "remove", "path": "/assignTo" })),
                )
                .await?;
            }
            Some(Some(assign_to)) => {
                self.request(
                    &path,
                    "PATCH",
                    Some(json!({ "op": "replace", "path": "/assignTo", "value": assign_to })),
                )
                .await?;
            }
            None => {}
        }
        Ok(true)
    }

    async fn create_conversation(
        &self,
        input: CreateConversationInput,
    ) -> Result<ConversationCreated> {
        let mut threads = json!([{
            "type": "customer",
            "customer": { "id": input.customer_id },
            "text": input.body,
        }]);
        if !input.tags.is_empty() {
            threads[0]["tags"] = json!(input.tags);
        }
        let mut body = json!({
            "type": input.channel.as_deref().unwrap_or("email"),
            "status": match input.status.as_deref() {
                Some("open") | None => "active",
                Some(status) => status,
            },
            "subject": input.subject,
            "mailboxId": input.mailbox_id,
            "customer": { "id": input.customer_id },
            "threads": threads,
        });
        if !input.tags.is_empty() {
            body["tags"] = json!(input.tags);
        }
        let res = self
            .request_pri("/v2/conversations", "POST", Some(body), PRIORITY_USER_SEND)
            .await?;
        let conversation_id = res["resourceId"]
            .as_i64()
            .or_else(|| res["id"].as_i64())
            .unwrap_or(0);
        let number = res["number"].as_i64().unwrap_or(0);
        let thread_id = res["threadIds"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|t| t.as_i64())
            .or_else(|| {
                res["threads"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|t| t["id"].as_i64())
            })
            .unwrap_or(0);
        if conversation_id == 0 {
            return Err(HsApiError {
                status_code: 200,
                message: "Help Scout created the conversation but returned no id".into(),
                friendly:
                    "Help Scout accepted the new conversation but did not return a conversation id. \
                     The recipient will be reconciled against the local mirror."
                        .into(),
                retryable: false,
            }
            .into());
        }
        Ok(ConversationCreated {
            conversation_id,
            number,
            thread_id,
        })
    }

    async fn update_tags(&self, conversation_id: i64, tags: Vec<String>) -> Result<bool> {
        self.request(
            &format!("/v2/conversations/{conversation_id}/tags"),
            "PUT",
            Some(json!({ "tags": tags })),
        )
        .await?;
        Ok(true)
    }

    async fn update_custom_fields(
        &self,
        conversation_id: i64,
        fields: Vec<(i64, Option<String>)>,
    ) -> Result<bool> {
        let body = json!({
            "fields": fields
                .iter()
                .map(|(id, value)| json!({ "id": id, "value": value.clone().unwrap_or_default() }))
                .collect::<Vec<_>>()
        });
        self.request(
            &format!("/v2/conversations/{conversation_id}/fields"),
            "PUT",
            Some(body),
        )
        .await?;
        Ok(true)
    }

    async fn snooze_conversation(
        &self,
        conversation_id: i64,
        snoozed_until: String,
        unsnooze_on_customer_reply: bool,
    ) -> Result<bool> {
        self.request(
            &format!("/v2/conversations/{conversation_id}/snooze"),
            "PUT",
            Some(json!({
                "snoozedUntil": snoozed_until,
                "unsnoozeOnCustomerReply": unsnooze_on_customer_reply,
            })),
        )
        .await?;
        Ok(true)
    }

    async fn unsnooze_conversation(&self, conversation_id: i64) -> Result<bool> {
        self.request(
            &format!("/v2/conversations/{conversation_id}/snooze"),
            "DELETE",
            None,
        )
        .await?;
        Ok(true)
    }

    async fn schedule_thread(
        &self,
        conversation_id: i64,
        thread_id: i64,
        scheduled_for: String,
        unschedule_on_customer_reply: bool,
    ) -> Result<bool> {
        self.request(
            &format!("/v2/conversations/{conversation_id}/threads/{thread_id}/schedule"),
            "PUT",
            Some(json!({
                "scheduledFor": scheduled_for,
                "unscheduleOnCustomerReply": unschedule_on_customer_reply,
                "sendAsCreator": false,
            })),
        )
        .await?;
        Ok(true)
    }

    async fn publish_scheduled_thread(&self, conversation_id: i64, thread_id: i64) -> Result<bool> {
        self.request(
            &format!("/v2/conversations/{conversation_id}/threads/{thread_id}/schedule"),
            "PATCH",
            Some(json!({ "op": "replace", "path": "/state", "value": "published" })),
        )
        .await?;
        Ok(true)
    }

    async fn delete_thread_schedule(&self, conversation_id: i64, thread_id: i64) -> Result<bool> {
        self.request(
            &format!("/v2/conversations/{conversation_id}/threads/{thread_id}/schedule"),
            "DELETE",
            None,
        )
        .await?;
        Ok(true)
    }

    async fn run_workflow(&self, workflow_id: i64, conversation_id: i64) -> Result<bool> {
        self.request(
            &format!("/v2/workflows/{workflow_id}/run"),
            "POST",
            Some(json!({ "conversationIds": [conversation_id] })),
        )
        .await?;
        Ok(true)
    }

    async fn get_attachment_data(
        &self,
        conversation_id: i64,
        _thread_id: i64,
        attachment_id: i64,
    ) -> Result<Option<crate::helpscout::AttachmentData>> {
        match self
            .request_pri(
                &format!("/v2/conversations/{conversation_id}/attachments/{attachment_id}/data"),
                "GET",
                None,
                PRIORITY_INDEXING,
            )
            .await
        {
            Ok(v) => {
                let Some(data) = v["data"].as_str() else {
                    return Ok(None);
                };
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|e| {
                        crate::error::Error::Other(format!("attachment data: {e}").into())
                    })?;
                Ok(Some(crate::helpscout::AttachmentData {
                    data: bytes,
                    mime_type: None,
                    filename: None,
                }))
            }
            Err(e) => {
                if crate::helpscout_real::hs_status(&e) == Some(404) {
                    Ok(None)
                } else {
                    Err(e)
                }
            }
        }
    }

    async fn get_routing_configuration(
        &self,
        mailbox_id: i64,
    ) -> Result<Option<serde_json::Value>> {
        match self
            .request(&format!("/v2/mailboxes/{mailbox_id}/routing"), "GET", None)
            .await
        {
            Ok(v) => Ok(Some(v)),
            Err(e) => {
                if crate::helpscout_real::hs_status(&e) == Some(404) {
                    Ok(None)
                } else {
                    Err(e)
                }
            }
        }
    }

    async fn ping(&self) -> Result<bool> {
        self.get_me().await?;
        Ok(true)
    }

    fn reset(&self) {
        self.limiter.reset();
    }
}

impl RealHelpScoutProvider {
    fn map_property_def(v: &Value) -> HsPropertyDef {
        let slug = json_str(v, "slug");
        let name = json_string(v, "name");
        HsPropertyDef {
            remote_id: property_slug_key(slug.as_deref().unwrap_or(&name)),
            name,
            slug,
            kind: v["type"].as_str().unwrap_or("text").to_string(),
            sort_order: v["order"].as_i64().unwrap_or(0),
        }
    }

    async fn list_all_v2<T>(
        &self,
        base: &str,
        embedded_key: &str,
        map: impl Fn(&Value) -> T,
    ) -> Result<Vec<T>> {
        let mut out: Vec<T> = Vec::new();
        let mut page_no: u32 = 1;
        loop {
            let sep = if base.contains('?') { '&' } else { '?' };
            let v = self
                .request(&format!("{base}{sep}page={page_no}"), "GET", None)
                .await?;
            let embedded = v
                .as_array()
                .or_else(|| v["_embedded"][embedded_key].as_array())
                .cloned()
                .unwrap_or_default();
            let n = embedded.len();
            out.extend(embedded.iter().map(&map));
            let total_pages = v["page"]["totalPages"].as_u64().unwrap_or(1);
            let number = v["page"]["number"].as_u64().unwrap_or(1);
            if n == 0 || number >= total_pages {
                break;
            }
            page_no += 1;
            if page_no > 1_000 {
                break;
            }
        }
        Ok(out)
    }
}

fn docs_list(v: &Value, key: &str) -> (Vec<Value>, u64) {
    let scope = v.get(key).filter(|s| s.is_object()).unwrap_or(v);
    let items = scope["items"].as_array().cloned().unwrap_or_default();
    let pages = scope["pages"].as_u64().unwrap_or(1);
    (items, pages)
}

fn page_object_next(v: &Value, zero_based: bool) -> Option<u64> {
    let number = v["page"]["number"].as_u64().unwrap_or(1);
    let total_pages = v["page"]["totalPages"].as_u64().unwrap_or(1);
    let next = number.saturating_add(1);
    let more = if zero_based {
        next < total_pages
    } else {
        next <= total_pages
    };
    more.then_some(next)
}

fn property_slug_key(slug: &str) -> i64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in slug.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    let key = i64::try_from(hash & 0x7fff_ffff_ffff_ffff).unwrap_or(i64::MAX);
    if key == 0 { 1 } else { key }
}

fn map_custom_fields(v: &Value) -> Vec<crate::helpscout::HsCustomFieldValue> {
    v["customFields"]
        .as_array()
        .or_else(|| v["fields"].as_array())
        .map(|a| {
            a.iter()
                .map(|f| crate::helpscout::HsCustomFieldValue {
                    field_id: f["id"].as_i64().unwrap_or(0),
                    value: json_str(f, "value"),
                    text: json_str(f, "text").or_else(|| json_str(f, "label")),
                    system_type: json_str(f, "systemType"),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn customer_channel<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Vec<Value>> {
    keys.iter()
        .find_map(|&key| v["_embedded"][key].as_array().or_else(|| v[key].as_array()))
}

fn map_channel<T>(v: &Value, keys: &[&str], convert: impl Fn(&Value) -> T) -> Vec<T> {
    customer_channel(v, keys)
        .map(|items| items.iter().map(convert).collect())
        .unwrap_or_default()
}

fn map_customer_address(v: &Value) -> Option<crate::helpscout::HsCustomerAddress> {
    v["_embedded"]["address"]
        .as_object()
        .or_else(|| v.get("address").and_then(|a| a.as_object()))
        .and_then(|a| {
            serde_json::from_value::<crate::helpscout::HsCustomerAddress>(Value::Object(a.clone()))
                .ok()
        })
}

fn map_customer_properties(v: &Value) -> Vec<crate::helpscout::HsCustomerPropertyValue> {
    v["_embedded"]["properties"]
        .as_array()
        .or_else(|| v["properties"].as_array())
        .map(|a| a.iter().map(map_customer_property).collect())
        .unwrap_or_default()
}

fn map_customer_property(p: &Value) -> crate::helpscout::HsCustomerPropertyValue {
    let slug = json_str(p, "slug");
    crate::helpscout::HsCustomerPropertyValue {
        definition_remote_id: slug
            .as_deref()
            .map(property_slug_key)
            .or_else(|| p["definitionRemoteId"].as_i64()),
        key: slug.clone().or_else(|| json_str(p, "key")),
        name: json_str(p, "name"),
        value: json_str(p, "text").or_else(|| json_str(p, "value")),
    }
}

fn doc_category_id(article: &Value) -> Option<String> {
    article["categories"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|c| match c {
            Value::String(s) => Some(s.clone()),
            _ => json_str(c, "id"),
        })
}

fn doc_timestamp(article: &Value, current: &str, legacy: &str) -> Option<String> {
    json_str(article, current).or_else(|| json_str(article, legacy))
}

fn hal_next_path(v: &Value) -> Option<String> {
    if let Some(href) = v["_links"]["next"]["href"]
        .as_str()
        .filter(|h| !h.is_empty())
    {
        let path = if let Some(pos) = href.find("://") {
            let rest = &href[pos + 3..];
            let slash = rest.find('/')?;
            &rest[slash..]
        } else {
            href
        };
        if path.starts_with('/') {
            return Some(path.to_string());
        }
        return None;
    }
    v["page"]["nextCursor"]
        .as_str()
        .filter(|c| !c.is_empty())
        .map(|c| c.to_string())
}

fn is_not_found(e: &Error) -> bool {
    hs_status(e) == Some(404) || e.to_string().contains("-> 404")
}

pub(crate) fn hs_status(e: &Error) -> Option<u16> {
    if let Error::Other(b) = e
        && let Some(hs) = b.downcast_ref::<HsApiError>()
    {
        return Some(hs.status_code);
    }
    None
}

pub(crate) fn hs_error(e: &Error) -> Option<&HsApiError> {
    if let Error::Other(b) = e {
        b.downcast_ref::<HsApiError>()
    } else {
        None
    }
}

fn ensure_account_row(conn: &Connection) {
    let has_account_col: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('oauth_tokens') WHERE name = 'account'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false);
    if !has_account_col {
        crate::log_failure(
            conn.execute_batch(
                "ALTER TABLE oauth_tokens ADD COLUMN account TEXT;
            ALTER TABLE oauth_tokens ADD COLUMN revoked INTEGER DEFAULT 0;
            UPDATE oauth_tokens SET account = 'default' WHERE account IS NULL;",
            ),
            "add the account column to oauth_tokens",
        );
    }
    crate::log_failure(
        conn.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_oauth_tokens_account ON oauth_tokens(account);",
        ),
        "create the idx_oauth_tokens_account index",
    );
}

#[cfg(test)]
mod batch22_audit_tests;
#[cfg(test)]
mod credentials_tests;
#[cfg(test)]
mod r6_honest_stub_tests;
#[cfg(test)]
mod r7_token_envelope_tests;
#[cfg(test)]
mod wire_conformance_tests;

pub(crate) fn apply_m053_oauth_token_envelope(conn: &Connection) -> Result<()> {
    if !crate::sync_schema::table_exists(conn, "oauth_tokens")? {
        return Ok(());
    }
    if crate::settings::master_key_available() {
        let mut stmt = conn.prepare(
            "SELECT id, access_token, refresh_token FROM oauth_tokens
              WHERE COALESCE(access_token, '') != '' OR refresh_token IS NOT NULL",
        )?;
        let rows: Vec<(i64, Option<String>, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        for (id, access, refresh) in rows {
            if let Some(access) = access.filter(|t| !t.is_empty()) {
                crate::settings::set_secret(conn, SECRET_OAUTH_ACCESS, access.as_bytes())?;
            }
            if let Some(refresh) = refresh.filter(|t| !t.is_empty()) {
                crate::settings::set_secret(conn, SECRET_OAUTH_REFRESH, refresh.as_bytes())?;
            }
            conn.execute(
                "UPDATE oauth_tokens SET access_token = '', refresh_token = NULL WHERE id = ?1",
                rusqlite::params![id],
            )?;
            tracing::info!(
                row = id,
                "m053: sealed OAuth tokens into the encrypted envelope"
            );
        }
    } else {
        tracing::warn!(
            "secrets master key not initialized; OAuth tokens stay in the \
             legacy columns until the next boot with a key (m053 pending)"
        );
    }
    Ok(())
}
