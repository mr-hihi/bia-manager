pub mod docs;
pub mod stock;
pub mod stocktake;
pub mod suppliers;

use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::inventory::{
    DocKind, DocLine, SYSTEM_STAFF, Warehouse, build_code, build_code_stem, line_amount,
};
use chrono::NaiveDate;
use rusqlite::{Connection, Transaction, params};

use crate::app::AppState;
use crate::clock;
use crate::error::ApiResult;
use crate::seed::{ShopConfig, build_seed_id, id_prefixes};
use crate::store::catalog::{self, meta_keys};

const OPENING_DONE: &str = "done";

#[derive(Debug, Clone)]
pub struct Stamp {
    pub staff_id: Id,
    pub at: UtcMs,
    pub day: NaiveDate,
}

impl Stamp {
    pub fn new(staff_id: &Id, at: UtcMs, clock: &LocalClock) -> Stamp {
        Stamp {
            staff_id: staff_id.clone(),
            at,
            day: clock.business_day(at),
        }
    }
}

pub fn next_code(conn: &Connection, prefix: &str, day: NaiveDate) -> ApiResult<String> {
    let stem = build_code_stem(prefix, day);
    let first_number_position = i64::try_from(stem.chars().count() + 1).unwrap_or(i64::MAX);
    let last_number: u32 = conn.query_row(
        "SELECT COALESCE(MAX(CAST(SUBSTR(code, ?2) AS INTEGER)), 0) FROM \
         (SELECT code FROM stock_docs UNION ALL SELECT code FROM stocktakes) \
         WHERE code LIKE ?1",
        params![format!("{stem}%"), first_number_position],
        |row| row.get(0),
    )?;
    Ok(build_code(prefix, day, last_number + 1))
}

