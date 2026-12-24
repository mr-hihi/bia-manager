use axum::extract::{Query, State};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use bia_core::clock::{LocalClock, Period};
use bia_core::perm;
use bia_core::report::{
    Dashboard, KpiFilter, KpiReport, ReturnFilter, ReturnReport, RevenueQuery, RevenueReport,
    name_revenue_file,
};
use bia_core::sync::paths;

use super::input::require_ordered_range;
use super::xlsx_reply::reply_with_xlsx;
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult};
use crate::reports::dashboard::{find_dashboard, summarize_open_sessions};
use crate::reports::day_sheet::build_workbook;
use crate::reports::find_day_rows;
use crate::reports::kpi::find_kpi_report;
use crate::reports::returns::find_return_report;
use crate::reports::revenue::find_revenue_report;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::REPORT_DASHBOARD, get(get_dashboard))
        .route(paths::REPORT_REVENUE, get(get_revenue))
        .route(paths::REPORT_REVENUE_EXPORT, get(get_revenue_export))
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
    let period = require_period(&query, &catalog.clock())?;
    let report = state
        .db
        .call(move |conn| find_revenue_report(conn, &catalog, period))
        .await?;
    Ok(Json(report))
}

async fn get_revenue_export(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<RevenueQuery>,
) -> ApiResult<Response> {
    actor.require(perm::DOANHTHU_XEM)?;
    let local_clock = state.catalog.read().await.clock();
    let (from, to) = require_period(&query, &local_clock)?.bounds();
    let days = state
        .db
        .call(move |conn| find_day_rows(conn, from, to))
        .await?;
    let workbook = build_workbook(from, to, &days, &local_clock).map_err(ApiError::internal)?;
    Ok(reply_with_xlsx(&name_revenue_file(from, to), workbook))
}

fn require_period(query: &RevenueQuery, local_clock: &LocalClock) -> ApiResult<Period> {
    query
        .resolve_period(local_clock.business_day(clock::now()))
        .ok_or_else(|| ApiError::invalid_input("Kỳ báo cáo phải là tuần, tháng hoặc quý"))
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
