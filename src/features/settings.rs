use std::cell::RefCell;

use contracts::{SettingsDto, SourceStatusDto, SyncRunDto};
use dioxus::prelude::*;

use crate::api::Api;
use crate::components::primitives::{
    Button, ButtonSize, ButtonVariant, Checkbox, InputKind, Select, SelectOption, TextInput,
};
use crate::components::{ErrorNote, LanguageSelect, Loading, Screen, Toast, ToastKind, ToastSink};
use crate::domain::source_label;
use crate::error::ErrorKind;
use crate::format::format_stamp;
use crate::i18n::{Language, resolve_language, t, tn};
use crate::notifications::ensure_notification_permission;
use crate::state::{spawn_future, use_app};
use crate::theme::{normalize_theme, set_theme};

pub const THEMES: [(&str, &str); 3] = [
    ("system", "settings.themes.system"),
    ("light", "settings.themes.light"),
    ("dark", "settings.themes.dark"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsForm {
    pub sync_interval_minutes: u32,
    pub archive_retention_days: u32,
    pub downloads_dir: String,
    pub theme: String,
    pub notifications: bool,
    pub language: Language,
}

impl From<SettingsDto> for SettingsForm {
    fn from(dto: SettingsDto) -> Self {
        Self {
            sync_interval_minutes: dto.sync_interval_minutes,
            archive_retention_days: dto.archive_retention_days,
            downloads_dir: dto.downloads_dir,
            theme: normalize_theme(&dto.theme).as_str().to_string(),
            notifications: dto.notifications,
            language: resolve_language(&dto.language),
        }
    }
}

impl SettingsForm {
    pub fn to_dto(&self) -> SettingsDto {
        SettingsDto {
            sync_interval_minutes: self.sync_interval_minutes,
            archive_retention_days: self.archive_retention_days,
            downloads_dir: self.downloads_dir.clone(),
            theme: self.theme.clone(),
            notifications: self.notifications,
            language: self.language.code().to_string(),
        }
    }

    pub fn with_language(&self, language: Language) -> Self {
        Self {
            language,
            ..self.clone()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsStatus {
    Saved,
    SaveFailed,
    ClearFailed,
    NotificationsDenied,
    Cleared(u64),
    DownloadsCleared(u64),
    Exported(String),
    CalendarExported(String),
    ExportFailed,
    CalendarFailed,
    ClearDownloadsFailed,
    ResetFailed,
}

impl SettingsStatus {
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Saved => "settings.saved",
            Self::SaveFailed => "settings.saveFailed",
            Self::ClearFailed => "settings.clearFailed",
            Self::NotificationsDenied => "settings.notificationsDenied",
            Self::ExportFailed => "settings.exportFailed",
            Self::CalendarFailed => "settings.calendarFailed",
            Self::ClearDownloadsFailed => "settings.clearDownloadsFailed",
            Self::ResetFailed => "settings.resetFailed",
            Self::Cleared(_) => "settings.cleared",
            Self::DownloadsCleared(_) => "settings.downloadsCleared",
            Self::Exported(_) => "settings.exported",
            Self::CalendarExported(_) => "settings.calendarExported",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Cleared(count) => tn("settings.cleared", count_i64(*count)),
            Self::DownloadsCleared(count) => tn("settings.downloadsCleared", count_i64(*count)),
            Self::Exported(path) => t("settings.exported").replace("%{path}", path),
            Self::CalendarExported(path) => t("settings.calendarExported").replace("%{path}", path),
            _ => t(self.key()),
        }
    }
}

fn count_i64(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

thread_local! {
    /// A language change rebuilds the router, which remounts this screen. The
    /// saved status crosses that remount through this one-shot slot.
    static PENDING_STATUS: RefCell<Option<SettingsStatus>> = const { RefCell::new(None) };
}

fn remember_status(status: &SettingsStatus) {
    PENDING_STATUS.with(|slot| *slot.borrow_mut() = Some(status.clone()));
}

fn take_pending_status() -> Option<SettingsStatus> {
    PENDING_STATUS.with(|slot| slot.borrow_mut().take())
}

/// Persists the form and applies the three preferences. The caller updates the
/// context language signal, which rebuilds the tree with the new catalog.
pub async fn save_settings(api: &Api, form: &SettingsForm) -> SettingsStatus {
    if api.save_settings(form.to_dto()).await.is_err() {
        return SettingsStatus::SaveFailed;
    }

    crate::i18n::set_language(form.language);
    set_theme(&form.theme, api);

    if form.notifications && !ensure_notification_permission(api).await {
        return SettingsStatus::NotificationsDenied;
    }

    SettingsStatus::Saved
}

pub async fn export_local_data(api: &Api) -> SettingsStatus {
    match api.export_data().await {
        Ok(path) => SettingsStatus::Exported(path),
        Err(_) => SettingsStatus::ExportFailed,
    }
}

/// Writes the weekly schedule and the pending due dates as an ICS file the user
/// can import into Outlook or Google Calendar.
pub async fn export_calendar(api: &Api) -> SettingsStatus {
    match api.export_calendar().await {
        Ok(path) => SettingsStatus::CalendarExported(path),
        Err(_) => SettingsStatus::CalendarFailed,
    }
}

pub async fn clear_local_data(api: &Api) -> SettingsStatus {
    match api.clear_data().await {
        Ok(count) => SettingsStatus::Cleared(count),
        Err(_) => SettingsStatus::ClearFailed,
    }
}

pub async fn clear_downloaded_files(api: &Api) -> SettingsStatus {
    match api.clear_downloads().await {
        Ok(count) => SettingsStatus::DownloadsCleared(count),
        Err(_) => SettingsStatus::ClearDownloadsFailed,
    }
}

/// Opens the configured downloads folder in Explorer. The backend falls back
/// to the default folder when the setting is empty.
pub async fn open_downloads_folder(api: &Api, toasts: &dyn ToastSink) -> bool {
    match api.open_downloads_folder().await {
        Ok(()) => true,
        Err(error) => {
            toasts.push(Toast::new(ToastKind::Error, t(error.key())));
            false
        }
    }
}

/// The webview asks before a destructive command. Native builds only run tests,
/// which never confirm.
pub fn confirm_clear(message: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|window| window.confirm_with_message(message).ok())
            .unwrap_or(false)
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = message;
        false
    }
}

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

fn sync_status_key(status: &str) -> &'static str {
    match status {
        "ok" => "shell.syncStatus.ok",
        "partial" => "shell.syncStatus.partial",
        "failed" => "shell.syncStatus.failed",
        _ => "shell.syncStatus.running",
    }
}

fn source_state_key(state: &str) -> Option<&'static str> {
    match state {
        "ok" => Some("settings.sourceOk"),
        "failed" => Some("settings.sourceFailed"),
        _ => None,
    }
}

