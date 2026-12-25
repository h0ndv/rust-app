# Architecture

## 1. What the app is

A Windows desktop client that reads three separate academic systems for a Santo Tomás
student and presents them in one interface:

- **Moodle** for courses, assignments, resources, announcements and grade totals.
- **Ellucian Experience** for the class list and the weekly schedule.
- **Banner 9** for official grades and GPA.

The app reads all three and writes to exactly one place: the student's own Moodle
assignment submission, and only after an explicit action on the detail screen. Sync, the
scheduler, the tray, startup and every other command are read-only; no other source
accepts a write. All data lives in a local SQLite file; there is no central server, no
telemetry and no cloud account.

The app does not have a name yet. `rust-app` is the placeholder used by the repository, the bundle identifier and the binary.

## 2. Goals and non-goals

**Goals**

- One Microsoft login covers all three sources.
- "What is due" answered in seconds, with overdue items first.
- Courses, tasks, resources, schedule and grades without opening a browser.
- Background sync that never blocks the interface.
- Works offline with the last snapshot.
- Downloads Moodle attachments and opens them in the in-app WebView viewer.
- Submits an assignment (files, online text and the statement) from the assignment detail
  screen whenever Moodle itself offers the edit form, and posts submission comments from
  the same screen.

**Non-goals**

- Attendance. Not exposed by any verified source.
- Writing to Ellucian or Banner, editing course content, or any write the student did not
  start from the assignment detail screen.
- Recomputing averages or mixing Moodle and Banner grades.
- Storing passwords.
- Central server, accounts, ads or telemetry.
- Mobile apps, macOS or Linux in the first version.

## 3. Layers

```text
Dioxus UI (src/, WebAssembly)
   │  Transport::invoke(command, payload) / listen("sync://…")
   ▼
contracts            Serialize/Deserialize DTOs shared by both sides
   ▼
commands/            Tauri boundary: DTOs in, DTOs out, `{kind, message}` errors
   │
   ├── sync/         orchestrator, novelty rules, archiving, download queue
   ├── submission/   short-lived submission sessions; the only write to Moodle
   ├── db/           SQLite pool, repositories, schema, course linking
   ├── auth/         login windows, cookie bridge, source health
   ├── http/         rate-limited reqwest client
   └── moodle/  ellucian/  banner/     one adapter per source
```

The interface never talks to Moodle, Ellucian or Banner. It only calls commands, and
Rust owns every decision. Both sides share one set of types in `crates/contracts`, so a
command rename breaks the build instead of the running app.

## 4. Module map

| Path                      | Responsibility                                                             |
| ------------------------- | -------------------------------------------------------------------------- |
| `crates/contracts/`       | DTOs, commands payloads and `AppError` wire types shared by both sides     |
| `src/`                    | Dioxus app: router, context, transport, theme, formatting, i18n            |
| `src/components/`         | Shell, top bar, sidebar, status chips, toasts and component primitives     |
| `src/features/`           | One module per screen; renders from a DTO, holds no global state           |
| `tests/`                  | Dioxus SSR tests for the interface                                         |
| `locales/`                | `en.yml` and `es.yml`, loaded at compile time by `rust-i18n`               |
| `assets/`                 | Tailwind sources, generated `app.css`, self-hosted fonts and licences      |
| `src-tauri/src/lib.rs`    | Builder, setup, DB bootstrap, command registry                             |
| `src-tauri/src/state.rs`  | `AppState { pool, repo, sync, downloads_fallback }`                        |
| `src-tauri/src/error.rs`  | `AppError` with `kind` and a technical message                             |
| `src-tauri/src/events.rs` | Injected event emitter type shared by auth, sync and downloads             |
| `src-tauri/src/http/`     | `HttpClient` (timeout, 4 in flight), `RateLimiter` (6/s, 600/run)          |
| `src-tauri/src/auth/`     | `Source`, `SessionState`, `SessionManager`, login windows, cookies, health |
| `src-tauri/src/moodle/`   | AJAX client, HTML/JSON parsers, models, assignment submission parsers      |
| `src-tauri/src/submission/` | Submission sessions, validation and the only write path                  |
| `src-tauri/src/ellucian/` | Query descriptors, parsers, GraphQL-style client                           |
| `src-tauri/src/banner/`   | Grades client, `eval_json` fallback, parsers                               |
| `src-tauri/src/db/`       | `connect`, `migrate`, models, `Repo`, `linking`                            |
| `src-tauri/src/sync/`     | `SyncOrchestrator`, `diff`, `downloads`, source traits                     |
| `src-tauri/src/commands/` | Commands and DTOs consumed by the UI                                       |
| `src-tauri/migrations/`   | Versioned SQLite schema                                                    |
| `src-tauri/tests/`        | Integration tests and real fixtures                                        |

