mod common;

use axum::http::{Method, StatusCode};
use bia_core::ids::Id;
use bia_core::sync::{fill_path_id, paths};
use bia_core::testkit::{ids, sample_catalog};
use bia_server::error::codes;
use bia_server::store::catalog;
use common::Shop;
use serde_json::{Value, json};

async fn open_floor_shop() -> Shop {
    let shop = Shop::open().await;
    let loaded = shop
        .state
        .db
        .call(|conn| {
            let floor = sample_catalog();
            for table_type in &floor.table_types {
                catalog::insert_table_type(conn, table_type)?;
            }
            for table in &floor.tables {
                catalog::insert_table(conn, table)?;
            }
            for band in &floor.price_bands {
                catalog::insert_price_band(conn, band)?;
            }
            for category in &floor.categories {
                catalog::insert_category(conn, category)?;
            }
            for unit in &floor.units {
                catalog::insert_unit(conn, unit)?;
            }
            for product in &floor.products {
                catalog::insert_product(conn, product)?;
            }
            for promotion in &floor.promotions {
                catalog::insert_promotion(conn, promotion)?;
            }
            catalog::load(conn)
        })
        .await
        .unwrap();
    *shop.state.catalog.write().await = loaded;
    shop
}

fn path_of(template: &str, id: &str) -> String {
    fill_path_id(template, &Id::from(id))
}

async fn catalog_json(shop: &Shop) -> Value {
    shop.get(paths::CATALOG).await
}

async fn catalog_version(shop: &Shop) -> i64 {
    catalog_json(shop).await["version"].as_i64().unwrap()
}

async fn data_audit_rows(shop: &Shop) -> Vec<(String, String, String)> {
    shop.state
        .db
        .call(|conn| {
            let mut statement = conn.prepare(
                "SELECT action, table_name, description FROM audit_log \
                 WHERE action IN ('DATA_ADD', 'DATA_EDIT', 'DATA_DELETE') ORDER BY id",
            )?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await
        .unwrap()
}

fn table_body(name: &str, type_id: &str, price_per_minute: i64, active: bool) -> Value {
    json!({
        "name": name,
        "type_id": type_id,
        "price_per_minute": price_per_minute,
        "color": "#2F8F9D",
        "active": active,
    })
}

fn band_body(type_id: &str, start_min: u16, end_min: u16, days: u8) -> Value {
    json!({
        "table_type_id": type_id,
        "start_min": start_min,
        "end_min": end_min,
        "price_per_minute": 600,
        "days": days,
    })
}

fn table_in<'a>(catalog: &'a Value, id: &str) -> Option<&'a Value> {
    catalog["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|table| table["id"] == id)
}

async fn add_table(shop: &Shop, name: &str) -> String {
    let (status, created) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_TABLES,
            Some(table_body(name, ids::POOL_TYPE, 917, true)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    created["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_new_table_type_is_trimmed_sorted_last_audited_and_shown_in_the_catalog() {
    let shop = open_floor_shop().await;
    let version = catalog_version(&shop).await;
    let (status, created) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_TABLE_TYPES,
            Some(json!({ "name": "  Bàn snooker " })),
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            status,
            created["name"].as_str(),
            created["sort"].as_i64(),
            catalog["version"].as_i64(),
            catalog["table_types"].as_array().unwrap().len(),
            data_audit_rows(&shop).await,
        ),
        (
            StatusCode::CREATED,
            Some("Bàn snooker"),
            Some(3),
            Some(version + 1),
            3,
            vec![(
                String::from("DATA_ADD"),
                String::from("table_types"),
                String::from("Thêm loại bàn Bàn snooker")
            )],
        )
    );
}

#[tokio::test]
async fn a_table_edit_changes_the_catalog_and_a_second_identical_edit_changes_nothing() {
    let shop = open_floor_shop().await;
    let path = path_of(paths::ADMIN_TABLE, ids::TABLE_1);
    let (status, edited) = shop
        .as_director(
            Method::PUT,
            &path,
            Some(table_body("Bàn VIP", ids::POOL_TYPE, 1_000, true)),
        )
        .await;
    let version = catalog_version(&shop).await;
    let (repeat_status, _) = shop
        .as_director(
            Method::PUT,
            &path,
            Some(table_body("Bàn VIP", ids::POOL_TYPE, 1_000, true)),
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            status,
            edited["price_per_minute"].as_i64(),
            repeat_status,
            catalog["version"].as_i64(),
            table_in(&catalog, ids::TABLE_1).map(|table| table["name"].clone()),
            data_audit_rows(&shop)
                .await
                .into_iter()
                .map(|(action, table, _)| (action, table))
                .collect::<Vec<_>>(),
        ),
        (
            StatusCode::OK,
            Some(1_000),
            StatusCode::OK,
            Some(version),
            Some(json!("Bàn VIP")),
            vec![(String::from("DATA_EDIT"), String::from("tables"))],
        )
    );
}

