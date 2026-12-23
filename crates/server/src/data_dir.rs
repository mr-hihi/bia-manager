use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, PoisonError, RwLock};

use rusqlite::Connection;
use tokio::sync::Mutex;

use crate::app::{AppState, DB_FILE_NAME};
use crate::backup::{BACKUP_DIR_NAME, copy_database};
use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use crate::seed::SHOP_CONFIG_FILE;
use crate::store::audit::{self, AuditEntry};
use crate::{clock, db, tls};

const CHOICE_FILE: &str = "BiaManager-data-dir.txt";
const BYTE_ORDER_MARK: char = '\u{feff}';
const MOVED_DATABASE_PREFIX: &str = "truoc-khi-chuyen-";
const NOT_A_FULL_PATH: &str =
    "Hãy nhập đường dẫn đầy đủ của thư mục trên máy tính, ví dụ D:\\BiaManager";
const ON_THE_NETWORK: &str =
    "Không lưu dữ liệu trên ổ mạng được, hãy chọn thư mục trên ổ đĩa gắn vào máy tính này";
const WHOLE_DISK: &str = "Hãy chọn một thư mục trong ổ đĩa, ví dụ D:\\BiaManager, không chọn cả ổ";
const INSIDE_THE_CURRENT_ONE: &str = "Hãy chọn thư mục nằm ngoài thư mục dữ liệu hiện tại";
const HAS_DATA_ALREADY: &str = "Thư mục này đã có dữ liệu của chương trình. Hãy chọn thư mục khác, hoặc dùng Nhập dữ liệu từ file để lấy dữ liệu trong đó";
const HAS_OTHER_FILES: &str = "Thư mục này đang có tệp khác. Hãy nhập một thư mục mới hoặc đang trống, ví dụ D:\\BiaManager\\DuLieu";
const CANNOT_WRITE: &str = "Không chép được dữ liệu sang thư mục này: kiểm tra ổ đĩa, quyền ghi và dung lượng trống. Dữ liệu vẫn ở thư mục cũ";

#[derive(Clone)]
pub struct LiveDataDir {
    dir: Arc<RwLock<Arc<Path>>>,
    move_lock: Arc<Mutex<()>>,
}

impl LiveDataDir {
    pub fn new(dir: PathBuf) -> LiveDataDir {
        LiveDataDir {
            dir: Arc::new(RwLock::new(Arc::from(dir))),
            move_lock: Arc::default(),
        }
    }