## 5. Runtime and threading rules

These are not style preferences. Each one exists because the alternative hung the app.

- **Commands that open windows are `async`.** Creating a `WebviewWindow` from a sync
  command blocks the main thread inside `build()` and leaves the process
  `Responding=False`.
- **`cookies_for_url` always runs inside `spawn_blocking`**, never on the main thread
  and never from a window event handler.
- **The library does not import Tauri's `Emitter`.** Events are injected as
  `EventEmitter = Arc<dyn Fn(&str, Value)>` from `lib.rs`. `AppHandle::emit`
  monomorphises Tauri into the crate and pulls `WebView2Loader.dll` into test binaries,
  which then fail to start with `STATUS_ENTRYPOINT_NOT_FOUND`.
- **One runtime.** Everything runs on `tauri::async_runtime`; background loops use
  `tauri::async_runtime::spawn`, not `tokio::spawn` from `setup` (that panics with
  "there is no reactor running").
- **Body reads have their own timeout.** `reqwest`'s `timeout` covers headers, not the
  body. `http::read_text` and `http::read_bytes` wrap the read.

## 6. Authentication

The WebView2 profile on disk is the single source of truth for cookies. They are never
copied to SQLite and never logged.

### Flow

1. The student presses connect. `SessionManager::connect_all` walks
   **Ellucian → Moodle → Banner** because Ellucian starts the SAML chain and the
   Microsoft session it leaves behind is reused by the other two.
2. Each source opens the shared `auth` window, navigates, waits for its final page and
   reads the cookies with `cookies_for_url`.
3. The session is confirmed with a real request (Moodle `/my/`, a minimal GraphQL
   query, Banner `/term`) before the source is marked healthy.
4. The window hides and closes. Cookies stay in the profile.

### State machine

`Disconnected → Connecting(source) → Connected | Partial`, plus `Expired(source)` when
a source that used to work starts rejecting requests. Any failure makes the session
`Partial`; the other sources keep working.

### Session lifetime

`MoodleSession`, `ustc-exp.sid` and `JSESSIONID` are **session cookies without an
expiry date**. WebView2 drops them when the process ends, so every app restart starts
without a session. The Microsoft cookies do survive (`ESTSAUTHPERSISTENT`,
`AADSSOTILES`), which makes reconnection a click with no password and no MFA.

The app must treat "no session" as a normal startup state, not as an error. Every session
transition emits `session://changed` through the injected emitter. The app opens with the
cached snapshot and a reconnect chip; onboarding is only the first run with no local data.

### Health

Each source is checked every 15 minutes and when the main window regains focus, with a
60-second debounce. A health check is a cheap authenticated request; an expired session
returns `false`, not an error. Moodle bounces an expired cookie around its login page, so
the HTTP client stops at `/login/index.php` and reports `Unauthorized` instead of a network
error. A rejected Moodle login is retried once; `RUST_LOG=rust_app_lib=debug` prints the host
and path of every login step.

## 7. Sync pipeline

`SyncOrchestrator::run(trigger)` executes nine steps. Every source block has its own
`Result`, so a failure is recorded and the run continues. Steps 3 and 4 run at the same time
as 5 and as 6: they are three servers, and Moodle alone takes longer than the other two.

1. Reset the request budget, close stale `running` runs as `failed`, open a `sync_runs` row.
2. Health of the three sources → `source_status`.
3. Moodle: enrolled courses and the calendar (used as a due-date fallback for quizzes).
4. Moodle: one request for the sections of a course, then activities, assignments,
   attachments and announcements, and one grade overview for the totals of every course.
