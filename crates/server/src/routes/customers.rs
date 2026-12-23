use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use bia_core::catalog::{
    Customer, CustomerForm, CustomerWithSpending, MAX_CUSTOMER_CARD_CODE_CHARS,
    MAX_CUSTOMER_NAME_CHARS, MAX_CUSTOMER_PHONE_CHARS,
};
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::sync::paths;
use bia_core::text;
use rusqlite::Transaction;
use serde::Deserialize;

use super::input::{check_percent, trim_within};
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::catalog_change::{CatalogOutcome, commit_catalog_change, commit_catalog_outcome};
use crate::error::{ApiError, ApiResult, codes};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::{catalog, sales};

#[derive(Debug, Deserialize)]
struct CustomerSearch {
    #[serde(default)]
    q: String,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            paths::ADMIN_CUSTOMERS,
            get(list_customers).post(post_customer),
        )
        .route(
            paths::ADMIN_CUSTOMER,
            put(put_customer).delete(delete_customer),
        )
}

async fn list_customers(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(search): Query<CustomerSearch>,
) -> ApiResult<Json<Vec<CustomerWithSpending>>> {
    actor.require(perm::KHACHHANG_XEM)?;
    let query = text::fold(&search.q);
    let found: Vec<Customer> = state
        .catalog
        .read()
        .await
        .customers
        .iter()
        .filter(|customer| customer.active && customer.matches_search(&query))
        .cloned()
        .collect();
    let spent = state
        .db
        .call(|conn| sales::find_spent_by_customer(conn))
        .await?;
    Ok(Json(
        found
            .into_iter()
            .map(|customer| CustomerWithSpending {
                total_spent: spent.get(&customer.id).copied().unwrap_or_default(),
                customer,
            })
            .collect(),
    ))
}

async fn post_customer(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<CustomerForm>,
) -> ApiResult<(StatusCode, Json<Customer>)> {
    actor.require(perm::KHACHHANG_SUA)?;
    let creation = CustomerCreation {
        actor_id: actor.id,
        form: validate_form(form)?,
        source: client.ip().to_string(),
    };
    let created = run_to_completion(add_customer(state, creation)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_customer(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(customer_id): Path<Id>,
    Json(form): Json<CustomerForm>,
) -> ApiResult<Json<Customer>> {
    actor.require(perm::KHACHHANG_SUA)?;
    let edit = CustomerEdit {
        actor_id: actor.id,
        customer_id,
        form: validate_form(form)?,
        source: client.ip().to_string(),
    };
    run_to_completion(change_customer(state, edit))
        .await
        .map(Json)
}

async fn delete_customer(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(customer_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::KHACHHANG_XOA)?;
    let removal = CustomerRemoval {
        actor_id: actor.id,
        customer_id,
        source: client.ip().to_string(),
    };
    run_to_completion(hide_customer(state, removal)).await?;
    Ok(StatusCode::NO_CONTENT)
}

struct CustomerCreation {
    actor_id: Id,
    form: CustomerForm,
    source: String,
}

struct CustomerEdit {
    actor_id: Id,
    customer_id: Id,
    form: CustomerForm,
    source: String,
}

struct CustomerRemoval {
    actor_id: Id,
    customer_id: Id,
    source: String,
}

fn validate_form(form: CustomerForm) -> ApiResult<CustomerForm> {
    let required_texts = [
        (
            trim_within(&form.name, MAX_CUSTOMER_NAME_CHARS, "Họ và tên")?,
            "họ và tên",
        ),
        (
            trim_within(&form.card_code, MAX_CUSTOMER_CARD_CODE_CHARS, "Mã thẻ từ")?,
            "mã thẻ từ",
        ),
        (
            trim_within(&form.phone, MAX_CUSTOMER_PHONE_CHARS, "Số điện thoại")?,
            "số điện thoại",
        ),
    ];
    if let Some((_, label)) = required_texts.iter().find(|(text, _)| text.is_empty()) {
        return Err(ApiError::invalid_input(format!("Vui lòng nhập {label}")));
    }
    check_percent(form.discount_game_pct, "Giảm giờ")?;
    check_percent(form.discount_product_pct, "Giảm đồ")?;
    check_percent(form.accumulate_pct, "Tích lũy")?;
    let [(name, _), (card_code, _), (phone, _)] = required_texts;
    Ok(CustomerForm {
        name,
        card_code,
        phone,
        ..form
    })
}

async fn add_customer(state: AppState, creation: CustomerCreation) -> ApiResult<Customer> {
    commit_catalog_change(&state, move |tx| {
        let customer = creation.form.into_customer(Id::new_v7());
        check_card_code_is_free(tx, &customer)?;
        catalog::upsert_customer(tx, &customer)?;
        audit::record(
            tx,
            &AuditEntry {
                actor_id: Some(creation.actor_id),
                action: actions::DATA_ADD,
                table_name: tables::CUSTOMERS,
                record_id: customer.id.to_string(),
                description: format!(
                    "Thêm khách hàng {} (thẻ {})",
                    customer.name, customer.card_code
                ),
                source: creation.source,
            },
        )?;
        Ok(customer)
    })
    .await
}

async fn change_customer(state: AppState, edit: CustomerEdit) -> ApiResult<Customer> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_active_customer(tx, &edit.customer_id)?;
        let updated = edit.form.into_customer(current.id.clone());
        if updated == current {
            return Ok(CatalogOutcome::Unchanged(updated));
        }
        check_card_code_is_free(tx, &updated)?;
        catalog::upsert_customer(tx, &updated)?;
        if let Some(description) = describe_customer_change(&current, &updated) {
            audit::record(
                tx,
                &AuditEntry {
                    actor_id: Some(edit.actor_id),
                    action: actions::DATA_EDIT,
                    table_name: tables::CUSTOMERS,
                    record_id: updated.id.to_string(),
                    description,
                    source: edit.source,
                },
            )?;
        }
        Ok(CatalogOutcome::Changed(updated))
    })
    .await
}

