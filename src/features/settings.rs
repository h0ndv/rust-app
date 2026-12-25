use contracts::{SettingsDto, SourceStatusDto, SyncRunDto};
use dioxus::prelude::*;

use crate::api::Api;
use crate::components::primitives::{
    Badge, BadgeVariant, Button, ButtonSize, ButtonVariant, ConfirmButton, Select, SelectOption,
    Switch,
};
use crate::components::{
    CARD_LIST, EmptyNote, ErrorNote, LanguageSelect, Loading, Screen, Section, Toast, ToastKind,
    ToastSink,
};
use crate::domain::{source_label, source_provides_key};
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
}

/// What a command of this screen has to say. A saved preference says nothing:
/// its control already shows the new value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsStatus {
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

    pub fn toast(&self) -> Toast {
        match self {
            Self::Cleared(count) | Self::DownloadsCleared(count) => {
                Toast::new(ToastKind::Success, tn(self.key(), count_i64(*count)))
            }
            Self::Exported(path) | Self::CalendarExported(path) => {
                Toast::new(ToastKind::Success, t(self.key())).with_description(path.clone())
            }
            Self::NotificationsDenied => Toast::new(ToastKind::Warning, t(self.key())),
            _ => Toast::new(ToastKind::Error, t(self.key())),
        }
    }
}

