use bia_core::catalog::{
    Catalog, Category, ClubSettings, Customer, PriceBand, Product, Promotion, Role, StaffBrief,
    Table, TableType, Unit,
};
use bia_core::ids::{Id, UtcMs};
use bia_core::perm::Permission;
use bia_core::state::SessionStatus;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::{
    get_id, parse_date_column, parse_enum_column, parse_json_column, to_enum_column, to_json_column,
};
use crate::error::ApiResult;

const CATALOG_VERSION_KEY: &str = "catalog_version";
const TABLE_TYPE_COLUMNS: &str = "id, name, sort";
const TABLE_COLUMNS: &str = "id, name, type_id, price_per_minute, color, active, sort";
const PRICE_BAND_COLUMNS: &str = "id, table_type_id, start_min, end_min, price_per_minute, days";
const CATEGORY_COLUMNS: &str = "id, name, sort";
const UNIT_COLUMNS: &str = "id, name";
const PRODUCT_COLUMNS: &str = "id, name, category_id, unit, price, cost_price, special_price, \
     vat_pct, print_area, active, tax_group, \
     (SELECT key FROM product_photos WHERE product_id = products.id)";
const PROMOTION_COLUMNS: &str = "id, name, kind, starts_at, ends_at, game_value, product_value, \
     category_ids, active";
const CUSTOMER_COLUMNS: &str = "id, name, phone, card_code, birth_date, discount_game_pct, \
     discount_product_pct, accumulate_pct, active";

pub mod meta_keys {
    pub const BOOKING_SETTINGS: &str = "booking_settings";
    pub const DATA_ID: &str = "data_id";
    pub const INVENTORY_OPENING: &str = "inventory_opening";
    pub const MAINTENANCE: &str = "maintenance";
    pub const PRINTERS: &str = "printers";
    pub const QR_ON_RECEIPT: &str = "qr_on_receipt";
}

pub fn load(conn: &Connection) -> ApiResult<Catalog> {
    Ok(Catalog {
        version: version(conn)?,
        club: find_club(conn)?,
        table_types: find_all(
            conn,
            &format!("SELECT {TABLE_TYPE_COLUMNS} FROM table_types ORDER BY sort, rowid"),
            row_to_table_type,
        )?,
        tables: find_all(
            conn,
            &format!("SELECT {TABLE_COLUMNS} FROM tables ORDER BY sort, rowid"),
            row_to_table,
        )?,
        price_bands: find_all(
            conn,
            &format!(
                "SELECT {PRICE_BAND_COLUMNS} FROM price_bands \
                 ORDER BY table_type_id, start_min, rowid"
            ),
            row_to_price_band,
        )?,
        categories: find_all(
            conn,
            &format!("SELECT {CATEGORY_COLUMNS} FROM categories ORDER BY sort, rowid"),
            row_to_category,
        )?,
        units: find_all(
            conn,
            &format!("SELECT {UNIT_COLUMNS} FROM units ORDER BY rowid"),
            row_to_unit,
        )?,
        products: find_all(
            conn,
            &format!("SELECT {PRODUCT_COLUMNS} FROM products ORDER BY rowid"),
            row_to_product,
        )?,
        promotions: find_all(
            conn,
            &format!("SELECT {PROMOTION_COLUMNS} FROM promotions ORDER BY rowid"),
            row_to_promotion,
        )?,
        customers: find_all(
            conn,
            &format!("SELECT {CUSTOMER_COLUMNS} FROM customers ORDER BY rowid"),
            row_to_customer,
        )?,
        roles: find_all(
            conn,
            "SELECT id, name, is_director, codes FROM roles ORDER BY rowid",
            row_to_role,
        )?,
        staff: find_all(
            conn,
            "SELECT id, name, role_id, active FROM staff ORDER BY rowid",
            row_to_staff_brief,
        )?,
    })
}

pub fn version(conn: &Connection) -> ApiResult<i64> {
    let version = conn
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM meta WHERE key = ?1",
            [CATALOG_VERSION_KEY],
            |row| row.get(0),
        )
        .optional()?;
    Ok(version.unwrap_or(0))
}

pub fn bump_version(tx: &Transaction) -> ApiResult<i64> {
    let version = tx.query_row(
        "INSERT INTO meta (key, value) VALUES (?1, '1') \
         ON CONFLICT (key) DO UPDATE SET value = CAST(value AS INTEGER) + 1 \
         RETURNING CAST(value AS INTEGER)",
        [CATALOG_VERSION_KEY],
        |row| row.get(0),
    )?;
    Ok(version)
}

pub fn save_meta(conn: &Connection, key: &str, json: &str) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, json],
    )?;
    Ok(())
}

pub fn save_club(conn: &Connection, club: &ClubSettings) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO club (id, data) VALUES (1, ?1) \
         ON CONFLICT (id) DO UPDATE SET data = excluded.data",
        [to_json_column(club)?],
    )?;
    Ok(())
}

pub fn insert_table_type(conn: &Connection, table_type: &TableType) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO table_types (id, name, sort) VALUES (?1, ?2, ?3)",
        params![table_type.id.as_str(), table_type.name, table_type.sort],
    )?;
    Ok(())
}

pub fn insert_table(conn: &Connection, table: &Table) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO tables (id, name, type_id, price_per_minute, color, active, sort) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            table.id.as_str(),
            table.name,
            table.type_id.as_str(),
            table.price_per_minute,
            table.color,
            table.active,
            table.sort,
        ],
    )?;
    Ok(())
}

pub fn insert_price_band(conn: &Connection, band: &PriceBand) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO price_bands (id, table_type_id, start_min, end_min, price_per_minute, days) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            band.id.as_str(),
            band.table_type_id.as_str(),
            band.start_min,
            band.end_min,
            band.price_per_minute,
            band.days,
        ],
    )?;
    Ok(())
}

pub fn find_table_type(conn: &Connection, table_type_id: &Id) -> ApiResult<Option<TableType>> {
    find_by_id(
        conn,
        &format!("SELECT {TABLE_TYPE_COLUMNS} FROM table_types WHERE id = ?1"),
        table_type_id,
        row_to_table_type,
    )
}

pub fn find_table(conn: &Connection, table_id: &Id) -> ApiResult<Option<Table>> {
    find_by_id(
        conn,
        &format!("SELECT {TABLE_COLUMNS} FROM tables WHERE id = ?1"),
        table_id,
        row_to_table,
    )
}

pub fn find_price_band(conn: &Connection, band_id: &Id) -> ApiResult<Option<PriceBand>> {
    find_by_id(
        conn,
        &format!("SELECT {PRICE_BAND_COLUMNS} FROM price_bands WHERE id = ?1"),
        band_id,
        row_to_price_band,
    )
}

pub fn next_table_type_sort(conn: &Connection) -> ApiResult<i32> {
    find_next_sort(conn, "SELECT COALESCE(MAX(sort), 0) + 1 FROM table_types")
}

pub fn next_table_sort(conn: &Connection) -> ApiResult<i32> {
    find_next_sort(conn, "SELECT COALESCE(MAX(sort), 0) + 1 FROM tables")
}

pub fn update_table_type(conn: &Connection, table_type: &TableType) -> ApiResult<()> {
    conn.execute(
        "UPDATE table_types SET name = ?2 WHERE id = ?1",
        params![table_type.id.as_str(), table_type.name],
    )?;
    Ok(())
}