5. Ellucian: classes and the schedule for those classes.
6. Banner: academic periods, levels and grades for the current period.
7. Link catalogs (`link_courses`, `course_rows`, `course_groups`) and upsert them.
8. Persist Banner grades and the Ellucian schedule against the linked courses.
9. Mark synced courses, archive stale items and close the run as `ok`, `partial` or
   `failed`.

### Rules that matter

- **Baseline per course.** If a course has no activities yet, everything found in that
  run is stored as already acknowledged. Later runs leave `acknowledged_at` NULL for
  new items and write an event in `events`.
- **Nothing is deleted.** An item that stops appearing is archived after 7 days unseen,
  and only if its course synced successfully in the last hour.
- **Budget.** 6 requests per second, 600 per run, 4 in flight. Downloads, task details and
  submissions share the pace but not the 600, so they never run out of it. Exhausting the budget
  ends the run as `partial` without losing data.
- **Cancellation.** A `CancellationToken` is checked between courses. Cancelling marks
  the run `partial` with the error `cancelada`.
- **Interrupted runs.** A run that dies with the process leaves `running`; the next run
  closes it as `failed`.

### Measured cost

Real account, 8 courses, 2026-12-23: 301 s and 212 requests before the changes below, 60 and
63 s (69 requests each) after them. The first run of the day also reads the 109 settled
pages and has not been timed since. The design target is 60 seconds.

- **Moodle serves one request at a time per session.** Four parallel reads of one page
  answered after 1.7, 3.1, 4.4 and 5.8 s, so concurrency saves little and only fewer requests
  make the sync faster.
- **Settled pages are read once a day.** `url`, `quiz`, `feedback`, `h5pactivity`, `scorm`,
  `forum` and `page` activities; `activities.page_read_at` dates the last read, so a file added
  to a listed forum can take a day to appear. Folders are read on every run, and so is the news
  forum, for the announcements.
- **The news forum is looked up once a day.** Its link is on the course page, the heaviest one,
  so `news_forums` keeps the address, or that the course has none. An address that stops
  answering is looked up again in the same run; a forum added to a course without one can take
  a day to appear.
- **Assignments are read again while they can change.** On every run: submitted without a
  grade, due within 14 days, overdue by less than 7, or without a due date. A graded one and
  one long overdue keep the stored copy until their detail is opened. This rule reads
  20 assignments on that account, about 24 s.
- **No database work inside a page future.** Pages are read four at a time while earlier ones
  are stored; a future that held a pool connection would starve that write.

## 8. Submission pipeline (the only write path)

Reading is what the app does; writing is one narrow exception. Four commands write over
POST — `upload_submission_file`, `delete_submission_file`, `submit_assignment` and
`add_submission_comment` — and only after the student acts on the detail screen.
`get_task_detail` GETs the assignment page and POSTs the read-only comment list;
`begin_submission` only GETs, and `pick_submission_files` and `cancel_submission` make no
Moodle request at all. The sync has no reference to `SubmissionService`, `MoodleClient`
keeps its write methods private behind the `SubmissionClient` trait, and no background task
can start a flow.

### Modules

| Path                         | Responsibility                                                                    |
| ---------------------------- | --------------------------------------------------------------------------------- |
| `moodle/assign.rs`           | View, edit form, confirmation, upload, draft list and comment parsers; targets; `SubmissionClient` |
| `submission/mod.rs`          | `SubmissionService`: begin, upload, delete, submit, cancel and comments            |
| `submission/store.rs`        | `SubmissionStore`: sessions keyed by id, TTL and the per-activity in-flight claim   |
| `commands/submission.rs`     | The eight commands and the `TaskDetailDto` assembly                                |
| `crates/contracts`           | `TaskDetailDto`, `SubmissionFormDto`, `SubmissionFileDto`, `SubmitOutcome` and codes |
| `http/mod.rs`                | `post_form`, `post_form_ajax`, `post_multipart`                                    |
| `lib.rs`                     | One `SubmissionService` over the shared `HttpClient` and `SessionManager`; dialog plugin |

### The flow

