use bia_core::ids::{Id, UtcMs};
use bia_core::money::Vnd;
use bia_core::payroll::{Adjustment, HourlyRate, PayMonth, PayrollLine};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::{get_id, parse_date_column, parse_json_column, to_json_column};
use crate::error::ApiResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffAdjustment {
    pub staff_id: Id,
    pub staff_name: String,
    pub adjustment: Adjustment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closing {
    pub closed_at: UtcMs,
    pub lines: Vec<PayrollLine>,
}

pub fn find_rates(conn: &Connection) -> ApiResult<Vec<HourlyRate>> {
    let rates = conn
        .prepare(
            "SELECT r.staff_id, s.name, r.per_hour, r.from_day FROM hourly_rates r \
             JOIN staff s ON s.id = r.staff_id ORDER BY s.name, s.id, r.from_day DESC",
        )?
        .query_map([], row_to_rate)?
        .collect::<rusqlite::Result<Vec<HourlyRate>>>()?;
    Ok(rates)
}

pub fn find_rate_from(
    conn: &Connection,
    staff_id: &Id,
    from_day: NaiveDate,
) -> ApiResult<Option<Vnd>> {
    let found = conn
        .query_row(
            "SELECT per_hour FROM hourly_rates WHERE staff_id = ?1 AND from_day = ?2",
            params![staff_id.as_str(), from_day.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found)
}

pub fn save_rate(
    tx: &Transaction,
    staff_id: &Id,
    from_day: NaiveDate,
    per_hour: Vnd,
) -> ApiResult<()> {
    tx.execute(
        "INSERT INTO hourly_rates (staff_id, from_day, per_hour) VALUES (?1, ?2, ?3) \
         ON CONFLICT (staff_id, from_day) DO UPDATE SET per_hour = excluded.per_hour",
        params![staff_id.as_str(), from_day.to_string(), per_hour],
    )?;
    Ok(())
}

pub fn find_adjustments(conn: &Connection, month: PayMonth) -> ApiResult<Vec<StaffAdjustment>> {
    let adjustments = conn
        .prepare(
            "SELECT a.staff_id, s.name, a.amount, a.note FROM payroll_adjustments a \
             JOIN staff s ON s.id = a.staff_id WHERE a.month = ?1",
        )?
        .query_map([month.to_string()], |row| {
            Ok(StaffAdjustment {
                staff_id: get_id(row, 0)?,
                staff_name: row.get(1)?,
                adjustment: Adjustment {
                    amount: row.get(2)?,
                    note: row.get(3)?,
                },
            })
        })?
        .collect::<rusqlite::Result<Vec<StaffAdjustment>>>()?;
    Ok(adjustments)
}

pub fn save_adjustment(
    tx: &Transaction,
    staff_id: &Id,
    month: PayMonth,
    adjustment: &Adjustment,
) -> ApiResult<()> {
    tx.execute(
        "INSERT INTO payroll_adjustments (staff_id, month, amount, note) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (staff_id, month) DO UPDATE SET amount = excluded.amount, note = excluded.note",
        params![
            staff_id.as_str(),
            month.to_string(),
            adjustment.amount,
            adjustment.note
        ],
    )?;
    Ok(())
}

pub fn find_closing(conn: &Connection, month: PayMonth) -> ApiResult<Option<Closing>> {
    let found = conn
        .query_row(
            "SELECT closed_at, lines FROM payroll_closings WHERE month = ?1",
            [month.to_string()],
            |row| {
                Ok(Closing {
                    closed_at: UtcMs(row.get(0)?),
                    lines: parse_json_column(row, 1)?,
                })
            },
        )
        .optional()?;
    Ok(found)
}

pub fn save_closing(tx: &Transaction, month: PayMonth, closing: &Closing) -> ApiResult<()> {
    tx.execute(
        "INSERT INTO payroll_closings (month, closed_at, lines) VALUES (?1, ?2, ?3)",
        params![
            month.to_string(),
            closing.closed_at.0,
            to_json_column(&closing.lines)?
        ],
    )?;
    Ok(())
}

pub fn delete_closing(tx: &Transaction, month: PayMonth) -> ApiResult<bool> {
    let deleted = tx.execute(
        "DELETE FROM payroll_closings WHERE month = ?1",
        [month.to_string()],
    )?;
    Ok(deleted > 0)
}

fn row_to_rate(row: &Row) -> rusqlite::Result<HourlyRate> {
    Ok(HourlyRate {
        staff_id: get_id(row, 0)?,
        staff_name: row.get(1)?,
        per_hour: row.get(2)?,
        from_day: parse_date_column(row, 3)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?,
    })
}
