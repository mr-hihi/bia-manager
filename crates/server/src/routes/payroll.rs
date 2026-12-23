use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Query, State};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bia_core::money::{format_money, format_vnd};
use bia_core::payroll::{
    Adjustment, AdjustmentChange, HourlyRate, MAX_ADJUSTMENT_NOTE_CHARS, MAX_HOURLY_RATE, PayMonth,
    PayrollLine, PayrollMonthChoice, PayrollSheet, RateChange,
};
use bia_core::perm;
use bia_core::sync::paths;

use super::admin_edit::{AdminCaller, Change, find_or_not_found};
use super::input::{require_text, trim_within};
use super::xlsx_reply::reply_with_xlsx;
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult, codes};
use crate::payroll::sheet::build_workbook;
use crate::payroll::{compute_lines, load_sheet, require_open_month};
use crate::store::audit::{actions, tables};
use crate::store::payroll::{self, Closing};
use crate::store::staff;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::PAYROLL, get(get_month))
        .route(paths::PAYROLL_RATES, get(list_rates).post(post_rate))
        .route(paths::PAYROLL_ADJUSTMENTS, put(put_adjustment))
        .route(paths::PAYROLL_CLOSE, post(post_close))
        .route(paths::PAYROLL_REOPEN, post(post_reopen))
        .route(paths::PAYROLL_EXPORT, get(get_export))
}

fn parse_month(text: &str) -> ApiResult<PayMonth> {
    text.parse()
        .map_err(|_| ApiError::invalid_input("Tháng phải có dạng YYYY-MM"))
}

async fn get_month(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(choice): Query<PayrollMonthChoice>,
) -> ApiResult<Json<PayrollSheet>> {
    actor.require(perm::NHANVIEN_LUONG)?;
    find_sheet(&state, parse_month(&choice.month)?)
        .await
        .map(Json)
}

async fn get_export(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(choice): Query<PayrollMonthChoice>,
) -> ApiResult<Response> {
    actor.require(perm::NHANVIEN_LUONG)?;
    let month = parse_month(&choice.month)?;
    let sheet = find_sheet(&state, month).await?;
    let workbook = build_workbook(month, &sheet).map_err(ApiError::internal)?;
    Ok(reply_with_xlsx(&month.file_name(), workbook))
}

async fn find_sheet(state: &AppState, month: PayMonth) -> ApiResult<PayrollSheet> {
    let local_clock = state.catalog.read().await.clock();
    state
        .db
        .call(move |conn| load_sheet(conn, month, &local_clock))
        .await
}

async fn list_rates(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<HourlyRate>>> {
    actor.require(perm::NHANVIEN_LUONG)?;
    let rates = state.db.call(|conn| payroll::find_rates(conn)).await?;
    Ok(Json(rates))
}

async fn post_rate(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(body): Json<RateChange>,
) -> ApiResult<Json<HourlyRate>> {
    actor.require(perm::NHANVIEN_LUONG)?;
    if !(1..=MAX_HOURLY_RATE).contains(&body.per_hour) {
        return Err(ApiError::invalid_input(format!(
            "Đơn giá giờ phải từ 1 đến {}",
            format_vnd(MAX_HOURLY_RATE)
        )));
    }
    let caller = AdminCaller::new(&actor, client);
    let rate = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let member = find_or_not_found(staff::find_member(&tx, &body.staff_id)?, "nhân viên")?;
            require_open_month(&tx, PayMonth::containing(body.from_day))?;
            let current = payroll::find_rate_from(&tx, &member.id, body.from_day)?;
            if current != Some(body.per_hour) {
                payroll::save_rate(&tx, &member.id, body.from_day, body.per_hour)?;
                caller.record(
                    &tx,
                    Change {
                        action: actions::PAY_RATE_CHANGE,
                        table_name: tables::HOURLY_RATES,
                        record_id: member.id.to_string(),
                        description: format!(
                            "Đơn giá giờ {}: {} từ {}",
                            member.name,
                            format_money(body.per_hour),
                            body.from_day.format("%d/%m/%Y")
                        ),
                    },
                )?;
            }
            tx.commit()?;
            Ok(HourlyRate {
                staff_id: member.id,
                staff_name: member.name,
                per_hour: body.per_hour,
                from_day: body.from_day,
            })
        })
        .await?;
    Ok(Json(rate))
}

