use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::time::Duration;

use rusqlite::Connection;

use crate::db::DbHandle;
use crate::error::Result;
use crate::helpscout_real::HsCredentials;
use crate::provider_handle::ProviderHandle;
use crate::webhook_handler::{self, WebhookProcessResult};

static REQUESTED_PORT: AtomicU16 = AtomicU16::new(0);
static BOUND_PORT: AtomicU16 = AtomicU16::new(0);

const RETRY_INTERVAL: Duration = Duration::from_secs(2);
const RETRY_TICK: Duration = Duration::from_millis(50);

#[must_use]
pub fn bound_port() -> Option<u16> {
    known_port(BOUND_PORT.load(Ordering::SeqCst))
}

#[must_use]
pub fn requested_port() -> Option<u16> {
    known_port(REQUESTED_PORT.load(Ordering::SeqCst))
}

pub fn record_listener_ports(requested: u16, bound: u16) {
    REQUESTED_PORT.store(requested, Ordering::SeqCst);
    BOUND_PORT.store(bound, Ordering::SeqCst);
}

fn known_port(port: u16) -> Option<u16> {
    (port != 0).then_some(port)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackRoute {
    Serving { port: u16 },
    ListenerDown { retrying_port: Option<u16> },
    WrongPort { redirect_port: u16, bound_port: u16 },
}

#[must_use]
pub fn callback_route(
    redirect_uri: &str,
    bound: Option<u16>,
    retrying_port: Option<u16>,
) -> CallbackRoute {
    let Some(bound_port) = bound else {
        return CallbackRoute::ListenerDown { retrying_port };
    };
    match port_from_redirect_uri(redirect_uri) {
        Some(redirect_port) if redirect_port != bound_port => CallbackRoute::WrongPort {
            redirect_port,
            bound_port,
        },
        _ => CallbackRoute::Serving { port: bound_port },
    }
}

pub struct LoopbackListener {
    server: Arc<std::sync::Mutex<Option<LoopbackServer>>>,
    stop: Arc<AtomicBool>,
    retry: Option<std::thread::JoinHandle<()>>,
}

impl LoopbackListener {
    pub fn start(db: DbHandle, handle: Arc<ProviderHandle>, requested: u16) -> Self {
        let mut listener = Self {
            server: Arc::new(std::sync::Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            retry: None,
        };
        match LoopbackServer::start(db.clone(), Arc::clone(&handle), requested) {
            Ok(bound) => publish(&listener.server, requested, bound),
            Err(error) if requested > 0 => {
                record_listener_ports(requested, 0);
                tracing::error!(
                    port = requested,
                    error = %error,
                    "loopback listener could not bind its configured port (another program \
                     is using it): webhook ingress and the OAuth callback stay unavailable \
                     and SupportOS+ keeps retrying that port"
                );
                listener.retry = spawn_retry(
                    db,
                    handle,
                    requested,
                    Arc::clone(&listener.server),
                    Arc::clone(&listener.stop),
                );
                if listener.retry.is_none() {
                    record_listener_ports(0, 0);
                }
            }
            Err(error) => {
                record_listener_ports(0, 0);
                tracing::error!(error = %error, "loopback listener could not be started");
            }
        }
        listener
    }

    #[must_use]
    pub fn port(&self) -> Option<u16> {
        self.server
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(LoopbackServer::port)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(retry) = self.retry.take() {
            let _ = retry.join();
        }
        drop(
            self.server
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take(),
        );
    }
}

impl Drop for LoopbackListener {
    fn drop(&mut self) {
        self.stop();
    }
}

fn publish(
    server: &std::sync::Mutex<Option<LoopbackServer>>,
    requested: u16,
    bound: LoopbackServer,
) {
    record_listener_ports(requested, bound.port());
    tracing::info!(
        port = bound.port(),
        base_url = bound.base_url(),
        "loopback listener ready (POST /webhook, GET /oauth/callback)"
    );
    *server
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(bound);
}

fn spawn_retry(
    db: DbHandle,
    handle: Arc<ProviderHandle>,
    requested: u16,
    server: Arc<std::sync::Mutex<Option<LoopbackServer>>>,
    stop: Arc<AtomicBool>,
) -> Option<std::thread::JoinHandle<()>> {
    let spawned = std::thread::Builder::new()
        .name("spp-loopback-retry".to_string())
        .spawn(move || {
            let mut next_attempt = std::time::Instant::now();
            while !stop.load(Ordering::SeqCst) {
                if std::time::Instant::now() >= next_attempt {
                    match LoopbackServer::start(db.clone(), Arc::clone(&handle), requested) {
                        Ok(bound) => {
                            publish(&server, requested, bound);
                            return;
                        }
                        Err(_) => next_attempt = std::time::Instant::now() + RETRY_INTERVAL,
                    }
                }
                std::thread::sleep(RETRY_TICK);
            }
        });
    match spawned {
        Ok(thread) => Some(thread),
        Err(error) => {
            tracing::error!(
                error = %error,
                "loopback listener retry thread could not be started: restart SupportOS+ \
                 once the configured port is free"
            );
            None
        }
    }
}

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_HEADERS: usize = 64;
const MAX_CONNECTIONS: usize = 32;
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECTION_DEADLINE: Duration = Duration::from_secs(30);
const GATE_LOG_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct ListenerGates {
    active: Arc<AtomicUsize>,
    last_overload_log: std::sync::Mutex<Option<std::time::Instant>>,
    last_no_secret_audit: std::sync::Mutex<Option<std::time::Instant>>,
}

impl ListenerGates {
    fn admit(&self) -> Option<ConnectionPermit> {
        self.active
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_CONNECTIONS).then_some(n + 1)
            })
            .ok()
            .map(|_| ConnectionPermit(Arc::clone(&self.active)))
    }

    fn note_overload(&self) {
        if Self::first_in_window(&self.last_overload_log) {
            tracing::warn!(
                cap = MAX_CONNECTIONS,
                "loopback: connection cap reached; dropping the excess connection"
            );
        }
    }

    fn note_no_secret(&self) -> bool {
        Self::first_in_window(&self.last_no_secret_audit)
    }

    fn first_in_window(slot: &std::sync::Mutex<Option<std::time::Instant>>) -> bool {
        let mut last = slot.lock().unwrap_or_else(|p| p.into_inner());
        let now = std::time::Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < GATE_LOG_INTERVAL) {
            return false;
        }
        *last = Some(now);
        true
    }
}

