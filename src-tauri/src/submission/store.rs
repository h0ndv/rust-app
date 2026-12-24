use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::moodle::assign::{CommentTarget, DraftFile, SubmissionForm};

/// A submission is a short-lived operation: the form's `sesskey`, draft
/// itemid and `lastmodified` stop being current long before an hour passes.
pub const SESSION_TTL: Duration = Duration::from_secs(30 * 60);

/// Everything the service needs to finish a submission without asking the
/// network for the form again. The UI never sees this struct.
#[derive(Clone, Debug)]
pub struct SubmissionSession {
    pub activity_id: String,
    pub cmid: i64,
    pub form: SubmissionForm,
    pub comment_target: Option<CommentTarget>,
    pub files: Vec<DraftFile>,
    pub requires_statement: bool,
    pub statement_html: Option<String>,
    /// A group activity is never written: the guard lives in the service, but
    /// the flag travels with the session so a stale command cannot bypass it.
    pub group_submission: bool,
    /// Local files the native picker returned for this session. Only these may
    /// be uploaded: a renderer bug cannot turn the command into an arbitrary
    /// file exfiltration path.
    pub picked: HashSet<PathBuf>,
    pub expires_at: Instant,
    pub submitting: bool,
}

impl SubmissionSession {
    pub fn is_expired(&self, now: Instant) -> bool {
        self.expires_at <= now
    }
}

/// The answer to a submission claim: only one flow may write an activity at a
/// time, and a missing session is a different failure from a busy one.
pub enum SubmitClaim {
    Claimed(Box<SubmissionSession>),
    InFlight,
    Missing,
}

/// Whether a session was stored. A start is refused while any session for the
/// same activity is still writing, so a second window cannot begin a flow that
/// would race the first one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOutcome {
    Started,
    InFlight,
}

#[derive(Default)]
pub struct SubmissionStore {
    inner: Mutex<HashMap<String, SubmissionSession>>,
}

impl SubmissionStore {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    fn guard(&self) -> MutexGuard<'_, HashMap<String, SubmissionSession>> {
        // A panic while holding the lock cannot leave a session in a state
        // worth protecting: the map is rebuilt by the next `begin`.
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Expired sessions are dropped on every access, so a forgotten tab never
    /// keeps an old sesskey alive.
    fn purge(map: &mut HashMap<String, SubmissionSession>) {
        let now = Instant::now();
        map.retain(|_, session| !session.is_expired(now));
    }

    /// A new session for an activity replaces the previous one, unless the old
    /// one is submitting: evicting it would let a second window write while
    /// the first flow is still in flight.
    pub fn insert(&self, session_id: String, session: SubmissionSession) -> StartOutcome {
        let mut map = self.guard();
        Self::purge(&mut map);
        if map
            .values()
            .any(|other| other.activity_id == session.activity_id && other.submitting)
        {
            return StartOutcome::InFlight;
        }
        map.retain(|_, other| other.activity_id != session.activity_id);
        map.insert(session_id, session);
        StartOutcome::Started
    }

    pub fn get(&self, session_id: &str) -> Option<SubmissionSession> {
        let mut map = self.guard();
        Self::purge(&mut map);
        map.get(session_id).cloned()
    }

    pub fn remove(&self, session_id: &str) {
        let mut map = self.guard();
        Self::purge(&mut map);
        map.remove(session_id);
    }

    /// True while any session of the activity is writing. `begin` checks it
    /// before touching the network; the check inside `insert` is the one that
    /// cannot be raced.
    pub fn activity_in_flight(&self, activity_id: &str) -> bool {
        let mut map = self.guard();
        Self::purge(&mut map);
        map.values()
            .any(|session| session.activity_id == activity_id && session.submitting)
    }

    /// Gives the session back after a flow that wrote nothing.
    pub fn release_submission(&self, session_id: &str) {
        let mut map = self.guard();
        Self::purge(&mut map);
        if let Some(session) = map.get_mut(session_id) {
            session.submitting = false;
        }
    }

    /// Marks the session as submitting and hands the caller its snapshot. The
    /// flag is only cleared by `release_submission`: any other flow removes the
    /// session when it ends.
    pub fn claim_submission(&self, session_id: &str) -> SubmitClaim {
        let mut map = self.guard();
        Self::purge(&mut map);
        match map.get_mut(session_id) {
            None => SubmitClaim::Missing,
            Some(session) if session.submitting => SubmitClaim::InFlight,
            Some(session) => {
                session.submitting = true;
                SubmitClaim::Claimed(Box::new(session.clone()))
            }
        }
    }

    pub fn append_file(&self, session_id: &str, file: DraftFile) -> bool {
        let mut map = self.guard();
        Self::purge(&mut map);
        match map.get_mut(session_id) {
            Some(session) => {
                session.files.push(file);
                true
            }
            None => false,
        }
    }

