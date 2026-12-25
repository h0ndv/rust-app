use dioxus::prelude::*;

use crate::api::Api;
use crate::components::{Toast, ToastKind, ToastSink};
use crate::i18n::t;
use crate::state::{spawn_future, use_app};

/// Whether the original opened. A failure is already announced.
pub async fn open_in_app(api: &Api, toasts: &dyn ToastSink, url: &str) -> bool {
    match api.open_in_app(url).await {
        Ok(_) => true,
        Err(error) => {
            toasts.push(Toast::new(ToastKind::Error, t(error.key())));
            false
        }
    }
}

/// The handler of every row that opens its original on the source.
pub fn use_open_in_app() -> EventHandler<String> {
    let app = use_app();

    use_callback(move |url: String| {
        let app = app.clone();
        spawn_future(async move {
            open_in_app(&app.api, &app.toasts, &url).await;
        });
    })
}
