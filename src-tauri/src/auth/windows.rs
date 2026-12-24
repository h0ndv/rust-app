use std::sync::Mutex;
use std::time::Duration;

use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use url::Url;

use crate::auth::{AUTH_WINDOW, Source};
use crate::banner::cas::is_login_error;
use crate::error::AppError;

const STEP_TIMEOUT: Duration = Duration::from_secs(300);
const POLL: Duration = Duration::from_millis(400);
const NAVIGATION_TIMEOUT: Duration = Duration::from_secs(15);

/// The last page the auth window committed and how many loads it has seen.
/// `navigate` is asynchronous and `Source()` keeps the previous document until
/// the new one starts, so the URL is only trusted after a load newer than the
/// mark taken before the navigation.
#[derive(Debug, Clone, Default)]
struct AuthSnapshot {
    url: Option<Url>,
    loads: u64,
}

static AUTH_STATE: Mutex<AuthSnapshot> = Mutex::new(AuthSnapshot {
    url: None,
    loads: 0,
});

fn snapshot() -> AuthSnapshot {
    AUTH_STATE
        .lock()
        .map(|state| state.clone())
        .unwrap_or_default()
}

fn record_load(url: &Url) {
    if let Ok(mut state) = AUTH_STATE.lock() {
        state.url = Some(url.clone());
        state.loads += 1;
    }
}

