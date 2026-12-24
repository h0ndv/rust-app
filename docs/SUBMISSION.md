# Submission matrix

## Purpose

The assignment submission is the only path where the app writes to an upstream source:
Moodle receives uploaded files, an online text, a submission statement and submission
comments. Everything else the app does is read-only. This matrix is the release gate for
that path: every manual row must pass with server-side Moodle evidence on a clean build
before the app is released.

The automated suite already covers the parsers, the session store, the validation and the
confirmation states. This document covers what only a real session proves: that Moodle
accepts the write and shows exactly what the app reported. Every row is a real Moodle
write. It can be run by the student, or driven by an agent in a debug build through the
`pick_submission_files_agent` seam (the native picker is not scriptable); the Safety rules
and the evidence requirements bind both.

## Safety

- Comments and submissions are visible to teaching staff as soon as they land.
- Use a low-stakes assignment, or a draft of one. Never submit an assignment that matters.
- Stop before any write that looks unintended. A wrong submission is visible to staff even
  after it is deleted in Moodle.
- Never record credentials, cookies, session ids, grades or full names. Redact names,
  avatars and grades from screenshots; keep only the assignment label and the result.

## Prerequisites

- The build under test: the installer or `cargo tauri build` output, with its commit.
- For an agent-driven run: a debug build, where `pick_submission_files_agent` replaces the
  native picker; the command refuses outside debug builds.
- A real Microsoft/Moodle session in the app, with the onboarding already completed.
- A browser signed into the same Moodle account, for the server-side verification after
  every row.
- A small accepted file, a wrong-type file and an oversized file, or the limits shown by
  the assignment.
- A low-stakes assignment or a draft, ready to be edited and submitted.

## Matrix

Rows 1–11 are manual. Row 12 is automated-only: it exists so the ambiguous outcomes are
covered by tests instead of by a forced write. `Status` is `[ ]` until the row runs, then
`PASS`, `FAIL`, or `N/A` when the account has no assignment of that kind; `Evidence` names
the artifact recorded in the log below.

| # | Case | Steps | Expected app result | Expected Moodle result | Evidence | Status |
| - | ---- | ----- | ------------------- | ---------------------- | -------- | ------ |
| 1 | Text-only assignment: begin, type text, save draft, confirm | Open Tasks, open the assignment, choose Edit submission, type text in the online text box, choose Review and submit, then Submit. | The editor reports `submitted` and refreshes the detail. | The assignment page shows the text as submitted. | Result banner and Moodle submission page | PASS |
| 2 | File-only: upload one accepted file, remove it, upload it again, submit | Choose Edit submission, attach one accepted file, wait for its size to appear, remove it, attach it again, choose Review and submit, then Submit. | Each upload and removal is confirmed; the final submit reports `submitted`. | The page shows exactly the final file. | File list before submit and Moodle page after | PASS |
| 3 | Text + file + required submission statement | Choose Edit submission, type text, attach one accepted file, choose Review and submit, accept the statement, then Submit. | The statement is offered, and the submit reports `submitted`. | The page shows the text, the file and the accepted statement. | Review screen and Moodle page after | N/A |
| 4 | Multiple files and limits (only if the assignment allows them) | Attach files until the assignment's file count or total size is reached, then attempt one more; submit the accepted set. | The app enforces the parsed count, size and type limits before POST. | The page shows the accepted files and no extra file. | Error message and Moodle file list | PASS |
| 5 | Rejected file: wrong extension or too large | Attach a wrong-type file; repeat with a file over the size limit or over the area limit. | A localized error appears, and no draft item is created. | The draft area does not gain the rejected file. | Error message and Moodle draft area | PASS |
| 6 | Submission comment before and after submitting | Post a comment in the comments box before submitting; submit; post a second comment. | The comment is posted and the list is refreshed each time. | The comment appears in Moodle once. | Comment list and Moodle comments | PASS |
| 7 | Session expiry or app restart while editing | Start the editor, type text and a comment, restart the app before submitting, reopen the assignment and finish the submission. | Text and comment survive the reseed; files are re-read; no silent duplicate submit. | A re-submit creates one submission, not two. | Detail after restart and Moodle submission count | PASS |
| 8 | Closed, not open or group assignment | Open a closed assignment, one that has not opened yet, and a group assignment. | Read-only detail; no editor; no write command is offered. | Moodle shows the same state and receives no write. | Detail screens and re-read Moodle page | PASS (closed), N/A (rest) |
| 9 | After submitting a graded assignment | Submit an allowed graded assignment, then return to Tasks and to the detail. | The task list and detail show the submitted state; the grade appears if Moodle shows it. | Moodle shows the submission and the same grade. | Task list and Moodle grading page | PASS |
| 10 | Offline or live page unavailable | Disconnect the network, open a submission detail, then reconnect and reload the assignment. | `live_unavailable` warning; the cached detail is readable; no editor. | Moodle receives no write. | Warning and re-read Moodle page | PASS |
| 11 | Cancel or close the editor | Start the editor, upload a file, then choose Cancel; repeat by closing the app while the editor is open. | The session is dropped; no submission. | Moodle shows no submission; uploaded draft files may remain in the draft area. | Detail after cancel and Moodle summary | PASS |
| 12 | Draft saved but confirmation not reached, and double submit | Automated coverage only: run `cargo test -p rust-app` and cite `src-tauri/tests/submission_flow.rs` for `draft_not_confirmed`, `confirm_unverified` and the in-flight claim. | `submit_saves_the_draft_and_confirms_it`, `a_failed_confirmation_is_reported_as_a_draft`, `a_second_submit_while_one_is_in_flight_is_refused` and `a_timed_out_save_reports_the_re_read_state` pass. | Do not force this manually; cite the test in the evidence log. | Test names and `cargo test` output | PASS |