#[tokio::test]
async fn a_table_without_history_is_deleted_and_one_with_history_is_only_switched_off() {
    let shop = open_floor_shop().await;
    let fresh = add_table(&shop, "Bàn mới").await;
    shop.open_and_add_items("sess-a", bia_server::clock::now().minus_hours(2))
        .await;
    shop.pay("sess-a", bia_server::clock::now().minus_hours(1))
        .await;
    let (fresh_status, _) = shop
        .as_director(Method::DELETE, &path_of(paths::ADMIN_TABLE, &fresh), None)
        .await;
    let (used_status, _) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_TABLE, ids::TABLE_1),
            None,
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            fresh_status,
            table_in(&catalog, &fresh).is_some(),
            used_status,
            table_in(&catalog, ids::TABLE_1).map(|table| table["active"].clone()),
        ),
        (
            StatusCode::NO_CONTENT,
            false,
            StatusCode::NO_CONTENT,
            Some(json!(false))
        )
    );
}

#[tokio::test]
async fn a_table_with_a_running_session_cannot_be_switched_off_or_deleted() {
    let shop = open_floor_shop().await;
    shop.open_and_add_items("sess-a", bia_server::clock::now().minus_hours(1))
        .await;
    let path = path_of(paths::ADMIN_TABLE, ids::TABLE_1);
    let (off_status, off_error) = shop
        .as_director(
            Method::PUT,
            &path,
            Some(table_body("Bàn 1", ids::POOL_TYPE, 917, false)),
        )
        .await;
    let (delete_status, delete_error) = shop.as_director(Method::DELETE, &path, None).await;
    assert_eq!(
        (
            off_status,
            off_error["code"].as_str(),
            delete_status,
            delete_error["code"].as_str(),
            table_in(&catalog_json(&shop).await, ids::TABLE_1).map(|table| table["active"].clone()),
        ),
        (
            StatusCode::CONFLICT,
            Some(codes::IN_USE),
            StatusCode::CONFLICT,
            Some(codes::IN_USE),
            Some(json!(true)),
        )
    );
}

#[tokio::test]
async fn a_table_with_a_missing_type_a_blank_name_or_a_bad_color_is_refused_with_a_400() {
    let shop = open_floor_shop().await;
    let mut statuses = Vec::new();
    for body in [
        table_body("Bàn", "no-such-type", 917, true),
        table_body("  ", ids::POOL_TYPE, 917, true),
        table_body("Bàn", ids::POOL_TYPE, -1, true),
        json!({ "name": "Bàn", "type_id": ids::POOL_TYPE, "price_per_minute": 1,
                "color": "blue", "active": true }),
    ] {
        statuses.push(
            shop.as_director(Method::POST, paths::ADMIN_TABLES, Some(body))
                .await
                .0,
        );
    }
    assert_eq!(statuses, [StatusCode::BAD_REQUEST; 4]);
}

