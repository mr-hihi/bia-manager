use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use bia_core::ids::Id;
use bia_core::inventory::{
    CountForm, DocFilter, DocInput, DocKind, DocList, MAX_SUPPLIER_ADDRESS_CHARS,
    MAX_SUPPLIER_NAME_CHARS, MAX_SUPPLIER_NOTE_CHARS, MAX_SUPPLIER_PHONE_CHARS, StockDoc,
    StockQuery, StockRow, Stocktake, StocktakeHead, Supplier, SupplierForm, Warehouse,
    describe_qty,
};
use bia_core::perm;
use bia_core::sync::paths;
use serde::Deserialize;

use super::admin_edit::{AdminCaller, Change, describe_amount, describe_edit, find_or_not_found};
use super::input::{require_ordered_range, require_text, trim_within};
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult};
use crate::inventory::{self, Stamp, docs, stock, stocktake, suppliers};
use crate::store::audit::{actions, tables};

const SUPPLIER_READERS: [&str; 4] = [
    perm::HANGHOA_NHACUNGCAP,
    perm::HANGHOA_NHAPKHO_XEM,
    perm::HANGHOA_NHAPKHO_THEM,
    perm::HANGHOA_NHAPKHO_SUA,
];
const WAREHOUSE_READERS: [&str; 5] = [
    perm::HANGHOA_NHAPKHO_XEM,
    perm::HANGHOA_NHAPKHO_THEM,
    perm::HANGHOA_XUATKHO_XEM,
    perm::HANGHOA_XUATKHO_THEM,
    perm::HANGHOA_KIEMKHO_XEM,
];

struct DocPerms {
    view: &'static str,
    add: &'static str,
    edit: &'static str,
    remove: &'static str,
}

const PURCHASE_PERMS: DocPerms = DocPerms {
    view: perm::HANGHOA_NHAPKHO_XEM,
    add: perm::HANGHOA_NHAPKHO_THEM,
    edit: perm::HANGHOA_NHAPKHO_SUA,
    remove: perm::HANGHOA_NHAPKHO_XOA,
};
const STOCK_OUT_PERMS: DocPerms = DocPerms {
    view: perm::HANGHOA_XUATKHO_XEM,
    add: perm::HANGHOA_XUATKHO_THEM,
    edit: perm::HANGHOA_XUATKHO_SUA,
    remove: perm::HANGHOA_XUATKHO_XOA,
};

#[derive(Debug, Default, Deserialize)]
struct SupplierSearch {
    #[serde(default)]
    q: String,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::INVENTORY_WAREHOUSES, get(list_warehouses))
        .route(
            paths::INVENTORY_SUPPLIERS,
            get(list_suppliers).post(post_supplier),
        )
        .route(
            paths::INVENTORY_SUPPLIER,
            put(put_supplier).delete(delete_supplier),
        )
        .merge(doc_routes(
            paths::INVENTORY_PURCHASES,
            paths::INVENTORY_PURCHASE,
            DocKind::Purchase,
        ))
        .merge(doc_routes(
            paths::INVENTORY_STOCK_OUTS,
            paths::INVENTORY_STOCK_OUT,
            DocKind::Out,
        ))
        .route(paths::INVENTORY_STOCK, get(get_stock))
        .route(
            paths::INVENTORY_STOCKTAKES,
            get(list_stocktakes).post(post_stocktake),
        )
        .route(
            paths::INVENTORY_STOCKTAKE,
            get(get_stocktake).put(put_stocktake_count),
        )
        .route(paths::INVENTORY_STOCKTAKE_APPLY, post(apply_stocktake))
        .route(paths::INVENTORY_STOCKTAKE_CANCEL, post(cancel_stocktake))
}

fn doc_routes(collection: &str, item: &str, kind: DocKind) -> Router<AppState> {
    Router::new()
        .route(collection, get(list_docs).post(post_doc))
        .route(item, put(put_doc).delete(delete_doc))
        .layer(Extension(kind))
}