    pub fn current(&self) -> Arc<Path> {
        Arc::clone(&self.dir.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn replace(&self, dir: &Path) {
        *self.dir.write().unwrap_or_else(PoisonError::into_inner) = Arc::from(dir);
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "Không tìm thấy dữ liệu của quán trong thư mục {}.\n\nHãy cắm hoặc bật ổ đĩa chứa thư mục này rồi mở lại chương trình. Nếu ổ đĩa hỏng, xóa tệp {}, mở lại chương trình rồi nhập dữ liệu từ một bản sao lưu.",
    data_dir.display(),
    choice_file.display()
)]
pub struct ChosenDirMissing {
    data_dir: PathBuf,
    choice_file: PathBuf,
}

// Beside the per-user folder, not in it: deleting the old data there must not lose the choice.
fn choice_file(per_user_dir: &Path) -> PathBuf {
    per_user_dir.with_file_name(CHOICE_FILE)
}

pub fn find_choice(per_user_dir: &Path) -> io::Result<Option<PathBuf>> {
    match fs::read_to_string(choice_file(per_user_dir)) {
        Ok(text) => Ok(Some(PathBuf::from(
            text.trim_start_matches(BYTE_ORDER_MARK).trim(),
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn save_choice(per_user_dir: &Path, data_dir: &Path) -> anyhow::Result<()> {
    tls::write_private_file(
        &choice_file(per_user_dir),
        data_dir.as_os_str().as_encoded_bytes(),
    )
}

/// Refuses a chosen folder without data, such as one on an unplugged disk: starting there would
/// open an empty club beside the real one.
pub fn check_chosen(cfg: &Config) -> Result<(), ChosenDirMissing> {
    let Some(per_user_dir) = &cfg.per_user_dir else {
        return Ok(());
    };
    if cfg.data_dir == *per_user_dir || cfg.data_dir.join(DB_FILE_NAME).is_file() {
        return Ok(());
    }
    Err(ChosenDirMissing {
        data_dir: cfg.data_dir.clone(),
        choice_file: choice_file(per_user_dir),
    })
}

pub fn parse_target(typed: &str) -> ApiResult<PathBuf> {
    // "Copy as path" in the Windows file explorer puts the path in quotes.
    let typed = typed.trim().trim_matches('"').trim();
    // Windows takes either slash, so `\/nas\club` names a share as well.
    let leading_slashes = typed
        .chars()
        .take_while(|letter| matches!(letter, '\\' | '/'))
        .count();
    if leading_slashes > 1 {
        return Err(ApiError::invalid_input(ON_THE_NETWORK));
    }
    let target = PathBuf::from(typed);
    let has_parent_step = target
        .components()
        .any(|component| component == Component::ParentDir);
    if !target.is_absolute() || has_parent_step {
        return Err(ApiError::invalid_input(NOT_A_FULL_PATH));
    }
    if target.parent().is_none() {
        return Err(ApiError::invalid_input(WHOLE_DISK));
    }
    Ok(target)
}

/// Copies the data to `target` and goes on there without a restart; the old folder keeps its copy.
pub async fn move_data(
    state: &AppState,
    target: PathBuf,
    per_user_dir: PathBuf,
    entry: AuditEntry,
) -> ApiResult<()> {
    let live = state.data_dir.clone();
    let move_lock = Arc::clone(&live.move_lock);
    let _only_move = move_lock.lock().await;
    let (from, to, own_dir) = (live.current(), target.clone(), per_user_dir.clone());
    let added = tokio::task::spawn_blocking(move || {
        check_target(&from, &to)?;
        let mut added = AddedPaths::default();
        if !is_same_dir(&to, &own_dir) {
            added.create_private_dir(&to)?;
        }
        match copy_side_files(&from, &to, &mut added) {
            Ok(()) => Ok(added),
            Err(error) => {
                added.remove();
                Err(describe_copy_error(&to, &error))
            }
        }
    })
    .await
    .map_err(ApiError::internal)??;
    state
        .db
        .call(move |conn| {
            switch_database(conn, &live, &target, &per_user_dir, &entry)
                .inspect_err(|_| added.remove())
        })
        .await
}

/// What a move added to the new folder, so a failed one leaves no backup or key behind.
#[derive(Default)]
struct AddedPaths(Vec<PathBuf>);

impl AddedPaths {
    /// Makes the folder anew, so nobody else can own it, open it or have put a link in its place.
    fn create_private_dir(&mut self, dir: &Path) -> ApiResult<()> {
        if let Err(error) = fs::remove_dir(dir) {
            match error.kind() {
                io::ErrorKind::NotFound => {}
                io::ErrorKind::DirectoryNotEmpty => {
                    return Err(ApiError::invalid_input(HAS_OTHER_FILES));
                }
                _ => return Err(describe_copy_error(dir, &error)),
            }
        }
        dir.parent()
            .map_or(Ok(()), |parent| self.create_dir(parent))
            .and_then(|()| fs::create_dir(dir))
            .map_err(|error| {
                self.remove();
                describe_copy_error(dir, &error)
            })?;
        self.0.push(dir.to_owned());
        tls::restrict_dir_to_owner(dir);
        Ok(())
    }

    fn create_dir(&mut self, dir: &Path) -> io::Result<()> {
        let missing: Vec<PathBuf> = dir
            .ancestors()
            .take_while(|ancestor| !ancestor.exists())
            .map(Path::to_owned)
            .collect();
        self.0.extend(missing.into_iter().rev());
        fs::create_dir_all(dir)
    }

    fn copy_file(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        if !to.exists() {
            self.0.push(to.to_owned());
        }
        fs::copy(from, to).map(drop)
    }

    fn remove(&self) {
        for path in self.0.iter().rev() {
            let removed = if path.is_dir() {
                fs::remove_dir(path)
            } else {
                fs::remove_file(path)
            };
            if let Err(error) = removed
                && error.kind() != io::ErrorKind::NotFound
            {
                tracing::warn!("Cannot remove {}: {error}", path.display());
            }
        }
    }
}

fn check_target(current: &Path, target: &Path) -> ApiResult<()> {
    let current = fs::canonicalize(current).map_err(ApiError::internal)?;
    let resolved = resolve_existing_part(target);
    if is_on_network(&resolved) {
        return Err(ApiError::invalid_input(ON_THE_NETWORK));
    }
    if resolved.starts_with(&current) {
        return Err(ApiError::invalid_input(INSIDE_THE_CURRENT_ONE));
    }
    if target.join(DB_FILE_NAME).exists() {
        return Err(ApiError::invalid_input(HAS_DATA_ALREADY));
    }
    Ok(())
}

fn is_same_dir(left: &Path, right: &Path) -> bool {
    resolve_existing_part(left) == resolve_existing_part(right)
}

fn resolve_existing_part(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|ancestor| {
            let resolved = fs::canonicalize(ancestor).ok()?;
            let missing = path.strip_prefix(ancestor).ok()?;
            Some(resolved.join(missing))
        })
        .unwrap_or_else(|| path.to_owned())
}

/// Windows resolves a drive letter given to a network share to the share itself.
fn is_on_network(resolved: &Path) -> bool {
    matches!(
        resolved.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

fn copy_side_files(from: &Path, to: &Path, added: &mut AddedPaths) -> io::Result<()> {
    added.create_dir(to)?;
    let shop_config = from.join(SHOP_CONFIG_FILE);
    if shop_config.is_file() {
        added.copy_file(&shop_config, &to.join(SHOP_CONFIG_FILE))?;
    }
    for name in [tls::TLS_DIR_NAME, BACKUP_DIR_NAME] {
        copy_files(&from.join(name), &to.join(name), added)?;
    }
    Ok(())
}

fn copy_files(from: &Path, to: &Path, added: &mut AddedPaths) -> io::Result<()> {
    let entries = match fs::read_dir(from) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    added.create_dir(to)?;
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            added.copy_file(&entry.path(), &to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

// Runs under the database lock, so no write can land in the old file after it was copied.
fn switch_database(
    conn: &mut Connection,
    live: &LiveDataDir,
    target: &Path,
    per_user_dir: &Path,
    entry: &AuditEntry,
) -> ApiResult<()> {
    let old_dir = live.current();
    let new_database = target.join(DB_FILE_NAME);
    let moved = open_copy(conn, &new_database, entry)
        .and_then(|moved| save_choice(per_user_dir, target).map(|()| moved))
        .map_err(|error| {
            // Left behind, it would make the next try look like a folder that already has data.
            if let Err(leftover) = fs::remove_file(&new_database)
                && leftover.kind() != io::ErrorKind::NotFound
            {
                tracing::warn!("Cannot remove the unfinished copy: {leftover}");
            }
            describe_copy_error(target, &error)
        })?;
    let old = std::mem::replace(conn, moved);
    live.replace(target);
    tracing::info!("Moved the data to {}", target.display());
    if let Err(error) = set_aside(old, &old_dir) {
        tracing::warn!("The old database stays in {}: {error:#}", old_dir.display());
    }
    Ok(())
}

fn open_copy(conn: &Connection, path: &Path, entry: &AuditEntry) -> anyhow::Result<Connection> {
    copy_database(conn, path)?;
    // SQLite does not flush the file that `VACUUM INTO` writes.
    OpenOptions::new().write(true).open(path)?.sync_all()?;
    let mut copy = db::open_live(path)?;
    let tx = copy.transaction()?;
    audit::record(&tx, entry)?;
    tx.commit()?;
    Ok(copy)
}

// Under another name the program can never open the outdated data, and a later move back is allowed.
fn set_aside(old: Connection, old_dir: &Path) -> anyhow::Result<()> {
    old.close().map_err(|(_, error)| error)?;
    let backup_dir = old_dir.join(BACKUP_DIR_NAME);
    fs::create_dir_all(&backup_dir)?;
    let kept = backup_dir.join(format!("{MOVED_DATABASE_PREFIX}{}.db", clock::now().0));
    fs::rename(old_dir.join(DB_FILE_NAME), &kept)?;
    tracing::info!("Kept the data before the move in {}", kept.display());
    Ok(())
}

fn describe_copy_error(target: &Path, error: &dyn std::fmt::Display) -> ApiError {
    tracing::error!("Cannot move the data to {}: {error:#}", target.display());
    ApiError::invalid_input(CANNOT_WRITE)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::config::LanMode;

    fn config_with(per_user_dir: Option<PathBuf>, data_dir: PathBuf) -> Config {
        Config {
            data_dir,
            per_user_dir,
            http_port: 8686,
            https_port: 8687,
            lan_mode: LanMode::Http,
            open_browser: false,
        }
    }

    fn root_with_per_user_dir() -> (TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let per_user_dir = root.path().join("BiaManager");
        (root, per_user_dir)
    }

    #[test]
    fn no_choice_is_found_until_one_is_saved() {
        let (_root, per_user_dir) = root_with_per_user_dir();
        let before = find_choice(&per_user_dir).unwrap();
        save_choice(&per_user_dir, Path::new("/ổ đĩa/Quán bi-a")).unwrap();
        assert_eq!(before, None);
        assert_eq!(
            find_choice(&per_user_dir).unwrap(),
            Some(PathBuf::from("/ổ đĩa/Quán bi-a"))
        );
    }

    #[test]
    fn a_choice_edited_in_notepad_is_read_without_its_mark_and_line_end() {
        let (_root, per_user_dir) = root_with_per_user_dir();
        fs::write(choice_file(&per_user_dir), "\u{feff}/disk-d/club\r\n").unwrap();
        assert_eq!(
            find_choice(&per_user_dir).unwrap(),
            Some(PathBuf::from("/disk-d/club"))
        );
    }

    #[test]
    fn a_choice_outlives_the_per_user_folder() {
        let (_root, per_user_dir) = root_with_per_user_dir();
        fs::create_dir(&per_user_dir).unwrap();
        save_choice(&per_user_dir, Path::new("/disk-d/club")).unwrap();
        fs::remove_dir_all(&per_user_dir).unwrap();
        assert!(find_choice(&per_user_dir).unwrap().is_some());
    }

    #[test]
    fn only_a_chosen_folder_without_data_stops_the_start() {
        let (root, per_user_dir) = root_with_per_user_dir();
        let (gone, kept) = (root.path().join("gone"), root.path().join("kept"));
        fs::create_dir(&kept).unwrap();
        fs::write(kept.join(DB_FILE_NAME), "").unwrap();
        let is_allowed = |per_user_dir: Option<&PathBuf>, data_dir: &PathBuf| {
            check_chosen(&config_with(per_user_dir.cloned(), data_dir.clone())).is_ok()
        };
        assert!(is_allowed(Some(&per_user_dir), &per_user_dir));
        assert!(is_allowed(Some(&per_user_dir), &kept));
        assert!(is_allowed(None, &gone));
        assert!(!is_allowed(Some(&per_user_dir), &gone));
        assert!(!gone.exists());
    }

    #[test]
    fn the_start_error_names_the_missing_folder_and_the_file_to_delete() {
        let (root, per_user_dir) = root_with_per_user_dir();
        let gone = root.path().join("gone");
        let message = check_chosen(&config_with(Some(per_user_dir), gone.clone()))
            .unwrap_err()
            .to_string();
        assert!(message.contains(&gone.display().to_string()));
        assert!(message.contains(CHOICE_FILE));
    }

    #[cfg(unix)]
    #[test]
    fn a_full_path_is_taken_without_blanks_or_quotes_around_it() {
        for typed in ["/disk-d/club", "  /disk-d/club ", "\"/disk-d/club\""] {
            assert_eq!(parse_target(typed), Ok(PathBuf::from("/disk-d/club")));
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_full_path_is_taken_without_blanks_or_quotes_around_it() {
        for typed in [r"D:\BiaManager", r#" "D:\BiaManager" "#] {
            assert_eq!(parse_target(typed), Ok(PathBuf::from(r"D:\BiaManager")));
        }
        assert_eq!(parse_target(r"D:\").unwrap_err().message, WHOLE_DISK);
        assert_eq!(
            parse_target(r"D:BiaManager").unwrap_err().message,
            NOT_A_FULL_PATH
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_share_behind_a_drive_letter_is_on_the_network_and_a_disk_is_not() {
        assert!(is_on_network(Path::new(r"\\?\UNC\nas\club\BiaManager")));
        assert!(!is_on_network(Path::new(r"\\?\D:\BiaManager")));
    }

    #[test]
    fn a_path_that_names_no_folder_of_this_pc_is_refused() {
        let message_for = |typed| parse_target(typed).unwrap_err().message;
        assert_eq!(message_for(""), NOT_A_FULL_PATH);
        assert_eq!(message_for("BiaManager"), NOT_A_FULL_PATH);
        assert_eq!(message_for("/disk-d/../club"), NOT_A_FULL_PATH);
        assert_eq!(message_for(r"\\nas\club"), ON_THE_NETWORK);
        assert_eq!(message_for("//nas/club"), ON_THE_NETWORK);
        assert_eq!(message_for(r"\/nas\club"), ON_THE_NETWORK);
        assert_eq!(message_for(r"/\nas\club"), ON_THE_NETWORK);
        assert_eq!(message_for(r"\\?\UNC\nas\club"), ON_THE_NETWORK);
        #[cfg(unix)]
        assert_eq!(message_for("/"), WHOLE_DISK);
    }

    #[test]
    fn every_holder_of_the_live_folder_sees_the_new_one() {
        let live = LiveDataDir::new(PathBuf::from("/old"));
        let shared = live.clone();
        live.replace(Path::new("/new"));
        assert_eq!(&*shared.current(), Path::new("/new"));
    }
}
