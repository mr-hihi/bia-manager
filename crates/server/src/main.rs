#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bia_server::config::Config;
use bia_server::{data_dir, launcher};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cfg = Config::from_args()?;
    if launcher::is_instance_running(cfg.http_port) {
        if cfg.open_browser {
            launcher::open_ui(&cfg)?;
        }
        return Ok(());
    }
    if let Err(missing) = data_dir::check_chosen(&cfg) {
        launcher::show_start_error(&missing.to_string());
        return Err(missing.into());
    }
    bia_server::run(cfg).await
}
