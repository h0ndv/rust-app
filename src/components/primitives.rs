use dioxus::prelude::*;

use crate::i18n::t;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Outline,
    Ghost,
    Destructive,
}

impl ButtonVariant {
    const fn class(self) -> &'static str {
        match self {
            Self::Primary => "bg-primary text-primary-foreground hover:bg-primary/90",
            Self::Outline => "border border-border bg-background hover:bg-muted",
            Self::Ghost => "hover:bg-muted",
            Self::Destructive => "bg-destructive text-white hover:bg-red-700",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    /// Square control for icon-only buttons.
    Icon,
    Sm,
    #[default]
    Md,
}

impl ButtonSize {
    const fn class(self) -> &'static str {
        match self {
            Self::Icon => "size-8 p-0",
            Self::Sm => "h-7 gap-1 px-2 text-xs",
            Self::Md => "h-9 gap-2 px-3 text-sm",
        }
    }
}

#[component]
pub fn Button(
    #[props(default)] variant: ButtonVariant,
    #[props(default)] size: ButtonSize,
    #[props(default)] disabled: bool,
    #[props(default)] class: String,
    #[props(default)] aria_label: Option<String>,
    #[props(default)] aria_pressed: Option<String>,
    #[props(default)] aria_expanded: Option<String>,
    #[props(default)] title: Option<String>,
    #[props(default)] html_type: Option<String>,
    #[props(default)] onclick: EventHandler<MouseEvent>,
    children: Element,
) -> Element {
    let classes = format!(
        "inline-flex items-center justify-center rounded-md font-medium transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background focus-visible:outline-none disabled:pointer-events-none disabled:opacity-50 {} {} {class}",
        variant.class(),
        size.class()
    );
    let html_type = html_type.unwrap_or_else(|| "button".to_string());

    rsx! {
        button {
            r#type: html_type,
            class: classes,
            disabled,
            aria_label,
            aria_pressed,
            aria_expanded,
            title,
            onclick: move |event| onclick.call(event),
            {children}
        }
    }
}

/// A labelled text field. The label lives outside (`<label>` in the screen) or
/// in `aria_label`; the input never ships without one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputKind {
    #[default]
    Text,
    Number,
}

impl InputKind {
    const fn attr(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
        }
    }
}

#[component]
pub fn TextInput(
    value: String,
    oninput: EventHandler<String>,
    #[props(default)] kind: InputKind,
    #[props(default)] id: Option<String>,
    #[props(default)] placeholder: Option<String>,
    #[props(default)] aria_label: Option<String>,
    #[props(default)] aria_keyshortcuts: Option<String>,
    #[props(default)] min: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let classes = format!(
        "h-9 w-full rounded-md border border-input bg-background px-3 text-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none {class}"
    );

    rsx! {
        input {
            id,
            r#type: kind.attr(),
            class: classes,
            value: "{value}",
            placeholder,
            aria_label,
            aria_keyshortcuts,
            min,
            oninput: move |event| oninput.call(event.value()),
        }
    }
}