    /// Records what the picker returned. `false` means the session is gone.
    pub fn remember_picked(&self, session_id: &str, paths: Vec<PathBuf>) -> bool {
        let mut map = self.guard();
        Self::purge(&mut map);
        match map.get_mut(session_id) {
            Some(session) => {
                session.picked.extend(paths);
                true
            }
            None => false,
        }
    }

    /// `None` means the session is gone; `Some(false)` means the path was not
    /// picked in this session and must not be uploaded.
    pub fn is_picked(&self, session_id: &str, path: &Path) -> Option<bool> {
        let mut map = self.guard();
        Self::purge(&mut map);
        map.get(session_id)
            .map(|session| session.picked.contains(path))
    }

    /// Removes one name and returns what is left. `None` means the session is
    /// gone, not that the file was absent.
    pub fn remove_file(&self, session_id: &str, name: &str) -> Option<Vec<DraftFile>> {
        let mut map = self.guard();
        Self::purge(&mut map);
        let session = map.get_mut(session_id)?;
        session.files.retain(|file| file.name != name);
        Some(session.files.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(activity_id: &str, expires_in: Duration) -> SubmissionSession {
        SubmissionSession {
            activity_id: activity_id.to_string(),
            cmid: 1,
            form: crate::moodle::assign::SubmissionForm {
                action: String::new(),
                hidden: Vec::new(),
                sesskey: "test-sesskey".to_string(),
                cmid: 1,
                user_id: 1,
                itemid: String::new(),
                repo_id: String::new(),
                client_id: String::new(),
                context_id: 0,
                max_files: None,
                max_bytes: None,
                max_area_bytes: None,
                accepted_types: Vec::new(),
                has_files: false,
                has_online_text: false,
                online_text: String::new(),
                online_text_format: 0,
                online_text_itemid: String::new(),
                requires_statement: false,
                statement_html: None,
                existing_files: Vec::new(),
            },
            comment_target: None,
            files: Vec::new(),
            requires_statement: false,
            statement_html: None,
            group_submission: false,
            picked: HashSet::new(),
            expires_at: Instant::now() + expires_in,
            submitting: false,
        }
    }

    #[test]
    fn a_new_session_for_an_activity_replaces_the_old_one() {
        let store = SubmissionStore::new();
        assert_eq!(
            store.insert("first".into(), session("assign:1", SESSION_TTL)),
            StartOutcome::Started
        );
        assert_eq!(
            store.insert("second".into(), session("assign:1", SESSION_TTL)),
            StartOutcome::Started
        );

        assert!(store.get("first").is_none());
        assert!(store.get("second").is_some());
    }

    #[test]
    fn a_start_is_refused_while_the_activity_is_submitting() {
        let store = SubmissionStore::new();
        store.insert("first".into(), session("assign:1", SESSION_TTL));
        assert!(matches!(
            store.claim_submission("first"),
            SubmitClaim::Claimed(_)
        ));
        assert!(store.activity_in_flight("assign:1"));

        assert_eq!(
            store.insert("second".into(), session("assign:1", SESSION_TTL)),
            StartOutcome::InFlight
        );
        assert!(
            store.get("first").is_some(),
            "the session in flight must not be evicted"
        );
        assert_eq!(
            store.insert("other".into(), session("assign:2", SESSION_TTL)),
            StartOutcome::Started
        );
    }

    #[test]
    fn the_second_claim_reports_a_flow_in_flight() {
        let store = SubmissionStore::new();
        store.insert("s".into(), session("assign:1", SESSION_TTL));

        assert!(matches!(
            store.claim_submission("s"),
            SubmitClaim::Claimed(_)
        ));
        assert!(matches!(store.claim_submission("s"), SubmitClaim::InFlight));
        assert!(matches!(
            store.claim_submission("missing"),
            SubmitClaim::Missing
        ));
    }

    #[test]
    fn only_the_files_picked_in_the_session_may_be_uploaded() {
        let store = SubmissionStore::new();
        store.insert("s".into(), session("assign:1", SESSION_TTL));
        let picked = PathBuf::from("C:\\tmp\\entrega.pdf");

        assert_eq!(
            store.is_picked("s", &picked),
            Some(false),
            "nothing is uploadable before the picker records it"
        );
        assert!(store.remember_picked("s", vec![picked.clone()]));
        assert_eq!(store.is_picked("s", &picked), Some(true));
        assert_eq!(
            store.is_picked("s", Path::new("C:\\tmp\\otro.pdf")),
            Some(false)
        );
        assert_eq!(store.is_picked("missing", &picked), None);
        assert!(
            !store.remember_picked("missing", vec![picked]),
            "a dead session cannot record picks"
        );
    }

    #[test]
    fn an_expired_session_is_never_returned() {
        let store = SubmissionStore::new();
        store.insert("s".into(), session("assign:1", Duration::from_secs(0)));

        assert!(store.get("s").is_none());
        assert!(matches!(store.claim_submission("s"), SubmitClaim::Missing));
    }
}