#[tokio::test]
async fn a_price_band_outside_the_day_or_without_a_day_is_a_400_and_a_good_one_is_stored() {
    let shop = open_floor_shop().await;
    let version = catalog_version(&shop).await;
    let mut refusals = Vec::new();
    for body in [
        band_body(ids::POOL_TYPE, 1_440, 60, 127),
        band_body(ids::POOL_TYPE, 60, 1_500, 127),
        band_body(ids::POOL_TYPE, 60, 120, 0),
        band_body("no-such-type", 60, 120, 127),
    ] {
        refusals.push(
            shop.as_director(Method::POST, paths::ADMIN_PRICE_BANDS, Some(body))
                .await
                .0,
        );
    }
    let (status, created) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_PRICE_BANDS,
            Some(band_body(ids::POOL_TYPE, 1_320, 360, 0b110_0000)),
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            refusals,
            status,
            created["days"].as_u64(),
            catalog["price_bands"].as_array().unwrap().len(),
            catalog["version"].as_i64(),
        ),
        (
            vec![StatusCode::BAD_REQUEST; 4],
            StatusCode::CREATED,
            Some(0b110_0000),
            2,
            Some(version + 1),
        )
    );
}

#[tokio::test]
async fn a_price_band_edit_and_delete_reach_the_catalog() {
    let shop = open_floor_shop().await;
    let path = path_of(paths::ADMIN_PRICE_BAND, ids::MORNING_BAND);
    let (edit_status, edited) = shop
        .as_director(
            Method::PUT,
            &path,
            Some(band_body(ids::POOL_TYPE, 0, 0, 127)),
        )
        .await;
    let after_edit = catalog_json(&shop).await["price_bands"][0].clone();
    let (delete_status, _) = shop.as_director(Method::DELETE, &path, None).await;
    let (missing_status, _) = shop.as_director(Method::DELETE, &path, None).await;
    assert_eq!(
        (
            edit_status,
            edited["start_min"].as_u64(),
            after_edit["price_per_minute"].as_i64(),
            delete_status,
            catalog_json(&shop).await["price_bands"]
                .as_array()
                .unwrap()
                .len(),
            missing_status,
        ),
        (
            StatusCode::OK,
            Some(0),
            Some(600),
            StatusCode::NO_CONTENT,
            0,
            StatusCode::NOT_FOUND,
        )
    );
}

#[tokio::test]
async fn a_table_type_that_tables_still_use_is_not_deleted_and_an_empty_one_is() {
    let shop = open_floor_shop().await;
    let (used_status, used_error) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_TABLE_TYPE, ids::POOL_TYPE),
            None,
        )
        .await;
    shop.as_director(
        Method::DELETE,
        &path_of(paths::ADMIN_TABLE, ids::TEA_TABLE),
        None,
    )
    .await;
    let (empty_status, _) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_TABLE_TYPE, ids::TEA_TYPE),
            None,
        )
        .await;
    assert_eq!(
        (
            used_status,
            used_error["code"].as_str(),
            empty_status,
            catalog_json(&shop).await["table_types"]
                .as_array()
                .unwrap()
                .len(),
        ),
        (
            StatusCode::CONFLICT,
            Some(codes::IN_USE),
            StatusCode::NO_CONTENT,
            1
        )
    );
}

#[tokio::test]
async fn a_running_session_keeps_the_price_it_started_with_and_the_next_one_gets_the_new_price() {
    let shop = open_floor_shop().await;
    shop.open_and_add_items("sess-a", bia_server::clock::now().minus_hours(1))
        .await;
    let (status, _) = shop
        .as_director(
            Method::PUT,
            &path_of(paths::ADMIN_TABLE, ids::TABLE_1),
            Some(table_body("Bàn 1", ids::POOL_TYPE, 1_000, true)),
        )
        .await;
    let state = shop.sales_state().await;
    let running_rate = &state.sessions[&Id::from("sess-a")].segments[0].rate;
    let new_rate = shop
        .state
        .catalog
        .read()
        .await
        .rate_card(&Id::from(ids::TABLE_1))
        .unwrap();
    assert_eq!(
        (
            status,
            running_rate.base_per_minute,
            new_rate.base_per_minute
        ),
        (StatusCode::OK, 917, 1_000)
    );
}