#[component]
pub fn SettingsView(
    form: SettingsForm,
    #[props(default)] status: Option<SettingsStatus>,
    #[props(default)] runs: Vec<SyncRunDto>,
    #[props(default)] runs_error: Option<ErrorKind>,
    #[props(default)] sources: Vec<SourceStatusDto>,
    #[props(default)] sources_error: Option<ErrorKind>,
    on_change: EventHandler<SettingsForm>,
    on_save: EventHandler<()>,
    on_export: EventHandler<()>,
    on_export_calendar: EventHandler<()>,
    on_clear: EventHandler<()>,
    on_clear_downloads: EventHandler<()>,
    on_reset: EventHandler<()>,
    on_open_folder: EventHandler<()>,
    on_language: EventHandler<Language>,
) -> Element {
    let language = active_language();
    let interval_form = form.clone();
    let retention_form = form.clone();
    let dir_form = form.clone();
    let theme_form = form.clone();
    let notifications_form = form.clone();

    let theme_options: Vec<SelectOption> = THEMES
        .iter()
        .map(|(value, key)| SelectOption {
            value: (*value).to_string(),
            label: t(key),
        })
        .collect();

    rsx! {
        div { class: "flex max-w-md flex-col gap-4",
            label { class: "flex flex-col gap-1 text-sm",
                span { class: "font-medium", "{t(\"settings.language\")}" }
                LanguageSelect {
                    class: "rounded-md border border-border bg-background px-3 py-2",
                    aria_label: t("settings.language"),
                    value: form.language,
                    on_change: move |language| on_language.call(language),
                }
            }

            label { class: "flex flex-col gap-1 text-sm",
                span { class: "font-medium", "{t(\"settings.syncInterval\")}" }
                TextInput {
                    kind: InputKind::Number,
                    min: "5",
                    value: form.sync_interval_minutes.to_string(),
                    oninput: move |value: String| {
                        let minutes = value
                            .parse()
                            .unwrap_or(interval_form.sync_interval_minutes);
                        let mut next = interval_form.clone();
                        next.sync_interval_minutes = minutes;
                        on_change.call(next);
                    },
                }
            }

            label { class: "flex flex-col gap-1 text-sm",
                span { class: "font-medium", "{t(\"settings.archiveRetention\")}" }
                TextInput {
                    kind: InputKind::Number,
                    min: "0",
                    value: form.archive_retention_days.to_string(),
                    oninput: move |value: String| {
                        let days = value
                            .parse()
                            .unwrap_or(retention_form.archive_retention_days);
                        let mut next = retention_form.clone();
                        next.archive_retention_days = days;
                        on_change.call(next);
                    },
                }
                span { class: "text-xs text-muted-foreground",
                    "{t(\"settings.archiveRetentionHint\")}"
                }
            }

            label { class: "flex flex-col gap-1 text-sm",
                span { class: "font-medium", "{t(\"settings.downloadsDir\")}" }
                TextInput {
                    value: form.downloads_dir.clone(),
                    oninput: move |value| {
                        let mut next = dir_form.clone();
                        next.downloads_dir = value;
                        on_change.call(next);
                    },
                }
            }

            div { class: "flex flex-wrap gap-2",
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Outline,
                    onclick: move |_| on_open_folder.call(()),
                    "{t(\"settings.openDownloadsFolder\")}"
                }
            }

            label { class: "flex flex-col gap-1 text-sm",
                span { class: "font-medium", "{t(\"settings.theme\")}" }
                Select {
                    value: form.theme.clone(),
                    options: theme_options,
                    aria_label: t("settings.theme"),
                    onchange: move |value| {
                        let mut next = theme_form.clone();
                        next.theme = value;
                        on_change.call(next);
                    },
                }
            }

            Checkbox {
                checked: form.notifications,
                label: t("settings.notifications"),
                onchange: move |checked| {
                    let mut next = notifications_form.clone();
                    next.notifications = checked;
                    on_change.call(next);
                },
            }

            div { class: "flex flex-wrap gap-2",
                Button {
                    variant: ButtonVariant::Primary,
                    onclick: move |_| on_save.call(()),
                    "{t(\"settings.save\")}"
                }
            }

            section { class: "mt-4 flex flex-col gap-2 rounded-lg border border-border p-4",
                h3 { class: "text-sm font-semibold", "{t(\"settings.exportTitle\")}" }
                p { class: "text-xs text-muted-foreground", "{t(\"settings.exportBody\")}" }
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Outline,
                    class: "self-start",
                    onclick: move |_| on_export.call(()),
                    "{t(\"settings.exportButton\")}"
                }
            }

            section { class: "mt-4 flex flex-col gap-2 rounded-lg border border-border p-4",
                h3 { class: "text-sm font-semibold", "{t(\"settings.calendarTitle\")}" }
                p { class: "text-xs text-muted-foreground", "{t(\"settings.calendarBody\")}" }
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Outline,
                    class: "self-start",
                    onclick: move |_| on_export_calendar.call(()),
                    "{t(\"settings.calendarButton\")}"
                }
            }

            section { class: "mt-4 flex flex-col gap-2 rounded-lg border border-border p-4",
                h3 { class: "text-sm font-semibold", "{t(\"settings.sourcesTitle\")}" }
                p { class: "text-xs text-muted-foreground", "{t(\"settings.sourcesBody\")}" }
                if let Some(kind) = sources_error {
                    ErrorNote { kind }
                } else if sources.is_empty() {
                    p { class: "text-xs text-muted-foreground", "{t(\"settings.sourcesEmpty\")}" }
                } else {
                    ul { class: "flex flex-col divide-y divide-border text-sm",
                        for status in sources {
                            li { key: "{status.source:?}", class: "flex flex-col gap-1 py-2",
                                div { class: "flex items-center justify-between gap-2",
                                    span { class: "font-medium", "{source_label(status.source)}" }
                                    span { class: "text-xs font-medium",
                                        if let Some(key) = source_state_key(&status.state) {
                                            "{t(key)}"
                                        } else {
                                            "{status.state}"
                                        }
                                    }
                                }
                                if let Some(stamp) = status.last_checked_at {
                                    span { class: "text-xs text-muted-foreground",
                                        {t("settings.sourceChecked")
                                            .replace("%{stamp}", &format_stamp(&stamp, language))}
                                    }
                                }
                                if let Some(error) = status.last_error {
                                    span { class: "text-xs text-muted-foreground", "{error}" }
                                }
                            }
                        }
                    }
                }
            }

            section { class: "mt-4 flex flex-col gap-2 rounded-lg border border-border p-4",
                h3 { class: "text-sm font-semibold", "{t(\"settings.syncRunsTitle\")}" }
                if let Some(kind) = runs_error {
                    ErrorNote { kind }
                } else if runs.is_empty() {
                    p { class: "text-xs text-muted-foreground", "{t(\"settings.syncRunsEmpty\")}" }
                } else {
                    ul { class: "flex flex-col divide-y divide-border text-sm",
                        for run in runs {
                            li { key: "{run.id}", class: "flex flex-col gap-1 py-2",
                                div { class: "flex items-center justify-between gap-2",
                                    span { class: "text-xs text-muted-foreground",
                                        "{format_stamp(&run.started_at, language)}"
                                    }
                                    span { class: "text-xs font-medium",
                                        "{t(sync_status_key(&run.status))}"
                                    }
                                    span { class: "text-xs text-muted-foreground tabular-nums",
                                        {t("settings.syncRequests")
                                            .replace("%{count}", &run.requests.to_string())}
                                    }
                                }
                                if !run.errors.is_empty() {
                                    details { class: "text-xs text-muted-foreground",
                                        summary { "{tn(\"settings.syncErrors\", run.errors.len() as i64)}" }
                                        ul { class: "mt-1 flex flex-col gap-1",
                                            for error in run.errors {
                                                li { key: "{error}", "{error}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            section { class: "mt-4 flex flex-col gap-2 rounded-lg border border-destructive/40 p-4",
                h3 { class: "text-sm font-semibold", "{t(\"settings.resetTitle\")}" }
                p { class: "text-xs text-muted-foreground", "{t(\"settings.resetBody\")}" }
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Destructive,
                    class: "self-start",
                    onclick: move |_| on_reset.call(()),
                    "{t(\"settings.resetButton\")}"
                }
            }

            section { class: "mt-4 flex flex-col gap-2 rounded-lg border border-destructive/40 p-4",
                h3 { class: "text-sm font-semibold", "{t(\"settings.clearTitle\")}" }
                p { class: "text-xs text-muted-foreground", "{t(\"settings.clearBody\")}" }
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Destructive,
                    class: "self-start",
                    onclick: move |_| on_clear.call(()),
                    "{t(\"settings.clearButton\")}"
                }
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Destructive,
                    class: "self-start",
                    onclick: move |_| on_clear_downloads.call(()),
                    "{t(\"settings.clearDownloadsButton\")}"
                }
            }

            if let Some(status) = status {
                p { class: "text-sm text-muted-foreground", "{status.message()}" }
            }
        }
    }
}

#[component]
pub fn SettingsScreen() -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let mut form = use_signal(|| None::<SettingsForm>);
    let mut status = use_signal(take_pending_status);

    let mut settings = use_resource(move || {
        let api = resource_api.clone();
        async move {
            let result = api.get_settings().await;
            if form.peek().is_none()
                && let Ok(dto) = &result
            {
                form.set(Some(SettingsForm::from(dto.clone())));
            }
            result
        }
    });

    let runs_api = app.api.clone();
    let data_version = app.data_version;
    let runs = use_resource(move || {
        let _ = data_version();
        let api = runs_api.clone();
        async move { api.list_sync_runs().await }
    });

    let sources_api = app.api.clone();
    let sources_version = app.data_version;
    let sources = use_resource(move || {
        let _ = sources_version();
        let api = sources_api.clone();
        async move { api.list_source_status().await }
    });

    let on_change = move |next: SettingsForm| form.set(Some(next));
    let on_language = move |language: Language| {
        if let Some(next) = form() {
            form.set(Some(next.with_language(language)));
        }
    };

    let on_save = {
        let api = app.api.clone();
        let context = app.clone();
        move |_| {
            let Some(current) = form() else {
                return;
            };
            let api = api.clone();
            let context = context.clone();
            spawn_future(async move {
                let result = save_settings(&api, &current).await;
                if result != SettingsStatus::SaveFailed {
                    if *context.language.peek() != current.language {
                        remember_status(&result);
                    }
                    context.set_language(current.language);
                }
                status.set(Some(result));
            });
        }
    };

    let on_export = {
        let api = app.api.clone();
        move |_| {
            let api = api.clone();
            spawn_future(async move {
                status.set(Some(export_local_data(&api).await));
            });
        }
    };

    let on_export_calendar = {
        let api = app.api.clone();
        move |_| {
            let api = api.clone();
            spawn_future(async move {
                status.set(Some(export_calendar(&api).await));
            });
        }
    };

    let on_clear = {
        let api = app.api.clone();
        let mut data_version = app.data_version;
        move |_| {
            if !confirm_clear(&t("settings.clearConfirm")) {
                return;
            }

            let api = api.clone();
            spawn_future(async move {
                let result = clear_local_data(&api).await;
                if matches!(result, SettingsStatus::Cleared(_)) {
                    let next = (*data_version.peek()).wrapping_add(1);
                    data_version.set(next);
                }
                status.set(Some(result));
            });
        }
    };

    let on_clear_downloads = {
        let api = app.api.clone();
        let mut data_version = app.data_version;
        move |_| {
            if !confirm_clear(&t("settings.clearDownloadsConfirm")) {
                return;
            }

            let api = api.clone();
            spawn_future(async move {
                let result = clear_downloaded_files(&api).await;
                if matches!(result, SettingsStatus::DownloadsCleared(_)) {
                    let next = (*data_version.peek()).wrapping_add(1);
                    data_version.set(next);
                }
                status.set(Some(result));
            });
        }
    };

    let on_reset = {
        let api = app.api.clone();
        move |_| {
            if !confirm_clear(&t("settings.resetConfirm")) {
                return;
            }

            let api = api.clone();
            spawn_future(async move {
                match api.reset_onboarding().await {
                    Ok(_) => {
                        #[cfg(target_arch = "wasm32")]
                        {
                            // Let the backend finish clearing the profile before
                            // the reload reads the session again.
                            gloo_timers::future::TimeoutFuture::new(500).await;
                            if let Some(window) = web_sys::window() {
                                let _ = window.location().reload();
                            }
                        }
                    }
                    Err(_) => status.set(Some(SettingsStatus::ResetFailed)),
                }
            });
        }
    };

    let on_open_folder = {
        let api = app.api.clone();
        let toasts = app.toasts.clone();
        move |_| {
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                open_downloads_folder(&api, &toasts).await;
            });
        }
    };

    let (run_rows, runs_error) = match runs.cloned() {
        Some(Ok(rows)) => (rows, None),
        Some(Err(error)) => (Vec::new(), Some(error.kind)),
        None => (Vec::new(), None),
    };

    let (source_rows, sources_error) = match sources.cloned() {
        Some(Ok(rows)) => (rows, None),
        Some(Err(error)) => (Vec::new(), Some(error.kind)),
        None => (Vec::new(), None),
    };

    let current = form();
    let subtitle = current.as_ref().map(|_| t("settings.subtitle"));

    let body = match (current, settings.cloned()) {
        (Some(form), _) => rsx! {
            SettingsView {
                form,
                status: status(),
                runs: run_rows,
                runs_error,
                sources: source_rows,
                sources_error,
                on_change,
                on_save,
                on_export,
                on_export_calendar,
                on_clear,
                on_clear_downloads,
                on_reset,
                on_open_folder,
                on_language,
            }
        },
        (None, Some(Err(error))) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| settings.restart() } }
        }
        _ => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("settings.title"), subtitle,
            {body}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SettingsStatus, remember_status, take_pending_status};

    #[test]
    fn a_pending_status_survives_exactly_one_remount() {
        remember_status(&SettingsStatus::Saved);

        assert_eq!(take_pending_status(), Some(SettingsStatus::Saved));
        assert_eq!(take_pending_status(), None);
    }
}
