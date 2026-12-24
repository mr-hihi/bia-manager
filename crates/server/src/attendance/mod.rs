use bia_core::attendance::{AttendanceRecord, WayIn, WayOut};
use bia_core::auth::Me;
use bia_core::ids::{Id, UtcMs};
use bia_core::perm;
use bia_core::shift::ShiftKind;
use rusqlite::{Connection, Transaction};

use crate::error::{ApiError, ApiResult, codes};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::{attendance, shifts, staff};

pub mod sheet;

/// Clocks staff in and out within one transaction, at one moment, for one caller.
pub struct TimeClock<'a> {
    pub tx: &'a Transaction<'a>,
    pub actor_id: &'a Id,
    pub source: &'a str,
    pub now: UtcMs,
}

impl TimeClock<'_> {
    /// Opens a row for staff who take part in attendance, unless they are already working.
    pub fn clock_in(&self, staff: &Me, way_in: WayIn) -> ApiResult<()> {
        if !staff.is_clocked || attendance::find_working_of(self.tx, &staff.id, self.now)?.is_some()
        {
            return Ok(());
        }
        let row_id = attendance::open_row(self.tx, &staff.id, way_in, self.now)?;
        self.record(
            actions::CLOCK_IN,
            &row_id,
            format!("Chấm giờ vào {} · {}", staff.name, way_in.label()),
        )
    }

    pub fn clock_out(&self, record: &AttendanceRecord, way_out: WayOut) -> ApiResult<()> {
        attendance::close_row(self.tx, &record.id, way_out, self.now)?;
        self.record(
            actions::CLOCK_OUT,
            &record.id,
            format!("Chấm giờ về {} · {}", record.staff_name, way_out.label()),
        )
    }

    /// Clocks in on the staff member's own request; one who is already working keeps the row.
    pub fn start_work(&self, staff: &Me, way_in: WayIn) -> ApiResult<AttendanceRecord> {
        self.clock_in(staff, way_in)?;
        attendance::find_working_of(self.tx, &staff.id, self.now)?.ok_or_else(row_not_found)
    }

    /// Clocks out on the staff member's own request, unless they answer for the cash drawer.
    pub fn leave_work(&self, staff_id: &Id) -> ApiResult<AttendanceRecord> {
        let record =
            attendance::find_working_of(self.tx, staff_id, self.now)?.ok_or_else(|| {
                ApiError::conflict(codes::NOT_WORKING, "Bạn chưa vào ca hoặc đã chấm giờ về")
            })?;
        if find_drawer_holder(self.tx, self.now)?.as_ref() == Some(staff_id) {
            return Err(ApiError::conflict(
                codes::DRAWER_HOLDER,
                "Bạn đang giữ két, hãy giao ca hoặc kết thúc ngày làm việc",
            ));
        }
        self.clock_out(&record, WayOut::Leave)?;
        attendance::find_record(self.tx, &record.id)?.ok_or_else(row_not_found)
    }

    fn record(&self, action: &'static str, row_id: &Id, description: String) -> ApiResult<()> {
        audit::record(
            self.tx,
            &AuditEntry {
                actor_id: Some(self.actor_id.clone()),
                action,
                table_name: tables::ATTENDANCE,
                record_id: row_id.to_string(),
                description,
                source: self.source.to_owned(),
            },
        )
    }
}

fn row_not_found() -> ApiError {
    ApiError::not_found("Không tìm thấy giờ công")
}

/// Who answers for the cash drawer: the receiver of the last handover, else the first working
/// staff who may close a shift. A waiter clocked in on the counter PC works in the session of the
/// cashier, so that row alone never gives them the drawer.
pub fn find_drawer_holder(conn: &Connection, now: UtcMs) -> ApiResult<Option<Id>> {
    let last_shift = shifts::find_last(conn)?;
    if let Some(shift) = last_shift.filter(|shift| shift.kind == ShiftKind::Handover) {
        return Ok(shift.receiver_id);
    }
    let working = attendance::find_working(conn, now)?;
    for record in working
        .into_iter()
        .filter(|record| record.way_in != WayIn::Counter)
    {
        let may_close_shift = staff::perm_set(conn, &record.staff_id)?
            .is_some_and(|perms| perms.has(perm::BANHANG_CHOTCA));
        if may_close_shift {
            return Ok(Some(record.staff_id));
        }
    }
    Ok(None)
}