#[tokio::test]
async fn a_cashier_cannot_change_the_floor() {
    let shop = open_floor_shop().await;
    let mut statuses = Vec::new();
    for (method, path, body) in [
        (
            Method::POST,
            paths::ADMIN_TABLE_TYPES.to_owned(),
            Some(json!({ "name": "X" })),
        ),
        (
            Method::PUT,
            path_of(paths::ADMIN_TABLE_TYPE, ids::POOL_TYPE),
            Some(json!({ "name": "X" })),
        ),
        (
            Method::DELETE,
            path_of(paths::ADMIN_TABLE_TYPE, ids::TEA_TYPE),
            None,
        ),
        (
            Method::POST,
            paths::ADMIN_TABLES.to_owned(),
            Some(table_body("X", ids::POOL_TYPE, 1, true)),
        ),
        (
            Method::PUT,
            path_of(paths::ADMIN_TABLE, ids::TABLE_1),
            Some(table_body("X", ids::POOL_TYPE, 1, true)),
        ),
        (
            Method::DELETE,
            path_of(paths::ADMIN_TABLE, ids::TABLE_2),
            None,
        ),
        (
            Method::POST,
            paths::ADMIN_PRICE_BANDS.to_owned(),
            Some(band_body(ids::POOL_TYPE, 1, 2, 1)),
        ),
        (
            Method::PUT,
            path_of(paths::ADMIN_PRICE_BAND, ids::MORNING_BAND),
            Some(band_body(ids::POOL_TYPE, 1, 2, 1)),
        ),
        (
            Method::DELETE,
            path_of(paths::ADMIN_PRICE_BAND, ids::MORNING_BAND),
            None,
        ),
    ] {
        statuses.push(shop.as_cashier(method, &path, body).await.0);
    }
    assert_eq!(statuses, [StatusCode::FORBIDDEN; 9]);
    assert_eq!(data_audit_rows(&shop).await, Vec::new());
}

fn product_body(name: &str, category_id: &str, price: i64) -> Value {
    json!({
        "name": name,
        "category_id": category_id,
        "unit": "Chai",
        "price": price,
        "cost_price": 5_000,
        "special_price": null,
        "vat_pct": null,
        "print_area": "Bar",
        "tax_group": "goods_linked_service",
        "active": true,
    })
}

fn promotion_body(name: &str, starts_at: i64, ends_at: i64) -> Value {
    json!({
        "name": name,
        "kind": "percent",
        "starts_at": starts_at,
        "ends_at": ends_at,
        "game_value": 10,
        "product_value": 0,
        "category_ids": [ids::DRINKS],
        "active": true,
    })
}

fn item_in<'a>(catalog: &'a Value, list: &str, id: &str) -> Option<&'a Value> {
    catalog[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
}

#[tokio::test]
async fn a_category_still_holding_products_is_not_deleted_and_an_empty_one_is() {
    let shop = open_floor_shop().await;
    let (created_status, created) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_CATEGORIES,
            Some(json!({ "name": " Thuốc lá " })),
        )
        .await;
    let created_id = created["id"].as_str().unwrap().to_owned();
    let (renamed_status, renamed) = shop
        .as_director(
            Method::PUT,
            &path_of(paths::ADMIN_CATEGORY, &created_id),
            Some(json!({ "name": "Thuốc" })),
        )
        .await;
    let (used_status, used_error) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_CATEGORY, ids::DRINKS),
            None,
        )
        .await;
    let (empty_status, _) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_CATEGORY, &created_id),
            None,
        )
        .await;
    assert_eq!(
        (
            created_status,
            created["name"].as_str(),
            created["sort"].as_i64(),
            renamed_status,
            renamed["name"].as_str(),
            used_status,
            used_error["code"].as_str(),
            empty_status,
            catalog_json(&shop).await["categories"]
                .as_array()
                .unwrap()
                .len(),
        ),
        (
            StatusCode::CREATED,
            Some("Thuốc lá"),
            Some(3),
            StatusCode::OK,
            Some("Thuốc"),
            StatusCode::CONFLICT,
            Some(codes::IN_USE),
            StatusCode::NO_CONTENT,
            2,
        )
    );
}

