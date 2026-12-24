use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::clock::LocalClock;
use crate::ids::{Id, UtcMs};
use crate::list::QueryString;

pub const FORGOTTEN_AFTER_HOURS: u32 = 16;
pub const MAX_CORRECTION_REASON_CHARS: usize = 300;
pub const ATTENDANCE_FILE_NAME: &str = "gio-cong.xlsx";
const MS_PER_MINUTE: i64 = 60_000;
const MINUTES_PER_HOUR: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WayIn {
    Login,
    Handover,
    Start,
    Counter,
}

impl WayIn {
    pub fn label(self) -> &'static str {
        match self {
            WayIn::Login => "Đăng nhập",
            WayIn::Handover => "Nhận ca",
            WayIn::Start => "Vào ca",
            WayIn::Counter => "Mục Phục vụ",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WayOut {
    Handover,
    EndDay,
    Leave,
}

impl WayOut {
    pub fn label(self) -> &'static str {
        match self {
            WayOut::Handover => "Giao ca",
            WayOut::EndDay => "Kết thúc ngày",
            WayOut::Leave => "Ra về",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttendanceStatus {
    Working,
    Left,
    Forgotten,
    Corrected,
}

impl AttendanceStatus {
    pub fn label(self) -> &'static str {
        match self {
            AttendanceStatus::Working => "Đang làm",
            AttendanceStatus::Left => "Đã về",
            AttendanceStatus::Forgotten => "Quên chấm về",
            AttendanceStatus::Corrected => "Đã sửa",
        }
    }
}

/// The earliest clock-in an open row may have at `now` and still count as working.
pub fn working_since_limit(now: UtcMs) -> UtcMs {
    now.minus_hours(FORGOTTEN_AFTER_HOURS)
}

/// Counts between the minutes the screens show, so the hours always match the two times next to
/// them whatever the seconds are.
pub fn count_minutes(clock_in_at: UtcMs, clock_out_at: UtcMs) -> i64 {
    let minute_of = |at: UtcMs| at.0.div_euclid(MS_PER_MINUTE);
    minute_of(clock_out_at) - minute_of(clock_in_at)
}

/// What the "Chấm công" page offers its staff: start, leave, or hand the drawer over first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendanceNow {
    pub working_since: Option<UtcMs>,
    pub is_drawer_holder: bool,
}

/// A waiter who clocks in and out on the counter PC, in the session of the cashier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiter {
    pub id: Id,
    pub name: String,
    pub working_since: Option<UtcMs>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WaiterPassword {
    pub password: String,
}

pub fn describe_minutes(minutes: i64) -> String {
    let hours = minutes / MINUTES_PER_HOUR;
    match (hours, minutes % MINUTES_PER_HOUR) {
        (0, rest) => format!("{rest} phút"),
        (hours, 0) => format!("{hours} giờ"),
        (hours, rest) => format!("{hours} giờ {rest} phút"),
    }
}

/// What is stored of a row; the day, the minutes and the status are always worked out from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttendanceRecord {
    pub id: Id,
    pub staff_id: Id,
    pub staff_name: String,
    pub clock_in_at: UtcMs,
    pub clock_out_at: Option<UtcMs>,
    pub way_in: WayIn,
    pub way_out: Option<WayOut>,
    pub reason: Option<String>,
}

impl AttendanceRecord {
    pub fn status(&self, now: UtcMs) -> AttendanceStatus {
        if self.reason.is_some() {
            return AttendanceStatus::Corrected;
        }
        if self.clock_out_at.is_some() {
            return AttendanceStatus::Left;
        }
        if self.clock_in_at < working_since_limit(now) {
            return AttendanceStatus::Forgotten;
        }
        AttendanceStatus::Working
    }

    pub fn minutes(&self) -> Option<i64> {
        self.clock_out_at
            .map(|clock_out_at| count_minutes(self.clock_in_at, clock_out_at))
    }

