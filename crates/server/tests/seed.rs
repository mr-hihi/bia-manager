use std::path::Path;

use bia_core::catalog::{
    Catalog, Category, ClubSettings, PriceBand, Product, PromoKind, Promotion, Table, TaxGroup,
};
use bia_core::ids::{Id, UtcMs};
use bia_core::perm;
use bia_server::app::test_support::open_seeded_state;
use bia_server::inventory::ensure_opening;
use bia_server::seed::{ShopConfig, seed_if_empty, seed_on_first_start};
use bia_server::store::catalog::{load, meta_keys};
use bia_server::store::test_db::migrated_connection;
use rusqlite::Connection;
use serde_json::Value;

const SEEDED_TABLES: [&str; 9] = [
    "table_types",
    "tables",
    "price_bands",
    "categories",
    "units",
    "products",
    "promotions",
    "roles",
    "permissions",
];

fn seed_once(conn: &mut Connection) -> bool {
    let tx = conn.transaction().unwrap();
    let seeded = seed_if_empty(&tx, Path::new("no-data-folder")).unwrap();
    tx.commit().unwrap();
    seeded
}

fn seeded_connection() -> Connection {
    let mut conn = migrated_connection();
    seed_once(&mut conn);
    conn
}

fn seeded_catalog() -> Catalog {
    load(&seeded_connection()).unwrap()
}

fn count_rows(conn: &Connection) -> Vec<i64> {
    SEEDED_TABLES
        .iter()
        .map(|table| {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
        })
        .collect()
}

fn counts_and_version_after_seeding_twice() -> (bool, Vec<i64>, i64) {
    let mut conn = seeded_connection();
    let seeded_again = seed_once(&mut conn);
    let version = load(&conn).unwrap().version;
    (seeded_again, count_rows(&conn), version)
}

fn find_meta_json(key: &str) -> Value {
    let text: String = seeded_connection()
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn seeded_permission_codes() -> Vec<String> {
    let conn = seeded_connection();
    let mut statement = conn
        .prepare("SELECT code FROM permissions ORDER BY rowid")
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<String>>>()
        .unwrap()
}

fn core_codes_missing_from_the_seed() -> Vec<&'static str> {
    let seeded = seeded_permission_codes();
    perm::ALL_CODES
        .iter()
        .copied()
        .filter(|code| !seeded.iter().any(|seeded_code| seeded_code == code))
        .collect()
}

fn find_table(catalog: &Catalog, id: &str) -> Table {
    catalog.table(&Id::from(id)).unwrap().clone()
}

fn table_names_in_load_order(catalog: &Catalog) -> Vec<String> {
    catalog
        .tables
        .iter()
        .map(|table| table.name.clone())
        .collect()
}

fn count_products_in(catalog: &Catalog, category_id: &str) -> usize {
    catalog
        .products
        .iter()
        .filter(|product| product.category_id.as_str() == category_id)
        .count()
}

fn role_summaries(catalog: &Catalog) -> Vec<(String, String, bool, usize)> {
    catalog
        .roles
        .iter()
        .map(|role| {
            (
                role.id.to_string(),
                role.name.clone(),
                role.is_director,
                role.codes.len(),
            )
        })
        .collect()
}

async fn catalog_after_first_start_and_second_seed() -> (Catalog, bool) {
    let (_dir, state) = open_seeded_state().await;
    let seeded_again = seed_on_first_start(&state).await.unwrap();
    let catalog = state.catalog.read().await.clone();
    (catalog, seeded_again)
}

#[test]
fn the_first_seed_writes_the_whole_shop_config_at_catalog_version_1() {
    let conn = seeded_connection();
    assert_eq!(count_rows(&conn), vec![3, 7, 1, 5, 7, 9, 1, 5, 98]);
    assert_eq!(load(&conn).unwrap().version, 1);
}

#[test]
fn seeding_again_adds_no_row_and_keeps_the_version() {
    assert_eq!(
        counts_and_version_after_seeding_twice(),
        (false, vec![3, 7, 1, 5, 7, 9, 1, 5, 98], 1)
    );
}

