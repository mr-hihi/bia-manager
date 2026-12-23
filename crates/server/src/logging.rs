use std::fs;
use std::io;
use std::path::Path;

use anyhow::Context;
use chrono::{Days, NaiveDate};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const LOG_FILE_PREFIX: &str = "bia-manager";
const LOG_FILE_SUFFIX: &str = "log";
const LOG_DATE_FORMAT: &str = "%Y-%m-%d";
const DEFAULT_LOG_FILTER: &str = "info";

pub fn init(log_dir: &Path) -> anyhow::Result<WorkerGuard> {
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .filename_suffix(LOG_FILE_SUFFIX)
        .build(log_dir)
        .with_context(|| format!("Cannot open the log folder {}", log_dir.display()))?;
    let (file_writer, guard) = tracing_appender::non_blocking(appender);
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(file_writer),
        )
        .try_init()
        .context("Cannot start logging")?;
    Ok(guard)
}

pub fn parse_log_date(file_name: &str) -> Option<NaiveDate> {
    let date_text = file_name
        .strip_prefix(LOG_FILE_PREFIX)?
        .strip_prefix('.')?
        .strip_suffix(LOG_FILE_SUFFIX)?
        .strip_suffix('.')?;
    NaiveDate::parse_from_str(date_text, LOG_DATE_FORMAT).ok()
}

pub fn prune_logs(log_dir: &Path, today: NaiveDate, keep_days: u32) -> io::Result<usize> {
    let Some(oldest_kept) = today.checked_sub_days(Days::new(u64::from(keep_days))) else {
        return Ok(0);
    };
    let mut removed = 0;
    for entry in fs::read_dir(log_dir)? {
        let entry = entry?;
        let date = entry.file_name().to_str().and_then(parse_log_date);
        if date.is_some_and(|date| date < oldest_kept) {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn names_left_after_pruning(names: &[&str]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        for name in names {
            fs::write(dir.path().join(name), name.as_bytes()).unwrap();
        }
        prune_logs(dir.path(), date(2026, 12, 19), 14).unwrap();
        let mut left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        left
    }

    #[test]
    fn only_a_daily_log_file_name_gives_a_date() {
        assert_eq!(
            [
                "bia-manager.2026-12-19.log",
                "bia-manager.2026-13-19.log",
                "bia-manager.log",
                "bia.db",
            ]
            .map(parse_log_date),
            [Some(date(2026, 12, 19)), None, None, None]
        );
    }

    #[test]
    fn logs_older_than_the_kept_days_are_removed_and_other_files_stay() {
        assert_eq!(
            names_left_after_pruning(&[
                "bia-manager.2026-12-04.log",
                "bia-manager.2026-12-05.log",
                "bia-manager.2026-12-19.log",
                "notes.txt",
            ]),
            [
                "bia-manager.2026-12-05.log",
                "bia-manager.2026-12-19.log",
                "notes.txt"
            ]
        );
    }
}
