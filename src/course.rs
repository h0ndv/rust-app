//! Course names as the screens show them. Moodle sends
//! `Semestre Pregrado 2026 - 2 Minería de Datos (IGR-00167-00G)`.

/// Names up to this length stay whole.
const SHORT_LIMIT: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CourseName {
    /// What a list shows. `tooltip` carries the rest.
    pub short: String,
    /// The whole name, without the term prefix and the code.
    pub full: String,
    /// Tells a lecture from its lab, when the name carries the code.
    pub section: Option<String>,
}

impl CourseName {
    /// The full name, only when the short one left something out.
    pub fn tooltip(&self) -> Option<String> {
        (self.full != self.short).then(|| self.full.clone())
    }
}

pub fn course_name(raw: &str) -> CourseName {
    let words = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let (name, section) = split_code(strip_term(&words));
    let full = join_initials(name);

    CourseName {
        short: shorten(&full),
        full,
        section,
    }
}

fn strip_term(name: &str) -> &str {
    const PREFIX: &str = "semestre pregrado ";

    let is_digits =
        |text: &str, len: usize| text.len() == len && text.bytes().all(|b| b.is_ascii_digit());
    let after_term = || {
        let head = name.get(..PREFIX.len())?;
        if !head.eq_ignore_ascii_case(PREFIX) {
            return None;
        }
        let (year, tail) = name[PREFIX.len()..].split_once('-')?;
        let (term, rest) = tail.trim_start().split_once(' ')?;
        (is_digits(year.trim_end(), 4) && is_digits(term, 1)).then_some(rest)
    };

    after_term().unwrap_or(name)
}

fn split_code(name: &str) -> (&str, Option<String>) {
    let parsed = || {
        let (head, code) = name.strip_suffix(')')?.rsplit_once('(')?;
        let mut parts = code.split('-');
        let (area, number, section) = (parts.next()?, parts.next()?, parts.next()?);
        let is_code = parts.next().is_none()
            && area.len() == 3
            && number.len() == 5
            && number.bytes().all(|b| b.is_ascii_digit())
            && section.len() == 3;
        is_code.then(|| (head.trim_end(), section.to_string()))
    };

    match parsed() {
        Some((head, section)) => (head, Some(section)),
        None => (name, None),
    }
}

/// The schedule spells acronyms letter by letter: `I T I L`.
fn join_initials(name: &str) -> String {
    let is_initial = |word: &str| {
        let mut chars = word.chars();
        chars.next().is_some_and(char::is_uppercase) && chars.next().is_none()
    };

    let mut joined = String::with_capacity(name.len());
    let mut after_initial = false;
    for word in name.split(' ') {
        let initial = is_initial(word);
        if !joined.is_empty() && !(initial && after_initial) {
            joined.push(' ');
        }
        joined.push_str(word);
        after_initial = initial;
    }
    joined
}

/// Cuts a long name before its first connector, where the topic is already
/// said: `Gestión de Proyectos y Equipos de Trabajo`.
fn shorten(name: &str) -> String {
    if name.chars().count() <= SHORT_LIMIT {
        return name.to_string();
    }

    // ASCII lowercase keeps the byte offsets of `name`.
    let lower = name.to_ascii_lowercase();
    let cut = [" en ", " y ", " e ", " para ", " con "]
        .into_iter()
        .filter_map(|connector| lower.find(connector))
        .min();

    name[..cut.unwrap_or(name.len())].to_string()
}
