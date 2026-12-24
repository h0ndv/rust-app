/// Ctrl+K on Windows and Cmd+K on macOS. The key is compared without case so
/// a keyboard layout that reports `K` still matches.
pub fn is_search_shortcut(ctrl: bool, meta: bool, key: &str) -> bool {
    (ctrl || meta) && key.eq_ignore_ascii_case("k")
}

/// Focuses the search box, or calls `on_missing` when the screen has none.
/// `on_missing` runs in a DOM listener, outside the Dioxus runtime: it may write
/// a signal, not navigate.
#[cfg(target_arch = "wasm32")]
pub fn use_search_shortcut(input_id: &'static str, on_missing: impl FnMut() + 'static) {
    use std::rc::Rc;

    use dioxus::prelude::use_hook;
    use js_sys::wasm_bindgen::JsCast;
    use js_sys::wasm_bindgen::closure::Closure;

    struct KeyListener {
        window: web_sys::Window,
        handler: Closure<dyn FnMut(web_sys::Event)>,
    }

    impl Drop for KeyListener {
        fn drop(&mut self) {
            let _ = self.window.remove_event_listener_with_callback(
                "keydown",
                self.handler.as_ref().unchecked_ref(),
            );
        }
    }

    let on_missing = std::cell::RefCell::new(on_missing);
    use_hook(move || {
        let Some(window) = web_sys::window() else {
            return Rc::new(None::<KeyListener>);
        };

        let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            let Ok(key) = event.dyn_into::<web_sys::KeyboardEvent>() else {
                return;
            };

            if !is_search_shortcut(key.ctrl_key(), key.meta_key(), &key.key()) {
                return;
            }

            key.prevent_default();

            let Some(input) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.get_element_by_id(input_id))
                .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
            else {
                (on_missing.borrow_mut())();
                return;
            };

            let _ = input.focus();
        });

        let _ =
            window.add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref());

        Rc::new(Some(KeyListener { window, handler }))
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub fn use_search_shortcut(_input_id: &'static str, _on_missing: impl FnMut() + 'static) {}
