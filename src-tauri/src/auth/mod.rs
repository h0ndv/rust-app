pub mod cookies;
pub mod health;
pub mod windows;

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::sync::Mutex;
use tokio::time::Instant;
use url::Url;

use crate::error::AppError;
use crate::events::EventEmitter;
use crate::http::HttpClient;

pub use contracts::SessionState;

pub const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 ",
    "(KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36 rust-app/0.1"
);

pub const AUTH_WINDOW: &str = "auth";
pub const MAIN_WINDOW: &str = "main";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Moodle,
    Ellucian,
    Banner,
}

impl Source {
    /// Connection order: Ellucian opens the SAML chain, Moodle and Banner
    /// reuse the Microsoft session that stays alive.
    pub const ALL: [Source; 3] = [Source::Ellucian, Source::Moodle, Source::Banner];

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Moodle => "moodle",
            Source::Ellucian => "ellucian",
            Source::Banner => "banner",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::Moodle => "Moodle",
            Source::Ellucian => "Ellucian",
            Source::Banner => "Banner",
        }
    }

    pub fn start_url(self) -> &'static str {
        match self {
            Source::Ellucian => "https://portal.santotomas.cl/",
            Source::Moodle => "https://aulasvirtuales.santotomas.cl/my/",
            Source::Banner => {
                "https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades"
            }
        }
    }

    pub fn cookie_url(self) -> &'static str {
        match self {
            Source::Ellucian => "https://experience.elluciancloud.com/ustc/",
            Source::Moodle => "https://aulasvirtuales.santotomas.cl/my/",
            Source::Banner => {
                "https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades"
            }
        }
    }

    pub fn is_ready(self, url: &Url) -> bool {
        match self {
            Source::Ellucian => {
                url.host_str() == Some("experience.elluciancloud.com")
                    && matches!(url.path(), "/ustc/" | "/ustc")
            }
            Source::Moodle => url.path().trim_matches('/') == "my",
            // This installation serves the page without the `ssb` segment that
            // the spike documented.
            Source::Banner => {
                url.path().contains("/StudentSelfService")
                    && url.path().trim_end_matches('/').ends_with("studentGrades")
            }
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

impl From<Source> for contracts::Source {
    fn from(source: Source) -> Self {
        match source {
            Source::Moodle => contracts::Source::Moodle,
            Source::Ellucian => contracts::Source::Ellucian,
            Source::Banner => contracts::Source::Banner,
        }
    }
}

pub struct SessionManager {
    app: AppHandle,
    http: HttpClient,
    state: Mutex<SessionState>,
    last_focus_check: Mutex<Instant>,
    connect_lock: Mutex<()>,
    emitter: Option<EventEmitter>,
}

impl SessionManager {
    pub fn new(app: AppHandle, emitter: Option<EventEmitter>) -> Self {
        Self {
            app,
            http: HttpClient::new(USER_AGENT),
            state: Mutex::new(SessionState::Disconnected),
            last_focus_check: Mutex::new(Instant::now()),
            connect_lock: Mutex::new(()),
            emitter,
        }
    }

    pub async fn state(&self) -> SessionState {
        self.state.lock().await.clone()
    }

    async fn set_state(&self, state: SessionState) {
        *self.state.lock().await = state.clone();
        self.emit(&state);
    }

    /// Drops the in-memory session after the browsing data is cleared, so the
    /// next startup reads it as disconnected instead of trusting stale state.
    pub async fn forget(&self) {
        self.set_state(SessionState::Disconnected).await;
    }

    fn emit(&self, state: &SessionState) {
        let Some(emitter) = &self.emitter else {
            return;
        };

        if let Ok(payload) = serde_json::to_value(state) {
            emitter("session://changed", payload);
        }
    }

    pub fn app(&self) -> AppHandle {
        self.app.clone()
    }

    /// Cookies live in the WebView2 profile, shared by every window. The auth
    /// window is destroyed after each source, and Tauri panics with `RecvError`
    /// when `cookies_for_url` targets a dead webview, so reads always go
    /// through the main window first.
    fn cookie_window_order() -> [&'static str; 2] {
        [MAIN_WINDOW, AUTH_WINDOW]
    }

    pub async fn connect_all(&self) -> Result<SessionState, AppError> {
        // Two flows sharing the auth window invalidate each other's tickets;
        // a second Connect waits for the first attempt to finish.
        let _connect = self.connect_lock.lock().await;
        let mut failed = 0usize;

        for source in Source::ALL {
            match self.authenticate(source).await {
                Ok(()) => {}
                Err(error) => {
                    failed += 1;
                    tracing::warn!(source = source.as_str(), %error, "source without a session");
                }
            }
        }

        let state = SessionState::outcome(failed);
        self.set_state(state.clone()).await;
        Ok(state)
    }

    pub async fn ensure(&self, source: Source) -> Result<(), AppError> {
        let _connect = self.connect_lock.lock().await;
        if self.health(source).await? {
            let next = {
                let current = self.state.lock().await;
                current.clone().source_ok(source.into())
            };
            self.set_state(next).await;
            return Ok(());
        }

        if let Err(error) = self.authenticate(source).await {
            self.set_state(SessionState::Partial).await;
            return Err(error);
        }

        let next = {
            let current = self.state.lock().await;
            current.clone().source_ok(source.into())
        };
        self.set_state(next).await;
        Ok(())
    }

    /// `Cookie` header ready for `reqwest`. It is never stored or logged.
    pub async fn cookie_header(&self, source: Source) -> Result<String, AppError> {
        let window = self.window()?;
        cookies::header_for(&window, source.cookie_url()).await
    }

    pub async fn health(&self, source: Source) -> Result<bool, AppError> {
        let cookies = self.cookie_header(source).await?;
        health::check(&self.http, source, &cookies).await
    }

    async fn authenticate(&self, source: Source) -> Result<(), AppError> {
        if self.health(source).await.unwrap_or(false) {
            return Ok(());
        }

        self.set_state(SessionState::Connecting(source.into()))
            .await;

        match self.login(source).await {
            // The first Moodle login after days without use has been rejected
            // twice while the next one passed. Banner already retries inside
            // its own window and must keep failing fast.
            Err(AppError::Unauthorized) if source == Source::Moodle => {
                tracing::warn!(source = source.as_str(), "login rejected, retrying once");
                self.login(source).await
            }
            result => result,
        }
    }

    async fn login(&self, source: Source) -> Result<(), AppError> {
        let window = windows::open_auth_window(&self.app, source).await?;

        let result = async {
            let header = self.cookie_header(source).await?;
            if header.is_empty() {
                tracing::debug!(source = source.as_str(), "login left no cookies");
                return Err(AppError::Unauthorized);
            }
            if self.health(source).await? {
                Ok(())
            } else {
                tracing::debug!(source = source.as_str(), "login finished without a session");
                Err(AppError::Unauthorized)
            }
        }
        .await;

        let _ = window.hide();
        let _ = window.destroy();
        result
    }

    fn window(&self) -> Result<WebviewWindow, AppError> {
        Self::cookie_window_order()
            .into_iter()
            .find_map(|label| self.app.get_webview_window(label))
            .ok_or_else(|| AppError::Internal("no window available to read cookies".into()))
    }

    pub async fn refresh_health(&self) -> SessionState {
        let mut down = Vec::new();
        let mut unchecked = 0usize;

        for source in Source::ALL {
            match self.health(source).await {
                Ok(true) => {}
                Ok(false) => down.push(source),
                Err(error) => {
                    // Not being able to read the cookies says nothing about the
                    // session: a webview race or a dropped network must not turn
                    // a live session into an expired one.
                    unchecked += 1;
                    tracing::debug!(source = source.as_str(), %error, "health check skipped");
                }
            }
        }

        let previous = self.state.lock().await.clone();

        if down.is_empty() && unchecked > 0 {
            return previous;
        }

        let next = if down.is_empty() {
            SessionState::Connected
        } else if down.len() < Source::ALL.len() {
            SessionState::Partial
        } else {
            match previous {
                SessionState::Connected | SessionState::Partial | SessionState::Connecting(_) => {
                    SessionState::Expired(down[0].into())
                }
                _ => SessionState::Disconnected,
            }
        };

        self.set_state(next.clone()).await;
        next
    }

    /// Check on focus regain, throttled so the servers are not hit every time
    /// the window goes and comes back.
    pub async fn refresh_on_focus(&self) {
        const DEBOUNCE: Duration = Duration::from_secs(60);

        {
            let mut last = self.last_focus_check.lock().await;
            if last.elapsed() < DEBOUNCE {
                return;
            }
            *last = Instant::now();
        }

        self.refresh_health().await;
    }

    /// Every 15 minutes while the app is open. Uses the Tauri runtime:
    /// `setup` runs on the main thread, with no Tokio reactor.
    pub fn spawn_health_loop(
        self: &Arc<Self>,
        every: Duration,
    ) -> tauri::async_runtime::JoinHandle<()> {
        let manager = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(every);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await;

            loop {
                ticker.tick().await;
                let state = manager.refresh_health().await;
                tracing::debug!(?state, "session check");
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_reads_prefer_the_main_window() {
        assert_eq!(
            SessionManager::cookie_window_order(),
            [MAIN_WINDOW, AUTH_WINDOW]
        );
    }
}
