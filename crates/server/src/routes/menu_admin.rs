use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::StatusCode;
use axum::routing::{post, put};
use axum::{Json, Router};
use bia_core::catalog::{
    Category, CategoryForm, MAX_CATALOG_NAME_CHARS, Product, ProductForm, PromoKind, Promotion,
    PromotionForm, Unit, UnitForm, describe_percent_problem,
};
use bia_core::ids::Id;
use bia_core::money::Vnd;
use bia_core::perm;
use bia_core::sync::paths;
use rusqlite::Transaction;

use super::admin_edit::{
    AdminCaller, Change, Edit, describe_amount, describe_edit, find_or_not_found,
};
use super::authority;
use super::input::{check_amount, check_percent, require_text, trim_within};
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::catalog_change::{CatalogOutcome, commit_catalog_change, commit_catalog_outcome};
use crate::error::{ApiError, ApiResult, codes};
use crate::store::audit::{actions, tables};
use crate::store::catalog;

const MAX_PRINT_AREA_CHARS: usize = 50;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::ADMIN_CATEGORIES, post(post_category))
        .route(
            paths::ADMIN_CATEGORY,
            put(put_category).delete(delete_category),
        )
        .route(paths::ADMIN_UNITS, post(post_unit))
        .route(paths::ADMIN_UNIT, put(put_unit).delete(delete_unit))
        .route(paths::ADMIN_PRODUCTS, post(post_product))
        .route(
            paths::ADMIN_PRODUCT,
            put(put_product).delete(delete_product),
        )
        .route(paths::ADMIN_PROMOTIONS, post(post_promotion))
        .route(
            paths::ADMIN_PROMOTION,
            put(put_promotion).delete(delete_promotion),
        )
}

struct ProductCreation {
    caller: AdminCaller,
    form: ProductForm,
    may_set_price: bool,
}

struct ProductEdit {
    caller: AdminCaller,
    product_id: Id,
    form: ProductForm,
    may_change_price: bool,
}

