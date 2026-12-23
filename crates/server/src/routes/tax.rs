use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Query, State};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use bia_core::clock::Period;
use bia_core::perm;
use bia_core::sync::paths;
use bia_core::tax::profile::TaxProfile;
use bia_core::tax::summary::{TaxQuery, TaxSummary, describe_tax_file_name};

use super::admin_edit::{AdminCaller, Change};
use super::xlsx_reply::reply_with_xlsx;
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{actions, tables};
use crate::store::tax::{find_tax_bills, find_tax_profile, save_tax_profile};
use crate::tax::summary::summarize;
use crate::tax::{TaxExport, TaxReport, build_workbook};

const PROFILE_RECORD_ID: &str = "1";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::TAX_PROFILE, get(get_profile).put(put_profile))
        .route(paths::TAX_SUMMARY, get(get_summary))
        .route(paths::TAX_EXPORT, get(get_export))
}

async fn get_profile(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<TaxProfile>> {
    actor.require_any(&[perm::CAIDAT_THUE, perm::DOANHTHU_XEM])?;
    let profile = state.db.call(|conn| find_tax_profile(conn)).await?;
    Ok(Json(profile))
}

async fn put_profile(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(profile): Json<TaxProfile>,
) -> ApiResult<Json<TaxProfile>> {
    actor.require(perm::CAIDAT_THUE)?;
    let profile = profile.normalize().map_err(ApiError::invalid_input)?;
    let caller = AdminCaller::new(&actor, client);
    let saved = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if find_tax_profile(&tx)? != profile {
                save_tax_profile(&tx, &profile)?;
                caller.record(
                    &tx,
                    Change {
                        action: actions::DATA_EDIT,
                        table_name: tables::TAX_PROFILE,
                        record_id: String::from(PROFILE_RECORD_ID),
                        description: String::from("Sửa hồ sơ thuế"),
                    },
                )?;
            }
            tx.commit()?;
            Ok(profile)
        })
        .await?;
    Ok(Json(saved))
}

fn resolve_query_period(query: &TaxQuery) -> ApiResult<Period> {
    query.resolve_period().ok_or_else(|| {
        ApiError::invalid_input("Kỳ thuế phải là tháng, quý, 6 tháng hoặc năm hợp lệ")
    })
}

async fn get_summary(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<TaxQuery>,
) -> ApiResult<Json<TaxSummary>> {
    actor.require(perm::DOANHTHU_XEM)?;
    let period = resolve_query_period(&query)?;
    let clock = state.catalog.read().await.clock();
    let summary = state
        .db
        .call(move |conn| summarize(conn, &clock, &find_tax_profile(conn)?, period))
        .await?;
    Ok(Json(summary))
}

async fn get_export(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<TaxQuery>,
) -> ApiResult<Response> {
    actor.require(perm::DOANHTHU_XEM)?;
    let period = resolve_query_period(&query)?;
    let (club, clock) = {
        let catalog = state.catalog.read().await;
        (catalog.club.clone(), catalog.clock())
    };
    let (summary, bills) = state
        .db
        .call(move |conn| {
            let (from, to) = period.bounds();
            let summary = summarize(conn, &clock, &find_tax_profile(conn)?, period)?;
            Ok((summary, find_tax_bills(conn, &clock, from, to)?))
        })
        .await?;
    let clock = club.clock();
    let workbook = build_workbook(&TaxExport {
        report: TaxReport {
            club: &club,
            summary: &summary,
        },
        bills: &bills,
        clock: &clock,
    })
    .map_err(ApiError::internal)?;
    Ok(reply_with_xlsx(&describe_tax_file_name(period), workbook))
}
