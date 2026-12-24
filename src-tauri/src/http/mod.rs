pub mod rate_limit;

pub use rate_limit::RateLimiter;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures::{Stream, StreamExt};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;

use crate::error::AppError;

const TIMEOUT: Duration = Duration::from_secs(30);
const BODY_TIMEOUT: Duration = Duration::from_secs(30);
const BINARY_TIMEOUT: Duration = Duration::from_secs(180);
const PROGRESS_STEP: u64 = 256 * 1024;
const MAX_REDIRECTS: usize = 10;
pub const MAX_IN_FLIGHT: usize = 4;

/// `reqwest` cuts the wait for headers, not the body read: a huge PDF
/// or a server that trickles would leave the run hanging forever.
pub async fn read_text(response: Response) -> Result<String, AppError> {
    match tokio::time::timeout(BODY_TIMEOUT, response.text()).await {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(error)) => Err(AppError::Network(error.to_string())),
        Err(_) => Err(AppError::Network("the response took too long".into())),
    }
}

pub async fn read_bytes(response: Response) -> Result<Vec<u8>, AppError> {
    match tokio::time::timeout(BINARY_TIMEOUT, response.bytes()).await {
        Ok(Ok(bytes)) => Ok(bytes.to_vec()),
        Ok(Err(error)) => Err(AppError::Network(error.to_string())),
        Err(_) => Err(AppError::Network("the download took too long".into())),
    }
}

/// Adapts a response into a chunk stream the copy helper can consume.
pub fn response_chunks(response: Response) -> impl Stream<Item = Result<Bytes, AppError>> {
    futures::stream::unfold(Some(response), |state| async move {
        let mut response = state?;

        match tokio::time::timeout(BODY_TIMEOUT, response.chunk()).await {
            Ok(Ok(Some(chunk))) => Some((Ok(chunk), Some(response))),
            Ok(Ok(None)) => None,
            Ok(Err(error)) => Some((Err(AppError::Network(error.to_string())), None)),
            Err(_) => Some((
                Err(AppError::Network("the download took too long".into())),
                None,
            )),
        }
    })
}

/// Writes a chunked body to disk and reports progress every
/// `PROGRESS_STEP` bytes plus once at the end. The caller owns the
/// response so it can pick the total from `content_length`.
///
/// The bytes land in `<dest>.part` and are renamed only on success: a
/// broken stream, a timeout or a body over `limit` leaves no file behind,
/// because a half-written PDF under its final name looks like a download.
pub async fn chunked_copy<S, E>(
    stream: S,
    dest: &Path,
    total: Option<u64>,
    limit: Option<u64>,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<u64, AppError>
where
    S: Stream<Item = Result<Bytes, E>>,
    E: std::fmt::Display,
{
    let part = part_path(dest);

    let result = async {
        if let Some(parent) = part.parent().filter(|p| !p.as_os_str().is_empty()) {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Internal(format!("could not create the folder: {e}")))?;
        }

        let file = tokio::fs::File::create(&part)
            .await
            .map_err(|e| AppError::Internal(format!("could not create {}: {e}", dest.display())))?;
        let mut writer = tokio::io::BufWriter::new(file);
        let mut source = std::pin::pin!(stream);
        let mut received = 0u64;
        let mut reported = 0u64;

        loop {
            let next = tokio::time::timeout(BODY_TIMEOUT, source.next())
                .await
                .map_err(|_| AppError::Network("the download took too long".into()))?;

            let Some(chunk) = next else {
                break;
            };
            let chunk = chunk.map_err(|e| AppError::Network(e.to_string()))?;

            received += chunk.len() as u64;
            if let Some(limit) = limit.filter(|limit| received > *limit) {
                return Err(AppError::Internal(format!(
                    "the file exceeds {} MB",
                    limit / 1024 / 1024
                )));
            }

            writer.write_all(&chunk).await.map_err(|e| {
                AppError::Internal(format!("could not save {}: {e}", dest.display()))
            })?;

            if received - reported >= PROGRESS_STEP {
                reported = received;
                on_progress(received, total);
            }
        }

        writer
            .flush()
            .await
            .map_err(|e| AppError::Internal(format!("could not save {}: {e}", dest.display())))?;
        // Windows refuses to rename while the handle is open.
        drop(writer);

        if received != reported {
            on_progress(received, total);
        }

        tokio::fs::rename(&part, dest)
            .await
            .map_err(|e| AppError::Internal(format!("could not save {}: {e}", dest.display())))?;

        Ok::<u64, AppError>(received)
    }
    .await;

    if result.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }

    result
}

