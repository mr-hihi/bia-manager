use bia_core::ids::Id;
use rusqlite::{Connection, OptionalExtension, params};

use crate::error::ApiResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductPhoto {
    pub key: String,
    pub jpeg: Vec<u8>,
}

pub fn save(conn: &Connection, product_id: &Id, photo: &ProductPhoto) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO product_photos (product_id, key, jpeg) VALUES (?1, ?2, ?3) \
         ON CONFLICT (product_id) DO UPDATE SET key = excluded.key, jpeg = excluded.jpeg",
        params![product_id.as_str(), photo.key, photo.jpeg],
    )?;
    Ok(())
}

pub fn find(conn: &Connection, product_id: &Id) -> ApiResult<Option<ProductPhoto>> {
    let found = conn
        .query_row(
            "SELECT key, jpeg FROM product_photos WHERE product_id = ?1",
            [product_id.as_str()],
            |row| {
                Ok(ProductPhoto {
                    key: row.get(0)?,
                    jpeg: row.get(1)?,
                })
            },
        )
        .optional()?;
    Ok(found)
}

pub fn delete(conn: &Connection, product_id: &Id) -> ApiResult<()> {
    conn.execute(
        "DELETE FROM product_photos WHERE product_id = ?1",
        [product_id.as_str()],
    )?;
    Ok(())
}
