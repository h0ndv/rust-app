/// Whether there is a screen behind and ahead of this one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistorySteps {
    pub back: bool,
    pub forward: bool,
}

/// The router does not know its place in the web history: its answers are always
/// `true`. The Navigation API of WebView2 does.
#[cfg(target_arch = "wasm32")]
pub fn history_steps() -> HistorySteps {
    use js_sys::Reflect;

    let navigation = web_sys::window()
        .and_then(|window| Reflect::get(&window, &"navigation".into()).ok())
        .filter(|navigation| navigation.is_object());
    let can = |name: &str| {
        navigation.as_ref().is_none_or(|navigation| {
            Reflect::get(navigation, &name.into()).is_ok_and(|value| value.is_truthy())
        })
    };

    HistorySteps {
        back: can("canGoBack"),
        forward: can("canGoForward"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn history_steps() -> HistorySteps {
    HistorySteps::default()
}
