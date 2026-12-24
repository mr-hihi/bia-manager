use bia_core::ids::{Id, UtcMs};
use bia_core::print::{
    BankAccount, BankSettings, PrintJob, PrintJobKind, PrintJobStatus, PrintRequest,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::catalog::{self, meta_keys};
use super::{get_id, parse_enum_column, to_enum_column, to_json_column};
use crate::clock;
use crate::error::{ApiError, ApiResult};

const BANK_ACCOUNT_COLUMNS: &str = "id, bank_bin, bank_name, account_no, account_name, max_amount";
const JOB_COLUMNS: &str = "id, kind, bill_id, session_id, status, created_at, attempts, error";
const BILL_ID_COLUMN: usize = 2;

pub fn find_bank_accounts(conn: &Connection) -> ApiResult<Vec<BankAccount>> {
    let accounts = conn
        .prepare(&format!(
            "SELECT {BANK_ACCOUNT_COLUMNS} FROM transfer_accounts \
             ORDER BY max_amount IS NULL, max_amount"
        ))?
        .query_map([], row_to_bank_account)?
        .collect::<rusqlite::Result<Vec<BankAccount>>>()?;
    Ok(accounts)
}

pub fn find_bank_account(conn: &Connection, id: &Id) -> ApiResult<Option<BankAccount>> {
    Ok(conn
        .query_row(
            &format!("SELECT {BANK_ACCOUNT_COLUMNS} FROM transfer_accounts WHERE id = ?1"),
            [id.as_str()],
            row_to_bank_account,
        )
        .optional()?)
}

pub fn save_bank_account(conn: &Connection, account: &BankAccount) -> ApiResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO transfer_accounts ({BANK_ACCOUNT_COLUMNS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT (id) DO UPDATE SET bank_bin = excluded.bank_bin, \
             bank_name = excluded.bank_name, account_no = excluded.account_no, \
             account_name = excluded.account_name, max_amount = excluded.max_amount"
        ),
        params![
            account.id.as_str(),
            account.bank_bin,
            account.bank_name,
            account.account_no,
            account.account_name,
            account.max_amount,
        ],
    )?;
    Ok(())
}

pub fn delete_bank_account(conn: &Connection, id: &Id) -> ApiResult<()> {
    conn.execute("DELETE FROM transfer_accounts WHERE id = ?1", [id.as_str()])?;
    Ok(())
}

pub fn find_bank_settings(conn: &Connection) -> ApiResult<BankSettings> {
    Ok(BankSettings {
        accounts: find_bank_accounts(conn)?,
        qr_on_receipt: find_receipt_qr(conn)?,
    })
}

pub fn find_receipt_qr(conn: &Connection) -> ApiResult<bool> {
    let Some(json) = catalog::find_meta(conn, meta_keys::QR_ON_RECEIPT)? else {
        return Ok(false);
    };
    serde_json::from_str(&json).map_err(ApiError::internal)
}

pub fn save_receipt_qr(conn: &Connection, qr_on_receipt: bool) -> ApiResult<()> {
    catalog::save_meta(
        conn,
        meta_keys::QR_ON_RECEIPT,
        &to_json_column(&qr_on_receipt)?,
    )
}

fn row_to_bank_account(row: &Row) -> rusqlite::Result<BankAccount> {
    Ok(BankAccount {
        id: get_id(row, 0)?,
        bank_bin: row.get(1)?,
        bank_name: row.get(2)?,
        account_no: row.get(3)?,
        account_name: row.get(4)?,
        max_amount: row.get(5)?,
    })
}

pub fn enqueue(tx: &Transaction, job: &PrintJob) -> ApiResult<bool> {
    let inserted = tx.execute(
        "INSERT INTO print_jobs (id, kind, bill_id, session_id, status, created_at, attempts, \
         error) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT DO NOTHING",
        params![
            job.id.as_str(),
            to_enum_column(&job.request.kind())?,
            job.request.bill_id().map(Id::as_str),
            job.request.session_id().map(Id::as_str),
            to_enum_column(&job.status)?,
            job.created_at.0,
            job.attempts,
            job.error,
        ],
    )?;
    Ok(inserted == 1)
}

pub fn find_jobs(
    conn: &Connection,
    status: PrintJobStatus,
    limit: usize,
) -> ApiResult<Vec<PrintJob>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {JOB_COLUMNS} FROM print_jobs WHERE status = ?1 \
         ORDER BY created_at, rowid LIMIT ?2"
    ))?;
    let jobs = statement
        .query_map(
            params![
                to_enum_column(&status)?,
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            row_to_print_job,
        )?
        .collect::<rusqlite::Result<Vec<PrintJob>>>()?;
    Ok(jobs)
}

pub fn find_job(conn: &Connection, id: &Id) -> ApiResult<Option<PrintJob>> {
    Ok(conn
        .query_row(
            &format!("SELECT {JOB_COLUMNS} FROM print_jobs WHERE id = ?1"),
            [id.as_str()],
            row_to_print_job,
        )
        .optional()?)
}

