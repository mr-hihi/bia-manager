mod common;

use axum::http::{Method, StatusCode};
use bia_core::ids::Id;
use bia_core::sync::{fill_path_id, paths};
use bia_core::testkit::sample_catalog;
use bia_server::clock;
use bia_server::store::catalog;
use common::Shop;
use serde_json::{Value, json};

const PURCHASE_VIEW: &str = "HANGHOA.NHAPKHO.XEM";
const PURCHASE_ADD: &str = "HANGHOA.NHAPKHO.THEM";
const STOCK_OUT_VIEW: &str = "HANGHOA.XUATKHO.XEM";
const SUPPLIER_CODE: &str = "HANGHOA.NHACUNGCAP";
const WATER: &str = "prod-water";
const COFFEE: &str = "prod-coffee";

async fn open_inventory_shop() -> Shop {
    let shop = Shop::open().await;
    shop.state
        .db
        .call(|conn| {
            let shop_catalog = sample_catalog();
            for category in &shop_catalog.categories {
                catalog::insert_category(conn, category)?;
            }
            for product in &shop_catalog.products {
                catalog::insert_product(conn, product)?;
            }
            conn.execute(
                "INSERT INTO warehouses (id, name) VALUES (0, 'Kho Bar'), (1, 'Kho Bếp')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    shop
}

async fn today_query(shop: &Shop) -> String {
    let day = shop
        .state
        .catalog
        .read()
        .await
        .clock()
        .business_day(clock::now());
    format!("?from={day}&to={day}")
}

fn one_item(template: &str, id: &str) -> String {
    fill_path_id(template, &Id::from(id))
}

fn purchase_body(lines: Value) -> Value {
    json!({ "warehouse": 0, "note": "giao buổi sáng", "paid": false, "lines": lines })
}

fn water_and_coffee() -> Value {
    json!([
        { "product_id": WATER, "unit": "", "qty": 24, "price": 5_000 },
        { "product_id": COFFEE, "unit": "Gói", "qty": 2.5, "price": 100_000 },
    ])
}

async fn purchase_count(shop: &Shop, query: &str) -> Option<i64> {
    let listed = shop
        .get(&format!("{}{query}", paths::INVENTORY_PURCHASES))
        .await;
    listed["count"].as_i64()
}

async fn audit_rows(shop: &Shop, table: &str) -> Vec<(String, String)> {
    let table = table.to_owned();
    shop.state
        .db
        .call(move |conn| {
            let mut statement = conn.prepare(
                "SELECT action, description FROM audit_log WHERE table_name = ?1 ORDER BY id",
            )?;
            let rows = statement
                .query_map([table], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn every_inventory_endpoint_refuses_staff_without_its_permission_code() {
    let shop = open_inventory_shop().await;
    let day = today_query(&shop).await;
    let supplier = json!({ "name": "Cô Lan" });
    let document = purchase_body(water_and_coffee());
    let attempts = [
        (Method::GET, String::from(paths::INVENTORY_WAREHOUSES), None),
        (Method::GET, String::from(paths::INVENTORY_SUPPLIERS), None),
        (
            Method::POST,
            String::from(paths::INVENTORY_SUPPLIERS),
            Some(supplier.clone()),
        ),
        (
            Method::PUT,
            one_item(paths::INVENTORY_SUPPLIER, "x"),
            Some(supplier),
        ),
        (
            Method::GET,
            format!("{}{day}", paths::INVENTORY_PURCHASES),
            None,
        ),
        (
            Method::POST,
            String::from(paths::INVENTORY_PURCHASES),
            Some(document.clone()),
        ),
        (
            Method::GET,
            format!("{}{day}", paths::INVENTORY_STOCK_OUTS),
            None,
        ),
        (
            Method::POST,
            String::from(paths::INVENTORY_STOCK_OUTS),
            Some(document.clone()),
        ),
        (
            Method::PUT,
            one_item(paths::INVENTORY_PURCHASE, "x"),
            Some(document),
        ),
        (
            Method::DELETE,
            one_item(paths::INVENTORY_STOCK_OUT, "x"),
            None,
        ),
    ];
    let mut statuses = Vec::new();
    for (method, path, body) in attempts {
        statuses.push(shop.as_cashier(method, &path, body).await.0);
    }
    assert_eq!(statuses, vec![StatusCode::FORBIDDEN; 10]);
}

#[tokio::test]
async fn a_code_grants_only_its_own_documents_and_the_lists_that_feed_its_form() {
    let shop = open_inventory_shop().await;
    let day = today_query(&shop).await;
    shop.grant_cashier(&[PURCHASE_VIEW]).await;
    let purchases = shop
        .as_cashier(
            Method::GET,
            &format!("{}{day}", paths::INVENTORY_PURCHASES),
            None,
        )
        .await;
    let stock_outs = shop
        .as_cashier(
            Method::GET,
            &format!("{}{day}", paths::INVENTORY_STOCK_OUTS),
            None,
        )
        .await;
    let suppliers = shop
        .as_cashier(Method::GET, paths::INVENTORY_SUPPLIERS, None)
        .await;
    let warehouses = shop
        .as_cashier(Method::GET, paths::INVENTORY_WAREHOUSES, None)
        .await;
    let adding = shop
        .as_cashier(
            Method::POST,
            paths::INVENTORY_PURCHASES,
            Some(purchase_body(water_and_coffee())),
        )
        .await;
    shop.grant_cashier(&[PURCHASE_ADD, STOCK_OUT_VIEW]).await;
    let added = shop
        .as_cashier(
            Method::POST,
            paths::INVENTORY_PURCHASES,
            Some(purchase_body(water_and_coffee())),
        )
        .await;
    assert_eq!(
        (
            purchases.0,
            stock_outs.0,
            suppliers.0,
            warehouses.0,
            adding.0,
            added.0
        ),
        (
            StatusCode::OK,
            StatusCode::FORBIDDEN,
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::FORBIDDEN,
            StatusCode::CREATED
        )
    );
}

#[tokio::test]
async fn the_warehouses_of_the_shop_are_listed_by_id() {
    let shop = open_inventory_shop().await;
    let warehouses = shop.get(paths::INVENTORY_WAREHOUSES).await;
    assert_eq!(
        warehouses,
        json!([{ "id": 0, "name": "Kho Bar" }, { "id": 1, "name": "Kho Bếp" }])
    );
}

#[tokio::test]
async fn a_supplier_is_added_renamed_searched_and_hidden_with_one_audit_row_per_change() {
    let shop = open_inventory_shop().await;
    let (created, body) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_SUPPLIERS,
            Some(json!({ "name": "  Đại lý Bia Hà Nội ", "phone": "0912345678", "address": "Hà Nội", "note": "" })),
        )
        .await;
    assert_eq!(created, StatusCode::CREATED);
    let id = body["id"].as_str().unwrap().to_owned();
    let path = one_item(paths::INVENTORY_SUPPLIER, &id);
    let rename = json!({ "name": "Đại lý Bia Việt Hà", "phone": "0912345678", "address": "Hà Nội", "note": "" });
    let (renamed, renamed_body) = shop
        .as_director(Method::PUT, &path, Some(rename.clone()))
        .await;
    let (unchanged, _) = shop.as_director(Method::PUT, &path, Some(rename)).await;
    let found = shop
        .get(&format!("{}?q=VIET%20HA", paths::INVENTORY_SUPPLIERS))
        .await;
    let (hidden, _) = shop.as_director(Method::DELETE, &path, None).await;
    let after_hiding = shop.get(paths::INVENTORY_SUPPLIERS).await;
    let (gone, _) = shop
        .as_director(
            Method::PUT,
            &path,
            Some(json!({ "name": "Khác", "phone": "", "address": "", "note": "" })),
        )
        .await;
    assert_eq!(
        (
            renamed,
            renamed_body["name"].as_str(),
            unchanged,
            found.as_array().map(Vec::len),
            hidden,
            after_hiding,
            gone
        ),
        (
            StatusCode::OK,
            Some("Đại lý Bia Việt Hà"),
            StatusCode::OK,
            Some(1),
            StatusCode::NO_CONTENT,
            json!([]),
            StatusCode::NOT_FOUND
        )
    );
    assert_eq!(
        audit_rows(&shop, "suppliers").await,
        vec![
            (
                String::from("DATA_ADD"),
                String::from("Thêm nhà cung cấp Đại lý Bia Hà Nội")
            ),
            (
                String::from("DATA_EDIT"),
                String::from(
                    "Sửa nhà cung cấp Đại lý Bia Hà Nội: đổi tên thành Đại lý Bia Việt Hà"
                )
            ),
            (
                String::from("DATA_DELETE"),
                String::from("Ẩn nhà cung cấp Đại lý Bia Việt Hà")
            ),
        ]
    );
}

#[tokio::test]
async fn a_supplier_needs_a_name_and_keeps_to_the_length_limits() {
    let shop = open_inventory_shop().await;
    let attempt = |name: &str, phone: String| json!({ "name": name, "phone": phone, "address": "", "note": "" });
    let (nameless, nameless_body) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_SUPPLIERS,
            Some(attempt("  ", String::new())),
        )
        .await;
    let (long_phone, _) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_SUPPLIERS,
            Some(attempt("Cô Lan", "0".repeat(21))),
        )
        .await;
    assert_eq!(
        (nameless, nameless_body["message"].as_str(), long_phone),
        (
            StatusCode::BAD_REQUEST,
            Some("Vui lòng nhập tên nhà cung cấp"),
            StatusCode::BAD_REQUEST
        )
    );
}

#[tokio::test]
async fn a_purchase_is_added_listed_with_its_total_changed_and_deleted_with_audit_rows() {
    let shop = open_inventory_shop().await;
    let day = today_query(&shop).await;
    let (created, doc) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_PURCHASES,
            Some(purchase_body(water_and_coffee())),
        )
        .await;
    assert_eq!(created, StatusCode::CREATED);
    let id = doc["id"].as_str().unwrap().to_owned();
    let list_path = format!("{}{day}", paths::INVENTORY_PURCHASES);
    let listed = shop.get(&list_path).await;
    let item_path = one_item(paths::INVENTORY_PURCHASE, &id);
    let (changed, changed_doc) = shop
        .as_director(
            Method::PUT,
            &item_path,
            Some(json!({
                "warehouse": 1,
                "paid": true,
                "lines": [{ "product_id": WATER, "qty": 10, "price": 6_000 }]
            })),
        )
        .await;
    let (deleted, _) = shop.as_director(Method::DELETE, &item_path, None).await;
    let after_deleting = shop.get(&list_path).await;
    assert!(doc["code"].as_str().unwrap().starts_with("PN-"));
    assert_eq!(
        (
            doc["total"].as_i64(),
            doc["lines"][0]["name"].as_str(),
            doc["lines"][0]["unit"].as_str(),
            doc["lines"][1]["amount"].as_i64(),
            listed["count"].as_i64(),
            listed["total"].as_i64(),
            listed["rows"][0]["id"].as_str(),
        ),
        (
            Some(370_000),
            Some("Nước suối"),
            Some("Chai"),
            Some(250_000),
            Some(1),
            Some(370_000),
            Some(id.as_str())
        )
    );
    assert_eq!(
        (
            changed,
            changed_doc["total"].as_i64(),
            changed_doc["warehouse"].as_i64(),
            changed_doc["paid"].as_bool(),
            changed_doc["code"] == doc["code"],
            deleted,
            after_deleting["count"].as_i64(),
            after_deleting["total"].as_i64(),
        ),
        (
            StatusCode::OK,
            Some(60_000),
            Some(1),
            Some(true),
            true,
            StatusCode::NO_CONTENT,
            Some(0),
            Some(0)
        )
    );
    let code = doc["code"].as_str().unwrap();
    assert_eq!(
        audit_rows(&shop, "stock_docs").await,
        vec![
            (
                String::from("DATA_ADD"),
                format!("Tạo phiếu nhập {code} (2 dòng, 370.000 đ)")
            ),
            (
                String::from("DATA_EDIT"),
                format!("Sửa phiếu nhập {code} (1 dòng, 60.000 đ)")
            ),
            (
                String::from("DATA_DELETE"),
                format!("Xóa phiếu nhập {code} (1 dòng, 60.000 đ)")
            ),
        ]
    );
}

#[tokio::test]
async fn a_purchase_can_name_a_supplier_and_the_list_filters_by_supplier_and_warehouse() {
    let shop = open_inventory_shop().await;
    let day = today_query(&shop).await;
    let (_, supplier) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_SUPPLIERS,
            Some(json!({ "name": "Cô Lan" })),
        )
        .await;
    let supplier_id = supplier["id"].as_str().unwrap().to_owned();
    let lines = json!([{ "product_id": WATER, "qty": 1, "price": 5_000 }]);
    let from_supplier = json!({ "warehouse": 0, "supplier_id": supplier_id, "lines": lines });
    let in_kitchen = json!({ "warehouse": 1, "lines": lines });
    for body in [from_supplier, in_kitchen] {
        shop.as_director(Method::POST, paths::INVENTORY_PURCHASES, Some(body))
            .await;
    }
    assert_eq!(
        (
            purchase_count(&shop, &day).await,
            purchase_count(&shop, &format!("{day}&supplier={supplier_id}")).await,
            purchase_count(&shop, &format!("{day}&warehouse=1")).await,
            purchase_count(&shop, &format!("{day}&warehouse=1&supplier={supplier_id}")).await,
        ),
        (Some(2), Some(1), Some(1), Some(0))
    );
    let listed = shop
        .get(&format!(
            "{}{day}&supplier={supplier_id}",
            paths::INVENTORY_PURCHASES
        ))
        .await;
    assert_eq!(listed["rows"][0]["supplier_name"].as_str(), Some("Cô Lan"));
}

#[tokio::test]
async fn a_stock_out_is_kept_apart_from_the_purchases_and_carries_no_money() {
    let shop = open_inventory_shop().await;
    let day = today_query(&shop).await;
    let (created, doc) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_STOCK_OUTS,
            Some(json!({
                "warehouse": 1,
                "note": "hỏng",
                "lines": [{ "product_id": WATER, "qty": 3, "price": 9_000 }]
            })),
        )
        .await;
    let id = doc["id"].as_str().unwrap().to_owned();
    let purchases = shop
        .get(&format!("{}{day}", paths::INVENTORY_PURCHASES))
        .await;
    let stock_outs = shop
        .get(&format!("{}{day}", paths::INVENTORY_STOCK_OUTS))
        .await;
    let (as_purchase, _) = shop
        .as_director(
            Method::PUT,
            &one_item(paths::INVENTORY_PURCHASE, &id),
            Some(purchase_body(water_and_coffee())),
        )
        .await;
    assert_eq!(
        (
            created,
            doc["code"].as_str().map(|code| &code[..3]),
            doc["total"].as_i64(),
            doc["lines"][0]["price"].as_i64(),
            purchases["count"].as_i64(),
            stock_outs["count"].as_i64(),
            as_purchase
        ),
        (
            StatusCode::CREATED,
            Some("PX-"),
            Some(0),
            Some(0),
            Some(0),
            Some(1),
            StatusCode::NOT_FOUND
        )
    );
}

#[tokio::test]
async fn a_document_with_a_missing_part_is_refused_with_a_reason_and_leaves_no_row() {
    let shop = open_inventory_shop().await;
    let day = today_query(&shop).await;
    let attempts = [
        purchase_body(json!([])),
        json!({ "warehouse": 9, "lines": [{ "product_id": WATER, "qty": 1, "price": 1 }] }),
        purchase_body(json!([{ "product_id": "prod-404", "qty": 1, "price": 1 }])),
        purchase_body(json!([{ "product_id": WATER, "qty": 0, "price": 1 }])),
        json!({ "warehouse": 0, "supplier_id": "sup-404", "lines": [{ "product_id": WATER, "qty": 1, "price": 1 }] }),
    ];
    let mut messages = Vec::new();
    for body in attempts {
        let (status, error) = shop
            .as_director(Method::POST, paths::INVENTORY_PURCHASES, Some(body))
            .await;
        messages.push((status, error["message"].as_str().map(str::to_owned)));
    }
    let listed = shop
        .get(&format!("{}{day}", paths::INVENTORY_PURCHASES))
        .await;
    assert_eq!(
        messages,
        vec![
            (
                StatusCode::BAD_REQUEST,
                Some(String::from("Vui lòng thêm ít nhất một dòng hàng"))
            ),
            (
                StatusCode::BAD_REQUEST,
                Some(String::from("Kho không tồn tại"))
            ),
            (
                StatusCode::BAD_REQUEST,
                Some(String::from("Mặt hàng không tồn tại"))
            ),
            (
                StatusCode::BAD_REQUEST,
                Some(String::from(
                    "Số lượng phải lớn hơn 0 và không quá 1.000.000"
                ))
            ),
            (
                StatusCode::BAD_REQUEST,
                Some(String::from("Nhà cung cấp không tồn tại"))
            ),
        ]
    );
    assert_eq!(listed["count"].as_i64(), Some(0));
}

#[tokio::test]
async fn a_range_that_runs_backwards_is_refused() {
    let shop = open_inventory_shop().await;
    let (status, _) = shop
        .as_director(
            Method::GET,
            &format!(
                "{}?from=2026-12-09&to=2026-12-01",
                paths::INVENTORY_PURCHASES
            ),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

const STOCK_VIEW: &str = "HANGHOA.KIEMKHO.XEM";
const STOCKTAKE_CREATE: &str = "HANGHOA.KIEMKHO.TAO";
const STOCKTAKE_APPLY: &str = "HANGHOA.KIEMKHO.DIEUCHINH";

async fn post_purchase(shop: &Shop) {
    let (status, _) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_PURCHASES,
            Some(purchase_body(water_and_coffee())),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
}

async fn stock_rows(shop: &Shop) -> Vec<(String, f64, f64)> {
    let day = today_query(shop).await;
    let rows = shop.get(&format!("{}{day}", paths::INVENTORY_STOCK)).await;
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap().to_owned(),
                row["adjusted"].as_f64().unwrap(),
                row["closing"].as_f64().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_stock_and_stocktake_endpoint_refuses_staff_without_its_permission_code() {
    let shop = open_inventory_shop().await;
    let day = today_query(&shop).await;
    let counts = json!({ "lines": [] });
    let attempts = [
        (
            Method::GET,
            format!("{}{day}", paths::INVENTORY_STOCK),
            None,
        ),
        (Method::GET, String::from(paths::INVENTORY_STOCKTAKES), None),
        (
            Method::POST,
            String::from(paths::INVENTORY_STOCKTAKES),
            None,
        ),
        (Method::GET, one_item(paths::INVENTORY_STOCKTAKE, "x"), None),
        (
            Method::PUT,
            one_item(paths::INVENTORY_STOCKTAKE, "x"),
            Some(counts),
        ),
        (
            Method::POST,
            one_item(paths::INVENTORY_STOCKTAKE_APPLY, "x"),
            None,
        ),
        (
            Method::POST,
            one_item(paths::INVENTORY_STOCKTAKE_CANCEL, "x"),
            None,
        ),
    ];
    let mut statuses = Vec::new();
    for (method, path, body) in attempts {
        statuses.push(shop.as_cashier(method, &path, body).await.0);
    }
    assert_eq!(statuses, vec![StatusCode::FORBIDDEN; 7]);
}

#[tokio::test]
async fn viewing_creating_and_applying_a_stocktake_are_three_separate_codes() {
    let shop = open_inventory_shop().await;
    shop.grant_cashier(&[STOCK_VIEW]).await;
    let stocktakes = String::from(paths::INVENTORY_STOCKTAKES);
    let viewing = shop.as_cashier(Method::GET, &stocktakes, None).await.0;
    let creating_without_code = shop.as_cashier(Method::POST, &stocktakes, None).await.0;
    shop.grant_cashier(&[STOCKTAKE_CREATE]).await;
    let (creating, sheet) = shop.as_cashier(Method::POST, &stocktakes, None).await;
    let id = sheet["id"].as_str().unwrap().to_owned();
    let counting = shop
        .as_cashier(
            Method::PUT,
            &one_item(paths::INVENTORY_STOCKTAKE, &id),
            Some(json!({ "lines": [{ "product_id": WATER, "counted_qty": 5 }] })),
        )
        .await
        .0;
    let applying_without_code = shop
        .as_cashier(
            Method::POST,
            &one_item(paths::INVENTORY_STOCKTAKE_APPLY, &id),
            None,
        )
        .await
        .0;
    let (_, second_sheet) = shop.as_cashier(Method::POST, &stocktakes, None).await;
    let cancelling = shop
        .as_cashier(
            Method::POST,
            &one_item(
                paths::INVENTORY_STOCKTAKE_CANCEL,
                second_sheet["id"].as_str().unwrap(),
            ),
            None,
        )
        .await
        .0;
    shop.grant_cashier(&[STOCKTAKE_APPLY]).await;
    let applying = shop
        .as_cashier(
            Method::POST,
            &one_item(paths::INVENTORY_STOCKTAKE_APPLY, &id),
            None,
        )
        .await
        .0;
    assert_eq!(
        (
            viewing,
            creating_without_code,
            creating,
            counting,
            applying_without_code,
            cancelling,
            applying
        ),
        (
            StatusCode::OK,
            StatusCode::FORBIDDEN,
            StatusCode::CREATED,
            StatusCode::OK,
            StatusCode::FORBIDDEN,
            StatusCode::OK,
            StatusCode::OK
        )
    );
}

#[tokio::test]
async fn a_stocktake_is_created_counted_applied_and_then_the_stock_equals_the_count() {
    let shop = open_inventory_shop().await;
    post_purchase(&shop).await;
    let (created, sheet) = shop
        .as_director(Method::POST, paths::INVENTORY_STOCKTAKES, None)
        .await;
    let id = sheet["id"].as_str().unwrap().to_owned();
    let item_path = one_item(paths::INVENTORY_STOCKTAKE, &id);
    let (counted, counted_sheet) = shop
        .as_director(
            Method::PUT,
            &item_path,
            Some(json!({ "lines": [
                { "product_id": WATER, "counted_qty": 20 },
                { "product_id": COFFEE, "counted_qty": 3 },
            ] })),
        )
        .await;
    let (applied, applied_sheet) = shop
        .as_director(
            Method::POST,
            &one_item(paths::INVENTORY_STOCKTAKE_APPLY, &id),
            None,
        )
        .await;
    let code = sheet["code"].as_str().unwrap();
    assert_eq!(
        (
            created,
            code.starts_with("KK-"),
            sheet["status"].as_str(),
            sheet["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|line| (
                    line["name"].as_str().unwrap(),
                    line["system_qty"].as_f64().unwrap()
                ))
                .collect::<Vec<_>>(),
        ),
        (
            StatusCode::CREATED,
            true,
            Some("draft"),
            vec![("Bánh tráng", 0.0), ("Cà phê đá", 2.5), ("Nước suối", 24.0)]
        )
    );
    assert_eq!(
        (
            counted,
            counted_sheet["total_items"].as_i64(),
            counted_sheet["total_short"].as_f64(),
            counted_sheet["total_over"].as_f64(),
            applied,
            applied_sheet["status"].as_str(),
        ),
        (
            StatusCode::OK,
            Some(2),
            Some(4.0),
            Some(0.5),
            StatusCode::OK,
            Some("applied")
        )
    );
    assert_eq!(
        stock_rows(&shop).await,
        vec![
            (String::from("Bánh tráng"), 0.0, 0.0),
            (String::from("Cà phê đá"), 0.5, 3.0),
            (String::from("Nước suối"), -4.0, 20.0),
        ]
    );
    assert_eq!(
        audit_rows(&shop, "stocktakes").await,
        vec![
            (
                String::from("DATA_ADD"),
                format!("Tạo phiếu kiểm kho {code} (3 mặt hàng)")
            ),
            (
                String::from("DATA_EDIT"),
                format!("Áp dụng phiếu kiểm kho {code} (2 mặt hàng, thiếu 4, thừa 0,5)")
            ),
        ]
    );
}

#[tokio::test]
async fn a_closed_stocktake_answers_409_and_a_cancelled_one_leaves_the_stock_alone() {
    let shop = open_inventory_shop().await;
    post_purchase(&shop).await;
    let stocktakes = String::from(paths::INVENTORY_STOCKTAKES);
    let (_, applied) = shop.as_director(Method::POST, &stocktakes, None).await;
    let (_, cancelled) = shop.as_director(Method::POST, &stocktakes, None).await;
    let applied_id = applied["id"].as_str().unwrap().to_owned();
    let cancelled_id = cancelled["id"].as_str().unwrap().to_owned();
    let count = json!({ "lines": [{ "product_id": WATER, "counted_qty": 1 }] });
    shop.as_director(
        Method::PUT,
        &one_item(paths::INVENTORY_STOCKTAKE, &cancelled_id),
        Some(count.clone()),
    )
    .await;
    let (cancel_status, cancelled_sheet) = shop
        .as_director(
            Method::POST,
            &one_item(paths::INVENTORY_STOCKTAKE_CANCEL, &cancelled_id),
            None,
        )
        .await;
    shop.as_director(
        Method::PUT,
        &one_item(paths::INVENTORY_STOCKTAKE, &applied_id),
        Some(count.clone()),
    )
    .await;
    let applied_path = one_item(paths::INVENTORY_STOCKTAKE_APPLY, &applied_id);
    shop.as_director(Method::POST, &applied_path, None).await;
    let (again, again_error) = shop.as_director(Method::POST, &applied_path, None).await;
    let (late_count, _) = shop
        .as_director(
            Method::PUT,
            &one_item(paths::INVENTORY_STOCKTAKE, &applied_id),
            Some(count),
        )
        .await;
    let listed = shop.get(paths::INVENTORY_STOCKTAKES).await;
    assert_eq!(
        (
            cancel_status,
            cancelled_sheet["status"].as_str(),
            again,
            again_error["code"].as_str(),
            late_count,
            listed
                .as_array()
                .unwrap()
                .iter()
                .map(|head| head["status"].as_str().unwrap())
                .collect::<Vec<_>>(),
        ),
        (
            StatusCode::OK,
            Some("cancelled"),
            StatusCode::CONFLICT,
            Some("stocktake_closed"),
            StatusCode::CONFLICT,
            vec!["cancelled", "applied"]
        )
    );
    let water = stock_rows(&shop)
        .await
        .into_iter()
        .find(|(name, _, _)| name == "Nước suối")
        .unwrap();
    assert_eq!(water, (String::from("Nước suối"), -23.0, 1.0));
}

#[tokio::test]
async fn a_count_with_a_bad_number_or_a_product_off_the_sheet_is_refused() {
    let shop = open_inventory_shop().await;
    let (_, sheet) = shop
        .as_director(Method::POST, paths::INVENTORY_STOCKTAKES, None)
        .await;
    let path = one_item(paths::INVENTORY_STOCKTAKE, sheet["id"].as_str().unwrap());
    let mut answers = Vec::new();
    for count in [
        json!({ "lines": [{ "product_id": WATER, "counted_qty": -1 }] }),
        json!({ "lines": [{ "product_id": "prod-404", "counted_qty": 1 }] }),
    ] {
        let (status, error) = shop.as_director(Method::PUT, &path, Some(count)).await;
        answers.push((status, error["message"].as_str().map(str::to_owned)));
    }
    assert_eq!(
        answers,
        vec![
            (
                StatusCode::BAD_REQUEST,
                Some(String::from("Số đếm phải từ 0 đến 1.000.000"))
            ),
            (
                StatusCode::BAD_REQUEST,
                Some(String::from("Mặt hàng không có trong phiếu kiểm kho"))
            ),
        ]
    );
}

#[tokio::test]
async fn the_stock_of_a_backwards_range_is_refused_and_a_missing_stocktake_is_not_found() {
    let shop = open_inventory_shop().await;
    let (backwards, _) = shop
        .as_director(
            Method::GET,
            &format!("{}?from=2026-12-09&to=2026-12-01", paths::INVENTORY_STOCK),
            None,
        )
        .await;
    let (missing, _) = shop
        .as_director(
            Method::GET,
            &one_item(paths::INVENTORY_STOCKTAKE, "nothing"),
            None,
        )
        .await;
    assert_eq!(
        (backwards, missing),
        (StatusCode::BAD_REQUEST, StatusCode::NOT_FOUND)
    );
}

#[tokio::test]
async fn the_dashboard_adds_the_purchase_documents_of_today_and_not_those_deleted() {
    let shop = open_inventory_shop().await;
    post_purchase(&shop).await;
    let (_, deleted) = shop
        .as_director(
            Method::POST,
            paths::INVENTORY_PURCHASES,
            Some(purchase_body(
                json!([{ "product_id": WATER, "qty": 1, "price": 9_000 }]),
            )),
        )
        .await;
    shop.as_director(
        Method::DELETE,
        &one_item(paths::INVENTORY_PURCHASE, deleted["id"].as_str().unwrap()),
        None,
    )
    .await;
    let dashboard = shop.get(paths::REPORT_DASHBOARD).await;
    assert_eq!(
        (
            dashboard["today"]["purchases"].as_i64(),
            dashboard["yesterday"]["purchases"].as_i64()
        ),
        (Some(370_000), Some(0))
    );
}

#[tokio::test]
async fn the_supplier_code_alone_is_enough_to_manage_suppliers() {
    let shop = open_inventory_shop().await;
    shop.grant_cashier(&[SUPPLIER_CODE]).await;
    let (status, _) = shop
        .as_cashier(
            Method::POST,
            paths::INVENTORY_SUPPLIERS,
            Some(json!({ "name": "Cô Lan" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
}
