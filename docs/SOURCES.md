# Data sources: verified contracts

Everything here was captured from the real account through the app's own WebView2
session and replayed with `requests`. Nothing is inferred from documentation.

Re-check these notes whenever an adapter starts returning empty data. The capture
recipe at the end explains how to reproduce it.

## 1. Moodle

Base: `https://aulasvirtuales.santotomas.cl`
Cookie: `MoodleSession` (session cookie, dies with the process)

### AJAX envelope

All JSON calls go through:

```http
POST /lib/ajax/service.php?sesskey=<key>&info=<method>
Content-Type: application/json

[{"index": 0, "methodname": "<method>", "args": {...}}]
```

`sesskey` lives in `M.cfg` on `/my/courses.php` and is cached in memory per client, tied to
the `MoodleSession` cookie that issued it: a reconnect starts a new session and Moodle
rejects the previous key there with `invalidsesskey`.

**Methods used**

| Method                                                        | Args                                                                        | Result                                                                                           |
| ------------------------------------------------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `core_course_get_enrolled_courses_by_timeline_classification` | `{offset, limit, classification: "all", sort: "fullname", …}`               | `data.courses[]` with `id`, `fullname`, `shortname`, `coursecategory`                            |
| `core_calendar_get_action_events_by_timesort`                 | `{limitnum: 50, timesortfrom, timesortto, limittononsuspendedevents: true}` | `data.events[]` with `name`, `modulename`, `instance` (cmid), `timesort`, `overdue`, `course.id` |

`core_courseformat_get_state` takes `{courseid}` and answers a **JSON string** in `data`:
`section[]` (`number`, `title`, `cmlist` with the module ids in order) and `cm[]` (`id`, `name`,
`module`, `url`, `stealth`). It replaces one page per section. A `stealth`
module is reachable by link but not listed on the course page, so it is skipped; the general
section has a blank title. On 2026-12-23 it matched the 282 activities of the section pages in
id, name, type and URL. Those pages repeat the general section, which had put 37 activities
in the wrong one.

**Errors** arrive as `[{"error": true, "exception": {"errorcode": "requirelogin"}}]`.
Codes `servicerequireslogin`, `requirelogin`, `invalidsesskey`, `sessionexpired` and
`invalidlogin` mean the session is gone and map to `Unauthorized`. The file and comment
endpoints answer a 200 with `{"error": "<text>", "errorcode": "requireloginerror"}` instead,
checked on 2026-12-23; without reading the code it looks like a refused file.

### HTML pages

| Page                                       | What to read                                                                                         |
| ------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| `GET /course/view.php?id=<id>`             | The news forum link, once a day                                                                      |
| `GET /mod/assign/view.php?id=<cmid>`       | Submission status, dates, description, attachments                                                   |

**Activity list** (used for the news forum): `li.activity` elements with
`id="module-<cmid>"`, a `modtype_*` class and a `data-activityname` attribute holding the
visible name. There is **no `a.aalink`** in this Moodle 4.5 theme; the link is a plain
`a[href]`.

**Assignment status**: the container is a `div.submissionstatustable` (not a table),
with rows "Estado de la entrega" and "Estado de la calificación". Texts seen:
"Todavía no se han realizado envíos" and "Sin calificar".

**Dates**: `[data-region='activity-dates']` with
`Apertura: miércoles, 2 de septiembre de 2026, 00:00`, plus `Cierre` and `Corte`.

**Attachments**: `a[href*="pluginfile.php"]`, excluding `/theme_` (the favicon appears
on every page).

**Course total**: `GET /grade/report/user/index.php?id=<id>` returns **404** in this
installation. `GET /grade/report/overview/index.php` lists every course in
`table#overview-grade` (`.c0` name, `.c1` grade); on 2026-12-23 three of the eight rows
carry a total with comma decimals and the rest are `-`. Rows have no link or course id, so
they only match a course by its full name; padding rows carry `emptyrow`. The report has no
maximum. The sync stores a total when it is published, drops it when the row goes back to
`-`, and skips a name shared by two courses.

**Content types matter**: a `mod/resource/view.php` URL redirects to the PDF. Reading
that body as text stalls the sync, so resources are stored as files without fetching
the page.

