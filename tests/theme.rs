#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::FakeTransport;
use dioxus::prelude::*;
use rust_app_ui::api::Api;
use rust_app_ui::components::{ToastStore, TopBar};
use rust_app_ui::features::settings::SettingsScreen;
use rust_app_ui::history::HistorySteps;
use rust_app_ui::i18n::Language;
use rust_app_ui::state::{AppContext, SyncView};
use rust_app_ui::theme::{ThemePreference, init_theme, normalize_theme, resolve_theme};
use serde_json::{Value, json};

#[test]
fn system_follows_the_media_query() {
    assert_eq!(resolve_theme("system", true), "dark");
    assert_eq!(resolve_theme("system", false), "light");
}

#[test]
fn explicit_preferences_ignore_the_system() {
    assert_eq!(resolve_theme("dark", false), "dark");
    assert_eq!(resolve_theme("light", true), "light");
}

#[test]
fn unknown_values_fall_back_to_system() {
    assert_eq!(resolve_theme("nonsense", true), "dark");
    assert_eq!(resolve_theme("", false), "light");
    assert_eq!(normalize_theme("nonsense"), ThemePreference::System);
    assert_eq!(normalize_theme("light"), ThemePreference::Light);
    assert_eq!(normalize_theme("dark"), ThemePreference::Dark);
}

type Slot = Rc<RefCell<Option<AppContext>>>;

#[derive(Props, Clone)]
struct HarnessProps {
    transport: FakeTransport,
    slot: Slot,
}

impl PartialEq for HarnessProps {
    fn eq(&self, other: &Self) -> bool {
        self.transport == other.transport
    }
}

/// Settings with the context handed out, so a test can act as the top bar.
fn harness(props: HarnessProps) -> Element {
    let api = use_hook(|| Api::new(Rc::new(props.transport.clone())));
    let app = AppContext {
        api,
        sync: use_signal(SyncView::default),
        session: use_signal(|| None),
        data_version: use_signal(|| 0),
        toasts: use_hook(ToastStore::new),
        language: use_signal(|| Language::En),
        theme: use_signal(ThemePreference::default),
    };
    use_context_provider(|| app.clone());
    *props.slot.borrow_mut() = Some(app);

    rsx! {
        SettingsScreen {}
    }
}

fn mounted(transport: FakeTransport) -> (VirtualDom, AppContext) {
    let slot = Slot::default();
    let props = HarnessProps {
        transport,
        slot: slot.clone(),
    };
    let mut vdom = VirtualDom::new_with_props(harness, props);
    vdom.rebuild(&mut dioxus::core::NoOpMutations);
    settle(&mut vdom);

    let app = slot.borrow().clone().unwrap();
    init_theme("system", &app.api);
    (vdom, app)
}

fn settle(vdom: &mut VirtualDom) {
    for _ in 0..4 {
        vdom.render_immediate(&mut dioxus::core::NoOpMutations);
    }
}

fn block_on(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future);
}

#[test]
fn the_first_click_changes_the_screen_even_when_it_follows_the_system() {
    let (vdom, app) = mounted(FakeTransport::ok(Value::Null));

    vdom.in_runtime(|| {
        app.toggle_theme();
        assert_eq!(*app.theme.peek(), ThemePreference::Dark);
        app.toggle_theme();
        assert_eq!(*app.theme.peek(), ThemePreference::Light);
    });
}

#[test]
fn a_theme_that_cannot_be_saved_goes_back() {
    let (vdom, app) = mounted(FakeTransport::err(json!({ "kind": "db", "message": "x" })));

    vdom.in_runtime(|| {
        app.toggle_theme();
        block_on(app.keep_theme(ThemePreference::System, ThemePreference::Dark));
        assert_eq!(*app.theme.peek(), ThemePreference::System);
        assert_eq!(app.toasts.items().len(), 1);

        // Another click came first: its theme stays.
        app.toggle_theme();
        app.toggle_theme();
        block_on(app.keep_theme(ThemePreference::System, ThemePreference::Dark));
        assert_eq!(*app.theme.peek(), ThemePreference::Light);
    });
}

#[test]
fn a_saved_theme_stores_only_the_theme() {
    let transport = FakeTransport::ok(Value::Null);
    let (vdom, app) = mounted(transport.clone());

    vdom.in_runtime(|| {
        block_on(app.keep_theme(ThemePreference::System, ThemePreference::Dark));
    });

    assert_eq!(transport.last_command(), "set_theme");
    assert_eq!(transport.last_args(), json!({ "theme": "dark" }));
}

#[test]
fn settings_shows_the_theme_picked_in_the_top_bar() {
    common::with_locale(Language::En, || {
        let settings = contracts::SettingsDto::default();
        let transport = FakeTransport::ok(serde_json::to_value(settings).unwrap());
        let (mut vdom, app) = mounted(transport);
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("<select"), "html was {html}");
        assert!(!html.contains("value=\"dark\" selected"), "html was {html}");

        vdom.in_runtime(|| app.toggle_theme());
        settle(&mut vdom);

        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("value=\"dark\""), "html was {html}");
        assert_eq!(html.matches("value=\"dark\"").count(), 2, "html was {html}");
    });
}

#[component]
fn BarHarness(collapsed: bool, searching: bool) -> Element {
    #[derive(Routable, Clone, PartialEq)]
    enum Routes {
        #[route("/")]
        Bar {},
    }

    #[component]
    fn Bar() -> Element {
        let (collapsed, searching) = use_context::<(bool, bool)>();
        rsx! {
            TopBar {
                collapsed,
                searching,
                on_toggle_rail: |_| {},
                on_toggle_theme: |_| {},
                on_back: |_| {},
                on_forward: |_| {},
                steps: HistorySteps { back: true, forward: false },
            }
        }
    }

    use_context_provider(|| (collapsed, searching));
    rsx! {
        Router::<Routes> {}
    }
}

fn bar(collapsed: bool, searching: bool) -> String {
    let mut vdom = VirtualDom::new_with_props(
        BarHarness,
        BarHarnessProps {
            collapsed,
            searching,
        },
    );
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

#[test]
fn the_top_bar_names_its_actions() {
    common::with_locale(Language::En, || {
        let html = bar(false, false);
        for name in [
            "Collapse sidebar",
            "Back",
            "Forward",
            "Search",
            "Switch between light and dark",
        ] {
            let label = format!("aria-label=\"{name}\"");
            assert!(html.contains(&label), "{name}: html was {html}");
        }
        assert!(html.contains("aria-expanded=\"true\""), "html was {html}");

        // Nothing ahead: only that arrow is off.
        assert_eq!(html.matches(" disabled=").count(), 1, "html was {html}");
        let forward = html.find("Forward").unwrap();
        let disabled = html.find(" disabled=").unwrap();
        assert!(disabled > html.find("Back").unwrap() && disabled.abs_diff(forward) < 120);

        let collapsed = bar(true, true);
        assert!(collapsed.contains("Expand sidebar"), "html was {collapsed}");
        assert!(
            collapsed.contains("aria-current=\"page\""),
            "html was {collapsed}"
        );
    });
}
