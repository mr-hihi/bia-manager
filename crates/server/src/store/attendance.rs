use bia_core::attendance::{
    AttendanceCorrection, AttendanceFilter, AttendanceRecord, WayIn, WayOut, working_since_limit,
};
use bia_core::ids::{Id, UtcMs};
use rusqlite::{Connection, OptionalExtension, Params, Row, Transaction, named_params, params};

use super::{get_id, parse_enum_column, to_enum_column};
use crate::error::ApiResult;

const RECORD_SELECT: &str = "SELECT a.id, a.staff_id, s.name, a.clock_in_at, a.clock_out_at, \
     a.way_in, a.way_out, a.reason FROM attendance a JOIN staff s ON s.id = a.staff_id";

pub fn find_records(
    conn: &Connection,
    filter: &AttendanceFilter,
) -> ApiResult<Vec<AttendanceRecord>> {
    select_records(
        conn,
        "WHERE (:from IS NULL OR a.clock_in_at >= :from) \
         AND (:to IS NULL OR a.clock_in_at < :to) \
         AND (:staff_id IS NULL OR a.staff_id = :staff_id) \
         ORDER BY a.clock_in_at DESC, a.rowid DESC",
        named_params! {
            ":from": filter.from.map(|at| at.0),
            ":to": filter.to.map(|at| at.0),
            ":staff_id": filter.staff_id.as_ref().map(Id::as_str),
        },
    )
}

pub fn find_record(conn: &Connection, id: &Id) -> ApiResult<Option<AttendanceRecord>> {
    let found = conn
        .query_row(
            &format!("{RECORD_SELECT} WHERE a.id = ?1"),
            [id.as_str()],
            row_to_record,
        )
        .optional()?;
    Ok(found)
}

/// The staff working now, the first to clock in first; a forgotten row is not working.
pub fn find_working(conn: &Connection, now: UtcMs) -> ApiResult<Vec<AttendanceRecord>> {
    select_records(
        conn,
        "WHERE a.clock_out_at IS NULL AND a.clock_in_at >= ?1 ORDER BY a.clock_in_at, a.rowid",
        [working_since_limit(now).0],
    )
}

pub fn find_working_of(
    conn: &Connection,
    staff_id: &Id,
    now: UtcMs,
) -> ApiResult<Option<AttendanceRecord>> {
    Ok(find_working(conn, now)?
        .into_iter()
        .find(|record| record.staff_id == *staff_id))
}

pub fn open_row(tx: &Transaction, staff_id: &Id, way_in: WayIn, at: UtcMs) -> ApiResult<Id> {
    let id = Id::new_v7();
    tx.execute(
        "INSERT INTO attendance (id, staff_id, clock_in_at, way_in) VALUES (?1, ?2, ?3, ?4)",
        params![
            id.as_str(),
            staff_id.as_str(),
            at.0,
            to_enum_column(&way_in)?
        ],
    )?;
    Ok(id)
}

pub fn close_row(tx: &Transaction, id: &Id, way_out: WayOut, at: UtcMs) -> ApiResult<()> {
    tx.execute(
        "UPDATE attendance SET clock_out_at = ?2, way_out = ?3 WHERE id = ?1",
        params![id.as_str(), at.0, to_enum_column(&way_out)?],
    )?;
    Ok(())
}

pub fn correct_row(tx: &Transaction, id: &Id, correction: &AttendanceCorrection) -> ApiResult<()> {
    tx.execute(
        "UPDATE attendance SET clock_in_at = ?2, clock_out_at = ?3, reason = ?4 WHERE id = ?1",
        params![
            id.as_str(),
            correction.clock_in_at.0,
            correction.clock_out_at.0,
            correction.reason,
        ],
    )?;
    Ok(())
}

/// Whether another row of the same staff shares time with the correction. A working row reaches
/// up to `now`; of a forgotten row only the clock-in is known.
pub fn has_overlap(
    conn: &Connection,
    record: &AttendanceRecord,
    correction: &AttendanceCorrection,
    now: UtcMs,
) -> ApiResult<bool> {
    let found = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM attendance \
         WHERE staff_id = :staff_id AND id <> :id AND clock_in_at < :clock_out_at \
         AND COALESCE(clock_out_at, \
             CASE WHEN clock_in_at >= :working_since THEN :now ELSE clock_in_at END) > :clock_in_at)",
        named_params! {
            ":staff_id": record.staff_id.as_str(),
            ":id": record.id.as_str(),
            ":clock_in_at": correction.clock_in_at.0,
            ":clock_out_at": correction.clock_out_at.0,
            ":working_since": working_since_limit(now).0,
            ":now": now.0,
        },
        |row| row.get(0),
    )?;
    Ok(found)
}