struct ConnectionPermit(Arc<AtomicUsize>);

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    fn json(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: "application/json",
            body: body.into_bytes(),
        }
    }

    fn html(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: "text/html; charset=utf-8",
            body: body.into_bytes(),
        }
    }

    fn text(status: u16, reason: &'static str, body: &str) -> Self {
        Self {
            status,
            reason,
            content_type: "text/plain; charset=utf-8",
            body: body.as_bytes().to_vec(),
        }
    }

    fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.body.len() + 128);
        let reason = if self.reason.is_empty() {
            "OK"
        } else {
            self.reason
        };
        out.extend_from_slice(format!("HTTP/1.1 {} {}\r\n", self.status, reason).as_bytes());
        out.extend_from_slice(format!("Content-Type: {}\r\n", self.content_type).as_bytes());
        out.extend_from_slice(format!("Content-Length: {}\r\n", self.body.len()).as_bytes());
        out.extend_from_slice(b"Connection: close\r\n\r\n");
        out.extend_from_slice(&self.body);
        out
    }
}

pub(crate) struct LoopbackCtx {
    pub db: DbHandle,
    pub port: u16,
    pub oauth: Option<Arc<dyn OAuthCompletion>>,
    pub gates: ListenerGates,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConnectedIdentity {
    pub name: String,
    pub email: Option<String>,
    pub remote_id: i64,
}

pub(crate) trait OAuthCompletion: Send + Sync {
    fn complete(&self, code: &str) -> std::result::Result<ConnectedIdentity, String>;
}

struct RealOAuthCompletion {
    handle: Arc<ProviderHandle>,
}

impl OAuthCompletion for RealOAuthCompletion {
    fn complete(&self, code: &str) -> std::result::Result<ConnectedIdentity, String> {
        let Some(provider) = self.handle.real() else {
            return Err(
                "the authorization code cannot be exchanged: no Help Scout connection is \
                 active in this session. Save your client credentials in Settings first \
                 (they activate immediately, no restart needed)."
                    .to_string(),
            );
        };
        let code = code.to_string();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("failed to build a runtime for the code exchange: {e}"))?
            .block_on(async {
                use crate::helpscout::HelpScoutProvider;
                provider
                    .exchange_code(&code)
                    .await
                    .map_err(|e| format!("exchanging the authorization code failed: {e}"))?;
                let me = provider
                    .get_me()
                    .await
                    .map_err(|e| format!("fetching the connected user failed: {e}"))?;
                Ok(ConnectedIdentity {
                    name: format!(
                        "{} {}",
                        me.first_name.unwrap_or_default(),
                        me.last_name.unwrap_or_default()
                    )
                    .trim()
                    .to_string(),
                    email: me.email,
                    remote_id: me.remote_id,
                })
            })
    }
}

pub fn begin_oauth(
    db: &DbHandle,
    credentials: &HsCredentials,
    redirect_uri: &str,
) -> Result<String> {
    crate::log_failure(
        db.with_write(|conn| crate::oauth_state::sweep_states(conn)),
        "run the write transaction",
    );
    let state = db.with_write(|conn| crate::oauth_state::issue_state(conn, redirect_uri, None))?;
    Ok(credentials.authorize_url(&state))
}

#[must_use]
pub fn port_from_redirect_uri(redirect_uri: &str) -> Option<u16> {
    let url = url::Url::parse(redirect_uri).ok()?;
    match url.host_str()? {
        "localhost" | "127.0.0.1" => url.port(),
        _ => None,
    }
}

#[must_use]
pub fn listener_answers(port: u16) -> bool {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    if stream
        .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut buf = [0u8; 512];
    let Ok(n) = stream.read(&mut buf) else {
        return false;
    };
    String::from_utf8_lossy(&buf[..n]).contains("supportos-loopback")
}