#[tokio::test]
async fn renaming_a_unit_renames_it_on_its_products_and_a_unit_in_use_is_not_deleted() {
    let shop = open_floor_shop().await;
    let (rename_status, _) = shop
        .as_director(
            Method::PUT,
            &path_of(paths::ADMIN_UNIT, "unit-bottle"),
            Some(json!({ "name": "Lon" })),
        )
        .await;
    let (used_status, used_error) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_UNIT, "unit-bottle"),
            None,
        )
        .await;
    let (created_status, created) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_UNITS,
            Some(json!({ "name": "Thùng" })),
        )
        .await;
    let (unused_status, _) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_UNIT, created["id"].as_str().unwrap()),
            None,
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            rename_status,
            item_in(&catalog, "products", ids::WATER).map(|product| product["unit"].clone()),
            used_status,
            used_error["code"].as_str(),
            created_status,
            unused_status,
            catalog["units"].as_array().unwrap().len(),
        ),
        (
            StatusCode::OK,
            Some(json!("Lon")),
            StatusCode::CONFLICT,
            Some(codes::IN_USE),
            StatusCode::CREATED,
            StatusCode::NO_CONTENT,
            1,
        )
    );
}

#[tokio::test]
async fn a_product_needs_an_existing_category_and_is_stored_with_its_tax_group() {
    let shop = open_floor_shop().await;
    let (missing_status, _) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_PRODUCTS,
            Some(product_body("Trà đá", "no-such-category", 5_000)),
        )
        .await;
    let (status, created) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_PRODUCTS,
            Some(product_body(" Trà đá ", ids::DRINKS, 5_000)),
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            missing_status,
            status,
            created["name"].as_str(),
            created["tax_group"].as_str(),
            catalog["products"].as_array().unwrap().len(),
            data_audit_rows(&shop).await.len(),
        ),
        (
            StatusCode::BAD_REQUEST,
            StatusCode::CREATED,
            Some("Trà đá"),
            Some("goods_linked_service"),
            4,
            1,
        )
    );
}

