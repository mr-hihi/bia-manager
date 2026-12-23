use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bia_core::sync::{HealthReply, paths};

use crate::app::bind_port;
use crate::config::Config;

const EDGE_PROFILE_DIR_NAME: &str = "edge-profile";
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const PROGRAM_FILES_X86_VAR: &str = "ProgramFiles(x86)";
const PROGRAM_FILES_VAR: &str = "ProgramFiles";

pub fn edge_candidates(env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    [PROGRAM_FILES_X86_VAR, PROGRAM_FILES_VAR]
        .iter()
        .filter_map(|name| env(name))
        .map(|root| {
            PathBuf::from(root)
                .join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe")
        })
        .collect()
}

pub fn edge_args(url: &str, profile: &Path) -> Vec<String> {
    vec![
        format!("--app={url}"),
        String::from("--kiosk-printing"),
        format!("--user-data-dir={}", profile.display()),
        String::from("--no-first-run"),
    ]
}

pub fn ui_url(cfg: &Config) -> String {
    format!("http://localhost:{}/", cfg.http_port)
}

pub fn open_ui(cfg: &Config) -> io::Result<()> {
    let url = ui_url(cfg);
    tracing::info!("Opening the app window at {url}");
    open_window(&url, &window_profile(cfg))
}

// The profile keeps the sign-in and the printer choice of this PC, so it stays when the data moves.
fn window_profile(cfg: &Config) -> PathBuf {
    cfg.per_user_dir
        .as_ref()
        .unwrap_or(&cfg.data_dir)
        .join(EDGE_PROFILE_DIR_NAME)
}

pub fn is_instance_running(http_port: u16) -> bool {
    bind_port(http_port).is_err() && is_answering_health(http_port)
}

pub fn is_answering_health(http_port: u16) -> bool {
    fetch_health(http_port).is_ok_and(|reply| is_health_ok(&reply))
}

fn fetch_health(port: u16) -> io::Result<String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, PROBE_TIMEOUT)?;
    stream.set_read_timeout(Some(PROBE_TIMEOUT))?;
    stream.set_write_timeout(Some(PROBE_TIMEOUT))?;
    let request = format!(
        "GET {} HTTP/1.0\r\nHost: localhost:{port}\r\n\r\n",
        paths::HEALTH
    );
    stream.write_all(request.as_bytes())?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply)?;
    Ok(reply)
}

fn is_health_ok(reply: &str) -> bool {
    let is_status_ok = reply.split_whitespace().nth(1) == Some("200");
    is_status_ok
        && reply.split_once("\r\n\r\n").is_some_and(|(_, body)| {
            serde_json::from_str::<HealthReply>(body.trim()).is_ok_and(|health| health.ok)
        })
}

/// The Windows program has no console, so a failed start would otherwise go unseen.
#[cfg(windows)]
pub fn show_start_error(message: &str) {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const MESSAGE_VAR: &str = "BIA_START_ERROR";
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         [void][System.Windows.Forms.MessageBox]::Show($env:{MESSAGE_VAR}, 'Quản lý Bi-a', 'OK', 'Error')"
    );
    // There is no log yet: its folder is the one that is missing.
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        .env(MESSAGE_VAR, message)
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(windows))]
pub fn show_start_error(_message: &str) {}

#[cfg(windows)]
fn open_window(url: &str, profile: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let edge = edge_candidates(&|name| std::env::var(name).ok())
        .into_iter()
        .find(|path| path.is_file());
    match edge {
        Some(edge) => Command::new(edge)
            .args(edge_args(url, profile))
            .spawn()
            .map(drop),
        None => {
            tracing::warn!("Microsoft Edge was not found; opening the default browser");
            Command::new("cmd")
                .args(["/C", "start", "", url])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .and_then(check_exit)
        }
    }
}