async fn post_category(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<CategoryForm>,
) -> ApiResult<(StatusCode, Json<Category>)> {
    actor.require(perm::THUCDON_DANHMUC)?;
    let form = validate_category_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    let created = run_to_completion(add_category(state, caller, form)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_category(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(category_id): Path<Id>,
    Json(form): Json<CategoryForm>,
) -> ApiResult<Json<Category>> {
    actor.require(perm::THUCDON_DANHMUC)?;
    let form = validate_category_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(change_category(state, caller, category_id, form))
        .await
        .map(Json)
}

async fn delete_category(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(category_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::THUCDON_DANHMUC)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_category(state, caller, category_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn post_unit(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<UnitForm>,
) -> ApiResult<(StatusCode, Json<Unit>)> {
    actor.require(perm::THUCDON_DONVI)?;
    let form = validate_unit_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    let created = run_to_completion(add_unit(state, caller, form)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_unit(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(unit_id): Path<Id>,
    Json(form): Json<UnitForm>,
) -> ApiResult<Json<Unit>> {
    actor.require(perm::THUCDON_DONVI)?;
    let form = validate_unit_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(change_unit(state, caller, unit_id, form))
        .await
        .map(Json)
}

async fn delete_unit(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(unit_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::THUCDON_DONVI)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_unit(state, caller, unit_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn post_product(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<ProductForm>,
) -> ApiResult<(StatusCode, Json<Product>)> {
    actor.require(perm::THUCDON_SANPHAM_SUA)?;
    let creation = ProductCreation {
        caller: AdminCaller::new(&actor, client),
        form: validate_product_form(form)?,
        may_set_price: actor.perms.has(perm::THUCDON_SANPHAM_GIA),
    };
    let created = run_to_completion(add_product(state, creation)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_product(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(product_id): Path<Id>,
    Json(form): Json<ProductForm>,
) -> ApiResult<Json<Product>> {
    actor.require(perm::THUCDON_SANPHAM_SUA)?;
    let edit = ProductEdit {
        caller: AdminCaller::new(&actor, client),
        product_id,
        form: validate_product_form(form)?,
        may_change_price: actor.perms.has(perm::THUCDON_SANPHAM_GIA),
    };
    run_to_completion(change_product(state, edit))
        .await
        .map(Json)
}

async fn delete_product(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(product_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::THUCDON_SANPHAM_XOA)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_product(state, caller, product_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn post_promotion(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<PromotionForm>,
) -> ApiResult<(StatusCode, Json<Promotion>)> {
    actor.require(perm::CAIDAT_GIAMGIA)?;
    let form = validate_promotion_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    let created = run_to_completion(add_promotion(state, caller, form)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_promotion(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(promotion_id): Path<Id>,
    Json(form): Json<PromotionForm>,
) -> ApiResult<Json<Promotion>> {
    actor.require(perm::CAIDAT_GIAMGIA)?;
    let form = validate_promotion_form(form)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(change_promotion(state, caller, promotion_id, form))
        .await
        .map(Json)
}

async fn delete_promotion(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(promotion_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::CAIDAT_GIAMGIA)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_promotion(state, caller, promotion_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn validate_category_form(form: CategoryForm) -> ApiResult<CategoryForm> {
    Ok(CategoryForm {
        name: require_text(&form.name, MAX_CATALOG_NAME_CHARS, "Tên danh mục")?,
    })
}

fn validate_unit_form(form: UnitForm) -> ApiResult<UnitForm> {
    Ok(UnitForm {
        name: require_text(&form.name, MAX_CATALOG_NAME_CHARS, "Tên đơn vị")?,
    })
}

fn validate_product_form(form: ProductForm) -> ApiResult<ProductForm> {
    let name = require_text(&form.name, MAX_CATALOG_NAME_CHARS, "Tên món")?;
    let unit = require_text(&form.unit, MAX_CATALOG_NAME_CHARS, "Đơn vị")?;
    let print_area = trim_within(&form.print_area, MAX_PRINT_AREA_CHARS, "Khu vực in")?;
    check_amount(form.price, "Giá bán")?;
    check_amount(form.cost_price, "Giá vốn")?;
    if let Some(special_price) = form.special_price {
        check_amount(special_price, "Giá đặc biệt")?;
    }
    if let Some(vat_pct) = form.vat_pct {
        check_percent(vat_pct, "VAT")?;
    }
    Ok(ProductForm {
        name,
        unit,
        print_area,
        ..form
    })
}

fn validate_promotion_form(form: PromotionForm) -> ApiResult<PromotionForm> {
    let name = require_text(&form.name, MAX_CATALOG_NAME_CHARS, "Tên khuyến mãi")?;
    if form.starts_at >= form.ends_at {
        return Err(ApiError::invalid_input(
            "Thời gian bắt đầu phải trước thời gian kết thúc",
        ));
    }
    check_amount(form.game_value, "Giá trị giờ")?;
    check_amount(form.product_value, "Giá trị đồ")?;
    if form.kind == PromoKind::Percent {
        check_promotion_percent(form.game_value, "Giá trị giờ")?;
        check_promotion_percent(form.product_value, "Giá trị đồ")?;
    }
    Ok(PromotionForm { name, ..form })
}

fn check_promotion_percent(value: i64, label: &str) -> ApiResult<()> {
    let percent = u32::try_from(value).unwrap_or(u32::MAX);
    match describe_percent_problem(label, percent) {
        Some(problem) => Err(ApiError::invalid_input(problem)),
        None => Ok(()),
    }
}

async fn add_category(
    state: AppState,
    caller: AdminCaller,
    form: CategoryForm,
) -> ApiResult<Category> {
    commit_catalog_change(&state, move |tx| {
        let category = form.into_category(Id::new_v7(), catalog::next_category_sort(tx)?);
        catalog::insert_category(tx, &category)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_ADD,
                table_name: tables::CATEGORIES,
                record_id: category.id.to_string(),
                description: format!("Thêm danh mục {}", category.name),
            },
        )?;
        Ok(category)
    })
    .await
}

async fn change_category(
    state: AppState,
    caller: AdminCaller,
    category_id: Id,
    form: CategoryForm,
) -> ApiResult<Category> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_category(tx, &category_id)?, "danh mục")?;
        let updated = form.into_category(current.id.clone(), current.sort);
        caller.commit_edit(
            tx,
            Edit {
                table_name: tables::CATEGORIES,
                record_id: &category_id,
                current: &current,
                updated,
                write: catalog::update_category,
                describe: describe_category_change,
            },
        )
    })
    .await
}

async fn remove_category(state: AppState, caller: AdminCaller, category_id: Id) -> ApiResult<()> {
    commit_catalog_change(&state, move |tx| {
        let current = find_or_not_found(catalog::find_category(tx, &category_id)?, "danh mục")?;
        if catalog::has_products_in_category(tx, &category_id)? {
            return Err(ApiError::conflict(
                codes::IN_USE,
                "Danh mục còn món, không thể xóa",
            ));
        }
        catalog::delete_category(tx, &category_id)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_DELETE,
                table_name: tables::CATEGORIES,
                record_id: category_id.to_string(),
                description: format!("Xóa danh mục {}", current.name),
            },
        )
    })
    .await
}

async fn add_unit(state: AppState, caller: AdminCaller, form: UnitForm) -> ApiResult<Unit> {
    commit_catalog_change(&state, move |tx| {
        let unit = form.into_unit(Id::new_v7());
        catalog::insert_unit(tx, &unit)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_ADD,
                table_name: tables::UNITS,
                record_id: unit.id.to_string(),
                description: format!("Thêm đơn vị {}", unit.name),
            },
        )?;
        Ok(unit)
    })
    .await
}

async fn change_unit(
    state: AppState,
    caller: AdminCaller,
    unit_id: Id,
    form: UnitForm,
) -> ApiResult<Unit> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_unit(tx, &unit_id)?, "đơn vị")?;
        let updated = form.into_unit(current.id.clone());
        let outcome = caller.commit_edit(
            tx,
            Edit {
                table_name: tables::UNITS,
                record_id: &unit_id,
                current: &current,
                updated,
                write: catalog::update_unit,
                describe: describe_unit_change,
            },
        )?;
        if let CatalogOutcome::Changed(unit) = &outcome {
            catalog::rename_product_unit(tx, &current.name, &unit.name)?;
        }
        Ok(outcome)
    })
    .await
}

async fn remove_unit(state: AppState, caller: AdminCaller, unit_id: Id) -> ApiResult<()> {
    commit_catalog_change(&state, move |tx| {
        let current = find_or_not_found(catalog::find_unit(tx, &unit_id)?, "đơn vị")?;
        if catalog::is_unit_in_use(tx, &current.name)? {
            return Err(ApiError::conflict(
                codes::IN_USE,
                "Đơn vị đang được món sử dụng, không thể xóa",
            ));
        }
        catalog::delete_unit(tx, &unit_id)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_DELETE,
                table_name: tables::UNITS,
                record_id: unit_id.to_string(),
                description: format!("Xóa đơn vị {}", current.name),
            },
        )
    })
    .await
}