#[derive(Debug, Clone)]
struct AuthObservation {
    url: Url,
    loads: u64,
    mark: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum AuthAction {
    Wait,
    Ready,
    ClickOauth,
    RetryBanner,
    Restart,
    Fail,
}

fn next_action(
    observation: &AuthObservation,
    source: Source,
    cas_retries: u8,
    restarts: u8,
) -> AuthAction {
    if observation.loads <= observation.mark {
        return AuthAction::Wait;
    }

    if source.is_ready(&observation.url) {
        return AuthAction::Ready;
    }

    if source == Source::Banner && is_login_error(&observation.url) {
        return if cas_retries == 0 {
            AuthAction::RetryBanner
        } else {
            AuthAction::Fail
        };
    }

    if is_signed_out(&observation.url) {
        return if restarts < 2 {
            AuthAction::Restart
        } else {
            AuthAction::Fail
        };
    }

    if source == Source::Moodle && observation.url.path().contains("/login/index.php") {
        return AuthAction::ClickOauth;
    }

    AuthAction::Wait
}

/// Moodle does not redirect to SSO on its own: the OAuth2 link must be clicked.
/// The marker makes the injection idempotent, so the caller can retry until the
/// link finishes parsing without clicking twice.
const CLICK_OAUTH: &str = r#"
(() => {
  if (document.documentElement.dataset.rustAppOauth === '1') return;
  const link = [...document.querySelectorAll('a')]
    .find((a) => (a.href || '').includes('/auth/oauth2/login.php'));
  if (link) {
    document.documentElement.dataset.rustAppOauth = '1';
    link.click();
  }
})();
"#;

/// Opens (or reuses) the `auth` window and waits for the SSO chain to
/// finish. It must be called from an `async` command: creating the window on
/// the main thread hangs the app.
pub async fn open_auth_window(app: &AppHandle, source: Source) -> Result<WebviewWindow, AppError> {
    let window = match app.get_webview_window(AUTH_WINDOW) {
        Some(window) => window,
        None => {
            let blank = parse_url("about:blank")?;
            WebviewWindowBuilder::new(app, AUTH_WINDOW, WebviewUrl::External(blank))
                .title("Conectar con Microsoft")
                .inner_size(1024.0, 768.0)
                .on_page_load(|_window, payload| {
                    if payload.event() == PageLoadEvent::Started {
                        record_load(payload.url());
                    }
                })
                .build()
                .map_err(|e| AppError::Internal(format!("could not open the login window: {e}")))?
        }
    };

    // EIS keeps a persistent SAML login token. A stale one makes Experience
    // reject the assertion even when Microsoft authenticates correctly, while
    // a fresh browser (Brave here) works. Clear only the EIS cookies; the
    // Microsoft session is what makes the new login silent.
    if source != Source::Moodle {
        clear_eis_sso(&window);
        if source == Source::Banner {
            clear_banner_session(&window);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let result = async {
        let mark = navigate(&window, &parse_url(source.start_url())?).await?;
        let _ = window.show();
        let _ = window.set_focus();
        wait_until_ready(&window, source, mark).await
    }
    .await;

    // A failed step must not leave the window on `/login/error`: the next
    // connect would reuse it and read the old page before the new login.
    if result.is_err() {
        let _ = window.hide();
        let _ = window.destroy();
    }

    result?;
    Ok(window)
}

async fn wait_until_ready(
    window: &WebviewWindow,
    source: Source,
    mut mark: u64,
) -> Result<(), AppError> {
    let deadline = tokio::time::Instant::now() + STEP_TIMEOUT;
    let mut restarts = 0u8;
    let mut cas_retries = 0u8;
    let mut traced = mark;

    loop {
        if tokio::time::Instant::now() >= deadline {
            return Err(AppError::Internal(format!(
                "{}: login did not finish in time",
                source.label()
            )));
        }

        // The SSO page may close the login window when it finishes; the
        // cookies are already in the shared profile, so let the caller decide
        // with a health check instead of failing here.
        if window
            .app_handle()
            .get_webview_window(AUTH_WINDOW)
            .is_none()
        {
            return Ok(());
        }

        let seen = observation(mark);
        if seen.loads != traced {
            traced = seen.loads;
            // Host and path only: the query carries OAuth codes and tickets.
            tracing::debug!(
                source = source.as_str(),
                host = seen.url.host_str().unwrap_or_default(),
                path = seen.url.path(),
                "login step"
            );
        }

        match next_action(&seen, source, cas_retries, restarts) {
            AuthAction::Wait => {}
            AuthAction::Ready => return Ok(()),
            AuthAction::ClickOauth => {
                // The URL flips before the OAuth2 link is parsed, so retry; the
                // script itself avoids a second click in the same document.
                let _ = window.eval(CLICK_OAUTH);
            }
            AuthAction::RetryBanner => {
                // Banner's CAS client answers `login/error` when the ticket
                // cannot be validated. Clear the WSO2 SSO session/TGT once and
                // run the source entry point again; `renew=true` is ignored by
                // this WSO2 build.
                cas_retries += 1;
                clear_banner_session(window);
                clear_eis_sso(window);
                // `delete_cookie` posts to the WebView2 event loop; give it a
                // beat before the login can read the session again.
                tokio::time::sleep(Duration::from_millis(500)).await;
                mark = navigate(window, &parse_url(source.start_url())?).await?;
            }
            AuthAction::Restart => {
                // Signing out of Microsoft leaves an embedded WebView on a page
                // that asks the user to close every browser window. Restart the
                // chain from the source entry point instead of waiting for the
                // step to time out.
                restarts += 1;
                mark = navigate(window, &parse_url(source.start_url())?).await?;
            }
            AuthAction::Fail => return Err(AppError::Unauthorized),
        }

        tokio::time::sleep(POLL).await;
    }
}

/// Records the load count before the navigation and waits until the window has
/// committed a newer page. Without this, `wait_until_ready` reads the previous
/// document (for example `/login/error`) and retries before the new login even
/// starts.
async fn navigate(window: &WebviewWindow, target: &Url) -> Result<u64, AppError> {
    let mark = snapshot().loads;
    window
        .navigate(target.clone())
        .map_err(|e| AppError::Internal(format!("could not navigate to {target}: {e}")))?;

    let deadline = tokio::time::Instant::now() + NAVIGATION_TIMEOUT;
    while snapshot().loads <= mark {
        if tokio::time::Instant::now() >= deadline {
            return Err(AppError::Internal(format!(
                "the login window did not start loading {target}"
            )));
        }
        tokio::time::sleep(POLL).await;
    }

    Ok(mark)
}

fn observation(mark: u64) -> AuthObservation {
    let state = snapshot();
    AuthObservation {
        url: state.url.unwrap_or_else(blank_url),
        loads: state.loads,
        mark,
    }
}

fn blank_url() -> Url {
    Url::parse("about:blank").expect("about:blank is a valid URL")
}

fn is_signed_out(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    (host == "login.microsoftonline.com" || host == "login.live.com")
        && url.path().to_lowercase().contains("logout")
}

/// WSO2 keeps the SSO session in `commonAuthId`, the SAML login token in
/// `samlssoTokenId` (persistent; survives restarts) and the CAS ticket-granting
/// ticket in `CASTGC`. A stale token makes the next login produce an assertion
/// or ticket the relying party rejects, so all three are removed.
fn clear_eis_sso(window: &WebviewWindow) {
    for (name, path) in [
        ("commonAuthId", "/"),
        ("samlssoTokenId", "/"),
        ("CASTGC", "/cas"),
    ] {
        let cookie = tauri::webview::Cookie::build((name, ""))
            .domain("logineis.santotomas.cl")
            .path(path)
            .build();
        if let Err(error) = window.delete_cookie(cookie) {
            tracing::debug!(name, %error, "could not delete the WSO2 cookie");
        }
    }
}

/// Banner keeps its own session in `JSESSIONID` under `/StudentSelfService`.
/// A session created before a failed CAS validation makes the next ticket fail
/// too, so it is removed together with the EIS cookies.
fn clear_banner_session(window: &WebviewWindow) {
    let cookie = tauri::webview::Cookie::build(("JSESSIONID", ""))
        .domain("selferviceprd.santotomas.cl")
        .path("/StudentSelfService")
        .build();
    if let Err(error) = window.delete_cookie(cookie) {
        tracing::debug!(%error, "could not delete the Banner session cookie");
    }
}

fn parse_url(value: &str) -> Result<Url, AppError> {
    Url::parse(value).map_err(|e| AppError::Internal(format!("invalid URL {value}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(value: &str) -> Url {
        Url::parse(value).unwrap()
    }

    #[test]
    fn detects_the_microsoft_sign_out_page() {
        for value in [
            "https://login.microsoftonline.com/common/oauth2/v2.0/logoutsession",
            "https://login.microsoftonline.com/common/oauth2/v2.0/logout?post_logout_redirect_uri=https%3A%2F%2Fportal.santotomas.cl%2F",
            "https://login.microsoftonline.com/3bb118c0-bb1e-4418-87e5-d176550897cb/oauth2/logout",
            "https://login.live.com/logout.srf",
        ] {
            assert!(is_signed_out(&url(value)), "{value}");
        }
    }

    #[test]
    fn a_normal_login_page_is_not_a_sign_out() {
        for value in [
            "https://login.microsoftonline.com/3bb118c0-bb1e-4418-87e5-d176550897cb/saml2",
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id=x",
            "https://login.live.com/login.srf",
            "https://portal.santotomas.cl/",
        ] {
            assert!(!is_signed_out(&url(value)), "{value}");
        }
    }

    fn observation(value: &str, loads: u64, mark: u64) -> AuthObservation {
        AuthObservation {
            url: url(value),
            loads,
            mark,
        }
    }

    #[test]
    fn a_stale_error_page_waits_for_the_new_load() {
        let stale = observation(
            "https://selferviceprd.santotomas.cl/StudentSelfService/login/error",
            7,
            7,
        );
        assert_eq!(next_action(&stale, Source::Banner, 0, 0), AuthAction::Wait);
    }

    #[test]
    fn a_fresh_error_page_triggers_the_single_retry() {
        let fresh = observation(
            "https://selferviceprd.santotomas.cl/StudentSelfService/login/error",
            8,
            7,
        );
        assert_eq!(
            next_action(&fresh, Source::Banner, 0, 0),
            AuthAction::RetryBanner
        );
    }

    #[test]
    fn a_second_fresh_error_page_fails() {
        let fresh = observation(
            "https://selferviceprd.santotomas.cl/StudentSelfService/login/error",
            8,
            7,
        );
        assert_eq!(next_action(&fresh, Source::Banner, 1, 0), AuthAction::Fail);
    }

    #[test]
    fn a_fresh_ready_page_is_ready() {
        let ready = observation(
            "https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades",
            8,
            7,
        );
        assert_eq!(next_action(&ready, Source::Banner, 0, 0), AuthAction::Ready);
    }

    #[test]
    fn a_signed_out_page_restarts_the_chain() {
        let signed_out = observation(
            "https://login.microsoftonline.com/common/oauth2/v2.0/logout",
            8,
            7,
        );
        assert_eq!(
            next_action(&signed_out, Source::Ellucian, 0, 0),
            AuthAction::Restart
        );
    }

    #[test]
    fn a_signed_out_page_fails_after_two_restarts() {
        let signed_out = observation(
            "https://login.microsoftonline.com/common/oauth2/v2.0/logout",
            8,
            7,
        );
        assert_eq!(
            next_action(&signed_out, Source::Moodle, 0, 2),
            AuthAction::Fail
        );
    }

    #[test]
    fn the_moodle_login_page_clicks_the_oauth_link() {
        let login = observation("https://aulasvirtuales.santotomas.cl/login/index.php", 8, 7);
        assert_eq!(
            next_action(&login, Source::Moodle, 0, 0),
            AuthAction::ClickOauth
        );
    }

    #[test]
    fn the_oauth_click_is_guarded_inside_one_document() {
        assert!(CLICK_OAUTH.contains("rustAppOauth"));
        assert!(CLICK_OAUTH.contains("/auth/oauth2/login.php"));
    }
}
