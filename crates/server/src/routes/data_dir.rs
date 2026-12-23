use std::net::SocketAddr;

use axum::extract::{ConnectInfo, State};
use axum::routing::put;
use axum::{Json, Router};
use bia_core::sync::paths;
use bia_core::system::DataDir;

use super::data_transfer::require_director;
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::data_dir;
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{AuditEntry, actions, tables};

const NAMED_BY_AN_ARGUMENT: &str =
    "Chương trình đang chạy với tham số --data-dir nên không đổi thư mục dữ liệu ở đây được";

pub fn routes() -> Router<AppState> {
    Router::new().route(paths::SYSTEM_DATA_DIR, put(put_data_dir))
}

async fn put_data_dir(
    staff: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(request): Json<DataDir>,
) -> ApiResult<Json<DataDir>> {
    require_director(&state, &staff).await?;
    let Some(per_user_dir) = state.cfg.per_user_dir.clone() else {
        return Err(ApiError::invalid_input(NAMED_BY_AN_ARGUMENT));
    };
    let target = data_dir::parse_target(&request.path)?;
    let path = target.display().to_string();
    let entry = AuditEntry {
        actor_id: Some(staff.id.clone()),
        action: actions::DATA_EDIT,
        table_name: tables::CLUB,
        record_id: String::from("data_dir"),
        description: format!("Chuyển thư mục dữ liệu sang {path}"),
        source: client.ip().to_string(),
    };
    tracing::info!(staff = %staff.id, "Moving the data to another folder");
    run_to_completion(
        async move { data_dir::move_data(&state, target, per_user_dir, entry).await },
    )
    .await?;
    Ok(Json(DataDir { path }))
}
