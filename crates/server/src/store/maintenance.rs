use std::collections::BTreeMap;

use bia_core::ids::{Id, UtcMs};
use bia_core::maintenance::DEFAULT_CLOTH_ALERT_HOURS;
use rusqlite::{Connection, params};
use serde_json::{Map, Value};

use super::catalog::{self, meta_keys};
use super::get_id;
use crate::error::{ApiError, ApiResult};

const CLOTH_ALERT_KEY: &str = "cloth_change_alert_hours";

pub fn insert_cloth_change(
    conn: &Connection,
    table_id: &Id,
    changed_at: UtcMs,
    staff_id: &Id,
) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO cloth_changes (table_id, changed_at, staff_id) VALUES (?1, ?2, ?3)",
        params![table_id.as_str(), changed_at.0, staff_id.as_str()],
    )?;
    Ok(())
}

pub fn find_last_cloth_changes(conn: &Connection) -> ApiResult<BTreeMap<Id, UtcMs>> {
    let mut statement =
        conn.prepare("SELECT table_id, MAX(changed_at) FROM cloth_changes GROUP BY table_id")?;
    let changes = statement
        .query_map([], |row| Ok((get_id(row, 0)?, UtcMs(row.get(1)?))))?
        .collect::<rusqlite::Result<BTreeMap<Id, UtcMs>>>()?;
    Ok(changes)
}

