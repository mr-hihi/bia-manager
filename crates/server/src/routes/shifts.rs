use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use bia_core::attendance::{WayIn, WayOut};
use bia_core::ids::Id;
use bia_core::money::{Vnd, format_vnd};
use bia_core::perm;
use bia_core::shift::{
    DayEnd, DayEndReply, HandoverReply, MAX_COUNTED_CASH, MAX_SHIFT_NOTE_CHARS, Shift, ShiftFilter,
    ShiftHandover, ShiftKind, ShiftPreview, ShiftStaff,
};
use bia_core::staff::StaffMember;
use bia_core::sync::paths;
use rusqlite::{Connection, Transaction};

use super::auth::{issue_session, record_login_failure};
use super::input::trim_within;
use crate::app::{AppState, run_to_completion};
use crate::attendance::TimeClock;
use crate::auth::{self, CurrentStaff, LoginKey};
use crate::clock;
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::shifts::{self, ShiftClosing};
use crate::store::{attendance, staff};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::SHIFTS, get(list_shifts))
        .route(paths::SHIFT_PREVIEW, get(get_preview))
        .route(paths::SHIFT_RECEIVERS, get(list_receivers))
        .route(paths::SHIFT_HANDOVER, post(post_handover))
        .route(paths::SHIFT_END_DAY, post(post_day_end))
}

async fn get_preview(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<ShiftPreview>> {
    actor.require(perm::BANHANG_CHOTCA)?;
    let preview = state
        .db
        .call(|conn| shifts::find_preview(conn, clock::now()))
        .await?;
    Ok(Json(preview))
}

async fn list_shifts(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(filter): Query<ShiftFilter>,
) -> ApiResult<Json<Vec<Shift>>> {
    actor.require(perm::DOANHTHU_XEM)?;
    let found = state
        .db
        .call(move |conn| shifts::find_shifts(conn, &filter))
        .await?;
    Ok(Json(found))
}

async fn list_receivers(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<ShiftStaff>>> {
    actor.require(perm::BANHANG_CHOTCA)?;
    let receivers = state
        .db
        .call(move |conn| {
            let mut receivers = Vec::new();
            for member in staff::find_members(conn)? {
                if may_receive(conn, &actor.id, &member)? {
                    receivers.push(ShiftStaff {
                        id: member.id,
                        name: member.name,
                    });
                }
            }
            Ok(receivers)
        })
        .await?;
    Ok(Json(receivers))
}

async fn post_handover(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(body): Json<ShiftHandover>,
) -> ApiResult<Json<HandoverReply>> {
    actor.require(perm::BANHANG_CHOTCA)?;
    let count = DrawerCount::check(body.counted_cash, body.counted_transfer, &body.note)?;
    run_to_completion(hand_over(state, actor, client.ip(), body, count))
        .await
        .map(Json)
}

async fn post_day_end(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(body): Json<DayEnd>,
) -> ApiResult<Json<DayEndReply>> {
    actor.require(perm::BANHANG_CHOTCA)?;
    let count = DrawerCount::check(body.counted_cash, body.counted_transfer, &body.note)?;
    if !(0..=count.cash).contains(&body.left_cash) {
        return Err(ApiError::invalid_input(
            "Tiền để lại két phải từ 0 đến số tiền mặt đếm được",
        ));
    }
    let source = client.ip().to_string();
    let shift = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let now = clock::now();
            sign_out(&tx, &actor)?;
            let shift = shifts::close(
                &tx,
                ShiftClosing {
                    kind: ShiftKind::EndDay,
                    staff: ShiftStaff {
                        id: actor.id.clone(),
                        name: actor.name,
                    },
                    receiver: None,
                    counted_cash: count.cash,
                    counted_transfer: count.transfer,
                    left_cash: body.left_cash,
                    note: count.note,
                },
                now,
            )?;
            record_closing(&tx, &shift, &source)?;
            let time_clock = TimeClock {
                tx: &tx,
                actor_id: &actor.id,
                source: &source,
                now,
            };
            for record in attendance::find_working(&tx, now)? {
                time_clock.clock_out(&record, WayOut::EndDay)?;
            }
            tx.commit()?;
            Ok(shift)
        })
        .await?;
    Ok(Json(DayEndReply { shift }))
}

struct DrawerCount {
    cash: Vnd,
    transfer: Vnd,
    note: String,
}

impl DrawerCount {
    fn check(cash: Vnd, transfer: Vnd, note: &str) -> ApiResult<DrawerCount> {
        check_counted(cash, "Tiền mặt")?;
        check_counted(transfer, "Tiền trong thẻ")?;
        Ok(DrawerCount {
            cash,
            transfer,
            note: trim_within(note, MAX_SHIFT_NOTE_CHARS, "Chú thích")?,
        })
    }
}

fn check_counted(amount: Vnd, label: &str) -> ApiResult<()> {
    if (0..=MAX_COUNTED_CASH).contains(&amount) {
        return Ok(());
    }
    Err(ApiError::invalid_input(format!(
        "{label} phải từ 0 đến {}",
        format_vnd(MAX_COUNTED_CASH)
    )))
}