1. `get_task_detail` reads the local activity and course group, requires `modtype=assign`
   and a cmid, then fetches and parses the live view page. A page that cannot be fetched
   or parsed is not an error: the detail is the local snapshot (stored description,
   status, dates and grade) with the `live_unavailable` warning and no editor, so an
   offline read still shows the assignment. If the page offers `action=editsubmission`,
   it fetches and parses the edit form. The form is the gate: dates never decide, and
   `error/nopermission` or a closed notice makes the detail read-only instead of an
   error. A failed edit-form read is a warning too: the detail degrades to
   `can_edit = false` with `edit_form_unavailable`, because a preview form is not worth
   losing the page over. Comments are a secondary read: a failure becomes a warning. A
   graded page refreshes `activities.grade`, `graded` and `submitted` with a narrow
   `UPDATE`, and only when the page's state parses.
2. `begin_submission` refuses a group activity, a page with no form (`closed`, `not_open`,
   `not_editable`) and an activity already writing (`in_flight`), learns whether the
   confirmation will ask for the statement, stores a session and returns the form with its
   `session_id` and `expires_at`.
3. `pick_submission_files` opens the native multi-file dialog in `spawn_blocking`, filtered
   by the form's accepted extensions, and returns name, size and path of each file.
4. `upload_submission_file` validates the file before any request: the assignment accepts
   files, the form has an upload repository, the path is a file, and the size, the draft
   area total, the file count and the extension fit the parsed limits. It uploads and
   remembers the name the server confirmed.
5. `delete_submission_file` deletes only a name the session holds, so a stale screen cannot
   remove a file the student did not choose.
6. `submit_assignment` claims the session, re-lists the draft area and compares the exact
   names, saves with `submitbutton=Guardar cambios`, and when Moodle kept a draft posts the
   confirmation with `submitbutton=Continuar` and `submissionstatement=1` when required.
   The session is consumed, the page is re-read, and the answer carries a refreshed detail.
7. `cancel_submission` drops the session and the local draft and writes nothing to Moodle.
8. `add_submission_comment` posts one comment after re-reading the page, and proves it
   landed by comparing the comment list before and after.

`save_submission_draft` never reaches Moodle: it keeps the editor's text, comment and
statement in `submission_drafts` so a restart does not lose them. An untouched editor
stores nothing, a draft older than seven days is ignored, and once a submission lands only
the comment stays, until it is posted. `base_text` is Moodle's text when the draft was
written: when it no longer matches the form, the editor keeps the draft, warns that Moodle
has a newer text and offers it.

### The session store

- **30-minute TTL.** A sesskey, a draft itemid and a form action stop being current long
  before an hour. Expired sessions are purged on every access.
- **One session per activity.** Starting the editor again replaces the previous session for
  that activity.
- **Per-activity in-flight claim.** `begin` refuses while any session of the activity is
  writing, and `submit` claims atomically, so two windows cannot post twice. The session is
  removed when the flow ends, except when the login was gone: Moodle turned the request away
  before writing, so the claim is released and the same text and files can be sent after
  reconnecting.
- **An open editor survives a reconnect.** The writes use the sesskey of the current Moodle
  session instead of the one in the form.
- The session owns the form action and hidden fields, the draft itemid, the
  upload repository, the limits, the accepted types, the statement and the comment target.
  The interface sees the form DTO and a session id; it never sees the sesskey, the hidden
  fields or the comment target.

### Sanitization

Moodle HTML never reaches the interface raw. `sanitize_html` runs `ammonia` with a fixed
structural allowlist (`p`, `br`, inline formatting, lists, headings, tables, `code`,
`pre`, `blockquote`, `div`, `span`). Every attribute is dropped except `colspan`,
`rowspan`, `span` and `start`, and no URL scheme is allowed, so a link keeps its text and
an image disappears. The description, the statement, the feedback and the comments all go
through it, including the comment list the parser keeps.

Online text is the reverse direction: `text_to_html` escapes the textarea and turns blank
lines into paragraphs before saving, and `html_to_text` flattens the HTML Moodle already
stored so the editor shows plain text and an unchanged submission round-trips.

### Results

