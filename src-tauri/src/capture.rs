//! Debug aid: saves a page the app already fetched, so a parser can be
//! written against the real markup instead of a guess. Inert unless
//! `RUST_APP_CAPTURE_URL` is set, and compiled out of release builds.

/// Captures a fetched body when its URL contains `RUST_APP_CAPTURE_URL`.
/// `RUST_APP_CAPTURE_DIR` overrides the folder; it defaults to the Moodle
/// fixtures so the file can be used as a test fixture right away.
#[cfg(debug_assertions)]
pub fn maybe_save(url: &str, text: &str) {
    let Ok(needle) = std::env::var("RUST_APP_CAPTURE_URL") else {
        return;
    };
    let needle = needle.trim();
    if needle.is_empty() || !url.contains(needle) {
        return;
    }

    let dir = std::env::var("RUST_APP_CAPTURE_DIR").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/moodle").to_string()
    });
    let path = std::path::Path::new(&dir).join(file_name(url));

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    match std::fs::write(&path, text) {
        Ok(()) => tracing::info!(path = %path.display(), "captured page"),
        Err(error) => tracing::warn!(%error, "could not capture the page"),
    }
}

#[cfg(not(debug_assertions))]
pub fn maybe_save(_url: &str, _text: &str) {}

#[cfg(debug_assertions)]
fn file_name(url: &str) -> String {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let last = segments.next_back().unwrap_or("page");
    let stem = last.strip_suffix(".php").unwrap_or(last);
    let previous = segments.next_back().unwrap_or("");

    let id = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("id="))
        .unwrap_or("");

    let mut base = if previous.is_empty() {
        stem.to_string()
    } else {
        format!("{previous}_{stem}")
    };
    if !id.is_empty() {
        base = format!("{base}_{id}");
    }

    format!("{}.html", sanitize(&base))
}

#[cfg(debug_assertions)]
fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn names_the_file_after_the_module_and_the_id() {
        assert_eq!(
            file_name("https://example.test/mod/forum/view.php?id=19644248"),
            "forum_view_19644248.html"
        );
        assert_eq!(
            file_name("https://example.test/mod/assign/view.php?id=7&action=editsubmission"),
            "assign_view_7.html"
        );
    }

    #[test]
    fn falls_back_to_the_last_segment() {
        assert_eq!(
            file_name("https://example.test/grade/report/overview/index.php"),
            "overview_index.html"
        );
    }
}
