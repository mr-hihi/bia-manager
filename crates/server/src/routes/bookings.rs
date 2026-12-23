use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use bia_core::booking::{Booking, BookingQuery, BookingSettings};
use bia_core::perm;
use bia_core::sync::paths;

use super::admin_edit::{AdminCaller, Change};
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{actions, tables};
use crate::store::bookings::{find_booking_settings, find_bookings, save_booking_settings};

const SETTINGS_RECORD_ID: &str = "booking_settings";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::BOOKINGS, get(list_bookings))
        .route(paths::BOOKING_SETTINGS, get(get_settings).put(put_settings))
}

async fn list_bookings(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<BookingQuery>,
) -> ApiResult<Json<Vec<Booking>>> {
    actor.require(perm::BANHANG_DATBAN_XEM)?;
    let bookings = state
        .db
        .call(move |conn| find_bookings(conn, &query))
        .await?;
    Ok(Json(bookings))
}

async fn get_settings(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<BookingSettings>> {
    actor.require_any(&[perm::BANHANG_DATBAN_XEM, perm::BANHANG_DATBAN_CAIDAT])?;
    let settings = state.db.call(|conn| find_booking_settings(conn)).await?;
    Ok(Json(settings))
}

async fn put_settings(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(settings): Json<BookingSettings>,
) -> ApiResult<Json<BookingSettings>> {
    actor.require(perm::BANHANG_DATBAN_CAIDAT)?;
    if let Some(problem) = settings.describe_problem() {
        return Err(ApiError::invalid_input(problem));
    }
    let caller = AdminCaller::new(&actor, client);
    let saved = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if find_booking_settings(&tx)? != settings {
                save_booking_settings(&tx, &settings)?;
                caller.record(
                    &tx,
                    Change {
                        action: actions::DATA_EDIT,
                        table_name: tables::BOOKING_SETTINGS,
                        record_id: String::from(SETTINGS_RECORD_ID),
                        description: String::from("Sửa cài đặt đặt bàn"),
                    },
                )?;
            }
            tx.commit()?;
            Ok(settings)
        })
        .await?;
    Ok(Json(saved))
}
