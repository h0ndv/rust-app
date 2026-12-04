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
covered by tests instead of by a forced write. `Status` is `[ ]` until the row runs,
then `PASS` or `FAIL`; `Evidence` names the artifact recorded in the log below.

| # | Case | Steps | Expected app result | Expected Moodle result | Evidence | Status |
| - | ---- | ----- | ------------------- | ---------------------- | -------- | ------ |
| 1 | Text-only assignment: begin, type text, save draft, confirm | Open Tasks, open the assignment, choose Edit submission, type text in the online text box, choose Review and submit, then Submit. | The editor reports `submitted` and refreshes the detail. | The assignment page shows the text as submitted. | Result banner and Moodle submission page | [ ] |
| 2 | File-only: upload one accepted file, remove it, upload it again, submit | Choose Edit submission, attach one accepted file, wait for its size to appear, remove it, attach it again, choose Review and submit, then Submit. | Each upload and removal is confirmed; the final submit reports `submitted`. | The page shows exactly the final file. | File list before submit and Moodle page after | PASS |
| 3 | Text + file + required submission statement | Choose Edit submission, type text, attach one accepted file, choose Review and submit, accept the statement, then Submit. | The statement is offered, and the submit reports `submitted`. | The page shows the text, the file and the accepted statement. | Review screen and Moodle page after | [ ] |
| 4 | Multiple files and limits (only if the assignment allows them) | Attach files until the assignment's file count or total size is reached, then attempt one more; submit the accepted set. | The app enforces the parsed count, size and type limits before POST. | The page shows the accepted files and no extra file. | Error message and Moodle file list | [ ] |
| 5 | Rejected file: wrong extension or too large | Attach a wrong-type file; repeat with a file over the size limit or over the area limit. | A localized error appears, and no draft item is created. | The draft area does not gain the rejected file. | Error message and Moodle draft area | PASS |
| 6 | Submission comment before and after submitting | Post a comment in the comments box before submitting; submit; post a second comment. | The comment is posted and the list is refreshed each time. | The comment appears in Moodle once. | Comment list and Moodle comments | PASS |
| 7 | Session expiry or app restart while editing | Start the editor, type text and a comment, restart the app before submitting, reopen the assignment and finish the submission. | Text and comment survive the reseed; files are re-read; no silent duplicate submit. | A re-submit creates one submission, not two. | Detail after restart and Moodle submission count | [ ] |
| 8 | Closed, not open or group assignment | Open a closed assignment, one that has not opened yet, and a group assignment. | Read-only detail; no editor; no write command is offered. | Moodle shows the same state and receives no write. | Detail screens and re-read Moodle page | [ ] |
| 9 | After submitting a graded assignment | Submit an allowed graded assignment, then return to Tasks and to the detail. | The task list and detail show the submitted state; the grade appears if Moodle shows it. | Moodle shows the submission and the same grade. | Task list and Moodle grading page | [ ] |
| 10 | Offline or live page unavailable | Disconnect the network, open a submission detail, then reconnect and reload the assignment. | `live_unavailable` warning; the cached detail is readable; no editor. | Moodle receives no write. | Warning and re-read Moodle page | [ ] |
| 11 | Cancel or close the editor | Start the editor, upload a file, then choose Cancel; repeat by closing the app while the editor is open. | The session is dropped; no submission. | Moodle shows no submission; uploaded draft files may remain in the draft area. | Detail after cancel and Moodle summary | [ ] |
| 12 | Draft saved but confirmation not reached, and double submit | Automated coverage only: run `cargo test -p rust-app` and cite `src-tauri/tests/submission_flow.rs` for `draft_not_confirmed`, `confirm_unverified` and the in-flight claim. | `submit_saves_the_draft_and_confirms_it`, `a_failed_confirmation_is_reported_as_a_draft`, `a_second_submit_while_one_is_in_flight_is_refused` and `a_timed_out_save_reports_the_re_read_state` pass. | Do not force this manually; cite the test in the evidence log. | Test names and `cargo test` output | PASS |

## Evidence log

Record one row per run, not per assignment. Redact names, avatars, grades and tokens.
A row is only valid with both an app result and a Moodle result.

| Date | Build/commit | Row | App result | Moodle result | Notes |
| ---- | ------------ | --- | ---------- | ------------- | ----- |
| 2026-12-03 | `c6ae2d5` + uncommitted agent hook | 2, 5, 6 | Every upload returned `no_upload_repo`; the submit returned `failed` with `unknown`; the before-submission comment landed | No file and no submission; the comment is visible | The live edit forms return `repositories: []`; the app must discover the upload repository. The native picker was bypassed with the debug-only `pick_submission_files_agent` hook. |
| 2026-12-03 | `c6ae2d5` + uncommitted agent hook | 12 | `cargo test -p rust-app`: 329 passed, including 35 in `submission_flow.rs` | N/A (automated) | Covers `draft_not_confirmed`, `confirm_unverified` and the in-flight claim. |
| 2026-12-04 | `c6ae2d5` + uncommitted repository discovery | 2, 5, 6 | The 11 MB file was rejected with `file_too_large`; upload → delete → upload ended `submitted` with `agent_upload.txt`; both comments are in the detail | Moodle shows "Enviado para calificar" with `agent_upload.txt`; the comments are in the comment list | The upload repository (5) is discovered through `repository_ajax.php?action=list`; the native picker was bypassed with the debug-only agent hook. |

The 2026-12-04 pass was taken before the repository discovery was committed; replace
"uncommitted repository discovery" with that commit once it lands. A commit is required
before the gate can close.

## Failure protocol

- If a row fails, record `FAIL` with the exact error and the build/commit. Do not mark it
  passed and do not delete the evidence.
- Do not retry a write whose outcome is ambiguous before checking Moodle. Row 12 exists so
  a forced retry is never needed to learn what the app does.
- Open a separate fix task for the failed row; this plan changes no application behavior.
- The matrix passes only when every manual row has evidence on a clean build. Until then,
  the release gate stays open.