### Assignment submission (the only write path)

Reading is what the app normally does. These requests are the exception, and they only run
from the submission commands after the student acts.

**Submission draft files**: the app addresses the draft area at its root. The upload posts
`savepath=/`, the delete posts `filepath=/`, and the list posts no `filepath` at all, so it
reads the root listing. Every non-folder entry counts as a draft file; the app never
creates a subfolder and never addresses a nested path.

```http
GET  /mod/assign/view.php?id=<cmid>
GET  /mod/assign/view.php?id=<cmid>&action=editsubmission
GET  /mod/assign/view.php?id=<cmid>&action=submit
POST /mod/assign/view.php                                   (the form's own action)
POST /repository/repository_ajax.php?action=upload
POST /repository/draftfiles_ajax.php                        action=list|delete
POST /comment/comment_ajax.php                              action=add|get
```

**View**: the same page the sync reads. `div.submissionstatustable` gives the status rows;
`.feedback .feedbacktable` gives the grade; the dates come from
`[data-region='activity-dates']`; attachments from `a[href*="pluginfile.php"]`.

**Edit form**: `form[id^="mform"]` on the edit page. An absent form is not a parse error:
a page with `error/nopermission` or a closed/not-open notice is read-only, and the form's
presence is the editability gate. The parse keeps:

- the hidden inputs, including `sesskey`, `id`, `userid` and `files_filemanager`;
- `textarea[name="onlinetext_editor[text]"]` with its `onlinetext_editor[format]` and
  `onlinetext_editor[itemid]` inputs;
- the `M.form_filemanager.init` configs: the submission one by
  `target=id_files_filemanager`, or by the `files_filemanager` itemid, with `itemid`, the
  upload `repo_id`, `context.id`, `maxfiles`, `maxbytes`, `areamaxbytes`, `accepted_types[]`
  and the current `list[]`;
- `input[name="submissionstatement"]` and its `label[for]`, which is the statement text.

**Save**: `POST` to the edit form's own `action`, normally `/mod/assign/view.php`, with the
hidden fields plus `files_filemanager` (the parsed itemid), `onlinetext_editor[text]` (the
textarea escaped into paragraphs), `onlinetext_editor[format]`,
`onlinetext_editor[itemid]`, `submissionstatement=1` when the form requires it, and
`submitbutton=Guardar cambios`. The sesskey is the one of the current session, not
the one the form shipped, because the form outlives a reconnect; the draft itemid stays
valid, since the draft area belongs to the user. An action pointing outside the Moodle origin is refused instead of sent.

**Confirmation**: when the save answers with a draft, the app fetches
`/mod/assign/view.php?id=<cmid>&action=submit`, takes the form that carries
`input[name="action"][value="confirmsubmit"]`, and posts its hidden fields plus
`submissionstatement=1` (when required) and `submitbutton=Continuar`. The answer is parsed
as a view page: only a status that parses as `submitted` proves the submission.