async fn hide_customer(state: AppState, removal: CustomerRemoval) -> ApiResult<()> {
    commit_catalog_change(&state, move |tx| {
        let current = find_active_customer(tx, &removal.customer_id)?;
        catalog::set_customer_active(tx, &current.id, false)?;
        audit::record(
            tx,
            &AuditEntry {
                actor_id: Some(removal.actor_id),
                action: actions::DATA_DELETE,
                table_name: tables::CUSTOMERS,
                record_id: current.id.to_string(),
                description: format!("Ẩn khách hàng {} (thẻ {})", current.name, current.card_code),
                source: removal.source,
            },
        )?;
        Ok(())
    })
    .await
}

fn find_active_customer(tx: &Transaction, customer_id: &Id) -> ApiResult<Customer> {
    catalog::find_customer(tx, customer_id)?
        .filter(|customer| customer.active)
        .ok_or_else(|| ApiError::not_found("Không tìm thấy khách hàng"))
}

fn check_card_code_is_free(tx: &Transaction, customer: &Customer) -> ApiResult<()> {
    if catalog::is_card_code_taken(tx, &customer.card_code, &customer.id)? {
        return Err(ApiError::conflict(
            codes::CARD_CODE_TAKEN,
            "Mã thẻ này đã có người dùng",
        ));
    }
    Ok(())
}

