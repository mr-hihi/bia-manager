use bia_core::ids::Id;
use bia_core::inventory::Supplier;
use bia_core::text;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};

use crate::error::ApiResult;
use crate::store::get_id;

const SUPPLIER_COLUMNS: &str = "id, name, phone, address, note, active";

pub fn save(conn: &Connection, supplier: &Supplier) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO suppliers (id, name, phone, address, note, active) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, phone = excluded.phone, \
         address = excluded.address, note = excluded.note, active = excluded.active",
        params![
            supplier.id.as_str(),
            supplier.name,
            supplier.phone,
            supplier.address,
            supplier.note,
            supplier.active,
        ],
    )?;
    Ok(())
}

pub fn find(conn: &Connection, id: &Id) -> ApiResult<Option<Supplier>> {
    Ok(conn
        .query_row(
            &format!("SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE id = ?1"),
            [id.as_str()],
            row_to_supplier,
        )
        .optional()?)
}

pub fn find_active(conn: &Connection, id: &Id) -> ApiResult<Option<Supplier>> {
    Ok(find(conn, id)?.filter(|supplier| supplier.active))
}

pub fn list_active(conn: &Connection, search: &str) -> ApiResult<Vec<Supplier>> {
    let keyword = text::fold(search);
    let suppliers = conn
        .prepare(&format!(
            "SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE active = 1 \
             AND (:keyword = '' OR instr(fold(name || ' ' || phone), :keyword) > 0) \
             ORDER BY fold(name), rowid"
        ))?
        .query_map(named_params! { ":keyword": keyword }, row_to_supplier)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(suppliers)
}

fn row_to_supplier(row: &Row) -> rusqlite::Result<Supplier> {
    Ok(Supplier {
        id: get_id(row, 0)?,
        name: row.get(1)?,
        phone: row.get(2)?,
        address: row.get(3)?,
        note: row.get(4)?,
        active: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_db::migrated_connection;

    fn supplier(id: &str, name: &str, phone: &str, active: bool) -> Supplier {
        Supplier {
            id: Id::from(id),
            name: String::from(name),
            phone: String::from(phone),
            address: String::from("Hà Nội"),
            note: String::new(),
            active,
        }
    }

    fn names(suppliers: &[Supplier]) -> Vec<&str> {
        suppliers
            .iter()
            .map(|supplier| supplier.name.as_str())
            .collect()
    }

    #[test]
    fn a_supplier_is_stored_and_saving_it_again_updates_the_same_row() {
        let conn = migrated_connection();
        let first = supplier("sup-1", "Đại lý Bia Hà Nội", "0912345678", true);
        save(&conn, &first).unwrap();
        let renamed = Supplier {
            name: String::from("Đại lý Bia Việt Hà"),
            note: String::from("giao trước 9h"),
            ..first
        };
        save(&conn, &renamed).unwrap();
        assert_eq!(find(&conn, &renamed.id).unwrap(), Some(renamed));
        assert_eq!(find(&conn, &Id::from("sup-404")).unwrap(), None);
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM suppliers", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn the_list_hides_removed_suppliers_and_sorts_by_name_without_accents() {
        let conn = migrated_connection();
        save(&conn, &supplier("sup-1", "Đại lý Bia", "0911", true)).unwrap();
        save(&conn, &supplier("sup-2", "Cô Lan", "0922", true)).unwrap();
        save(&conn, &supplier("sup-3", "Anh Ba", "0933", false)).unwrap();
        let all = list_active(&conn, "").unwrap();
        assert_eq!(names(&all), vec!["Cô Lan", "Đại lý Bia"]);
        assert_eq!(find_active(&conn, &Id::from("sup-3")).unwrap(), None);
        assert!(find(&conn, &Id::from("sup-3")).unwrap().is_some());
    }

    #[test]
    fn the_search_matches_the_name_or_the_phone_ignoring_case_and_accents() {
        let conn = migrated_connection();
        save(&conn, &supplier("sup-1", "Đại lý Bia", "0911", true)).unwrap();
        save(&conn, &supplier("sup-2", "Cô Lan", "0922", true)).unwrap();
        let found = |search: &str| {
            names(&list_active(&conn, search).unwrap())
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            [found("DAI LY"), found("lan"), found("092"), found("xyz")],
            [
                vec![String::from("Đại lý Bia")],
                vec![String::from("Cô Lan")],
                vec![String::from("Cô Lan")],
                Vec::<String>::new()
            ]
        );
    }
}
