use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{OpEnvelope, kinds};
use bia_core::sync::{LoggedOp, OpStatus, SyncIssue};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::{get_id, parse_enum_column, parse_json_column, to_enum_column, to_json_column};
use crate::clock;
use crate::error::{ApiError, ApiResult, codes};

const OP_ROW_COLUMNS: &str = "ops.seq, ops.op_id, ops.device_id, ops.device_seq, \
     ops.actor_id, ops.payload, ops.client_ts, ops.status, bills.bill_no, ops.reason";
const OP_ROW_SOURCE: &str =
    "ops LEFT JOIN bills ON ops.kind = ?1 AND bills.id = json_extract(ops.payload, '$.bill_id')";
const OP_ROW_COLUMN_COUNT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertOutcome {
    New(i64),
    Duplicate(StoredOp),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredOp {
    pub seq: i64,
    pub status: OpStatus,
    pub reason: Option<String>,
    pub bill_no: Option<i64>,
}

struct OpRow {
    seq: i64,
    env: OpEnvelope,
    status: OpStatus,
    bill_no: Option<i64>,
    reason: Option<String>,
}

pub fn insert(
    tx: &Transaction,
    env: &OpEnvelope,
    status: OpStatus,
    reason: Option<&str>,
) -> ApiResult<InsertOutcome> {
    let device_seq = i64::try_from(env.device_seq)
        .map_err(|_| ApiError::bad_request(codes::INVALID_OP, "Số thứ tự thao tác không hợp lệ"))?;
    let inserted_seq = tx
        .query_row(
            "INSERT INTO ops (op_id, device_id, device_seq, actor_id, kind, payload, client_ts, \
             received_at, status, reason) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
             ON CONFLICT (op_id) DO NOTHING RETURNING seq",
            params![
                env.op_id.as_str(),
                env.device_id.as_str(),
                device_seq,
                env.actor_id.as_str(),
                env.op.kind(),
                to_json_column(&env.op)?,
                env.client_ts.0,
                clock::now().0,
                to_enum_column(&status)?,
                reason,
            ],
            |row| row.get(0),
        )
        .optional()?;
    match inserted_seq {
        Some(seq) => Ok(InsertOutcome::New(seq)),
        None => find_duplicate(tx, &env.op_id),
    }
}

pub fn after(conn: &Connection, seq: i64, limit: usize) -> ApiResult<Vec<LoggedOp>> {
    let rows = find_rows(
        conn,
        &format!(
            "SELECT {OP_ROW_COLUMNS} FROM {OP_ROW_SOURCE} WHERE ops.seq > ?2 ORDER BY ops.seq LIMIT ?3"
        ),
        params![kinds::PAY_BILL, seq, limit_to_sql(limit)],
        row_to_op_row,
    )?;
    Ok(rows
        .into_iter()
        .map(|row| LoggedOp {
            seq: row.seq,
            env: row.env,
            status: row.status,
            bill_no: row.bill_no,
        })
        .collect())
}

pub fn last_seq(conn: &Connection) -> ApiResult<i64> {
    Ok(
        conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM ops", [], |row| {
            row.get(0)
        })?,
    )
}

pub fn issues(conn: &Connection, limit: usize) -> ApiResult<Vec<SyncIssue>> {
    find_rows(
        conn,
        &format!(
            "SELECT {OP_ROW_COLUMNS}, staff.name, devices.label FROM {OP_ROW_SOURCE} \
             LEFT JOIN staff ON staff.id = ops.actor_id \
             LEFT JOIN devices ON devices.id = ops.device_id \
             WHERE ops.status IN (?2, ?3) ORDER BY ops.seq DESC LIMIT ?4"
        ),
        params![
            kinds::PAY_BILL,
            to_enum_column(&OpStatus::Flagged)?,
            to_enum_column(&OpStatus::Rejected)?,
            limit_to_sql(limit),
        ],
        row_to_sync_issue,
    )
}

fn find_duplicate(conn: &Connection, op_id: &Id) -> ApiResult<InsertOutcome> {
    let row = conn.query_row(
        &format!("SELECT {OP_ROW_COLUMNS} FROM {OP_ROW_SOURCE} WHERE ops.op_id = ?2"),
        params![kinds::PAY_BILL, op_id.as_str()],
        row_to_op_row,
    )?;
    Ok(InsertOutcome::Duplicate(StoredOp {
        seq: row.seq,
        status: row.status,
        reason: row.reason,
        bill_no: row.bill_no,
    }))
}

fn find_rows<T>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
    row_to_value: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> ApiResult<Vec<T>> {
    let mut statement = conn.prepare(sql)?;
    let rows = statement
        .query_map(params, row_to_value)?
        .collect::<rusqlite::Result<Vec<T>>>()?;
    Ok(rows)
}

