use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use bia_core::system::{LatestVersion, SoftwareUpdate};
use tokio::sync::Notify;
use ureq::Agent;
use ureq::tls::TlsConfig;

use crate::launcher;

const RUNNING_VERSION: &str = env!("CARGO_PKG_VERSION");
const VERSION_URL: &str =
    "https://raw.githubusercontent.com/mr-hihi/bia-manager/main/release/windows/version.txt";
const PROGRAM_URL: &str =
    "https://raw.githubusercontent.com/mr-hihi/bia-manager/main/release/windows/bia-manager.exe";
const VERSION_CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_VERSION_BYTES: u64 = 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(9 * 60);
const MAX_PROGRAM_BYTES: u64 = 200 * 1024 * 1024;
const NEW_FILE_SUFFIX: &str = ".new";
const PREVIOUS_FILE_SUFFIX: &str = ".old";
const FAILED_FILE_SUFFIX: &str = ".failed";
const NO_BROWSER_ARG: &str = "--no-browser";
const START_TIMEOUT: Duration = Duration::from_secs(60);
const START_CHECK_INTERVAL: Duration = Duration::from_millis(300);

const DOS_MAGIC: &[u8] = b"MZ";
const PE_OFFSET_AT: usize = 0x3c;
const PE_X64_HEADER: &[u8] = b"PE\0\0\x64\x86";
// `build.rs` embeds this name in the version information of the Windows program.
const PRODUCT_NAME: &str = "Quan ly Bi-a";

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("the download failed: {0}")]
    Download(#[from] ureq::Error),
    #[error("the version file does not hold a version number")]
    UnreadableVersion,
    #[error("the downloaded file is not the Windows program of this app")]
    NotTheProgram,
    #[error("the download still gives the program that is running")]
    NotPublishedYet,
    #[error("the program file cannot be replaced: {0}")]
    Replace(#[from] io::Error),
}

#[derive(Clone, Default)]
pub struct Updater {
    is_updating: Arc<AtomicBool>,
    restart_request: Arc<Notify>,
}

impl Updater {
    pub fn try_begin(&self) -> bool {
        !self.is_updating.swap(true, Ordering::SeqCst)
    }

    pub fn finish(&self) {
        self.is_updating.store(false, Ordering::SeqCst);
    }

    pub fn request_restart(&self) {
        self.restart_request.notify_one();
    }

    pub async fn wait_for_restart_request(&self) {
        self.restart_request.notified().await;
    }
}

#[derive(Debug, Clone)]
pub struct ReleaseSource {
    version_url: String,
    program_url: String,
}

impl ReleaseSource {
    pub fn on_github() -> ReleaseSource {
        ReleaseSource {
            version_url: String::from(VERSION_URL),
            program_url: String::from(PROGRAM_URL),
        }
    }
}

pub fn check_latest_version(source: &ReleaseSource) -> Result<LatestVersion, UpdateError> {
    let file = download(
        &source.version_url,
        VERSION_CHECK_TIMEOUT,
        MAX_VERSION_BYTES,
    )?;
    let version = std::str::from_utf8(&file)
        .map_err(|_| UpdateError::UnreadableVersion)?
        .trim();
    let latest = parse_version(version).ok_or(UpdateError::UnreadableVersion)?;
    Ok(LatestVersion {
        version: version.to_owned(),
        is_newer: parse_version(RUNNING_VERSION).is_none_or(|running| latest > running),
    })
}

fn parse_version(version: &str) -> Option<[u32; 3]> {
    let numbers: Vec<u32> = version
        .split('.')
        .map(|number| number.parse().ok())
        .collect::<Option<_>>()?;
    numbers.try_into().ok()
}

pub fn install_latest(exe: &Path, source: &ReleaseSource) -> Result<SoftwareUpdate, UpdateError> {
    if !check_latest_version(source)?.is_newer {
        return Ok(SoftwareUpdate::AlreadyLatest);
    }
    let program = download(&source.program_url, DOWNLOAD_TIMEOUT, MAX_PROGRAM_BYTES)?;
    if !is_this_app_for_windows(&program) {
        return Err(UpdateError::NotTheProgram);
    }
    forget_failed_version(exe)?;
    // GitHub caches each file for a few minutes, so a new version file can come with the old program.
    if program == fs::read(exe)? {
        return Err(UpdateError::NotPublishedYet);
    }
    replace_program(exe, &program)?;
    tracing::info!("Installed a new version of {} bytes", program.len());
    Ok(SoftwareUpdate::Restarting)
}

pub fn is_rolled_back(exe: &Path) -> bool {
    with_suffix(exe, FAILED_FILE_SUFFIX).exists()
}

fn forget_failed_version(exe: &Path) -> io::Result<()> {
    match fs::remove_file(with_suffix(exe, FAILED_FILE_SUFFIX)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn download(url: &str, timeout: Duration, max_bytes: u64) -> Result<Vec<u8>, ureq::Error> {
    #[expect(
        deprecated,
        reason = "aws-lc, the suggested provider, needs CMake and NASM on the Windows build machine"
    )]
    let crypto = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(crypto))
        .build();
    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(timeout))
        .https_only(url.starts_with("https://"))
        .tls_config(tls)
        .build()
        .into();
    agent
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(max_bytes)
        .read_to_vec()
}

