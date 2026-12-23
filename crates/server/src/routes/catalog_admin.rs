use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::StatusCode;
use axum::routing::{post, put};
use axum::{Json, Router};
use bia_core::catalog::{
    MAX_CATALOG_NAME_CHARS, PriceBand, PriceBandForm, Table, TableForm, TableType, TableTypeForm,
};
use bia_core::clock::format_minute_of_day;
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::pricing::MINUTES_PER_DAY;
use bia_core::sync::paths;
use rusqlite::Transaction;

use super::admin_edit::{
    AdminCaller, Change, Edit, describe_amount, describe_edit, find_or_not_found,
};
use super::input::{check_amount, check_hex_color, require_text};
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::catalog_change::{CatalogOutcome, commit_catalog_change, commit_catalog_outcome};
use crate::error::{ApiError, ApiResult, codes};
use crate::store::audit::{actions, tables};
use crate::store::catalog;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::ADMIN_TABLE_TYPES, post(post_table_type))
        .route(
            paths::ADMIN_TABLE_TYPE,
            put(put_table_type).delete(delete_table_type),
        )
        .route(paths::ADMIN_TABLES, post(post_table))
        .route(paths::ADMIN_TABLE, put(put_table).delete(delete_table))
        .route(paths::ADMIN_PRICE_BANDS, post(post_price_band))
        .route(
            paths::ADMIN_PRICE_BAND,
            put(put_price_band).delete(delete_price_band),
        )
}

