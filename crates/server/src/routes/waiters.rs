use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use bia_core::attendance::{AttendanceRecord, AttendanceRow, Waiter, WaiterPassword, WayIn};
use bia_core::auth::Me;
use bia_core::ids::{Id, UtcMs};
use bia_core::perm;
use bia_core::staff::StaffMember;
use bia_core::sync::paths;
use bia_core::text::fold;
use rusqlite::Connection;

use super::auth::{StaffPassword, check_staff_password};
use crate::app::{AppState, run_to_completion};
use crate::attendance::TimeClock;
use crate::auth::{self, CurrentStaff};
use crate::clock;
use crate::error::{ApiError, ApiResult};
use crate::store::{attendance, staff};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::WAITERS, get(list_waiters))
        .route(paths::WAITER_CLOCK_IN, post(post_clock_in))
        .route(paths::WAITER_CLOCK_OUT, post(post_clock_out))
}

async fn list_waiters(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Waiter>>> {
    let waiters = state
        .db
        .call(move |conn| {
            require_waiter_desk(conn, &actor)?;
            find_waiters(conn, clock::now())
        })
        .await?;
    Ok(Json(waiters))
}

async fn post_clock_in(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(waiter_id): Path<Id>,
    Json(body): Json<WaiterPassword>,
) -> ApiResult<Json<AttendanceRow>> {
    let visit = DeskVisit {
        actor,
        waiter_id,
        password: body.password,
        client_ip: client.ip(),
    };
    run_to_completion(stamp(state, visit, |time_clock, waiter| {
        time_clock.start_work(waiter, WayIn::Counter)
    }))
    .await
    .map(Json)
}

async fn post_clock_out(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(waiter_id): Path<Id>,
    Json(body): Json<WaiterPassword>,
) -> ApiResult<Json<AttendanceRow>> {
    let visit = DeskVisit {
        actor,
        waiter_id,
        password: body.password,
        client_ip: client.ip(),
    };
    run_to_completion(stamp(state, visit, |time_clock, waiter| {
        time_clock.leave_work(&waiter.id)
    }))
    .await
    .map(Json)
}

/// One waiter typing their password in the session of the staff member at the counter.
struct DeskVisit {
    actor: CurrentStaff,
    waiter_id: Id,
    password: String,
    client_ip: IpAddr,
}

async fn stamp(
    state: AppState,
    visit: DeskVisit,
    write: fn(&TimeClock, &Me) -> ApiResult<AttendanceRecord>,
) -> ApiResult<AttendanceRow> {
    let source = visit.client_ip.to_string();
    let waiter_id = verify_waiter(&state, visit).await?;
    let local_clock = state.catalog.read().await.clock();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let now = clock::now();
            let (_, waiter) = find_waiter(&tx, &waiter_id)?;
            let time_clock = TimeClock {
                tx: &tx,
                actor_id: &waiter.id,
                source: &source,
                now,
            };
            let record = write(&time_clock, &waiter)?;
            tx.commit()?;
            Ok(record.to_row(&local_clock, now))
        })
        .await
}

async fn verify_waiter(state: &AppState, visit: DeskVisit) -> ApiResult<Id> {
    let (actor, waiter_id) = (visit.actor, visit.waiter_id);
    let (member, password_hash) = state
        .db
        .call(move |conn| {
            require_waiter_desk(conn, &actor)?;
            let (member, _) = find_waiter(conn, &waiter_id)?;
            let login = staff::find_by_account(conn, &member.account)?.ok_or_else(not_a_waiter)?;
            Ok((member, login.password_hash))
        })
        .await?;
    let check = StaffPassword {
        account: member.account,
        password: visit.password,
        password_hash,
        wrong_message: "Mật khẩu của phục vụ không đúng",
        wrong_audit: format!("Chấm công phục vụ: sai mật khẩu của {}", member.name),
    };
    check_staff_password(state, check, visit.client_ip).await?;
    Ok(member.id)
}

/// The waiter role may close a shift by default, so the permission alone would let waiters open the
/// page that is meant for the staff at the counter.
fn require_waiter_desk(conn: &Connection, actor: &CurrentStaff) -> ApiResult<()> {
    actor.require(perm::BANHANG_CHOTCA)?;
    let me = staff::find_me(conn, &actor.id)?.ok_or_else(auth::session_expired)?;
    if me.is_waiter {
        return Err(ApiError::forbidden_because(
            "Tài khoản Phục vụ không mở được mục này, hãy nhờ thu ngân mở giúp",
        ));
    }
    Ok(())
}

fn find_waiters(conn: &Connection, now: UtcMs) -> ApiResult<Vec<Waiter>> {
    let working = attendance::find_working(conn, now)?;
    let mut waiters = Vec::new();
    for member in staff::find_members(conn)? {
        let Some(me) = staff::find_me(conn, &member.id)?.filter(is_clocked_waiter) else {
            continue;
        };
        let working_since = working
            .iter()
            .find(|record| record.staff_id == me.id)
            .map(|record| record.clock_in_at);
        waiters.push(Waiter {
            id: me.id,
            name: me.name,
            working_since,
        });
    }
    waiters.sort_by_cached_key(|waiter| fold(&waiter.name));
    Ok(waiters)
}

fn find_waiter(conn: &Connection, waiter_id: &Id) -> ApiResult<(StaffMember, Me)> {
    let member = staff::find_member(conn, waiter_id)?;
    let me = staff::find_me(conn, waiter_id)?.filter(is_clocked_waiter);
    member.zip(me).ok_or_else(not_a_waiter)
}

fn is_clocked_waiter(me: &Me) -> bool {
    me.is_waiter && me.is_clocked
}

fn not_a_waiter() -> ApiError {
    ApiError::invalid_input("Tài khoản này không chấm công ở mục Phục vụ")
}