fn doc_perms(kind: DocKind) -> &'static DocPerms {
    match kind {
        DocKind::Out => &STOCK_OUT_PERMS,
        DocKind::Purchase | DocKind::Opening => &PURCHASE_PERMS,
    }
}

async fn list_warehouses(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Warehouse>>> {
    actor.require_any(&WAREHOUSE_READERS)?;
    let warehouses = state
        .db
        .call(|conn| inventory::find_warehouses(conn))
        .await?;
    Ok(Json(warehouses))
}

async fn list_suppliers(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(search): Query<SupplierSearch>,
) -> ApiResult<Json<Vec<Supplier>>> {
    actor.require_any(&SUPPLIER_READERS)?;
    let found = state
        .db
        .call(move |conn| suppliers::list_active(conn, &search.q))
        .await?;
    Ok(Json(found))
}

async fn post_supplier(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<SupplierForm>,
) -> ApiResult<(StatusCode, Json<Supplier>)> {
    actor.require(perm::HANGHOA_NHACUNGCAP)?;
    let supplier = validate_supplier(form)?.into_supplier(Id::new_v7());
    let caller = AdminCaller::new(&actor, client);
    let saved = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            suppliers::save(&tx, &supplier)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_ADD,
                    table_name: tables::SUPPLIERS,
                    record_id: supplier.id.to_string(),
                    description: format!("Thêm nhà cung cấp {}", supplier.name),
                },
            )?;
            tx.commit()?;
            Ok(supplier)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn put_supplier(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(supplier_id): Path<Id>,
    Json(form): Json<SupplierForm>,
) -> ApiResult<Json<Supplier>> {
    actor.require(perm::HANGHOA_NHACUNGCAP)?;
    let form = validate_supplier(form)?;
    let caller = AdminCaller::new(&actor, client);
    let saved = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let current =
                find_or_not_found(suppliers::find_active(&tx, &supplier_id)?, "nhà cung cấp")?;
            let updated = form.into_supplier(current.id.clone());
            if updated != current {
                suppliers::save(&tx, &updated)?;
                caller.record(
                    &tx,
                    Change {
                        action: actions::DATA_EDIT,
                        table_name: tables::SUPPLIERS,
                        record_id: updated.id.to_string(),
                        description: describe_supplier_change(&current, &updated),
                    },
                )?;
            }
            tx.commit()?;
            Ok(updated)
        })
        .await?;
    Ok(Json(saved))
}

async fn delete_supplier(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(supplier_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::HANGHOA_NHACUNGCAP)?;
    let caller = AdminCaller::new(&actor, client);
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let current =
                find_or_not_found(suppliers::find_active(&tx, &supplier_id)?, "nhà cung cấp")?;
            suppliers::save(
                &tx,
                &Supplier {
                    active: false,
                    ..current.clone()
                },
            )?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_DELETE,
                    table_name: tables::SUPPLIERS,
                    record_id: current.id.to_string(),
                    description: format!("Ẩn nhà cung cấp {}", current.name),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_docs(
    actor: CurrentStaff,
    Extension(kind): Extension<DocKind>,
    State(state): State<AppState>,
    Query(filter): Query<DocFilter>,
) -> ApiResult<Json<DocList>> {
    actor.require(doc_perms(kind).view)?;
    require_ordered_range(filter.from, filter.to)?;
    let list = state
        .db
        .call(move |conn| docs::list(conn, kind, &filter))
        .await?;
    Ok(Json(list))
}

async fn post_doc(
    actor: CurrentStaff,
    Extension(kind): Extension<DocKind>,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(input): Json<DocInput>,
) -> ApiResult<(StatusCode, Json<StockDoc>)> {
    actor.require(doc_perms(kind).add)?;
    let clock = state.catalog.read().await.clock();
    let stamp = Stamp::new(&actor.id, clock::now(), &clock);
    let caller = AdminCaller::new(&actor, client);
    let doc = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let doc = docs::create(&tx, kind, &input, &stamp)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_ADD,
                    table_name: tables::STOCK_DOCS,
                    record_id: doc.id.to_string(),
                    description: describe_doc("Tạo", &doc),
                },
            )?;
            tx.commit()?;
            Ok(doc)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(doc)))
}