async fn post_table_type(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<TableTypeForm>,
) -> ApiResult<(StatusCode, Json<TableType>)> {
    actor.require(perm::CAIDAT_LOAIBAN)?;
    let form = validate_table_type_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    let created = run_to_completion(add_table_type(state, caller, form)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_table_type(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(table_type_id): Path<Id>,
    Json(form): Json<TableTypeForm>,
) -> ApiResult<Json<TableType>> {
    actor.require(perm::CAIDAT_LOAIBAN)?;
    let form = validate_table_type_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(change_table_type(state, caller, table_type_id, form))
        .await
        .map(Json)
}

async fn delete_table_type(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(table_type_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::CAIDAT_LOAIBAN)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_table_type(state, caller, table_type_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn post_table(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<TableForm>,
) -> ApiResult<(StatusCode, Json<Table>)> {
    actor.require(perm::CAIDAT_BAN)?;
    let form = validate_table_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    let created = run_to_completion(add_table(state, caller, form)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_table(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(table_id): Path<Id>,
    Json(form): Json<TableForm>,
) -> ApiResult<Json<Table>> {
    actor.require(perm::CAIDAT_BAN)?;
    let form = validate_table_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(change_table(state, caller, table_id, form))
        .await
        .map(Json)
}

async fn delete_table(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(table_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::CAIDAT_BAN)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_table(state, caller, table_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn post_price_band(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<PriceBandForm>,
) -> ApiResult<(StatusCode, Json<PriceBand>)> {
    actor.require(perm::CAIDAT_GIAGIO)?;
    let form = validate_price_band_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    let created = run_to_completion(add_price_band(state, caller, form)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_price_band(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(band_id): Path<Id>,
    Json(form): Json<PriceBandForm>,
) -> ApiResult<Json<PriceBand>> {
    actor.require(perm::CAIDAT_GIAGIO)?;
    let form = validate_price_band_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(change_price_band(state, caller, band_id, form))
        .await
        .map(Json)
}

async fn delete_price_band(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(band_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::CAIDAT_GIAGIO)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_price_band(state, caller, band_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn validate_table_type_form(form: TableTypeForm) -> ApiResult<TableTypeForm> {
    Ok(TableTypeForm {
        name: require_text(&form.name, MAX_CATALOG_NAME_CHARS, "Tên loại bàn")?,
    })
}

fn validate_table_form(form: TableForm) -> ApiResult<TableForm> {
    check_hex_color(&form.color, "Màu nền")?;
    check_amount(form.price_per_minute, "Giá mặc định mỗi phút")?;
    Ok(TableForm {
        name: require_text(&form.name, MAX_CATALOG_NAME_CHARS, "Tên bàn")?,
        ..form
    })
}

fn validate_price_band_form(form: PriceBandForm) -> ApiResult<PriceBandForm> {
    if form.start_min >= MINUTES_PER_DAY || form.end_min >= MINUTES_PER_DAY {
        return Err(ApiError::invalid_input(
            "Giờ bắt đầu và giờ kết thúc phải nằm trong ngày (00:00 đến 23:59)",
        ));
    }
    if form.days == 0 {
        return Err(ApiError::invalid_input("Chọn ít nhất một ngày áp dụng"));
    }
    if form.days > PriceBand::EVERY_DAY {
        return Err(ApiError::invalid_input("Ngày áp dụng không hợp lệ"));
    }
    check_amount(form.price_per_minute, "Giá mỗi phút")?;
    Ok(form)
}

async fn add_table_type(
    state: AppState,
    caller: AdminCaller,
    form: TableTypeForm,
) -> ApiResult<TableType> {
    commit_catalog_change(&state, move |tx| {
        let table_type = form.into_table_type(Id::new_v7(), catalog::next_table_type_sort(tx)?);
        catalog::insert_table_type(tx, &table_type)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_ADD,
                table_name: tables::TABLE_TYPES,
                record_id: table_type.id.to_string(),
                description: format!("Thêm loại bàn {}", table_type.name),
            },
        )?;
        Ok(table_type)
    })
    .await
}

async fn change_table_type(
    state: AppState,
    caller: AdminCaller,
    table_type_id: Id,
    form: TableTypeForm,
) -> ApiResult<TableType> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_table_type(tx, &table_type_id)?, "loại bàn")?;
        let updated = form.into_table_type(current.id.clone(), current.sort);
        caller.commit_edit(
            tx,
            Edit {
                table_name: tables::TABLE_TYPES,
                record_id: &table_type_id,
                current: &current,
                updated,
                write: catalog::update_table_type,
                describe: describe_table_type_change,
            },
        )
    })
    .await
}

async fn remove_table_type(
    state: AppState,
    caller: AdminCaller,
    table_type_id: Id,
) -> ApiResult<()> {
    commit_catalog_change(&state, move |tx| {
        let current = find_or_not_found(catalog::find_table_type(tx, &table_type_id)?, "loại bàn")?;
        if catalog::has_tables_of_type(tx, &table_type_id)? {
            return Err(ApiError::conflict(
                codes::IN_USE,
                "Loại bàn còn bàn đang dùng, không thể xóa",
            ));
        }
        catalog::delete_table_type(tx, &table_type_id)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_DELETE,
                table_name: tables::TABLE_TYPES,
                record_id: table_type_id.to_string(),
                description: format!("Xóa loại bàn {}", current.name),
            },
        )
    })
    .await
}

async fn add_table(state: AppState, caller: AdminCaller, form: TableForm) -> ApiResult<Table> {
    commit_catalog_change(&state, move |tx| {
        check_table_type_exists(tx, &form.type_id)?;
        let table = form.into_table(Id::new_v7(), catalog::next_table_sort(tx)?);
        catalog::insert_table(tx, &table)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_ADD,
                table_name: tables::TABLES,
                record_id: table.id.to_string(),
                description: format!(
                    "Thêm bàn {} ({} mỗi phút)",
                    table.name,
                    describe_amount(table.price_per_minute)
                ),
            },
        )?;
        Ok(table)
    })
    .await
}

async fn change_table(
    state: AppState,
    caller: AdminCaller,
    table_id: Id,
    form: TableForm,
) -> ApiResult<Table> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_table(tx, &table_id)?, "bàn")?;
        let updated = form.into_table(current.id.clone(), current.sort);
        if current.active && !updated.active {
            check_table_has_no_open_session(tx, &table_id, "Bàn đang có đơn, không thể tắt")?;
        }
        check_table_type_exists(tx, &updated.type_id)?;
        caller.commit_edit(
            tx,
            Edit {
                table_name: tables::TABLES,
                record_id: &table_id,
                current: &current,
                updated,
                write: catalog::update_table,
                describe: describe_table_change,
            },
        )
    })
    .await
}

async fn remove_table(state: AppState, caller: AdminCaller, table_id: Id) -> ApiResult<()> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_table(tx, &table_id)?, "bàn")?;
        check_table_has_no_open_session(tx, &table_id, "Bàn đang có đơn, không thể xóa")?;
        let has_history = catalog::has_table_history(tx, &table_id)?;
        if has_history && !current.active {
            return Ok(CatalogOutcome::Unchanged(()));
        }
        let removal = if has_history {
            catalog::set_table_active(tx, &table_id, false)?;
            "Ẩn"
        } else {
            catalog::delete_table(tx, &table_id)?;
            "Xóa"
        };
        caller.record(
            tx,
            Change {
                action: actions::DATA_DELETE,
                table_name: tables::TABLES,
                record_id: table_id.to_string(),
                description: format!("{removal} bàn {}", current.name),
            },
        )?;
        Ok(CatalogOutcome::Changed(()))
    })
    .await
}

