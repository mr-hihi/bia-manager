use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use bia_core::catalog::Catalog;
use bia_core::ids::Id;
use bia_core::state::{HOT_WINDOW_HOURS, SalesState};
use bia_core::sync::{ServerEvent, event_kinds};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::app::AppState;
use crate::backup::{BACKUP_DIR_NAME, copy_database};
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::catalog::{self, meta_keys};
use crate::store::{ops, sales, to_json_column};
use crate::{clock, db};

const EXPORT_FILE: &str = "export.db.tmp";
const IMPORT_FILE: &str = "import.db.tmp";
const SAFETY_COPY_PREFIX: &str = "truoc-khi-nhap-";
const WHOLE_DATABASE: i32 = -1;
const NOT_A_DATA_FILE: &str =
    "File này không phải file dữ liệu xuất từ chương trình, dữ liệu hiện tại vẫn giữ nguyên";
const NO_DIRECTOR: &str = "File không có tài khoản giám đốc nào đang hoạt động nên không nhập được, dữ liệu hiện tại vẫn giữ nguyên";
const FROM_NEWER_PROGRAM: &str =
    "File được xuất từ bản phần mềm mới hơn: cập nhật phần mềm trên máy này rồi nhập lại";

pub struct Importer {
    pub id: Id,
    pub name: String,
    pub source: String,
}

struct Loaded {
    catalog: Catalog,
    sales: SalesState,
    seq: i64,
}

pub fn find_data_id(conn: &Connection) -> ApiResult<String> {
    catalog::find_meta(conn, meta_keys::DATA_ID)?.map_or_else(
        || Ok(String::new()),
        |json| serde_json::from_str(&json).map_err(ApiError::internal),
    )
}

pub async fn export(state: &AppState) -> ApiResult<Vec<u8>> {
    let path = state.cfg.data_dir.join(EXPORT_FILE);
    state
        .db
        .call(move |conn| {
            remove_if_present(&path)?;
            copy_database(conn, &path)?;
            let bytes = fs::read(&path).map_err(ApiError::internal);
            remove_if_present(&path)?;
            bytes
        })
        .await
}

/// Replaces every record with those of the file, after keeping a copy of the current database.
pub async fn import(state: &AppState, file: Vec<u8>, importer: Importer) -> ApiResult<()> {
    let data_dir = state.cfg.data_dir.clone();
    let mut sales = state.sales.lock().await;
    let loaded = state
        .db
        .call(move |conn| {
            let path = data_dir.join(IMPORT_FILE);
            fs::write(&path, &file).map_err(ApiError::internal)?;
            let result = replace_database(conn, &path, &data_dir.join(BACKUP_DIR_NAME), &importer);
            remove_if_present(&path)?;
            result
        })
        .await?;
    let catalog_version = loaded.catalog.version;
    *sales = loaded.sales;
    *state.catalog.write().await = loaded.catalog;
    drop(sales);
    state.events.publish(ServerEvent {
        seq: loaded.seq,
        catalog_version,
        kind: String::from(event_kinds::CATALOG),
    });
    Ok(())
}

fn replace_database(
    conn: &mut Connection,
    file: &Path,
    backup_dir: &Path,
    importer: &Importer,
) -> ApiResult<Loaded> {
    check_data_file(file)?;
    let imported = db::upgrade_file(file).map_err(|error| {
        tracing::warn!("The imported data file cannot be upgraded: {error:#}");
        ApiError::invalid_input(NOT_A_DATA_FILE)
    })?;
    prepare_imported(&imported, conn, importer)?;
    let loaded = load(&imported).map_err(|error| {
        tracing::warn!("The imported data file cannot be read: {error}");
        ApiError::invalid_input(NOT_A_DATA_FILE)
    })?;
    fs::create_dir_all(backup_dir).map_err(ApiError::internal)?;
    let safety_copy = backup_dir.join(format!("{SAFETY_COPY_PREFIX}{}.db", clock::now().0));
    copy_database(conn, &safety_copy)?;
    tracing::info!(
        "Kept the data before the import in {}",
        safety_copy.display()
    );
    let restore = Backup::new(&imported, conn)?;
    match restore.step(WHOLE_DATABASE)? {
        StepResult::Done => Ok(loaded),
        other => Err(ApiError::internal(format!(
            "The import stopped before the end: {other:?}"
        ))),
    }
}