pub fn update_table(conn: &Connection, table: &Table) -> ApiResult<()> {
    conn.execute(
        "UPDATE tables SET name = ?2, type_id = ?3, price_per_minute = ?4, color = ?5, \
         active = ?6 WHERE id = ?1",
        params![
            table.id.as_str(),
            table.name,
            table.type_id.as_str(),
            table.price_per_minute,
            table.color,
            table.active,
        ],
    )?;
    Ok(())
}

pub fn update_price_band(conn: &Connection, band: &PriceBand) -> ApiResult<()> {
    conn.execute(
        "UPDATE price_bands SET table_type_id = ?2, start_min = ?3, end_min = ?4, \
         price_per_minute = ?5, days = ?6 WHERE id = ?1",
        params![
            band.id.as_str(),
            band.table_type_id.as_str(),
            band.start_min,
            band.end_min,
            band.price_per_minute,
            band.days,
        ],
    )?;
    Ok(())
}

pub fn set_table_active(conn: &Connection, table_id: &Id, active: bool) -> ApiResult<bool> {
    let changed = conn.execute(
        "UPDATE tables SET active = ?2 WHERE id = ?1",
        params![table_id.as_str(), active],
    )?;
    Ok(changed > 0)
}

pub fn delete_table_type(conn: &Connection, table_type_id: &Id) -> ApiResult<bool> {
    delete_by_id(conn, "DELETE FROM table_types WHERE id = ?1", table_type_id)
}

pub fn delete_table(conn: &Connection, table_id: &Id) -> ApiResult<bool> {
    delete_by_id(conn, "DELETE FROM tables WHERE id = ?1", table_id)
}

pub fn delete_price_band(conn: &Connection, band_id: &Id) -> ApiResult<bool> {
    delete_by_id(conn, "DELETE FROM price_bands WHERE id = ?1", band_id)
}

pub fn has_tables_of_type(conn: &Connection, table_type_id: &Id) -> ApiResult<bool> {
    is_found(
        conn,
        "SELECT EXISTS (SELECT 1 FROM tables WHERE type_id = ?1)",
        table_type_id,
    )
}

pub fn has_table_history(conn: &Connection, table_id: &Id) -> ApiResult<bool> {
    is_found(
        conn,
        "SELECT EXISTS (SELECT 1 FROM sessions s WHERE s.table_id = ?1 OR EXISTS ( \
             SELECT 1 FROM json_each(s.data, '$.segments') segment \
             WHERE json_extract(segment.value, '$.table_id') = ?1))",
        table_id,
    )
}

pub fn has_open_session(conn: &Connection, table_id: &Id) -> ApiResult<bool> {
    let is_open = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE table_id = ?1 AND status != ?2)",
        params![table_id.as_str(), to_enum_column(&SessionStatus::Paid)?],
        |row| row.get(0),
    )?;
    Ok(is_open)
}

pub fn find_category(conn: &Connection, category_id: &Id) -> ApiResult<Option<Category>> {
    find_by_id(
        conn,
        &format!("SELECT {CATEGORY_COLUMNS} FROM categories WHERE id = ?1"),
        category_id,
        row_to_category,
    )
}

pub fn find_unit(conn: &Connection, unit_id: &Id) -> ApiResult<Option<Unit>> {
    find_by_id(
        conn,
        &format!("SELECT {UNIT_COLUMNS} FROM units WHERE id = ?1"),
        unit_id,
        row_to_unit,
    )
}

pub fn find_product(conn: &Connection, product_id: &Id) -> ApiResult<Option<Product>> {
    find_by_id(
        conn,
        &format!("SELECT {PRODUCT_COLUMNS} FROM products WHERE id = ?1"),
        product_id,
        row_to_product,
    )
}

pub fn find_promotion(conn: &Connection, promotion_id: &Id) -> ApiResult<Option<Promotion>> {
    find_by_id(
        conn,
        &format!("SELECT {PROMOTION_COLUMNS} FROM promotions WHERE id = ?1"),
        promotion_id,
        row_to_promotion,
    )
}

pub fn find_meta(conn: &Connection, key: &str) -> ApiResult<Option<String>> {
    let found = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(found)
}

pub fn next_category_sort(conn: &Connection) -> ApiResult<i32> {
    find_next_sort(conn, "SELECT COALESCE(MAX(sort), 0) + 1 FROM categories")
}

pub fn update_category(conn: &Connection, category: &Category) -> ApiResult<()> {
    conn.execute(
        "UPDATE categories SET name = ?2 WHERE id = ?1",
        params![category.id.as_str(), category.name],
    )?;
    Ok(())
}

pub fn update_unit(conn: &Connection, unit: &Unit) -> ApiResult<()> {
    conn.execute(
        "UPDATE units SET name = ?2 WHERE id = ?1",
        params![unit.id.as_str(), unit.name],
    )?;
    Ok(())
}

pub fn rename_product_unit(conn: &Connection, old_name: &str, new_name: &str) -> ApiResult<()> {
    conn.execute(
        "UPDATE products SET unit = ?2 WHERE unit = ?1",
        params![old_name, new_name],
    )?;
    Ok(())
}

pub fn update_product(conn: &Connection, product: &Product) -> ApiResult<()> {
    conn.execute(
        "UPDATE products SET name = ?2, category_id = ?3, unit = ?4, price = ?5, \
         cost_price = ?6, special_price = ?7, vat_pct = ?8, print_area = ?9, active = ?10, \
         tax_group = ?11 WHERE id = ?1",
        params![
            product.id.as_str(),
            product.name,
            product.category_id.as_str(),
            product.unit,
            product.price,
            product.cost_price,
            product.special_price,
            product.vat_pct,
            product.print_area,
            product.active,
            to_enum_column(&product.tax_group)?,
        ],
    )?;
    Ok(())
}

pub fn update_promotion(conn: &Connection, promotion: &Promotion) -> ApiResult<()> {
    conn.execute(
        "UPDATE promotions SET name = ?2, kind = ?3, starts_at = ?4, ends_at = ?5, \
         game_value = ?6, product_value = ?7, category_ids = ?8, active = ?9 WHERE id = ?1",
        params![
            promotion.id.as_str(),
            promotion.name,
            to_enum_column(&promotion.kind)?,
            promotion.starts_at.0,
            promotion.ends_at.0,
            promotion.game_value,
            promotion.product_value,
            to_json_column(&promotion.category_ids)?,
            promotion.active,
        ],
    )?;
    Ok(())
}

pub fn set_product_active(conn: &Connection, product_id: &Id, active: bool) -> ApiResult<bool> {
    let changed = conn.execute(
        "UPDATE products SET active = ?2 WHERE id = ?1",
        params![product_id.as_str(), active],
    )?;
    Ok(changed > 0)
}

pub fn set_promotion_active(conn: &Connection, promotion_id: &Id, active: bool) -> ApiResult<bool> {
    let changed = conn.execute(
        "UPDATE promotions SET active = ?2 WHERE id = ?1",
        params![promotion_id.as_str(), active],
    )?;
    Ok(changed > 0)
}

pub fn delete_category(conn: &Connection, category_id: &Id) -> ApiResult<bool> {
    delete_by_id(conn, "DELETE FROM categories WHERE id = ?1", category_id)
}

pub fn delete_unit(conn: &Connection, unit_id: &Id) -> ApiResult<bool> {
    delete_by_id(conn, "DELETE FROM units WHERE id = ?1", unit_id)
}

