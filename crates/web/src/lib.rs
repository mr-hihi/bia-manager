pub mod api;
pub mod app;
pub mod app_update;
pub mod components;
pub mod download;
pub mod pages;
pub mod print_station;
pub mod shell;
pub mod storage;
pub mod sync;
pub mod ui;
pub mod viewport;

pub fn start() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