fn row_to_sync_issue(row: &Row) -> rusqlite::Result<SyncIssue> {
    let op_row = row_to_op_row(row)?;
    let device_label: Option<String> = row.get(OP_ROW_COLUMN_COUNT + 1)?;
    Ok(SyncIssue {
        seq: op_row.seq,
        env: op_row.env,
        status: op_row.status,
        reason: op_row.reason,
        actor_name: row.get(OP_ROW_COLUMN_COUNT)?,
        device_label: device_label.filter(|label| !label.is_empty()),
    })
}

fn row_to_op_row(row: &Row) -> rusqlite::Result<OpRow> {
    let device_seq: i64 = row.get(3)?;
    Ok(OpRow {
        seq: row.get(0)?,
        env: OpEnvelope {
            op_id: get_id(row, 1)?,
            device_id: get_id(row, 2)?,
            device_seq: u64::try_from(device_seq).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(3, Type::Integer, Box::new(error))
            })?,
            actor_id: get_id(row, 4)?,
            client_ts: UtcMs(row.get(6)?),
            op: parse_json_column(row, 5)?,
        },
        status: parse_enum_column(row, 7)?,
        bill_no: row.get(8)?,
        reason: row.get(9)?,
    })
}

fn limit_to_sql(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use bia_core::state::SalesState;
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;
    use crate::store::sales::save_bill;
    use crate::store::test_db::{migrated_connection, seed_staff};

    const SESSION: &str = "sess-a";

    fn open_env(seq: u64) -> OpEnvelope {
        let op = testkit::open_table(&sample_catalog(), SESSION, ids::TABLE_1, local_time(14, 0));
        testkit::env("dev-a", seq, ids::CASHIER, op)
    }

    fn insert_all(
        conn: &mut Connection,
        rows: &[(OpEnvelope, OpStatus, Option<&str>)],
    ) -> Vec<InsertOutcome> {
        let tx = conn.transaction().unwrap();
        let outcomes = rows
            .iter()
            .map(|(env, status, reason)| insert(&tx, env, *status, *reason).unwrap())
            .collect();
        tx.commit().unwrap();
        outcomes
    }

    fn outcomes_of_inserting_twice() -> (Vec<InsertOutcome>, i64) {
        let mut conn = migrated_connection();
        let outcomes = insert_all(
            &mut conn,
            &[
                (open_env(1), OpStatus::Flagged, None),
                (open_env(2), OpStatus::Applied, None),
                (open_env(1), OpStatus::Applied, None),
            ],
        );
        let row_count = conn
            .query_row("SELECT COUNT(*) FROM ops", [], |row| row.get(0))
            .unwrap();
        (outcomes, row_count)
    }

    fn duplicate_of_a_saved_payment() -> InsertOutcome {
        let mut conn = migrated_connection();
        let catalog = sample_catalog();
        let mut state = SalesState::default();
        let open = open_env(1);
        state.apply(&open, &catalog).unwrap();
        let payment = testkit::env(
            "dev-a",
            2,
            ids::CASHIER,
            testkit::pay_cash(&state, &catalog, SESSION, local_time(15, 0)),
        );
        let applied = state.apply(&payment, &catalog).unwrap();
        let tx = conn.transaction().unwrap();
        insert(&tx, &payment, OpStatus::Applied, None).unwrap();
        let bill = state.bills.get_mut(&applied.bills[0]).unwrap();
        save_bill(&tx, bill, &catalog.clock()).unwrap();
        let outcome = insert(&tx, &payment, OpStatus::Applied, None).unwrap();
        tx.commit().unwrap();
        outcome
    }

    fn duplicate_of_a_rejected_op() -> InsertOutcome {
        let mut conn = migrated_connection();
        insert_all(
            &mut conn,
            &[
                (open_env(1), OpStatus::Applied, None),
                (
                    open_env(2),
                    OpStatus::Rejected,
                    Some("missing permission BANHANG.MOBAN"),
                ),
                (open_env(2), OpStatus::Applied, None),
            ],
        )
        .remove(2)
    }

    fn logged_after(seq: i64, limit: usize) -> Vec<(i64, u64)> {
        let mut conn = migrated_connection();
        insert_all(
            &mut conn,
            &[1, 2, 3].map(|seq| (open_env(seq), OpStatus::Applied, None)),
        );
        after(&conn, seq, limit)
            .unwrap()
            .into_iter()
            .map(|logged| (logged.seq, logged.env.device_seq))
            .collect()
    }

    fn first_logged_op() -> LoggedOp {
        let mut conn = migrated_connection();
        insert_all(&mut conn, &[(open_env(1), OpStatus::Flagged, None)]);
        after(&conn, 0, 10).unwrap().remove(0)
    }

    fn last_seq_before_and_after_two_inserts() -> (i64, i64) {
        let mut conn = migrated_connection();
        let before = last_seq(&conn).unwrap();
        insert_all(
            &mut conn,
            &[1, 2].map(|seq| (open_env(seq), OpStatus::Applied, None)),
        );
        (before, last_seq(&conn).unwrap())
    }

    fn listed_issues() -> Vec<(i64, OpStatus, Option<String>)> {
        list_issues_of_dev_a()
            .into_iter()
            .map(|issue| (issue.seq, issue.status, issue.reason))
            .collect()
    }

    fn issue_actor_names() -> Vec<Option<String>> {
        let mut conn = migrated_connection();
        seed_staff(&conn, &sample_catalog());
        let mut stranger_op = open_env(2);
        stranger_op.actor_id = Id::from("staff-404");
        insert_all(
            &mut conn,
            &[
                (open_env(1), OpStatus::Flagged, None),
                (stranger_op, OpStatus::Rejected, Some("unknown staff")),
            ],
        );
        issues(&conn, 10)
            .unwrap()
            .into_iter()
            .map(|issue| issue.actor_name)
            .collect()
    }

    fn device_labels(label: &str) -> Vec<Option<String>> {
        let mut conn = migrated_connection();
        conn.execute(
            "INSERT INTO devices (id, label, last_seen_at) VALUES ('dev-a', ?1, 0)",
            [label],
        )
        .unwrap();
        insert_all(&mut conn, &[(open_env(1), OpStatus::Flagged, None)]);
        issues(&conn, 10)
            .unwrap()
            .into_iter()
            .map(|issue| issue.device_label)
            .collect()
    }

    fn list_issues_of_dev_a() -> Vec<SyncIssue> {
        let mut conn = migrated_connection();
        insert_all(
            &mut conn,
            &[
                (open_env(1), OpStatus::Applied, None),
                (open_env(2), OpStatus::Flagged, None),
                (
                    open_env(3),
                    OpStatus::Rejected,
                    Some("missing permission BANHANG.MOBAN"),
                ),
                (open_env(4), OpStatus::Rejected, Some("unknown session")),
            ],
        );
        issues(&conn, 2).unwrap()
    }

    #[test]
    fn insert_numbers_new_ops_in_arrival_order() {
        let (outcomes, _) = outcomes_of_inserting_twice();
        assert_eq!(
            outcomes[..2],
            [InsertOutcome::New(1), InsertOutcome::New(2)]
        );
    }

    #[test]
    fn inserting_the_same_op_id_again_writes_nothing_and_answers_the_first_result() {
        let (outcomes, row_count) = outcomes_of_inserting_twice();
        assert_eq!(
            outcomes[2],
            InsertOutcome::Duplicate(StoredOp {
                seq: 1,
                status: OpStatus::Flagged,
                reason: None,
                bill_no: None,
            })
        );
        assert_eq!(row_count, 2);
    }

    #[test]
    fn a_duplicate_payment_answers_the_bill_number_of_the_first() {
        assert_eq!(
            duplicate_of_a_saved_payment(),
            InsertOutcome::Duplicate(StoredOp {
                seq: 1,
                status: OpStatus::Applied,
                reason: None,
                bill_no: Some(1),
            })
        );
    }

    #[test]
    fn a_duplicate_of_a_rejected_op_answers_its_stored_status_and_reason() {
        assert_eq!(
            duplicate_of_a_rejected_op(),
            InsertOutcome::Duplicate(StoredOp {
                seq: 2,
                status: OpStatus::Rejected,
                reason: Some(String::from("missing permission BANHANG.MOBAN")),
                bill_no: None,
            })
        );
    }

    #[test]
    fn after_returns_only_the_ops_after_the_sequence_up_to_the_limit() {
        assert_eq!(logged_after(1, 10), vec![(2, 2), (3, 3)]);
        assert_eq!(logged_after(0, 2), vec![(1, 1), (2, 2)]);
        assert_eq!(logged_after(3, 10), Vec::new());
    }

    #[test]
    fn a_logged_op_reads_back_the_envelope_it_stored() {
        let logged = first_logged_op();
        assert_eq!(logged.env, open_env(1));
        assert_eq!((logged.status, logged.bill_no), (OpStatus::Flagged, None));
    }

    #[test]
    fn last_seq_is_0_on_an_empty_log() {
        assert_eq!(last_seq_before_and_after_two_inserts(), (0, 2));
    }

    #[test]
    fn issues_lists_flagged_and_rejected_ops_newest_first() {
        assert_eq!(
            listed_issues(),
            vec![
                (4, OpStatus::Rejected, Some(String::from("unknown session"))),
                (
                    3,
                    OpStatus::Rejected,
                    Some(String::from("missing permission BANHANG.MOBAN"))
                ),
            ]
        );
    }

    #[test]
    fn an_issue_names_its_staff_when_the_staff_is_known() {
        assert_eq!(
            issue_actor_names(),
            vec![None, Some(String::from("Thu ngân 1"))]
        );
    }

    #[test]
    fn an_issue_carries_the_device_label_and_an_empty_label_is_none() {
        assert_eq!(
            device_labels("Điện thoại quầy"),
            vec![Some(String::from("Điện thoại quầy"))]
        );
        assert_eq!(device_labels(""), vec![None]);
    }
}