fn host_is_loopback(req: &Request) -> bool {
    let Some(host) = req.header("host") else {
        return true;
    };
    let host = host.trim();
    let name = if host.starts_with('[') {
        match host.split_once(']') {
            Some((h, _)) => h.trim_matches('['),
            None => host,
        }
    } else {
        match host.rsplit_once(':') {
            Some((h, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
            _ => host,
        }
    };
    name.eq_ignore_ascii_case("localhost")
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

pub(crate) fn handle_request(req: &Request, ctx: &LoopbackCtx) -> Response {
    if req.path != "/webhook" && !host_is_loopback(req) {
        return Response::text(403, "Forbidden", "forbidden host\n");
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/webhook") => handle_webhook(req, ctx),
        ("GET", "/oauth/callback") => handle_callback(req, ctx),
        ("GET", "/healthz") => {
            Response::json(200, "OK", "{\"ok\":true,\"service\":\"supportos-loopback\"}".into())
        }
        ("GET", "/") => Response::json(
            200,
            "OK",
            "{\"service\":\"supportos-loopback\",\"routes\":[\"POST /webhook\",\"GET /oauth/callback\"]}"
                .into(),
        ),
        (method, path) => {
            if matches!(path, "/webhook" | "/oauth/callback") {
                Response::text(405, "Method Not Allowed", "method not allowed for this route\n")
            } else {
                let _ = method;
                Response::text(404, "Not Found", "not found\n")
            }
        }
    }
}

fn handle_webhook(req: &Request, ctx: &LoopbackCtx) -> Response {
    let secret = std::env::var("HELPSCOUT_WEBHOOK_SECRET")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            ctx.db.with_read(|conn| {
                match crate::settings::get_secret(conn, "webhook_secret") {
                    Ok(bytes) => bytes
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_default(),
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            "webhook secret envelope unreadable; deliveries will be rejected until it is repaired"
                        );
                        String::new()
                    }
                }
            })
        });

    let signature = req.header("x-helpscout-signature");
    let event_type = req.header("x-helpscout-event").unwrap_or("unknown");

    let result = ctx.db.with_write(|conn| {
        webhook_handler::process_webhook(conn, secret.as_bytes(), &req.body, signature, event_type)
    });

    if let WebhookProcessResult::SecretNotConfigured = result
        && ctx.gates.note_no_secret()
    {
        crate::log_failure(
            ctx.db.with_write(|conn| {
                crate::audit::log_event(
                    conn,
                    "warn",
                    "webhook",
                    "A webhook delivery was rejected: no webhook secret is configured",
                    None,
                    None,
                )
            }),
            "run the write transaction",
        );
    }

    match result {
        WebhookProcessResult::Accepted { .. } => {
            Response::json(200, "OK", "{\"received\":true}".into())
        }
        WebhookProcessResult::Duplicate { .. } => {
            Response::json(200, "OK", "{\"received\":true,\"duplicate\":true}".into())
        }
        WebhookProcessResult::SignatureInvalid => Response::json(
            401,
            "Unauthorized",
            "{\"error\":\"Invalid webhook signature\"}".into(),
        ),
        WebhookProcessResult::SecretNotConfigured => Response::json(
            403,
            "Forbidden",
            "{\"error\":\"Webhook secret not configured\",\"message\":\"Unsigned webhook events \
             are rejected because no webhook secret is configured. Set a secret in settings or \
             via HELPSCOUT_WEBHOOK_SECRET.\"}"
                .into(),
        ),
        WebhookProcessResult::BadRequest => Response::json(
            400,
            "Bad Request",
            "{\"statusCode\":400,\"error\":\"Bad Request\",\"message\":\"Request body is not \
             valid JSON.\"}"
                .into(),
        ),
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const PAGE_STYLE: &str = "body{font-family:system-ui,sans-serif;max-width:36rem;margin:4rem \
                          auto;padding:0 1rem;color:#1f2933}h1{font-size:1.2rem}p{line-height:1.5;\
                          color:#52606d}";

fn page(title: &str, body_inner: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title>\
         <style>{PAGE_STYLE}</style></head><body>{body_inner}</body></html>"
    )
}

fn fail_page(message: &str) -> Response {
    Response::html(
        400,
        "Bad Request",
        page(
            "SupportOS - connection not completed",
            &format!(
                "<h1>Help Scout connection not completed</h1><p>{message}</p>\
                 <p>Return to SupportOS Settings and try again, or use \"Connect with Client \
                 Credentials\".</p>"
            ),
        ),
    )
}