pub fn find_played_minutes_since_cloth_changes(conn: &Connection) -> ApiResult<BTreeMap<Id, i64>> {
    let mut statement = conn.prepare(
        "SELECT json_extract(segment.value, '$.table_id') AS segment_table, \
             SUM(json_extract(segment.value, '$.end_at') \
                 - json_extract(segment.value, '$.start_at')) / 60000 \
         FROM sessions s, json_each(s.data, '$.segments') segment \
         WHERE json_extract(segment.value, '$.deleted') = 0 \
             AND json_extract(segment.value, '$.end_at') IS NOT NULL \
             AND json_extract(segment.value, '$.start_at') >= COALESCE( \
                 (SELECT MAX(change.changed_at) FROM cloth_changes change \
                  WHERE change.table_id = json_extract(segment.value, '$.table_id')), 0) \
         GROUP BY segment_table",
    )?;
    let minutes = statement
        .query_map([], |row| Ok((get_id(row, 0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<BTreeMap<Id, i64>>>()?;
    Ok(minutes)
}

pub fn find_cloth_alert_hours(conn: &Connection) -> ApiResult<u32> {
    let settings = find_settings(conn)?;
    Ok(settings
        .get(CLOTH_ALERT_KEY)
        .and_then(Value::as_u64)
        .and_then(|hours| u32::try_from(hours).ok())
        .unwrap_or(DEFAULT_CLOTH_ALERT_HOURS))
}

pub fn save_cloth_alert_hours(conn: &Connection, hours: u32) -> ApiResult<()> {
    let mut settings = find_settings(conn)?;
    settings.insert(String::from(CLOTH_ALERT_KEY), Value::from(hours));
    let json = serde_json::to_string(&settings).map_err(ApiError::internal)?;
    catalog::save_meta(conn, meta_keys::MAINTENANCE, &json)
}

fn find_settings(conn: &Connection) -> ApiResult<Map<String, Value>> {
    let Some(json) = catalog::find_meta(conn, meta_keys::MAINTENANCE)? else {
        return Ok(Map::new());
    };
    match serde_json::from_str(&json).map_err(ApiError::internal)? {
        Value::Object(settings) => Ok(settings),
        _ => Ok(Map::new()),
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ops::{DeleteSegment, Op};
    use bia_core::testkit::{
        self, ids, local_time, open_table, sample_catalog, state_after, stop_table,
    };

    use super::*;
    use crate::store::sales;
    use crate::store::test_db::migrated_connection;

    fn session_ops(session: &str, table: &str, from: UtcMs, to: Option<UtcMs>) -> Vec<Op> {
        let mut ops = vec![open_table(&sample_catalog(), session, table, from)];
        ops.extend(to.map(|end| stop_table(session, 1, end)));
        ops
    }

    fn connection_with_the_sample_floor_and_sessions() -> Connection {
        let mut conn = migrated_connection();
        let floor = sample_catalog();
        for table_type in &floor.table_types {
            catalog::insert_table_type(&conn, table_type).unwrap();
        }
        for table in &floor.tables {
            catalog::insert_table(&conn, table).unwrap();
        }
        let mut ops = Vec::new();
        ops.extend(session_ops(
            "s-1",
            ids::TABLE_1,
            local_time(14, 0),
            Some(local_time(15, 30)),
        ));
        ops.extend(session_ops(
            "s-2",
            ids::TABLE_1,
            local_time(16, 0),
            Some(local_time(16, 30)),
        ));
        ops.extend(session_ops(
            "s-3",
            ids::TABLE_2,
            local_time(14, 0),
            Some(local_time(14, 10)),
        ));
        ops.extend(session_ops("s-4", ids::TABLE_2, local_time(17, 0), None));
        ops.extend(session_ops(
            "s-5",
            ids::TABLE_1,
            local_time(18, 0),
            Some(local_time(19, 0)),
        ));
        ops.push(Op::DeleteSegment(DeleteSegment {
            session_id: Id::from("s-5"),
            segment_id: testkit::segment_id("s-5", 1),
            at: local_time(19, 5),
        }));
        let tx = conn.transaction().unwrap();
        for session in state_after(ops).sessions.values() {
            sales::save_session(&tx, session).unwrap();
        }
        tx.commit().unwrap();
        conn
    }

    fn minutes_of(conn: &Connection, table: &str) -> Option<i64> {
        find_played_minutes_since_cloth_changes(conn)
            .unwrap()
            .get(&Id::from(table))
            .copied()
    }

    #[test]
    fn played_minutes_add_up_the_finished_segments_and_skip_running_and_deleted_ones() {
        let conn = connection_with_the_sample_floor_and_sessions();
        assert_eq!(
            [
                minutes_of(&conn, ids::TABLE_1),
                minutes_of(&conn, ids::TABLE_2)
            ],
            [Some(120), Some(10)]
        );
    }

    #[test]
    fn played_minutes_restart_from_the_last_cloth_change_of_that_table_only() {
        let conn = connection_with_the_sample_floor_and_sessions();
        insert_cloth_change(
            &conn,
            &Id::from(ids::TABLE_1),
            local_time(15, 45),
            &Id::from(ids::DIRECTOR),
        )
        .unwrap();
        assert_eq!(
            [
                minutes_of(&conn, ids::TABLE_1),
                minutes_of(&conn, ids::TABLE_2)
            ],
            [Some(30), Some(10)]
        );
    }

    #[test]
    fn a_later_cloth_change_wins_and_a_table_with_nothing_played_since_has_no_row() {
        let conn = connection_with_the_sample_floor_and_sessions();
        for at in [local_time(15, 45), local_time(20, 0)] {
            insert_cloth_change(&conn, &Id::from(ids::TABLE_1), at, &Id::from(ids::DIRECTOR))
                .unwrap();
        }
        assert_eq!(
            (
                minutes_of(&conn, ids::TABLE_1),
                find_last_cloth_changes(&conn).unwrap()
            ),
            (
                None,
                BTreeMap::from([(Id::from(ids::TABLE_1), local_time(20, 0))])
            )
        );
    }

    #[test]
    fn the_alert_threshold_defaults_to_1000_hours_and_keeps_the_other_settings_when_saved() {
        let conn = migrated_connection();
        let before = find_cloth_alert_hours(&conn).unwrap();
        catalog::save_meta(
            &conn,
            meta_keys::MAINTENANCE,
            "{\"cloth_change_alert_hours\":800,\"other\":true}",
        )
        .unwrap();
        let seeded = find_cloth_alert_hours(&conn).unwrap();
        save_cloth_alert_hours(&conn, 1_200).unwrap();
        assert_eq!(
            (
                before,
                seeded,
                find_cloth_alert_hours(&conn).unwrap(),
                catalog::find_meta(&conn, meta_keys::MAINTENANCE).unwrap()
            ),
            (
                1_000,
                800,
                1_200,
                Some(String::from(
                    "{\"cloth_change_alert_hours\":1200,\"other\":true}"
                ))
            )
        );
    }

    #[test]
    fn a_cloth_change_goes_with_its_table() {
        let conn = connection_with_the_sample_floor_and_sessions();
        insert_cloth_change(
            &conn,
            &Id::from(ids::TEA_TABLE),
            local_time(10, 0),
            &Id::from(ids::DIRECTOR),
        )
        .unwrap();
        catalog::delete_table(&conn, &Id::from(ids::TEA_TABLE)).unwrap();
        assert_eq!(find_last_cloth_changes(&conn).unwrap(), BTreeMap::new());
    }
}
