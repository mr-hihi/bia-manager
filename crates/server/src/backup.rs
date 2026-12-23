use std::cmp::Reverse;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use bia_core::system::BackupEntry;
use chrono::NaiveDate;
use rusqlite::Connection;
use tokio::time::{MissedTickBehavior, interval};

use crate::app::{AppState, LOG_DIR_NAME};
use crate::clock::{self, utc_ms_of};
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::logging;

pub const BACKUP_DIR_NAME: &str = "backups";
pub const BACKUPS_KEPT: usize = 14;
pub const LOG_DAYS_KEPT: u32 = 14;
pub const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const STALE_PARTIAL_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const BACKUP_FILE_PREFIX: &str = "bia-";
const BACKUP_FILE_SUFFIX: &str = ".db";
const BACKUP_PARTIAL_SUFFIX: &str = ".tmp";
const BACKUP_DATE_FORMAT: &str = "%Y%m%d";
const BACKUP_DATE_DIGITS: usize = 8;

pub fn backup_file_name(date: NaiveDate) -> String {
    format!(
        "{BACKUP_FILE_PREFIX}{}{BACKUP_FILE_SUFFIX}",
        date.format(BACKUP_DATE_FORMAT)
    )
}

pub fn parse_backup_date(file_name: &str) -> Option<NaiveDate> {
    let digits = file_name
        .strip_prefix(BACKUP_FILE_PREFIX)?
        .strip_suffix(BACKUP_FILE_SUFFIX)?;
    let is_date_text =
        digits.len() == BACKUP_DATE_DIGITS && digits.bytes().all(|byte| byte.is_ascii_digit());
    if !is_date_text {
        return None;
    }
    NaiveDate::parse_from_str(digits, BACKUP_DATE_FORMAT).ok()
}

pub fn list_dated_backups(dir: &Path) -> io::Result<Vec<(NaiveDate, PathBuf)>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry?;
        let date = entry.file_name().to_str().and_then(parse_backup_date);
        if let Some(date) = date {
            backups.push((date, entry.path()));
        }
    }
    backups.sort_by_key(|(date, _)| Reverse(*date));
    Ok(backups)
}

pub fn list_backups(dir: &Path) -> io::Result<Vec<BackupEntry>> {
    list_dated_backups(dir)?
        .into_iter()
        .map(|(_, path)| describe_backup(&path))
        .collect()
}

fn describe_backup(path: &Path) -> io::Result<BackupEntry> {
    let metadata = fs::metadata(path)?;
    Ok(BackupEntry {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size: metadata.len(),
        at: utc_ms_of(metadata.modified()?),
    })
}

pub async fn backup_if_due(db: &Db, dir: &Path, today: NaiveDate) -> ApiResult<Option<PathBuf>> {
    let (dir, target) = (dir.to_owned(), dir.join(backup_file_name(today)));
    db.call(move |conn| {
        if target.exists() {
            return Ok(None);
        }
        fs::create_dir_all(&dir).map_err(ApiError::internal)?;
        copy_database(conn, &target)?;
        Ok(Some(target))
    })
    .await
}

pub(crate) fn copy_database(conn: &Connection, target: &Path) -> ApiResult<()> {
    let mut partial = OsString::from(target);
    partial.push(BACKUP_PARTIAL_SUFFIX);
    let partial = PathBuf::from(partial);
    if let Err(error) = fs::remove_file(&partial)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(ApiError::internal(error));
    }
    let partial_text = partial
        .to_str()
        .ok_or_else(|| ApiError::internal("The backup path is not valid text"))?;
    conn.execute("VACUUM INTO ?1", [partial_text])
        .map_err(ApiError::internal)
        .and_then(|_| fs::rename(&partial, target).map_err(ApiError::internal))
        .inspect_err(|_| {
            let _ = fs::remove_file(&partial);
        })
}

pub fn prune(dir: &Path, keep: usize) -> io::Result<usize> {
    let mut removed = 0;
    for (_, path) in list_dated_backups(dir)?.into_iter().skip(keep) {
        fs::remove_file(path)?;
        removed += 1;
    }
    Ok(removed)
}

fn is_partial_backup_name(file_name: &str) -> bool {
    file_name
        .strip_suffix(BACKUP_PARTIAL_SUFFIX)
        .and_then(parse_backup_date)
        .is_some()
}