`begin`, upload, delete and pick return a DTO with an optional stable `code`.
`submit_assignment` returns `SubmitOutcome { state, code, message, detail }`:

- `submitted`: the page shows the submission.
- `draft_not_confirmed`: the save landed as a draft but the confirmation did not (missing
  page, refused statement, unreadable answer); the code is `confirm_failed`. The UI says
  the draft was saved and was not sent for grading.
- `failed`: the outcome is not confirmed. Nothing may have landed, or a draft may be
  waiting in the draft area (`confirm_unverified`); the UI refreshes before offering a
  retry.

A detail never fails on a partial read: it carries warning tokens instead. The page
notice, when there is one, arrives first; then `live_unavailable` (the page could not be
fetched or parsed, so the body is the local snapshot), `edit_form_unavailable` (the
preview form could not be read) and `comments_unavailable`.

These are the coded refusals the backend can report:

| Code                                                      | When                                                                    |
| --------------------------------------------------------- | ----------------------------------------------------------------------- |
| `closed`, `not_open`, `not_editable`                      | The page offers no edit form, or a notice rejects the save              |
| `group_not_supported`                                     | The assignment has a `Grupo` row                                        |
| `in_flight`                                               | Another flow for the same activity is running                           |
| `session_expired`                                         | The session id is unknown or older than 30 minutes                     |
| `no_files`, `no_upload_repo`                              | The form has no file area or no upload repository                      |
| `invalid_file`, `file_not_found`                          | The picked path is not a usable file, or the session lacks that name   |
| `file_too_large`, `area_too_large`, `max_files`, `file_type` | The file breaks the parsed size, count or extension limits          |
| `area_unverified`                                         | An existing draft size is unknown, so the area limit cannot be checked |
| `upload_rejected`                                         | The upload endpoint answered with an error                             |
| `statement_required`                                      | The statement is required and was not accepted                         |
| `file_missing`                                            | The draft list does not match the files the session expects            |
| `submission_modified`                                     | Moodle rejected the save because the submission changed since the form was read |
| `empty`                                                   | Moodle rejected the save because there is nothing to submit            |
| `confirm_failed`                                          | The draft was saved but the confirmation did not complete              |
| `confirm_unverified`                                      | The confirmation answer could not be verified; refresh before retrying |
| `unknown`                                                 | A rejected save whose notice matches none of the above                 |

A `failed` run leaves the local row untouched, with one exception: a failed run that
carries the page it re-read (an unverified confirmation) clears only `content_hash`, so
the next sync reads the activity again instead of trusting a stale hash. Its `submitted`,
`graded` and grade are not touched, because an unverified answer is not proof that nothing
landed. A landed run updates `activities` (`submitted`, grade, dates, status) and clears
`content_hash` so the next sync re-reads the page; a draft over an earlier submission
keeps the row submitted, and an unreadable answer is never reported as "nothing was sent".
The grade in a refreshed detail is persisted by a narrow `UPDATE` that never clears it and
also writes `submitted`, so a graded row can never keep `submitted = false`.

### The dialog capability

`src-tauri/capabilities/default.json` grants `dialog:default` to the main window, and
`pick_submission_files` is its only user. The backend validates every selected path before
uploading; the interface shows name, size and a remove button, and no path is logged.

## 9. Data model

SQLite in WAL mode at `%APPDATA%\com.santotomas.rustapp\panel.db`, with
`synchronous=NORMAL` and the WAL capped at 8 MB. `PRAGMA optimize` and a truncating
checkpoint run after every sync.

| Table             | Holds                                                         |
| ----------------- | ------------------------------------------------------------- |
| `course_groups`   | One row per course code (`IGR-00167`)                         |
| `courses`         | One row per real section; holds both Moodle id and Banner CRN |
| `sections`        | Units inside a course page                                    |
| `activities`      | Assignments, quizzes, forums; status, due dates, hash         |
| `files`           | Attachments and resources with `local_path` and hash          |
| `grade_items`     | Banner and Moodle grade rows, kept separate by `source`       |
| `grade_totals`    | One total per course, term and source                         |
| `grade_gpa`       | The Banner term and cumulative GPA, one row per term          |
| `recent_searches` | The last five queries the user searched                       |
| `schedule_events` | Weekly blocks with room, building and instructor              |
| `announcements`   | Forum posts                                                   |
| `news_forums`     | Where each course publishes them, looked up once a day        |
| `events`          | Local novelty log used by Novedades                           |
| `sync_runs`       | Result, duration, request count and per-source errors         |
| `source_status`   | Last health check per source                                  |
| `settings`        | Key/value preferences                                         |
| `search_index`    | FTS5 over activities, files and announcements                 |

