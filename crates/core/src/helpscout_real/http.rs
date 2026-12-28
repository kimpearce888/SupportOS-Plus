use super::*;

use crate::json_fields::{json_str, json_string};
use crate::textutil::cap_chars;

const MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

async fn read_body(
    mut res: reqwest::Response,
    idempotent: bool,
) -> std::result::Result<String, HsApiError> {
    let status = res.status().as_u16();
    let unread = |detail: String| HsApiError {
        status_code: status,
        message: format!("Help Scout response body could not be read: {detail}"),
        friendly: if idempotent {
            "Help Scout's response could not be read completely. The read is retried \
             automatically."
                .into()
        } else {
            "Help Scout accepted the request but its confirmation could not be read. \
             Check the conversation on the platform before retrying a send."
                .into()
        },
        retryable: idempotent,
    };
    let mut body: Vec<u8> = Vec::new();
    loop {
        match res.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                    return Err(unread("it exceeded the size limit".into()));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => return Err(unread(e.without_url().to_string())),
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

fn token_expires_soon(expires_at: Option<&str>) -> bool {
    match expires_at {
        Some(exp) => match crate::timefmt::parse_rfc3339(exp) {
            Some(t) => {
                t.as_second() < jiff::Timestamp::now().as_second() + TOKEN_EXPIRY_MARGIN_SECS
            }
            None => true,
        },
        None => true,
    }
}

fn no_token_error() -> HsApiError {
    HsApiError {
        status_code: 401,
        message: "No Help Scout token available".into(),
        friendly: friendly_error(401, "", "GET"),
        retryable: false,
    }
}

async fn docs_request_json(
    req: reqwest::RequestBuilder,
    method_label: &str,
    path: &str,
    unreachable_friendly: &str,
    invalid_json_friendly: &str,
) -> Result<Value> {
    let res = req.send().await.map_err(|e| -> crate::error::Error {
        HsApiError {
            status_code: 0,
            message: format!("Network error contacting the Docs API: {e}"),
            friendly: unreachable_friendly.into(),
            retryable: true,
        }
        .into()
    })?;
    let status = res.status().as_u16();
    let text = match read_body(res, true).await {
        Ok(text) => text,
        Err(unread) if (200..300).contains(&status) => return Err(unread.into()),
        Err(_) => String::new(),
    };
    if (200..300).contains(&status) {
        if text.is_empty() {
            return Ok(Value::Null);
        }
        return serde_json::from_str(&text).map_err(|_| {
            HsApiError {
                status_code: status,
                message: "Invalid JSON from the Docs API".into(),
                friendly: invalid_json_friendly.into(),
                retryable: false,
            }
            .into()
        });
    }
    Err(HsApiError {
        status_code: status,
        message: format!("Docs API {method_label} {path} -> {status}"),
        friendly: friendly_error(status, &text, method_label),
        retryable: false,
    }
    .into())
}

impl RealHelpScoutProvider {
    pub(super) async fn docs_request_inner(&self, path: &str) -> Result<Value> {
        let basic = base64_of(&format!("{}:X", self.credentials.docs_api_key));
        let url = format!(
            "{}{path}",
            self.credentials.docs_api_base.trim_end_matches('/')
        );
        docs_request_json(
            self.client
                .get(url)
                .header("Authorization", format!("Basic {basic}")),
            "GET",
            path,
            "The Help Scout Docs API is unreachable. The docs mirror stays empty; everything else keeps working.",
            "The Docs API returned an unexpected response format.",
        )
        .await
    }

    pub(super) async fn docs_request_send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        if self.credentials.docs_api_key.is_empty() {
            return Err(Error::Config(
                "Docs API publishing is unavailable on this connection - no Docs API key is \
                 configured."
                    .into(),
            ));
        }
        let basic = base64_of(&format!("{}:X", self.credentials.docs_api_key));
        let url = format!(
            "{}{path}",
            self.credentials.docs_api_base.trim_end_matches('/')
        );
        let method_upper = method.to_ascii_uppercase();
        let m: reqwest::Method = method_upper
            .parse()
            .map_err(|_| Error::Other(format!("invalid HTTP method {method}").into()))?;
        let mut req = self
            .client
            .request(m, url)
            .header("Authorization", format!("Basic {basic}"));
        if let Some(payload) = body {
            req = req
                .header("Content-Type", "application/json")
                .body(serde_json::to_string(&payload).unwrap_or_default());
        }
        docs_request_json(
            req,
            &method_upper,
            path,
            "The Help Scout Docs API is unreachable. Nothing was published; the draft stays in the review queue.",
            "The Docs API returned an unexpected response format. Nothing is treated as published without a valid confirmation.",
        )
        .await
    }

    pub(super) fn doc_article_from_value(remote_id: String, article: &Value) -> HsDocArticle {
        HsDocArticle {
            remote_id,
            collection_id: json_string(article, "collectionId"),
            category_id: doc_category_id(article),
            number: article["number"].as_i64(),
            slug: json_str(article, "slug"),
            name: json_string(article, "name"),
            status: json_str(article, "status"),
            text: json_str(article, "text"),
            views: article["viewCount"].as_i64(),
            created_at: doc_timestamp(article, "createdAt", "createdDate"),
            updated_at: doc_timestamp(article, "updatedAt", "modifiedDate"),
        }
    }

    async fn access_token(&self) -> Result<String> {
        let row = {
            let conn = self.conn_lock();
            ensure_account_row(&conn);
            token_row(&conn)
        };
        if let Some(row) = &row
            && row.revoked
        {
            return Err(HsApiError {
                status_code: 401,
                message: "The Help Scout connection was revoked".into(),
                friendly: friendly_error(401, "", "GET"),
                retryable: false,
            }
            .into());
        }
        let token = row
            .as_ref()
            .and_then(|r| r.access_token.clone())
            .unwrap_or_default();
        if !token.is_empty()
            && row
                .as_ref()
                .is_some_and(|r| !token_expires_soon(r.expires_at.as_deref()))
        {
            return Ok(token);
        }
        self.renew_access_token(None).await
    }

    async fn renew_access_token(&self, rejected: Option<&str>) -> Result<String> {
        let _renewal = self.token_renewal.lock().await;
        let row = {
            let conn = self.conn_lock();
            ensure_account_row(&conn);
            token_row(&conn)
        };
        if let Some(row) = &row
            && row.revoked
        {
            return Err(HsApiError {
                status_code: 401,
                message: "The Help Scout connection was revoked".into(),
                friendly: friendly_error(401, "", "GET"),
                retryable: false,
            }
            .into());
        }
        let current = row
            .as_ref()
            .and_then(|r| r.access_token.clone())
            .unwrap_or_default();
        let usable = !current.is_empty() && rejected.is_none_or(|bad| current != bad);
        if usable
            && row
                .as_ref()
                .is_some_and(|r| !token_expires_soon(r.expires_at.as_deref()))
        {
            return Ok(current);
        }
        if let Some(refresh) = row.as_ref().and_then(|r| r.refresh_token.as_ref()) {
            match self.refresh_tokens(refresh).await {
                Ok(token) => return Ok(token),
                Err(e) => tracing::warn!(
                    operation = "helpscout_token",
                    error = %e,
                    "Refresh-token renewal failed; trying the stored client credentials"
                ),
            }
        }
        if let Ok(token) = self.client_credentials_login_if_configured().await {
            return Ok(token);
        }
        if usable {
            return Ok(current);
        }
        Err(no_token_error().into())
    }

    async fn client_credentials_login_if_configured(&self) -> Result<String> {
        if !self.credentials.is_configured() {
            return Err(crate::error::Error::Config(
                "No Help Scout credentials are configured".into(),
            ));
        }
        match self.client_credentials_login().await {
            Ok(token) => {
                let conn = self.conn_lock();
                crate::log_failure(
                    crate::audit::log_event(
                        &conn,
                        "info",
                        "helpscout",
                        "Signed in to Help Scout with the stored client credentials",
                        None,
                        None,
                    ),
                    "write the audit event",
                );
                Ok(token)
            }
            Err(e) => {
                let conn = self.conn_lock();
                crate::log_failure(
                    crate::audit::log_event(
                        &conn,
                        "error",
                        "helpscout",
                        "Signing in with the stored credentials failed (check the Client ID/Secret)",
                        None,
                        Some(&serde_json::json!({ "detail": e.to_string() })),
                    ),
                    "write the audit event",
                );
                Err(e)
            }
        }
    }

    pub(crate) async fn token_request(
        &self,
        form: &[(&str, &str)],
    ) -> std::result::Result<Value, HsApiError> {
        let mut form_data: Vec<(&str, &str)> = form.to_vec();
        form_data.push(("client_id", &self.credentials.client_id));
        form_data.push(("client_secret", &self.credentials.client_secret));
        let res = self
            .client
            .post(format!("{}/v2/oauth2/token", self.api_base))
            .timeout(Duration::from_secs(20))
            .form(&form_data)
            .send()
            .await
            .map_err(|e| HsApiError {
                status_code: 0,
                message: format!("OAuth token request failed: {}", e.without_url()),
                friendly: "Help Scout rejected the login credentials. Check your Client ID/Secret in Settings, then try connecting again.".into(),
                retryable: false,
            })?;
        let status = res.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(HsApiError {
                status_code: status,
                message: format!("OAuth token request failed ({status})"),
                friendly: "Help Scout rejected the login credentials. Check your Client ID/Secret in Settings, then try connecting again.".into(),
                retryable: false,
            });
        }
        res.json::<Value>()
            .await
            .map_err(|e| HsApiError {
                status_code: 0,
                message: format!("invalid token response: {e}"),
                friendly: "Help Scout returned an unexpected response format. The raw response was preserved for diagnostics.".into(),
                retryable: false,
            })
    }

    pub(crate) fn save_tokens(
        &self,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_in: Option<i64>,
        scope: Option<&str>,
    ) -> Result<()> {
        let expires_at =
            crate::timefmt::seconds_after(jiff::Timestamp::now(), expires_in.unwrap_or(172_800));
        let expires_iso = crate::timefmt::rfc3339(expires_at);
        let conn = self.conn_lock();
        ensure_account_row(&conn);
        crate::settings::set_secret(&conn, SECRET_OAUTH_ACCESS, access_token.as_bytes())?;
        match refresh_token.filter(|r| !r.is_empty()) {
            Some(refresh) => {
                crate::settings::set_secret(&conn, SECRET_OAUTH_REFRESH, refresh.as_bytes())?;
            }
            None => {
                crate::settings::delete_secret(&conn, SECRET_OAUTH_REFRESH)?;
            }
        }
        conn.execute(
            "INSERT INTO oauth_tokens (id, account, access_token, refresh_token, token_type, expires_at, obtained_at, scope, revoked)
             VALUES (1, 'default', '', NULL, 'bearer', ?1, datetime('now'), ?2, 0)
             ON CONFLICT(account) DO UPDATE SET access_token = '',
               refresh_token = NULL,
               expires_at = excluded.expires_at, obtained_at = datetime('now'),
               scope = excluded.scope, revoked = 0",
            rusqlite::params![expires_iso, scope],
        )?;
        Ok(())
    }

    pub(crate) async fn refresh_tokens(&self, refresh_token: &str) -> Result<String> {
        let v = self
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ])
            .await
            .map_err(Error::from)?;
        let access = json_string(&v, "access_token");
        let refresh = json_str(&v, "refresh_token");
        let expires = v["expires_in"].as_i64();
        let scope = json_str(&v, "scope");
        self.save_tokens(&access, refresh.as_deref(), expires, scope.as_deref())?;
        Ok(access)
    }

    pub async fn client_credentials_login(&self) -> Result<String> {
        let v = self
            .token_request(&[("grant_type", "client_credentials")])
            .await
            .map_err(Error::from)?;
        let access = json_string(&v, "access_token");
        let expires = v["expires_in"].as_i64();
        let scope = json_str(&v, "scope");
        self.save_tokens(&access, None, expires, scope.as_deref())?;
        Ok(access)
    }

    pub(crate) async fn exchange_code(&self, code: &str) -> Result<String> {
        let v = self
            .token_request(&[("grant_type", "authorization_code"), ("code", code)])
            .await
            .map_err(Error::from)?;
        let access = json_string(&v, "access_token");
        let refresh = json_str(&v, "refresh_token");
        let expires = v["expires_in"].as_i64();
        let scope = json_str(&v, "scope");
        self.save_tokens(&access, refresh.as_deref(), expires, scope.as_deref())?;
        Ok(access)
    }

    #[cfg(test)]
    pub fn oauth_status(&self) -> Value {
        let conn = self.conn_lock();
        ensure_account_row(&conn);
        let row = token_row(&conn);
        let authenticated = row.as_ref().is_some_and(|r| {
            !r.revoked && r.access_token.as_deref().is_some_and(|t| !t.is_empty())
        });
        json!({
            "configured": self.credentials.is_configured(),
            "authenticated": authenticated,
            "expiresAt": row.as_ref().and_then(|r| r.expires_at.clone()),
        })
    }

    pub async fn request(&self, path: &str, method: &str, body: Option<Value>) -> Result<Value> {
        let priority = if method != "GET" {
            PRIORITY_INTERACTIVE
        } else {
            PRIORITY_SYNC
        };
        self.request_pri(path, method, body, priority).await
    }

    pub(crate) async fn request_pri(
        &self,
        path: &str,
        method: &str,
        body: Option<Value>,
        priority: u8,
    ) -> Result<Value> {
        let is_write = method != "GET";
        let path = path.to_string();
        let method = method.to_string();
        let fut = self.request_inner(&path, &method, body, 3);
        self.queue.enqueue(priority, is_write, fut).await
    }

    pub(super) async fn request_inner(
        &self,
        path: &str,
        method: &str,
        body: Option<Value>,
        retries_left: u32,
    ) -> Result<Value> {
        let idempotent = !method.eq_ignore_ascii_case("POST");
        if self.api_base.is_empty() {
            return Err(Error::Config(
                "Help Scout has no API base URL (set HELPSCOUT_API_BASE)".into(),
            ));
        }
        let token = self.access_token().await?;
        let url = format!("{}{path}", self.api_base);
        let m: reqwest::Method = method
            .parse()
            .map_err(|_| Error::Other(format!("invalid HTTP method {method}").into()))?;
        let mut req = self
            .client
            .request(m, &url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/json");
        if let Some(b) = &body {
            req = req.json(b);
        }

        let res = req.send().await;

        let res = match res {
            Ok(r) => r,
            Err(e) => {
                let never_delivered = e.is_connect();
                let msg = e.without_url().to_string();
                if retries_left > 0 && (never_delivered || idempotent) {
                    tokio::time::sleep(Duration::from_millis(1_500)).await;
                    return Box::pin(self.request_inner(path, method, body, retries_left - 1))
                        .await;
                }
                return Err(HsApiError {
                    status_code: 0,
                    message: format!("Network error contacting Help Scout: {msg}"),
                    friendly: if idempotent {
                        "Help Scout is unreachable. Local data remains fully browsable - you are in offline mode for remote actions.".into()
                    } else {
                        "Delivery could not be confirmed - the request was NOT re-sent automatically to avoid duplicates. Check the conversation on the platform before retrying.".into()
                    },
                    retryable: never_delivered || idempotent,
                }
                .into());
            }
        };

        let status = res.status().as_u16();
        let limit = res
            .headers()
            .get("x-ratelimit-limit-minute")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<i64>().ok());
        let remaining = res
            .headers()
            .get("x-ratelimit-remaining-minute")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<i64>().ok());
        let retry_after_hdr = res
            .headers()
            .get("x-ratelimit-retry-after")
            .or_else(|| res.headers().get("retry-after"))
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<i64>().ok());
        self.limiter
            .record_response(limit, remaining, retry_after_hdr, method != "GET");

        if status == 301 {
            let location = res
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let new_id = location
                .split("conversations/")
                .nth(1)
                .and_then(|s| s.split(&['/', '?'][..]).next())
                .map(|s| s.to_string())
                .unwrap_or_else(|| "another conversation".into());
            return Err(HsApiError {
                status_code: 301,
                message: format!("Conversation merged into {new_id}"),
                friendly: "This conversation was merged into another conversation in Help Scout. Open the target conversation instead.".into(),
                retryable: false,
            }
            .into());
        }

        if status == 401 && retries_left > 0 && self.renew_access_token(Some(&token)).await.is_ok()
        {
            return Box::pin(self.request_inner(path, method, body, retries_left - 1)).await;
        }

        if status == 429 {
            let retry_after = retry_after_hdr.filter(|s| *s > 0).unwrap_or(30).min(300);
            self.limiter.record_error_429(Some(retry_after));
            if retries_left > 0 {
                tokio::time::sleep(
                    Duration::from_secs(retry_after as u64) + Duration::from_millis(250),
                )
                .await;
                return Box::pin(self.request_inner(path, method, body, retries_left - 1)).await;
            }
        }

        if is_retryable(status) && retries_left > 0 && status != 429 && idempotent {
            tokio::time::sleep(Duration::from_secs(2)).await;
            return Box::pin(self.request_inner(path, method, body, retries_left - 1)).await;
        }

        if (200..300).contains(&status) {
            let resource_id = res
                .headers()
                .get("resource-id")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<i64>().ok());
            let text = read_body(res, idempotent).await?;
            if text.is_empty() {
                return Ok(match resource_id {
                    Some(id) => json!({ "resourceId": id }),
                    None => Value::Null,
                });
            }
            return serde_json::from_str::<Value>(&text)
                .map(|mut v| {
                    if let Some(id) = resource_id
                        && let Some(obj) = v.as_object_mut()
                    {
                        obj.insert("resourceId".into(), json!(id));
                    }
                    v
                })
                .map_err(|_| {
                    HsApiError {
                        status_code: status,
                        message: "Invalid JSON from Help Scout".into(),
                        friendly: "Help Scout returned an unexpected response format. The raw response was preserved for diagnostics.".into(),
                        retryable: false,
                    }
                    .into()
                });
        }

        let body_text = read_body(res, false).await.unwrap_or_default();
        let detail: String = cap_chars(&body_text, 4_000);
        Err(HsApiError {
            status_code: status,
            message: format!("Help Scout {method} {path} -> {status}: {detail}"),
            friendly: friendly_error(status, &body_text, method),
            retryable: is_retryable(status)
                && (status == 429 || idempotent)
                && !matches!(status, 400 | 401 | 403 | 404 | 409 | 412 | 413 | 415 | 423),
        }
        .into())
    }

    pub(super) fn map_user(v: &Value) -> HsUser {
        HsUser {
            remote_id: v["id"].as_i64().unwrap_or(0),
            first_name: json_str(v, "firstName"),
            last_name: json_str(v, "lastName"),
            email: json_str(v, "email"),
            role: json_str(v, "role"),
            user_type: v["type"].as_str().unwrap_or("user").to_string(),
            timezone: json_str(v, "timezone"),
            photo_url: json_str(v, "photoUrl"),
            initials: json_str(v, "initials"),
            mention: json_str(v, "mention"),
            job_title: json_str(v, "jobTitle"),
            phone: json_str(v, "phone"),
            alternate_emails: v["alternateEmails"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            created_at: json_str(v, "createdAt"),
            updated_at: json_str(v, "updatedAt"),
        }
    }

    pub(super) fn map_mailbox(v: &Value) -> HsMailbox {
        HsMailbox {
            remote_id: v["id"].as_i64().unwrap_or(0),
            name: json_string(v, "name"),
            slug: json_str(v, "slug"),
            email: json_str(v, "email"),
            created_at: json_str(v, "createdAt"),
            updated_at: json_str(v, "updatedAt"),
        }
    }

    pub(super) fn map_folder(v: &Value, mailbox_id: i64) -> HsFolder {
        HsFolder {
            remote_id: v["id"].as_i64().unwrap_or(0),
            mailbox_id,
            name: json_string(v, "name"),
            kind: json_string(v, "type"),
            user_id: v["userId"].as_i64(),
            total_count: v["totalCount"].as_i64().unwrap_or(0),
            active_count: v["activeCount"].as_i64().unwrap_or(0),
        }
    }

    pub(super) fn map_field(v: &Value, mailbox_id: i64) -> HsField {
        HsField {
            remote_id: v["id"].as_i64().unwrap_or(0),
            mailbox_id,
            name: json_string(v, "name"),
            kind: json_string(v, "type"),
            system_type: json_str(v, "systemType"),
            required: v["required"].as_bool().unwrap_or(false),
            sort_order: v["order"].as_i64().unwrap_or(0),
            options: v["options"]
                .as_array()
                .or_else(|| v["_embedded"]["fieldOptions"].as_array())
                .map(|opts| {
                    opts.iter()
                        .map(|o| HsFieldOption {
                            id: o["id"].as_i64().unwrap_or(0),
                            order: o["order"].as_i64().unwrap_or(0),
                            label: json_string(o, "label"),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    pub(super) fn map_tag(v: &Value) -> HsTag {
        HsTag {
            remote_id: v["id"].as_i64().unwrap_or(0),
            name: {
                let name = json_string(v, "name");
                if name.is_empty() {
                    json_string(v, "tag")
                } else {
                    name
                }
            },
            slug: json_str(v, "slug"),
            color: json_str(v, "color"),
            ticket_count: v["ticketCount"].as_i64(),
            created_at: json_str(v, "createdAt"),
            updated_at: json_str(v, "updatedAt"),
        }
    }
}