async fn put_doc(
    actor: CurrentStaff,
    Extension(kind): Extension<DocKind>,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(doc_id): Path<Id>,
    Json(input): Json<DocInput>,
) -> ApiResult<Json<StockDoc>> {
    actor.require(doc_perms(kind).edit)?;
    let caller = AdminCaller::new(&actor, client);
    let doc = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let updated = docs::update(&tx, kind, &doc_id, &input)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_EDIT,
                    table_name: tables::STOCK_DOCS,
                    record_id: updated.id.to_string(),
                    description: describe_doc("Sửa", &updated),
                },
            )?;
            tx.commit()?;
            Ok(updated)
        })
        .await?;
    Ok(Json(doc))
}

async fn delete_doc(
    actor: CurrentStaff,
    Extension(kind): Extension<DocKind>,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(doc_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(doc_perms(kind).remove)?;
    let caller = AdminCaller::new(&actor, client);
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let removed = docs::delete(&tx, kind, &doc_id)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_DELETE,
                    table_name: tables::STOCK_DOCS,
                    record_id: removed.id.to_string(),
                    description: describe_doc("Xóa", &removed),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_stock(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<StockQuery>,
) -> ApiResult<Json<Vec<StockRow>>> {
    actor.require(perm::HANGHOA_KIEMKHO_XEM)?;
    require_ordered_range(query.from, query.to)?;
    let rows = state
        .db
        .call(move |conn| stock::stock(conn, query.from, query.to))
        .await?;
    Ok(Json(rows))
}

async fn list_stocktakes(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<StocktakeHead>>> {
    actor.require(perm::HANGHOA_KIEMKHO_XEM)?;
    let heads = state.db.call(|conn| stocktake::list(conn)).await?;
    Ok(Json(heads))
}

async fn get_stocktake(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Path(stocktake_id): Path<Id>,
) -> ApiResult<Json<Stocktake>> {
    actor.require(perm::HANGHOA_KIEMKHO_XEM)?;
    let sheet = state
        .db
        .call(move |conn| {
            find_or_not_found(stocktake::find(conn, &stocktake_id)?, "phiếu kiểm kho")
        })
        .await?;
    Ok(Json(sheet))
}

async fn post_stocktake(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
) -> ApiResult<(StatusCode, Json<Stocktake>)> {
    actor.require(perm::HANGHOA_KIEMKHO_TAO)?;
    let clock = state.catalog.read().await.clock();
    let stamp = Stamp::new(&actor.id, clock::now(), &clock);
    let caller = AdminCaller::new(&actor, client);
    let sheet = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let sheet = stocktake::create(&tx, &stamp)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_ADD,
                    table_name: tables::STOCKTAKES,
                    record_id: sheet.head.id.to_string(),
                    description: format!(
                        "Tạo phiếu kiểm kho {} ({} mặt hàng)",
                        sheet.head.code,
                        sheet.lines.len()
                    ),
                },
            )?;
            tx.commit()?;
            Ok(sheet)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(sheet)))
}

async fn put_stocktake_count(
    actor: CurrentStaff,
    State(state): State<AppState>,
    Path(stocktake_id): Path<Id>,
    Json(form): Json<CountForm>,
) -> ApiResult<Json<Stocktake>> {
    actor.require(perm::HANGHOA_KIEMKHO_TAO)?;
    if let Some(problem) = form.describe_problem() {
        return Err(ApiError::invalid_input(problem));
    }
    let sheet = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let sheet = stocktake::count(&tx, &stocktake_id, &form.lines)?;
            tx.commit()?;
            Ok(sheet)
        })
        .await?;
    Ok(Json(sheet))
}

