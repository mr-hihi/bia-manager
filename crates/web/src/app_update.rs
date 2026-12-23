use leptos::logging::warn;
use leptos::prelude::*;
use leptos::wasm_bindgen::closure::Closure;
use leptos::wasm_bindgen::{JsCast, JsValue};
use web_sys::{MessageEvent, ServiceWorkerContainer};

pub const CHECK_SHELL_MESSAGE: &str = "bm-check-shell";
pub const SHELL_UPDATED_MESSAGE: &str = "bm-shell-updated";

#[derive(Clone, Copy)]
pub struct AppUpdate {
    pub is_ready: RwSignal<bool>,
}

impl AppUpdate {
    pub fn provide() -> AppUpdate {
        let update = AppUpdate {
            is_ready: RwSignal::new(false),
        };
        listen_for_shell_updates(update);
        provide_context(update);
        update
    }
}

pub fn use_app_update() -> AppUpdate {
    expect_context::<AppUpdate>()
}

pub fn ask_for_shell_check() {
    let Some(worker) = get_service_workers().and_then(|workers| workers.controller()) else {
        return;
    };
    if worker
        .post_message(&JsValue::from_str(CHECK_SHELL_MESSAGE))
        .is_err()
    {
        warn!("Cannot ask the service worker to check for a new app version");
    }
}

pub fn reload_page() {
    let reloaded = web_sys::window().map(|window| window.location().reload());
    if !matches!(reloaded, Some(Ok(()))) {
        warn!("Cannot reload the page");
    }
}

fn listen_for_shell_updates(update: AppUpdate) {
    let Some(workers) = get_service_workers() else {
        return;
    };
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        if event.data().as_string().as_deref() == Some(SHELL_UPDATED_MESSAGE) {
            update.is_ready.set(true);
        }
    });
    workers.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();
}

// `navigator.serviceWorker` is undefined outside a secure context (a phone on http://<LAN IP>).
fn get_service_workers() -> Option<ServiceWorkerContainer> {
    let window = web_sys::window()?;
    window
        .is_secure_context()
        .then(|| window.navigator().service_worker())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVICE_WORKER_JS: &str = include_str!("../sw.js");

    #[test]
    fn the_service_worker_uses_the_same_message_names() {
        assert!(SERVICE_WORKER_JS.contains(&format!("\"{CHECK_SHELL_MESSAGE}\"")));
        assert!(SERVICE_WORKER_JS.contains(&format!("\"{SHELL_UPDATED_MESSAGE}\"")));
    }
}
