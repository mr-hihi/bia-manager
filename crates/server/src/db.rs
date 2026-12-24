use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, bail};
use bia_core::text;
use rusqlite::Connection;
use rusqlite::config::DbConfig;
use rusqlite::functions::FunctionFlags;

use crate::error::{ApiError, ApiResult};

const MIGRATIONS: [&str; 14] = [
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_print.sql"),
    include_str!("../migrations/0003_customer_birth_date.sql"),
    include_str!("../migrations/0004_shifts.sql"),
    include_str!("../migrations/0005_maintenance.sql"),
    include_str!("../migrations/0006_tax.sql"),
    include_str!("../migrations/0007_booking.sql"),
    include_str!("../migrations/0008_inventory.sql"),
    include_str!("../migrations/0009_late_bills.sql"),
    include_str!("../migrations/0010_attendance.sql"),
    include_str!("../migrations/0011_payroll.sql"),
    include_str!("../migrations/0012_product_photos.sql"),
    include_str!("../migrations/0013_staff_attendance.sql"),
    include_str!("../migrations/0014_transfer_accounts.sql"),
];
const BUSY_TIMEOUT: Duration = Duration::from_millis(5_000);

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Db> {
        Ok(Db {
            conn: Arc::new(Mutex::new(open_live(path)?)),
        })
    }

    pub async fn call<T, F>(&self, f: F) -> ApiResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().unwrap_or_else(PoisonError::into_inner);
            f(&mut conn)
        })
        .await
        .map_err(ApiError::internal)?
    }
}

pub(crate) fn open_live(path: &Path) -> anyhow::Result<Connection> {
    let mut conn = Connection::open(path)
        .with_context(|| format!("Cannot open the database {}", path.display()))?;
    apply_pragmas(&conn)?;
    forbid_schema_code(&conn)?;
    add_sql_functions(&conn)?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// Brings a database file that is not the live one up to the schema of this program.
pub(crate) fn upgrade_file(path: &Path) -> anyhow::Result<Connection> {
    let mut conn = Connection::open(path)?;
    forbid_schema_code(&conn)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    add_sql_functions(&conn)?;
    migrate(&mut conn)?;
    if read_schema(&conn)? != expected_schema()? {
        bail!("The schema differs from the one this program creates");
    }
    Ok(conn)
}

type SchemaRow = (String, String, String, Option<String>);

fn read_schema(conn: &Connection) -> rusqlite::Result<Vec<SchemaRow>> {
    conn.prepare(
        "SELECT type, name, tbl_name, sql FROM sqlite_schema \
         WHERE name NOT LIKE 'sqlite_stat%' ORDER BY name, type",
    )?
    .query_map([], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?
    .collect()
}

fn expected_schema() -> anyhow::Result<Vec<SchemaRow>> {
    let mut conn = Connection::open_in_memory()?;
    add_sql_functions(&conn)?;
    migrate(&mut conn)?;
    Ok(read_schema(&conn)?)
}

// The program has no triggers or views, so any that a data file brings in must never run.
fn forbid_schema_code(conn: &Connection) -> rusqlite::Result<()> {
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    Ok(())
}

pub(crate) fn is_newer_than_this_program(version: i64) -> bool {
    usize::try_from(version).is_ok_and(|version| version > MIGRATIONS.len())
}

fn apply_pragmas(conn: &Connection) -> anyhow::Result<()> {
    let journal_mode: String =
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    if !journal_mode.eq_ignore_ascii_case("wal") {
        tracing::warn!("SQLite runs in journal mode {journal_mode} instead of WAL");
    }
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(())
}

pub(crate) fn add_sql_functions(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "fold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            Ok(ctx
                .get::<Option<String>>(0)?
                .map(|value| text::fold(&value)))
        },
    )
}