fn handle_callback(req: &Request, ctx: &LoopbackCtx) -> Response {
    let query: Vec<(String, String)> = url::form_urlencoded::parse(req.query.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let q = |key: &str| {
        query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };

    if let Some(err) = q("error") {
        let detail = q("error_description")
            .map(|d| format!(" - {d}"))
            .unwrap_or_default();
        return fail_page(&format!(
            "Help Scout returned an error: {}{}",
            escape_html(err),
            escape_html(&detail)
        ));
    }

    let Some(oauth) = &ctx.oauth else {
        return fail_page(
            "No Help Scout connection is active in this session. Save your \
             credentials in Settings and (re)start SupportOS+, then connect \
             from the Settings page.",
        );
    };
    let (Some(code), Some(state_param)) = (q("code"), q("state")) else {
        return fail_page("The callback is missing its authorization code or state parameter.");
    };

    let state_ok = ctx
        .db
        .with_write(|conn| crate::oauth_state::consume_state(conn, state_param))
        .is_ok();
    if !state_ok {
        return fail_page(
            "The state parameter did not match the authorization request (it may have expired \
             or been reused). For safety the code was not exchanged.",
        );
    }

    let redirect_ok =
        ctx.db.with_read(
            |conn| match crate::oauth_state::redirect_uri_for(conn, state_param) {
                Ok(Some(recorded)) => {
                    let expected = port_from_redirect_uri(&recorded);
                    expected.is_none_or(|expected| expected == ctx.port)
                }
                _ => false,
            },
        );
    if !redirect_ok {
        return fail_page(
            "The authorization response arrived on a different listener than the one \
             the request was issued for (redirect URI mismatch). For safety the code \
             was not exchanged — restart the connect flow from Settings.",
        );
    }

    match oauth.complete(code) {
        Ok(identity) => {
            ctx.db.with_write(|conn| {
                store_me_remote_id(conn, identity.remote_id);
                crate::log_failure(
                    crate::jobs::audit(
                        conn,
                        "user",
                        "helpscout_connected",
                        None,
                        None,
                        None,
                        Some("GET /oauth/callback (code exchange)"),
                        None,
                        false,
                    ),
                    "write the audit entry",
                );
                crate::log_failure(
                    crate::audit::log_event(
                        conn,
                        "info",
                        "helpscout",
                        &format!(
                            "Connected to Help Scout as {} (OAuth authorization code)",
                            identity.name
                        ),
                        None,
                        None,
                    ),
                    "write the audit event",
                );
            });
            let email_part = identity
                .email
                .as_deref()
                .filter(|e| !e.is_empty())
                .map(|e| format!(" ({})", escape_html(e)))
                .unwrap_or_default();
            Response::html(
                200,
                "OK",
                page(
                    "SupportOS - connected",
                    &format!(
                        "<h1>Connected to Help Scout</h1><p>Connected as {}{}.</p>\
                         <p>You can close this tab and return to SupportOS. Reload the Settings \
                         page to see the connection status.</p>",
                        escape_html(&identity.name),
                        email_part
                    ),
                ),
            )
        }
        Err(e) => {
            crate::log_failure(
                ctx.db.with_write(|conn| {
                    crate::audit::log_event(
                        conn,
                        "error",
                        "helpscout",
                        "The OAuth connection failed at the code exchange",
                        None,
                        Some(&serde_json::json!({ "detail": e.clone() })),
                    )
                }),
                "run the write transaction",
            );
            fail_page(&escape_html(&e))
        }
    }
}

fn store_me_remote_id(conn: &Connection, remote_id: i64) {
    crate::log_failure(
        conn.execute(
            "INSERT INTO application_settings (key, value, updated_at)
        VALUES ('me_remote_id', ?1, datetime('now'))
        ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            rusqlite::params![serde_json::to_string(&remote_id).unwrap_or_default()],
        ),
        "upsert application_settings",
    );
}

pub struct LoopbackServer {
    port: u16,
    shutdown: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LoopbackServer {
    pub fn start(db: DbHandle, handle: Arc<ProviderHandle>, port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let bound_port = listener.local_addr()?.port();
        let shutdown = Arc::new(AtomicBool::new(false));

        let ctx = Arc::new(LoopbackCtx {
            db,
            port: bound_port,
            oauth: Some(Arc::new(RealOAuthCompletion { handle }) as Arc<dyn OAuthCompletion>),
            gates: ListenerGates::default(),
        });

        let thread_shutdown = Arc::clone(&shutdown);
        let thread = std::thread::Builder::new()
            .name("spp-loopback".to_string())
            .spawn(move || serve(listener, ctx, thread_shutdown))?;

        Ok(Self {
            port: bound_port,
            shutdown,
            thread: Some(thread),
        })
    }

    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if self.port > 0 {
            let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(listener: TcpListener, ctx: Arc<LoopbackCtx>, shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _addr)) => {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let conn_ctx = Arc::clone(&ctx);
                let Some(permit) = conn_ctx.gates.admit() else {
                    conn_ctx.gates.note_overload();
                    continue;
                };
                let spawned = std::thread::Builder::new()
                    .name("spp-loopback-conn".to_string())
                    .spawn(move || {
                        let _permit = permit;
                        handle_conn(stream, conn_ctx)
                    });
                if spawned.is_err() {
                    tracing::warn!(
                        "loopback: per-connection thread spawn failed; connection dropped"
                    );
                }
            }
            Err(e) => {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                tracing::warn!(error = %e, "loopback: accept failed");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn handle_conn(stream: TcpStream, ctx: Arc<LoopbackCtx>) {
    let mut stream = stream;
    let deadline = std::time::Instant::now() + CONNECTION_DEADLINE;
    if let Err(e) = handle_connection(&mut stream, &ctx, deadline) {
        tracing::debug!(error = %e, "loopback: connection ended with an IO error");
    }
}

fn handle_connection(
    stream: &mut TcpStream,
    ctx: &LoopbackCtx,
    deadline: std::time::Instant,
) -> std::io::Result<()> {
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
    let req = match read_request(stream, deadline)? {
        Some(req) => req,
        None => return Ok(()),
    };
    let response = handle_request(&req, ctx);
    stream.write_all(&response.serialize())?;
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}

fn time_left(deadline: std::time::Instant) -> std::io::Result<Duration> {
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    if left.is_zero() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "connection exceeded its total deadline",
        ));
    }
    Ok(left)
}

fn read_request(
    stream: &mut TcpStream,
    deadline: std::time::Instant,
) -> std::io::Result<Option<Request>> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "header block exceeds 16 KiB",
            ));
        }
        stream.set_read_timeout(Some(time_left(deadline)?.min(READ_TIMEOUT)))?;
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed mid-header",
            ));
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let header_block = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let (method, target, headers) = parse_request_head(&header_block)?;

    let content_length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "body exceeds 1 MiB",
        ));
    }

    let mut body = buf[header_end + 4..].to_vec();
    if body.len() > content_length {
        body.truncate(content_length);
    }
    while body.len() < content_length {
        stream.set_read_timeout(Some(time_left(deadline)?.min(READ_TIMEOUT)))?;
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed mid-body",
            ));
        }
        let need = content_length - body.len();
        body.extend_from_slice(&chunk[..n.min(need)]);
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };

    Ok(Some(Request {
        method,
        path,
        query,
        headers,
        body,
    }))
}

type RequestHead = (String, String, Vec<(String, String)>);