async fn apply_stocktake(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(stocktake_id): Path<Id>,
) -> ApiResult<Json<Stocktake>> {
    actor.require(perm::HANGHOA_KIEMKHO_DIEUCHINH)?;
    let clock = state.catalog.read().await.clock();
    let stamp = Stamp::new(&actor.id, clock::now(), &clock);
    let caller = AdminCaller::new(&actor, client);
    let sheet = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let sheet = stocktake::apply(&tx, &stocktake_id, &stamp)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_EDIT,
                    table_name: tables::STOCKTAKES,
                    record_id: sheet.head.id.to_string(),
                    description: describe_stocktake_application(&sheet.head),
                },
            )?;
            tx.commit()?;
            Ok(sheet)
        })
        .await?;
    Ok(Json(sheet))
}

async fn cancel_stocktake(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(stocktake_id): Path<Id>,
) -> ApiResult<Json<Stocktake>> {
    actor.require_any(&[perm::HANGHOA_KIEMKHO_TAO, perm::HANGHOA_KIEMKHO_DIEUCHINH])?;
    let caller = AdminCaller::new(&actor, client);
    let sheet = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let sheet = stocktake::cancel(&tx, &stocktake_id)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_DELETE,
                    table_name: tables::STOCKTAKES,
                    record_id: sheet.head.id.to_string(),
                    description: format!("Hủy phiếu kiểm kho {}", sheet.head.code),
                },
            )?;
            tx.commit()?;
            Ok(sheet)
        })
        .await?;
    Ok(Json(sheet))
}

fn describe_stocktake_application(head: &StocktakeHead) -> String {
    format!(
        "Áp dụng phiếu kiểm kho {} ({} mặt hàng, thiếu {}, thừa {})",
        head.code,
        head.total_items,
        describe_qty(head.total_short),
        describe_qty(head.total_over)
    )
}

fn validate_supplier(form: SupplierForm) -> ApiResult<SupplierForm> {
    Ok(SupplierForm {
        name: require_text(&form.name, MAX_SUPPLIER_NAME_CHARS, "Tên nhà cung cấp")?,
        phone: trim_within(&form.phone, MAX_SUPPLIER_PHONE_CHARS, "Số điện thoại")?,
        address: trim_within(&form.address, MAX_SUPPLIER_ADDRESS_CHARS, "Địa chỉ")?,
        note: trim_within(&form.note, MAX_SUPPLIER_NOTE_CHARS, "Ghi chú")?,
    })
}

fn describe_supplier_change(current: &Supplier, updated: &Supplier) -> String {
    describe_edit(
        "nhà cung cấp",
        &current.name,
        vec![
            (
                current.name != updated.name,
                format!("đổi tên thành {}", updated.name),
            ),
            (
                current.phone != updated.phone,
                String::from("đổi số điện thoại"),
            ),
            (
                current.address != updated.address,
                String::from("đổi địa chỉ"),
            ),
            (current.note != updated.note, String::from("đổi ghi chú")),
        ],
    )
}

fn describe_doc(verb: &str, doc: &StockDoc) -> String {
    let money = if doc.kind == DocKind::Purchase {
        format!(", {}", describe_amount(doc.total))
    } else {
        String::new()
    };
    format!(
        "{verb} phiếu {} {} ({} dòng{money})",
        doc.kind.label(),
        doc.code,
        doc.lines.len()
    )
}

#[cfg(test)]
mod tests {
    use bia_core::inventory::DocLine;
    use chrono::NaiveDate;

    use super::*;

    fn supplier(name: &str, phone: &str) -> Supplier {
        Supplier {
            id: Id::from("sup-1"),
            name: String::from(name),
            phone: String::from(phone),
            address: String::new(),
            note: String::new(),
            active: true,
        }
    }