    pub fn to_row(&self, clock: &LocalClock, now: UtcMs) -> AttendanceRow {
        AttendanceRow {
            id: self.id.clone(),
            staff_id: self.staff_id.clone(),
            staff_name: self.staff_name.clone(),
            day: clock.local_date(self.clock_in_at),
            clock_in_at: self.clock_in_at,
            clock_out_at: self.clock_out_at,
            minutes: self.minutes(),
            way_in: self.way_in,
            way_out: self.way_out,
            status: self.status(now),
            reason: self.reason.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendanceRow {
    pub id: Id,
    pub staff_id: Id,
    pub staff_name: String,
    pub day: NaiveDate,
    pub clock_in_at: UtcMs,
    pub clock_out_at: Option<UtcMs>,
    pub minutes: Option<i64>,
    pub way_in: WayIn,
    pub way_out: Option<WayOut>,
    pub status: AttendanceStatus,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendanceList {
    pub rows: Vec<AttendanceRow>,
    pub total_minutes: i64,
}

impl AttendanceList {
    pub fn new(rows: Vec<AttendanceRow>) -> AttendanceList {
        AttendanceList {
            total_minutes: rows.iter().filter_map(|row| row.minutes).sum(),
            rows,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AttendanceFilter {
    pub from: Option<UtcMs>,
    pub to: Option<UtcMs>,
    pub staff_id: Option<Id>,
}

impl AttendanceFilter {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add_some("from", self.from.map(|at| at.0))
            .add_some("to", self.to.map(|at| at.0))
            .add_some("staff_id", self.staff_id.as_ref())
            .render()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendanceCorrection {
    pub clock_in_at: UtcMs,
    pub clock_out_at: UtcMs,
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::local_time;

    fn record(clock_out_at: Option<UtcMs>, reason: Option<&str>) -> AttendanceRecord {
        AttendanceRecord {
            id: Id::from("att-1"),
            staff_id: Id::from("staff-1"),
            staff_name: String::from("An"),
            clock_in_at: local_time(7, 50),
            clock_out_at,
            way_in: WayIn::Login,
            way_out: None,
            reason: reason.map(str::to_owned),
        }
    }

    #[test]
    fn an_open_row_works_up_to_sixteen_hours_and_is_forgotten_after() {
        let sixteen_hours_later = local_time(7, 50).plus_minutes(16 * 60);
        assert_eq!(
            [
                record(None, None).status(sixteen_hours_later),
                record(None, None).status(UtcMs(sixteen_hours_later.0 + 1)),
            ],
            [AttendanceStatus::Working, AttendanceStatus::Forgotten]
        );
    }

    #[test]
    fn a_closed_row_is_left_until_a_reason_marks_it_corrected() {
        let now = local_time(20, 0);
        assert_eq!(
            [
                record(Some(local_time(12, 0)), None).status(now),
                record(Some(local_time(12, 0)), Some("Quên bấm")).status(now),
            ],
            [AttendanceStatus::Left, AttendanceStatus::Corrected]
        );
    }

    #[test]
    fn a_row_carries_the_calendar_day_of_the_clock_in_and_whole_minutes() {
        let clock_out_at = UtcMs(local_time(12, 0).0 + 59_999);
        let row =
            record(Some(clock_out_at), None).to_row(&LocalClock::default(), local_time(20, 0));
        assert_eq!(
            (row.day.to_string(), row.minutes),
            (String::from("2026-12-12"), Some(250))
        );
    }

    #[test]
    fn the_minutes_match_the_times_on_the_screen_whatever_the_seconds() {
        let with_seconds = |hour, seconds: i64| UtcMs(local_time(hour, 0).0 + seconds * 1_000);
        assert_eq!(
            [(32, 0), (0, 32), (50, 10), (10, 50)].map(|(seconds_in, seconds_out)| count_minutes(
                with_seconds(8, seconds_in),
                with_seconds(16, seconds_out)
            )),
            [480; 4]
        );
    }

    #[test]
    fn the_total_leaves_out_rows_without_a_leaving_time() {
        let clock = LocalClock::default();
        let now = local_time(20, 0);
        let rows = [
            record(Some(local_time(12, 0)), None),
            record(None, None),
            record(Some(local_time(8, 50)), None),
        ]
        .map(|record| record.to_row(&clock, now));
        assert_eq!(AttendanceList::new(rows.to_vec()).total_minutes, 310);
    }

    #[test]
    fn a_clock_in_on_the_counter_pc_has_its_own_code_and_label() {
        assert_eq!(
            (
                serde_json::to_value(WayIn::Counter).unwrap(),
                WayIn::Counter.label()
            ),
            (serde_json::json!("counter"), "Mục Phục vụ")
        );
    }

    #[test]
    fn minutes_read_as_hours_and_minutes_without_empty_parts() {
        assert_eq!(
            [0, 45, 540, 190].map(describe_minutes),
            ["0 phút", "45 phút", "9 giờ", "3 giờ 10 phút"]
        );
    }

    #[test]
    fn a_filter_writes_only_what_it_sets() {
        assert_eq!(AttendanceFilter::default().to_query(), "");
        assert_eq!(
            AttendanceFilter {
                from: Some(UtcMs(1_000)),
                to: Some(UtcMs(2_000)),
                staff_id: Some(Id::from("staff-1")),
            }
            .to_query(),
            "?from=1000&to=2000&staff_id=staff-1"
        );
    }
}