async fn put_adjustment(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(body): Json<AdjustmentChange>,
) -> ApiResult<Json<PayrollSheet>> {
    actor.require(perm::NHANVIEN_LUONG)?;
    let month = parse_month(&body.month)?;
    let adjustment = Adjustment {
        amount: body.amount,
        note: if body.amount == 0 {
            trim_within(&body.note, MAX_ADJUSTMENT_NOTE_CHARS, "Ghi chú")?
        } else {
            require_text(&body.note, MAX_ADJUSTMENT_NOTE_CHARS, "Ghi chú")?
        },
    };
    let caller = AdminCaller::new(&actor, client);
    let local_clock = state.catalog.read().await.clock();
    let sheet = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let member = find_or_not_found(staff::find_member(&tx, &body.staff_id)?, "nhân viên")?;
            require_open_month(&tx, month)?;
            payroll::save_adjustment(&tx, &member.id, month, &adjustment)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_EDIT,
                    table_name: tables::PAYROLL_ADJUSTMENTS,
                    record_id: member.id.to_string(),
                    description: format!(
                        "Thưởng / trừ {} {}: {} · {}",
                        member.name,
                        month.label(),
                        format_money(adjustment.amount),
                        adjustment.note
                    ),
                },
            )?;
            let sheet = load_sheet(&tx, month, &local_clock)?;
            tx.commit()?;
            Ok(sheet)
        })
        .await?;
    Ok(Json(sheet))
}

async fn post_close(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(body): Json<PayrollMonthChoice>,
) -> ApiResult<Json<PayrollSheet>> {
    actor.require(perm::NHANVIEN_LUONG)?;
    let month = parse_month(&body.month)?;
    let caller = AdminCaller::new(&actor, client);
    let local_clock = state.catalog.read().await.clock();
    let sheet = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let now = clock::now();
            if !month.is_finished(local_clock.local_date(now)) {
                return Err(ApiError::invalid_input(format!(
                    "Chỉ chốt lương khi đã hết {}",
                    month.label()
                )));
            }
            require_open_month(&tx, month)?;
            let lines = compute_lines(&tx, month, &local_clock)?;
            require_resolved(&lines)?;
            payroll::save_closing(
                &tx,
                month,
                &Closing {
                    closed_at: now,
                    lines,
                },
            )?;
            let sheet = load_sheet(&tx, month, &local_clock)?;
            caller.record(
                &tx,
                Change {
                    action: actions::PAYROLL_CLOSE,
                    table_name: tables::PAYROLL_CLOSINGS,
                    record_id: month.to_string(),
                    description: format!(
                        "Chốt lương {}: {}",
                        month.label(),
                        format_money(sheet.total())
                    ),
                },
            )?;
            tx.commit()?;
            Ok(sheet)
        })
        .await?;
    Ok(Json(sheet))
}

fn require_resolved(lines: &[PayrollLine]) -> ApiResult<()> {
    let names: Vec<&str> = lines
        .iter()
        .filter(|line| line.unresolved_count > 0)
        .map(|line| line.staff_name.as_str())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    Err(ApiError::conflict(
        codes::UNRESOLVED_ATTENDANCE,
        format!(
            "Còn giờ công chưa có giờ về, hãy sửa trước khi chốt: {}",
            names.join(", ")
        ),
    ))
}

async fn post_reopen(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(body): Json<PayrollMonthChoice>,
) -> ApiResult<Json<PayrollSheet>> {
    actor.require(perm::NHANVIEN_LUONG)?;
    let month = parse_month(&body.month)?;
    let caller = AdminCaller::new(&actor, client);
    let local_clock = state.catalog.read().await.clock();
    let sheet = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if !payroll::delete_closing(&tx, month)? {
                return Err(ApiError::conflict(
                    codes::MONTH_NOT_CLOSED,
                    format!("Lương {} chưa chốt", month.label()),
                ));
            }
            caller.record(
                &tx,
                Change {
                    action: actions::PAYROLL_REOPEN,
                    table_name: tables::PAYROLL_CLOSINGS,
                    record_id: month.to_string(),
                    description: format!("Mở lại lương {}", month.label()),
                },
            )?;
            let sheet = load_sheet(&tx, month, &local_clock)?;
            tx.commit()?;
            Ok(sheet)
        })
        .await?;
    Ok(Json(sheet))
}