pub fn delete_product(conn: &Connection, product_id: &Id) -> ApiResult<bool> {
    delete_by_id(conn, "DELETE FROM products WHERE id = ?1", product_id)
}

pub fn delete_promotion(conn: &Connection, promotion_id: &Id) -> ApiResult<bool> {
    delete_by_id(conn, "DELETE FROM promotions WHERE id = ?1", promotion_id)
}

pub fn has_products_in_category(conn: &Connection, category_id: &Id) -> ApiResult<bool> {
    is_found(
        conn,
        "SELECT EXISTS (SELECT 1 FROM products WHERE category_id = ?1)",
        category_id,
    )
}

pub fn is_unit_in_use(conn: &Connection, unit_name: &str) -> ApiResult<bool> {
    let is_in_use = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM products WHERE unit = ?1)",
        [unit_name],
        |row| row.get(0),
    )?;
    Ok(is_in_use)
}

pub fn has_product_history(conn: &Connection, product_id: &Id) -> ApiResult<bool> {
    is_found(
        conn,
        "SELECT EXISTS (SELECT 1 FROM bill_lines WHERE product_id = ?1) OR EXISTS ( \
             SELECT 1 FROM sessions s, json_each(s.data, '$.lines') line \
             WHERE json_extract(line.value, '$.product_id') = ?1)",
        product_id,
    )
}

pub fn has_promotion_history(conn: &Connection, promotion_id: &Id) -> ApiResult<bool> {
    is_found(
        conn,
        "SELECT EXISTS (SELECT 1 FROM bills WHERE promotion_id = ?1) OR EXISTS ( \
             SELECT 1 FROM sessions WHERE json_extract(data, '$.promotion_id') = ?1)",
        promotion_id,
    )
}

pub fn insert_category(conn: &Connection, category: &Category) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO categories (id, name, sort) VALUES (?1, ?2, ?3)",
        params![category.id.as_str(), category.name, category.sort],
    )?;
    Ok(())
}

pub fn insert_unit(conn: &Connection, unit: &Unit) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO units (id, name) VALUES (?1, ?2)",
        params![unit.id.as_str(), unit.name],
    )?;
    Ok(())
}

pub fn insert_product(conn: &Connection, product: &Product) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO products (id, name, category_id, unit, price, cost_price, special_price, \
         vat_pct, print_area, active, tax_group) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            product.id.as_str(),
            product.name,
            product.category_id.as_str(),
            product.unit,
            product.price,
            product.cost_price,
            product.special_price,
            product.vat_pct,
            product.print_area,
            product.active,
            to_enum_column(&product.tax_group)?,
        ],
    )?;
    Ok(())
}

pub fn insert_promotion(conn: &Connection, promotion: &Promotion) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO promotions (id, name, kind, starts_at, ends_at, game_value, product_value, \
         category_ids, active) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            promotion.id.as_str(),
            promotion.name,
            to_enum_column(&promotion.kind)?,
            promotion.starts_at.0,
            promotion.ends_at.0,
            promotion.game_value,
            promotion.product_value,
            to_json_column(&promotion.category_ids)?,
            promotion.active,
        ],
    )?;
    Ok(())
}

pub fn upsert_customer(conn: &Connection, customer: &Customer) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO customers (id, name, phone, card_code, birth_date, discount_game_pct, \
         discount_product_pct, accumulate_pct, active) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, phone = excluded.phone, \
         card_code = excluded.card_code, birth_date = excluded.birth_date, \
         discount_game_pct = excluded.discount_game_pct, \
         discount_product_pct = excluded.discount_product_pct, \
         accumulate_pct = excluded.accumulate_pct, active = excluded.active",
        params![
            customer.id.as_str(),
            customer.name,
            customer.phone,
            customer.card_code,
            customer.birth_date.map(|date| date.to_string()),
            customer.discount_game_pct,
            customer.discount_product_pct,
            customer.accumulate_pct,
            customer.active,
        ],
    )?;
    Ok(())
}

pub fn set_customer_active(conn: &Connection, customer_id: &Id, active: bool) -> ApiResult<bool> {
    let changed = conn.execute(
        "UPDATE customers SET active = ?2 WHERE id = ?1",
        params![customer_id.as_str(), active],
    )?;
    Ok(changed > 0)
}

pub fn find_customer(conn: &Connection, customer_id: &Id) -> ApiResult<Option<Customer>> {
    let found = conn
        .query_row(
            &format!("SELECT {CUSTOMER_COLUMNS} FROM customers WHERE id = ?1"),
            [customer_id.as_str()],
            row_to_customer,
        )
        .optional()?;
    Ok(found)
}

pub fn is_card_code_taken(conn: &Connection, card_code: &str, except_id: &Id) -> ApiResult<bool> {
    let is_taken = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM customers WHERE card_code = ?1 COLLATE NOCASE AND id != ?2)",
        params![card_code, except_id.as_str()],
        |row| row.get(0),
    )?;
    Ok(is_taken)
}

pub fn insert_role(conn: &Connection, role: &Role) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO roles (id, name, is_director, codes) VALUES (?1, ?2, ?3, ?4)",
        params![
            role.id.as_str(),
            role.name,
            role.is_director,
            to_json_column(&role.codes)?,
        ],
    )?;
    Ok(())
}

pub fn insert_permission(conn: &Connection, permission: &Permission) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO permissions (code, group_key, group_title, title, dangerous) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            permission.code,
            permission.group_key,
            permission.group_title,
            permission.title,
            permission.dangerous,
        ],
    )?;
    Ok(())
}

pub fn find_role(conn: &Connection, role_id: &Id) -> ApiResult<Option<Role>> {
    let found = conn
        .query_row(
            "SELECT id, name, is_director, codes FROM roles WHERE id = ?1",
            [role_id.as_str()],
            row_to_role,
        )
        .optional()?;
    Ok(found)
}

pub fn update_role_codes(tx: &Transaction, role_id: &Id, codes: &[String]) -> ApiResult<()> {
    tx.execute(
        "UPDATE roles SET codes = ?2 WHERE id = ?1",
        params![role_id.as_str(), to_json_column(&codes)?],
    )?;
    Ok(())
}

pub fn find_permissions(conn: &Connection) -> ApiResult<Vec<Permission>> {
    find_all(
        conn,
        "SELECT code, group_key, group_title, title, dangerous FROM permissions ORDER BY rowid",
        row_to_permission,
    )
}

pub fn find_club(conn: &Connection) -> ApiResult<ClubSettings> {
    let club = conn
        .query_row("SELECT data FROM club WHERE id = 1", [], |row| {
            parse_json_column(row, 0)
        })
        .optional()?;
    Ok(club.unwrap_or_default())
}

fn find_by_id<T>(
    conn: &Connection,
    sql: &str,
    id: &Id,
    row_to_item: fn(&Row) -> rusqlite::Result<T>,
) -> ApiResult<Option<T>> {
    let found = conn.query_row(sql, [id.as_str()], row_to_item).optional()?;
    Ok(found)
}

fn find_next_sort(conn: &Connection, sql: &str) -> ApiResult<i32> {
    let next_sort = conn.query_row(sql, [], |row| row.get(0))?;
    Ok(next_sort)
}