fn is_this_app_for_windows(file: &[u8]) -> bool {
    let product_name: Vec<u8> = PRODUCT_NAME
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    file.starts_with(DOS_MAGIC)
        && find_pe_header(file).is_some_and(|header| header.starts_with(PE_X64_HEADER))
        && file
            .windows(product_name.len())
            .any(|window| window == product_name)
}

fn find_pe_header(file: &[u8]) -> Option<&[u8]> {
    let offset = file
        .get(PE_OFFSET_AT..PE_OFFSET_AT + size_of::<u32>())?
        .try_into()
        .map(u32::from_le_bytes)
        .ok()?;
    file.get(usize::try_from(offset).ok()?..)
}

fn with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut path = OsString::from(exe);
    path.push(suffix);
    PathBuf::from(path)
}

// Windows refuses to overwrite the file of a running program but lets it be renamed.
fn replace_program(exe: &Path, program: &[u8]) -> io::Result<()> {
    let new_file = with_suffix(exe, NEW_FILE_SUFFIX);
    let previous_file = with_suffix(exe, PREVIOUS_FILE_SUFFIX);
    write_to_disk(&new_file, program)?;
    fs::rename(exe, &previous_file)?;
    if let Err(error) = fs::rename(&new_file, exe) {
        fs::rename(&previous_file, exe)?;
        return Err(error);
    }
    Ok(())
}

fn write_to_disk(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    file.sync_all()
}

// The page that asked for the update reloads itself, so a restart opens no second window.
pub fn restart_args(args: impl Iterator<Item = OsString>) -> Vec<OsString> {
    let mut args: Vec<OsString> = args.collect();
    if !args.iter().any(|arg| arg == OsStr::new(NO_BROWSER_ARG)) {
        args.push(OsString::from(NO_BROWSER_ARG));
    }
    args
}

pub fn start_or_roll_back(exe: &Path, args: &[OsString], http_port: u16) -> io::Result<()> {
    let Err(error) = start_and_wait_for_health(exe, args, http_port) else {
        return Ok(());
    };
    tracing::error!("The new version does not run, going back to the previous one: {error}");
    fs::rename(exe, with_suffix(exe, FAILED_FILE_SUFFIX))?;
    fs::rename(with_suffix(exe, PREVIOUS_FILE_SUFFIX), exe)?;
    start(exe, args).map(drop)
}

