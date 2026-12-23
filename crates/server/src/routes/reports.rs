use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use bia_core::perm;
use bia_core::report::{
    Dashboard, KpiFilter, KpiReport, ReturnFilter, ReturnReport, RevenueQuery, RevenueReport,
};
use bia_core::sync::paths;

use super::input::require_ordered_range;
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult};
use crate::reports::dashboard::{find_dashboard, summarize_open_sessions};
use crate::reports::kpi::find_kpi_report;
use crate::reports::returns::find_return_report;
use crate::reports::revenue::find_revenue_report;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::REPORT_DASHBOARD, get(get_dashboard))
        .route(paths::REPORT_REVENUE, get(get_revenue))
        .route(paths::REPORT_KPI, get(get_kpi))
        .route(paths::REPORT_RETURNS, get(get_returns))
}

async fn get_kpi(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<KpiFilter>,
) -> ApiResult<Json<KpiReport>> {
    actor.require(perm::DOANHTHU_XEM)?;
    require_ordered_range(filter.from, filter.to)?;
    let catalog = state.catalog.read().await.clone();
    let report = state
        .db
        .call(move |conn| find_kpi_report(conn, &catalog, &filter))
        .await?;
    Ok(Json(report))
}

async fn get_returns(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<ReturnFilter>,
) -> ApiResult<Json<ReturnReport>> {
    actor.require(perm::DOANHTHU_XEM)?;
    require_ordered_range(filter.from, filter.to)?;
    let catalog = state.catalog.read().await.clone();
    let report = state
        .db
        .call(move |conn| find_return_report(conn, &catalog, &filter))
        .await?;
    Ok(Json(report))
}

async fn get_revenue(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<RevenueQuery>,
) -> ApiResult<Json<RevenueReport>> {
    actor.require(perm::DOANHTHU_XEM)?;
    let catalog = state.catalog.read().await.clone();
    let today = catalog.clock().business_day(clock::now());
    let period = query
        .resolve_period(today)
        .ok_or_else(|| ApiError::invalid_input("Kỳ báo cáo phải là tuần, tháng hoặc quý"))?;
    let report = state
        .db
        .call(move |conn| find_revenue_report(conn, &catalog, period))
        .await?;
    Ok(Json(report))
}

async fn get_dashboard(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Dashboard>> {
    actor.require(perm::DOANHTHU_XEM)?;
    let now = clock::now();
    let catalog = state.catalog.read().await.clone();
    let open = {
        let sales = state.sales.lock().await;
        summarize_open_sessions(&sales, &catalog, now)
    };
    let dashboard = state
        .db
        .call(move |conn| find_dashboard(conn, &catalog, &open, now))
        .await?;
    Ok(Json(dashboard))
}
