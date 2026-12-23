use std::io;
use std::path::PathBuf;

use bia_core::sync::paths;
use clap::{Parser, ValueEnum};

use crate::data_dir;

const DATA_DIR_NAME: &str = "BiaManager";
const DEFAULT_HTTP_PORT: u16 = 8686;
const DEFAULT_HTTPS_PORT: u16 = 8687;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LanMode {
    Https,
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The folder at start, which holds the logs of this run; `AppState::data_dir` follows a move.
    pub data_dir: PathBuf,
    /// `None` when `--data-dir` names the folder, so the settings page cannot choose another one.
    pub per_user_dir: Option<PathBuf>,
    pub http_port: u16,
    pub https_port: u16,
    pub lan_mode: LanMode,
    pub open_browser: bool,
}

#[derive(Debug, Parser)]
#[command(name = "bia-manager", version, about = "Billiard club manager server")]
struct Args {
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    #[arg(long, value_name = "PORT", default_value_t = DEFAULT_HTTP_PORT)]
    http_port: u16,
    #[arg(long, value_name = "PORT", default_value_t = DEFAULT_HTTPS_PORT)]
    https_port: u16,
    #[arg(long, value_enum, default_value_t = LanMode::Https)]
    lan_mode: LanMode,
    #[arg(long)]
    no_browser: bool,
}

impl Config {
    pub fn from_args() -> io::Result<Config> {
        Config::from_parsed(Args::parse(), default_data_dir())
    }

    fn from_parsed(args: Args, per_user_dir: PathBuf) -> io::Result<Config> {
        let (data_dir, per_user_dir) = match args.data_dir {
            Some(named) => (named, None),
            None => {
                let chosen = data_dir::find_choice(&per_user_dir)?;
                (
                    chosen.unwrap_or_else(|| per_user_dir.clone()),
                    Some(per_user_dir),
                )
            }
        };
        Ok(Config {
            data_dir,
            per_user_dir,
            http_port: args.http_port,
            https_port: args.https_port,
            lan_mode: args.lan_mode,
            open_browser: !args.no_browser,
        })
    }

    pub fn app_url(&self, hostname: &str) -> String {
        match self.lan_mode {
            LanMode::Https => format!("https://{hostname}:{}/", self.https_port),
            LanMode::Http => format!("http://{hostname}:{}/", self.http_port),
        }
    }

    pub fn setup_url(&self, hostname: &str) -> Option<String> {
        (self.lan_mode == LanMode::Https)
            .then(|| format!("http://{hostname}:{}{}", self.http_port, paths::SETUP_PAGE))
    }
}

pub fn default_data_dir() -> PathBuf {
    local_data_root()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(DATA_DIR_NAME)
}

#[cfg(windows)]
fn local_data_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn local_data_root() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn local_data_root() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        Args::parse_from(std::iter::once("bia-manager").chain(args.iter().copied()))
    }

    fn config_from_args(args: &[&str]) -> Config {
        Config::from_parsed(parse(args), PathBuf::from("/per-user/BiaManager")).unwrap()
    }

    fn rejects_args(args: &[&str]) -> bool {
        Args::try_parse_from(std::iter::once("bia-manager").chain(args.iter().copied())).is_err()
    }

    #[test]
    fn no_arguments_give_the_default_ports_https_lan_and_the_browser() {
        assert_eq!(
            config_from_args(&[]),
            Config {
                data_dir: PathBuf::from("/per-user/BiaManager"),
                per_user_dir: Some(PathBuf::from("/per-user/BiaManager")),
                http_port: 8686,
                https_port: 8687,
                lan_mode: LanMode::Https,
                open_browser: true,
            }
        );
    }

    #[test]
    fn every_flag_overrides_its_default() {
        assert_eq!(
            config_from_args(&[
                "--data-dir",
                "/srv/club",
                "--http-port",
                "9000",
                "--https-port",
                "9001",
                "--lan-mode",
                "http",
                "--no-browser",
            ]),
            Config {
                data_dir: PathBuf::from("/srv/club"),
                per_user_dir: None,
                http_port: 9000,
                https_port: 9001,
                lan_mode: LanMode::Http,
                open_browser: false,
            }
        );
    }

    #[test]
    fn the_folder_chosen_in_the_settings_is_used_unless_an_argument_names_one() {
        let root = tempfile::tempdir().unwrap();
        let per_user_dir = root.path().join("BiaManager");
        data_dir::save_choice(&per_user_dir, "/disk-d/club".as_ref()).unwrap();
        let data_dir_for = |args: &[&str]| {
            Config::from_parsed(parse(args), per_user_dir.clone())
                .unwrap()
                .data_dir
        };
        assert_eq!(data_dir_for(&[]), PathBuf::from("/disk-d/club"));
        assert_eq!(
            data_dir_for(&["--data-dir", "/srv/club"]),
            PathBuf::from("/srv/club")
        );
    }

    fn urls_for(lan_mode: &str) -> (String, Option<String>) {
        let cfg = config_from_args(&["--lan-mode", lan_mode]);
        (cfg.app_url("192.168.1.15"), cfg.setup_url("192.168.1.15"))
    }

    #[test]
    fn https_mode_opens_the_app_over_https_and_sets_up_phones_over_http() {
        assert_eq!(
            urls_for("https"),
            (
                String::from("https://192.168.1.15:8687/"),
                Some(String::from("http://192.168.1.15:8686/setup"))
            )
        );
    }

    #[test]
    fn http_mode_opens_the_app_over_http_with_no_setup() {
        assert_eq!(
            urls_for("http"),
            (String::from("http://192.168.1.15:8686/"), None)
        );
    }

    #[test]
    fn an_unknown_lan_mode_is_rejected() {
        assert!(rejects_args(&["--lan-mode", "ftp"]));
    }

    #[test]
    fn default_data_dir_ends_with_the_app_folder() {
        assert!(default_data_dir().ends_with(DATA_DIR_NAME));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn default_data_dir_on_macos_is_under_application_support() {
        assert!(
            default_data_dir()
                .parent()
                .is_some_and(|parent| parent.ends_with("Library/Application Support"))
        );
    }
}
