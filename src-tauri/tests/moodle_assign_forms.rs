use rust_app_lib::error::AppError;
use rust_app_lib::moodle::assign::{
    parse_comments_json, parse_confirmation, parse_draft_files, parse_submission_form,
    parse_upload_outcome, upload_repository_id,
};

#[test]
fn parses_the_new_form_limits_and_repo() {
    let form = parse_submission_form(include_str!("fixtures/moodle/assign_edit_22131066.html"))
        .unwrap()
        .expect("a form");

    assert_eq!(form.itemid, "111111");
    assert_eq!(form.repo_id, "5");
    assert_eq!(form.client_id, "test-client");
    assert_eq!(form.sesskey, "test-sesskey");
    assert_eq!(form.cmid, 22_131_066);
    assert_eq!(form.user_id, 1);
    assert_eq!(form.context_id, 999);
    assert_eq!(form.max_files, Some(10));
    assert_eq!(form.max_bytes, Some(10_485_760));
    assert_eq!(form.max_area_bytes, None);
    assert!(form.has_files);
    assert!(form.accepted_types.is_empty());
    assert!(!form.has_online_text);
    assert!(!form.requires_statement);
    assert!(form.existing_files.is_empty());
    assert!(
        form.hidden
            .iter()
            .any(|(k, v)| k == "action" && v == "savesubmission")
    );
    assert!(form.hidden.iter().any(|(k, _)| k == "lastmodified"));
}

#[test]
fn parses_an_existing_file_and_maxfiles_one() {
    let form = parse_submission_form(include_str!("fixtures/moodle/assign_edit_21944364.html"))
        .unwrap()
        .expect("a form");

    assert_eq!(form.max_files, Some(1));
    assert_eq!(form.itemid, "444444");
    assert_eq!(form.accepted_types, vec![".pdf".to_string()]);
    assert_eq!(form.existing_files.len(), 1);
    assert_eq!(form.existing_files[0].name, "entrega.pdf");
    assert_eq!(form.existing_files[0].size, Some(802_606));
    assert!(
        form.existing_files[0]
            .url
            .as_deref()
            .unwrap_or("")
            .ends_with("/entrega.pdf")
    );
}

#[test]
fn parses_online_text() {
    let form = parse_submission_form(include_str!("fixtures/moodle/assign_edit_20191231.html"))
        .unwrap()
        .expect("a form");

    assert!(form.has_online_text);
    assert_eq!(form.online_text_format, 1);
    assert_eq!(form.online_text_itemid, "222222");
    assert_eq!(form.itemid, "333333");
    assert_eq!(form.max_files, Some(1));
}

#[test]
fn parses_the_edit_form_statement_and_online_text() {
    let form = parse_submission_form(
        r#"<html><body>
        <form id="mform1" action="https://example.test/mod/assign/view.php" method="post">
          <div style="display:none">
            <input name="id" type="hidden" value="22131066">
            <input name="userid" type="hidden" value="1">
            <input name="sesskey" type="hidden" value="test-sesskey">
            <input name="action" type="hidden" value="savesubmission">
          </div>
          <textarea name="onlinetext_editor[text]">Borrador de prueba</textarea>
          <input name="onlinetext_editor[format]" type="hidden" value="1">
          <input name="onlinetext_editor[itemid]" type="hidden" value="222222">
          <input name="submissionstatement" type="checkbox" value="1" id="id_submissionstatement">
          <label for="id_submissionstatement">Confirmo que este trabajo es de elaboración propia.</label>
          <input type="submit" name="submitbutton" value="Guardar cambios">
        </form>
        </body></html>"#,
    )
    .unwrap()
    .expect("a form");

    assert_eq!(form.online_text, "Borrador de prueba");
    assert_eq!(form.online_text_format, 1);
    assert_eq!(form.online_text_itemid, "222222");
    assert!(form.requires_statement);
    assert!(
        form.statement_html
            .as_deref()
            .unwrap_or("")
            .contains("elaboración propia")
    );
}

