#![cfg(not(target_arch = "wasm32"))]

use std::cmp::Ordering;

use rust_app_ui::text::{fold, natural_cmp};

#[test]
fn numbers_sort_by_value() {
    let mut names = vec![
        "Clase semana 10: Planificación",
        "Clase semana 2: Organización",
        "clase semana 1: PMBOK",
        "Ámbito",
    ];
    names.sort_by(|a, b| natural_cmp(a, b));

    assert_eq!(
        names,
        [
            "Ámbito",
            "clase semana 1: PMBOK",
            "Clase semana 2: Organización",
            "Clase semana 10: Planificación",
        ]
    );
}

#[test]
fn only_the_same_name_is_equal() {
    assert_eq!(natural_cmp("Guía 1", "Guía 1"), Ordering::Equal);
    assert_ne!(natural_cmp("Guía 1", "guia 01"), Ordering::Equal);
    assert_eq!(natural_cmp("Guía", "Guía 1"), Ordering::Less);
}

#[test]
fn folding_drops_case_and_accents() {
    assert_eq!(fold("MINERÍA"), "mineria");
    assert_eq!(fold("Gestio\u{301}n"), "gestion");
}
