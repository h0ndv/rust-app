use dioxus::prelude::*;

use crate::i18n::t;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Outline,
    /// The action of a row: a soft fill, so a list of them stays calm.
    Quiet,
    Ghost,
    Destructive,
}

impl ButtonVariant {
    const fn class(self) -> &'static str {
        match self {
            Self::Primary => "bg-primary text-primary-foreground hover:bg-primary/90",
            Self::Outline => "border border-input hover:bg-accent",
            Self::Quiet => "bg-secondary hover:bg-accent",
            Self::Ghost => "hover:bg-accent",
            Self::Destructive => "bg-destructive text-white hover:bg-destructive/90",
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
            Self::Sm => "h-6 gap-1 px-2.5 text-xs",
            Self::Md => "h-9 gap-2 px-4 text-sm",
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
        "inline-flex shrink-0 items-center justify-center rounded-md font-semibold transition-colors hover:duration-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background focus-visible:outline-none disabled:pointer-events-none disabled:opacity-40 {} {} {class}",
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

/// An on/off preference that applies at once. The row around it shows the name,
/// so the control carries it only for assistive technology.
#[component]
pub fn Switch(checked: bool, label: String, onchange: EventHandler<bool>) -> Element {
    rsx! {
        input {
            r#type: "checkbox",
            role: "switch",
            class: "relative h-5 w-9 shrink-0 cursor-pointer appearance-none rounded-full bg-input transition-colors before:absolute before:top-0.5 before:left-0.5 before:size-4 before:rounded-full before:bg-white before:transition-transform checked:bg-primary checked:before:translate-x-4 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background focus-visible:outline-none",
            aria_label: label,
            checked,
            onchange: move |event| onchange.call(event.checked()),
        }
    }
}

/// A button that asks before it acts. The first press turns it into "Cancel"
/// and brings the real action beside it, so a double click changes nothing and
/// the keyboard focus stays in place.
#[component]
pub fn ConfirmButton(
    label: String,
    confirm: String,
    #[props(default)] variant: ButtonVariant,
    #[props(default = ButtonVariant::Destructive)] confirm_variant: ButtonVariant,
    #[props(default)] disabled: bool,
    #[props(default)] aria_label: Option<String>,
    on_confirm: EventHandler<()>,
) -> Element {
    let mut asking = use_signal(|| false);

    rsx! {
        div { class: "flex shrink-0 items-center gap-2",
            if asking() {
                Button {
                    size: ButtonSize::Sm,
                    variant: confirm_variant,
                    onclick: move |_| {
                        asking.set(false);
                        on_confirm.call(());
                    },
                    "{confirm}"
                }
            }
            Button {
                size: ButtonSize::Sm,
                variant,
                disabled,
                aria_label: aria_label.filter(|_| !asking()),
                onclick: move |_| asking.toggle(),
                if asking() {
                    "{t(\"common.cancel\")}"
                } else {
                    "{label}"
                }
            }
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
    Success,
    Warning,
    Destructive,
}

impl AlertVariant {
    const fn class(self) -> &'static str {
        match self {
            Self::Info => "bg-secondary",
            Self::Success => "bg-success text-success-foreground",
            Self::Warning => "bg-warning text-warning-foreground",
            Self::Destructive => "bg-error text-error-foreground",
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
        "flex flex-col gap-1 rounded-lg p-3 {} {class}",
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
            Self::Default => "bg-link/10 text-link",
            Self::Secondary | Self::Outline => "bg-secondary text-secondary-foreground",
            Self::Destructive => "bg-error text-error-foreground",
            Self::Success => "bg-success text-success-foreground",
            Self::Warning => "bg-warning text-warning-foreground",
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
        "inline-flex shrink-0 items-center gap-1 rounded-sm px-1.5 py-px text-xs font-semibold {} {class}",
        variant.class()
    );

    rsx! {
        span { class: classes, {children} }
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

/// One choice of a [`TabBar`]; `count` says how many items it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabItem<T: Clone + PartialEq + 'static> {
    pub value: T,
    pub label: String,
    pub count: Option<usize>,
}

/// Filters of a list, drawn as underlined tabs across the sheet. They are
/// toggle buttons, not ARIA tabs: the list below is one region that changes.
#[component]
pub fn TabBar<T: Clone + PartialEq + 'static>(
    items: Vec<TabItem<T>>,
    active: T,
    aria_label: String,
    on_change: EventHandler<T>,
) -> Element {
    rsx! {
        div {
            class: "-mx-10 flex gap-6 overflow-x-auto border-b border-border px-10",
            role: "group",
            aria_label,
            for TabItem { value, label, count } in items {
                button {
                    key: "{label}",
                    r#type: "button",
                    class: if value == active {
                        "flex shrink-0 cursor-pointer items-baseline gap-1.5 pt-1 pb-3 font-semibold shadow-[inset_0_-2px_var(--foreground)] focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset"
                    } else {
                        "flex shrink-0 cursor-pointer items-baseline gap-1.5 pt-1 pb-3 text-secondary-foreground hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset"
                    },
                    aria_pressed: (value == active).to_string(),
                    onclick: move |_| on_change.call(value.clone()),
                    "{label}"
                    if let Some(count) = count {
                        span { class: "font-mono text-xs font-normal text-muted-foreground",
                            "{count}"
                        }
                    }
                }
            }
        }
    }
}
