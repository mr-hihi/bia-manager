use leptos::ev;
use leptos::prelude::*;

/// From this width the order panel stands beside the tables; keep in step with `app.css`.
pub const WIDE_MIN_PX: u32 = 1024;
/// From this width the main menu, the tables and the order panel fit next to each other.
pub const ROOMY_MIN_PX: u32 = 1600;

pub fn read_viewport_width() -> u32 {
    web_sys::window()
        .and_then(|window| window.inner_width().ok())
        .and_then(|width| width.as_f64())
        .map_or(WIDE_MIN_PX, |width| width as u32)
}

pub fn use_viewport_width() -> ReadSignal<u32> {
    let (width, set_width) = signal(read_viewport_width());
    let listener = window_event_listener(ev::resize, move |_| set_width.set(read_viewport_width()));
    on_cleanup(move || listener.remove());
    width
}