/// A multiline text field. `label` renders a visible caption above the control;
/// `aria_label` names fields whose surrounding heading already carries the
/// visible copy. The online text and the submission comments are multiline, so
/// they use this instead of `TextInput`.
#[component]
pub fn TextArea(
    value: String,
    oninput: EventHandler<String>,
    #[props(default)] label: Option<String>,
    #[props(default)] aria_label: Option<String>,
    #[props(default)] placeholder: Option<String>,
    #[props(default)] rows: Option<u32>,
    #[props(default)] class: String,
) -> Element {
    let classes = format!(
        "w-full rounded-md border border-input bg-background px-3 py-2 text-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none {class}"
    );
    let rows = rows.unwrap_or(4);

    rsx! {
        label { class: "flex flex-col gap-1 text-sm",
            if let Some(label) = label {
                span { class: "font-medium", "{label}" }
            }
            textarea {
                class: classes,
                rows: "{rows}",
                placeholder,
                aria_label,
                value: "{value}",
                oninput: move |event| oninput.call(event.value()),
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

#[component]
pub fn Select(
    value: String,
    options: Vec<SelectOption>,
    onchange: EventHandler<String>,
    #[props(default)] aria_label: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let current = value.clone();
    let classes = format!(
        "h-9 rounded-md border border-input bg-background px-2 text-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none {class}"
    );

    rsx! {
        select {
            class: classes,
            aria_label,
            value: "{value}",
            onchange: move |event| onchange.call(event.value()),
            for option in options {
                option {
                    key: "{option.value}",
                    value: "{option.value}",
                    selected: option.value == current,
                    "{option.label}"
                }
            }
        }
    }
}

#[component]
pub fn Checkbox(
    checked: bool,
    label: String,
    onchange: EventHandler<bool>,
    #[props(default)] class: String,
) -> Element {
    let classes = format!("flex items-center gap-2 text-sm {class}");

    rsx! {
        label { class: classes,
            input {
                r#type: "checkbox",
                class: "size-4 rounded border-input accent-primary focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                checked,
                onchange: move |event| onchange.call(event.checked()),
            }
            span { class: "font-medium", "{label}" }
        }
    }
}

/// First focusable element of the shell: lets a keyboard user jump over the
/// sidebar straight to the screen.
#[component]
pub fn SkipLink() -> Element {
    rsx! {
        a {
            href: "#main-content",
            class: "sr-only focus:not-sr-only focus:absolute focus:top-3 focus:left-3 focus:z-50 focus:rounded-md focus:bg-background focus:px-3 focus:py-2 focus:text-sm focus:shadow-lg focus:ring-2 focus:ring-ring focus:outline-none",
            "{t(\"a11y.skipToContent\")}"
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertVariant {
    #[default]
    Info,
    Warning,
    Destructive,
}

impl AlertVariant {
    const fn class(self) -> &'static str {
        match self {
            Self::Info => "border-info/40 bg-info/5 text-info-foreground",
            Self::Warning => "border-warning/40 bg-warning/5 text-warning-foreground",
            Self::Destructive => {
                "border-destructive/40 bg-destructive/5 text-destructive-foreground"
            }
        }
    }
}

#[component]
pub fn Alert(
    #[props(default)] variant: AlertVariant,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let classes = format!(
        "flex flex-col gap-1 rounded-md border p-3 text-sm {} {class}",
        variant.class()
    );

    rsx! {
        div { role: "alert", class: classes, {children} }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeVariant {
    #[default]
    Default,
    Secondary,
    Outline,
    Destructive,
    Success,
    Warning,
}

impl BadgeVariant {
    const fn class(self) -> &'static str {
        match self {
            Self::Default => "border-transparent bg-primary text-primary-foreground",
            Self::Secondary => "border-transparent bg-secondary text-secondary-foreground",
            Self::Outline => "border-border text-foreground",
            Self::Destructive => "border-transparent bg-destructive text-white",
            Self::Success => "border-transparent bg-success/15 text-success-foreground",
            Self::Warning => "border-transparent bg-warning/15 text-warning-foreground",
        }
    }
}

#[component]
pub fn Badge(
    #[props(default)] variant: BadgeVariant,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let classes = format!(
        "inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-xs font-medium {} {class}",
        variant.class()
    );

    rsx! {
        span { class: classes, {children} }
    }
}

#[component]
pub fn Progress(value: u8, #[props(default)] class: String) -> Element {
    let value = value.min(100);
    let classes = format!("h-2 w-full overflow-hidden rounded-full bg-muted {class}");

    rsx! {
        div {
            role: "progressbar",
            aria_valuemin: "0",
            aria_valuemax: "100",
            aria_valuenow: "{value}",
            class: classes,
            div {
                class: "h-full bg-primary transition-[width] duration-300",
                style: "width: {value}%",
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

#[component]
pub fn Separator(
    #[props(default)] orientation: Orientation,
    #[props(default)] class: String,
) -> Element {
    let vertical = orientation == Orientation::Vertical;
    let classes = if vertical {
        format!("w-px shrink-0 bg-border {class}")
    } else {
        format!("h-px w-full bg-border {class}")
    };

    rsx! {
        div {
            role: "separator",
            aria_orientation: if vertical { "vertical" } else { "horizontal" },
            class: classes,
        }
    }
}

#[component]
pub fn Spinner(#[props(default)] class: String) -> Element {
    let classes = format!(
        "inline-block size-4 animate-spin rounded-full border-2 border-current border-t-transparent {class}"
    );

    rsx! {
        span { class: classes, aria_hidden: "true" }
    }
}