fn part_path(dest: &Path) -> std::path::PathBuf {
    let mut name = dest
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "download".into());
    name.push(".part");
    dest.with_file_name(name)
}

#[derive(Clone)]
pub struct HttpClient {
    client: Client,
    limiter: Arc<RateLimiter>,
    in_flight: Arc<Semaphore>,
    /// Whether the requests count as part of the running sync.
    metered: bool,
}

impl HttpClient {
    pub fn new(user_agent: &str) -> Self {
        let client = Client::builder()
            .timeout(TIMEOUT)
            .redirect(redirect_policy())
            .user_agent(user_agent)
            .build()
            .expect("could not create the HTTP client");

        Self {
            client,
            limiter: Arc::new(RateLimiter::new(6, 600)),
            in_flight: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
            metered: true,
        }
    }

    /// The same pace and slots for what the student asks for: a download or a
    /// submission is not part of a sync and must not run out of its budget.
    pub fn unmetered(&self) -> Self {
        Self {
            metered: false,
            ..self.clone()
        }
    }

    pub fn limiter(&self) -> Arc<RateLimiter> {
        Arc::clone(&self.limiter)
    }

    pub async fn get(&self, url: &str, cookies: &str) -> Result<Response, AppError> {
        self.send(with_cookies(self.client.get(url), cookies)).await
    }

    /// A GET sent the way a page's own AJAX call is: some Banner endpoints
    /// answer an empty body to a request without these headers.
    pub async fn get_ajax(&self, url: &str, cookies: &str) -> Result<Response, AppError> {
        let request = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .header("X-Requested-With", "XMLHttpRequest");
        self.send(with_cookies(request, cookies)).await
    }

    pub async fn post_json<T: Serialize>(
        &self,
        url: &str,
        cookies: &str,
        body: &T,
    ) -> Result<Response, AppError> {
        let payload = serde_json::to_vec(body)
            .map_err(|e| AppError::Parse(format!("invalid JSON body: {e}")))?;

        let request = self
            .client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(payload);

        self.send(with_cookies(request, cookies)).await
    }

    /// Moodle's HTML forms post `application/x-www-form-urlencoded`; every
    /// write in this app is one of those forms.
    pub async fn post_form(
        &self,
        url: &str,
        cookies: &str,
        fields: &[(String, String)],
    ) -> Result<Response, AppError> {
        let request = self.client.post(url).form(fields);
        self.send(with_cookies(request, cookies)).await
    }

    /// The AJAX endpoints answer an empty body unless the request looks like
    /// the page's own `XHR` call.
    pub async fn post_form_ajax(
        &self,
        url: &str,
        cookies: &str,
        fields: &[(String, String)],
    ) -> Result<Response, AppError> {
        let request = self
            .client
            .post(url)
            .header("X-Requested-With", "XMLHttpRequest")
            .form(fields);
        self.send(with_cookies(request, cookies)).await
    }

    /// The file part streams from disk; `timeout` replaces the client's
    /// 30-second page timeout for the duration of this request.
    pub async fn post_multipart(
        &self,
        url: &str,
        cookies: &str,
        form: reqwest::multipart::Form,
        timeout: Duration,
    ) -> Result<Response, AppError> {
        let request = self
            .client
            .post(url)
            .header("X-Requested-With", "XMLHttpRequest")
            .timeout(timeout)
            .multipart(form);
        self.send(with_cookies(request, cookies)).await
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response, AppError> {
        if self.metered {
            self.limiter.acquire().await?;
        } else {
            self.limiter.pace().await;
        }

        let _permit = self
            .in_flight
            .acquire()
            .await
            .map_err(|e| AppError::Internal(format!("semaphore closed: {e}")))?;

        let response = request
            .send()
            .await
            .map_err(|e| AppError::Network(e.to_string()))?;

        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok());
        if response.status().is_redirection() && location.is_some_and(is_login_location) {
            return Err(AppError::Unauthorized);
        }

        match status_error(response.status()) {
            Some(error) => Err(error),
            None => Ok(response),
        }
    }
}