async fn denied_audit_descriptions(shop: &Shop) -> Vec<String> {
    shop.state
        .db
        .call(|conn| {
            let mut statement = conn
                .prepare("SELECT description FROM audit_log WHERE action = 'PERMISSION_DENIED'")?;
            let rows = statement
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            Ok(rows)
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn adding_a_product_without_the_price_permission_is_refused_and_logged() {
    let shop = open_floor_shop().await;
    shop.grant_cashier(&["THUCDON.SANPHAM.SUA"]).await;
    let version = catalog_version(&shop).await;
    let (status, error) = shop
        .as_cashier(
            Method::POST,
            paths::ADMIN_PRODUCTS,
            Some(product_body("Trà đá", ids::DRINKS, 5_000)),
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            status,
            error["code"].as_str(),
            catalog["products"].as_array().unwrap().len(),
            catalog["version"].as_i64(),
            denied_audit_descriptions(&shop).await.len(),
            data_audit_rows(&shop).await.len(),
        ),
        (
            StatusCode::FORBIDDEN,
            Some(codes::FORBIDDEN),
            3,
            Some(version),
            1,
            0,
        )
    );
}

#[tokio::test]
async fn adding_a_product_with_both_the_edit_and_the_price_permission_goes_through() {
    let shop = open_floor_shop().await;
    shop.grant_cashier(&["THUCDON.SANPHAM.SUA", "THUCDON.SANPHAM.GIA"])
        .await;
    let (status, created) = shop
        .as_cashier(
            Method::POST,
            paths::ADMIN_PRODUCTS,
            Some(product_body("Trà đá", ids::DRINKS, 5_000)),
        )
        .await;
    assert_eq!(
        (
            status,
            created["price"].as_i64(),
            denied_audit_descriptions(&shop).await.len(),
            data_audit_rows(&shop).await.len(),
        ),
        (StatusCode::CREATED, Some(5_000), 0, 1)
    );
}

#[tokio::test]
async fn changing_a_price_without_the_price_permission_is_refused_and_logged_but_a_rename_goes_through()
 {
    let shop = open_floor_shop().await;
    shop.grant_cashier(&["THUCDON.SANPHAM.SUA"]).await;
    let path = path_of(paths::ADMIN_PRODUCT, ids::WATER);
    let version = catalog_version(&shop).await;
    let (price_status, price_error) = shop
        .as_cashier(
            Method::PUT,
            &path,
            Some(product_body("Nước suối", ids::DRINKS, 12_000)),
        )
        .await;
    let after_refusal = catalog_json(&shop).await;
    let denied = denied_audit_descriptions(&shop).await;
    let (rename_status, renamed) = shop
        .as_cashier(
            Method::PUT,
            &path,
            Some(product_body("Nước suối lạnh", ids::DRINKS, 10_000)),
        )
        .await;
    assert_eq!(
        (
            price_status,
            price_error["code"].as_str(),
            item_in(&after_refusal, "products", ids::WATER).map(|product| product["price"].clone()),
            after_refusal["version"].as_i64(),
            denied.len(),
            rename_status,
            renamed["name"].as_str(),
        ),
        (
            StatusCode::FORBIDDEN,
            Some(codes::FORBIDDEN),
            Some(json!(10_000)),
            Some(version),
            1,
            StatusCode::OK,
            Some("Nước suối lạnh"),
        )
    );
}

#[tokio::test]
async fn the_director_changes_a_price_and_a_bill_already_paid_keeps_its_total() {
    let shop = open_floor_shop().await;
    shop.sell("sess-a", bia_server::clock::now().minus_hours(1))
        .await;
    let total_before = shop.get(paths::BILLS).await["page"]["rows"][0]["total"].as_i64();
    let (status, edited) = shop
        .as_director(
            Method::PUT,
            &path_of(paths::ADMIN_PRODUCT, ids::WATER),
            Some(product_body("Nước suối", ids::DRINKS, 12_000)),
        )
        .await;
    let total_after = shop.get(paths::BILLS).await["page"]["rows"][0]["total"].as_i64();
    assert_eq!(
        (status, edited["price"].as_i64(), total_after),
        (StatusCode::OK, Some(12_000), total_before)
    );
}

#[tokio::test]
async fn a_product_with_sales_is_only_hidden_and_one_without_is_deleted() {
    let shop = open_floor_shop().await;
    shop.sell("sess-a", bia_server::clock::now().minus_hours(1))
        .await;
    let (sold_status, _) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_PRODUCT, ids::WATER),
            None,
        )
        .await;
    let (repeat_status, _) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_PRODUCT, ids::WATER),
            None,
        )
        .await;
    let (unsold_status, _) = shop
        .as_director(
            Method::DELETE,
            &path_of(paths::ADMIN_PRODUCT, ids::RICE_PAPER),
            None,
        )
        .await;
    let catalog = catalog_json(&shop).await;
    assert_eq!(
        (
            sold_status,
            repeat_status,
            unsold_status,
            item_in(&catalog, "products", ids::WATER).map(|product| product["active"].clone()),
            item_in(&catalog, "products", ids::RICE_PAPER).is_some(),
            data_audit_rows(&shop)
                .await
                .into_iter()
                .map(|(_, _, description)| description)
                .collect::<Vec<_>>(),
        ),
        (
            StatusCode::NO_CONTENT,
            StatusCode::NO_CONTENT,
            StatusCode::NO_CONTENT,
            Some(json!(false)),
            false,
            vec![
                String::from("Ẩn món Nước suối"),
                String::from("Xóa món Bánh tráng"),
            ],
        )
    );
}