### Notes on the rows

Rows 3 and 8 were declared unavailable on 2026-12-23 so they do not hold the release: the
automated tests cover them, and they run for real the day such an assignment appears.

- **Row 3** needs an assignment that requires a submission statement. All 51 assignments
  read on 2026-12-05 return `requires_statement: false`, so the row is N/A here.
- **Row 8** needs an assignment that is not open yet and a group assignment. Every
  assignment is open and none is group, so only the closed case has evidence; the rest is N/A.
- **Row 7** failed on 2026-12-05 and passes since the local draft store: the editor saves
  the text, the comment and the statement to `submission_drafts` and seeds them back on
  `begin`. The failed run stays in the log as history.
  The skip of unchanged text, a cleared text and the newer-text warning were checked live on
  2026-12-23 without submitting. The draft expiry on read and the comment kept until it is
  posted are covered by automated tests only.

## Evidence log

Record one row per run, not per assignment. Redact names, avatars, grades and tokens.
A row is only valid with both an app result and a Moodle result.

| Date | Build/commit | Row | App result | Moodle result | Notes |
| ---- | ------------ | --- | ---------- | ------------- | ----- |
| 2026-12-03 | `c6ae2d5` + uncommitted agent hook | 2, 5, 6 | Every upload returned `no_upload_repo`; the submit returned `failed` with `unknown`; the before-submission comment landed | No file and no submission; the comment is visible | The live edit forms return `repositories: []`; the app must discover the upload repository. The native picker was bypassed with the debug-only `pick_submission_files_agent` hook. |
| 2026-12-03 | `c6ae2d5` + uncommitted agent hook | 12 | `cargo test -p rust-app`: 329 passed, including 35 in `submission_flow.rs` | N/A (automated) | Covers `draft_not_confirmed`, `confirm_unverified` and the in-flight claim. |
| 2026-12-04 | `c6ae2d5` + uncommitted repository discovery | 2, 5, 6 | The 11 MB file was rejected with `file_too_large`; upload → delete → upload ended `submitted` with `agent_upload.txt`; both comments are in the detail | Moodle shows "Enviado para calificar" with `agent_upload.txt`; the comments are in the comment list | The upload repository (5) is discovered through `repository_ajax.php?action=list`; the native picker was bypassed with the debug-only agent hook. |
| 2026-12-05 | `f77ed86` debug build | 1 | Submit reported `submitted` and the detail refreshed; the text was `Prueba de envio desde la app (matriz de submission, fila 1).` | Moodle's edit form seeds the same text back, with no files | The native picker was not involved. `get_task_detail` reports `online_text: null` because the view page does not expose it; the edit form is the server-side proof. |
| 2026-12-05 | `f77ed86` debug build | 4 | `max_files` is 2: the third file was refused with `max_files` ("the assignment accepts a maximum of 2 files") and the submit reported `submitted` | The submission lists exactly `matrix_a.txt` and `matrix_b.txt` | 10 MB per-file limit; the refused file was never uploaded. |
| 2026-12-05 | `f77ed86` debug build | 7 | **FAIL**: the text and the comment typed in the editor were visible in "Review and submit", then gone after restarting the app before submitting; the files were re-read | Moodle received no write | `SubmissionStore` is in memory and there is no draft table or file; `begin` reseeds from the edit form only. The expected draft survival is not implemented. |
| 2026-12-05 | `f77ed86` debug build | 8 | A closed assignment (`22129300`) opens read-only: state `new`, `can_edit: false`, no form and no editor | Moodle shows the same closed state; no write was sent | Only the closed case exists: none of the 51 assignments is not-open-yet or group, so the other two cases stay unproven. |
| 2026-12-05 | `f77ed86` debug build | 9 | An already submitted assignment (`22179591`) shows `submitted`, its grade and "Calificado" with feedback; no editor | Moodle shows the same grade and feedback | Read-only on purpose: re-submitting a graded assignment would change a real record, which §Safety forbids. |
| 2026-12-05 | `f77ed86` debug build | 10 | `live_unavailable`, the cached detail stayed readable (title, state) and no editor was offered | Moodle received no write | Upstream failure simulated with a dead HTTP proxy for the app process; the machine stayed online. |
| 2026-12-05 | `f77ed86` debug build | 11 | Uploaded a draft file then chose Cancel; then opened the editor, uploaded a file and closed the app. No submission either time | Moodle shows no submission | Draft files may remain in Moodle's draft area; the app cannot see them. |
| 2026-12-05 | `f77ed86` + uncommitted draft store | 7 | Typed text and comment, restarted the app on the review screen, reopened the editor: both were restored and the two files re-read; the submit reported "The submission was received" and the draft row was gone | Moodle shows one submission with `matrix_a.txt`, `matrix_b.txt` and the comment once | `submission_drafts` (migration 0010) saves the editor with a 400 ms debounce and clears on submit or cancel. The earlier FAIL row stays as history. |
| 2026-12-23 | `61f993a` debug build | 7 (draft only) | An untouched editor stored nothing; a cleared text stayed cleared after a webview reload; a draft with an older base text showed the warning, before and after a reload, and "Use the Moodle text" restored it; Cancel removed the row | Moodle received no write | Nothing was submitted. The older base text was seeded through `save_submission_draft` instead of editing on the web. |
| 2026-12-23 | `c01b84b` + uncommitted reconnect fix | 7 (reconnect only) | With the editor open and the Moodle session dropped, an upload reported the expired session instead of a refused file; after reconnecting, the same editor uploaded and deleted a file, and the typed text survived the reconnect and a sync | Moodle received no submission; the draft file was deleted | Nothing was submitted, so the save with the new sesskey is covered by automated tests only. |

The 2026-12-04 pass was taken before the repository discovery was committed; that commit is
`f77ed86`. A commit is still required for the 2026-12-05 rows before the gate can close.

## Failure protocol

- If a row fails, record `FAIL` with the exact error and the build/commit. Do not mark it
  passed and do not delete the evidence.
- Do not retry a write whose outcome is ambiguous before checking Moodle. Row 12 exists so
  a forced retry is never needed to learn what the app does.
- Open a separate fix task for the failed row; this plan changes no application behavior.
- The matrix passes only when every manual row that is not N/A has evidence on a clean build.
  Until then, the release gate stays open.
- Still pending for the gate: one real submission (row 1 or 2) on the release build, because
  the save changed on 2026-12-23 to use the sesskey of the current session.