async fn add_product(state: AppState, creation: ProductCreation) -> ApiResult<Product> {
    commit_catalog_outcome(&state, move |tx| {
        check_category_exists(tx, &creation.form.category_id)?;
        let product = creation.form.into_product(Id::new_v7());
        if !creation.may_set_price {
            let attempt = creation.caller.attempt(
                tables::PRODUCTS,
                &product.id,
                format!("Thêm món {}", product.name),
            );
            return authority::refuse(tx, attempt, ApiError::forbidden(perm::THUCDON_SANPHAM_GIA));
        }
        catalog::insert_product(tx, &product)?;
        creation.caller.record(
            tx,
            Change {
                action: actions::DATA_ADD,
                table_name: tables::PRODUCTS,
                record_id: product.id.to_string(),
                description: format!(
                    "Thêm món {} ({})",
                    product.name,
                    describe_amount(product.price)
                ),
            },
        )?;
        Ok(CatalogOutcome::Changed(product))
    })
    .await
}

async fn change_product(state: AppState, edit: ProductEdit) -> ApiResult<Product> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_product(tx, &edit.product_id)?, "món")?;
        let updated = Product {
            photo: current.photo.clone(),
            ..edit.form.into_product(current.id.clone())
        };
        check_category_exists(tx, &updated.category_id)?;
        let is_price_changed =
            current.price != updated.price || current.special_price != updated.special_price;
        if is_price_changed && !edit.may_change_price {
            let attempt = edit.caller.attempt(
                tables::PRODUCTS,
                &current.id,
                format!("Đổi giá món {}", current.name),
            );
            return authority::refuse(tx, attempt, ApiError::forbidden(perm::THUCDON_SANPHAM_GIA));
        }
        edit.caller.commit_edit(
            tx,
            Edit {
                table_name: tables::PRODUCTS,
                record_id: &edit.product_id,
                current: &current,
                updated,
                write: catalog::update_product,
                describe: describe_product_change,
            },
        )
    })
    .await
}