#[tokio::test]
async fn a_promotion_must_start_before_it_ends_and_can_be_created_edited_and_deleted() {
    let shop = open_floor_shop().await;
    let (backwards_status, _) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_PROMOTIONS,
            Some(promotion_body("Ngược", 2_000, 1_000)),
        )
        .await;
    let (status, created) = shop
        .as_director(
            Method::POST,
            paths::ADMIN_PROMOTIONS,
            Some(promotion_body("Giờ vàng", 1_000, 2_000)),
        )
        .await;
    let path = path_of(paths::ADMIN_PROMOTION, created["id"].as_str().unwrap());
    let (edit_status, edited) = shop
        .as_director(
            Method::PUT,
            &path,
            Some(promotion_body("Giờ vàng 2", 1_000, 3_000)),
        )
        .await;
    let (missing_category_status, _) = shop
        .as_director(
            Method::PUT,
            &path,
            Some(json!({
                "name": "X", "kind": "amount", "starts_at": 1, "ends_at": 2,
                "game_value": 1, "product_value": 1,
                "category_ids": ["no-such-category"], "active": true,
            })),
        )
        .await;
    let (delete_status, _) = shop.as_director(Method::DELETE, &path, None).await;
    assert_eq!(
        (
            backwards_status,
            status,
            edit_status,
            edited["ends_at"].as_i64(),
            missing_category_status,
            delete_status,
            catalog_json(&shop).await["promotions"]
                .as_array()
                .unwrap()
                .len(),
        ),
        (
            StatusCode::BAD_REQUEST,
            StatusCode::CREATED,
            StatusCode::OK,
            Some(3_000),
            StatusCode::BAD_REQUEST,
            StatusCode::NO_CONTENT,
            1,
        )
    );
}

#[tokio::test]
async fn a_cashier_cannot_change_the_menu() {
    let shop = open_floor_shop().await;
    let mut statuses = Vec::new();
    for (method, path, body) in [
        (
            Method::POST,
            paths::ADMIN_CATEGORIES.to_owned(),
            Some(json!({ "name": "X" })),
        ),
        (
            Method::DELETE,
            path_of(paths::ADMIN_CATEGORY, ids::SNACKS),
            None,
        ),
        (
            Method::POST,
            paths::ADMIN_UNITS.to_owned(),
            Some(json!({ "name": "X" })),
        ),
        (
            Method::PUT,
            path_of(paths::ADMIN_UNIT, "unit-bottle"),
            Some(json!({ "name": "X" })),
        ),
        (
            Method::POST,
            paths::ADMIN_PRODUCTS.to_owned(),
            Some(product_body("X", ids::DRINKS, 1)),
        ),
        (
            Method::PUT,
            path_of(paths::ADMIN_PRODUCT, ids::WATER),
            Some(product_body("X", ids::DRINKS, 1)),
        ),
        (
            Method::DELETE,
            path_of(paths::ADMIN_PRODUCT, ids::WATER),
            None,
        ),
        (
            Method::POST,
            paths::ADMIN_PROMOTIONS.to_owned(),
            Some(promotion_body("X", 1, 2)),
        ),
        (
            Method::DELETE,
            path_of(paths::ADMIN_PROMOTION, ids::STUDENT_PROMOTION),
            None,
        ),
    ] {
        statuses.push(shop.as_cashier(method, &path, body).await.0);
    }
    assert_eq!(statuses, [StatusCode::FORBIDDEN; 9]);
    assert_eq!(data_audit_rows(&shop).await, Vec::new());
}

async fn maintenance_of(shop: &Shop) -> Value {
    shop.get(paths::ADMIN_MAINTENANCE).await
}

fn wear_of<'a>(report: &'a Value, table_id: &str) -> &'a Value {
    report["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|wear| wear["table"]["id"] == table_id)
        .unwrap()
}