fn describe_customer_change(current: &Customer, updated: &Customer) -> Option<String> {
    let changes = [
        (
            current.name != updated.name,
            format!("đổi tên \"{}\" → \"{}\"", current.name, updated.name),
        ),
        (
            current.card_code != updated.card_code,
            format!("đổi mã thẻ {} → {}", current.card_code, updated.card_code),
        ),
        (
            current.phone != updated.phone,
            String::from("đổi số điện thoại"),
        ),
        (
            current.birth_date != updated.birth_date,
            String::from("đổi ngày sinh"),
        ),
        (
            current.discount_game_pct != updated.discount_game_pct,
            format!(
                "giảm giờ {} % → {} %",
                current.discount_game_pct, updated.discount_game_pct
            ),
        ),
        (
            current.discount_product_pct != updated.discount_product_pct,
            format!(
                "giảm đồ {} % → {} %",
                current.discount_product_pct, updated.discount_product_pct
            ),
        ),
        (
            current.accumulate_pct != updated.accumulate_pct,
            format!(
                "tích lũy {} % → {} %",
                current.accumulate_pct, updated.accumulate_pct
            ),
        ),
    ];
    let parts: Vec<String> = changes
        .into_iter()
        .filter_map(|(is_changed, part)| is_changed.then_some(part))
        .collect();
    (!parts.is_empty()).then(|| format!("Sửa khách hàng {}: {}", updated.name, parts.join("; ")))
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn typed_form() -> CustomerForm {
        CustomerForm {
            name: String::from("  Nguyễn Văn Lân "),
            card_code: String::from(" TV-07 "),
            phone: String::from(" 0912345678 "),
            birth_date: NaiveDate::from_ymd_opt(1990, 5, 17),
            discount_game_pct: 10,
            discount_product_pct: 5,
            accumulate_pct: 2,
        }
    }

    fn problem_of(form: CustomerForm) -> Option<String> {
        validate_form(form).err().map(|error| error.message)
    }

    fn lan() -> Customer {
        CustomerForm {
            name: String::from("Nguyễn Văn Lân"),
            card_code: String::from("TV-07"),
            phone: String::from("0912345678"),
            ..typed_form()
        }
        .into_customer(Id::from("k-7"))
    }

    #[test]
    fn the_texts_are_trimmed_and_the_rest_is_kept() {
        assert_eq!(
            validate_form(typed_form()),
            Ok(CustomerForm {
                name: String::from("Nguyễn Văn Lân"),
                card_code: String::from("TV-07"),
                phone: String::from("0912345678"),
                ..typed_form()
            })
        );
    }

    #[test]
    fn the_name_the_card_code_and_the_phone_are_required() {
        assert_eq!(
            [
                problem_of(CustomerForm {
                    name: String::from("  "),
                    ..typed_form()
                }),
                problem_of(CustomerForm {
                    card_code: String::new(),
                    ..typed_form()
                }),
                problem_of(CustomerForm {
                    phone: String::from(" "),
                    ..typed_form()
                }),
            ],
            [
                Some(String::from("Vui lòng nhập họ và tên")),
                Some(String::from("Vui lòng nhập mã thẻ từ")),
                Some(String::from("Vui lòng nhập số điện thoại")),
            ]
        );
    }

    #[test]
    fn a_text_over_its_limit_is_refused_by_name() {
        assert_eq!(
            problem_of(CustomerForm {
                name: "A".repeat(101),
                ..typed_form()
            }),
            Some(String::from("Họ và tên tối đa 100 ký tự"))
        );
    }

    #[test]
    fn a_percent_over_one_hundred_is_refused_by_name() {
        assert_eq!(
            [
                problem_of(CustomerForm {
                    discount_game_pct: 101,
                    ..typed_form()
                }),
                problem_of(CustomerForm {
                    discount_product_pct: 101,
                    ..typed_form()
                }),
                problem_of(CustomerForm {
                    accumulate_pct: 101,
                    ..typed_form()
                }),
            ],
            [
                Some(String::from("Giảm giờ phải từ 0 đến 100 %")),
                Some(String::from("Giảm đồ phải từ 0 đến 100 %")),
                Some(String::from("Tích lũy phải từ 0 đến 100 %")),
            ]
        );
    }

    #[test]
    fn an_edit_lists_each_changed_field_and_keeps_the_phone_out_of_the_log() {
        let updated = Customer {
            name: String::from("Lân Nguyễn"),
            phone: String::from("0999999999"),
            discount_game_pct: 15,
            ..lan()
        };
        assert_eq!(
            describe_customer_change(&lan(), &updated),
            Some(String::from(
                "Sửa khách hàng Lân Nguyễn: đổi tên \"Nguyễn Văn Lân\" → \"Lân Nguyễn\"; \
                 đổi số điện thoại; giảm giờ 10 % → 15 %"
            ))
        );
    }

    #[test]
    fn an_edit_that_changes_nothing_has_nothing_to_log() {
        assert_eq!(describe_customer_change(&lan(), &lan()), None);
    }
}
