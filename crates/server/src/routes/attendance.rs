use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, Query, State};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bia_core::attendance::{
    ATTENDANCE_FILE_NAME, AttendanceCorrection, AttendanceFilter, AttendanceList, AttendanceNow,
    AttendanceRecord, AttendanceRow, AttendanceStatus, MAX_CORRECTION_REASON_CHARS, WayIn, WayOut,
};
use bia_core::auth::Me;
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::payroll::PayMonth;
use bia_core::perm;
use bia_core::sync::paths;
use rusqlite::{Connection, Transaction};

use super::admin_edit::{AdminCaller, Change, find_or_not_found};
use super::input::require_text;
use super::xlsx_reply::reply_with_xlsx;
use crate::app::AppState;
use crate::attendance::sheet::build_workbook;
use crate::attendance::{TimeClock, find_drawer_holder};
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult, codes};
use crate::payroll::require_open_month;
use crate::store::audit::{actions, tables};
use crate::store::{attendance, staff};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::ATTENDANCE, get(list_all))
        .route(paths::ATTENDANCE_MINE, get(list_mine))
        .route(paths::ATTENDANCE_EXPORT, get(get_export))
        .route(paths::ATTENDANCE_NOW, get(get_now))
        .route(paths::ATTENDANCE_CLOCK_IN, post(post_clock_in))
        .route(paths::ATTENDANCE_CLOCK_OUT, post(post_clock_out))
        .route(paths::ATTENDANCE_ONE, put(put_correction))
}

async fn list_all(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<AttendanceFilter>,
) -> ApiResult<Json<AttendanceList>> {
    actor.require(perm::NHANVIEN_GIOCONG_XEM)?;
    find_list(&state, filter).await.map(|(list, _)| Json(list))
}

async fn list_mine(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<AttendanceFilter>,
) -> ApiResult<Json<AttendanceList>> {
    actor.require(perm::NHANVIEN_CHAMCONG)?;
    let own = AttendanceFilter {
        staff_id: Some(actor.id),
        ..filter
    };
    find_list(&state, own).await.map(|(list, _)| Json(list))
}

async fn get_export(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<AttendanceFilter>,
) -> ApiResult<Response> {
    actor.require(perm::NHANVIEN_GIOCONG_XEM)?;
    let (list, clock) = find_list(&state, filter).await?;
    let workbook = build_workbook(&list, &clock).map_err(ApiError::internal)?;
    Ok(reply_with_xlsx(ATTENDANCE_FILE_NAME, workbook))
}

async fn find_list(
    state: &AppState,
    filter: AttendanceFilter,
) -> ApiResult<(AttendanceList, LocalClock)> {
    let clock = state.catalog.read().await.clock();
    let records = state
        .db
        .call(move |conn| attendance::find_records(conn, &filter))
        .await?;
    let now = clock::now();
    let rows = records
        .iter()
        .map(|record| record.to_row(&clock, now))
        .collect();
    Ok((AttendanceList::new(rows), clock))
}

async fn get_now(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<AttendanceNow>> {
    actor.require(perm::NHANVIEN_CHAMCONG)?;
    let found = state
        .db
        .call(move |conn| {
            let now = clock::now();
            let me = find_clocked(conn, &actor.id)?;
            let working = attendance::find_working_of(conn, &me.id, now)?;
            Ok(AttendanceNow {
                working_since: working.map(|record| record.clock_in_at),
                is_drawer_holder: find_drawer_holder(conn, now)?.as_ref() == Some(&me.id),
            })
        })
        .await?;
    Ok(Json(found))
}

/// The director's role holds every permission, "Chấm công" too, and is still never clocked.
fn find_clocked(conn: &Connection, staff_id: &Id) -> ApiResult<Me> {
    staff::find_me(conn, staff_id)?
        .filter(|me| me.is_clocked)
        .ok_or_else(|| ApiError::forbidden_because("Giám đốc không chấm công"))
}

async fn post_clock_in(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
) -> ApiResult<Json<AttendanceRow>> {
    actor.require(perm::NHANVIEN_CHAMCONG)?;
    let local_clock = state.catalog.read().await.clock();
    let source = client.ip().to_string();
    let row = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let now = clock::now();
            let me = find_clocked(&tx, &actor.id)?;
            TimeClock {
                tx: &tx,
                actor_id: &me.id,
                source: &source,
                now,
            }
            .clock_in(&me, WayIn::Start)?;
            let working =
                find_or_not_found(attendance::find_working_of(&tx, &me.id, now)?, "giờ công")?;
            tx.commit()?;
            Ok(working.to_row(&local_clock, now))
        })
        .await?;
    Ok(Json(row))
}