**Upload**: `POST /repository/repository_ajax.php?action=upload` as multipart, the file in
`repo_upload_file`, plus `sesskey`, `repo_id`, `itemid`, `ctx_id`, `savepath=/`, `title`
(the file name), `maxbytes`, `areamaxbytes` and one `accepted_types[]` per entry. A missing
`maxbytes` is read by the endpoint as 0 and rejects every non-empty file, so when the form
has no limit (no `maxbytes`, or Moodle's `-1` sentinel) the app sends `-1`; a literal `0`
in the form is sent as `0`. The response is `{"file": "<name>"}`, `{"error": "<text>"}`, or
`event=fileexists` with `newfile` and `existingfile`; an HTML body is a failure. The old
script also sent `author` and `license`; the app sends neither.

**Draft list / delete**: `POST /repository/draftfiles_ajax.php` with
`X-Requested-With: XMLHttpRequest`. `action=list` sends `sesskey` and `itemid` only and
answers `{"list": [...]}`; `action=delete` sends `sesskey`, `itemid`, `filepath=/` and
`filename`, and answers `{"filepath": "/"}` or `false`. The app deletes only a name its
session holds and never the submitted version.

**Comments**: `POST /comment/comment_ajax.php` with `X-Requested-With`, `sesskey`,
`client_id`, `itemid`, `area=submission_comments`, `courseid`, `contextid`,
`component=assignsubmission_comments` and `action=add|get`. `add` also sends `content` and
`format=1`. The values come from `M.core_comment.init` on the view page, with the
`a.showcommentsnonjs` link as fallback (which cannot recover `courseid` or `client_id`).
The list answers `{"list": [...]}`. `add` answers JSON even when it refuses, so the app
re-reads the page and its list and only a new `(id, content)` pair proves the comment; the
parser keeps `id`, `content` and `time` and never the author's name.

**Status strings** in `div.submissionstatustable`:

| Row "Estado de la entrega"                                             | State       |
| ---------------------------------------------------------------------- | ----------- |
| `Todavía no se han realizado envíos` / `no se ha realizado` / `no entregado` | `new`  |
| `Borrador`                                                             | `draft`     |
| `Enviado para calificar` / `Enviado` / `Entregado`                     | `submitted` |
| `Reabierto`                                                            | `reopened`  |

A notice inside the activity area decides the other two: "No se aceptan más envíos" or an
"entrega … cerrada" text is `closed`, and "No está abierta" is `not_open`. A `Grupo` row
marks a group submission, which the app never writes.

**`submitted` / `draft` / `reopened`**: the save's answer is a view page. `submitted` ends
the flow; `draft` or `reopened` means Moodle kept a draft, so the confirmation is the second
half. A draft over an earlier submission keeps the local row submitted, and a page that
cannot be parsed is re-read once instead of being reported as a failure. A submitted
assignment is not automatically read-only: `21944364` says "Enviado para calificar" and
still offers the form, while `22129294` answers `error/nopermission`.

**Grade and feedback** in `.feedback .feedbacktable tr`:

| Row                              | Meaning                                                                 |
| -------------------------------- | ----------------------------------------------------------------------- |
| `Calificación`                   | The grade, comma or dot decimals                                       |
| `Calificado sobre`               | The grading date in this Spanish pack, **not** the maximum grade       |
| `Comentarios de retroalimentación` | Feedback HTML; the visible summary container is read, not the hidden copy |

A page is graded when a grade parses or `Estado de la calificación` is `Calificado`. The
maximum grade is not in this table, so only the grade is shown.

**Captured pages** (one `assign_view_<cmid>.html` fixture per row; the captured edit-page
fixtures are `assign_edit_20191231.html`, `assign_edit_21944364.html`,
`assign_edit_22131066.html`, `assign_edit_nopermission.html`,
`assign_edit_onlinetext.html`, `assign_edit_two_filemanagers.html` and
`assign_edit_unrelated_notice.html`):

| cmid       | What it proves                                                       |
| ---------- | -------------------------------------------------------------------- |
| `22131066` | New, no due date; the edit form accepts files                        |
| `21944364` | Submitted and still editable; an existing PDF in the draft area      |
| `20191231` | Overdue and still editable; online text                              |
| `22129294` | Read-only: the edit page answers `error/nopermission`                |
| `21932246` | Graded with no submission; feedback table                            |
| `22042887` | Submitted and graded; files, grade and feedback                      |

The pages, the upload responses and the comment lists in this section were captured from
the account. The app's request sequence is covered by fixture-backed tests and a fake
client; its own upload, delete, save and confirmation have not been exercised against the
live site yet.

## 2. Ellucian Experience

Endpoint: `POST https://experience.elluciancloud.com/ustc/api/ethos-query`
Cookie: `ustc-exp.sid`, plus `Origin` and `Referer` headers.

**It is not GraphQL.** The body is a query descriptor; dropping any of the first four
fields returns `400` with an empty body.

```json
{
    "extensionId": "6f147f85-1a0f-4d88-884c-ada96a44bdb9",
    "cardId": "001G000000oShyJIAS|Ellucian-LAC|Clases|Clases",
    "manifestType": "Clases",
    "queryId": "<query>",
    "properties": {}
}
```

| `queryId`                                  | Properties                       | Shape                                                                                                                                     |
| ------------------------------------------ | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `student-academic-periods`                 | `{}`                             | `data.sectionRegistrations.edges[].node.section.reportingAcademicPeriod`; repeated per historical section, dedupe by `id`                 |
| `section-registrations-by-academic-period` | `{"academicPeriodId": "<uuid>"}` | `…node.section` with `id`, `code` (the CRN), `course.subject.abbreviation`, `course.number`, `course.titles[]`, `reportingAcademicPeriod` |
| `instructional-events-by-section`          | `{"sectionId": "<uuid>"}`        | `data.instructionalEvents.edges[].node`                                                                                                   |
| `student-transcript-grades`                | `{"sectionId": "<uuid>"}`        | `data.studentTranscriptGrades`; empty today                                                                                               |

**Schedule node**

```json
{
    "id": "7679d0c6-…",
    "recurrence": {
        "timePeriod": {
            "startOn": "2026-08-10T19:21:00-04:00",
            "endOn": "2026-12-31T20:00:00-03:00"
        },
        "repeatRule": { "type": "weekly", "daysOfWeek": ["friday"] }
    },
    "locations": [
        {
            "location": {
                "room": {
                    "number": "S-01-P04-D",
                    "title": "Sala 401",
                    "building": {
                        "title": "Dieciocho N° 1191",
                        "code": "AR0004"
                    }
                }
            }
        }
    ],
    "instructorsInfo": { "firstName": "DOCENTE", "lastName": "UNO;DOS" }
}
```

`startOn` carries the first date plus the start time; `endOn` carries the term end plus
the end time. The dates limit the weekly block: every block, `reportingAcademicPeriod.endOn`
and Moodle's `enddate` give 31 December for the whole term, not the last day of classes.
`lastName` can hold two surnames separated
by `;`.

**The dashboard card "Horario Semanal" is locked and never loads.** The underlying
query works when called per section, which is what the adapter does.

## 3. Banner 9

Base: `https://selferviceprd.santotomas.cl/StudentSelfService/studentGrades`
**Without `/ssb/`**, although the original spike documented that path.
Cookie: `JSESSIONID`.

| Endpoint                                                                         | Result                                                                                                  |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `GET /term`                                                                      | `[{"code": "202620", "description": "Semestre Pregrado 2026 - 2"}]`; the first row is the `-1` wildcard |
| `GET /level?term=CODE`                                                           | `[{"code": "02", "description": "Profesional"}]`                                                        |
| `GET /studyPath?term=CODE&level=CODE`                                            | Includes `-1` and `-2` ("Todos los cursos")                                                             |
| `GET /courses?termCode=&levelCode=&studyPathCode=-2&pageOffset=0&pageMaxSize=25` | `{success, data[], totalCount}`                                                                         |
| `GET /gpa?term=CODE`                                                             | `{selectedTerm: {gpa}, cumulative: {gpa}}`                                                              |

**Grade row**

```json
{
    "subjectCode": "IGR",
    "courseNumber": "00167",
    "courseReferenceNumber": "30061",
    "section": "00G",
    "courseTitle": "Minería De Datos",
    "finalGrade": null,
    "midtermGrade": null,
    "historyFinalGrade": null,
    "calculatedFinalGrade": null,
    "termCode": "202620",
    "levelCode": "02"
}
```

**Grade components** ("Componentes" button; captured 2026-11-29)

The components live outside `studentGrades`, under
`https://selferviceprd.santotomas.cl/StudentSelfService/componentDetails/`. The page
reads both paths from `#componentDetailsEndPoint` and `#subComponentDetailsEndPoint`.

| Endpoint                                                                                                              | Result                                                                    |
| --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `GET /componentDetails?selectedTerm=CODE&selectedCrn=CRN&filterText=&pageOffset=0&pageMaxSize=50&sortColumn=name&sortDirection=asc` | `{success, totalCount, data[]}`: the top-level components (CPR, NEX, ATTRGRD, N1…) |
| `GET /subComponentDetails?selectedTerm=CODE&selectedCrn=CRN&selectedComponentId=ID&sortColumn=name&sortDirection=asc`  | `{success, data[]}`: the children of one component                        |

Only components with `hasSubComponents: true` have children; the others answer an
empty `data`. All eight courses of 202620 have `hasComponent: "Y"`.

```json
{
    "componentId": 101,
    "subComponentId": 202,
    "isComponent": false,
    "hasSubComponents": false,
    "name": "2",
    "description": "MTT ORAL",
    "weight": "20",
    "score": "1,2",
    "totalScore": "20",
    "grade": "6,0",
    "percentage": "6",
    "mustPass": false,
    "inclusionIndicator": null,
    "gradeScale": "PREGR_70",
    "courseReferenceNumber": "10001",
    "termCode": "202620",
    "studentPidm": 1
}
```

| Field                            | Meaning                                                                   |
| -------------------------------- | ------------------------------------------------------------------------- |
| `componentId`                    | Component id; a child carries its parent's `componentId`                  |
| `subComponentId`                 | `-1` on a top-level component, the child's own id otherwise               |
| `description`                    | Title shown in the table, **HTML-escaped** (`Presentaci&oacute;n`)        |
| `name`                           | Short code (`CPR`, `NEX`, `ATTRGRD`, `1`, `2`…)                           |
| `weight`                         | Weight in percent points, a string (`"70"`, `"0"`)                        |
| `score` / `totalScore`           | Puntaje: `"1,2"` out of `"20"`, comma decimals, `null` when not graded    |
| `grade`                          | Calificación, a string: `"6,0"`, or a letter such as `"AP"` for attendance |
| `percentage`                     | Porcentaje, a string with comma decimals                                  |
| `mustPass`                       | "Debe aprobar"                                                            |
| `inclusionIndicator`             | Etapa: `"F"` final, `"M"` mid-term, `null` on children                    |

Without `Accept: application/json` and `X-Requested-With: XMLHttpRequest` the
endpoint answers `200` with an **empty body**, so Banner requests go through
`HttpClient::get_ajax`. The in-window fallback runs through WebView2's
`ExecuteScript`, which does not await a Promise (it reports one as `{}`): the
script uses a synchronous XHR and returns a plain object.

The payload carries `studentPidm`; never store it. The fixtures are
`tests/fixtures/banner/components.json`, `sub_components.json` and
`components_ungraded.json`, with fictional ids and grades.

**`reqwest` limitation**: `/term`, `/level` and `/studyPath` respond with the Microsoft
sign-in page when called outside the browser. `/courses` and `/gpa` only work inside
the page. The client tries `reqwest` first and falls back to `eval_json` in a hidden
window that shares the WebView2 profile.

**Grades today**: no grade is published; all eight rows have every grade field in
`null`.

## 4. How the app links Moodle and Banner

- **CRN**: Moodle shortname prefix (`30061.202620` → `30061`) equals Banner
  `courseReferenceNumber`.
- **Code and section**: `(IGR-00167-00G)` in the Moodle full name equals
  `subjectCode`, `courseNumber` and `section`.
- The term must match when both sides have one. Sections `A0C` (lecture) and `00G`
  (lab) of `IGR-00167` prove both paths work.

## 5. How to re-capture a contract

The WebView2 profile holds the session, so the capture runs against the app itself.

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9333 --remote-allow-origins=*"
cargo tauri dev
```

Then, from Python:

1. `GET http://127.0.0.1:9333/json/list` lists page targets.
2. Connect to `webSocketDebuggerUrl`.
3. `Network.enable` to see requests, or `Runtime.evaluate` to run `fetch` inside the
   authenticated page, which is the only way to call the Banner endpoints.

`Runtime.evaluate` with `awaitPromise: true` and a script that returns
`JSON.stringify({status, body})` is enough to save a fixture.

Never write cookies to disk. Read them, use them in memory and drop them.

## 6. Fixture hygiene

Fixtures are committed because the tests read them with `include_str!`: without them a
fresh clone does not even compile the test suite. They are not ignored, but they are
cleaned before being committed:

- Only the files a test actually uses are kept. Anything else is deleted; it can be
  re-captured with the recipe above.
- The student's name becomes `Estudiante de Prueba`, the profile id becomes `1` and
  every `sesskey` becomes `sesskey=test-sesskey`.
- Large JSON files are trimmed to the events the test needs.

Current size: about 1 MB for 42 files.