fn check_data_file(file: &Path) -> ApiResult<()> {
    let version = read_schema_version(file).map_err(|error| {
        tracing::warn!("The imported file is not a data file: {error}");
        ApiError::invalid_input(NOT_A_DATA_FILE)
    })?;
    match version {
        Some(version) if db::is_newer_than_this_program(version) => {
            Err(ApiError::invalid_input(FROM_NEWER_PROGRAM))
        }
        Some(_) => Ok(()),
        None => Err(ApiError::invalid_input(NOT_A_DATA_FILE)),
    }
}

/// `None` for a sound SQLite file that this program did not write.
fn read_schema_version(file: &Path) -> rusqlite::Result<Option<i64>> {
    let conn = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let is_sound: bool = conn.query_row(
        "SELECT quick_check = 'ok' FROM pragma_quick_check",
        [],
        |row| row.get(0),
    )?;
    // The program has no triggers or views, so a file that holds one was altered.
    let is_own_schema: bool = conn.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE type IN ('trigger', 'view')) \
         AND 3 = (SELECT COUNT(*) FROM sqlite_schema \
                  WHERE type = 'table' AND name IN ('meta', 'club', 'ops'))",
        [],
        |row| row.get(0),
    )?;
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok((is_sound && is_own_schema && version > 0).then_some(version))
}

fn prepare_imported(
    imported: &Connection,
    current: &Connection,
    importer: &Importer,
) -> ApiResult<()> {
    let tx = imported.unchecked_transaction()?;
    if !has_active_director(&tx)? {
        keep_importer_as_director(&tx, current, importer)?;
    }
    // The link decides which program this PC runs, so it never comes from a file.
    tx.execute("DELETE FROM meta WHERE key = ?1", [meta_keys::UPDATE_URL])?;
    if let Some(url) = catalog::find_meta(current, meta_keys::UPDATE_URL)? {
        catalog::save_meta(&tx, meta_keys::UPDATE_URL, &url)?;
    }
    tx.execute("DELETE FROM staff_tokens", [])?;
    catalog::save_meta(
        &tx,
        meta_keys::DATA_ID,
        &to_json_column(&Id::new_v7().to_string())?,
    )?;
    audit::record(
        &tx,
        &AuditEntry {
            actor_id: None,
            action: actions::DATA_EDIT,
            table_name: tables::CLUB,
            record_id: String::from(meta_keys::DATA_ID),
            description: format!("Nhập toàn bộ dữ liệu từ file ({})", importer.name),
            source: importer.source.clone(),
        },
    )?;
    tx.commit()?;
    Ok(())
}

fn has_active_director(conn: &Connection) -> ApiResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM staff JOIN roles ON roles.id = staff.role_id \
         WHERE staff.active = 1 AND roles.is_director = 1)",
        [],
        |row| row.get(0),
    )?)
}

/// Without a director the first person on the Wi-Fi could claim the club on the setup page.
fn keep_importer_as_director(
    imported: &Connection,
    current: &Connection,
    importer: &Importer,
) -> ApiResult<()> {
    let role_id: Option<String> = imported
        .query_row(
            "SELECT id FROM roles WHERE is_director = 1 ORDER BY rowid LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(role_id) = role_id else {
        return Err(ApiError::invalid_input(NO_DIRECTOR));
    };
    let (name, account, password_hash): (String, String, String) = current.query_row(
        "SELECT name, account, password_hash FROM staff WHERE id = ?1",
        [importer.id.as_str()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    imported
        .execute(
            "INSERT INTO staff (id, name, account, password_hash, role_id, active) \
             VALUES (?1, ?2, ?3, ?4, ?5, 1)",
            params![importer.id.as_str(), name, account, password_hash, role_id],
        )
        .map_err(|error| {
            tracing::warn!("The importing director cannot be kept: {error}");
            ApiError::invalid_input(NO_DIRECTOR)
        })?;
    Ok(())
}

fn load(conn: &Connection) -> ApiResult<Loaded> {
    Ok(Loaded {
        catalog: catalog::load(conn)?,
        sales: sales::load_hot(conn, clock::now().minus_hours(HOT_WINDOW_HOURS))?,
        seq: ops::last_seq(conn)?,
    })
}

fn remove_if_present(path: &Path) -> ApiResult<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(ApiError::internal(error)),
        _ => Ok(()),
    }
}
