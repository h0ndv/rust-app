use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tauri::{Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use url::Url;

use crate::auth::{SessionManager, Source};
use crate::banner::eval;
use crate::banner::models::{BannerComponent, BannerGrade, BannerOption, TermGpa};
use crate::banner::parser;
use crate::error::AppError;
use crate::http::HttpClient;

use super::cas::is_login_error;

pub const BANNER_BASE: &str =
    "https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades";
const WINDOW: &str = "banner";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const WINDOW_POLL: Duration = Duration::from_millis(500);
const DESTROY_WAIT: Duration = Duration::from_millis(50);
const DESTROY_ATTEMPTS: usize = 20;
pub const COMPONENTS_BASE: &str =
    "https://selferviceprd.santotomas.cl/StudentSelfService/componentDetails";

pub struct BannerClient {
    http: HttpClient,
    session: Arc<SessionManager>,
}

impl BannerClient {
    pub fn new(http: HttpClient, session: Arc<SessionManager>) -> Self {
        Self { http, session }
    }

    pub async fn terms(&self) -> Result<Vec<BannerOption>, AppError> {
        parser::parse_options_response(&self.fetch_json("term").await?)
    }

    pub async fn levels(&self, term: &str) -> Result<Vec<BannerOption>, AppError> {
        parser::parse_options_response(&self.fetch_json(&format!("level?term={term}")).await?)
    }

    pub async fn study_paths(
        &self,
        term: &str,
        level: &str,
    ) -> Result<Vec<BannerOption>, AppError> {
        parser::parse_options_response(
            &self
                .fetch_json(&format!("studyPath?term={term}&level={level}"))
                .await?,
        )
    }

    pub async fn courses(
        &self,
        term: &str,
        level: &str,
        study_path: &str,
    ) -> Result<Vec<BannerGrade>, AppError> {
        let path = format!(
            "courses?termCode={term}&levelCode={level}&studyPathCode={study_path}&pageOffset=0&pageMaxSize=25"
        );
        parser::parse_courses_response(&self.fetch_json(&path).await?)
    }

    pub async fn gpa(&self, term: &str) -> Result<TermGpa, AppError> {
        parser::parse_gpa_response(&self.fetch_json(&format!("gpa?term={term}")).await?)
    }

    pub async fn components(
        &self,
        term: &str,
        crn: &str,
    ) -> Result<Vec<BannerComponent>, AppError> {
        let term = encode(term);
        let crn = encode(crn);
        let parents = parser::parse_components_response(
            &self
                .fetch_url(&format!(
                    "{COMPONENTS_BASE}/componentDetails?selectedTerm={term}&selectedCrn={crn}&filterText=&pageOffset=0&pageMaxSize=50&sortColumn=name&sortDirection=asc"
                ))
                .await?,
            None,
        )?;

        let mut children = Vec::new();
        for parent in parents.iter().filter(|parent| parent.has_children) {
            let id = encode(&parent.id);
            let raw = self
                .fetch_url(&format!(
                    "{COMPONENTS_BASE}/subComponentDetails?selectedTerm={term}&selectedCrn={crn}&selectedComponentId={id}&sortColumn=name&sortDirection=asc"
                ))
                .await?;
            children.push((
                parent.id.clone(),
                parser::parse_components_response(&raw, Some(&parent.id))?,
            ));
        }

        Ok(parser::merge_components(parents, children))
    }

    async fn fetch_json(&self, relative: &str) -> Result<String, AppError> {
        self.fetch_url(&format!("{BANNER_BASE}/{relative}")).await
    }

    /// `reqwest` works for some endpoints; when Banner returns the
    /// SSO page the request is retried inside the authenticated window.
    async fn fetch_url(&self, url: &str) -> Result<String, AppError> {
        let url = url.to_string();
        let cookies = self.session.cookie_header(Source::Banner).await?;

        match self.http.get_ajax(&url, &cookies).await {
            Ok(response) => {
                let text = crate::http::read_text(response).await?;
                if should_retry_in_window(&text) {
                    self.fetch_in_window(&url).await
                } else {
                    Ok(text)
                }
            }
            Err(AppError::Unauthorized) => self.fetch_in_window(&url).await,
            Err(error) => Err(error),
        }
    }

    async fn fetch_in_window(&self, url: &str) -> Result<String, AppError> {
        let window = self.window().await?;
        let payload: Value = eval::eval_json(&window, &window_script(url)).await?;
        let (status, body) = window_payload(payload);

        tracing::debug!(status, bytes = body.len(), url, "Banner window fetch");

        if needs_reconnect(status, &body) {
            // The page cannot refresh its own session; the next call must open
            // a fresh window instead of reusing this one.
            let _ = window.destroy();
            return Err(AppError::Unauthorized);
        }
        if body.trim().is_empty() {
            return Err(AppError::Parse(format!(
                "Banner returned an empty body (status {status}) for {url}"
            )));
        }
        Ok(body)
    }

    /// Hidden window, reused between queries. The first call has to wait for the
    /// CAS chain to reach the grades page.
    async fn window(&self) -> Result<WebviewWindow, AppError> {
        let app = self.session.app();
        if let Some(window) = app.get_webview_window(WINDOW) {
            let ready = window
                .url()
                .ok()
                .is_some_and(|url| cached_window_is_ready(&url));
            if ready {
                return Ok(window);
            }

            // A hidden window left on `/login/error` or on an expired page
            // cannot authenticate by itself: any prompt would be invisible.
            // Close it and start from the grades page.
            let _ = window.destroy();
            for _ in 0..DESTROY_ATTEMPTS {
                if app.get_webview_window(WINDOW).is_none() {
                    break;
                }
                tokio::time::sleep(DESTROY_WAIT).await;
            }
            if app.get_webview_window(WINDOW).is_some() {
                return Err(AppError::Internal(
                    "could not close the expired Banner window".into(),
                ));
            }
        }

        let url = Url::parse(BANNER_BASE)
            .map_err(|e| AppError::Internal(format!("invalid Banner URL: {e}")))?;

        let window = WebviewWindowBuilder::new(&app, WINDOW, WebviewUrl::External(url))
            .title("Banner")
            .inner_size(1024.0, 768.0)
            .visible(false)
            .build()
            .map_err(|e| AppError::Internal(format!("could not open Banner: {e}")))?;

        let deadline = tokio::time::Instant::now() + LOGIN_TIMEOUT;
        loop {
            let current = window
                .url()
                .map_err(|e| AppError::Internal(format!("could not read the Banner URL: {e}")))?;

            match window_step(&current, tokio::time::Instant::now() >= deadline) {
                WindowStep::Ready => return Ok(window),
                WindowStep::LoginError => {
                    let _ = window.destroy();
                    return Err(AppError::Unauthorized);
                }
                WindowStep::Timeout => {
                    let _ = window.destroy();
                    return Err(AppError::Network(
                        "Banner login did not finish; reconnect from the session banner".into(),
                    ));
                }
                WindowStep::Wait => tokio::time::sleep(WINDOW_POLL).await,
            }
        }
    }
}

/// WebView2 runs the script through `ExecuteScript`, which does not await a
/// Promise (it reports one as `{}`). A synchronous XHR answers in the same
/// turn, and returning an object keeps the result a JSON object.
fn window_script(url: &str) -> String {
    let url = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(() => {{
  const request = new XMLHttpRequest();
  request.open('GET', {url}, false);
  request.withCredentials = true;
  request.setRequestHeader('Accept', 'application/json');
  request.setRequestHeader('X-Requested-With', 'XMLHttpRequest');
  try {{
    request.send();
  }} catch (error) {{
    return {{ status: 0, body: '' }};
  }}
  return {{ status: request.status, body: request.responseText }};
}})()"#
    )
}