async fn add_price_band(
    state: AppState,
    caller: AdminCaller,
    form: PriceBandForm,
) -> ApiResult<PriceBand> {
    commit_catalog_change(&state, move |tx| {
        let table_type = check_table_type_exists(tx, &form.table_type_id)?;
        let band = form.into_band(Id::new_v7());
        catalog::insert_price_band(tx, &band)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_ADD,
                table_name: tables::PRICE_BANDS,
                record_id: band.id.to_string(),
                description: format!(
                    "Thêm khung giờ giá {} của loại bàn {}",
                    describe_band(&band),
                    table_type.name
                ),
            },
        )?;
        Ok(band)
    })
    .await
}

async fn change_price_band(
    state: AppState,
    caller: AdminCaller,
    band_id: Id,
    form: PriceBandForm,
) -> ApiResult<PriceBand> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_price_band(tx, &band_id)?, "khung giờ giá")?;
        check_table_type_exists(tx, &form.table_type_id)?;
        let updated = form.into_band(current.id.clone());
        caller.commit_edit(
            tx,
            Edit {
                table_name: tables::PRICE_BANDS,
                record_id: &band_id,
                current: &current,
                updated,
                write: catalog::update_price_band,
                describe: describe_price_band_change,
            },
        )
    })
    .await
}

async fn remove_price_band(state: AppState, caller: AdminCaller, band_id: Id) -> ApiResult<()> {
    commit_catalog_change(&state, move |tx| {
        let current = find_or_not_found(catalog::find_price_band(tx, &band_id)?, "khung giờ giá")?;
        catalog::delete_price_band(tx, &band_id)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_DELETE,
                table_name: tables::PRICE_BANDS,
                record_id: band_id.to_string(),
                description: format!("Xóa khung giờ giá {}", describe_band(&current)),
            },
        )
    })
    .await
}

fn check_table_type_exists(tx: &Transaction, table_type_id: &Id) -> ApiResult<TableType> {
    catalog::find_table_type(tx, table_type_id)?
        .ok_or_else(|| ApiError::invalid_input("Loại bàn không tồn tại"))
}

fn check_table_has_no_open_session(
    tx: &Transaction,
    table_id: &Id,
    refusal: &'static str,
) -> ApiResult<()> {
    if catalog::has_open_session(tx, table_id)? {
        return Err(ApiError::conflict(codes::IN_USE, refusal));
    }
    Ok(())
}

fn describe_band(band: &PriceBand) -> String {
    let span = if band.start_min == band.end_min {
        String::from("cả ngày")
    } else {
        format!(
            "{} đến {}",
            format_minute_of_day(band.start_min),
            format_minute_of_day(band.end_min)
        )
    };
    format!(
        "{span}, {} mỗi phút",
        describe_amount(band.price_per_minute)
    )
}

fn describe_table_type_change(current: &TableType, updated: &TableType) -> String {
    describe_edit(
        "loại bàn",
        &updated.name,
        vec![(
            true,
            format!("đổi tên \"{}\" → \"{}\"", current.name, updated.name),
        )],
    )
}

fn describe_table_change(current: &Table, updated: &Table) -> String {
    describe_edit(
        "bàn",
        &updated.name,
        vec![
            (
                current.name != updated.name,
                format!("đổi tên \"{}\" → \"{}\"", current.name, updated.name),
            ),
            (
                current.type_id != updated.type_id,
                String::from("đổi loại bàn"),
            ),
            (
                current.price_per_minute != updated.price_per_minute,
                format!(
                    "giá mỗi phút {} → {}",
                    describe_amount(current.price_per_minute),
                    describe_amount(updated.price_per_minute)
                ),
            ),
            (current.color != updated.color, String::from("đổi màu nền")),
            (
                current.active != updated.active,
                String::from(if updated.active { "bật" } else { "tắt" }),
            ),
        ],
    )
}

