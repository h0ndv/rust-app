use url::Url;

/// Banner's CAS client answers `login/error` when the ticket it received from
/// EIS cannot be validated or when no ticket arrived at all.
pub fn is_login_error(url: &Url) -> bool {
    url.host_str() == Some("selferviceprd.santotomas.cl")
        && url.path().starts_with("/StudentSelfService/login/error")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(value: &str) -> Url {
        Url::parse(value).unwrap()
    }

    #[test]
    fn detects_the_banner_login_error() {
        for value in [
            "https://selferviceprd.santotomas.cl/StudentSelfService/login/error",
            "https://selferviceprd.santotomas.cl/StudentSelfService/login/error?code=401",
        ] {
            assert!(is_login_error(&url(value)), "{value}");
        }
    }

    #[test]
    fn ignores_other_banner_pages() {
        for value in [
            "https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades",
            "https://selferviceprd.santotomas.cl/StudentSelfService/login/cas",
            "https://selferviceprd.santotomas.cl/StudentSelfService/",
            "https://logineis.santotomas.cl/cas/login",
        ] {
            assert!(!is_login_error(&url(value)), "{value}");
        }
    }
}