fn delete_by_id(conn: &Connection, sql: &str, id: &Id) -> ApiResult<bool> {
    let deleted = conn.execute(sql, [id.as_str()])?;
    Ok(deleted > 0)
}

fn is_found(conn: &Connection, sql: &str, id: &Id) -> ApiResult<bool> {
    let is_found = conn.query_row(sql, [id.as_str()], |row| row.get(0))?;
    Ok(is_found)
}

fn find_all<T>(
    conn: &Connection,
    sql: &str,
    row_to_item: fn(&Row) -> rusqlite::Result<T>,
) -> ApiResult<Vec<T>> {
    let mut statement = conn.prepare(sql)?;
    let items = statement
        .query_map([], row_to_item)?
        .collect::<rusqlite::Result<Vec<T>>>()?;
    Ok(items)
}

fn row_to_table_type(row: &Row) -> rusqlite::Result<TableType> {
    Ok(TableType {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        sort: row.get(2)?,
    })
}

fn row_to_table(row: &Row) -> rusqlite::Result<Table> {
    Ok(Table {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        type_id: get_id(row, 2)?,
        price_per_minute: row.get(3)?,
        color: row.get(4)?,
        active: row.get(5)?,
        sort: row.get(6)?,
    })
}

fn row_to_price_band(row: &Row) -> rusqlite::Result<PriceBand> {
    Ok(PriceBand {
        id: get_id(row, 0)?,
        table_type_id: get_id(row, 1)?,
        start_min: row.get(2)?,
        end_min: row.get(3)?,
        price_per_minute: row.get(4)?,
        days: row.get(5)?,
    })
}

fn row_to_category(row: &Row) -> rusqlite::Result<Category> {
    Ok(Category {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        sort: row.get(2)?,
    })
}

fn row_to_unit(row: &Row) -> rusqlite::Result<Unit> {
    Ok(Unit {
        id: get_id(row, 0)?,
        name: row.get(1)?,
    })
}

fn row_to_product(row: &Row) -> rusqlite::Result<Product> {
    Ok(Product {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        category_id: get_id(row, 2)?,
        unit: row.get(3)?,
        price: row.get(4)?,
        cost_price: row.get(5)?,
        special_price: row.get(6)?,
        vat_pct: row.get(7)?,
        print_area: row.get(8)?,
        active: row.get(9)?,
        tax_group: parse_enum_column(row, 10)?,
        photo: row.get(11)?,
    })
}

fn row_to_promotion(row: &Row) -> rusqlite::Result<Promotion> {
    Ok(Promotion {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        kind: parse_enum_column(row, 2)?,
        starts_at: UtcMs(row.get(3)?),
        ends_at: UtcMs(row.get(4)?),
        game_value: row.get(5)?,
        product_value: row.get(6)?,
        category_ids: parse_json_column(row, 7)?,
        active: row.get(8)?,
    })
}

fn row_to_customer(row: &Row) -> rusqlite::Result<Customer> {
    Ok(Customer {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        phone: row.get(2)?,
        card_code: row.get(3)?,
        birth_date: parse_date_column(row, 4)?,
        discount_game_pct: row.get(5)?,
        discount_product_pct: row.get(6)?,
        accumulate_pct: row.get(7)?,
        active: row.get(8)?,
    })
}

fn row_to_role(row: &Row) -> rusqlite::Result<Role> {
    Ok(Role {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        is_director: row.get(2)?,
        codes: parse_json_column(row, 3)?,
    })
}

fn row_to_permission(row: &Row) -> rusqlite::Result<Permission> {
    Ok(Permission {
        code: row.get(0)?,
        group_key: row.get(1)?,
        group_title: row.get(2)?,
        title: row.get(3)?,
        dangerous: row.get(4)?,
    })
}