fn describe_price_band_change(current: &PriceBand, updated: &PriceBand) -> String {
    describe_edit(
        "khung giờ giá",
        &describe_band(updated),
        vec![
            (
                current.table_type_id != updated.table_type_id,
                String::from("đổi loại bàn"),
            ),
            (
                current.start_min != updated.start_min || current.end_min != updated.end_min,
                format!("đổi giờ từ {}", describe_band(current)),
            ),
            (
                current.days != updated.days,
                String::from("đổi ngày áp dụng"),
            ),
            (
                current.price_per_minute != updated.price_per_minute,
                format!(
                    "giá mỗi phút {} → {}",
                    describe_amount(current.price_per_minute),
                    describe_amount(updated.price_per_minute)
                ),
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed_table_form() -> TableForm {
        TableForm {
            name: String::from("  Bàn 9 "),
            type_id: Id::from("pool"),
            price_per_minute: 917,
            color: String::from("#2F8F9D"),
            active: true,
        }
    }

    fn morning_band_form() -> PriceBandForm {
        PriceBandForm {
            table_type_id: Id::from("pool"),
            start_min: 480,
            end_min: 720,
            price_per_minute: 484,
            days: PriceBand::EVERY_DAY,
        }
    }

    fn problem_of<T>(result: ApiResult<T>) -> Option<String> {
        result.err().map(|error| error.message)
    }

    #[test]
    fn a_table_type_name_is_trimmed_and_required() {
        assert_eq!(
            validate_table_type_form(TableTypeForm {
                name: String::from(" Lỗ ")
            }),
            Ok(TableTypeForm {
                name: String::from("Lỗ")
            })
        );
        assert_eq!(
            problem_of(validate_table_type_form(TableTypeForm {
                name: String::from(" ")
            })),
            Some(String::from("Vui lòng nhập tên loại bàn"))
        );
    }

    #[test]
    fn a_table_form_is_trimmed_and_keeps_the_rest() {
        assert_eq!(
            validate_table_form(typed_table_form()),
            Ok(TableForm {
                name: String::from("Bàn 9"),
                ..typed_table_form()
            })
        );
    }

    #[test]
    fn a_table_with_no_name_a_negative_price_or_a_bad_color_is_refused_by_field() {
        assert_eq!(
            [
                problem_of(validate_table_form(TableForm {
                    name: String::new(),
                    ..typed_table_form()
                })),
                problem_of(validate_table_form(TableForm {
                    price_per_minute: -1,
                    ..typed_table_form()
                })),
                problem_of(validate_table_form(TableForm {
                    color: String::from("green"),
                    ..typed_table_form()
                })),
            ],
            [
                Some(String::from("Vui lòng nhập tên bàn")),
                Some(String::from("Giá mặc định mỗi phút không được âm")),
                Some(String::from("Màu nền phải có dạng #RRGGBB")),
            ]
        );
    }

    #[test]
    fn a_price_band_inside_the_day_with_a_day_and_a_price_is_accepted() {
        assert_eq!(
            validate_price_band_form(morning_band_form()),
            Ok(morning_band_form())
        );
        assert!(
            validate_price_band_form(PriceBandForm {
                start_min: 1_320,
                end_min: 360,
                days: 0b000_0001,
                ..morning_band_form()
            })
            .is_ok()
        );
    }

    #[test]
    fn a_price_band_outside_the_day_without_a_day_or_with_a_negative_price_is_refused() {
        assert_eq!(
            [
                problem_of(validate_price_band_form(PriceBandForm {
                    start_min: 1_440,
                    ..morning_band_form()
                })),
                problem_of(validate_price_band_form(PriceBandForm {
                    end_min: 2_000,
                    ..morning_band_form()
                })),
                problem_of(validate_price_band_form(PriceBandForm {
                    days: 0,
                    ..morning_band_form()
                })),
                problem_of(validate_price_band_form(PriceBandForm {
                    days: 128,
                    ..morning_band_form()
                })),
                problem_of(validate_price_band_form(PriceBandForm {
                    price_per_minute: -5,
                    ..morning_band_form()
                })),
            ],
            [
                Some(String::from(
                    "Giờ bắt đầu và giờ kết thúc phải nằm trong ngày (00:00 đến 23:59)"
                )),
                Some(String::from(
                    "Giờ bắt đầu và giờ kết thúc phải nằm trong ngày (00:00 đến 23:59)"
                )),
                Some(String::from("Chọn ít nhất một ngày áp dụng")),
                Some(String::from("Ngày áp dụng không hợp lệ")),
                Some(String::from("Giá mỗi phút không được âm")),
            ]
        );
    }

    #[test]
    fn a_band_is_described_by_its_hours_or_as_all_day_with_its_price() {
        let all_day = PriceBand {
            id: Id::from("b-1"),
            start_min: 0,
            end_min: 0,
            ..morning_band_form().into_band(Id::from("b-1"))
        };
        assert_eq!(
            [
                describe_band(&morning_band_form().into_band(Id::from("b-1"))),
                describe_band(&all_day)
            ],
            [
                String::from("08:00 đến 12:00, 484 đ mỗi phút"),
                String::from("cả ngày, 484 đ mỗi phút")
            ]
        );
    }

    #[test]
    fn a_table_edit_lists_each_changed_field() {
        let current = typed_table_form().into_table(Id::from("t-9"), 1);
        let updated = Table {
            name: String::from("Bàn VIP"),
            price_per_minute: 1_000,
            active: false,
            ..current.clone()
        };
        assert_eq!(
            describe_table_change(&current, &updated),
            "Sửa bàn Bàn VIP: đổi tên \"  Bàn 9 \" → \"Bàn VIP\"; \
             giá mỗi phút 917 đ → 1.000 đ; tắt"
        );
    }
}