fn parse_request_head(header_block: &str) -> std::io::Result<RequestHead> {
    let mut lines = header_block.split("\r\n");
    let request_line = lines.next().unwrap_or_default().to_string();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();
    if method.is_empty() || target.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "malformed request line",
        ));
    }

    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if headers.len() >= MAX_HEADERS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "too many headers",
            ));
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    Ok((method, target, headers))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_db() -> DbHandle {
        let mut conn = Connection::open_in_memory().expect("in-memory connection");
        crate::bootstrap::apply_all(&mut conn).expect("migrations");
        DbHandle::new(conn)
    }

    fn install_master_key() -> std::sync::MutexGuard<'static, ()> {
        let key_guard = crate::settings::SECRETS_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let key_path =
            std::env::temp_dir().join(format!("spp-loopback-test-key-{}.key", std::process::id()));
        crate::settings::init_master_key(&key_path).expect("init master key");
        key_guard
    }

    fn request(method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Request {
        Request {
            method: method.to_string(),
            path: target.split('?').next().unwrap_or_default().to_string(),
            query: target
                .split_once('?')
                .map(|(_, q)| q.to_string())
                .unwrap_or_default(),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v.to_string()))
                .collect(),
            body: body.to_vec(),
        }
    }

    struct FakeOAuth {
        result: Option<ConnectedIdentity>,
    }

    impl OAuthCompletion for FakeOAuth {
        fn complete(&self, _code: &str) -> std::result::Result<ConnectedIdentity, String> {
            self.result
                .clone()
                .ok_or_else(|| "exchange failed".to_string())
        }
    }

    fn ctx(oauth: Option<FakeOAuth>) -> LoopbackCtx {
        LoopbackCtx {
            db: fixture_db(),
            port: 1,
            oauth: oauth.map(|f| Arc::new(f) as Arc<dyn OAuthCompletion>),
            gates: ListenerGates::default(),
        }
    }

    fn body_str(r: &Response) -> String {
        String::from_utf8_lossy(&r.body).into_owned()
    }

    #[test]
    fn unknown_paths_and_methods_are_rejected() {
        let c = ctx(None);
        let r = handle_request(&request("GET", "/inbox", &[], b""), &c);
        assert_eq!(r.status, 404);

        let r = handle_request(&request("GET", "/webhook", &[], b""), &c);
        assert_eq!(r.status, 405);

        let r = handle_request(&request("POST", "/oauth/callback", &[], b""), &c);
        assert_eq!(r.status, 405);
    }

    #[test]
    fn healthz_and_root_respond() {
        let c = ctx(None);
        let r = handle_request(&request("GET", "/healthz", &[], b""), &c);
        assert_eq!(r.status, 200);
        assert!(body_str(&r).contains("supportos-loopback"));

        let r = handle_request(&request("GET", "/", &[], b""), &c);
        assert_eq!(r.status, 200);
        assert!(body_str(&r).contains("/webhook"));
    }

    #[test]
    fn non_webhook_routes_refuse_a_foreign_host() {
        let c = ctx(None);
        for target in ["/", "/healthz", "/oauth/callback", "/inbox"] {
            let r = handle_request(
                &request("GET", target, &[("Host", "attacker.example:3000")], b""),
                &c,
            );
            assert_eq!(
                r.status, 403,
                "{target} must not answer a foreign Host header"
            );
        }
        for host in [
            "localhost:3000",
            "127.0.0.1:3000",
            "[::1]:3000",
            "LOCALHOST",
        ] {
            let r = handle_request(&request("GET", "/healthz", &[("Host", host)], b""), &c);
            assert_eq!(r.status, 200, "loopback Host {host} must be served");
        }
        let _key_guard = install_master_key();
        c.db.with_write(|conn| crate::settings::set_secret(conn, "webhook_secret", b"secret"))
            .expect("store webhook secret");
        let r = handle_request(
            &request(
                "POST",
                "/webhook",
                &[
                    ("Host", "relay.example.com"),
                    ("X-HelpScout-Signature", "AAAA"),
                ],
                br#"{"id":1}"#,
            ),
            &c,
        );
        assert_eq!(
            r.status, 401,
            "the webhook keeps relying on its signature, not on the Host header (a public \
             relay forwards it under its own hostname)"
        );
    }

    #[test]
    fn connection_budget_caps_concurrent_connections() {
        let gates = ListenerGates::default();
        let mut held = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            held.push(gates.admit().expect("a permit below the cap"));
        }
        assert!(
            gates.admit().is_none(),
            "the connection above the cap must be dropped"
        );
        drop(held.pop());
        assert!(gates.admit().is_some(), "a released permit is reusable");
    }

    #[test]
    fn no_secret_audit_is_written_once_per_window() {
        let gates = ListenerGates::default();
        assert!(gates.note_no_secret(), "the first rejection is audited");
        assert!(!gates.note_no_secret(), "the flood after it is not");
    }

    #[test]
    fn stalled_connection_is_cut_at_its_deadline() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let addr = listener.local_addr().expect("addr");
        let mut client = TcpStream::connect(addr).expect("connect");
        let (mut server, _) = listener.accept().expect("accept");
        client
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n")
            .expect("partial header");

        let started = std::time::Instant::now();
        let err = read_request(
            &mut server,
            std::time::Instant::now() + Duration::from_millis(300),
        )
        .expect_err("a stalled header must not be waited on past the deadline");
        assert!(
            matches!(
                err.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
            "{}",
            err.kind()
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the deadline must cut the read promptly"
        );

        let expired = read_request(&mut server, std::time::Instant::now())
            .expect_err("an expired deadline fails before reading");
        assert_eq!(expired.kind(), std::io::ErrorKind::TimedOut);
    }

    #[test]
    fn a_complete_request_still_reads_within_its_deadline() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let addr = listener.local_addr().expect("addr");
        let mut client = TcpStream::connect(addr).expect("connect");
        let (mut server, _) = listener.accept().expect("accept");
        client
            .write_all(
                b"POST /webhook HTTP/1.1\r\nHost: localhost\r\nContent-Length: 7\r\n\r\n{\"a\":1}",
            )
            .expect("request");

        let req = read_request(&mut server, std::time::Instant::now() + CONNECTION_DEADLINE)
            .expect("read")
            .expect("a request");
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/webhook");
        assert_eq!(req.body, b"{\"a\":1}");
    }

    #[test]
    fn webhook_maps_result_status_codes() {
        let c = ctx(None);
        let _key_guard = install_master_key();
        c.db.with_write(|conn| crate::settings::set_secret(conn, "webhook_secret", b"top-secret"))
            .expect("store webhook secret");
        let secret = b"top-secret";
        let body = br#"{"objectID":123}"#;
        let sig = crate::webhook::compute_signature(secret, body);

        let r = handle_request(
            &request(
                "POST",
                "/webhook",
                &[
                    ("X-HelpScout-Signature", &sig),
                    ("X-HelpScout-Event", "convo.created"),
                ],
                body,
            ),
            &c,
        );
        assert_eq!(r.status, 200);
        assert_eq!(body_str(&r), "{\"received\":true}");

        let r = handle_request(
            &request(
                "POST",
                "/webhook",
                &[
                    ("X-HelpScout-Signature", &sig),
                    ("X-HelpScout-Event", "convo.created"),
                ],
                body,
            ),
            &c,
        );
        assert_eq!(r.status, 200);
        assert!(body_str(&r).contains("\"duplicate\":true"));

        let count: i64 =
            c.db.with_read(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM jobs WHERE type = 'sync_conversation'",
                    [],
                    |row| row.get(0),
                )
            })
            .expect("jobs readable");
        assert_eq!(count, 1, "duplicate must not enqueue twice");
    }

    #[test]
    fn webhook_rejects_bad_signature_and_empty_secret() {
        let c = ctx(None);
        let _key_guard = install_master_key();
        c.db.with_write(|conn| crate::settings::set_secret(conn, "webhook_secret", b"secret"))
            .expect("store webhook secret");
        let r = handle_request(
            &request(
                "POST",
                "/webhook",
                &[
                    (
                        "X-HelpScout-Signature",
                        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
                    ),
                    ("X-HelpScout-Event", "convo.created"),
                ],
                br#"{"id":1}"#,
            ),
            &c,
        );
        assert_eq!(r.status, 401);

        let c = ctx(None);
        let r = handle_request(
            &request(
                "POST",
                "/webhook",
                &[("X-HelpScout-Event", "convo.created")],
                br#"{"id":1}"#,
            ),
            &c,
        );
        assert_eq!(r.status, 403);
    }

    #[test]
    fn webhook_rejects_non_json_bodies() {
        let c = ctx(None);
        let _key_guard = install_master_key();
        c.db.with_write(|conn| crate::settings::set_secret(conn, "webhook_secret", b"secret"))
            .expect("store webhook secret");
        let body = b"not-json";
        let sig = crate::webhook::compute_signature(b"secret", body);
        let r = handle_request(
            &request("POST", "/webhook", &[("X-HelpScout-Signature", &sig)], body),
            &c,
        );
        assert_eq!(r.status, 400);
    }

    #[test]
    fn callback_without_oauth_explains_the_real_state() {
        let c = ctx(None);
        let r = handle_request(
            &request("GET", "/oauth/callback?code=1&state=2", &[], b""),
            &c,
        );
        assert_eq!(
            r.status, 400,
            "failure pages answer 400, not 200 (audit §4)"
        );
        let body = body_str(&r);
        assert!(
            body.contains("No Help Scout connection is active"),
            "the page must describe the actual state: {body}"
        );
        assert!(!body.contains("Demo mode is active"));
    }

    #[test]
    fn callback_rejects_provider_error_param() {
        let c = ctx(None);
        let r = handle_request(
            &request(
                "GET",
                "/oauth/callback?error=access_denied&error_description=nope",
                &[],
                b"",
            ),
            &c,
        );
        assert_eq!(
            r.status, 400,
            "failure pages answer 400, not 200 (audit §4)"
        );
        assert!(body_str(&r).contains("access_denied"));
        assert!(body_str(&r).contains("nope"));
    }

    #[test]
    fn callback_rejects_missing_code_or_state() {
        let c = ctx(Some(FakeOAuth { result: None }));
        let r = handle_request(&request("GET", "/oauth/callback?code=1", &[], b""), &c);
        assert!(body_str(&r).contains("missing its authorization code"));

        let r = handle_request(&request("GET", "/oauth/callback?state=2", &[], b""), &c);
        assert!(body_str(&r).contains("missing its authorization code"));
    }

    #[test]
    fn callback_rejects_unknown_or_reused_state() {
        let c = ctx(Some(FakeOAuth {
            result: Some(ConnectedIdentity {
                name: "A B".into(),
                email: Some("a@b.c".into()),
                remote_id: 7,
            }),
        }));
        let r = handle_request(
            &request("GET", "/oauth/callback?code=1&state=deadbeef", &[], b""),
            &c,
        );
        assert!(body_str(&r).contains("did not match"));

        let state = c
            .db
            .with_write(|conn| crate::oauth_state::issue_state(conn, "http://127.0.0.1:1/", None))
            .expect("issue state");
        let target = format!("/oauth/callback?code=1&state={state}");
        let ok = handle_request(&request("GET", &target, &[], b""), &c);
        assert!(body_str(&ok).contains("Connected to Help Scout"));

        let replay = handle_request(&request("GET", &target, &[], b""), &c);
        assert!(
            body_str(&replay).contains("did not match"),
            "state must be single-use"
        );
    }

    #[test]
    fn callback_success_stores_me_remote_id_and_audits() {
        let c = ctx(Some(FakeOAuth {
            result: Some(ConnectedIdentity {
                name: "Kim Pearce".into(),
                email: Some("kim@example.com".into()),
                remote_id: 42,
            }),
        }));
        let state = c
            .db
            .with_write(|conn| crate::oauth_state::issue_state(conn, "http://127.0.0.1:1/", None))
            .expect("issue state");
        let target = format!("/oauth/callback?code=CODE&state={state}");
        let r = handle_request(&request("GET", &target, &[], b""), &c);
        assert!(body_str(&r).contains("Kim Pearce"));
        assert!(body_str(&r).contains("kim@example.com"));

        let stored: Option<String> =
            c.db.with_read(|conn| {
                conn.query_row(
                    "SELECT value FROM application_settings WHERE key = 'me_remote_id'",
                    [],
                    |row| row.get(0),
                )
                .ok()
            })
            .expect("application_settings readable");
        assert_eq!(stored.as_deref(), Some("42"));

        let audits: i64 =
            c.db.with_read(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM audit_log WHERE action = 'helpscout_connected'",
                    [],
                    |row| row.get(0),
                )
                .or::<i64>(Ok(0))
            })
            .unwrap_or(0);
        assert!(audits >= 1, "connection must be audited");
    }

    #[test]
    fn callback_exchange_failure_shows_fail_page() {
        let c = ctx(Some(FakeOAuth { result: None }));
        let state = c
            .db
            .with_write(|conn| crate::oauth_state::issue_state(conn, "http://127.0.0.1:1/", None))
            .expect("issue state");
        let target = format!("/oauth/callback?code=BAD&state={state}");
        let r = handle_request(&request("GET", &target, &[], b""), &c);
        assert!(body_str(&r).contains("exchange failed"));
    }

    #[test]
    fn port_from_redirect_uri_extracts_loopback_ports() {
        assert_eq!(
            port_from_redirect_uri("http://localhost:3000/oauth/callback"),
            Some(3000)
        );
        assert_eq!(
            port_from_redirect_uri("http://127.0.0.1:39877/x"),
            Some(39877)
        );
        assert_eq!(
            port_from_redirect_uri("http://localhost/oauth/callback"),
            None
        );
        assert_eq!(port_from_redirect_uri("https://api.helpscout.net/cb"), None);
        assert_eq!(port_from_redirect_uri("not a url"), None);
    }

    #[test]
    fn begin_oauth_issues_a_url_backed_by_a_single_use_state() {
        let db = fixture_db();
        let creds = HsCredentials::default();
        let url =
            begin_oauth(&db, &creds, "http://127.0.0.1:39999/oauth/callback").expect("begin_oauth");
        assert!(url.contains("client_id="));
        let state = url.rsplit("state=").next().unwrap_or_default().to_string();
        assert_eq!(state.len(), 32, "16 random bytes hex-encoded");
        let consumed = db.with_write(|conn| crate::oauth_state::consume_state(conn, &state));
        assert!(consumed.is_ok());
    }

    #[test]
    fn listener_answers_only_for_the_real_loopback_server() {
        let db = fixture_db();
        let mut server = LoopbackServer::start(
            db,
            std::sync::Arc::new(crate::provider_handle::ProviderHandle::new_empty()),
            0,
        )
        .expect("start the real listener");
        assert!(
            listener_answers(server.port()),
            "the real listener must answer the probe"
        );
        server.stop();

        let squatter = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind squatter");
        let squatter_port = squatter.local_addr().expect("addr").port();
        assert!(
            !listener_answers(squatter_port),
            "a foreign program on the port must fail the probe"
        );
        drop(squatter);

        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind probe");
        let closed_port = probe.local_addr().expect("addr").port();
        drop(probe);
        assert!(!listener_answers(closed_port), "a closed port must fail");
    }

    static LISTENER_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn free_port() -> u16 {
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("probe");
        let port = probe.local_addr().expect("addr").port();
        drop(probe);
        port
    }

    fn wait_for_port(listener: &LoopbackListener) -> Option<u16> {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut port = listener.port();
        while port.is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            port = listener.port();
        }
        port
    }

    #[test]
    fn callback_route_follows_the_redirect_uri_and_the_bound_port() {
        assert_eq!(
            callback_route("http://localhost:3000/oauth/callback", Some(3000), None),
            CallbackRoute::Serving { port: 3000 }
        );
        assert_eq!(
            callback_route("http://localhost:3000/oauth/callback", Some(43123), None),
            CallbackRoute::WrongPort {
                redirect_port: 3000,
                bound_port: 43123
            }
        );
        assert_eq!(
            callback_route("http://localhost:3000/oauth/callback", None, Some(3000)),
            CallbackRoute::ListenerDown {
                retrying_port: Some(3000)
            }
        );
        assert_eq!(
            callback_route("http://localhost:3000/oauth/callback", None, None),
            CallbackRoute::ListenerDown {
                retrying_port: None
            }
        );
        assert_eq!(
            callback_route("https://example.com/oauth/callback", Some(43123), None),
            CallbackRoute::Serving { port: 43123 },
            "a redirect off this machine does not depend on the listener port"
        );
    }

    #[test]
    fn a_free_requested_port_is_bound_and_published() {
        let _serial = LISTENER_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let port = free_port();
        let mut listener = LoopbackListener::start(
            fixture_db(),
            Arc::new(crate::provider_handle::ProviderHandle::new_empty()),
            port,
        );

        assert_eq!(listener.port(), Some(port));
        assert_eq!(requested_port(), Some(port));
        assert_eq!(bound_port(), Some(port));
        assert!(listener_answers(port), "the configured port must answer");

        listener.stop();
        record_listener_ports(0, 0);
        assert!(!listener_answers(port), "stop() must close the listener");
    }

    #[test]
    fn a_busy_requested_port_is_retried_never_replaced_by_a_random_one() {
        let _serial = LISTENER_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let squatter = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("squatter");
        let port = squatter.local_addr().expect("addr").port();
        let mut listener = LoopbackListener::start(
            fixture_db(),
            Arc::new(crate::provider_handle::ProviderHandle::new_empty()),
            port,
        );

        assert_eq!(
            listener.port(),
            None,
            "a busy configured port must not be swapped for a random one"
        );
        assert_eq!(bound_port(), None);
        assert_eq!(requested_port(), Some(port));
        assert_eq!(
            callback_route(
                &format!("http://localhost:{port}/oauth/callback"),
                bound_port(),
                requested_port()
            ),
            CallbackRoute::ListenerDown {
                retrying_port: Some(port)
            }
        );

        drop(squatter);
        assert_eq!(
            wait_for_port(&listener),
            Some(port),
            "the listener must bind the configured port once it is free"
        );
        assert_eq!(bound_port(), Some(port));
        assert!(listener_answers(port));

        listener.stop();
        record_listener_ports(0, 0);
        assert!(!listener_answers(port));
    }

    mod batch28_oauth_tests {
        use super::*;

        fn ctx_on_port(oauth: Option<FakeOAuth>, port: u16) -> LoopbackCtx {
            LoopbackCtx {
                db: fixture_db(),
                port,
                oauth: oauth.map(|f| Arc::new(f) as Arc<dyn OAuthCompletion>),
                gates: ListenerGates::default(),
            }
        }

        fn good_oauth() -> Option<FakeOAuth> {
            Some(FakeOAuth {
                result: Some(ConnectedIdentity {
                    name: "A B".into(),
                    email: Some("a@b.c".into()),
                    remote_id: 7,
                }),
            })
        }

        fn backdate_state(db: &DbHandle, state: &str, hours: i64) {
            db.with_write(|conn| {
                conn.execute(
                    "UPDATE oauth_states
                    SET created_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?2),
                        consumed_at = CASE WHEN consumed_at IS NULL THEN NULL
                                           ELSE strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?2) END
                  WHERE state = ?1",
                    rusqlite::params![state, format!("-{hours} hours")],
                )
                .expect("backdate");
            });
        }

        #[test]
        fn audit93_callback_rejects_a_state_issued_for_another_port() {
            let c = ctx_on_port(good_oauth(), 1);
            let state =
                c.db.with_write(|conn| {
                    crate::oauth_state::issue_state(conn, "http://127.0.0.1:2/oauth/callback", None)
                })
                .expect("issue state");
            let target = format!("/oauth/callback?code=1&state={state}");
            let r = handle_request(&request("GET", &target, &[], b""), &c);
            let body = body_str(&r);
            assert!(
                body.contains("different listener"),
                "the redirect mismatch is explained: {body}"
            );
            assert!(
                !body.contains("Connected to Help Scout"),
                "the code must not be exchanged on a mismatch"
            );

            let again = handle_request(&request("GET", &target, &[], b""), &c);
            assert!(
                body_str(&again).contains("did not match"),
                "the burned state cannot be replayed on the right port either"
            );
        }

        #[test]
        fn audit93_stale_states_expire() {
            let c = ctx_on_port(good_oauth(), 1);
            let stale =
                c.db.with_write(|conn| {
                    crate::oauth_state::issue_state(conn, "http://127.0.0.1:1/oauth/callback", None)
                })
                .expect("issue state");
            backdate_state(&c.db, &stale, 1);
            let target = format!("/oauth/callback?code=1&state={stale}");
            let r = handle_request(&request("GET", &target, &[], b""), &c);
            assert!(
                body_str(&r).contains("did not match"),
                "an expired state is rejected like an unknown one"
            );

            let fresh =
                c.db.with_write(|conn| {
                    crate::oauth_state::issue_state(conn, "http://127.0.0.1:1/oauth/callback", None)
                })
                .expect("issue state");
            let target = format!("/oauth/callback?code=1&state={fresh}");
            let r = handle_request(&request("GET", &target, &[], b""), &c);
            assert!(
                body_str(&r).contains("Connected to Help Scout"),
                "a fresh state on the matching port completes the flow"
            );
        }

        #[test]
        fn audit93_sweep_states_runs_on_every_new_authorization() {
            let c = ctx_on_port(None, 1);
            let consumed =
                c.db.with_write(|conn| {
                    crate::oauth_state::issue_state(conn, "http://127.0.0.1:1/oauth/callback", None)
                })
                .expect("issue");
            c.db.with_write(|conn| crate::oauth_state::consume_state(conn, &consumed))
                .expect("consume");
            let abandoned =
                c.db.with_write(|conn| {
                    crate::oauth_state::issue_state(conn, "http://127.0.0.1:1/oauth/callback", None)
                })
                .expect("issue");
            backdate_state(&c.db, &consumed, 2);
            backdate_state(&c.db, &abandoned, 2);

            let creds = crate::helpscout_real::HsCredentials {
                client_id: "cid".into(),
                client_secret: "secret".into(),
                redirect_uri: "http://127.0.0.1:1/oauth/callback".into(),
                ..Default::default()
            };
            let url = begin_oauth(&c.db, &creds, "http://127.0.0.1:1/oauth/callback")
                .expect("begin_oauth");
            let fresh = url.rsplit("state=").next().unwrap_or_default().to_string();

            let remaining: Vec<String> = c.db.with_read(|conn| {
                let mut stmt = conn
                    .prepare("SELECT state FROM oauth_states ORDER BY state")
                    .expect("select");
                stmt.query_map([], |r| r.get::<_, String>(0))
                    .expect("rows")
                    .filter_map(|r| r.ok())
                    .collect()
            });
            assert!(
                !remaining.contains(&consumed),
                "the consumed-old state was swept"
            );
            assert!(
                !remaining.contains(&abandoned),
                "the abandoned-old state was swept"
            );
            assert_eq!(remaining, vec![fresh], "only the fresh state remains");
        }
    }
}