pub(crate) fn migrate(conn: &mut Connection) -> anyhow::Result<()> {
    let applied: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let applied = usize::try_from(applied)
        .with_context(|| format!("The database schema version {applied} is invalid"))?;
    if applied > MIGRATIONS.len() {
        bail!(
            "The database schema version {applied} is newer than this program knows ({})",
            MIGRATIONS.len()
        );
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(applied) {
        let number = i64::try_from(index + 1)?;
        let tx = conn.transaction()?;
        tx.execute_batch(sql)
            .with_context(|| format!("Database migration {number} failed"))?;
        tx.pragma_update(None, "user_version", number)?;
        tx.commit()?;
        tracing::info!("Applied database migration {number}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bia_core::ids::Id;
    use bia_core::print::{BankAccount, BankSettings};
    use tempfile::TempDir;

    use super::*;
    use crate::store::print::find_bank_settings;

    fn temp_db_path() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bia.db");
        (dir, path)
    }

    fn pragma_text(db: &Db, name: &str) -> String {
        let conn = db.conn.lock().unwrap();
        conn.pragma_query_value(None, name, |row| row.get::<_, rusqlite::types::Value>(0))
            .map(|value| match value {
                rusqlite::types::Value::Integer(number) => number.to_string(),
                rusqlite::types::Value::Text(text) => text,
                other => format!("{other:?}"),
            })
            .unwrap()
    }

    fn opened_pragmas(path: &Path) -> [String; 4] {
        let db = Db::open(path).unwrap();
        [
            "user_version",
            "journal_mode",
            "synchronous",
            "foreign_keys",
        ]
        .map(|name| pragma_text(&db, name))
    }

    fn meta_value_after_reopen(path: &Path) -> String {
        let db = Db::open(path).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute("INSERT INTO meta (key, value) VALUES ('probe', 'kept')", [])
            .unwrap();
        drop(db);
        let reopened = Db::open(path).unwrap();
        let conn = reopened.conn.lock().unwrap();
        conn.query_row("SELECT value FROM meta WHERE key = 'probe'", [], |row| {
            row.get(0)
        })
        .unwrap()
    }

    fn meta_value_after_upgrade_from_version_1(path: &Path) -> String {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute("INSERT INTO meta (key, value) VALUES ('probe', 'kept')", [])
            .unwrap();
        drop(conn);
        let upgraded = Db::open(path).unwrap();
        let conn = upgraded.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM print_jobs", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
        conn.query_row("SELECT value FROM meta WHERE key = 'probe'", [], |row| {
            row.get(0)
        })
        .unwrap()
    }

    fn open_error_of_a_newer_database(path: &Path) -> String {
        Connection::open(path)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        Db::open(path).err().unwrap().to_string()
    }

    fn folded_by_sql(path: &Path, text: Option<&str>) -> Option<String> {
        let db = Db::open(path).unwrap();
        let conn = db.conn.lock().unwrap();
        conn.query_row("SELECT fold(?1)", [text], |row| row.get(0))
            .unwrap()
    }

    async fn call_with_a_query(db: &Db) -> ApiResult<i64> {
        db.call(|conn| Ok(conn.query_row("SELECT 40 + 2", [], |row| row.get(0))?))
            .await
    }

    async fn call_with_an_error(db: &Db) -> ApiResult<i64> {
        db.call(|_| Err(ApiError::conflict("probe_failed", "probe")))
            .await
    }

    #[test]
    fn open_migrates_to_the_last_version_with_wal_full_sync_and_foreign_keys() {
        let (_dir, path) = temp_db_path();
        assert_eq!(opened_pragmas(&path), ["14", "wal", "2", "1"]);
    }

    #[test]
    fn reopening_keeps_the_data_and_does_not_run_the_migration_again() {
        let (_dir, path) = temp_db_path();
        assert_eq!(meta_value_after_reopen(&path), "kept");
        assert_eq!(opened_pragmas(&path)[0], "14");
    }

    #[test]
    fn the_fold_function_lowercases_and_strips_accents_and_keeps_null() {
        let (_dir, path) = temp_db_path();
        assert_eq!(
            [
                folded_by_sql(&path, Some(" Cà  PHÊ Đá ")),
                folded_by_sql(&path, None)
            ],
            [Some(String::from("ca phe da")), None]
        );
    }

    #[test]
    fn a_database_from_a_newer_program_is_refused() {
        let (_dir, path) = temp_db_path();
        assert_eq!(
            open_error_of_a_newer_database(&path),
            "The database schema version 99 is newer than this program knows (14)"
        );
    }

    #[test]
    fn a_version_1_database_gains_the_print_tables_and_keeps_its_data() {
        let (_dir, path) = temp_db_path();
        assert_eq!(meta_value_after_upgrade_from_version_1(&path), "kept");
        assert_eq!(opened_pragmas(&path)[0], "14");
    }

    fn club_upgraded_from(version: usize, rows: &str, path: &Path) -> Db {
        let conn = Connection::open(path).unwrap();
        for sql in &MIGRATIONS[..version] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", i64::try_from(version).unwrap())
            .unwrap();
        conn.execute_batch(rows).unwrap();
        drop(conn);
        Db::open(path).unwrap()
    }

    fn club_upgraded_from_version_9(path: &Path) -> Db {
        club_upgraded_from(
            9,
            "INSERT INTO meta (key, value) VALUES ('catalog_version', '7'); \
             INSERT INTO permissions VALUES ('NHANVIEN.LUONG', 'NHANVIEN', 'NHÂN VIÊN', 'Lương', 1); \
             INSERT INTO roles (id, name, is_director, codes) VALUES \
                 ('role-1', 'Giám đốc', 1, '[\"NHANVIEN.LUONG\"]'), \
                 ('role-2', 'Quản lý', 0, '[\"NHANVIEN.LUONG\"]'), \
                 ('role-3', 'Thu Ngân', 0, '[]'), \
                 ('role-4', 'Phục vụ', 0, '[\"BANHANG.XEM\"]');",
            path,
        )
    }

    fn bank_settings_after_upgrade_from_version_13(rows: &str) -> BankSettings {
        let (_dir, path) = temp_db_path();
        let db = club_upgraded_from(13, rows, &path);
        let conn = db.conn.lock().unwrap();
        find_bank_settings(&conn).unwrap()
    }

    #[test]
    fn the_bank_account_of_a_running_club_takes_every_amount_and_its_qr_choice_stays() {
        let kept = |qr_on_receipt: i32| {
            bank_settings_after_upgrade_from_version_13(&format!(
                "INSERT INTO bank_accounts VALUES \
                 (1, '970436', 'Vietcombank', '0011001234567', 'NGUYEN VAN A', {qr_on_receipt});"
            ))
        };
        let upgraded = |qr_on_receipt: bool| BankSettings {
            accounts: vec![BankAccount {
                id: Id::from("bank-1"),
                bank_bin: String::from("970436"),
                bank_name: String::from("Vietcombank"),
                account_no: String::from("0011001234567"),
                account_name: String::from("NGUYEN VAN A"),
                max_amount: None,
            }],
            qr_on_receipt,
        };
        assert_eq!([kept(1), kept(0)], [upgraded(true), upgraded(false)]);
    }

    #[test]
    fn a_running_club_without_a_bank_account_still_has_none_after_the_upgrade() {
        assert_eq!(
            bank_settings_after_upgrade_from_version_13(""),
            BankSettings {
                accounts: Vec::new(),
                qr_on_receipt: false,
            }
        );
    }

    #[test]
    fn a_running_club_gains_the_attendance_permissions_and_its_roles_keep_the_rest() {
        let (_dir, path) = temp_db_path();
        let db = club_upgraded_from_version_9(&path);
        let conn = db.conn.lock().unwrap();
        let texts = |sql: &str| -> Vec<String> {
            conn.prepare(sql)
                .unwrap()
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert_eq!(
            texts("SELECT codes FROM roles ORDER BY id"),
            [
                r#"["NHANVIEN.LUONG","NHANVIEN.CHAMCONG","NHANVIEN.GIOCONG.XEM","NHANVIEN.GIOCONG.SUA"]"#,
                r#"["NHANVIEN.LUONG","NHANVIEN.GIOCONG.XEM","NHANVIEN.GIOCONG.SUA"]"#,
                r#"["NHANVIEN.CHAMCONG"]"#,
                r#"["BANHANG.XEM","NHANVIEN.CHAMCONG"]"#,
            ]
        );
        assert_eq!(
            texts("SELECT code FROM permissions WHERE group_title = 'NHÂN VIÊN' ORDER BY rowid"),
            [
                "NHANVIEN.LUONG",
                "NHANVIEN.CHAMCONG",
                "NHANVIEN.GIOCONG.XEM",
                "NHANVIEN.GIOCONG.SUA"
            ]
        );
        assert_eq!(
            texts("SELECT value FROM meta WHERE key = 'catalog_version'"),
            ["9"]
        );
    }

    #[test]
    fn every_migration_applies_on_a_fresh_connection() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert!(migrate(&mut conn).is_ok());
    }

    #[tokio::test]
    async fn call_returns_the_closure_value_or_its_own_error() {
        let (_dir, path) = temp_db_path();
        let db = Db::open(&path).unwrap();
        assert_eq!(call_with_a_query(&db).await, Ok(42));
        assert_eq!(
            call_with_an_error(&db).await.map_err(|error| error.code),
            Err("probe_failed")
        );
    }
}