async fn remove_product(state: AppState, caller: AdminCaller, product_id: Id) -> ApiResult<()> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_product(tx, &product_id)?, "món")?;
        let has_history = catalog::has_product_history(tx, &product_id)?;
        if has_history && !current.active {
            return Ok(CatalogOutcome::Unchanged(()));
        }
        let removal = if has_history {
            catalog::set_product_active(tx, &product_id, false)?;
            "Ẩn"
        } else {
            catalog::delete_product(tx, &product_id)?;
            "Xóa"
        };
        caller.record(
            tx,
            Change {
                action: actions::DATA_DELETE,
                table_name: tables::PRODUCTS,
                record_id: product_id.to_string(),
                description: format!("{removal} món {}", current.name),
            },
        )?;
        Ok(CatalogOutcome::Changed(()))
    })
    .await
}

async fn add_promotion(
    state: AppState,
    caller: AdminCaller,
    form: PromotionForm,
) -> ApiResult<Promotion> {
    commit_catalog_change(&state, move |tx| {
        check_categories_exist(tx, &form.category_ids)?;
        let promotion = form.into_promotion(Id::new_v7());
        catalog::insert_promotion(tx, &promotion)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_ADD,
                table_name: tables::PROMOTIONS,
                record_id: promotion.id.to_string(),
                description: format!("Thêm khuyến mãi {}", promotion.name),
            },
        )?;
        Ok(promotion)
    })
    .await
}

async fn change_promotion(
    state: AppState,
    caller: AdminCaller,
    promotion_id: Id,
    form: PromotionForm,
) -> ApiResult<Promotion> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_promotion(tx, &promotion_id)?, "khuyến mãi")?;
        check_categories_exist(tx, &form.category_ids)?;
        let updated = form.into_promotion(current.id.clone());
        caller.commit_edit(
            tx,
            Edit {
                table_name: tables::PROMOTIONS,
                record_id: &promotion_id,
                current: &current,
                updated,
                write: catalog::update_promotion,
                describe: describe_promotion_change,
            },
        )
    })
    .await
}

async fn remove_promotion(state: AppState, caller: AdminCaller, promotion_id: Id) -> ApiResult<()> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_promotion(tx, &promotion_id)?, "khuyến mãi")?;
        let has_history = catalog::has_promotion_history(tx, &promotion_id)?;
        if has_history && !current.active {
            return Ok(CatalogOutcome::Unchanged(()));
        }
        let removal = if has_history {
            catalog::set_promotion_active(tx, &promotion_id, false)?;
            "Ẩn"
        } else {
            catalog::delete_promotion(tx, &promotion_id)?;
            "Xóa"
        };
        caller.record(
            tx,
            Change {
                action: actions::DATA_DELETE,
                table_name: tables::PROMOTIONS,
                record_id: promotion_id.to_string(),
                description: format!("{removal} khuyến mãi {}", current.name),
            },
        )?;
        Ok(CatalogOutcome::Changed(()))
    })
    .await
}

fn check_category_exists(tx: &Transaction, category_id: &Id) -> ApiResult<()> {
    if catalog::find_category(tx, category_id)?.is_none() {
        return Err(ApiError::invalid_input("Danh mục không tồn tại"));
    }
    Ok(())
}

fn check_categories_exist(tx: &Transaction, category_ids: &[Id]) -> ApiResult<()> {
    category_ids
        .iter()
        .try_for_each(|category_id| check_category_exists(tx, category_id))
}

fn describe_category_change(current: &Category, updated: &Category) -> String {
    describe_edit(
        "danh mục",
        &updated.name,
        vec![(
            true,
            format!("đổi tên \"{}\" → \"{}\"", current.name, updated.name),
        )],
    )
}