#[test]
fn the_club_takes_the_shop_name_business_day_and_flags() {
    assert_eq!(
        seeded_catalog().club,
        ClubSettings {
            name: String::from("Quán Bi-a"),
            hotline: String::new(),
            address: String::new(),
            tz_offset_min: 420,
            business_day_start_min: 480,
            vat_game_pct: 0,
            vat_product_pct: 0,
            fee_game_pct: 0,
            fee_product_pct: 0,
            round_play_line_up_1000: true,
            total_not_rounded: false,
            merge_discounts: false,
            allow_discount_game: true,
            allow_discount_product: true,
            allow_print_temp: false,
            return_product_enabled: true,
            ..ClubSettings::default()
        }
    );
}

#[test]
fn the_tea_table_charges_1_dong_a_minute_and_sorts_after_the_numbered_tables() {
    let catalog = seeded_catalog();
    assert_eq!(
        find_table(&catalog, "tbl-7"),
        Table {
            id: Id::from("tbl-7"),
            name: String::from("Bàn trà"),
            type_id: Id::from("tt-3"),
            price_per_minute: 1,
            color: String::from("#2F8F9D"),
            active: true,
            sort: 1_000,
        }
    );
    assert_eq!(
        table_names_in_load_order(&catalog),
        [
            "Bàn 1",
            "Bàn 2",
            "Bàn 3",
            "Bàn 4",
            "Bàn 5",
            "Bàn 6",
            "Bàn trà"
        ]
    );
}

#[test]
fn the_morning_band_covers_every_day_from_8_to_12_at_500() {
    assert_eq!(
        seeded_catalog().price_bands,
        vec![PriceBand {
            id: Id::from("pb-1"),
            table_type_id: Id::from("tt-1"),
            start_min: 480,
            end_min: 720,
            price_per_minute: 500,
            days: PriceBand::EVERY_DAY,
        }]
    );
}

#[test]
fn a_product_keeps_its_price_unit_and_print_area_and_is_on_sale() {
    assert_eq!(
        seeded_catalog().product(&Id::from("prd-1")),
        Some(&Product {
            id: Id::from("prd-1"),
            name: String::from("Nước tăng lực"),
            category_id: Id::from("cat-1"),
            unit: String::from("Lon"),
            price: 40_000,
            cost_price: 0,
            special_price: None,
            vat_pct: None,
            print_area: String::from("Bar"),
            active: true,
            tax_group: TaxGroup::GoodsLinkedService,
            photo: None,
        })
    );
}

#[test]
fn every_product_is_on_sale_and_linked_to_service() {
    let catalog = seeded_catalog();
    assert_eq!(
        catalog
            .products
            .iter()
            .filter(|product| product.active && product.tax_group == TaxGroup::GoodsLinkedService)
            .count(),
        9
    );
}

#[test]
fn products_without_a_category_go_to_the_uncategorized_category() {
    let catalog = seeded_catalog();
    assert_eq!(
        catalog
            .categories
            .iter()
            .find(|category| category.id.as_str() == "cat-0"),
        Some(&Category {
            id: Id::from("cat-0"),
            name: String::from("Chưa phân loại"),
            sort: 0,
        })
    );
    assert_eq!(count_products_in(&catalog, "cat-0"), 1);
}

#[test]
fn the_student_promotion_is_a_percent_off_play_in_vietnam_time() {
    assert_eq!(
        seeded_catalog().promotion(&Id::from("promo-1")),
        Some(&Promotion {
            id: Id::from("promo-1"),
            name: String::from("Học Sinh"),
            kind: PromoKind::Percent,
            starts_at: UtcMs(1_704_070_800_000),
            ends_at: UtcMs(1_893_366_000_000),
            game_value: 10,
            product_value: 0,
            category_ids: Vec::new(),
            active: true,
        })
    );
}