**No foreign keys on purpose.** The sync writes each source before the union, so a
child row can legitimately arrive before its course. Integrity comes from the upsert
order, and nothing is deleted on a source failure.

`last_seen_at` exists only to support the 7-day archiving rule; `first_seen_at` and
`acknowledged_at` drive the "new" badge.

## 10. Course linking

A course may exist in Moodle, in Banner, or in both. The app never hides one.

1. **CRN**: the prefix of the Moodle shortname (`30061.202620`) against Banner's
   `courseReferenceNumber` (`30061`). This survives course renames.
2. **Code and section**: `(IGR-00167-00G)` inside the Moodle full name against
   Banner's `subjectCode`, `courseNumber` and `section`.

The term must match when both sides carry one. Grouping is by code, so lecture and lab
appear under the same card with two sections.

## 11. Interface

The interface is Rust: Dioxus 0.7 with client-side rendering, compiled to WebAssembly
and embedded in the Tauri window. There is no Node toolchain; the only JavaScript is the
wasm-bindgen glue that `dx` generates.

- **Entry point.** `src/lib.rs` declares the modules and, for `wasm32`, launches `App`.
  `src/main.rs` starts the same app for `dx serve`. `src/app.rs` builds the context,
  runs four startup probes (`get_settings`, `has_local_data`, `session_state`,
  `recovery_notice`) and decides between onboarding and the shell.
- **Routing.** `src/router.rs` derives `Routable`; `AppShell` is the layout and every
  screen is a feature module under `src/features/`. Paths mirror the Spanish UI
  (`/ramos`, `/tareas`, `/recursos`, `/notas`, `/horario`, `/novedades`, `/buscar`,
  `/ajustes`) and the course route carries an optional focus.
- **State.** One `AppContext` in Dioxus context holds the `Api`, the session, the sync
  view, the language, the toast queue and a `data_version` counter. Screens read it with
  `use_app()`. A finished sync bumps `data_version`, and every screen refetches on the
  change.
- **Transport.** `src/transport.rs` defines `async_trait Transport`. The `wasm32`
  implementation calls `__TAURI__.core.invoke` (the window is created with
  `withGlobalTauri`), serializes args with `serde-wasm-bindgen`'s JSON-compatible mode
  because the default emits ES maps Tauri cannot read, and decodes rejections into
  `UiError`. Native builds use `UnsupportedTransport`; tests inject a fake.
- **Events.** `src/events.rs` subscribes to the Tauri events the screens need
  (`session://changed`, `sync://progress`, `sync://finished` and the four `download://`
  ones). Each subscription returns a `Listener` that keeps the JS closure alive and calls
  the unlisten function before releasing it, so a pending `listen` can never hand Tauri a
  freed callback.
- **Tray and background.** `src-tauri/src/tray.rs` adds the notification-area icon with
  Open / Sync now / Quit, labelled from `settings.language` at startup. Closing the main
  window prevents the close and hides it, so the process, `spawn_scheduler` and the
  notification listener survive; only Quit exits.
- **Copy and locale.** `rust-i18n` compiles `locales/en.yml` and `locales/es.yml`.
  `settings.language` drives the catalog, the document language and date formatting.
  Rust sends stable English codes and serialized `AppError` objects, so rewording a
  screen never needs a Rust change.
- **Theme.** `src/theme.rs` applies `settings.theme` at boot and listens to
  `prefers-color-scheme` for the `system` value; `dark` is a class on the root.
- **Assets.** `src/app.rs` registers `asset!("/assets/app.css")` and the fonts folder;
  `assets/app.css` is generated by the standalone Tailwind binary from
  `assets/tailwind.css` and the class strings in `src/**/*.rs`.