#[cfg(test)]
mod batch22_audit32_tests {
    use super::*;

    fn request(method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Request {
        Request {
            method: method.to_string(),
            path: target.split('?').next().unwrap_or_default().to_string(),
            query: target
                .split_once('?')
                .map(|(_, q)| q.to_string())
                .unwrap_or_default(),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v.to_string()))
                .collect(),
            body: body.to_vec(),
        }
    }

    fn ctx() -> LoopbackCtx {
        let mut conn = Connection::open_in_memory().expect("in-memory connection");
        crate::bootstrap::apply_all(&mut conn).expect("migrations");
        LoopbackCtx {
            db: DbHandle::new(conn),
            port: 1,
            oauth: None,
            gates: ListenerGates::default(),
        }
    }

    #[test]
    fn webhook_secret_over_the_legacy_cap_verifies_full_and_keeps_the_bridge() {
        let c = ctx();
        let _key_guard = crate::settings::SECRETS_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let key_path =
            std::env::temp_dir().join(format!("spp-loopback-ux26b-key-{}.key", std::process::id()));
        crate::settings::init_master_key(&key_path).expect("init master key");

        let long_secret: String = "s".repeat(60);
        c.db.with_write(|conn| {
            crate::settings::set_secret(conn, "webhook_secret", long_secret.as_bytes())
        })
        .expect("store webhook secret");

        let body = br#"{"objectID":777}"#;
        let post = |sig: String| {
            handle_request(
                &request(
                    "POST",
                    "/webhook",
                    &[
                        ("X-Helpscout-Signature", &sig),
                        ("X-Helpscout-Event", "convo.created"),
                    ],
                    body,
                ),
                &c,
            )
        };

        let full_sig = crate::webhook::compute_signature(long_secret.as_bytes(), body);
        assert_eq!(
            post(full_sig).status,
            200,
            "the full-secret signature (what the platform really signs) must verify"
        );

        let legacy: String = long_secret.chars().take(40).collect();
        let legacy_sig = crate::webhook::compute_signature(legacy.as_bytes(), body);
        assert_eq!(
            post(legacy_sig).status,
            200,
            "the legacy capped-prefix signature keeps verifying (no regression)"
        );

        let wrong_sig = crate::webhook::compute_signature(b"an-unrelated-secret", body);
        assert_eq!(
            post(wrong_sig).status,
            401,
            "signatures from an unrelated secret stay rejected"
        );

        let _ = std::fs::remove_file(&key_path);
    }
}