#[test]
fn a_nopermission_page_is_not_a_form() {
    let form = parse_submission_form(include_str!(
        "fixtures/moodle/assign_edit_nopermission.html"
    ))
    .unwrap();
    assert!(form.is_none());
}

#[test]
fn a_page_without_a_form_or_a_notice_is_a_parse_error() {
    let error = parse_submission_form("<html><body><p>Hola</p></body></html>").unwrap_err();
    assert!(matches!(error, rust_app_lib::error::AppError::Parse(_)));
}

#[test]
fn an_unrelated_generic_notice_is_not_a_closed_page() {
    let error = parse_submission_form(include_str!(
        "fixtures/moodle/assign_edit_unrelated_notice.html"
    ))
    .unwrap_err();

    assert!(matches!(error, rust_app_lib::error::AppError::Parse(_)));
}

#[test]
fn a_scoped_submission_notice_is_a_closed_page() {
    let form = parse_submission_form(
        r#"<html><body><div role="main">
        <div class="alert alert-warning">La entrega está cerrada.</div>
        </div></body></html>"#,
    )
    .unwrap();

    assert!(form.is_none());
}

#[test]
fn uses_the_files_filemanager_config_when_the_editor_init_comes_first() {
    let form = parse_submission_form(include_str!(
        "fixtures/moodle/assign_edit_two_filemanagers.html"
    ))
    .unwrap()
    .expect("a form");

    assert_eq!(form.itemid, "111111");
    assert_eq!(form.max_files, Some(10));
    assert_eq!(form.max_bytes, Some(10_485_760));
    assert_eq!(form.repo_id, "5");
    assert_eq!(form.context_id, 999);
    assert!(form.accepted_types.is_empty());
    assert!(form.has_files);
}

#[test]
fn a_files_field_without_its_filemanager_config_is_an_error() {
    let error = parse_submission_form(
        r#"<html><body>
        <form id="mform1" action="https://example.test/mod/assign/view.php" method="post">
          <input name="id" type="hidden" value="22131066">
          <input name="sesskey" type="hidden" value="test-sesskey">
          <input name="action" type="hidden" value="savesubmission">
          <input name="files_filemanager" type="hidden" value="111111">
        </form>
        </body></html>"#,
    )
    .unwrap_err();

    assert!(matches!(error, rust_app_lib::error::AppError::Parse(_)));
}

#[test]
fn an_unrelated_form_before_the_real_one_is_skipped() {
    let html = format!(
        r#"<form id="mform0_x" action="/filter"><input name="unrelated" type="hidden" value="1"></form>{}"#,
        include_str!("fixtures/moodle/assign_edit_22131066.html")
    );

    let form = parse_submission_form(&html)
        .unwrap()
        .expect("the submission form is still found");

    assert_eq!(form.cmid, 22_131_066);
    assert_eq!(form.itemid, "111111");
    assert_eq!(form.sesskey, "test-sesskey");
}

#[test]
fn a_page_with_only_an_unrelated_form_is_a_parse_error() {
    let error = parse_submission_form(
        r#"<html><body>
        <form id="mform0_x" action="/filter"><input name="unrelated" type="hidden" value="1"></form>
        </body></html>"#,
    )
    .unwrap_err();

    assert!(matches!(error, rust_app_lib::error::AppError::Parse(_)));
}

#[test]
fn parses_the_confirmation_statement() {
    let confirm = parse_confirmation(include_str!("fixtures/moodle/assign_confirm.html"))
        .unwrap()
        .expect("a confirmation");

    assert_eq!(
        confirm.action,
        "https://aulasvirtuales.santotomas.cl/mod/assign/view.php"
    );
    assert!(
        confirm
            .hidden
            .iter()
            .any(|(k, v)| k == "id" && v == "22131066")
    );
    assert!(confirm.requires_statement);
    assert!(
        confirm
            .statement_html
            .as_deref()
            .unwrap_or("")
            .contains("elaboración propia")
    );
    assert!(
        confirm
            .hidden
            .iter()
            .any(|(k, v)| k == "action" && v == "confirmsubmit")
    );
}

