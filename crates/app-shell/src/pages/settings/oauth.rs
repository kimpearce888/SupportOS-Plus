use super::*;

pub(super) fn callback_gate(route: spp_core::loopback::CallbackRoute) -> Result<u16, String> {
    use spp_core::loopback::CallbackRoute;
    match route {
        CallbackRoute::Serving { port } => Ok(port),
        CallbackRoute::ListenerDown {
            retrying_port: Some(port),
        } => Err(format!(
            "loopback listener NOT running — port :{port} is in use by another program, \
             so webhook ingress and the OAuth callback are unavailable; SupportOS+ \
             keeps retrying that port and connects as soon as it is free"
        )),
        CallbackRoute::ListenerDown {
            retrying_port: None,
        } => Err(
            "loopback listener NOT running — webhook ingress and the OAuth \
             callback are unavailable; check the startup log for the bind error"
                .to_string(),
        ),
        CallbackRoute::WrongPort {
            redirect_port,
            bound_port,
        } => Err(format!(
            "OAuth callback misrouted — Help Scout sends the browser to :{redirect_port} \
             (the redirect URI) but the loopback listener is bound to :{bound_port}, so \
             the browser flow is disabled until both use the same port. Make them match \
             and restart SupportOS+: either remove SPP_LOOPBACK_PORT (or set it to \
             {redirect_port}) and keep port {redirect_port} free, or set \
             HELPSCOUT_REDIRECT_URI to http://localhost:{bound_port}/oauth/callback and \
             register that exact URL on your Help Scout app"
        )),
    }
}

impl SettingsPage {
    pub(super) fn begin_oauth(&mut self, db: &DbHandle) {
        let live = self.provider.as_ref().and_then(|p| p.real());
        let Some(_real) = live else {
            self.error = Some(
                "the browser flow needs an active Help Scout connection. \
                 Save your client credentials in the form below first — \
                 they activate immediately, no restart needed."
                    .into(),
            );
            self.authorize_url = None;
            return;
        };
        let (creds, _) = db.with_read(spp_core::helpscout_real::HsCredentials::resolve);
        let redirect_uri = creds.redirect_uri.clone();
        self.begin_oauth_at(db, &creds, &redirect_uri);
    }

    pub(super) fn begin_oauth_at(
        &mut self,
        db: &DbHandle,
        creds: &spp_core::helpscout_real::HsCredentials,
        redirect_uri: &str,
    ) {
        let bound = spp_core::loopback::bound_port();
        self.begin_oauth_on(db, creds, redirect_uri, bound);
    }

    pub(super) fn begin_oauth_on(
        &mut self,
        db: &DbHandle,
        creds: &spp_core::helpscout_real::HsCredentials,
        redirect_uri: &str,
        bound: Option<u16>,
    ) {
        let listener_port = match callback_gate(spp_core::loopback::callback_route(
            redirect_uri,
            bound,
            None,
        )) {
            Ok(port) => port,
            Err(problem) => {
                self.error = Some(problem);
                self.authorize_url = None;
                return;
            }
        };
        if !spp_core::loopback::listener_answers(listener_port) {
            self.error = Some(format!(
                "the SupportOS+ callback listener is not answering on port \
                 {listener_port}. Either SupportOS+ was not restarted after the \
                 credentials were saved, or another program is using the \
                 port. Restart SupportOS+ and try again; if the port is \
                 taken, close that program (or set HELPSCOUT_REDIRECT_URI \
                 to a free port and register the same URL on your Help \
                 Scout app)."
            ));
            self.authorize_url = None;
            return;
        }
        match spp_core::loopback::begin_oauth(db, creds, redirect_uri) {
            Ok(url) => {
                self.message = Some(format!(
                    "Authorization URL ready — Help Scout sends the browser back to \
                     {redirect_uri}, where the callback listener answers on \
                     :{listener_port}. Register {redirect_uri} EXACTLY as the \
                     callback URL on your Help Scout app. Complete the flow in the \
                     browser; the loopback listener stores the token."
                ));
                self.authorize_url = Some(url);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(super) fn connect_client_credentials(&mut self) {
        let Some(real) = self.provider.as_ref().and_then(|p| p.real()) else {
            self.error = Some(
                "connect needs an active Help Scout connection — save your \
                 credentials in the form below first (they activate \
                 immediately, no restart)."
                    .into(),
            );
            return;
        };
        if self.hs_connecting {
            return;
        }
        self.hs_connecting = true;
        self.message = Some("connecting with client credentials…".into());
        let slot = std::sync::Arc::clone(&self.hs_connect_result);
        let bus = self.bus.clone();
        let spawned = std::thread::Builder::new()
            .name("spp-hs-client-credentials".to_string())
            .spawn(move || {
                let outcome = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("cannot start the connect runtime: {e}"))
                    .and_then(|rt| {
                        rt.block_on(async { real.client_credentials_login().await.map(|_| ()) })
                            .map_err(|e| e.to_string())
                    })
                    .map_or_else(
                        |e| {
                            if let Some(bus) = &bus {
                                spp_core::event_bus::notify_error(
                                    bus,
                                    "error",
                                    &format!("Connecting with client credentials failed: {e}"),
                                    "connect",
                                    None,
                                );
                            }
                            Err(e)
                        },
                        |()| {
                            Ok("connected with client credentials — tokens stored. \
                                The sync pulls your account automatically."
                                .to_string())
                        },
                    );
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(outcome);
                }
            });
        if let Err(e) = spawned {
            self.hs_connecting = false;
            self.error = Some(format!("cannot start the connect thread: {e}"));
        }
    }

    pub(super) fn poll_connect_result(&mut self, db: &DbHandle) {
        if !self.hs_connecting {
            return;
        }
        let outcome = self
            .hs_connect_result
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        let Some(outcome) = outcome else {
            return;
        };
        self.hs_connecting = false;
        match outcome {
            Ok(msg) => {
                self.message = Some(msg);
                self.invalidate();
                self.reload(db);
            }
            Err(e) => self.error = Some(e),
        }
    }
}
