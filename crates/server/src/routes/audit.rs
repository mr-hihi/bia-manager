use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use bia_core::audit::{AuditFilter, AuditRow};
use bia_core::list::Page;
use bia_core::perm;
use bia_core::sync::paths;

use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::error::ApiResult;
use crate::store::audit;

pub fn routes() -> Router<AppState> {
    Router::new().route(paths::AUDIT, get(list_audit))
}

async fn list_audit(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<AuditFilter>,
) -> ApiResult<Json<Page<AuditRow>>> {
    actor.require(perm::HETHONG_LOG_XEM)?;
    let page = state
        .db
        .call(move |conn| audit::find_audit_page(conn, &filter))
        .await?;
    Ok(Json(page))
}