pub fn prune_stale_partials(dir: &Path, now: SystemTime) -> io::Result<usize> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut removed = 0;
    for entry in entries {
        let entry = entry?;
        let is_partial = entry
            .file_name()
            .to_str()
            .is_some_and(is_partial_backup_name);
        if !is_partial {
            continue;
        }
        let age = now
            .duration_since(entry.metadata()?.modified()?)
            .unwrap_or_default();
        if age > STALE_PARTIAL_AGE {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub async fn run_daily_maintenance(state: AppState) {
    let mut ticker = interval(MAINTENANCE_INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        run_maintenance(&state).await;
    }
}

pub async fn run_maintenance(state: &AppState) {
    let today = state.catalog.read().await.clock().local_date(clock::now());
    let backup_dir = state.data_dir.current().join(BACKUP_DIR_NAME);
    match backup_if_due(&state.db, &backup_dir, today).await {
        Ok(Some(path)) => tracing::info!("Backed up the database to {}", path.display()),
        Ok(None) => {}
        Err(error) => tracing::error!("Cannot back up the database: {error}"),
    }
    let log_dir = state.cfg.data_dir.join(LOG_DIR_NAME);
    let cleanup =
        tokio::task::spawn_blocking(move || remove_old_files(&backup_dir, &log_dir, today)).await;
    if let Err(error) = cleanup {
        tracing::error!("The clean-up of old backups and logs stopped: {error}");
    }
}

fn remove_old_files(backup_dir: &Path, log_dir: &Path, today: NaiveDate) {
    match prune(backup_dir, BACKUPS_KEPT) {
        Ok(0) => {}
        Ok(removed) => tracing::info!("Removed {removed} old backups"),
        Err(error) => tracing::error!("Cannot remove old backups: {error}"),
    }
    match prune_stale_partials(backup_dir, SystemTime::now()) {
        Ok(0) => {}
        Ok(removed) => tracing::info!("Removed {removed} stale partial backups"),
        Err(error) => tracing::error!("Cannot remove stale partial backups: {error}"),
    }
    match logging::prune_logs(log_dir, today, LOG_DAYS_KEPT) {
        Ok(0) => {}
        Ok(removed) => tracing::info!("Removed {removed} old log files"),
        Err(error) => tracing::error!("Cannot remove old log files: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::app::test_support::open_test_state;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn dir_with_files(names: &[&str]) -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        for name in names {
            fs::write(dir.path().join(name), name.as_bytes()).unwrap();
        }
        dir
    }

    fn listed_names(dir: &Path) -> Vec<String> {
        list_backups(dir)
            .unwrap()
            .into_iter()
            .map(|backup| backup.name)
            .collect()
    }

    #[test]
    fn a_backup_is_named_after_its_day() {
        assert_eq!(backup_file_name(date(2026, 12, 9)), "bia-20261209.db");
    }

    #[test]
    fn only_a_well_formed_backup_name_gives_a_date() {
        assert_eq!(
            [
                "bia-20261219.db",
                "bia-2026121.db",
                "bia-20261340.db",
                "bia-2026121a.db",
                "bia-20261219.db-wal",
                "notes.txt",
            ]
            .map(parse_backup_date),
            [Some(date(2026, 12, 19)), None, None, None, None, None]
        );
    }

    #[test]
    fn backups_list_newest_first_and_skip_other_files() {
        let dir = dir_with_files(&[
            "bia-20261217.db",
            "bia-20261219.db",
            "bia-20261218.db",
            "notes.txt",
            "bia-2026.db",
        ]);
        assert_eq!(
            listed_names(dir.path()),
            ["bia-20261219.db", "bia-20261218.db", "bia-20261217.db"]
        );
    }

    #[test]
    fn a_listed_backup_reports_its_size() {
        let dir = dir_with_files(&["bia-20261219.db"]);
        assert_eq!(
            list_backups(dir.path())
                .unwrap()
                .into_iter()
                .map(|backup| backup.size)
                .collect::<Vec<_>>(),
            [15]
        );
    }

    #[test]
    fn a_missing_folder_has_no_backups() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(listed_names(&dir.path().join("none")), Vec::<String>::new());
    }

    async fn open_db_with_a_probe_row(dir: &Path) -> Db {
        let db = Db::open(&dir.join("bia.db")).unwrap();
        db.call(|conn| {
            conn.execute("INSERT INTO meta (key, value) VALUES ('probe', 'kept')", [])?;
            Ok(())
        })
        .await
        .unwrap();
        db
    }

    fn probe_value_in(path: &Path) -> String {
        Connection::open(path)
            .unwrap()
            .query_row("SELECT value FROM meta WHERE key = 'probe'", [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    #[tokio::test]
    async fn a_due_backup_is_a_copy_of_the_database_that_opens_with_its_data() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db_with_a_probe_row(dir.path()).await;
        let backup_dir = dir.path().join(BACKUP_DIR_NAME);
        let path = backup_if_due(&db, &backup_dir, date(2026, 12, 19))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (path.clone(), probe_value_in(&path)),
            (backup_dir.join("bia-20261219.db"), String::from("kept"))
        );
    }

    #[tokio::test]
    async fn a_day_with_a_backup_is_skipped_and_the_next_day_gets_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db_with_a_probe_row(dir.path()).await;
        let backup_dir = dir.path().join(BACKUP_DIR_NAME);
        let mut were_written = Vec::new();
        for day in [19, 19, 20] {
            were_written.push(
                backup_if_due(&db, &backup_dir, date(2026, 12, day))
                    .await
                    .unwrap()
                    .is_some(),
            );
        }
        assert_eq!(
            (were_written, listed_names(&backup_dir)),
            (
                vec![true, false, true],
                vec![
                    String::from("bia-20261220.db"),
                    String::from("bia-20261219.db")
                ]
            )
        );
    }

    #[tokio::test]
    async fn a_partial_file_left_by_a_crash_does_not_block_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db_with_a_probe_row(dir.path()).await;
        let backup_dir = dir.path().join(BACKUP_DIR_NAME);
        fs::create_dir_all(&backup_dir).unwrap();
        fs::write(backup_dir.join("bia-20261219.db.tmp"), "partial").unwrap();
        let path = backup_if_due(&db, &backup_dir, date(2026, 12, 19))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(probe_value_in(&path), "kept");
    }

    #[test]
    fn sixteen_backups_keep_the_fourteen_newest() {
        let names: Vec<String> = (1..=16)
            .map(|day| format!("bia-202612{day:02}.db"))
            .collect();
        let dir = dir_with_files(&names.iter().map(String::as_str).collect::<Vec<_>>());
        fs::write(dir.path().join("notes.txt"), "kept").unwrap();
        let removed = prune(dir.path(), BACKUPS_KEPT).unwrap();
        let mut kept = listed_names(dir.path());
        kept.reverse();
        assert_eq!(
            (removed, kept, dir.path().join("notes.txt").exists()),
            (2, names[2..].to_vec(), true)
        );
    }

    fn age_file(dir: &Path, name: &str, now: SystemTime, age: Duration) {
        fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap()
            .set_modified(now - age)
            .unwrap();
    }

    fn file_names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_partial_backup_older_than_a_day_is_removed_and_every_other_file_stays() {
        let dir = dir_with_files(&[
            "bia-20261001.db.tmp",
            "bia-20261219.db.tmp",
            "bia-20261001.db",
            "bia-2026.db.tmp",
            "notes.tmp",
        ]);
        let now = SystemTime::now();
        let day = Duration::from_secs(24 * 60 * 60);
        for (name, age) in [
            ("bia-20261001.db.tmp", day * 2),
            ("bia-20261219.db.tmp", Duration::from_secs(60 * 60)),
            ("bia-20261001.db", day * 30),
            ("bia-2026.db.tmp", day * 30),
            ("notes.tmp", day * 30),
        ] {
            age_file(dir.path(), name, now, age);
        }
        let removed = prune_stale_partials(dir.path(), now).unwrap();
        assert_eq!(
            (removed, file_names_in(dir.path())),
            (
                1,
                vec![
                    String::from("bia-2026.db.tmp"),
                    String::from("bia-20261001.db"),
                    String::from("bia-20261219.db.tmp"),
                    String::from("notes.tmp"),
                ]
            )
        );
    }

    #[test]
    fn a_missing_folder_has_no_partial_backups_to_remove() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            prune_stale_partials(&dir.path().join("none"), SystemTime::now()).unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn maintenance_backs_up_today_and_drops_logs_past_their_days() {
        let (dir, state) = open_test_state().await;
        let log_dir = dir.path().join(LOG_DIR_NAME);
        fs::create_dir_all(&log_dir).unwrap();
        fs::write(log_dir.join("bia-manager.2020-01-01.log"), "old").unwrap();
        run_maintenance(&state).await;
        let backups = listed_names(&dir.path().join(BACKUP_DIR_NAME));
        assert_eq!(
            (
                backups.len(),
                backups
                    .first()
                    .and_then(|name| parse_backup_date(name))
                    .is_some(),
                log_dir.join("bia-manager.2020-01-01.log").exists(),
            ),
            (1, true, false)
        );
    }
}