fn describe_unit_change(current: &Unit, updated: &Unit) -> String {
    describe_edit(
        "đơn vị",
        &updated.name,
        vec![(
            true,
            format!("đổi tên \"{}\" → \"{}\"", current.name, updated.name),
        )],
    )
}

fn describe_optional_amount(amount: Option<Vnd>) -> String {
    amount.map_or_else(|| String::from("không có"), describe_amount)
}

fn describe_product_change(current: &Product, updated: &Product) -> String {
    describe_edit(
        "món",
        &updated.name,
        vec![
            (
                current.name != updated.name,
                format!("đổi tên \"{}\" → \"{}\"", current.name, updated.name),
            ),
            (
                current.category_id != updated.category_id,
                String::from("đổi danh mục"),
            ),
            (
                current.unit != updated.unit,
                format!("đơn vị {} → {}", current.unit, updated.unit),
            ),
            (
                current.price != updated.price,
                format!(
                    "giá bán {} → {}",
                    describe_amount(current.price),
                    describe_amount(updated.price)
                ),
            ),
            (
                current.cost_price != updated.cost_price,
                format!(
                    "giá vốn {} → {}",
                    describe_amount(current.cost_price),
                    describe_amount(updated.cost_price)
                ),
            ),
            (
                current.special_price != updated.special_price,
                format!(
                    "giá đặc biệt {} → {}",
                    describe_optional_amount(current.special_price),
                    describe_optional_amount(updated.special_price)
                ),
            ),
            (current.vat_pct != updated.vat_pct, String::from("đổi VAT")),
            (
                current.print_area != updated.print_area,
                String::from("đổi khu vực in"),
            ),
            (
                current.tax_group != updated.tax_group,
                String::from("đổi nhóm thuế"),
            ),
            (
                current.active != updated.active,
                String::from(if updated.active {
                    "bán lại"
                } else {
                    "ngừng bán"
                }),
            ),
        ],
    )
}

