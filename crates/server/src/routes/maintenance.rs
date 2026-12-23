use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bia_core::ids::Id;
use bia_core::maintenance::{
    MAX_CLOTH_ALERT_HOURS, MIN_CLOTH_ALERT_HOURS, MaintenanceReport, TableWear, ThresholdForm,
};
use bia_core::perm;
use bia_core::sync::paths;

use super::admin_edit::{AdminCaller, Change, find_or_not_found};
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{actions, tables};
use crate::store::{catalog, maintenance};

const THRESHOLD_RECORD_ID: &str = "cloth_change_alert_hours";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::ADMIN_MAINTENANCE, get(get_maintenance))
        .route(paths::ADMIN_MAINTENANCE_THRESHOLD, put(put_threshold))
        .route(paths::ADMIN_MAINTENANCE_CHANGED, post(post_cloth_changed))
}

async fn get_maintenance(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<MaintenanceReport>> {
    actor.require(perm::CAIDAT_BAN)?;
    let (threshold_hours, last_changes, played_minutes) = state
        .db
        .call(|conn| {
            Ok((
                maintenance::find_cloth_alert_hours(conn)?,
                maintenance::find_last_cloth_changes(conn)?,
                maintenance::find_played_minutes_since_cloth_changes(conn)?,
            ))
        })
        .await?;
    let tables = state
        .catalog
        .read()
        .await
        .tables
        .iter()
        .filter(|table| table.active)
        .map(|table| TableWear {
            table: table.clone(),
            played_minutes: played_minutes.get(&table.id).copied().unwrap_or_default(),
            last_changed: last_changes.get(&table.id).copied(),
        })
        .collect();
    Ok(Json(MaintenanceReport {
        threshold_hours,
        tables,
    }))
}

async fn post_cloth_changed(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(table_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::CAIDAT_BAN)?;
    let caller = AdminCaller::new(&actor, client);
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let table = find_or_not_found(catalog::find_table(&tx, &table_id)?, "bàn")?;
            maintenance::insert_cloth_change(&tx, &table_id, clock::now(), caller.actor_id())?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_ADD,
                    table_name: tables::CLOTH_CHANGES,
                    record_id: table_id.to_string(),
                    description: format!("Thay nỉ {}", table.name),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn put_threshold(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<ThresholdForm>,
) -> ApiResult<Json<ThresholdForm>> {
    actor.require(perm::CAIDAT_BAN)?;
    if !(MIN_CLOTH_ALERT_HOURS..=MAX_CLOTH_ALERT_HOURS).contains(&form.hours) {
        return Err(ApiError::invalid_input(format!(
            "Số giờ nhắc thay nỉ phải từ {MIN_CLOTH_ALERT_HOURS} đến {MAX_CLOTH_ALERT_HOURS}"
        )));
    }
    let caller = AdminCaller::new(&actor, client);
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let current_hours = maintenance::find_cloth_alert_hours(&tx)?;
            if current_hours != form.hours {
                maintenance::save_cloth_alert_hours(&tx, form.hours)?;
                caller.record(
                    &tx,
                    Change {
                        action: actions::DATA_EDIT,
                        table_name: tables::MAINTENANCE,
                        record_id: String::from(THRESHOLD_RECORD_ID),
                        description: format!(
                            "Đổi số giờ nhắc thay nỉ {current_hours} → {} giờ",
                            form.hours
                        ),
                    },
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(form))
}