fn select_records(
    conn: &Connection,
    condition: &str,
    values: impl Params,
) -> ApiResult<Vec<AttendanceRecord>> {
    let records = conn
        .prepare(&format!("{RECORD_SELECT} {condition}"))?
        .query_map(values, row_to_record)?
        .collect::<rusqlite::Result<Vec<AttendanceRecord>>>()?;
    Ok(records)
}

fn row_to_record(row: &Row) -> rusqlite::Result<AttendanceRecord> {
    let has_way_out = row.get_ref(6)? != rusqlite::types::ValueRef::Null;
    Ok(AttendanceRecord {
        id: get_id(row, 0)?,
        staff_id: get_id(row, 1)?,
        staff_name: row.get(2)?,
        clock_in_at: UtcMs(row.get(3)?),
        clock_out_at: row.get::<_, Option<i64>>(4)?.map(UtcMs),
        way_in: parse_enum_column(row, 5)?,
        way_out: has_way_out.then(|| parse_enum_column(row, 6)).transpose()?,
        reason: row.get(7)?,
    })
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{ids, local_time, sample_catalog};

    use super::*;
    use crate::store::test_db::{migrated_connection, seed_staff};

    fn conn_with_rows(rows: &[(UtcMs, Option<UtcMs>)]) -> (Connection, Vec<Id>) {
        let mut conn = migrated_connection();
        seed_staff(&conn, &sample_catalog());
        let tx = conn.transaction().unwrap();
        let row_ids = rows
            .iter()
            .map(|(clock_in_at, clock_out_at)| {
                let id =
                    open_row(&tx, &Id::from(ids::CASHIER), WayIn::Login, *clock_in_at).unwrap();
                if let Some(clock_out_at) = clock_out_at {
                    close_row(&tx, &id, WayOut::Leave, *clock_out_at).unwrap();
                }
                id
            })
            .collect();
        tx.commit().unwrap();
        (conn, row_ids)
    }

    fn overlaps(rows: &[(UtcMs, Option<UtcMs>)], from: UtcMs, to: UtcMs, now: UtcMs) -> bool {
        let (conn, row_ids) = conn_with_rows(rows);
        let record = find_record(&conn, &row_ids[0]).unwrap().unwrap();
        let correction = AttendanceCorrection {
            clock_in_at: from,
            clock_out_at: to,
            reason: String::from("Sửa"),
        };
        has_overlap(&conn, &record, &correction, now).unwrap()
    }

    #[test]
    fn a_closed_row_reads_back_with_its_staff_name_and_both_ways() {
        let (conn, row_ids) = conn_with_rows(&[(local_time(8, 0), Some(local_time(16, 0)))]);
        assert_eq!(
            find_record(&conn, &row_ids[0]).unwrap(),
            Some(AttendanceRecord {
                id: row_ids[0].clone(),
                staff_id: Id::from(ids::CASHIER),
                staff_name: String::from("Thu ngân 1"),
                clock_in_at: local_time(8, 0),
                clock_out_at: Some(local_time(16, 0)),
                way_in: WayIn::Login,
                way_out: Some(WayOut::Leave),
                reason: None,
            })
        );
    }

    #[test]
    fn a_row_open_over_sixteen_hours_is_not_working() {
        let (conn, _) = conn_with_rows(&[(local_time(6, 0), None)]);
        let working_at = |now: UtcMs| find_working(&conn, now).unwrap().len();
        assert_eq!(
            [
                working_at(local_time(22, 0)),
                working_at(local_time(22, 0).plus_minutes(1)),
            ],
            [1, 0]
        );
    }

    #[test]
    fn rows_that_only_touch_do_not_overlap() {
        let rows = [
            (local_time(6, 0), Some(local_time(7, 0))),
            (local_time(12, 0), Some(local_time(14, 0))),
        ];
        let now = local_time(20, 0);
        assert_eq!(
            [
                overlaps(&rows, local_time(8, 0), local_time(12, 0), now),
                overlaps(&rows, local_time(14, 0), local_time(15, 0), now),
                overlaps(&rows, local_time(8, 0), local_time(12, 1), now),
                overlaps(&rows, local_time(11, 0), local_time(15, 0), now),
            ],
            [false, false, true, true]
        );
    }

    #[test]
    fn a_working_row_reaches_up_to_now() {
        let rows = [
            (local_time(6, 0), Some(local_time(7, 0))),
            (local_time(12, 0), None),
        ];
        assert!(overlaps(
            &rows,
            local_time(14, 0),
            local_time(15, 0),
            local_time(20, 0)
        ));
    }
}
