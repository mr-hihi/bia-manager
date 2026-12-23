use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use bia_core::bill_list::{BillDetail, BillFilter, BillList, BillReason, MAX_BILL_REASON_CHARS};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{BillCancelled, BillReopened, Op};
use bia_core::perm;
use bia_core::sync::{OpStatus, paths};

use super::input::trim_within;
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult, codes};
use crate::store::sales;
use crate::sync::write_server_op;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::BILLS, get(list_bills))
        .route(paths::BILL, get(get_bill))
        .route(paths::BILL_CANCEL, post(cancel_bill))
        .route(paths::BILL_REOPEN, post(reopen_bill))
}

struct BillOpParts {
    session_id: Id,
    bill_id: Id,
    reason: String,
    at: UtcMs,
}

struct BillChange {
    actor: CurrentStaff,
    bill_id: Id,
    reason: String,
    make_op: fn(BillOpParts) -> Op,
}

async fn list_bills(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<BillFilter>,
) -> ApiResult<Json<BillList>> {
    actor.require(perm::DOANHTHU_XEM)?;
    let list = state
        .db
        .call(move |conn| sales::find_bill_list(conn, &filter))
        .await?;
    Ok(Json(list))
}

async fn get_bill(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Path(bill_id): Path<Id>,
) -> ApiResult<Json<BillDetail>> {
    actor.require(perm::DOANHTHU_XEM)?;
    find_bill_detail(&state, bill_id).await.map(Json)
}

async fn cancel_bill(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Path(bill_id): Path<Id>,
    Json(body): Json<BillReason>,
) -> ApiResult<Json<BillDetail>> {
    let change = BillChange {
        actor,
        bill_id,
        reason: body.reason,
        make_op: build_cancel_op,
    };
    change_bill(state, change).await.map(Json)
}

async fn reopen_bill(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Path(bill_id): Path<Id>,
    Json(body): Json<BillReason>,
) -> ApiResult<Json<BillDetail>> {
    let change = BillChange {
        actor,
        bill_id,
        reason: body.reason,
        make_op: build_reopen_op,
    };
    change_bill(state, change).await.map(Json)
}

fn build_cancel_op(parts: BillOpParts) -> Op {
    Op::BillCancelled(BillCancelled {
        session_id: parts.session_id,
        bill_id: parts.bill_id,
        reason: parts.reason,
        at: parts.at,
    })
}

fn build_reopen_op(parts: BillOpParts) -> Op {
    Op::BillReopened(BillReopened {
        session_id: parts.session_id,
        bill_id: parts.bill_id,
        reason: parts.reason,
        at: parts.at,
    })
}

async fn change_bill(state: AppState, change: BillChange) -> ApiResult<BillDetail> {
    let reason = trim_within(&change.reason, MAX_BILL_REASON_CHARS, "Lý do")?;
    if reason.is_empty() {
        return Err(ApiError::invalid_input("Vui lòng nhập lý do"));
    }
    let current = find_bill_detail(&state, change.bill_id.clone()).await?;
    let op = (change.make_op)(BillOpParts {
        session_id: current.bill.session_id.clone(),
        bill_id: change.bill_id.clone(),
        reason,
        at: clock::now(),
    });
    for code in op.required_perms(None) {
        change.actor.require(code)?;
    }
    if current.row.is_cancelled() {
        return Err(ApiError::conflict(
            codes::BILL_CANCELLED,
            "Hóa đơn này đã bị hủy",
        ));
    }
    let written =
        run_to_completion(write_server_op(state.clone(), change.actor.id.clone(), op)).await?;
    if written.status == OpStatus::Rejected {
        return Err(ApiError::conflict(
            codes::BILL_CHANGE_REFUSED,
            "Không thể thay đổi hóa đơn này, vui lòng tải lại trang",
        ));
    }
    find_bill_detail(&state, change.bill_id).await
}

async fn find_bill_detail(state: &AppState, bill_id: Id) -> ApiResult<BillDetail> {
    state
        .db
        .call(move |conn| sales::find_bill_detail(conn, &bill_id))
        .await?
        .ok_or_else(|| ApiError::not_found("Không tìm thấy hóa đơn"))
}
