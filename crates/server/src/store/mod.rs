pub mod attendance;
pub mod audit;
pub mod bookings;
pub mod catalog;
pub mod devices;
pub mod maintenance;
pub mod ops;
pub mod payroll;
pub mod print;
pub mod product_photos;
pub mod sales;
pub mod shifts;
pub mod staff;
pub mod tax;

use bia_core::ids::Id;
use chrono::NaiveDate;
use rusqlite::Row;
use rusqlite::types::Type;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{ApiError, ApiResult};

pub fn get_id(row: &Row, index: usize) -> rusqlite::Result<Id> {
    row.get::<_, String>(index).map(Id::from)
}

pub fn get_count(row: &Row, index: usize) -> rusqlite::Result<u64> {
    let count: i64 = row.get(index)?;
    u64::try_from(count).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Integer, Box::new(error))
    })
}

pub fn to_json_column<T: Serialize>(value: &T) -> ApiResult<String> {
    serde_json::to_string(value).map_err(ApiError::internal)
}

pub fn to_enum_column<T: Serialize>(value: &T) -> ApiResult<String> {
    match serde_json::to_value(value).map_err(ApiError::internal)? {
        serde_json::Value::String(text) => Ok(text),
        other => Err(ApiError::internal(format!(
            "{other} is not a unit enum value"
        ))),
    }
}

pub fn parse_json_column<T: DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<T> {
    let json: String = row.get(index)?;
    serde_json::from_str(&json).map_err(|error| conversion_error(index, error))
}

pub fn parse_enum_column<T: DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_value(serde_json::Value::String(text))
        .map_err(|error| conversion_error(index, error))
}

pub fn parse_date_column(row: &Row, index: usize) -> rusqlite::Result<Option<NaiveDate>> {
    let text: Option<String> = row.get(index)?;
    text.map(|text| {
        text.parse::<NaiveDate>()
            .map_err(|error| conversion_error(index, error))
    })
    .transpose()
}

fn conversion_error(
    index: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
}

#[cfg(any(test, feature = "testkit"))]
pub mod test_db {
    use bia_core::catalog::Catalog;
    use rusqlite::{Connection, params};

    pub fn migrated_connection() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        crate::db::add_sql_functions(&conn).unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn
    }

    pub fn seed_staff(conn: &Connection, catalog: &Catalog) {
        for role in &catalog.roles {
            super::catalog::insert_role(conn, role).unwrap();
        }
        for staff in &catalog.staff {
            conn.execute(
                "INSERT INTO staff (id, account, name, password_hash, role_id, active) \
                 VALUES (?1, ?1, ?2, 'not-a-hash', ?3, ?4)",
                params![
                    staff.id.as_str(),
                    staff.name,
                    staff.role_id.as_str(),
                    staff.active
                ],
            )
            .unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::TaxGroup;
    use rusqlite::Connection;

    use super::*;

    fn select_one<T>(
        sql: &str,
        from_row: impl FnOnce(&Row) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        Connection::open_in_memory()
            .unwrap()
            .query_row(sql, [], from_row)
    }

    #[test]
    fn get_id_wraps_the_text_column() {
        assert_eq!(
            select_one("SELECT 't-1'", |row| get_id(row, 0)).unwrap(),
            Id::from("t-1")
        );
    }

    #[test]
    fn parse_json_column_reads_a_json_array() {
        assert_eq!(
            select_one("SELECT '[\"a\",\"b\"]'", |row| parse_json_column::<
                Vec<String>,
            >(row, 0))
            .unwrap(),
            vec![String::from("a"), String::from("b")]
        );
    }

    #[test]
    fn parse_enum_column_reads_the_snake_case_name() {
        assert_eq!(
            select_one("SELECT 'goods_linked_service'", |row| {
                parse_enum_column::<TaxGroup>(row, 0)
            })
            .unwrap(),
            TaxGroup::GoodsLinkedService
        );
    }

    #[test]
    fn parse_date_column_reads_an_iso_date_or_nothing() {
        assert_eq!(
            select_one("SELECT '1990-05-17'", |row| parse_date_column(row, 0)).unwrap(),
            NaiveDate::from_ymd_opt(1990, 5, 17)
        );
        assert_eq!(
            select_one("SELECT NULL", |row| parse_date_column(row, 0)).unwrap(),
            None
        );
        assert!(matches!(
            select_one("SELECT 'yesterday'", |row| parse_date_column(row, 0)),
            Err(rusqlite::Error::FromSqlConversionFailure(0, Type::Text, _))
        ));
    }

    #[test]
    fn to_json_column_writes_compact_json() {
        assert_eq!(
            to_json_column(&vec![Id::from("a"), Id::from("b")]),
            Ok(String::from("[\"a\",\"b\"]"))
        );
    }

    #[test]
    fn to_enum_column_writes_the_bare_snake_case_name() {
        assert_eq!(
            to_enum_column(&TaxGroup::GoodsLinkedService),
            Ok(String::from("goods_linked_service"))
        );
    }

    #[test]
    fn to_enum_column_refuses_a_value_that_is_not_a_unit_variant() {
        assert_eq!(
            to_enum_column(&vec![1]).map_err(|error| error.code),
            Err(crate::error::codes::INTERNAL)
        );
    }

    #[test]
    fn unreadable_text_is_a_conversion_failure_on_its_column() {
        assert!(matches!(
            select_one(
                "SELECT 1, 'not json'",
                |row| parse_json_column::<Vec<String>>(row, 1)
            ),
            Err(rusqlite::Error::FromSqlConversionFailure(1, Type::Text, _))
        ));
        assert!(matches!(
            select_one("SELECT 'wine'", |row| parse_enum_column::<TaxGroup>(row, 0)),
            Err(rusqlite::Error::FromSqlConversionFailure(0, Type::Text, _))
        ));
    }
}