#[test]
fn the_five_roles_keep_their_codes_and_only_the_director_is_director() {
    assert_eq!(
        role_summaries(&seeded_catalog()),
        vec![
            (String::from("role-1"), String::from("Giám đốc"), true, 98),
            (String::from("role-2"), String::from("Quản lý"), false, 88),
            (String::from("role-3"), String::from("Thu Ngân"), false, 21),
            (String::from("role-4"), String::from("Phục vụ"), false, 18),
            (String::from("role-5"), String::from("Lễ tân"), false, 18),
        ]
    );
}

#[test]
fn staff_roles_only_sell_count_stock_hand_over_and_clock_in() {
    let catalog = seeded_catalog();
    let beyond_their_work: Vec<_> = catalog
        .roles
        .iter()
        .filter(|role| ["role-3", "role-4", "role-5"].contains(&role.id.as_str()))
        .flat_map(|role| &role.codes)
        .filter(|code| {
            let is_selling = code.starts_with("BANHANG.") && !code.starts_with("BANHANG.DATBAN.");
            let is_other_duty = [
                perm::HANGHOA_KIEMKHO_XEM,
                perm::HANGHOA_KIEMKHO_TAO,
                perm::NHANVIEN_CHAMCONG,
            ]
            .contains(&code.as_str());
            !is_selling && !is_other_duty
        })
        .collect();
    assert_eq!(beyond_their_work, Vec::<&String>::new());
}

#[test]
fn only_the_cashier_discounts_by_hand_moves_the_start_and_pays_without_a_receipt() {
    let catalog = seeded_catalog();
    let held = ["role-3", "role-4", "role-5"].map(|id| {
        let role = catalog.roles.iter().find(|role| role.id.as_str() == id);
        [
            perm::BANHANG_GIAMGIA,
            perm::BANHANG_DOIGIO,
            perm::BANHANG_THANHTOAN_KHONGIN,
        ]
        .map(|code| role.unwrap().codes.iter().any(|held| held == code))
    });
    assert_eq!(held, [[true; 3], [false; 3], [false; 3]]);
}

#[test]
fn every_permission_code_the_core_checks_is_seeded() {
    assert_eq!(core_codes_missing_from_the_seed(), Vec::<&str>::new());
}

#[test]
fn booking_maintenance_and_printer_settings_are_kept_in_meta() {
    assert_eq!(
        find_meta_json(meta_keys::BOOKING_SETTINGS)["Hold_Minutes"],
        Value::from(15)
    );
    assert_eq!(
        find_meta_json(meta_keys::MAINTENANCE)["cloth_change_alert_hours"],
        Value::from(1_000)
    );
    assert_eq!(
        find_meta_json(meta_keys::PRINTERS)[0]["name"],
        Value::from("Máy in hóa đơn")
    );
}

fn opening_stock_after_two_runs(conn: &mut Connection) -> (Vec<bool>, i64, i64, i64) {
    let cfg = ShopConfig::sample().unwrap();
    let created = (0..2)
        .map(|_| {
            let tx = conn.transaction().unwrap();
            let created = ensure_opening(&tx, &cfg, UtcMs(1_800_000_000_000)).unwrap();
            tx.commit().unwrap();
            created
        })
        .collect();
    let count = |sql: &str| conn.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    (
        created,
        count("SELECT COUNT(*) FROM stock_docs WHERE kind = 'opening'"),
        count("SELECT COUNT(*) FROM stock_doc_lines"),
        count("SELECT COUNT(*) FROM warehouses"),
    )
}

#[test]
fn the_opening_stock_is_one_document_with_a_line_for_each_seeded_product_that_has_stock() {
    let with_stock = ShopConfig::sample()
        .unwrap()
        .products
        .iter()
        .filter(|product| product.stock_at_capture != 0)
        .count();
    let mut conn = seeded_connection();
    assert_eq!(
        opening_stock_after_two_runs(&mut conn),
        (vec![true, false], 1, i64::try_from(with_stock).unwrap(), 2)
    );
    assert!(with_stock > 0);
}

#[tokio::test]
async fn the_first_start_loads_the_seeded_catalog_and_a_second_seed_does_nothing() {
    let (catalog, seeded_again) = catalog_after_first_start_and_second_seed().await;
    assert_eq!(catalog, seeded_catalog());
    assert!(!seeded_again);
}
