use std::net::SocketAddr;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use bia_core::sync::paths;
use rusqlite::OptionalExtension;

use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::data_transfer::{self, Importer};
use crate::error::{ApiError, ApiResult};

const MAX_IMPORT_BYTES: usize = 500 * 1024 * 1024;
const DIRECTOR_ROLE: &str = "Giám đốc";

pub fn routes() -> Router<AppState> {
    Router::new().route(paths::DATA_EXPORT, get(export)).route(
        paths::DATA_IMPORT,
        put(import).layer(DefaultBodyLimit::max(MAX_IMPORT_BYTES)),
    )
}

// The file holds every account and every salary, so no permission that a role can be given opens it.
pub async fn is_director(state: &AppState, staff: &CurrentStaff) -> ApiResult<bool> {
    let staff_id = staff.id.clone();
    state
        .db
        .call(move |conn| {
            let found = conn
                .query_row(
                    "SELECT roles.is_director FROM staff JOIN roles ON roles.id = staff.role_id \
                     WHERE staff.id = ?1",
                    [staff_id.as_str()],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(found.unwrap_or(false))
        })
        .await
}

pub async fn require_director(state: &AppState, staff: &CurrentStaff) -> ApiResult<()> {
    if is_director(state, staff).await? {
        Ok(())
    } else {
        Err(ApiError::forbidden(DIRECTOR_ROLE))
    }
}

async fn export(staff: CurrentStaff, State(state): State<AppState>) -> ApiResult<Response> {
    require_director(&state, &staff).await?;
    let file = data_transfer::export(&state).await?;
    tracing::info!(staff = %staff.id, bytes = file.len(), "Exported all the data");
    Ok((
        [
            (CONTENT_TYPE, "application/vnd.sqlite3"),
            (CONTENT_DISPOSITION, "attachment; filename=\"bia-data.db\""),
            (CACHE_CONTROL, "no-store"),
        ],
        file,
    )
        .into_response())
}

async fn import(
    staff: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    uploaded: Result<Bytes, BytesRejection>,
) -> ApiResult<StatusCode> {
    require_director(&state, &staff).await?;
    let file = uploaded.map_err(|_| {
        ApiError::invalid_input("Không nhận được file dữ liệu (tối đa 500 MB), vui lòng thử lại")
    })?;
    let importer = Importer {
        id: staff.id.clone(),
        name: staff.name.clone(),
        source: client.ip().to_string(),
    };
    run_to_completion(async move { data_transfer::import(&state, file.to_vec(), importer).await })
        .await?;
    tracing::info!(staff = %staff.id, "Imported a data file");
    Ok(StatusCode::NO_CONTENT)
}