#[cfg(target_os = "macos")]
fn open_window(url: &str, _profile: &Path) -> io::Result<()> {
    std::process::Command::new("open")
        .arg(url)
        .status()
        .and_then(check_exit)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn open_window(url: &str, _profile: &Path) -> io::Result<()> {
    tracing::info!("Open {url} in a browser");
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
fn check_exit(status: std::process::ExitStatus) -> io::Result<()> {
    if status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!("The opener exited with {status}")))
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;

    use axum_server::Handle;

    use super::*;
    use crate::app::serve_http;
    use crate::app::test_support::open_test_state;
    use crate::config::LanMode;

    const HEALTH_REPLY: &str = "HTTP/1.0 200 OK\r\ncontent-type: application/json\r\n\r\n{\"ok\":true,\"server_now\":1000}";

    fn edge_in(root: &str) -> PathBuf {
        PathBuf::from(root).join("Microsoft/Edge/Application/msedge.exe")
    }

    fn candidates_with(vars: &[(&str, &str)]) -> Vec<PathBuf> {
        edge_candidates(&|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    fn serve_once(reply: &'static str) -> TcpListener {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let accepting = listener.try_clone().unwrap();
        thread::spawn(move || {
            let Ok((mut stream, _)) = accepting.accept() else {
                return;
            };
            let mut request = [0u8; 512];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(reply.as_bytes());
        });
        listener
    }

    fn port_of(listener: &TcpListener) -> u16 {
        listener.local_addr().unwrap().port()
    }

    fn free_port() -> u16 {
        port_of(&TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap())
    }

    #[test]
    fn edge_is_looked_up_under_program_files_x86_then_program_files() {
        assert_eq!(
            candidates_with(&[
                ("ProgramFiles", "C:\\Program Files"),
                ("ProgramFiles(x86)", "C:\\Program Files (x86)"),
            ]),
            vec![
                edge_in("C:\\Program Files (x86)"),
                edge_in("C:\\Program Files")
            ]
        );
    }

    #[test]
    fn a_missing_program_files_variable_drops_its_candidate() {
        assert_eq!(
            candidates_with(&[("ProgramFiles", "C:\\Program Files")]),
            vec![edge_in("C:\\Program Files")]
        );
        assert_eq!(candidates_with(&[]), Vec::<PathBuf>::new());
    }

    #[test]
    fn edge_opens_the_app_in_a_window_that_prints_silently_with_its_own_profile() {
        assert_eq!(
            edge_args("http://localhost:8686/", Path::new("/data/edge-profile")),
            [
                "--app=http://localhost:8686/",
                "--kiosk-printing",
                "--user-data-dir=/data/edge-profile",
                "--no-first-run",
            ]
        );
    }

    #[test]
    fn the_window_opens_the_loopback_http_address() {
        let cfg = Config {
            data_dir: PathBuf::from("/data"),
            per_user_dir: None,
            http_port: 9000,
            https_port: 9001,
            lan_mode: LanMode::Https,
            open_browser: true,
        };
        assert_eq!(ui_url(&cfg), "http://localhost:9000/");
    }

    #[test]
    fn the_window_profile_stays_in_the_per_user_folder_when_the_data_is_elsewhere() {
        let cfg = |per_user_dir: Option<&str>| Config {
            data_dir: PathBuf::from("/disk-d/club"),
            per_user_dir: per_user_dir.map(PathBuf::from),
            http_port: 9000,
            https_port: 9001,
            lan_mode: LanMode::Https,
            open_browser: true,
        };
        assert_eq!(
            [
                window_profile(&cfg(Some("/per-user/BiaManager"))),
                window_profile(&cfg(None)),
            ],
            [
                PathBuf::from("/per-user/BiaManager/edge-profile"),
                PathBuf::from("/disk-d/club/edge-profile"),
            ]
        );
    }

    #[test]
    fn a_health_reply_with_ok_true_counts() {
        assert!(is_health_ok(HEALTH_REPLY));
    }

    #[test]
    fn other_replies_do_not_count() {
        assert_eq!(
            [
                "HTTP/1.0 421 Misdirected Request\r\n\r\n{\"ok\":true,\"server_now\":1}",
                "HTTP/1.0 200 OK\r\n\r\n{\"ok\":false,\"server_now\":1}",
                "HTTP/1.0 200 OK\r\n\r\n<html></html>",
                "HTTP/1.0 200 OK",
                "",
            ]
            .map(is_health_ok),
            [false; 5]
        );
    }

    #[test]
    fn a_running_instance_answering_health_is_found() {
        let listener = serve_once(HEALTH_REPLY);
        assert!(is_instance_running(port_of(&listener)));
    }

    async fn instance_found_on_the_real_http_server() -> bool {
        let (_dir, state) = open_test_state().await;
        let listener = bind_port(0).unwrap();
        let port = port_of(&listener);
        let handle = Handle::new();
        let serving = tokio::spawn(serve_http(state, listener, handle.clone()));
        let is_found = tokio::task::spawn_blocking(move || is_instance_running(port))
            .await
            .unwrap();
        handle.shutdown();
        serving.await.unwrap().unwrap();
        is_found
    }

    #[tokio::test]
    async fn the_real_http_server_is_found_as_a_running_instance() {
        assert!(instance_found_on_the_real_http_server().await);
    }

    #[test]
    fn a_free_port_has_no_instance() {
        assert!(!is_instance_running(free_port()));
    }

    #[test]
    fn a_busy_port_of_another_program_is_not_an_instance() {
        let listener = serve_once("HTTP/1.0 404 Not Found\r\n\r\nnope");
        assert!(!is_instance_running(port_of(&listener)));
    }
}