- **CSP.** `src-tauri/tauri.conf.json` keeps `'self'`, `data:` images,
  `wasm-unsafe-eval`, inline styles and the IPC endpoints, and blocks every other
  origin. The browser window shares the authenticated WebView2 profile, so the policy
  is also the security boundary for source pages opened in it.

## 12. Commands and DTOs

`commands/` exposes 45 commands. Reads return DTOs re-exported by `commands/dto.rs` from
`crates/contracts`; the UI never sees database models and the backend never sees
interface types. Only `upload_submission_file`, `delete_submission_file`,
`submit_assignment` and `add_submission_comment` write; `get_task_detail` and
`begin_submission` read the live assignment page, and `pick_submission_files` and
`cancel_submission` do not touch Moodle.

| Group      | Commands                                                                                                                                              |
| ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Session    | `connect(source?)`, `session_state`, `refresh_session`                                                                                                |
| Sync       | `start_sync`, `cancel_sync`, `sync_status`                                                                                                            |
| Reads      | `get_dashboard`, `has_local_data`, `list_courses`, `get_course`, `list_tasks`, `list_resources`, `list_grades`, `get_schedule`, `list_news`, `list_sync_runs`, `list_source_status`, `list_archive`, `search`, `recent_searches` |
| Submission | `get_task_detail`, `begin_submission`, `upload_submission_file`, `delete_submission_file`, `pick_submission_files`, `submit_assignment`, `cancel_submission`, `add_submission_comment` |
| Settings   | `get_settings`, `save_settings`, `set_language`, `set_theme`, `set_window_theme`, `pick_downloads_folder`                                                                                   |
| Downloads  | `download_file`, `open_downloaded`, `open_downloads_folder`                                                                                          |
| Actions    | `acknowledge`, `acknowledge_all`, `open_in_app`, `export_data`, `export_calendar`, `clear_downloads`, `recovery_notice`, `reset_onboarding`, `clear_data`, `notification_permission`, `request_notification_permission`, `send_notification` |

Filters (`TaskFilter`, `ResourceFilter`) travel lowercase so the JSON stays
`"overdue"`, `"new"`. `no_data` is spelled out in the enum because the lowercase rename
would produce `nodata`.

Novedades reads unread rows straight from `activities`, `files` and `announcements`;
`acknowledge` updates the entity and the `events` novelty log in one call, and the
interface bumps `data_version` so the badge clears on every screen. `acknowledge_all` does
the same for every unread row, or for one kind. Opening an item from Novedades marks it as
read.

Search runs while the user types. `search` takes a `remember` flag, so only a submitted
query, or one whose result was opened, enters `recent_searches`. A Moodle resource that
matches together with its own file is returned once, as the file.

The interface language lives in `settings.language` and defaults to `"en"`. Adding a
language is a `locales/<code>.yml` file plus a `Language` variant in `src/i18n.rs`; the
contracts and the commands stay untouched.

The top bar swaps light and dark and stores it with `set_theme`; Settings also offers
`system`. `set_window_theme` receives the preference, not the resolved colour: the media
query follows the window, so a fixed colour would hide the next change of the system.

The other settings are read where they are used: the scheduler reads
`settings.sync_interval_minutes` every minute, the download worker reads
`settings.downloads_dir` for each item, the interface applies `settings.theme` at boot
and on save, and notifications honor `settings.notifications`.

Events emitted by the backend: `session://changed`, `sync://progress`,
`sync://finished`, `download://started`, `download://progress`, `download://finished`,
`download://error`. The interface listens to all seven; `download_file` only queues the
job in the download worker and returns, then the UI follows `download://started` and the
`download://progress` byte counts (one every 256 KiB plus a final one) until the matching
`download://finished` or `download://error` arrives.

## 13. Decisions and tradeoffs

