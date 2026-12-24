#![cfg(not(target_arch = "wasm32"))]

use rust_app_ui::course::course_name;

#[test]
fn the_term_and_the_code_leave_the_name() {
    let name = course_name("Semestre Pregrado 2026 - 2 Minería de Datos (IGR-00167-00G)");

    assert_eq!(name.full, "Minería de Datos");
    assert_eq!(name.short, "Minería de Datos");
    assert_eq!(name.section.as_deref(), Some("00G"));
}

#[test]
fn long_names_stop_at_the_first_connector() {
    let cases = [
        (
            "Creatividad en la Innovación y Emprendimiento",
            "Creatividad",
        ),
        (
            "Gestión de Proyectos y Equipos de Trabajo",
            "Gestión de Proyectos",
        ),
        ("Inglés Intermedio II", "Inglés Intermedio II"),
        ("Arte y Cultura", "Arte y Cultura"),
        (
            "Fundamentos de Programación Orientada a Objetos",
            "Fundamentos de Programación Orientada a Objetos",
        ),
    ];

    for (full, short) in cases {
        let name = course_name(full);
        assert_eq!(name.short, short);
        assert_eq!(name.full, full);
        assert_eq!(name.section, None);
    }
}

#[test]
fn spelled_out_acronyms_are_joined() {
    assert_eq!(
        course_name("Fundamentos De I T I L").full,
        "Fundamentos De ITIL"
    );
}

#[test]
fn unusual_names_stay_as_they_came() {
    for raw in [
        "",
        "Ética (electivo)",
        "Semestre Pregrado",
        "Semestre Pregrado especial - verano",
        "Año",
    ] {
        assert_eq!(course_name(raw).full, raw);
    }
}