    fn doc(kind: DocKind, lines: usize, total: i64) -> StockDoc {
        StockDoc {
            id: Id::from("doc-1"),
            code: String::from("PN-20261209-001"),
            kind,
            warehouse: 0,
            supplier_id: None,
            supplier_name: None,
            at: bia_core::ids::UtcMs(0),
            business_day: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
            note: String::new(),
            paid: false,
            total,
            created_by: String::new(),
            lines: (0..lines)
                .map(|index| DocLine {
                    product_id: Id::from(format!("prd-{index}")),
                    name: String::new(),
                    unit: String::new(),
                    qty: 1.0,
                    price: 0,
                    amount: 0,
                })
                .collect(),
        }
    }

    #[test]
    fn a_supplier_change_names_only_what_changed() {
        assert_eq!(
            describe_supplier_change(&supplier("Đại lý A", "0911"), &supplier("Đại lý B", "0911")),
            "Sửa nhà cung cấp Đại lý A: đổi tên thành Đại lý B"
        );
        assert_eq!(
            describe_supplier_change(&supplier("Đại lý A", "0911"), &supplier("Đại lý A", "0922")),
            "Sửa nhà cung cấp Đại lý A: đổi số điện thoại"
        );
    }

    #[test]
    fn a_purchase_is_described_with_its_money_and_a_stock_out_without() {
        assert_eq!(
            describe_doc("Tạo", &doc(DocKind::Purchase, 2, 370_000)),
            "Tạo phiếu nhập PN-20261209-001 (2 dòng, 370.000 đ)"
        );
        assert_eq!(
            describe_doc("Xóa", &doc(DocKind::Out, 1, 0)),
            "Xóa phiếu xuất PN-20261209-001 (1 dòng)"
        );
    }

    #[test]
    fn an_applied_stocktake_is_described_with_its_counts() {
        let head = StocktakeHead {
            id: Id::from("kk-1"),
            code: String::from("KK-20261209-001"),
            status: bia_core::inventory::StocktakeStatus::Applied,
            period_start: None,
            period_end: bia_core::ids::UtcMs(0),
            created_by: String::new(),
            created_at: bia_core::ids::UtcMs(0),
            applied_at: None,
            applied_by: None,
            total_items: 12,
            total_short: 2.5,
            total_over: 0.0,
        };
        assert_eq!(
            describe_stocktake_application(&head),
            "Áp dụng phiếu kiểm kho KK-20261209-001 (12 mặt hàng, thiếu 2,5, thừa 0)"
        );
    }

    #[test]
    fn a_supplier_form_is_trimmed_and_needs_a_name() {
        let form = |name: &str, phone: &str| SupplierForm {
            name: String::from(name),
            phone: String::from(phone),
            address: String::new(),
            note: String::new(),
        };
        assert_eq!(
            validate_supplier(form("  Cô Lan ", " 0922 ")),
            Ok(form("Cô Lan", "0922"))
        );
        assert_eq!(
            validate_supplier(form("   ", "")).map_err(|error| error.message),
            Err(String::from("Vui lòng nhập tên nhà cung cấp"))
        );
        assert_eq!(
            validate_supplier(form("Cô Lan", &"0".repeat(21))).map_err(|error| error.message),
            Err(String::from("Số điện thoại tối đa 20 ký tự"))
        );
    }

    #[test]
    fn stock_outs_and_purchases_are_guarded_by_their_own_permission_codes() {
        let guards = |kind| {
            let perms = doc_perms(kind);
            [perms.view, perms.add, perms.edit, perms.remove]
        };
        assert_eq!(
            guards(DocKind::Purchase),
            [
                "HANGHOA.NHAPKHO.XEM",
                "HANGHOA.NHAPKHO.THEM",
                "HANGHOA.NHAPKHO.SUA",
                "HANGHOA.NHAPKHO.XOA"
            ]
        );
        assert_eq!(
            guards(DocKind::Out),
            [
                "HANGHOA.XUATKHO.XEM",
                "HANGHOA.XUATKHO.THEM",
                "HANGHOA.XUATKHO.SUA",
                "HANGHOA.XUATKHO.XOA"
            ]
        );
    }
}