#[tokio::test]
async fn the_played_hours_of_a_table_restart_after_the_cloth_is_changed() {
    let shop = open_floor_shop().await;
    let opened = bia_server::clock::now().minus_hours(3);
    shop.open_and_add_items("sess-a", opened).await;
    shop.push(
        "dev-a",
        vec![(
            ids::CASHIER,
            bia_core::testkit::stop_table("sess-a", 1, opened.plus_minutes(90)),
        )],
    )
    .await;
    shop.pay("sess-a", opened.plus_minutes(100)).await;
    let before = maintenance_of(&shop).await;
    let (status, _) = shop
        .as_director(
            Method::POST,
            &path_of(paths::ADMIN_MAINTENANCE_CHANGED, ids::TABLE_1),
            None,
        )
        .await;
    let after = maintenance_of(&shop).await;
    assert_eq!(
        (
            before["threshold_hours"].as_u64(),
            wear_of(&before, ids::TABLE_1)["played_minutes"].as_i64(),
            wear_of(&before, ids::TABLE_1)["last_changed"].is_null(),
            wear_of(&before, ids::TABLE_2)["played_minutes"].as_i64(),
            status,
            wear_of(&after, ids::TABLE_1)["played_minutes"].as_i64(),
            wear_of(&after, ids::TABLE_1)["last_changed"].is_null(),
            data_audit_rows(&shop).await,
        ),
        (
            Some(1_000),
            Some(90),
            true,
            Some(0),
            StatusCode::NO_CONTENT,
            Some(0),
            false,
            vec![(
                String::from("DATA_ADD"),
                String::from("cloth_changes"),
                String::from("Thay nỉ Bàn 1")
            )],
        )
    );
}

#[tokio::test]
async fn the_alert_threshold_is_saved_within_its_range_and_an_unknown_table_has_no_cloth() {
    let shop = open_floor_shop().await;
    let (low_status, _) = shop
        .as_director(
            Method::PUT,
            paths::ADMIN_MAINTENANCE_THRESHOLD,
            Some(json!({ "hours": 0 })),
        )
        .await;
    let (high_status, _) = shop
        .as_director(
            Method::PUT,
            paths::ADMIN_MAINTENANCE_THRESHOLD,
            Some(json!({ "hours": 100_001 })),
        )
        .await;
    let (saved_status, saved) = shop
        .as_director(
            Method::PUT,
            paths::ADMIN_MAINTENANCE_THRESHOLD,
            Some(json!({ "hours": 1_200 })),
        )
        .await;
    let (repeat_status, _) = shop
        .as_director(
            Method::PUT,
            paths::ADMIN_MAINTENANCE_THRESHOLD,
            Some(json!({ "hours": 1_200 })),
        )
        .await;
    let (unknown_status, _) = shop
        .as_director(
            Method::POST,
            &path_of(paths::ADMIN_MAINTENANCE_CHANGED, "no-such-table"),
            None,
        )
        .await;
    assert_eq!(
        (
            low_status,
            high_status,
            saved_status,
            saved["hours"].as_u64(),
            repeat_status,
            maintenance_of(&shop).await["threshold_hours"].as_u64(),
            unknown_status,
            data_audit_rows(&shop).await.len(),
        ),
        (
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::OK,
            Some(1_200),
            StatusCode::OK,
            Some(1_200),
            StatusCode::NOT_FOUND,
            1,
        )
    );
}

#[tokio::test]
async fn a_cashier_cannot_read_or_change_the_cloth_maintenance() {
    let shop = open_floor_shop().await;
    let mut statuses = Vec::new();
    for (method, path, body) in [
        (Method::GET, paths::ADMIN_MAINTENANCE.to_owned(), None),
        (
            Method::PUT,
            paths::ADMIN_MAINTENANCE_THRESHOLD.to_owned(),
            Some(json!({ "hours": 10 })),
        ),
        (
            Method::POST,
            path_of(paths::ADMIN_MAINTENANCE_CHANGED, ids::TABLE_1),
            None,
        ),
    ] {
        statuses.push(shop.as_cashier(method, &path, body).await.0);
    }
    assert_eq!(statuses, [StatusCode::FORBIDDEN; 3]);
}