| Decision                                                                | Alternative                          | Why                                                                 | Cost if wrong                                                  |
| ----------------------------------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------- | -------------------------------------------------------------- |
| One trait per source (`MoodleSource`, `EllucianSource`, `BannerSource`) | A single `Sources` trait             | A new source is additive; a test fakes only what it needs           | Three traits instead of one                                    |
| `SyncDeps` struct                                                       | Five constructor arguments           | New dependencies do not change signatures                           | One more struct                                                |
| Injected `EventEmitter`                                                 | `AppHandle` inside the orchestrator  | Keeps Tauri out of the library and test binaries                    | One closure in `lib.rs`                                        |
| `async-trait`                                                           | Hand-written `BoxFuture`             | `dyn` needs boxing anyway; the macro removes 13 signatures of noise | One proc-macro dependency                                      |
| No foreign keys                                                         | `REFERENCES` + `ON DELETE CASCADE`   | Sync writes sources before the union                                | Orphan rows that archiving already tolerates                   |
| `last_seen_at` column                                                   | Reuse `first_seen_at`                | 7-day archiving needs the last time an item was seen                | One migration                                                  |
| Resources are files, not pages                                          | Fetch `mod/resource/view.php`        | The page redirects to the PDF; reading it as text hung the sync     | Attachment metadata comes from the link instead                |
| Baseline per course                                                     | Global first run                     | A new course added mid-semester should not flood Novedades          | A newly added course never marks its first items as new        |
| Dioxus in Rust                                                          | React plus Vite                      | One language for the whole app, no Node toolchain, shared DTOs      | Larger wasm bundle and a smaller component ecosystem            |
| `Transport` trait                                                       | Call `invoke` from every screen      | Tests render with a fake and stay offline                           | One indirection per command                                    |
| `crates/contracts`                                                      | Duplicate DTOs in both crates        | A wire mismatch breaks the build instead of a screen                | One crate and one dependency edge                               |
| `rust-i18n` catalogs                                                    | Rust-localized messages              | UI copy and date formatting change with the interface               | A catalog per language                                         |
| CSP plus a three-host allowlist                                         | Trust every URL the adapters produce | The browser window shares the authenticated WebView2 profile        | A source link outside those hosts is blocked by design         |
| Deep links carry the course group and an optional focus                 | Resolve ids inside the route         | Search and Novedades already join the source tables                 | A hit without a course stays unlinked                          |
| JSON snapshot of the durable tables                                     | Dump the SQLite file                 | A portable export does not need the WAL or the FTS index            | The search index and run logs are excluded; there is no import |
| Clear only the recorded download paths                                  | Wipe the downloads folder            | The folder is user-configurable and may be broad                    | A file not recorded in the database is left alone              |
| Move a corrupt database aside                                           | Delete it and start over             | The old file is the only way to recover data                        | A backup file stays beside the database                        |
| Submission writes only through explicit commands                        | Let sync, a retry or a background task write | A submission is the one change the student asks for; consent is the boundary | A background path could post without consent        |
| One session per activity with a 30-minute TTL                           | Persist the form, sesskey and itemid | Those values expire, and a stale draft writes to the wrong area     | The editor is reopened after 30 minutes                        |
| `ammonia` allowlist without attributes                                  | Render Moodle HTML in a sandboxed frame | The detail stays plain Dioxus markup; a link is text, not a navigation | Feedback tables lose links and images                      |
| Re-read the page before reporting an outcome                            | Trust the POST's status code         | Moodle answers 200 for a saved draft, an error page or a refused confirmation | One extra request per submission                      |

## 14. Extension points

**Add a data source**

1. Define `XSource` in `sync/sources.rs` and implement it on `LiveSources`.
2. Add a field to `SyncDeps`.
3. Add one block to `run_inner` with its own `Result`.
4. Add the tables it needs in a new migration; never edit an applied migration.
5. Add a `Source` variant only if it needs its own login and cookie.

**Add a screen**

1. Add the DTO in `crates/contracts/src/lib.rs`.
2. Add the read command in `commands/data.rs` and register it in `generate_handler!`.
3. Add the method to `src/api.rs` and the module under `src/features/`.
4. Add the route to `src/router.rs`; the sidebar entry is one row in
   `src/components/sidebar.rs`.
5. Add the copy to `locales/en.yml` and `locales/es.yml`, then regenerate
   `assets/app.css` if the screen introduces new classes.

**Add a command**

Keep it thin: read `AppState`, call a service, return `AppError` when it fails; it
serializes as `{kind, message}`.