pub(super) fn row_to_staff_brief(row: &Row) -> rusqlite::Result<StaffBrief> {
    Ok(StaffBrief {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        role_id: get_id(row, 2)?,
        active: row.get(3)?,
    })
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::{PromoKind, TaxGroup};
    use bia_core::clock::LocalClock;
    use bia_core::ids::Id;
    use bia_core::ops::{Op, SetDiscounts};
    use bia_core::testkit::{
        add_items, ids, local_time, open_table, pay_cash, sample_catalog, state_after, stop_table,
        transfer_table,
    };

    use super::*;
    use crate::store::sales;
    use crate::store::test_db::{migrated_connection, seed_staff};

    const CLUB_ROWS: &str = r#"
        INSERT INTO club (id, data) VALUES (1, '{"name":"CLB Bi-a Mẫu","hotline":"0900","vat_game_pct":5}');
        INSERT INTO table_types (id, name, sort) VALUES ('pool', 'Lỗ', 2), ('carom', 'Phăng', 1);
        INSERT INTO tables (id, name, type_id, price_per_minute, color, active, sort)
            VALUES ('t-1', 'Bàn 1', 'pool', 917, '#2e7d32', 1, 0);
        INSERT INTO price_bands (id, table_type_id, start_min, end_min, price_per_minute, days)
            VALUES ('b-1', 'pool', 480, 720, 484, 127);
        INSERT INTO categories (id, name, sort) VALUES ('c-1', 'Nước', 0);
        INSERT INTO units (id, name) VALUES ('u-1', 'Chai');
        INSERT INTO products (id, name, category_id, unit, price, cost_price, special_price,
                vat_pct, print_area, active, tax_group)
            VALUES ('p-1', 'Nước suối', 'c-1', 'Chai', 10000, 5000, NULL, 8, 'Bar', 1,
                'goods_linked_service');
        INSERT INTO promotions (id, name, kind, starts_at, ends_at, game_value, product_value,
                category_ids, active)
            VALUES ('k-1', 'Giờ vàng', 'percent', 1000, 2000, 10, 5, '["c-1"]', 0);
        INSERT INTO customers (id, name, phone, card_code, discount_game_pct,
                discount_product_pct, accumulate_pct, active)
            VALUES ('k-9', 'Khách A', '09xx', 'TV01', 10, 0, 2, 1);
        INSERT INTO roles (id, name, is_director, codes)
            VALUES ('r-1', 'Giám đốc', 1, '["BANHANG.XEM"]');
        INSERT INTO staff (id, account, name, password_hash, role_id, active)
            VALUES ('s-1', 'tebilliard', 'Chủ quán', 'hash', 'r-1', 1);
    "#;

    fn loaded_club_catalog() -> Catalog {
        let conn = migrated_connection();
        conn.execute_batch(CLUB_ROWS).unwrap();
        load(&conn).unwrap()
    }

    fn versions_after_two_bumps() -> (i64, i64, i64) {
        let mut conn = migrated_connection();
        let tx = conn.transaction().unwrap();
        let first = bump_version(&tx).unwrap();
        let second = bump_version(&tx).unwrap();
        tx.commit().unwrap();
        (first, second, load(&conn).unwrap().version)
    }

    fn loaded_after_inserting(catalog: &Catalog) -> Catalog {
        let conn = migrated_connection();
        save_club(&conn, &catalog.club).unwrap();
        for table_type in &catalog.table_types {
            insert_table_type(&conn, table_type).unwrap();
        }
        for table in &catalog.tables {
            insert_table(&conn, table).unwrap();
        }
        for band in &catalog.price_bands {
            insert_price_band(&conn, band).unwrap();
        }
        for category in &catalog.categories {
            insert_category(&conn, category).unwrap();
        }
        for unit in &catalog.units {
            insert_unit(&conn, unit).unwrap();
        }
        for product in &catalog.products {
            insert_product(&conn, product).unwrap();
        }
        for promotion in &catalog.promotions {
            insert_promotion(&conn, promotion).unwrap();
        }
        seed_staff(&conn, catalog);
        load(&conn).unwrap()
    }

    fn club_after_two_saves() -> ClubSettings {
        let conn = migrated_connection();
        save_club(&conn, &ClubSettings::default()).unwrap();
        save_club(
            &conn,
            &ClubSettings {
                name: String::from("CLB Bi-a Mẫu"),
                ..ClubSettings::default()
            },
        )
        .unwrap();
        load(&conn).unwrap().club
    }

    fn meta_value_after_two_saves() -> String {
        let conn = migrated_connection();
        save_meta(&conn, meta_keys::MAINTENANCE, "{\"hours\":1}").unwrap();
        save_meta(&conn, meta_keys::MAINTENANCE, "{\"hours\":2}").unwrap();
        conn.query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [meta_keys::MAINTENANCE],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn discount_permission() -> Permission {
        Permission {
            code: String::from("BANHANG.GIAMGIA"),
            group_key: String::from("BANHANG"),
            group_title: String::from("BÁN HÀNG"),
            title: String::from("Giảm giá tay"),
            dangerous: true,
        }
    }

    fn permission_row_after_insert() -> Permission {
        let conn = migrated_connection();
        insert_permission(&conn, &discount_permission()).unwrap();
        conn.query_row(
            "SELECT code, group_key, group_title, title, dangerous FROM permissions",
            [],
            |row| {
                Ok(Permission {
                    code: row.get(0)?,
                    group_key: row.get(1)?,
                    group_title: row.get(2)?,
                    title: row.get(3)?,
                    dangerous: row.get(4)?,
                })
            },
        )
        .unwrap()
    }

    fn cashier_role_after_update_role_codes() -> Option<Role> {
        let mut conn = migrated_connection();
        seed_staff(&conn, &sample_catalog());
        let tx = conn.transaction().unwrap();
        update_role_codes(
            &tx,
            &Id::from(ids::CASHIER_ROLE),
            &[String::from("BANHANG.XEM")],
        )
        .unwrap();
        tx.commit().unwrap();
        find_role(&conn, &Id::from(ids::CASHIER_ROLE)).unwrap()
    }

    fn permission_titles_after_inserting(codes: [&str; 2]) -> Vec<String> {
        let conn = migrated_connection();
        for code in codes {
            insert_permission(
                &conn,
                &Permission {
                    code: String::from(code),
                    title: format!("Quyền {code}"),
                    ..discount_permission()
                },
            )
            .unwrap();
        }
        find_permissions(&conn)
            .unwrap()
            .into_iter()
            .map(|permission| permission.title)
            .collect()
    }

    fn load_with_broken_club_json() -> ApiResult<Catalog> {
        let conn = migrated_connection();
        conn.execute("INSERT INTO club (id, data) VALUES (1, '{broken')", [])
            .unwrap();
        load(&conn)
    }

    #[test]
    fn load_on_an_empty_database_gives_an_empty_catalog_at_version_0() {
        assert_eq!(load(&migrated_connection()).unwrap(), Catalog::default());
    }

    #[test]
    fn version_is_0_before_the_first_bump() {
        assert_eq!(version(&migrated_connection()).unwrap(), 0);
    }

    #[test]
    fn bump_version_counts_up_from_1() {
        assert_eq!(versions_after_two_bumps(), (1, 2, 2));
    }

    #[test]
    fn load_maps_every_catalog_table() {
        assert_eq!(
            loaded_club_catalog(),
            Catalog {
                version: 0,
                club: ClubSettings {
                    name: String::from("CLB Bi-a Mẫu"),
                    hotline: String::from("0900"),
                    vat_game_pct: 5,
                    ..ClubSettings::default()
                },
                table_types: vec![
                    TableType {
                        id: Id::from("carom"),
                        name: String::from("Phăng"),
                        sort: 1,
                    },
                    TableType {
                        id: Id::from("pool"),
                        name: String::from("Lỗ"),
                        sort: 2,
                    },
                ],
                tables: vec![Table {
                    id: Id::from("t-1"),
                    name: String::from("Bàn 1"),
                    type_id: Id::from("pool"),
                    price_per_minute: 917,
                    color: String::from("#2e7d32"),
                    active: true,
                    sort: 0,
                }],
                price_bands: vec![PriceBand {
                    id: Id::from("b-1"),
                    table_type_id: Id::from("pool"),
                    start_min: 480,
                    end_min: 720,
                    price_per_minute: 484,
                    days: PriceBand::EVERY_DAY,
                }],
                categories: vec![Category {
                    id: Id::from("c-1"),
                    name: String::from("Nước"),
                    sort: 0,
                }],
                units: vec![Unit {
                    id: Id::from("u-1"),
                    name: String::from("Chai"),
                }],
                products: vec![Product {
                    id: Id::from("p-1"),
                    name: String::from("Nước suối"),
                    category_id: Id::from("c-1"),
                    unit: String::from("Chai"),
                    price: 10_000,
                    cost_price: 5_000,
                    special_price: None,
                    vat_pct: Some(8),
                    print_area: String::from("Bar"),
                    active: true,
                    tax_group: TaxGroup::GoodsLinkedService,
                    photo: None,
                }],
                promotions: vec![Promotion {
                    id: Id::from("k-1"),
                    name: String::from("Giờ vàng"),
                    kind: PromoKind::Percent,
                    starts_at: UtcMs(1_000),
                    ends_at: UtcMs(2_000),
                    game_value: 10,
                    product_value: 5,
                    category_ids: vec![Id::from("c-1")],
                    active: false,
                }],
                customers: vec![Customer {
                    id: Id::from("k-9"),
                    name: String::from("Khách A"),
                    phone: String::from("09xx"),
                    card_code: String::from("TV01"),
                    birth_date: None,
                    discount_game_pct: 10,
                    discount_product_pct: 0,
                    accumulate_pct: 2,
                    active: true,
                }],
                roles: vec![Role {
                    id: Id::from("r-1"),
                    name: String::from("Giám đốc"),
                    is_director: true,
                    codes: vec![String::from("BANHANG.XEM")],
                }],
                staff: vec![StaffBrief {
                    id: Id::from("s-1"),
                    name: String::from("Chủ quán"),
                    role_id: Id::from("r-1"),
                    active: true,
                }],
            }
        );
    }

    #[test]
    fn every_inserted_catalog_row_loads_back_unchanged() {
        assert_eq!(
            loaded_after_inserting(&sample_catalog()),
            Catalog {
                version: 0,
                ..sample_catalog()
            }
        );
    }

    #[test]
    fn save_club_replaces_the_one_club_row() {
        assert_eq!(club_after_two_saves().name, "CLB Bi-a Mẫu");
    }

    #[test]
    fn save_meta_replaces_the_value_of_its_key() {
        assert_eq!(meta_value_after_two_saves(), "{\"hours\":2}");
    }

    #[test]
    fn insert_permission_stores_every_field() {
        assert_eq!(permission_row_after_insert(), discount_permission());
    }

    #[test]
    fn a_broken_json_column_fails_the_load() {
        assert!(load_with_broken_club_json().is_err());
    }

    #[test]
    fn find_role_finds_one_role_with_its_codes_or_nobody() {
        let conn = migrated_connection();
        seed_staff(&conn, &sample_catalog());
        assert_eq!(
            find_role(&conn, &Id::from(ids::CASHIER_ROLE)).unwrap(),
            Some(sample_catalog().roles[1].clone())
        );
        assert_eq!(find_role(&conn, &Id::from("role-404")).unwrap(), None);
    }

    #[test]
    fn update_role_codes_replaces_the_codes_and_keeps_the_rest_of_the_role() {
        assert_eq!(
            cashier_role_after_update_role_codes(),
            Some(Role {
                codes: vec![String::from("BANHANG.XEM")],
                ..sample_catalog().roles[1].clone()
            })
        );
    }

    #[test]
    fn find_permissions_keeps_the_order_the_codes_were_inserted_in() {
        assert_eq!(
            permission_titles_after_inserting(["NHANVIEN.XEM", "BANHANG.XEM"]),
            vec![
                String::from("Quyền NHANVIEN.XEM"),
                String::from("Quyền BANHANG.XEM")
            ]
        );
    }

    #[test]
    fn find_club_gives_the_defaults_until_a_club_is_saved() {
        let conn = migrated_connection();
        assert_eq!(find_club(&conn).unwrap(), ClubSettings::default());
    }

    fn regular_customer() -> Customer {
        Customer {
            id: Id::from("k-1"),
            name: String::from("Khách quen"),
            phone: String::from("0912345678"),
            card_code: String::from("TV01"),
            birth_date: chrono::NaiveDate::from_ymd_opt(1990, 5, 17),
            discount_game_pct: 10,
            discount_product_pct: 5,
            accumulate_pct: 2,
            active: true,
        }
    }

    fn connection_with_a_customer() -> Connection {
        let conn = migrated_connection();
        upsert_customer(&conn, &regular_customer()).unwrap();
        conn
    }

    fn customers_after_editing_the_first_and_adding_a_second() -> Vec<Customer> {
        let conn = connection_with_a_customer();
        upsert_customer(
            &conn,
            &Customer {
                name: String::from("Khách thân"),
                birth_date: None,
                discount_game_pct: 15,
                ..regular_customer()
            },
        )
        .unwrap();
        upsert_customer(
            &conn,
            &Customer {
                id: Id::from("k-2"),
                card_code: String::from("TV02"),
                ..regular_customer()
            },
        )
        .unwrap();
        load(&conn).unwrap().customers
    }

    #[test]
    fn upsert_customer_inserts_a_new_row_and_replaces_an_existing_one_in_place() {
        let customers = customers_after_editing_the_first_and_adding_a_second();
        assert_eq!(
            customers
                .iter()
                .map(|customer| (customer.id.as_str(), customer.name.as_str()))
                .collect::<Vec<_>>(),
            vec![("k-1", "Khách thân"), ("k-2", "Khách quen")]
        );
        assert_eq!(
            (customers[0].birth_date, customers[0].discount_game_pct),
            (None, 15)
        );
        assert_eq!(customers[1], {
            Customer {
                id: Id::from("k-2"),
                card_code: String::from("TV02"),
                ..regular_customer()
            }
        });
    }

    #[test]
    fn set_customer_active_hides_one_customer_and_says_whether_it_found_it() {
        let conn = connection_with_a_customer();
        assert!(set_customer_active(&conn, &Id::from("k-1"), false).unwrap());
        assert!(!set_customer_active(&conn, &Id::from("k-404"), false).unwrap());
        assert_eq!(
            find_customer(&conn, &Id::from("k-1")).unwrap(),
            Some(Customer {
                active: false,
                ..regular_customer()
            })
        );
    }

    #[test]
    fn find_customer_finds_one_customer_or_nobody() {
        let conn = connection_with_a_customer();
        assert_eq!(
            find_customer(&conn, &Id::from("k-1")).unwrap(),
            Some(regular_customer())
        );
        assert_eq!(find_customer(&conn, &Id::from("k-404")).unwrap(), None);
    }

    #[test]
    fn a_card_code_is_taken_only_by_another_customer() {
        let conn = connection_with_a_customer();
        assert!(is_card_code_taken(&conn, "TV01", &Id::from("k-2")).unwrap());
        assert!(!is_card_code_taken(&conn, "TV01", &Id::from("k-1")).unwrap());
        assert!(!is_card_code_taken(&conn, "TV99", &Id::from("k-2")).unwrap());
    }

    #[test]
    fn a_card_code_differing_only_in_letter_case_is_taken() {
        let conn = connection_with_a_customer();
        assert_eq!(
            ["tv01", "Tv01", "TV01"]
                .map(|code| is_card_code_taken(&conn, code, &Id::from("k-2")).unwrap()),
            [true; 3]
        );
    }

    fn connection_with_the_sample_floor() -> Connection {
        let conn = migrated_connection();
        let floor = sample_catalog();
        for table_type in &floor.table_types {
            insert_table_type(&conn, table_type).unwrap();
        }
        for table in &floor.tables {
            insert_table(&conn, table).unwrap();
        }
        for band in &floor.price_bands {
            insert_price_band(&conn, band).unwrap();
        }
        conn
    }

    fn save_sessions_after(conn: &mut Connection, ops: Vec<Op>) {
        let tx = conn.transaction().unwrap();
        for session in state_after(ops).sessions.values() {
            sales::save_session(&tx, session).unwrap();
        }
        tx.commit().unwrap();
    }

    fn id_of(slot: &str) -> Id {
        Id::from(slot)
    }

    #[test]
    fn find_table_type_table_and_price_band_return_the_stored_row_or_nothing() {
        let conn = connection_with_the_sample_floor();
        let floor = sample_catalog();
        assert_eq!(
            (
                find_table_type(&conn, &id_of(ids::POOL_TYPE)).unwrap(),
                find_table(&conn, &id_of(ids::TABLE_2)).unwrap(),
                find_price_band(&conn, &id_of(ids::MORNING_BAND)).unwrap(),
            ),
            (
                Some(floor.table_types[0].clone()),
                Some(floor.tables[1].clone()),
                Some(floor.price_bands[0].clone()),
            )
        );
        assert_eq!(
            (
                find_table_type(&conn, &id_of("missing")).unwrap(),
                find_table(&conn, &id_of("missing")).unwrap(),
                find_price_band(&conn, &id_of("missing")).unwrap(),
            ),
            (None, None, None)
        );
    }

    #[test]
    fn the_next_sort_follows_the_largest_stored_sort_and_starts_at_1() {
        let conn = connection_with_the_sample_floor();
        let empty = migrated_connection();
        assert_eq!(
            (
                next_table_type_sort(&conn).unwrap(),
                next_table_sort(&conn).unwrap(),
                next_table_type_sort(&empty).unwrap(),
                next_table_sort(&empty).unwrap(),
            ),
            (3, 1, 1, 1)
        );
    }

    #[test]
    fn update_rewrites_the_editable_columns_and_keeps_the_sort() {
        let conn = connection_with_the_sample_floor();
        let floor = sample_catalog();
        update_table_type(
            &conn,
            &TableType {
                name: String::from("Bàn phăng"),
                sort: 99,
                ..floor.table_types[0].clone()
            },
        )
        .unwrap();
        update_table(
            &conn,
            &Table {
                name: String::from("Bàn VIP"),
                type_id: id_of(ids::TEA_TYPE),
                price_per_minute: 1_000,
                color: String::from("#000000"),
                active: false,
                sort: 99,
                ..floor.tables[0].clone()
            },
        )
        .unwrap();
        update_price_band(
            &conn,
            &PriceBand {
                table_type_id: id_of(ids::TEA_TYPE),
                start_min: 1_320,
                end_min: 360,
                price_per_minute: 700,
                days: 0b000_0011,
                ..floor.price_bands[0].clone()
            },
        )
        .unwrap();
        let loaded = load(&conn).unwrap();
        assert_eq!(
            (
                loaded.table_types[0].clone(),
                loaded.tables[0].clone(),
                loaded.price_bands[0].clone(),
            ),
            (
                TableType {
                    name: String::from("Bàn phăng"),
                    ..floor.table_types[0].clone()
                },
                Table {
                    name: String::from("Bàn VIP"),
                    type_id: id_of(ids::TEA_TYPE),
                    price_per_minute: 1_000,
                    color: String::from("#000000"),
                    active: false,
                    ..floor.tables[0].clone()
                },
                PriceBand {
                    table_type_id: id_of(ids::TEA_TYPE),
                    start_min: 1_320,
                    end_min: 360,
                    price_per_minute: 700,
                    days: 0b000_0011,
                    ..floor.price_bands[0].clone()
                },
            )
        );
    }

    #[test]
    fn delete_and_set_table_active_say_whether_they_touched_a_row() {
        let conn = connection_with_the_sample_floor();
        assert_eq!(
            (
                set_table_active(&conn, &id_of(ids::TABLE_1), false).unwrap(),
                set_table_active(&conn, &id_of("missing"), false).unwrap(),
                delete_table(&conn, &id_of(ids::TEA_TABLE)).unwrap(),
                delete_table(&conn, &id_of(ids::TEA_TABLE)).unwrap(),
                delete_price_band(&conn, &id_of(ids::MORNING_BAND)).unwrap(),
                delete_price_band(&conn, &id_of(ids::MORNING_BAND)).unwrap(),
            ),
            (true, false, true, false, true, false)
        );
        assert_eq!(
            find_table(&conn, &id_of(ids::TABLE_1))
                .unwrap()
                .map(|table| table.active),
            Some(false)
        );
    }

    #[test]
    fn deleting_a_table_type_that_tables_still_use_is_refused_by_the_database() {
        let conn = connection_with_the_sample_floor();
        assert!(delete_table_type(&conn, &id_of(ids::POOL_TYPE)).is_err());
        assert!(has_tables_of_type(&conn, &id_of(ids::POOL_TYPE)).unwrap());
        delete_table(&conn, &id_of(ids::TEA_TABLE)).unwrap();
        assert!(!has_tables_of_type(&conn, &id_of(ids::TEA_TYPE)).unwrap());
        assert!(delete_table_type(&conn, &id_of(ids::TEA_TYPE)).unwrap());
    }

    #[test]
    fn deleting_a_table_type_takes_its_price_bands_with_it() {
        let conn = connection_with_the_sample_floor();
        delete_table(&conn, &id_of(ids::TABLE_1)).unwrap();
        delete_table(&conn, &id_of(ids::TABLE_2)).unwrap();
        assert!(delete_table_type(&conn, &id_of(ids::POOL_TYPE)).unwrap());
        assert_eq!(load(&conn).unwrap().price_bands, Vec::new());
    }

    #[test]
    fn a_table_has_history_and_an_open_session_only_while_a_session_uses_it() {
        let mut conn = connection_with_the_sample_floor();
        let catalog = sample_catalog();
        let table_1 = id_of(ids::TABLE_1);
        let before = (
            has_table_history(&conn, &table_1).unwrap(),
            has_open_session(&conn, &table_1).unwrap(),
        );
        let open = open_table(&catalog, "s-1", ids::TABLE_1, local_time(14, 0));
        save_sessions_after(&mut conn, vec![open.clone()]);
        let while_running = (
            has_table_history(&conn, &table_1).unwrap(),
            has_open_session(&conn, &table_1).unwrap(),
            has_table_history(&conn, &id_of(ids::TABLE_2)).unwrap(),
        );
        let stop = stop_table("s-1", 1, local_time(15, 0));
        let paid = pay_cash(
            &state_after(vec![open.clone(), stop.clone()]),
            &catalog,
            "s-1",
            local_time(15, 5),
        );
        save_sessions_after(&mut conn, vec![open, stop, paid]);
        let after_payment = (
            has_table_history(&conn, &table_1).unwrap(),
            has_open_session(&conn, &table_1).unwrap(),
        );
        assert_eq!(
            (before, while_running, after_payment),
            ((false, false), (true, true, false), (true, false))
        );
    }

    fn connection_with_the_sample_menu() -> Connection {
        let conn = migrated_connection();
        let menu = sample_catalog();
        for category in &menu.categories {
            insert_category(&conn, category).unwrap();
        }
        for unit in &menu.units {
            insert_unit(&conn, unit).unwrap();
        }
        for product in &menu.products {
            insert_product(&conn, product).unwrap();
        }
        for promotion in &menu.promotions {
            insert_promotion(&conn, promotion).unwrap();
        }
        conn
    }

    fn save_sales_after(conn: &mut Connection, ops: Vec<Op>) {
        let tx = conn.transaction().unwrap();
        let state = state_after(ops);
        for session in state.sessions.values() {
            sales::save_session(&tx, session).unwrap();
        }
        for bill in state.bills.values() {
            sales::save_bill(&tx, &mut bill.clone(), &LocalClock::default()).unwrap();
        }
        tx.commit().unwrap();
    }

    #[test]
    fn find_category_unit_product_and_promotion_return_the_stored_row_or_nothing() {
        let conn = connection_with_the_sample_menu();
        let menu = sample_catalog();
        assert_eq!(
            (
                find_category(&conn, &id_of(ids::SNACKS)).unwrap(),
                find_unit(&conn, &id_of("unit-bottle")).unwrap(),
                find_product(&conn, &id_of(ids::COFFEE)).unwrap(),
                find_promotion(&conn, &id_of(ids::STUDENT_PROMOTION)).unwrap(),
            ),
            (
                Some(menu.categories[1].clone()),
                Some(menu.units[0].clone()),
                Some(menu.products[1].clone()),
                Some(menu.promotions[0].clone()),
            )
        );
        assert_eq!(
            (
                find_category(&conn, &id_of("missing")).unwrap(),
                find_unit(&conn, &id_of("missing")).unwrap(),
                find_product(&conn, &id_of("missing")).unwrap(),
                find_promotion(&conn, &id_of("missing")).unwrap(),
            ),
            (None, None, None, None)
        );
    }

    #[test]
    fn the_next_category_sort_follows_the_largest_stored_sort() {
        assert_eq!(
            (
                next_category_sort(&connection_with_the_sample_menu()).unwrap(),
                next_category_sort(&migrated_connection()).unwrap()
            ),
            (3, 1)
        );
    }

    #[test]
    fn update_rewrites_the_editable_menu_columns_and_keeps_the_sort() {
        let conn = connection_with_the_sample_menu();
        let menu = sample_catalog();
        update_category(
            &conn,
            &Category {
                name: String::from("Giải khát"),
                sort: 99,
                ..menu.categories[0].clone()
            },
        )
        .unwrap();
        update_unit(
            &conn,
            &Unit {
                name: String::from("Lon"),
                ..menu.units[0].clone()
            },
        )
        .unwrap();
        rename_product_unit(&conn, "Chai", "Lon").unwrap();
        let renamed_product = Product {
            name: String::from("Cà phê sữa"),
            category_id: id_of(ids::SNACKS),
            price: 25_000,
            cost_price: 9_000,
            special_price: Some(22_000),
            vat_pct: Some(8),
            print_area: String::from("Bếp"),
            active: false,
            tax_group: TaxGroup::Goods,
            unit: String::from("Lon"),
            ..menu.products[1].clone()
        };
        update_product(&conn, &renamed_product).unwrap();
        let renamed_promotion = Promotion {
            name: String::from("Giờ vàng"),
            kind: PromoKind::Amount,
            starts_at: UtcMs(10),
            ends_at: UtcMs(20),
            game_value: 5_000,
            product_value: 1_000,
            category_ids: vec![id_of(ids::SNACKS)],
            active: false,
            ..menu.promotions[0].clone()
        };
        update_promotion(&conn, &renamed_promotion).unwrap();
        let loaded = load(&conn).unwrap();
        assert_eq!(
            (
                loaded.categories[0].clone(),
                loaded.units[0].clone(),
                loaded.products[0].unit.clone(),
                loaded.products[1].clone(),
                loaded.promotions[0].clone(),
            ),
            (
                Category {
                    name: String::from("Giải khát"),
                    ..menu.categories[0].clone()
                },
                Unit {
                    name: String::from("Lon"),
                    ..menu.units[0].clone()
                },
                String::from("Lon"),
                renamed_product,
                renamed_promotion,
            )
        );
    }

    #[test]
    fn set_active_and_delete_say_whether_they_touched_a_menu_row() {
        let conn = connection_with_the_sample_menu();
        assert_eq!(
            (
                set_product_active(&conn, &id_of(ids::WATER), false).unwrap(),
                set_product_active(&conn, &id_of("missing"), false).unwrap(),
                set_promotion_active(&conn, &id_of(ids::STUDENT_PROMOTION), false).unwrap(),
                set_promotion_active(&conn, &id_of("missing"), false).unwrap(),
                delete_product(&conn, &id_of(ids::RICE_PAPER)).unwrap(),
                delete_product(&conn, &id_of(ids::RICE_PAPER)).unwrap(),
                delete_promotion(&conn, &id_of(ids::STUDENT_PROMOTION)).unwrap(),
                delete_unit(&conn, &id_of("unit-bottle")).unwrap(),
                delete_unit(&conn, &id_of("unit-bottle")).unwrap(),
            ),
            (true, false, true, false, true, false, true, true, false)
        );
        let loaded = load(&conn).unwrap();
        assert_eq!(
            (
                loaded.products.len(),
                loaded.products[0].active,
                loaded.promotions
            ),
            (2, false, Vec::new())
        );
    }

    #[test]
    fn a_category_is_in_use_while_a_product_has_it_and_a_unit_while_a_product_uses_its_name() {
        let conn = connection_with_the_sample_menu();
        assert_eq!(
            (
                has_products_in_category(&conn, &id_of(ids::DRINKS)).unwrap(),
                is_unit_in_use(&conn, "Chai").unwrap(),
                is_unit_in_use(&conn, "Thùng").unwrap(),
            ),
            (true, true, false)
        );
        assert!(delete_category(&conn, &id_of(ids::DRINKS)).is_err());
        delete_product(&conn, &id_of(ids::WATER)).unwrap();
        delete_product(&conn, &id_of(ids::COFFEE)).unwrap();
        assert!(!has_products_in_category(&conn, &id_of(ids::DRINKS)).unwrap());
        assert!(delete_category(&conn, &id_of(ids::DRINKS)).unwrap());
    }

    #[test]
    fn a_product_has_history_from_a_bill_line_or_from_a_line_still_on_an_open_session() {
        let mut conn = connection_with_the_sample_menu();
        let catalog = sample_catalog();
        let open = open_table(&catalog, "s-1", ids::TABLE_1, local_time(14, 0));
        let water = add_items(&catalog, "s-1", &[(ids::WATER, 1)], local_time(14, 5));
        let stop = stop_table("s-1", 1, local_time(15, 0));
        let before = (
            has_product_history(&conn, &id_of(ids::WATER)).unwrap(),
            has_product_history(&conn, &id_of(ids::COFFEE)).unwrap(),
        );
        save_sales_after(&mut conn, vec![open.clone(), water.clone()]);
        let on_an_open_session = has_product_history(&conn, &id_of(ids::WATER)).unwrap();
        let paid = pay_cash(
            &state_after(vec![open.clone(), water.clone(), stop.clone()]),
            &catalog,
            "s-1",
            local_time(15, 5),
        );
        save_sales_after(&mut conn, vec![open, water, stop, paid]);
        conn.execute("DELETE FROM sessions", []).unwrap();
        let on_a_bill = (
            has_product_history(&conn, &id_of(ids::WATER)).unwrap(),
            has_product_history(&conn, &id_of(ids::COFFEE)).unwrap(),
        );
        assert_eq!(
            (before, on_an_open_session, on_a_bill),
            ((false, false), true, (true, false))
        );
    }

    #[test]
    fn a_promotion_has_history_from_a_session_or_a_bill_that_used_it() {
        let mut conn = connection_with_the_sample_menu();
        let catalog = sample_catalog();
        let student = id_of(ids::STUDENT_PROMOTION);
        let open = open_table(&catalog, "s-1", ids::TABLE_1, local_time(14, 0));
        let before = has_promotion_history(&conn, &student).unwrap();
        let apply = Op::SetDiscounts(SetDiscounts {
            session_id: id_of("s-1"),
            customer_id: None,
            promotion_id: Some(student.clone()),
            manual: None,
            at: local_time(14, 1),
        });
        save_sales_after(&mut conn, vec![open.clone(), apply.clone()]);
        let on_a_session = has_promotion_history(&conn, &student).unwrap();
        let stop = stop_table("s-1", 1, local_time(15, 0));
        let paid = pay_cash(
            &state_after(vec![open.clone(), apply.clone(), stop.clone()]),
            &catalog,
            "s-1",
            local_time(15, 5),
        );
        save_sales_after(&mut conn, vec![open, apply, stop, paid]);
        conn.execute("DELETE FROM sessions", []).unwrap();
        assert_eq!(
            (
                before,
                on_a_session,
                has_promotion_history(&conn, &student).unwrap()
            ),
            (false, true, true)
        );
    }

    #[test]
    fn a_table_a_session_moved_away_from_keeps_its_history_through_the_segments() {
        let mut conn = connection_with_the_sample_floor();
        let catalog = sample_catalog();
        save_sessions_after(
            &mut conn,
            vec![
                open_table(&catalog, "s-1", ids::TABLE_1, local_time(14, 0)),
                transfer_table(&catalog, "s-1", ids::TABLE_2, Some(2), local_time(14, 30)),
            ],
        );
        assert_eq!(
            (
                has_table_history(&conn, &id_of(ids::TABLE_1)).unwrap(),
                has_open_session(&conn, &id_of(ids::TABLE_1)).unwrap(),
                has_open_session(&conn, &id_of(ids::TABLE_2)).unwrap(),
            ),
            (true, false, true)
        );
    }
}
