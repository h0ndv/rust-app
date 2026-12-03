use url::Url;

use crate::error::AppError;

pub const TRUSTED_HOSTS: [&str; 3] = [
    "aulasvirtuales.santotomas.cl",
    "experience.elluciancloud.com",
    "selferviceprd.santotomas.cl",
];

pub fn trusted_source_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| TRUSTED_HOSTS.contains(&host))
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

pub fn parse_trusted(value: &str) -> Result<Url, AppError> {
    let url =
        Url::parse(value).map_err(|error| AppError::Internal(format!("invalid URL: {error}")))?;
    if trusted_source_url(&url) {
        Ok(url)
    } else {
        Err(AppError::Forbidden)
    }
}

/// The dev UI is served from the `build.devUrl` origin; only that port may
/// drive the main window. In production `dev_port` is `None` and no HTTP
/// origin is accepted.
pub fn app_url(url: &Url, dev_port: Option<u16>) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) => true,
        ("http" | "https", Some("tauri.localhost")) => url.port().is_none(),
        ("http", _) => dev_port.is_some_and(|port| url.port() == Some(port)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_three_https_sources() {
        for host in TRUSTED_HOSTS {
            let url = Url::parse(&format!("https://{host}/course/view.php?id=1")).unwrap();
            assert!(trusted_source_url(&url), "{host} must be trusted");
        }
        for rejected in [
            "http://aulasvirtuales.santotomas.cl/x",
            "https://aulasvirtuales.santotomas.cl.evil.com/x",
            "https://evil.com/x",
            "https://user:pass@aulasvirtuales.santotomas.cl/x",
            "https://aulasvirtuales.santotomas.cl:8443/x",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
        ] {
            assert!(
                !trusted_source_url(&Url::parse(rejected).unwrap()),
                "{rejected} must be rejected"
            );
        }
    }

    #[test]
    fn normalizes_the_host_and_accepts_the_default_port() {
        assert!(trusted_source_url(
            &Url::parse("https://AULASVIRTUALES.SANTOTOMAS.CL/x").unwrap()
        ));
        assert!(trusted_source_url(
            &Url::parse("https://aulasvirtuales.santotomas.cl:443/x").unwrap()
        ));
    }

    #[test]
    fn parse_trusted_reports_rejected_input() {
        let url = parse_trusted("https://experience.elluciancloud.com/ustc/").unwrap();
        assert_eq!(url.host_str(), Some("experience.elluciancloud.com"));

        assert!(parse_trusted("https://evil.com/").is_err());
        assert!(parse_trusted("not a url").is_err());
    }

    #[test]
    fn rejects_without_echoing_the_url() {
        let error = parse_trusted("https://evil.com/?token=secret").unwrap_err();
        assert!(matches!(error, AppError::Forbidden));
        assert!(!error.to_string().contains("secret"));
    }

    #[test]
    fn main_window_stays_on_the_app_origin() {
        for allowed in [
            "http://tauri.localhost/index.html",
            "https://tauri.localhost/",
            "tauri://localhost/index.html",
        ] {
            assert!(app_url(&Url::parse(allowed).unwrap(), None), "{allowed}");
        }
        for rejected in [
            "https://evil.com/",
            "http://tauri.localhost.evil.com/",
            "http://tauri.localhost:444/",
            "tauri://evil.com/",
        ] {
            assert!(!app_url(&Url::parse(rejected).unwrap(), None), "{rejected}");
        }
    }

    #[test]
    fn dev_origin_is_allowed_only_for_the_configured_port() {
        let local = Url::parse("http://localhost:5173/").unwrap();
        assert!(app_url(&local, Some(5173)));
        assert!(!app_url(&local, Some(5174)));
        assert!(!app_url(&local, None));

        let lan = Url::parse("http://192.168.1.10:5173/").unwrap();
        assert!(app_url(&lan, Some(5173)));
    }
}