#[test]
fn parses_upload_success_and_duplicate_names() {
    let ok = parse_upload_outcome(include_str!("fixtures/moodle/assign_upload_ok.json")).unwrap();
    assert_eq!(ok.file.as_deref(), Some("entrega.pdf"));
    assert!(ok.error.is_none());

    let duplicate =
        parse_upload_outcome(include_str!("fixtures/moodle/assign_upload_exists.json")).unwrap();
    assert_eq!(duplicate.file.as_deref(), Some("entrega (1).pdf"));
    assert_eq!(duplicate.renamed_from.as_deref(), Some("entrega.pdf"));
}

#[test]
fn reports_an_upload_error_instead_of_a_missing_file() {
    let outcome =
        parse_upload_outcome(include_str!("fixtures/moodle/assign_upload_error.json")).unwrap();

    assert_eq!(outcome.file, None);
    assert_eq!(
        outcome.error.as_deref(),
        Some("El archivo es demasiado grande")
    );
    assert_eq!(outcome.renamed_from, None);
}

#[test]
fn an_upload_response_without_file_error_or_duplicate_is_an_error() {
    let error = parse_upload_outcome(r#"{"id":"1"}"#).unwrap_err();
    assert!(matches!(error, rust_app_lib::error::AppError::Parse(_)));
}

#[test]
fn a_duplicate_event_without_the_new_file_name_is_an_error() {
    let error =
        parse_upload_outcome(r#"{"event":"fileexists","existingfile":{"filename":"entrega.pdf"}}"#)
            .unwrap_err();

    assert!(matches!(error, rust_app_lib::error::AppError::Parse(_)));
}

#[test]
fn a_comment_list_keeps_id_content_and_time_but_never_the_name() {
    let comments = parse_comments_json(include_str!("fixtures/moodle/comment_list.json")).unwrap();

    assert_eq!(comments.len(), 2);
    assert_eq!(comments[0].id, "41");
    assert_eq!(comments[0].content, "Revisar el formato del entregable.");
    assert_eq!(comments[0].time.as_deref(), Some("1790807007"));
    assert_eq!(comments[1].content, "Queda pendiente la conclusión.");
    assert!(
        !format!("{comments:?}").contains("Estudiante de Prueba"),
        "the author fullname must not survive the parse"
    );
}

#[test]
fn a_comment_payload_that_is_neither_a_list_nor_an_array_is_an_error() {
    for payload in [r#"{"count":2}"#, r#"{"list":"nope"}"#, r#""nope""#] {
        let error = parse_comments_json(payload).unwrap_err();
        assert!(
            matches!(error, rust_app_lib::error::AppError::Parse(_)),
            "expected a parse error for {payload}"
        );
    }

    let bare = parse_comments_json(r#"[{"id":"7","content":"Hola","time":1}]"#).unwrap();
    assert_eq!(bare.len(), 1);
    assert_eq!(bare[0].id, "7");
    assert_eq!(bare[0].content, "Hola");
    assert_eq!(bare[0].time.as_deref(), Some("1"));
}

/// What every AJAX endpoint answers, with a 200, once the login is gone.
const LOGGED_OUT: &str = r#"{"error":"Curso o actividad no accesible.","errorcode":"requireloginerror","stacktrace":null}"#;

#[test]
fn a_logged_out_answer_is_an_expired_session_not_a_refused_file() {
    for result in [
        parse_upload_outcome(LOGGED_OUT).map(|_| ()),
        parse_draft_files(LOGGED_OUT).map(|_| ()),
        upload_repository_id(LOGGED_OUT).map(|_| ()),
    ] {
        assert!(matches!(result, Err(AppError::Unauthorized)), "{result:?}");
    }
}

#[test]
fn upload_fields_name_the_repository_itemid_and_limits() {
    let target = rust_app_lib::moodle::assign::UploadTarget {
        itemid: "111111".into(),
        repo_id: "5".into(),
        context_id: 999,
        max_bytes: Some(10_485_760),
        max_area_bytes: None,
        accepted_types: vec![".pdf".into()],
    };

    let fields =
        rust_app_lib::moodle::assign::upload_text_fields(&target, "entrega.pdf", "test-sesskey");

    assert!(fields.contains(&("repo_id".into(), "5".into())));
    assert!(fields.contains(&("sesskey".into(), "test-sesskey".into())));
    assert!(fields.contains(&("itemid".into(), "111111".into())));
    assert!(fields.contains(&("ctx_id".into(), "999".into())));
    assert!(fields.contains(&("savepath".into(), "/".into())));
    assert!(fields.contains(&("title".into(), "entrega.pdf".into())));
    assert!(fields.contains(&("maxbytes".into(), "10485760".into())));
    assert!(fields.contains(&("areamaxbytes".into(), "-1".into())));
    assert!(fields.contains(&("accepted_types[]".into(), ".pdf".into())));
}

#[test]
fn a_target_without_limits_sends_the_unlimited_sentinel() {
    let target = rust_app_lib::moodle::assign::UploadTarget {
        itemid: "111111".into(),
        repo_id: "5".into(),
        context_id: 999,
        max_bytes: None,
        max_area_bytes: None,
        accepted_types: Vec::new(),
    };

    let fields =
        rust_app_lib::moodle::assign::upload_text_fields(&target, "entrega.pdf", "test-sesskey");

    // An omitted `maxbytes` defaults to 0 and rejects every file.
    assert!(fields.contains(&("maxbytes".into(), "-1".into())));
    assert!(fields.contains(&("areamaxbytes".into(), "-1".into())));
}

#[test]
fn a_draft_listing_keeps_files_and_archives_and_drops_folders_and_blank_names() {
    let files = parse_draft_files(include_str!("fixtures/moodle/draft_files.json")).unwrap();

    assert_eq!(
        files.len(),
        2,
        "the folder and the blank entry must be gone"
    );
    assert_eq!(files[0].name, "entrega.pdf");
    assert_eq!(files[0].size, Some(802_606));
    assert_eq!(files[1].name, "datos.zip");
    assert_eq!(files[1].size, Some(1_048_576));
    assert!(
        files[1]
            .url
            .as_deref()
            .unwrap_or("")
            .ends_with("/datos.zip"),
        "the archive keeps its draft url"
    );
}

#[test]
fn an_empty_draft_listing_is_an_empty_area() {
    let files = parse_draft_files(r#"{"list":[],"filecount":0}"#).unwrap();
    assert!(files.is_empty());
}

#[test]
fn a_draft_listing_without_the_list_array_is_an_error() {
    for payload in [r#"{"filecount":0}"#, r#"{"list":"nope"}"#, "false"] {
        let error = parse_draft_files(payload).unwrap_err();
        assert!(
            matches!(error, rust_app_lib::error::AppError::Parse(_)),
            "expected a parse error for {payload}"
        );
    }
}

#[test]
fn the_live_picker_reports_the_upload_repository() {
    let response = r#"{"nologin":true,"nosearch":true,"norefresh":true,"list":[],"dynload":false,"upload":{"label":"Adjunto","id":"repo-form"},"allowcaching":true,"repo_id":5}"#;

    assert_eq!(upload_repository_id(response).unwrap(), "5");
}

#[test]
fn a_picker_without_an_upload_form_is_refused() {
    let response = r#"{"list":[],"repo_id":5}"#;

    assert!(upload_repository_id(response).is_err());
}