pub fn claim(conn: &Connection, id: &Id) -> ApiResult<bool> {
    let claimed = conn.execute(
        "UPDATE print_jobs SET status = ?2, attempts = attempts + 1 WHERE id = ?1 AND status = ?3",
        params![
            id.as_str(),
            to_enum_column(&PrintJobStatus::Printing)?,
            to_enum_column(&PrintJobStatus::Queued)?,
        ],
    )?;
    Ok(claimed == 1)
}

pub fn mark_done(conn: &Connection, id: &Id) -> ApiResult<bool> {
    finish(conn, id, PrintJobStatus::Done, None)
}

pub fn mark_failed(conn: &Connection, id: &Id, error: &str) -> ApiResult<bool> {
    finish(conn, id, PrintJobStatus::Failed, Some(error))
}

fn finish(
    conn: &Connection,
    id: &Id,
    status: PrintJobStatus,
    error: Option<&str>,
) -> ApiResult<bool> {
    let finished = conn.execute(
        "UPDATE print_jobs SET status = ?2, done_at = ?3, error = ?4 WHERE id = ?1",
        params![id.as_str(), to_enum_column(&status)?, clock::now().0, error],
    )?;
    Ok(finished == 1)
}

fn row_to_print_job(row: &Row) -> rusqlite::Result<PrintJob> {
    let kind: PrintJobKind = parse_enum_column(row, 1)?;
    let bill_id = row.get::<_, Option<String>>(BILL_ID_COLUMN)?.map(Id::from);
    let session_id = row.get::<_, Option<String>>(3)?.map(Id::from);
    let request = match (kind, bill_id, session_id) {
        (PrintJobKind::Bill, Some(bill_id), _) => PrintRequest::Bill { bill_id },
        (PrintJobKind::Reprint, Some(bill_id), _) => PrintRequest::Reprint { bill_id },
        (PrintJobKind::Temp, _, Some(session_id)) => PrintRequest::Temp { session_id },
        _ => return Err(missing_target_error()),
    };
    Ok(PrintJob {
        id: get_id(row, 0)?,
        request,
        status: parse_enum_column(row, 4)?,
        created_at: UtcMs(row.get(5)?),
        attempts: row.get(6)?,
        error: row.get(7)?,
    })
}

fn missing_target_error() -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        BILL_ID_COLUMN,
        Type::Null,
        "a print job lacks the bill or session it prints".into(),
    )
}

#[cfg(test)]
mod tests {
    use bia_core::money::Vnd;

    use super::*;
    use crate::store::test_db::migrated_connection;

    fn bill_job(kind_request: fn(Id) -> PrintRequest, at: i64) -> PrintJob {
        PrintJob::new_queued(kind_request(Id::from("bill-1")), UtcMs(at))
    }

    fn paid_bill_request(bill_id: Id) -> PrintRequest {
        PrintRequest::Bill { bill_id }
    }

    fn reprint_request(bill_id: Id) -> PrintRequest {
        PrintRequest::Reprint { bill_id }
    }

    fn enqueue_all(conn: &mut Connection, jobs: &[PrintJob]) -> Vec<bool> {
        let tx = conn.transaction().unwrap();
        let inserted = jobs.iter().map(|job| enqueue(&tx, job).unwrap()).collect();
        tx.commit().unwrap();
        inserted
    }

    fn queued_after_enqueuing(jobs: &[PrintJob]) -> (Vec<bool>, Vec<PrintJob>) {
        let mut conn = migrated_connection();
        let inserted = enqueue_all(&mut conn, jobs);
        let queued = find_jobs(&conn, PrintJobStatus::Queued, 10).unwrap();
        (inserted, queued)
    }

    fn temp_job() -> PrintJob {
        PrintJob::new_queued(
            PrintRequest::Temp {
                session_id: Id::from("sess-1"),
            },
            UtcMs(3),
        )
    }

    struct Lifecycle {
        first_claim: bool,
        second_claim: bool,
        after_failure: Option<PrintJob>,
        queued: usize,
        unknown_claim: bool,
        unknown_done: bool,
    }

    fn claim_then_fail() -> Lifecycle {
        let mut conn = migrated_connection();
        let job = temp_job();
        enqueue_all(&mut conn, std::slice::from_ref(&job));
        let first_claim = claim(&conn, &job.id).unwrap();
        let second_claim = claim(&conn, &job.id).unwrap();
        mark_failed(&conn, &job.id, "printer offline").unwrap();
        Lifecycle {
            first_claim,
            second_claim,
            after_failure: find_job(&conn, &job.id).unwrap(),
            queued: find_jobs(&conn, PrintJobStatus::Queued, 10).unwrap().len(),
            unknown_claim: claim(&conn, &Id::from("job-404")).unwrap(),
            unknown_done: mark_done(&conn, &Id::from("job-404")).unwrap(),
        }
    }

