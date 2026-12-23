use bia_core::ids::{Id, UtcMs};
use rusqlite::{Connection, params};

use crate::error::ApiResult;

pub fn record_seen(
    conn: &Connection,
    device_id: &Id,
    seen_at: UtcMs,
    clock_offset_ms: i64,
) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO devices (id, last_seen_at, clock_offset_ms) VALUES (?1, ?2, ?3) \
         ON CONFLICT (id) DO UPDATE SET last_seen_at = excluded.last_seen_at, \
         clock_offset_ms = excluded.clock_offset_ms",
        params![device_id.as_str(), seen_at.0, clock_offset_ms],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_db::migrated_connection;

    fn device_rows_after_two_visits() -> Vec<(String, i64, i64)> {
        let conn = migrated_connection();
        record_seen(&conn, &Id::from("dev-a"), UtcMs(1_000), 250).unwrap();
        record_seen(&conn, &Id::from("dev-a"), UtcMs(9_000), -40).unwrap();
        let mut statement = conn
            .prepare("SELECT id, last_seen_at, clock_offset_ms FROM devices")
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }

    #[test]
    fn record_seen_keeps_one_row_per_device_with_the_latest_visit() {
        assert_eq!(
            device_rows_after_two_visits(),
            vec![(String::from("dev-a"), 9_000, -40)]
        );
    }
}