/// The status and body of a window request. Accepts the object the script
/// returns, or the same object encoded as a JSON string.
fn window_payload(payload: Value) -> (u64, String) {
    let payload = match payload {
        Value::String(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
        other => other,
    };
    let status = payload.get("status").and_then(Value::as_u64).unwrap_or(0);
    let body = payload
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (status, body)
}

fn encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

/// An empty body is how Banner answers an API request that lacks the page
/// context: the same URL works from inside the authenticated window, which
/// sends `Accept` and `X-Requested-With`.
fn should_retry_in_window(text: &str) -> bool {
    text.trim().is_empty() || parser::looks_like_sso(text)
}

#[derive(Debug, PartialEq, Eq)]
enum WindowStep {
    Ready,
    LoginError,
    Timeout,
    Wait,
}

fn window_step(url: &Url, timed_out: bool) -> WindowStep {
    if Source::Banner.is_ready(url) {
        return WindowStep::Ready;
    }
    if is_login_error(url) {
        return WindowStep::LoginError;
    }
    if timed_out {
        return WindowStep::Timeout;
    }
    WindowStep::Wait
}

fn cached_window_is_ready(url: &Url) -> bool {
    Source::Banner.is_ready(url)
}

fn needs_reconnect(status: u64, body: &str) -> bool {
    matches!(status, 401 | 403) || parser::looks_like_sso(body)
}

#[cfg(test)]
mod tests {
    use super::{
        WindowStep, cached_window_is_ready, needs_reconnect, should_retry_in_window,
        window_payload, window_script, window_step,
    };
    use serde_json::json;
    use url::Url;

    fn url(value: &str) -> Url {
        Url::parse(value).unwrap()
    }

    #[test]
    fn the_window_answer_is_read_as_an_object_or_as_encoded_json() {
        let object = json!({ "status": 200, "body": "{\"success\":true}" });
        assert_eq!(
            window_payload(object.clone()),
            (200, "{\"success\":true}".to_string())
        );
        assert_eq!(
            window_payload(json!(object.to_string())),
            (200, "{\"success\":true}".to_string())
        );
    }

    #[test]
    fn a_pending_promise_reads_as_no_answer() {
        // WebView2 serializes an unresolved Promise as `{}`.
        assert_eq!(window_payload(json!({})), (0, String::new()));
        assert_eq!(window_payload(serde_json::Value::Null), (0, String::new()));
    }

    #[test]
    fn the_window_script_answers_synchronously_with_an_object() {
        let script = window_script("https://example.test/a?b=1&c='x'");
        assert!(!script.contains("await"), "{script}");
        assert!(!script.contains("JSON.stringify"), "{script}");
        assert!(script.contains("XMLHttpRequest"), "{script}");
        assert!(
            script.contains(r#""https://example.test/a?b=1&c='x'""#),
            "{script}"
        );
    }

    #[test]
    fn an_empty_body_retries_in_the_window() {
        assert!(should_retry_in_window(""));
        assert!(should_retry_in_window("  \r\n\t"));
    }

    #[test]
    fn json_does_not_retry() {
        assert!(!should_retry_in_window(r#"{"success":true,"data":[]}"#));
    }

    #[test]
    fn a_ready_banner_page_returns_the_window() {
        assert_eq!(
            window_step(
                &url("https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades"),
                false
            ),
            WindowStep::Ready
        );
    }

    #[test]
    fn the_login_error_page_fails_before_the_deadline() {
        let error = url("https://selferviceprd.santotomas.cl/StudentSelfService/login/error");
        assert_eq!(window_step(&error, false), WindowStep::LoginError);
        assert_eq!(window_step(&error, true), WindowStep::LoginError);
    }

    #[test]
    fn an_unfinished_login_times_out() {
        assert_eq!(
            window_step(&url("https://logineis.santotomas.cl/cas/login"), true),
            WindowStep::Timeout
        );
    }

    #[test]
    fn a_login_still_in_progress_keeps_waiting() {
        assert_eq!(
            window_step(
                &url(
                    "https://login.microsoftonline.com/3bb118c0-bb1e-4418-87e5-d176550897cb/saml2"
                ),
                false
            ),
            WindowStep::Wait
        );
    }

    #[test]
    fn a_cached_window_is_reused_only_on_the_grades_page() {
        assert!(cached_window_is_ready(&url(
            "https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades"
        )));
        assert!(!cached_window_is_ready(&url(
            "https://selferviceprd.santotomas.cl/StudentSelfService/login/error"
        )));
        assert!(!cached_window_is_ready(&url(
            "https://logineis.santotomas.cl/cas/login"
        )));
    }

    #[test]
    fn a_401_or_403_answer_requires_a_reconnect() {
        assert!(needs_reconnect(401, ""));
        assert!(needs_reconnect(403, ""));
    }

    #[test]
    fn an_sso_page_requires_a_reconnect() {
        assert!(needs_reconnect(
            200,
            "<!DOCTYPE html><html><body>login.microsoftonline.com</body></html>"
        ));
    }

    #[test]
    fn a_normal_json_answer_does_not_require_a_reconnect() {
        assert!(!needs_reconnect(200, r#"{"success":true,"data":[]}"#));
    }
}
