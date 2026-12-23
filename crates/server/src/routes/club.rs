use std::net::SocketAddr;

use axum::extract::{ConnectInfo, State};
use axum::routing::get;
use axum::{Json, Router};
use bia_core::catalog::ClubSettings;
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::sync::paths;

use super::input::{check_percent, trim_within};
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::catalog_change::{CatalogOutcome, commit_catalog_outcome};
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::catalog;

const MAX_NAME_CHARS: usize = 100;
const MAX_HOTLINE_CHARS: usize = 30;
const MAX_ADDRESS_CHARS: usize = 200;
const MAX_TAX_CODE_CHARS: usize = 20;
const MAX_LOCATION_CODE_CHARS: usize = 20;
const MAX_LOCATION_NAME_CHARS: usize = 100;
const LAST_DAY_START_MIN: u16 = 23 * 60 + 59;
const CLUB_RECORD_ID: &str = "1";

pub fn routes() -> Router<AppState> {
    Router::new().route(paths::ADMIN_CLUB, get(get_club).put(put_club))
}

async fn get_club(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<ClubSettings>> {
    actor.require(perm::CAIDAT_THONGTIN)?;
    let club = state.catalog.read().await.club.clone();
    Ok(Json(club))
}

async fn put_club(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(settings): Json<ClubSettings>,
) -> ApiResult<Json<ClubSettings>> {
    actor.require(perm::CAIDAT_THONGTIN)?;
    let edit = ClubEdit {
        actor_id: actor.id,
        settings: normalize_club(settings)?,
        source: client.ip().to_string(),
    };
    run_to_completion(change_club(state, edit)).await.map(Json)
}

struct ClubEdit {
    actor_id: Id,
    settings: ClubSettings,
    source: String,
}

async fn change_club(state: AppState, edit: ClubEdit) -> ApiResult<ClubSettings> {
    commit_catalog_outcome(&state, move |tx| {
        let stored = catalog::find_club(tx)?;
        let saved = ClubSettings {
            tz_offset_min: stored.tz_offset_min,
            ..edit.settings
        };
        if saved == stored {
            return Ok(CatalogOutcome::Unchanged(saved));
        }
        catalog::save_club(tx, &saved)?;
        audit::record(
            tx,
            &AuditEntry {
                actor_id: Some(edit.actor_id),
                action: actions::DATA_EDIT,
                table_name: tables::CLUB,
                record_id: String::from(CLUB_RECORD_ID),
                description: String::from("Sửa thông tin quán"),
                source: edit.source,
            },
        )?;
        Ok(CatalogOutcome::Changed(saved))
    })
    .await
}

fn normalize_club(settings: ClubSettings) -> ApiResult<ClubSettings> {
    let name = trim_within(&settings.name, MAX_NAME_CHARS, "Tên quán")?;
    if name.is_empty() {
        return Err(ApiError::invalid_input("Vui lòng nhập tên quán"));
    }
    check_percents(&settings)?;
    if settings.business_day_start_min > LAST_DAY_START_MIN {
        return Err(ApiError::invalid_input(
            "Giờ bắt đầu ngày kinh doanh phải từ 00:00 đến 23:59",
        ));
    }
    Ok(ClubSettings {
        name,
        hotline: trim_within(&settings.hotline, MAX_HOTLINE_CHARS, "Hotline")?,
        address: trim_within(&settings.address, MAX_ADDRESS_CHARS, "Địa chỉ")?,
        tax_code: trim_within(&settings.tax_code, MAX_TAX_CODE_CHARS, "Mã số thuế")?,
        location_code: trim_within(
            &settings.location_code,
            MAX_LOCATION_CODE_CHARS,
            "Mã địa điểm kinh doanh",
        )?,
        location_name: trim_within(
            &settings.location_name,
            MAX_LOCATION_NAME_CHARS,
            "Tên địa điểm kinh doanh",
        )?,
        ..settings
    })
}

fn check_percents(settings: &ClubSettings) -> ApiResult<()> {
    let percents = [
        (settings.vat_game_pct, "VAT giờ"),
        (settings.vat_product_pct, "VAT đồ"),
        (settings.fee_game_pct, "Phí dịch vụ giờ"),
        (settings.fee_product_pct, "Phí dịch vụ đồ"),
    ];
    for (percent, label) in percents {
        check_percent(percent, label)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed_club() -> ClubSettings {
        ClubSettings {
            name: String::from("  CLB Bi-a Mẫu "),
            hotline: String::from(" 0900 000 000 "),
            address: String::from(" 1 Đường A "),
            tax_code: String::from(" 0312345678 "),
            location_code: String::from(" 001 "),
            location_name: String::from(" Quán chính "),
            vat_game_pct: 8,
            ..ClubSettings::default()
        }
    }

    fn problem_of(settings: ClubSettings) -> Option<String> {
        normalize_club(settings).err().map(|error| error.message)
    }

    #[test]
    fn the_text_fields_are_trimmed_and_the_rest_is_kept() {
        assert_eq!(
            normalize_club(typed_club()),
            Ok(ClubSettings {
                name: String::from("CLB Bi-a Mẫu"),
                hotline: String::from("0900 000 000"),
                address: String::from("1 Đường A"),
                tax_code: String::from("0312345678"),
                location_code: String::from("001"),
                location_name: String::from("Quán chính"),
                vat_game_pct: 8,
                ..ClubSettings::default()
            })
        );
    }

    #[test]
    fn the_name_is_required() {
        assert_eq!(
            problem_of(ClubSettings {
                name: String::from("   "),
                ..typed_club()
            }),
            Some(String::from("Vui lòng nhập tên quán"))
        );
    }

    #[test]
    fn a_text_field_over_its_limit_is_refused_by_name() {
        assert_eq!(
            problem_of(ClubSettings {
                hotline: "9".repeat(31),
                ..typed_club()
            }),
            Some(String::from("Hotline tối đa 30 ký tự"))
        );
    }

    #[test]
    fn a_percent_over_one_hundred_is_refused_by_name() {
        assert_eq!(
            [
                ClubSettings {
                    vat_game_pct: 101,
                    ..typed_club()
                },
                ClubSettings {
                    vat_product_pct: 101,
                    ..typed_club()
                },
                ClubSettings {
                    fee_game_pct: 101,
                    ..typed_club()
                },
                ClubSettings {
                    fee_product_pct: 101,
                    ..typed_club()
                },
            ]
            .map(problem_of),
            [
                Some(String::from("VAT giờ phải từ 0 đến 100 %")),
                Some(String::from("VAT đồ phải từ 0 đến 100 %")),
                Some(String::from("Phí dịch vụ giờ phải từ 0 đến 100 %")),
                Some(String::from("Phí dịch vụ đồ phải từ 0 đến 100 %")),
            ]
        );
    }

    #[test]
    fn one_hundred_percent_and_the_last_minute_of_the_day_are_allowed() {
        assert_eq!(
            problem_of(ClubSettings {
                fee_game_pct: 100,
                business_day_start_min: 23 * 60 + 59,
                ..typed_club()
            }),
            None
        );
    }

    #[test]
    fn a_day_start_past_23_59_is_refused() {
        assert_eq!(
            problem_of(ClubSettings {
                business_day_start_min: 24 * 60,
                ..typed_club()
            }),
            Some(String::from(
                "Giờ bắt đầu ngày kinh doanh phải từ 00:00 đến 23:59"
            ))
        );
    }
}