async fn hand_over(
    state: AppState,
    actor: CurrentStaff,
    client_ip: IpAddr,
    body: ShiftHandover,
    count: DrawerCount,
) -> ApiResult<HandoverReply> {
    let receiver = verify_receiver(
        &state,
        &actor.id,
        &body.receiver_id,
        body.receiver_password,
        client_ip,
    )
    .await?;
    let device_id = body.device_id;
    let source = client_ip.to_string();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let now = clock::now();
            let receiver = find_receiver(&tx, &actor.id, &receiver.id)?;
            sign_out(&tx, &actor)?;
            let shift = shifts::close(
                &tx,
                ShiftClosing {
                    kind: ShiftKind::Handover,
                    staff: ShiftStaff {
                        id: actor.id.clone(),
                        name: actor.name,
                    },
                    receiver: Some(ShiftStaff {
                        id: receiver.id.clone(),
                        name: receiver.name,
                    }),
                    counted_cash: count.cash,
                    counted_transfer: count.transfer,
                    left_cash: count.cash,
                    note: count.note,
                },
                now,
            )?;
            record_closing(&tx, &shift, &source)?;
            let time_clock = TimeClock {
                tx: &tx,
                actor_id: &actor.id,
                source: &source,
                now,
            };
            if let Some(record) = attendance::find_working_of(&tx, &actor.id, now)? {
                time_clock.clock_out(&record, WayOut::Handover)?;
            }
            let login = issue_session(&tx, &receiver.id, Some(&device_id))?;
            audit::record(
                &tx,
                &AuditEntry {
                    actor_id: Some(receiver.id.clone()),
                    action: actions::LOGIN,
                    table_name: tables::STAFF,
                    record_id: receiver.id.to_string(),
                    description: format!("Đăng nhập {} · Nhận ca", login.me.name),
                    source: source.clone(),
                },
            )?;
            TimeClock {
                actor_id: &receiver.id,
                ..time_clock
            }
            .clock_in(&login.me, WayIn::Handover)?;
            tx.commit()?;
            Ok(HandoverReply { shift, login })
        })
        .await
}

async fn verify_receiver(
    state: &AppState,
    actor_id: &Id,
    receiver_id: &Id,
    password: String,
    client_ip: IpAddr,
) -> ApiResult<StaffMember> {
    let (actor_id, receiver_id) = (actor_id.clone(), receiver_id.clone());
    let (receiver, password_hash) = state
        .db
        .call(move |conn| {
            let receiver = find_receiver(conn, &actor_id, &receiver_id)?;
            let login =
                staff::find_by_account(conn, &receiver.account)?.ok_or_else(cannot_receive)?;
            Ok((receiver, login.password_hash))
        })
        .await?;
    let key = LoginKey::new(&receiver.account, client_ip);
    if state.login_limiter.is_blocked(&key, clock::now()) {
        return Err(ApiError::too_many(
            "Sai mật khẩu quá nhiều lần, vui lòng thử lại sau 1 phút",
        ));
    }
    if !auth::verify_password(password, password_hash).await? {
        state.login_limiter.record_failure(key, clock::now());
        let description = format!("Giao ca: sai mật khẩu người nhận {}", receiver.name);
        record_login_failure(state, receiver.account, description, client_ip).await?;
        return Err(ApiError::invalid_input("Mật khẩu người nhận ca không đúng"));
    }
    state.login_limiter.clear(&key);
    Ok(receiver)
}

fn may_receive(conn: &Connection, actor_id: &Id, member: &StaffMember) -> ApiResult<bool> {
    if !member.active || member.id == *actor_id {
        return Ok(false);
    }
    Ok(staff::perm_set(conn, &member.id)?.is_some_and(|perms| perms.has(perm::BANHANG_CHOTCA)))
}

fn find_receiver(conn: &Connection, actor_id: &Id, receiver_id: &Id) -> ApiResult<StaffMember> {
    let member = staff::find_member(conn, receiver_id)?.ok_or_else(cannot_receive)?;
    if may_receive(conn, actor_id, &member)? {
        Ok(member)
    } else {
        Err(cannot_receive())
    }
}

fn cannot_receive() -> ApiError {
    ApiError::invalid_input("Người này không nhận ca được, vui lòng chọn người khác")
}

/// Ends the caller's session on this device. A request sent twice finds no session the second
/// time, so one shift is never closed twice.
fn sign_out(tx: &Transaction, actor: &CurrentStaff) -> ApiResult<()> {
    if staff::delete_token(tx, &actor.token_hash)? {
        Ok(())
    } else {
        Err(auth::session_expired())
    }
}

fn record_closing(tx: &Transaction, shift: &Shift, source: &str) -> ApiResult<()> {
    audit::record(
        tx,
        &AuditEntry {
            actor_id: Some(shift.staff_id.clone()),
            action: actions::SHIFT_CLOSE,
            table_name: tables::SHIFTS,
            record_id: shift.id.to_string(),
            description: describe_closing(shift),
            source: source.to_owned(),
        },
    )
}

fn describe_closing(shift: &Shift) -> String {
    let title = match &shift.receiver_name {
        Some(receiver) => format!("{} cho {receiver}", shift.kind.label()),
        None => shift.kind.label().to_owned(),
    };
    format!(
        "{title}: tiền mặt đếm {}, phải có {} · {}; chuyển khoản thấy {}, theo máy {} · {}; để lại két {}",
        format_vnd(shift.counted_cash),
        format_vnd(shift.expected_cash()),
        shift.cash_gap().describe(),
        format_vnd(shift.counted_transfer.unwrap_or_default()),
        format_vnd(shift.computed_transfer),
        shift.transfer_gap().describe(),
        format_vnd(shift.left_cash),
    )
}