/// Moodle bounces an expired cookie between `/login/index.php` and itself until
/// the redirect limit, which read as a dropped network instead of a dead
/// session. The chain stops at the login page and `send` reports the expiry.
fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if is_login_location(attempt.url().path()) {
            attempt.stop()
        } else if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else {
            attempt.follow()
        }
    })
}

/// Accepts a path or a whole `Location`; a query that only mentions the login
/// page is not a redirect to it.
fn is_login_location(location: &str) -> bool {
    location
        .split(['?', '#'])
        .next()
        .is_some_and(|path| path.ends_with("/login/index.php"))
}

fn with_cookies(request: RequestBuilder, cookies: &str) -> RequestBuilder {
    if cookies.is_empty() {
        request
    } else {
        request.header(reqwest::header::COOKIE, cookies)
    }
}

/// 401 and 403 mean expired session; 404 and 429 are told apart above so
/// each adapter decides. Other codes return to the caller with their body.
fn status_error(status: StatusCode) -> Option<AppError> {
    match status.as_u16() {
        401 | 403 => Some(AppError::Unauthorized),
        404 => Some(AppError::NotFound),
        429 => Some(AppError::RateLimited),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_statuses_to_errors() {
        assert!(matches!(
            status_error(StatusCode::UNAUTHORIZED),
            Some(AppError::Unauthorized)
        ));
        assert!(matches!(
            status_error(StatusCode::FORBIDDEN),
            Some(AppError::Unauthorized)
        ));
        assert!(matches!(
            status_error(StatusCode::NOT_FOUND),
            Some(AppError::NotFound)
        ));
        assert!(matches!(
            status_error(StatusCode::TOO_MANY_REQUESTS),
            Some(AppError::RateLimited)
        ));
    }

    #[test]
    fn only_the_login_page_itself_ends_a_redirect_chain() {
        for login in [
            "/login/index.php",
            "https://aulasvirtuales.santotomas.cl/login/index.php?loginredirect=1",
        ] {
            assert!(is_login_location(login), "{login}");
        }
        for page in [
            "/my/",
            "/auth/oauth2/login.php?wantsurl=/login/index.php",
            "https://aulasvirtuales.santotomas.cl/mod/assign/view.php?id=1",
        ] {
            assert!(!is_login_location(page), "{page}");
        }
    }

    /// Loopback only: answers every request with a redirect to `location`.
    async fn redirecting_server(location: &'static str) -> String {
        use tokio::io::AsyncReadExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = [0u8; 2048];
                let _ = socket.read(&mut request).await;
                let answer = format!(
                    "HTTP/1.1 303 See Other\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        format!("http://{address}/my/")
    }

    #[tokio::test]
    async fn a_login_redirect_loop_is_an_expired_session() {
        let url = redirecting_server("/login/index.php?loginredirect=1").await;
        let result = HttpClient::new("rust-app-test").get(&url, "").await;
        assert!(matches!(result, Err(AppError::Unauthorized)));
    }

    #[tokio::test]
    async fn only_the_metered_client_counts_its_requests() {
        let url = redirecting_server("/login/index.php").await;
        let sync = HttpClient::new("rust-app-test");
        let _ = sync.unmetered().get(&url, "").await;
        assert_eq!(sync.limiter().count(), 0);
        let _ = sync.get(&url, "").await;
        assert_eq!(sync.limiter().count(), 1);
    }

    #[tokio::test]
    async fn any_other_redirect_loop_stays_a_network_error() {
        let url = redirecting_server("/my/").await;
        let result = HttpClient::new("rust-app-test").get(&url, "").await;
        assert!(matches!(result, Err(AppError::Network(_))));
    }

    #[test]
    fn lets_through_statuses_the_adapter_interprets() {
        assert!(status_error(StatusCode::OK).is_none());
        assert!(status_error(StatusCode::BAD_REQUEST).is_none());
        assert!(status_error(StatusCode::INTERNAL_SERVER_ERROR).is_none());
    }
}
