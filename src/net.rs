use dioxus::prelude::*;

/// Whether the machine has a network route. The browser reports it through
/// `navigator.onLine` and the `online`/`offline` events; the desktop shell is
/// the same WebView, so the signal comes from the same place.
#[cfg(target_arch = "wasm32")]
pub fn use_online() -> Signal<bool> {
    use std::rc::Rc;

    use js_sys::wasm_bindgen::JsCast;
    use js_sys::wasm_bindgen::closure::Closure;

    struct Listeners {
        window: web_sys::Window,
        online: Closure<dyn FnMut()>,
        offline: Closure<dyn FnMut()>,
    }

    impl Drop for Listeners {
        fn drop(&mut self) {
            let _ = self.window.remove_event_listener_with_callback(
                "online",
                self.online.as_ref().unchecked_ref(),
            );
            let _ = self.window.remove_event_listener_with_callback(
                "offline",
                self.offline.as_ref().unchecked_ref(),
            );
        }
    }

    let initial = web_sys::window()
        .map(|window| window.navigator().on_line())
        .unwrap_or(true);
    let mut online = use_signal(|| initial);

    use_hook(move || {
        let Some(window) = web_sys::window() else {
            return Rc::new(None::<Listeners>);
        };

        let up = Closure::<dyn FnMut()>::new(move || online.set(true));
        let down = Closure::<dyn FnMut()>::new(move || online.set(false));

        let _ = window.add_event_listener_with_callback("online", up.as_ref().unchecked_ref());
        let _ = window.add_event_listener_with_callback("offline", down.as_ref().unchecked_ref());

        Rc::new(Some(Listeners {
            window,
            online: up,
            offline: down,
        }))
    });

    online
}

#[cfg(not(target_arch = "wasm32"))]
pub fn use_online() -> Signal<bool> {
    use_signal(|| true)
}
