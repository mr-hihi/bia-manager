#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bia_server::config::Config;
use bia_server::launcher;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cfg = Config::from_args();
    if launcher::is_instance_running(cfg.http_port) {
        if cfg.open_browser {
            launcher::open_ui(&cfg)?;
        }
        return Ok(());
    }
    bia_server::run(cfg).await
}