fn count_i64(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// Persists a changed preference and applies it. The caller updates the context
/// language signal, which rebuilds the tree with the new catalog.
pub async fn save_settings(
    api: &Api,
    previous: &SettingsForm,
    next: &SettingsForm,
) -> Result<(), SettingsStatus> {
    if api.save_settings(next.to_dto()).await.is_err() {
        return Err(SettingsStatus::SaveFailed);
    }

    crate::i18n::set_language(next.language);
    if next.theme != previous.theme {
        set_theme(&next.theme, api);
    }

    // Only turning them on asks: a denied permission must not warn again on
    // every other change.
    let turned_on = next.notifications && !previous.notifications;
    if turned_on && !ensure_notification_permission(api).await {
        return Err(SettingsStatus::NotificationsDenied);
    }

    Ok(())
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

/// The webview asks before the editor drops unsent work. Native builds only run
/// tests, which never confirm.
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

fn sync_status_variant(status: &str) -> BadgeVariant {
    match status {
        "ok" => BadgeVariant::Success,
        "partial" => BadgeVariant::Warning,
        "failed" => BadgeVariant::Destructive,
        _ => BadgeVariant::Secondary,
    }
}

fn source_state(state: &str) -> Option<(&'static str, BadgeVariant)> {
    match state {
        "ok" => Some(("settings.sourceOk", BadgeVariant::Success)),
        "failed" => Some(("settings.sourceFailed", BadgeVariant::Warning)),
        _ => None,
    }
}

const INTERVALS: [u32; 6] = [15, 30, 60, 120, 240, 720];

/// Zero keeps the archive forever.
const RETENTIONS: [u32; 5] = [30, 90, 180, 365, 0];

fn interval_label(minutes: u32) -> String {
    if minutes >= 60 && minutes.is_multiple_of(60) {
        tn("settings.everyHours", i64::from(minutes / 60))
    } else {
        tn("settings.everyMinutes", i64::from(minutes))
    }
}

fn retention_label(days: u32) -> String {
    match days {
        0 => t("settings.forever"),
        days => tn("settings.days", i64::from(days)),
    }
}

/// The usual choices, plus the saved value when it is none of them.
fn choices(values: &[u32], current: u32, label: fn(u32) -> String) -> Vec<SelectOption> {
    let extra = (!values.contains(&current)).then_some(current);

    extra
        .into_iter()
        .chain(values.iter().copied())
        .map(|value| SelectOption {
            value: value.to_string(),
            label: label(value),
        })
        .collect()
}

/// One preference: its name and what it does on the left, the control on the
/// right.
#[component]
fn SettingRow(
    label: String,
    #[props(default)] hint: Option<String>,
    #[props(default)] mono_hint: bool,
    children: Element,
) -> Element {
    rsx! {
        div { class: "flex min-h-14 flex-wrap items-center justify-between gap-x-6 gap-y-2 py-2.5",
            div { class: "flex min-w-0 flex-1 basis-80 flex-col",
                span { "{label}" }
                if let Some(hint) = hint {
                    span {
                        class: if mono_hint {
                            "font-mono text-xs break-all text-muted-foreground"
                        } else {
                            "max-w-[70ch] text-xs text-muted-foreground"
                        },
                        "{hint}"
                    }
                }
            }
            div { class: "flex shrink-0 items-center gap-2", {children} }
        }
    }
}

#[component]
fn SourceRow(status: SourceStatusDto, language: Language) -> Element {
    let checked = status.last_checked_at.map(|stamp| {
        t("settings.sourceChecked").replace("%{stamp}", &format_stamp(&stamp, language))
    });
    // The badge already says it.
    let error = status.last_error.filter(|error| error != "no session");
    let hint = [Some(t(source_provides_key(status.source))), checked, error]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

    rsx! {
        SettingRow {
            label: source_label(status.source),
            hint,
            if let Some((key, variant)) = source_state(&status.state) {
                Badge { variant, "{t(key)}" }
            } else {
                Badge { variant: BadgeVariant::Secondary, "{status.state}" }
            }
        }
    }
}

#[component]
fn SyncRunRow(run: SyncRunDto, language: Language) -> Element {
    rsx! {
        li { class: "flex flex-col gap-1 py-3",
            div { class: "flex items-center gap-3.5",
                span { class: "min-w-0 flex-1", "{format_stamp(&run.started_at, language)}" }
                span { class: "text-xs text-muted-foreground",
                    {t("settings.syncRequests").replace("%{count}", &run.requests.to_string())}
                }
                Badge { variant: sync_status_variant(&run.status), "{t(sync_status_key(&run.status))}" }
            }
            if !run.errors.is_empty() {
                details { class: "text-xs text-muted-foreground",
                    summary { class: "w-fit cursor-pointer rounded-sm hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                        "{tn(\"settings.syncErrors\", run.errors.len() as i64)}"
                    }
                    ul { class: "mt-1 flex flex-col gap-1",
                        for error in run.errors {
                            li { key: "{error}", class: "break-words", "{error}" }
                        }
                    }
                }
            }
        }
    }
}

/// Every preference applies when it changes; there is no form to submit.
#[component]
pub fn SettingsView(
    form: SettingsForm,
    #[props(default)] runs: Vec<SyncRunDto>,
    #[props(default)] runs_error: Option<ErrorKind>,
    #[props(default)] sources: Vec<SourceStatusDto>,
    #[props(default)] sources_error: Option<ErrorKind>,
    on_change: EventHandler<SettingsForm>,
    on_pick_folder: EventHandler<()>,
    on_open_folder: EventHandler<()>,
    on_export: EventHandler<()>,
    on_export_calendar: EventHandler<()>,
    on_clear: EventHandler<()>,
    on_clear_downloads: EventHandler<()>,
    on_reset: EventHandler<()>,
) -> Element {
    let language = active_language();
    let form = use_memo(use_reactive((&form,), |(form,)| form));
    let change = move |edit: &dyn Fn(&mut SettingsForm)| {
        let mut next = form();
        edit(&mut next);
        on_change.call(next);
    };
    let current = form();

    let theme_options: Vec<SelectOption> = THEMES
        .iter()
        .map(|(value, key)| SelectOption {
            value: (*value).to_string(),
            label: t(key),
        })
        .collect();
    let delete = t("settings.delete");

    rsx! {
        div { class: "flex flex-col gap-7",
            Section { title: t("settings.general"),
                div { class: CARD_LIST,
                    SettingRow { label: t("settings.language"),
                        LanguageSelect {
                            aria_label: t("settings.language"),
                            value: current.language,
                            on_change: move |language| change(&|form| form.language = language),
                        }
                    }
                    SettingRow { label: t("settings.theme"),
                        Select {
                            value: current.theme.clone(),
                            options: theme_options,
                            aria_label: t("settings.theme"),
                            onchange: move |value: String| change(&|form| form.theme = value.clone()),
                        }
                    }
                    SettingRow {
                        label: t("settings.notifications"),
                        hint: t("settings.notificationsHint"),
                        Switch {
                            checked: current.notifications,
                            label: t("settings.notifications"),
                            onchange: move |checked| change(&|form| form.notifications = checked),
                        }
                    }
                }
            }

            Section { title: t("settings.filesTitle"),
                div { class: CARD_LIST,
                    SettingRow {
                        label: t("settings.downloadsDir"),
                        hint: current.downloads_dir.clone(),
                        mono_hint: true,
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Quiet,
                            aria_label: t("settings.openDownloadsFolder"),
                            onclick: move |_| on_open_folder.call(()),
                            "{t(\"common.open\")}"
                        }
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Quiet,
                            aria_label: t("settings.changeDownloadsFolder"),
                            onclick: move |_| on_pick_folder.call(()),
                            "{t(\"settings.change\")}"
                        }
                    }
                    SettingRow {
                        label: t("settings.archiveRetention"),
                        hint: t("settings.archiveRetentionHint"),
                        Select {
                            value: current.archive_retention_days.to_string(),
                            options: choices(&RETENTIONS, current.archive_retention_days, retention_label),
                            aria_label: t("settings.archiveRetention"),
                            onchange: move |value: String| {
                                if let Ok(days) = value.parse() {
                                    change(&|form| form.archive_retention_days = days);
                                }
                            },
                        }
                    }
                    SettingRow {
                        label: t("settings.calendarTitle"),
                        hint: t("settings.calendarBody"),
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Quiet,
                            onclick: move |_| on_export_calendar.call(()),
                            "{t(\"settings.calendarButton\")}"
                        }
                    }
                    SettingRow {
                        label: t("settings.exportTitle"),
                        hint: t("settings.exportBody"),
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Quiet,
                            onclick: move |_| on_export.call(()),
                            "{t(\"settings.exportButton\")}"
                        }
                    }
                }
            }

            Section { title: t("settings.syncTitle"),
                div { class: CARD_LIST,
                    SettingRow {
                        label: t("settings.syncInterval"),
                        hint: t("settings.syncIntervalHint"),
                        Select {
                            value: current.sync_interval_minutes.to_string(),
                            options: choices(&INTERVALS, current.sync_interval_minutes, interval_label),
                            aria_label: t("settings.syncInterval"),
                            onchange: move |value: String| {
                                if let Ok(minutes) = value.parse() {
                                    change(&|form| form.sync_interval_minutes = minutes);
                                }
                            },
                        }
                    }
                    for status in sources.clone() {
                        SourceRow { key: "{status.source:?}", status, language }
                    }
                }
                if let Some(kind) = sources_error {
                    ErrorNote { kind }
                } else if sources.is_empty() {
                    p { class: "text-xs text-muted-foreground", "{t(\"settings.sourcesEmpty\")}" }
                }
            }

            Section { title: t("settings.syncRunsTitle"),
                if let Some(kind) = runs_error {
                    ErrorNote { kind }
                } else if runs.is_empty() {
                    EmptyNote { "{t(\"settings.syncRunsEmpty\")}" }
                } else {
                    ul { class: CARD_LIST,
                        for run in runs {
                            SyncRunRow { key: "{run.id}", run, language }
                        }
                    }
                }
            }

            Section { title: t("settings.deleteTitle"),
                div { class: CARD_LIST,
                    SettingRow {
                        label: t("settings.clearDownloadsTitle"),
                        hint: t("settings.clearDownloadsBody"),
                        ConfirmButton {
                            label: delete.clone(),
                            confirm: t("settings.deleteConfirm"),
                            variant: ButtonVariant::Quiet,
                            aria_label: format!("{delete}: {}", t("settings.clearDownloadsTitle")),
                            on_confirm: on_clear_downloads,
                        }
                    }
                    SettingRow { label: t("settings.clearTitle"), hint: t("settings.clearBody"),
                        ConfirmButton {
                            label: delete.clone(),
                            confirm: t("settings.deleteConfirm"),
                            variant: ButtonVariant::Quiet,
                            aria_label: format!("{delete}: {}", t("settings.clearTitle")),
                            on_confirm: on_clear,
                        }
                    }
                    SettingRow { label: t("settings.resetTitle"), hint: t("settings.resetBody"),
                        ConfirmButton {
                            label: t("settings.resetButton"),
                            confirm: t("settings.resetConfirm"),
                            variant: ButtonVariant::Quiet,
                            on_confirm: on_reset,
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn SettingsScreen() -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let mut form = use_signal(|| None::<SettingsForm>);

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

    // The top bar changes the theme too, and this form saves every preference.
    let theme = app.theme;
    use_effect(move || {
        let theme = theme().as_str();
        let current = form.peek().clone();
        if let Some(mut next) = current
            && next.theme != theme
        {
            next.theme = theme.to_string();
            form.set(Some(next));
        }
    });

    let change_context = app.clone();
    let on_change = use_callback(move |next: SettingsForm| {
        let Some(previous) = form.peek().clone() else {
            return;
        };
        form.set(Some(next.clone()));

        let context = change_context.clone();
        let mut theme = context.theme;
        if next.theme != previous.theme {
            theme.set(normalize_theme(&next.theme));
        }
        spawn_future(async move {
            let result = save_settings(&context.api, &previous, &next).await;
            if let Err(status) = &result {
                context.toasts.push(status.toast());
            }
            if result == Err(SettingsStatus::SaveFailed) {
                // A later change, or another screen, is not undone.
                if let Ok(mut form) = form.try_write()
                    && form.as_ref() == Some(&next)
                {
                    theme.set(normalize_theme(&previous.theme));
                    *form = Some(previous);
                }
            } else if *context.language.peek() != next.language {
                context.set_language(next.language);
            }
        });
    });

    let pick_context = app.clone();
    let on_pick_folder = use_callback(move |_: ()| {
        let context = pick_context.clone();
        spawn(async move {
            match context.api.pick_downloads_folder().await {
                Ok(Some(folder)) => {
                    let current = form.peek().clone();
                    if let Some(mut next) = current {
                        next.downloads_dir = folder;
                        on_change.call(next);
                    }
                }
                Ok(None) => {}
                Err(error) => context
                    .toasts
                    .push(Toast::new(ToastKind::Error, t(error.key()))),
            }
        });
    });

    let folder_context = app.clone();
    let on_open_folder = move |_: ()| {
        let context = folder_context.clone();
        spawn_future(async move {
            open_downloads_folder(&context.api, &context.toasts).await;
        });
    };

    let export_context = app.clone();
    let on_export = move |_: ()| {
        let context = export_context.clone();
        spawn_future(async move {
            let status = export_local_data(&context.api).await;
            context.toasts.push(status.toast());
        });
    };

    let calendar_context = app.clone();
    let on_export_calendar = move |_: ()| {
        let context = calendar_context.clone();
        spawn_future(async move {
            let status = export_calendar(&context.api).await;
            context.toasts.push(status.toast());
        });
    };

    let clear_context = app.clone();
    let on_clear = move |_: ()| {
        let context = clear_context.clone();
        spawn_future(async move {
            let status = clear_local_data(&context.api).await;
            if matches!(status, SettingsStatus::Cleared(_)) {
                context.data_changed();
            }
            context.toasts.push(status.toast());
        });
    };

    let downloads_context = app.clone();
    let on_clear_downloads = move |_: ()| {
        let context = downloads_context.clone();
        spawn_future(async move {
            let status = clear_downloaded_files(&context.api).await;
            if matches!(status, SettingsStatus::DownloadsCleared(_)) {
                context.data_changed();
            }
            context.toasts.push(status.toast());
        });
    };

    let reset_context = app.clone();
    let on_reset = move |_: ()| {
        let context = reset_context.clone();
        spawn_future(async move {
            match context.api.reset_onboarding().await {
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
                Err(_) => context.toasts.push(SettingsStatus::ResetFailed.toast()),
            }
        });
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

    let body = match (form(), settings.cloned()) {
        (Some(form), _) => rsx! {
            SettingsView {
                form,
                runs: run_rows,
                runs_error,
                sources: source_rows,
                sources_error,
                on_change,
                on_pick_folder,
                on_open_folder,
                on_export,
                on_export_calendar,
                on_clear,
                on_clear_downloads,
                on_reset,
            }
        },
        (None, Some(Err(error))) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| settings.restart() } }
        }
        _ => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("settings.title"), subtitle: t("settings.subtitle"),
            {body}
        }
    }
}
