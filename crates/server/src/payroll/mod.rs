use std::collections::BTreeMap;

use bia_core::attendance::AttendanceFilter;
use bia_core::clock::LocalClock;
use bia_core::ids::Id;
use bia_core::payroll::{
    Adjustment, HourlyRate, PayMonth, PayrollLine, PayrollSheet, StaffMonth, WorkedRow,
    compute_line,
};
use chrono::Days;
use rusqlite::Connection;

use crate::error::{ApiError, ApiResult, codes};
use crate::store::{attendance, payroll};

pub mod sheet;

#[derive(Default)]
struct StaffWork {
    staff_name: String,
    worked: Vec<WorkedRow>,
    rates: Vec<HourlyRate>,
    adjustment: Adjustment,
}

/// A closed month shows the lines it was closed with; an open one is worked out each time.
pub fn load_sheet(
    conn: &Connection,
    month: PayMonth,
    clock: &LocalClock,
) -> ApiResult<PayrollSheet> {
    let closing = payroll::find_closing(conn, month)?;
    Ok(PayrollSheet {
        month: month.to_string(),
        closed: closing.is_some(),
        closed_at: closing.as_ref().map(|closing| closing.closed_at),
        rows: match closing {
            Some(closing) => closing.lines,
            None => compute_lines(conn, month, clock)?,
        },
    })
}

/// One line for everybody who worked in the month, has an adjustment in it or has a rate by its
/// end, in name order.
pub fn compute_lines(
    conn: &Connection,
    month: PayMonth,
    clock: &LocalClock,
) -> ApiResult<Vec<PayrollLine>> {
    let mut work_by_staff: BTreeMap<Id, StaffWork> = BTreeMap::new();
    let mut work_of = |staff_id: Id, staff_name: String, change: &mut dyn FnMut(&mut StaffWork)| {
        let work = work_by_staff.entry(staff_id).or_default();
        work.staff_name = staff_name;
        change(work);
    };
    for record in attendance::find_records(conn, &month_filter(month, clock))? {
        let row = WorkedRow {
            day: clock.local_date(record.clock_in_at),
            minutes: record.minutes(),
        };
        work_of(record.staff_id, record.staff_name, &mut |work| {
            work.worked.push(row);
        });
    }
    for rate in payroll::find_rates(conn)? {
        if rate.from_day <= month.last_day() {
            work_of(
                rate.staff_id.clone(),
                rate.staff_name.clone(),
                &mut |work| {
                    work.rates.push(rate.clone());
                },
            );
        }
    }
    for entry in payroll::find_adjustments(conn, month)? {
        work_of(entry.staff_id, entry.staff_name, &mut |work| {
            work.adjustment = entry.adjustment.clone();
        });
    }
    let mut lines: Vec<PayrollLine> = work_by_staff
        .iter()
        .map(|(staff_id, work)| {
            compute_line(StaffMonth {
                staff_id,
                staff_name: &work.staff_name,
                worked: &work.worked,
                rates: &work.rates,
                adjustment: work.adjustment.clone(),
            })
        })
        .collect();
    lines.sort_by(|left, right| left.staff_name.cmp(&right.staff_name));
    Ok(lines)
}

fn month_filter(month: PayMonth, clock: &LocalClock) -> AttendanceFilter {
    AttendanceFilter {
        from: Some(clock.from_local(month.first_day(), 0)),
        to: month
            .last_day()
            .checked_add_days(Days::new(1))
            .map(|next_day| clock.from_local(next_day, 0)),
        staff_id: None,
    }
}

pub fn require_open_month(conn: &Connection, month: PayMonth) -> ApiResult<()> {
    if payroll::find_closing(conn, month)?.is_none() {
        return Ok(());
    }
    Err(ApiError::conflict(
        codes::MONTH_CLOSED,
        format!("Lương {} đã chốt, hãy mở lại trước khi sửa", month.label()),
    ))
}