pub fn find_warehouses(conn: &Connection) -> ApiResult<Vec<Warehouse>> {
    let warehouses = conn
        .prepare("SELECT id, name FROM warehouses ORDER BY id")?
        .query_map([], |row| {
            Ok(Warehouse {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(warehouses)
}

pub fn ensure_opening(tx: &Transaction, cfg: &ShopConfig, now: UtcMs) -> ApiResult<bool> {
    if catalog::find_meta(tx, meta_keys::INVENTORY_OPENING)?.is_some() {
        return Ok(false);
    }
    for inventory in &cfg.inventories {
        tx.execute(
            "INSERT OR IGNORE INTO warehouses (id, name) VALUES (?1, ?2)",
            params![inventory.id, inventory.name],
        )?;
    }
    if let Some(warehouse) = cfg.inventories.first() {
        let lines = find_opening_lines(tx, cfg)?;
        if !lines.is_empty() {
            let clock = catalog::find_club(tx)?.clock();
            let stamp = Stamp::new(&Id::from(SYSTEM_STAFF), now, &clock);
            docs::insert_doc(
                tx,
                &docs::NewDoc {
                    kind: DocKind::Opening,
                    warehouse: warehouse.id,
                    supplier_id: None,
                    note: "",
                    paid: false,
                    lines: &lines,
                },
                &stamp,
            )?;
        }
    }
    catalog::save_meta(tx, meta_keys::INVENTORY_OPENING, OPENING_DONE)?;
    Ok(true)
}

pub async fn ensure_opening_on_start(state: &AppState) -> ApiResult<bool> {
    let data_dir = state.cfg.data_dir.clone();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if catalog::find_meta(&tx, meta_keys::INVENTORY_OPENING)?.is_some() {
                return Ok(false);
            }
            let cfg = ShopConfig::load(&data_dir)?;
            let created = ensure_opening(&tx, &cfg, clock::now())?;
            tx.commit()?;
            Ok(created)
        })
        .await
}

fn find_opening_lines(conn: &Connection, cfg: &ShopConfig) -> ApiResult<Vec<DocLine>> {
    let mut lines = Vec::new();
    for seed in cfg
        .products
        .iter()
        .filter(|seed| seed.stock_at_capture != 0)
    {
        let product_id = build_seed_id(id_prefixes::PRODUCT, seed.id);
        let Some(product) = catalog::find_product(conn, &product_id)? else {
            continue;
        };
        let qty = seed.stock_at_capture as f64;
        lines.push(DocLine {
            product_id,
            name: product.name,
            unit: product.unit,
            qty,
            price: product.cost_price,
            amount: line_amount(qty, product.cost_price),
        });
    }
    Ok(lines)
}

#[cfg(test)]
pub(crate) mod test_support {
    use bia_core::catalog::Product;
    use bia_core::inventory::{DocInput, DocLineInput, StockDoc};
    use bia_core::money::Vnd;
    use bia_core::testkit::{ids, sample_catalog};

    use super::*;
    use crate::store::test_db::migrated_connection;

    pub const WATER: &str = "prd-1";
    pub const COFFEE: &str = "prd-2";
    pub const RICE_PAPER: &str = "prd-3";
    pub const WATER_COST: i64 = 6_000;

    pub fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    pub fn clock() -> LocalClock {
        LocalClock::default()
    }

    pub fn stamp_on(day_of_month: u32, hour: u16) -> Stamp {
        stamp_at(clock().from_local(day(day_of_month), hour * 60))
    }

    pub fn stamp_at(at: UtcMs) -> Stamp {
        Stamp::new(&Id::from("staff-1"), at, &clock())
    }

    pub fn add_products(conn: &Connection, product_ids: [&str; 3]) {
        let sample = sample_catalog();
        for category in &sample.categories {
            catalog::insert_category(conn, category).unwrap();
        }
        for (product, id) in sample.products.iter().zip(product_ids) {
            catalog::insert_product(
                conn,
                &Product {
                    id: Id::from(id),
                    cost_price: WATER_COST,
                    ..product.clone()
                },
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO warehouses (id, name) VALUES (0, 'Kho Bar'), (1, 'Kho Bếp')",
            [],
        )
        .unwrap();
    }

    pub fn record_doc(
        conn: &mut Connection,
        kind: DocKind,
        stamp: &Stamp,
        lines: &[(&str, f64, Vnd)],
    ) -> StockDoc {
        let input = DocInput {
            warehouse: 0,
            supplier_id: None,
            note: String::new(),
            paid: false,
            lines: lines
                .iter()
                .map(|&(product, qty, price)| DocLineInput {
                    product_id: Id::from(product),
                    unit: String::new(),
                    qty,
                    price,
                })
                .collect(),
        };
        let tx = conn.transaction().unwrap();
        let doc = docs::create(&tx, kind, &input, stamp).unwrap();
        tx.commit().unwrap();
        doc
    }

    pub fn add_sample_products(conn: &Connection) {
        add_products(conn, [ids::WATER, ids::COFFEE, ids::RICE_PAPER]);
    }

    pub fn shop_with_products() -> Connection {
        let conn = migrated_connection();
        add_products(&conn, [WATER, COFFEE, RICE_PAPER]);
        conn
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{COFFEE, WATER, WATER_COST, day, shop_with_products};
    use super::*;
    use crate::store::test_db::migrated_connection;

    fn insert_doc_row(conn: &Connection, code: &str) {
        conn.execute(
            "INSERT INTO stock_docs (id, code, kind, warehouse, at, business_day, created_by) \
             VALUES (?1, ?1, 'purchase', 0, 0, '2026-12-09', 'staff-1')",
            [code],
        )
        .unwrap();
    }

    fn insert_stocktake_row(conn: &Connection, code: &str) {
        conn.execute(
            "INSERT INTO stocktakes (id, code, status, period_end, created_by, created_at) \
             VALUES (?1, ?1, 'draft', 0, 'staff-1', 0)",
            [code],
        )
        .unwrap();
    }

    fn seed_with_stock(stock: &[(i64, i64)]) -> ShopConfig {
        let mut cfg = ShopConfig::sample().unwrap();
        let template = cfg.products[0].clone();
        cfg.products = stock
            .iter()
            .map(|(id, quantity)| crate::seed::SeedProduct {
                id: *id,
                stock_at_capture: *quantity,
                ..template.clone()
            })
            .collect();
        cfg
    }

    fn run_opening_twice(conn: &mut Connection, cfg: &ShopConfig) -> [bool; 2] {
        [(); 2].map(|()| {
            let tx = conn.transaction().unwrap();
            let created = ensure_opening(&tx, cfg, UtcMs(1_800_000_000_000)).unwrap();
            tx.commit().unwrap();
            created
        })
    }

    fn opening_docs(conn: &Connection) -> Vec<(String, String, i64, i32)> {
        conn.prepare("SELECT code, kind, total, warehouse FROM stock_docs")
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn opening_lines(conn: &Connection) -> Vec<(String, f64, i64)> {
        conn.prepare("SELECT product_id, qty, amount FROM stock_doc_lines ORDER BY rowid")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn the_next_code_counts_up_inside_a_day_and_starts_again_on_a_new_day() {
        let conn = shop_with_products();
        let first = next_code(&conn, "PN", day(9)).unwrap();
        insert_doc_row(&conn, &first);
        let second = next_code(&conn, "PN", day(9)).unwrap();
        insert_doc_row(&conn, "PN-20261209-009");
        insert_doc_row(&conn, "PX-20261209-050");
        insert_doc_row(&conn, "PN-20261208-077");
        assert_eq!(
            (
                first,
                second,
                next_code(&conn, "PN", day(9)).unwrap(),
                next_code(&conn, "PX", day(9)).unwrap(),
                next_code(&conn, "PN", day(10)).unwrap(),
            ),
            (
                String::from("PN-20261209-001"),
                String::from("PN-20261209-002"),
                String::from("PN-20261209-010"),
                String::from("PX-20261209-051"),
                String::from("PN-20261210-001"),
            )
        );
    }

    #[test]
    fn the_next_code_goes_past_999_by_the_number_and_not_by_the_text() {
        let conn = shop_with_products();
        insert_doc_row(&conn, "PN-20261209-999");
        assert_eq!(next_code(&conn, "PN", day(9)).unwrap(), "PN-20261209-1000");
        insert_doc_row(&conn, "PN-20261209-1000");
        assert_eq!(next_code(&conn, "PN", day(9)).unwrap(), "PN-20261209-1001");
    }

    #[test]
    fn the_next_code_of_a_stocktake_counts_after_the_stocktakes_of_the_day() {
        let conn = shop_with_products();
        insert_stocktake_row(&conn, "KK-20261209-004");
        assert_eq!(next_code(&conn, "KK", day(9)).unwrap(), "KK-20261209-005");
    }

    #[test]
    fn the_opening_stock_is_created_once_from_the_seed_for_the_products_still_in_the_shop() {
        let mut conn = shop_with_products();
        let cfg = seed_with_stock(&[(1, 81), (2, -5), (3, 0), (99, 7)]);
        let created = run_opening_twice(&mut conn, &cfg);
        let docs = opening_docs(&conn);
        assert_eq!(created, [true, false]);
        assert_eq!(docs.len(), 1);
        assert!(docs[0].0.starts_with("TD-"));
        assert_eq!(
            (docs[0].1.as_str(), docs[0].2, docs[0].3),
            ("opening", 76 * WATER_COST, 0)
        );
        assert_eq!(
            opening_lines(&conn),
            vec![
                (String::from(WATER), 81.0, 81 * WATER_COST),
                (String::from(COFFEE), -5.0, -5 * WATER_COST),
            ]
        );
    }

    #[test]
    fn the_opening_stock_marks_itself_done_even_when_no_product_has_stock() {
        let mut conn = shop_with_products();
        let cfg = seed_with_stock(&[(1, 0)]);
        assert_eq!(run_opening_twice(&mut conn, &cfg), [true, false]);
        assert_eq!(opening_docs(&conn), Vec::new());
    }

    #[test]
    fn the_warehouses_of_the_seed_are_stored_and_listed_by_id() {
        let mut conn = migrated_connection();
        run_opening_twice(&mut conn, &ShopConfig::sample().unwrap());
        assert_eq!(
            find_warehouses(&conn).unwrap(),
            vec![
                Warehouse {
                    id: 0,
                    name: String::from("Kho Bar/Thu Ngân")
                },
                Warehouse {
                    id: 1,
                    name: String::from("Kho Bếp")
                },
            ]
        );
    }
}