fn start_and_wait_for_health(exe: &Path, args: &[OsString], http_port: u16) -> io::Result<()> {
    let mut program = start(exe, args)?;
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        if let Some(status) = program.try_wait()? {
            return Err(io::Error::other(format!("it exited with {status}")));
        }
        if launcher::is_answering_health(http_port) {
            tracing::info!("The new version is running");
            return Ok(());
        }
        thread::sleep(START_CHECK_INTERVAL);
    }
    tracing::warn!("The new version runs but does not answer yet");
    Ok(())
}

fn start(exe: &Path, args: &[OsString]) -> io::Result<Child> {
    Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::{DOS_MAGIC, PE_OFFSET_AT, PE_X64_HEADER, PRODUCT_NAME, ReleaseSource};

    pub const NEWER_VERSION: &str = "999.0.0";
    const PE_OFFSET: u32 = 0x80;

    pub fn windows_program(content: &str) -> Vec<u8> {
        let mut file = DOS_MAGIC.to_vec();
        file.resize(PE_OFFSET_AT, 0);
        file.extend(PE_OFFSET.to_le_bytes());
        file.resize(PE_OFFSET as usize, 0);
        file.extend(PE_X64_HEADER);
        file.extend(PRODUCT_NAME.encode_utf16().flat_map(u16::to_le_bytes));
        file.extend(content.as_bytes());
        file
    }

    pub fn serve_release(version: &str, program: Vec<u8>) -> ReleaseSource {
        ReleaseSource {
            version_url: serve_file(version.as_bytes().to_vec()),
            program_url: serve_file(program),
        }
    }

    pub fn serve_file(file: Vec<u8>) -> String {
        let length = file.len();
        serve_reply("200 OK", length, file)
    }

    pub fn serve_reply(status: &'static str, content_length: usize, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            let head = format!("HTTP/1.1 {status}\r\ncontent-length: {content_length}\r\n\r\n");
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        });
        url
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::test_support::{
        NEWER_VERSION, serve_file, serve_release, serve_reply, windows_program,
    };
    use super::*;

    fn dir_with_running_program() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("bia-manager.exe");
        fs::write(&exe, windows_program("running")).unwrap();
        (dir, exe)
    }

    fn list_files(dir: &TempDir) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_program_and_the_previous_one_is_kept() {
        let (dir, exe) = dir_with_running_program();
        let update =
            install_latest(&exe, &serve_release(NEWER_VERSION, windows_program("next"))).unwrap();
        assert_eq!(update, SoftwareUpdate::Restarting);
        assert_eq!(fs::read(&exe).unwrap(), windows_program("next"));
        assert_eq!(
            fs::read(with_suffix(&exe, PREVIOUS_FILE_SUFFIX)).unwrap(),
            windows_program("running")
        );
        assert_eq!(list_files(&dir), ["bia-manager.exe", "bia-manager.exe.old"]);
    }

    #[test]
    fn the_program_already_running_leaves_the_folder_as_it_is() {
        let (dir, exe) = dir_with_running_program();
        let source = serve_release(NEWER_VERSION, windows_program("running"));
        let error = install_latest(&exe, &source).unwrap_err();
        assert!(matches!(error, UpdateError::NotPublishedYet));
        assert_eq!(list_files(&dir), ["bia-manager.exe"]);
    }

    #[test]
    fn a_version_that_is_not_newer_is_never_installed() {
        for version in [RUNNING_VERSION, "0.0.1"] {
            let (dir, exe) = dir_with_running_program();
            let source = serve_release(version, windows_program("next"));
            let update = install_latest(&exe, &source).unwrap();
            assert_eq!(update, SoftwareUpdate::AlreadyLatest);
            assert_eq!(list_files(&dir), ["bia-manager.exe"]);
        }
    }

    #[test]
    fn only_a_higher_version_number_is_newer() {
        let check = |version: &str| {
            check_latest_version(&serve_release(version, Vec::new())).map(|latest| latest.is_newer)
        };
        assert!(check(&format!("{NEWER_VERSION}\r\n")).unwrap());
        assert!(!check(RUNNING_VERSION).unwrap());
        assert!(!check("0.0.99").unwrap());
        assert!(parse_version("0.10.0") > parse_version("0.9.9"));
    }

    #[test]
    fn a_file_without_a_version_number_is_refused() {
        for file in ["", "1.2", "1.2.3.4", "v1.2.3", "<html>Not found</html>"] {
            let check = check_latest_version(&serve_release(file, Vec::new()));
            assert!(
                matches!(check, Err(UpdateError::UnreadableVersion)),
                "{file}"
            );
        }
    }

    #[test]
    fn a_page_an_error_or_a_cut_download_never_replaces_the_program() {
        let next = windows_program("next");
        let (dir, exe) = dir_with_running_program();
        let install = |program_url: String| {
            let version_url = serve_file(NEWER_VERSION.as_bytes().to_vec());
            let source = ReleaseSource {
                version_url,
                program_url,
            };
            install_latest(&exe, &source).unwrap_err()
        };
        assert!(matches!(
            install(serve_file(b"<html>Not the program</html>".to_vec())),
            UpdateError::NotTheProgram
        ));
        assert!(matches!(
            install(serve_reply("404 Not Found", 0, Vec::new())),
            UpdateError::Download(_)
        ));
        assert!(matches!(
            install(serve_reply("200 OK", next.len() + 1, next)),
            UpdateError::Download(_)
        ));
        assert_eq!(fs::read(&exe).unwrap(), windows_program("running"));
        assert_eq!(list_files(&dir), ["bia-manager.exe"]);
    }

    #[test]
    fn only_an_x64_windows_program_with_the_product_name_is_this_app() {
        let program = windows_program("");
        let mut arm64 = program.clone();
        arm64[0x84..0x86].copy_from_slice(&[0x64, 0xaa]);
        let unnamed = program[..0x86].to_vec();
        let mut far_header = program.clone();
        far_header[PE_OFFSET_AT..PE_OFFSET_AT + 4].copy_from_slice(&[0xff; 4]);
        assert_eq!(
            [
                program,
                arm64,
                unnamed,
                far_header,
                b"MZ".to_vec(),
                Vec::new()
            ]
            .map(|file| is_this_app_for_windows(&file)),
            [true, false, false, false, false, false]
        );
    }

    #[test]
    fn a_restart_keeps_the_arguments_and_opens_no_second_window() {
        let restart = |args: &[&str]| restart_args(args.iter().map(OsString::from));
        assert_eq!(restart(&[]), ["--no-browser"]);
        assert_eq!(
            restart(&["--no-browser", "--http-port", "9000"]),
            ["--no-browser", "--http-port", "9000"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_new_version_that_stops_at_once_gives_way_to_the_previous_one() {
        let dir = tempfile::tempdir().unwrap();
        let (exe, started) = (dir.path().join("bia-manager"), dir.path().join("started"));
        let previous = format!("#!/bin/sh\necho \"$1\" > '{}'\n", started.display());
        write_to_disk(&exe, previous.as_bytes()).unwrap();
        replace_program(&exe, b"#!/bin/sh\nexit 1\n").unwrap();

        start_or_roll_back(&exe, &[OsString::from("--no-browser")], 1).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while fs::read_to_string(&started).unwrap_or_default().is_empty()
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read_to_string(&started).unwrap(), "--no-browser\n");
        assert_eq!(fs::read(&exe).unwrap(), previous.as_bytes());
        assert!(is_rolled_back(&exe));
    }

    #[test]
    fn the_next_update_forgets_the_version_that_did_not_run() {
        let (dir, exe) = dir_with_running_program();
        fs::write(with_suffix(&exe, FAILED_FILE_SUFFIX), "failed").unwrap();
        install_latest(&exe, &serve_release(NEWER_VERSION, windows_program("next"))).unwrap();
        assert!(!is_rolled_back(&exe));
        assert_eq!(list_files(&dir), ["bia-manager.exe", "bia-manager.exe.old"]);
    }
}
