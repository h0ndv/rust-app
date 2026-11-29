#![cfg(not(target_arch = "wasm32"))]

mod common;

use dioxus::prelude::*;
use rust_app_ui::components::primitives::{
    Button, ButtonSize, ButtonVariant, Checkbox, InputKind, Select, SelectOption, SkipLink,
    TextInput,
};
use rust_app_ui::i18n::Language;

#[component]
fn ButtonHarness() -> Element {
    rsx! {
        Button {
            variant: ButtonVariant::Outline,
            size: ButtonSize::Sm,
            aria_label: "Open the course",
            aria_pressed: Some("true".to_string()),
            title: "Open",
            onclick: move |_| {},
            "Open"
        }
    }
}

#[component]
fn InputHarness() -> Element {
    rsx! {
        TextInput {
            value: "hola",
            kind: InputKind::Number,
            aria_label: "Sync interval",
            oninput: move |_| {},
        }
    }
}

#[component]
fn SelectHarness() -> Element {
    let options = vec![
        SelectOption {
            value: "202620".into(),
            label: "202620".into(),
        },
        SelectOption {
            value: "202610".into(),
            label: "202610".into(),
        },
    ];

    rsx! {
        Select {
            value: "202620".to_string(),
            options,
            aria_label: "Term",
            onchange: move |_| {},
        }
    }
}

#[component]
fn CheckboxHarness() -> Element {
    rsx! {
        Checkbox {
            checked: true,
            label: "Notifications",
            onchange: move |_| {},
        }
    }
}

#[test]
fn buttons_expose_their_accessible_name_and_state() {
    let html = dioxus_ssr::render_element(rsx! { ButtonHarness {} });

    assert!(
        html.contains("aria-label=\"Open the course\""),
        "html was {html}"
    );
    assert!(html.contains("aria-pressed=\"true\""), "html was {html}");
    assert!(html.contains("title=\"Open\""), "html was {html}");
    assert!(html.contains("focus-visible:ring-2"), "html was {html}");
    assert!(html.contains("h-7"), "the small size wins: {html}");
}

#[test]
fn text_inputs_keep_their_value_label_and_kind() {
    let html = dioxus_ssr::render_element(rsx! { InputHarness {} });

    assert!(html.contains("value=\"hola\""), "html was {html}");
    assert!(html.contains("type=\"number\""), "html was {html}");
    assert!(
        html.contains("aria-label=\"Sync interval\""),
        "html was {html}"
    );
    assert!(html.contains("focus-visible:ring-2"), "html was {html}");
}

#[test]
fn selects_render_their_options_and_label() {
    let html = dioxus_ssr::render_element(rsx! { SelectHarness {} });

    assert!(html.contains("aria-label=\"Term\""), "html was {html}");
    assert!(html.contains("value=\"202620\""), "html was {html}");
    assert_eq!(html.matches("<option").count(), 2, "html was {html}");
    assert!(html.contains("selected"), "html was {html}");
}

#[test]
fn checkboxes_carry_their_label_and_state() {
    let html = dioxus_ssr::render_element(rsx! { CheckboxHarness {} });

    assert!(html.contains("type=\"checkbox\""), "html was {html}");
    assert!(html.contains("checked"), "html was {html}");
    assert!(html.contains("Notifications"), "html was {html}");
}

#[test]
fn the_skip_link_points_at_the_main_content() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { SkipLink {} })
    });

    assert!(html.contains("href=\"#main-content\""), "html was {html}");
    assert!(html.contains("Skip to content"), "html was {html}");
    assert!(html.contains("sr-only"), "html was {html}");
}