async fn post_clock_out(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
) -> ApiResult<Json<AttendanceRow>> {
    actor.require(perm::NHANVIEN_CHAMCONG)?;
    let local_clock = state.catalog.read().await.clock();
    let source = client.ip().to_string();
    let row = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let now = clock::now();
            let record = attendance::find_working_of(&tx, &actor.id, now)?.ok_or_else(|| {
                ApiError::conflict(codes::NOT_WORKING, "Bạn chưa vào ca hoặc đã chấm giờ về")
            })?;
            if find_drawer_holder(&tx, now)?.as_ref() == Some(&actor.id) {
                return Err(ApiError::conflict(
                    codes::DRAWER_HOLDER,
                    "Bạn đang giữ két, hãy giao ca hoặc kết thúc ngày làm việc",
                ));
            }
            TimeClock {
                tx: &tx,
                actor_id: &actor.id,
                source: &source,
                now,
            }
            .clock_out(&record, WayOut::Leave)?;
            let left = find_or_not_found(attendance::find_record(&tx, &record.id)?, "giờ công")?;
            tx.commit()?;
            Ok(left.to_row(&local_clock, now))
        })
        .await?;
    Ok(Json(row))
}

async fn put_correction(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(row_id): Path<Id>,
    Json(body): Json<AttendanceCorrection>,
) -> ApiResult<Json<AttendanceRow>> {
    actor.require(perm::NHANVIEN_GIOCONG_SUA)?;
    let correction = AttendanceCorrection {
        reason: require_text(&body.reason, MAX_CORRECTION_REASON_CHARS, "Lý do")?,
        ..body
    };
    let caller = AdminCaller::new(&actor, client);
    let local_clock = state.catalog.read().await.clock();
    let row = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let now = clock::now();
            let record = find_or_not_found(attendance::find_record(&tx, &row_id)?, "giờ công")?;
            check_correction(&tx, &record, &correction, &local_clock, now)?;
            attendance::correct_row(&tx, &row_id, &correction)?;
            caller.record(
                &tx,
                Change {
                    action: actions::ATTENDANCE_EDIT,
                    table_name: tables::ATTENDANCE,
                    record_id: row_id.to_string(),
                    description: describe_correction(&record, &correction, &local_clock),
                },
            )?;
            let corrected = find_or_not_found(attendance::find_record(&tx, &row_id)?, "giờ công")?;
            tx.commit()?;
            Ok(corrected.to_row(&local_clock, now))
        })
        .await?;
    Ok(Json(row))
}

fn check_correction(
    tx: &Transaction,
    record: &AttendanceRecord,
    correction: &AttendanceCorrection,
    local_clock: &LocalClock,
    now: UtcMs,
) -> ApiResult<()> {
    if record.status(now) == AttendanceStatus::Working {
        return Err(ApiError::conflict(
            codes::STILL_WORKING,
            format!("{} đang làm, chưa sửa giờ công được", record.staff_name),
        ));
    }
    for clock_in_at in [record.clock_in_at, correction.clock_in_at] {
        let month = PayMonth::containing(local_clock.local_date(clock_in_at));
        require_open_month(tx, month)?;
    }
    if correction.clock_out_at <= correction.clock_in_at {
        return Err(ApiError::invalid_input("Giờ về phải sau giờ vào"));
    }
    if correction.clock_out_at > now {
        return Err(ApiError::invalid_input("Giờ về không được ở tương lai"));
    }
    if attendance::has_overlap(tx, record, correction, now)? {
        return Err(ApiError::invalid_input(format!(
            "Trùng với giờ công khác của {}",
            record.staff_name
        )));
    }
    Ok(())
}

fn describe_correction(
    record: &AttendanceRecord,
    correction: &AttendanceCorrection,
    local_clock: &LocalClock,
) -> String {
    let describe = |clock_in_at: UtcMs, clock_out_at: Option<UtcMs>| {
        let clock_out = clock_out_at.map_or_else(
            || String::from("chưa chấm về"),
            |at| local_clock.describe_date_time(at),
        );
        format!(
            "{} - {clock_out}",
            local_clock.describe_date_time(clock_in_at)
        )
    };
    format!(
        "Sửa giờ công {}: {} → {} · Lý do: {}",
        record.staff_name,
        describe(record.clock_in_at, record.clock_out_at),
        describe(correction.clock_in_at, Some(correction.clock_out_at)),
        correction.reason
    )
}
