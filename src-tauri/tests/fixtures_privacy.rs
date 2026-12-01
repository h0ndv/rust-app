//! The fixtures are real pages from the account, so a failed capture must not
//! reach the repository. This test fails when a session key, an email, a cookie
//! or an avatar URL slips into a fixture.

use std::fs;
use std::path::Path;

use regex::Regex;

fn fixtures() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut files = Vec::new();
    let mut stack = vec![root];

    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(&directory).expect("the fixtures folder") {
            let path = entry.expect("a fixture entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let text = fs::read_to_string(&path).unwrap_or_default();
                files.push((path.display().to_string(), text));
            }
        }
    }

    files
}

fn captured(text: &str, pattern: &str) -> Vec<String> {
    Regex::new(pattern)
        .expect("a valid pattern")
        .captures_iter(text)
        .filter_map(|capture| capture.get(1).map(|value| value.as_str().to_string()))
        .collect()
}

#[test]
fn no_session_key_survives_a_capture() {
    for (path, text) in fixtures() {
        let json = captured(&text, r#""sesskey"\s*:\s*"([^"]*)""#);
        let query = captured(&text, r"sesskey=([A-Za-z0-9\-]+)");
        let hidden = captured(&text, r#"name="sesskey"[^>]*value="([^"]*)""#);

        for value in json.iter().chain(&query).chain(&hidden) {
            assert_eq!(value, "test-sesskey", "{path} carries a live session key");
        }
    }
}

#[test]
fn no_identity_survives_a_capture() {
    for (path, text) in fixtures() {
        for value in captured(&text, r#"data-userid="([^"]*)""#) {
            assert_eq!(value, "1", "{path} keeps an internal user id");
        }
        for value in captured(&text, r#""userid"\s*:\s*"?(\d+)"#) {
            assert_eq!(value, "1", "{path} keeps an internal user id");
        }
        for value in captured(&text, r"userid=(\d+)") {
            assert_eq!(value, "1", "{path} keeps an internal user id");
        }
        for value in captured(&text, r#"(?:alt|title)="Imagen de ([^"]*)""#) {
            assert_eq!(value, "usuario", "{path} keeps a full name");
        }
        for value in captured(
            &text,
            r#"class="mb-1 line-height-3 text-truncate">([^<]*)<"#,
        ) {
            assert_eq!(value, "Usuario", "{path} keeps a full name");
        }
        for value in captured(&text, r#""firstName"\s*:\s*"([^"]*)""#) {
            assert_eq!(value, "DOCENTE", "{path} keeps a full name");
        }
        for value in captured(&text, r#""lastName"\s*:\s*"([^"]*)""#) {
            assert_eq!(value, "UNO;DOS", "{path} keeps a full name");
        }
        for value in captured(&text, r#""studentPidm"\s*:\s*"?(\d+)"#) {
            assert_eq!(value, "1", "{path} keeps the Banner student id");
        }
        for value in captured(&text, r#""author"\s*:\s*"([^"]*)""#) {
            assert!(
                matches!(value.as_str(), "Estudiante de Prueba" | "DOCENTE"),
                "{path} keeps a full name"
            );
        }
        for value in captured(&text, r"profile\.php\?id=(\d+)") {
            assert_eq!(value, "1", "{path} keeps an internal user id");
        }
    }
}

#[test]
fn no_avatar_urls_emails_or_cookies_survive_a_capture() {
    let email = Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}").unwrap();

    for (path, text) in fixtures() {
        assert!(
            !text.contains("/user/icon/"),
            "{path} keeps an avatar URL with a user context"
        );
        assert!(
            !text.contains("Cookie:"),
            "{path} carries an HTTP header with cookies"
        );
        if let Some(found) = email.find(&text) {
            panic!("{path} carries an email address at byte {}", found.start());
        }
    }
}