fn describe_promotion_change(current: &Promotion, updated: &Promotion) -> String {
    describe_edit(
        "khuyến mãi",
        &updated.name,
        vec![
            (
                current.name != updated.name,
                format!("đổi tên \"{}\" → \"{}\"", current.name, updated.name),
            ),
            (current.kind != updated.kind, String::from("đổi loại giảm")),
            (
                current.starts_at != updated.starts_at || current.ends_at != updated.ends_at,
                String::from("đổi thời gian áp dụng"),
            ),
            (
                current.game_value != updated.game_value,
                format!(
                    "giá trị giờ {} → {}",
                    current.game_value, updated.game_value
                ),
            ),
            (
                current.product_value != updated.product_value,
                format!(
                    "giá trị đồ {} → {}",
                    current.product_value, updated.product_value
                ),
            ),
            (
                current.category_ids != updated.category_ids,
                String::from("đổi danh mục áp dụng"),
            ),
            (
                current.active != updated.active,
                String::from(if updated.active { "bật" } else { "tắt" }),
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::TaxGroup;
    use bia_core::ids::UtcMs;

    use super::*;

    fn typed_product_form() -> ProductForm {
        ProductForm {
            name: String::from("  Nước suối "),
            category_id: Id::from("c-1"),
            unit: String::from(" Chai "),
            price: 10_000,
            cost_price: 5_000,
            special_price: Some(8_000),
            vat_pct: Some(8),
            print_area: String::from(" Bar "),
            tax_group: TaxGroup::GoodsLinkedService,
            active: true,
        }
    }

    fn student_promotion_form() -> PromotionForm {
        PromotionForm {
            name: String::from(" Học Sinh "),
            kind: PromoKind::Percent,
            starts_at: UtcMs(1_000),
            ends_at: UtcMs(2_000),
            game_value: 15,
            product_value: 0,
            category_ids: vec![Id::from("c-1")],
            active: true,
        }
    }

    fn problem_of<T>(result: ApiResult<T>) -> Option<String> {
        result.err().map(|error| error.message)
    }

    #[test]
    fn a_category_or_unit_name_is_trimmed_and_required() {
        assert_eq!(
            [
                validate_category_form(CategoryForm {
                    name: String::from(" Nước ")
                })
                .map(|form| form.name),
                validate_unit_form(UnitForm {
                    name: String::from(" Chai ")
                })
                .map(|form| form.name),
            ],
            [Ok(String::from("Nước")), Ok(String::from("Chai"))]
        );
        assert_eq!(
            [
                problem_of(validate_category_form(CategoryForm {
                    name: String::from(" ")
                })),
                problem_of(validate_unit_form(UnitForm {
                    name: String::new()
                })),
            ],
            [
                Some(String::from("Vui lòng nhập tên danh mục")),
                Some(String::from("Vui lòng nhập tên đơn vị")),
            ]
        );
    }

    #[test]
    fn a_product_form_is_trimmed_and_keeps_the_rest() {
        assert_eq!(
            validate_product_form(typed_product_form()),
            Ok(ProductForm {
                name: String::from("Nước suối"),
                unit: String::from("Chai"),
                print_area: String::from("Bar"),
                ..typed_product_form()
            })
        );
    }

    #[test]
    fn a_product_with_a_missing_name_unit_or_a_bad_amount_is_refused_by_field() {
        assert_eq!(
            [
                problem_of(validate_product_form(ProductForm {
                    name: String::from(" "),
                    ..typed_product_form()
                })),
                problem_of(validate_product_form(ProductForm {
                    unit: String::new(),
                    ..typed_product_form()
                })),
                problem_of(validate_product_form(ProductForm {
                    print_area: "B".repeat(51),
                    ..typed_product_form()
                })),
                problem_of(validate_product_form(ProductForm {
                    price: -1,
                    ..typed_product_form()
                })),
                problem_of(validate_product_form(ProductForm {
                    cost_price: -1,
                    ..typed_product_form()
                })),
                problem_of(validate_product_form(ProductForm {
                    special_price: Some(-1),
                    ..typed_product_form()
                })),
                problem_of(validate_product_form(ProductForm {
                    vat_pct: Some(101),
                    ..typed_product_form()
                })),
            ],
            [
                Some(String::from("Vui lòng nhập tên món")),
                Some(String::from("Vui lòng nhập đơn vị")),
                Some(String::from("Khu vực in tối đa 50 ký tự")),
                Some(String::from("Giá bán không được âm")),
                Some(String::from("Giá vốn không được âm")),
                Some(String::from("Giá đặc biệt không được âm")),
                Some(String::from("VAT phải từ 0 đến 100 %")),
            ]
        );
    }

    #[test]
    fn a_promotion_form_is_trimmed_and_keeps_the_rest() {
        assert_eq!(
            validate_promotion_form(student_promotion_form()),
            Ok(PromotionForm {
                name: String::from("Học Sinh"),
                ..student_promotion_form()
            })
        );
    }

    #[test]
    fn a_promotion_must_start_before_it_ends_and_keep_its_values_in_range() {
        assert_eq!(
            [
                problem_of(validate_promotion_form(PromotionForm {
                    ends_at: UtcMs(1_000),
                    ..student_promotion_form()
                })),
                problem_of(validate_promotion_form(PromotionForm {
                    game_value: -1,
                    ..student_promotion_form()
                })),
                problem_of(validate_promotion_form(PromotionForm {
                    product_value: 101,
                    ..student_promotion_form()
                })),
                problem_of(validate_promotion_form(PromotionForm {
                    kind: PromoKind::Amount,
                    game_value: 50_000,
                    product_value: 10_000,
                    ..student_promotion_form()
                })),
            ],
            [
                Some(String::from(
                    "Thời gian bắt đầu phải trước thời gian kết thúc"
                )),
                Some(String::from("Giá trị giờ không được âm")),
                Some(String::from("Giá trị đồ phải từ 0 đến 100 %")),
                None,
            ]
        );
    }

    #[test]
    fn a_product_edit_lists_each_changed_field_and_names_the_prices() {
        let current = validate_product_form(typed_product_form())
            .unwrap()
            .into_product(Id::from("p-1"));
        let updated = Product {
            price: 12_000,
            special_price: None,
            active: false,
            ..current.clone()
        };
        assert_eq!(
            describe_product_change(&current, &updated),
            "Sửa món Nước suối: giá bán 10.000 đ → 12.000 đ; \
             giá đặc biệt 8.000 đ → không có; ngừng bán"
        );
    }
}