    fn done_status_after_claim() -> Option<(PrintJobStatus, u32, Option<String>)> {
        let mut conn = migrated_connection();
        let job = temp_job();
        enqueue_all(&mut conn, std::slice::from_ref(&job));
        claim(&conn, &job.id).unwrap();
        mark_done(&conn, &job.id).unwrap();
        find_job(&conn, &job.id)
            .unwrap()
            .map(|found| (found.status, found.attempts, found.error))
    }

    #[test]
    fn queued_jobs_come_back_oldest_first_as_they_were_stored() {
        let jobs = [bill_job(reprint_request, 9), bill_job(paid_bill_request, 4)];
        let (inserted, queued) = queued_after_enqueuing(&jobs);
        assert_eq!(inserted, vec![true, true]);
        assert_eq!(queued, vec![jobs[1].clone(), jobs[0].clone()]);
    }

    #[test]
    fn a_paid_bill_gets_one_automatic_job_however_often_it_is_queued() {
        let jobs = [
            bill_job(paid_bill_request, 1),
            bill_job(paid_bill_request, 2),
        ];
        let (inserted, queued) = queued_after_enqueuing(&jobs);
        assert_eq!(inserted, vec![true, false]);
        assert_eq!(queued, vec![jobs[0].clone()]);
    }

    #[test]
    fn a_bill_may_be_reprinted_any_number_of_times() {
        let jobs = [
            bill_job(paid_bill_request, 1),
            bill_job(reprint_request, 2),
            bill_job(reprint_request, 3),
        ];
        assert_eq!(queued_after_enqueuing(&jobs).0, vec![true, true, true]);
    }

    #[test]
    fn only_one_claim_wins_and_a_failure_keeps_its_reason() {
        let lifecycle = claim_then_fail();
        assert_eq!(
            (
                lifecycle.first_claim,
                lifecycle.second_claim,
                lifecycle.queued
            ),
            (true, false, 0)
        );
        assert_eq!(
            lifecycle
                .after_failure
                .map(|job| (job.status, job.attempts, job.error)),
            Some((
                PrintJobStatus::Failed,
                1,
                Some(String::from("printer offline"))
            ))
        );
    }

    #[test]
    fn an_unknown_job_can_be_neither_claimed_nor_finished() {
        let lifecycle = claim_then_fail();
        assert_eq!(
            (lifecycle.unknown_claim, lifecycle.unknown_done),
            (false, false)
        );
    }

    #[test]
    fn a_printed_job_is_done_after_one_attempt() {
        assert_eq!(
            done_status_after_claim(),
            Some((PrintJobStatus::Done, 1, None))
        );
    }

    fn bank_account(id: &str, account_no: &str, max_amount: Option<Vnd>) -> BankAccount {
        BankAccount {
            id: Id::from(id),
            bank_bin: String::from("970436"),
            bank_name: String::from("Vietcombank"),
            account_no: account_no.to_owned(),
            account_name: String::from("NGUYEN VAN A"),
            max_amount,
        }
    }

    fn connection_with_accounts(accounts: &[BankAccount]) -> Connection {
        let conn = migrated_connection();
        for account in accounts {
            save_bank_account(&conn, account).unwrap();
        }
        conn
    }

    #[test]
    fn the_accounts_come_in_the_order_of_their_limits_with_the_open_one_last() {
        let accounts = [
            bank_account("bank-open", "1", None),
            bank_account("bank-high", "2", Some(1_000_000)),
            bank_account("bank-low", "3", Some(200_000)),
        ];
        let conn = connection_with_accounts(&accounts);
        let [open, high, low] = accounts;
        assert_eq!(find_bank_accounts(&conn), Ok(vec![low, high, open]));
    }

    #[test]
    fn a_second_save_replaces_the_account_and_a_delete_removes_only_that_one() {
        let kept = bank_account("bank-b", "0011001234567", None);
        let replaced = bank_account("bank-a", "9988776655", Some(500_000));
        let conn = connection_with_accounts(&[
            bank_account("bank-a", "0011001234567", Some(200_000)),
            kept.clone(),
            replaced.clone(),
        ]);
        assert_eq!(
            find_bank_account(&conn, &replaced.id),
            Ok(Some(replaced.clone()))
        );
        delete_bank_account(&conn, &replaced.id).unwrap();
        assert_eq!(find_bank_account(&conn, &replaced.id), Ok(None));
        assert_eq!(find_bank_accounts(&conn), Ok(vec![kept]));
    }

    #[test]
    fn the_qr_on_every_receipt_is_off_until_the_club_turns_it_on() {
        let conn = migrated_connection();
        let mut read = vec![find_receipt_qr(&conn).unwrap()];
        for qr_on_receipt in [true, false] {
            save_receipt_qr(&conn, qr_on_receipt).unwrap();
            read.push(find_bank_settings(&conn).unwrap().qr_on_receipt);
        }
        assert_eq!(read, [false, true, false]);
    }
}
