use chrono::{Datelike, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};

use crate::ids::UtcMs;

pub(crate) const DATE_FORMAT: &str = "%d/%m/%Y";

const MS_PER_MINUTE: i64 = 60_000;
const MINUTES_PER_DAY: i64 = 1_440;
const MINUTES_PER_HOUR: i64 = 60;
const UNIX_EPOCH_DAYS_FROM_CE: i64 = 719_163;
const VIETNAM_OFFSET_MIN: i32 = 420;
const BUSINESS_DAY_START_MIN: u16 = 480;
const DAYS_PER_WEEK: i64 = 7;
const MONTHS_PER_YEAR: i64 = 12;
const MONTHS_PER_QUARTER: i64 = 3;
const MONTHS_PER_HALF: i64 = 6;
const HOURS_PER_HALF_DAY: i64 = 12;
const BEFORE_NOON_LABEL: &str = "SA";
const AFTER_NOON_LABEL: &str = "CH";

pub fn format_minute_of_day(minute_of_day: u16) -> String {
    let minute_of_day = i64::from(minute_of_day);
    format!(
        "{:02}:{:02}",
        minute_of_day / MINUTES_PER_HOUR,
        minute_of_day % MINUTES_PER_HOUR
    )
}

pub fn parse_minute_of_day(text: &str) -> Option<u16> {
    let (hours, minutes) = text.trim().split_once(':')?;
    let hours: i64 = hours.parse().ok()?;
    let minutes: i64 = minutes.parse().ok()?;
    let is_time_of_day = (0..24).contains(&hours) && (0..MINUTES_PER_HOUR).contains(&minutes);
    is_time_of_day
        .then(|| u16::try_from(hours * MINUTES_PER_HOUR + minutes).ok())
        .flatten()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalClock {
    pub offset_min: i32,
    pub day_start_min: u16,
}

impl Default for LocalClock {
    fn default() -> LocalClock {
        LocalClock {
            offset_min: VIETNAM_OFFSET_MIN,
            day_start_min: BUSINESS_DAY_START_MIN,
        }
    }
}

impl LocalClock {
    pub fn minute_of_day(&self, at: UtcMs) -> u16 {
        self.local_minutes(at).rem_euclid(MINUTES_PER_DAY) as u16
    }

    pub fn weekday(&self, at: UtcMs) -> u8 {
        self.local_date(at).weekday().num_days_from_monday() as u8
    }

    pub fn local_date(&self, at: UtcMs) -> NaiveDate {
        date_from_epoch_days(self.local_minutes(at).div_euclid(MINUTES_PER_DAY))
    }

    pub fn business_day(&self, at: UtcMs) -> NaiveDate {
        let minutes_since_day_start = self.local_minutes(at) - i64::from(self.day_start_min);
        date_from_epoch_days(minutes_since_day_start.div_euclid(MINUTES_PER_DAY))
    }

    pub fn day_bounds(&self, business_day: NaiveDate) -> (UtcMs, UtcMs) {
        let start = self.from_local(business_day, self.day_start_min);
        let end = UtcMs(start.0 + MINUTES_PER_DAY * MS_PER_MINUTE);
        (start, end)
    }

    pub fn calendar_day_start(&self, at: UtcMs) -> UtcMs {
        self.from_local(self.local_date(at), 0)
    }

    /// The same clock with days that run from midnight to midnight.
    pub fn with_calendar_days(self) -> LocalClock {
        LocalClock {
            day_start_min: 0,
            ..self
        }
    }

    pub fn local_hm(&self, at: UtcMs) -> String {
        format_minute_of_day(self.minute_of_day(at))
    }

    pub fn from_local(&self, date: NaiveDate, minute_of_day: u16) -> UtcMs {
        let epoch_days = i64::from(date.num_days_from_ce()) - UNIX_EPOCH_DAYS_FROM_CE;
        let local_minutes = epoch_days * MINUTES_PER_DAY + i64::from(minute_of_day);
        UtcMs((local_minutes - i64::from(self.offset_min)) * MS_PER_MINUTE)
    }

    pub fn describe_date_time(&self, at: UtcMs) -> String {
        format!(
            "{} {}",
            self.local_date(at).format(DATE_FORMAT),
            self.local_hm(at)
        )
    }

    pub fn format_date_time_input(&self, at: UtcMs) -> String {
        format!(
            "{}T{}",
            self.local_date(at).format("%Y-%m-%d"),
            self.local_hm(at)
        )
    }

    pub fn parse_date_time(&self, text: &str) -> Option<UtcMs> {
        let (date, time) = text.trim().split_once('T')?;
        let date = date.parse::<NaiveDate>().ok()?;
        let mut parts = time.split(':');
        let hour: u16 = parts.next()?.parse().ok()?;
        let minute: u16 = parts.next()?.parse().ok()?;
        (hour < 24 && minute < 60).then(|| self.from_local(date, hour * 60 + minute))
    }

    pub fn business_days_within(&self, from: UtcMs, to: UtcMs) -> Option<(NaiveDate, NaiveDate)> {
        (from < to).then(|| (self.business_day(from), self.business_day(UtcMs(to.0 - 1))))
    }

    pub fn build_day_range_inputs(&self, from: &str, to: &str) -> Option<(String, String)> {
        let first_day = from.trim().parse::<NaiveDate>().ok()?;
        let last_day = to.trim().parse::<NaiveDate>().ok()?;
        (first_day <= last_day).then(|| {
            (
                self.format_date_time_input(self.day_bounds(first_day).0),
                self.format_date_time_input(self.last_minute_of(last_day)),
            )
        })
    }

    pub fn last_minute_of(&self, business_day: NaiveDate) -> UtcMs {
        UtcMs(self.day_bounds(business_day).1.0 - MS_PER_MINUTE)
    }

    pub fn describe_business_day(&self, day: NaiveDate) -> (String, String) {
        (
            self.describe_on_twelve_hours(self.day_bounds(day).0),
            self.describe_on_twelve_hours(self.last_minute_of(day)),
        )
    }

    fn describe_on_twelve_hours(&self, at: UtcMs) -> String {
        let minute_of_day = i64::from(self.minute_of_day(at));
        let (hour, minute) = (
            minute_of_day / MINUTES_PER_HOUR,
            minute_of_day % MINUTES_PER_HOUR,
        );
        let half = if hour < HOURS_PER_HALF_DAY {
            BEFORE_NOON_LABEL
        } else {
            AFTER_NOON_LABEL
        };
        let shown_hour = match hour % HOURS_PER_HALF_DAY {
            0 => HOURS_PER_HALF_DAY,
            hour => hour,
        };
        format!(
            "{} {shown_hour}:{minute:02}:00 {half}",
            self.local_date(at).format(DATE_FORMAT)
        )
    }

    pub fn period_bounds(&self, kind: PeriodKind, at: UtcMs) -> (UtcMs, UtcMs) {
        let (first_day, last_day) = Period::containing(kind, self.business_day(at)).bounds();
        (self.day_bounds(first_day).0, self.day_bounds(last_day).1)
    }

    fn local_minutes(&self, at: UtcMs) -> i64 {
        at.0.div_euclid(MS_PER_MINUTE) + i64::from(self.offset_min)
    }
}

fn date_from_epoch_days(epoch_days: i64) -> NaiveDate {
    i32::try_from(epoch_days + UNIX_EPOCH_DAYS_FROM_CE)
        .ok()
        .and_then(NaiveDate::from_num_days_from_ce_opt)
        .unwrap_or(if epoch_days < 0 {
            NaiveDate::MIN
        } else {
            NaiveDate::MAX
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeriodKind {
    Day,
    Week,
    Month,
    Quarter,
    Half,
    Year,
}

impl PeriodKind {
    pub fn name(self) -> &'static str {
        match self {
            PeriodKind::Day => "day",
            PeriodKind::Week => "week",
            PeriodKind::Month => "month",
            PeriodKind::Quarter => "quarter",
            PeriodKind::Half => "half",
            PeriodKind::Year => "year",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Day(NaiveDate),
    Week(NaiveDate),
    Month(i32, u32),
    Quarter(i32, u32),
    Half(i32, u32),
    Year(i32),
}

impl Period {
    pub fn containing(kind: PeriodKind, date: NaiveDate) -> Period {
        let year = date.year();
        let month = date.month();
        match kind {
            PeriodKind::Day => Period::Day(date),
            PeriodKind::Week => {
                Period::Week(date - TimeDelta::days(date.weekday().num_days_from_monday().into()))
            }
            PeriodKind::Month => Period::Month(year, month),
            PeriodKind::Quarter => Period::Quarter(year, (month - 1) / 3 + 1),
            PeriodKind::Half => Period::Half(year, (month - 1) / 6 + 1),
            PeriodKind::Year => Period::Year(year),
        }
    }

    pub fn kind(&self) -> PeriodKind {
        match self {
            Period::Day(_) => PeriodKind::Day,
            Period::Week(_) => PeriodKind::Week,
            Period::Month(..) => PeriodKind::Month,
            Period::Quarter(..) => PeriodKind::Quarter,
            Period::Half(..) => PeriodKind::Half,
            Period::Year(_) => PeriodKind::Year,
        }
    }

    pub fn shift(&self, n: i32) -> Period {
        let steps = i64::from(n);
        match *self {
            Period::Day(date) => Period::Day(date + TimeDelta::days(steps)),
            Period::Week(monday) => Period::Week(monday + TimeDelta::days(steps * DAYS_PER_WEEK)),
            Period::Month(year, month) => {
                let (year, month) = split_numbered(year, month, MONTHS_PER_YEAR, steps);
                Period::Month(year, month)
            }
            Period::Quarter(year, quarter) => {
                let (year, quarter) =
                    split_numbered(year, quarter, MONTHS_PER_YEAR / MONTHS_PER_QUARTER, steps);
                Period::Quarter(year, quarter)
            }
            Period::Half(year, half) => {
                let (year, half) =
                    split_numbered(year, half, MONTHS_PER_YEAR / MONTHS_PER_HALF, steps);
                Period::Half(year, half)
            }
            Period::Year(year) => Period::Year(year.saturating_add(n)),
        }
    }

    pub fn previous(&self) -> Period {
        self.shift(-1)
    }

    pub fn bounds(&self) -> (NaiveDate, NaiveDate) {
        match *self {
            Period::Day(date) => (date, date),
            Period::Week(monday) => (monday, monday + TimeDelta::days(DAYS_PER_WEEK - 1)),
            Period::Month(year, month) => {
                month_span_bounds(year, numbered_month_index(month, 1), 1)
            }
            Period::Quarter(year, quarter) => month_span_bounds(
                year,
                numbered_month_index(quarter, MONTHS_PER_QUARTER),
                MONTHS_PER_QUARTER,
            ),
            Period::Half(year, half) => month_span_bounds(
                year,
                numbered_month_index(half, MONTHS_PER_HALF),
                MONTHS_PER_HALF,
            ),
            Period::Year(year) => month_span_bounds(year, 0, MONTHS_PER_YEAR),
        }
    }
}

fn split_numbered(year: i32, number: u32, per_year: i64, steps: i64) -> (i32, u32) {
    let index = i64::from(year) * per_year + i64::from(number) - 1 + steps;
    let shifted_year = i32::try_from(index.div_euclid(per_year)).unwrap_or(if index < 0 {
        i32::MIN
    } else {
        i32::MAX
    });
    (shifted_year, index.rem_euclid(per_year) as u32 + 1)
}

fn numbered_month_index(number: u32, months_per_number: i64) -> i64 {
    (i64::from(number) - 1) * months_per_number
}

fn month_span_bounds(
    year: i32,
    first_month_index: i64,
    month_count: i64,
) -> (NaiveDate, NaiveDate) {
    let first_index = i64::from(year) * MONTHS_PER_YEAR + first_month_index;
    let first_day = month_first_day(first_index);
    let last_day = month_first_day(first_index + month_count) - TimeDelta::days(1);
    (first_day, last_day)
}

fn month_first_day(month_index: i64) -> NaiveDate {
    let year = i32::try_from(month_index.div_euclid(MONTHS_PER_YEAR)).ok();
    let month = month_index.rem_euclid(MONTHS_PER_YEAR) as u32 + 1;
    year.and_then(|year| NaiveDate::from_ymd_opt(year, month, 1))
        .unwrap_or(if month_index < 0 {
            NaiveDate::MIN
        } else {
            NaiveDate::MAX
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn vietnam_time(day: NaiveDate, hour: u16, minute: u16, second: i64) -> UtcMs {
        let at = LocalClock::default().from_local(day, hour * 60 + minute);
        UtcMs(at.0 + second * 1_000)
    }

    fn period_json(period: Period) -> String {
        serde_json::to_string(&period).unwrap()
    }

    fn period_kind_from_query(value: &str) -> PeriodKind {
        serde_json::from_str(&format!("\"{value}\"")).unwrap()
    }

    #[test]
    fn a_span_of_time_covers_the_business_days_it_touches() {
        let clock = LocalClock::default();
        let day = date(2026, 12, 12);
        let eight = vietnam_time(day, 8, 0, 0);
        let next_eight = vietnam_time(date(2026, 12, 13), 8, 0, 0);
        let after_next_eight = vietnam_time(date(2026, 12, 13), 8, 1, 0);
        assert_eq!(
            [
                clock.business_days_within(eight, next_eight),
                clock.business_days_within(eight, after_next_eight),
                clock.business_days_within(next_eight, eight),
                clock.business_days_within(eight, eight),
            ],
            [
                Some((day, day)),
                Some((day, date(2026, 12, 13))),
                None,
                None
            ]
        );
    }

    #[test]
    fn two_business_days_become_the_first_and_last_minute_of_a_date_time_range() {
        assert_eq!(
            LocalClock::default().build_day_range_inputs("2026-12-01", " 2026-12-07 "),
            Some((
                String::from("2026-12-01T08:00"),
                String::from("2026-12-08T07:59")
            ))
        );
    }

    fn describe_day_starting_at(day_start_min: u16) -> (String, String) {
        LocalClock {
            day_start_min,
            ..LocalClock::default()
        }
        .describe_business_day(date(2026, 3, 1))
    }

    #[test]
    fn a_business_day_reads_as_its_first_and_last_minute_on_a_12_hour_clock() {
        assert_eq!(
            [480, 0, 720, 780, 750].map(describe_day_starting_at),
            [
                ("01/03/2026 8:00:00 SA", "02/03/2026 7:59:00 SA"),
                ("01/03/2026 12:00:00 SA", "01/03/2026 11:59:00 CH"),
                ("01/03/2026 12:00:00 CH", "02/03/2026 11:59:00 SA"),
                ("01/03/2026 1:00:00 CH", "02/03/2026 12:59:00 CH"),
                ("01/03/2026 12:30:00 CH", "02/03/2026 12:29:00 CH"),
            ]
            .map(|(start, end)| (start.to_owned(), end.to_owned()))
        );
    }

    #[test]
    fn a_day_range_that_is_unreadable_or_backwards_gives_no_inputs() {
        let clock = LocalClock::default();
        assert_eq!(
            [
                clock.build_day_range_inputs("2026-12-07", "2026-12-01"),
                clock.build_day_range_inputs("tomorrow", "2026-12-01"),
                clock.build_day_range_inputs("2026-12-01", ""),
            ],
            [None, None, None]
        );
    }

    #[test]
    fn default_clock_is_vietnam_time_with_an_8am_business_day() {
        assert_eq!(
            LocalClock::default(),
            LocalClock {
                offset_min: 420,
                day_start_min: 480
            }
        );
    }

    #[test]
    fn from_local_converts_vietnam_wall_time_to_utc() {
        assert_eq!(
            LocalClock::default().from_local(date(1970, 1, 1), 420),
            UtcMs(0)
        );
        assert_eq!(
            vietnam_time(date(2026, 12, 12), 7, 0, 0),
            UtcMs(1_797_033_600_000)
        );
    }

    #[test]
    fn minute_of_day_counts_whole_minutes_since_local_midnight() {
        let clock = LocalClock::default();
        assert_eq!(
            clock.minute_of_day(vietnam_time(date(2026, 12, 12), 11, 53, 34)),
            713
        );
        assert_eq!(
            clock.minute_of_day(vietnam_time(date(2026, 12, 12), 0, 0, 0)),
            0
        );
        assert_eq!(
            clock.minute_of_day(vietnam_time(date(2026, 12, 12), 23, 59, 59)),
            1_439
        );
    }

    #[test]
    fn weekday_counts_from_monday() {
        let clock = LocalClock::default();
        assert_eq!(clock.weekday(vietnam_time(date(2026, 12, 14), 10, 0, 0)), 0);
        assert_eq!(
            clock.weekday(vietnam_time(date(2026, 12, 13), 23, 59, 0)),
            6
        );
    }

    #[test]
    fn local_date_switches_at_local_midnight_not_utc_midnight() {
        let clock = LocalClock::default();
        assert_eq!(
            clock.local_date(vietnam_time(date(2026, 12, 12), 0, 30, 0)),
            date(2026, 12, 12)
        );
        assert_eq!(
            clock.local_date(vietnam_time(date(2026, 12, 11), 23, 59, 0)),
            date(2026, 12, 11)
        );
    }

    #[test]
    fn business_day_runs_from_8am_to_8am() {
        let clock = LocalClock::default();
        assert_eq!(
            clock.business_day(vietnam_time(date(2026, 12, 12), 7, 59, 0)),
            date(2026, 12, 11)
        );
        assert_eq!(
            clock.business_day(vietnam_time(date(2026, 12, 12), 8, 0, 0)),
            date(2026, 12, 12)
        );
    }

    #[test]
    fn day_bounds_span_8am_to_8am_next_day() {
        assert_eq!(
            LocalClock::default().day_bounds(date(2026, 12, 11)),
            (
                vietnam_time(date(2026, 12, 11), 8, 0, 0),
                vietnam_time(date(2026, 12, 12), 8, 0, 0)
            )
        );
    }

    #[test]
    fn local_hm_formats_hours_and_minutes() {
        let clock = LocalClock::default();
        assert_eq!(
            clock.local_hm(vietnam_time(date(2026, 12, 12), 11, 53, 34)),
            "11:53"
        );
        assert_eq!(
            clock.local_hm(vietnam_time(date(2026, 12, 12), 0, 5, 0)),
            "00:05"
        );
    }

    #[test]
    fn a_minute_of_day_reads_and_writes_as_hours_and_minutes() {
        assert_eq!(
            [0, 5, 605, 1439].map(format_minute_of_day),
            ["00:00", "00:05", "10:05", "23:59"]
        );
        assert_eq!(
            ["00:00", "10:05", " 23:59 "].map(parse_minute_of_day),
            [Some(0), Some(605), Some(1439)]
        );
    }

    #[test]
    fn text_that_is_not_a_time_of_day_is_no_minute_of_day() {
        assert_eq!(
            ["", "10", "24:00", "10:60", "ab:cd", "10:5x", "-1:30"].map(parse_minute_of_day),
            [None; 7]
        );
    }

    #[test]
    fn describe_date_time_writes_day_month_year_and_hours_minutes() {
        assert_eq!(
            LocalClock::default().describe_date_time(vietnam_time(date(2026, 12, 2), 14, 5, 59)),
            "02/12/2026 14:05"
        );
    }

    #[test]
    fn parse_date_time_reads_a_date_time_input_value_in_local_time() {
        let clock = LocalClock::default();
        assert_eq!(
            [
                clock.parse_date_time("2026-12-12T14:05"),
                clock.parse_date_time(" 2026-12-12T14:05:30 "),
                clock.parse_date_time("2026-12-12T24:00"),
                clock.parse_date_time("2026-12-12T14:60"),
                clock.parse_date_time("2026-12-12"),
                clock.parse_date_time("2026-13-12T10:00"),
                clock.parse_date_time(""),
            ],
            [
                Some(vietnam_time(date(2026, 12, 12), 14, 5, 0)),
                Some(vietnam_time(date(2026, 12, 12), 14, 5, 0)),
                None,
                None,
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn format_date_time_input_writes_the_value_parse_date_time_reads_back() {
        let clock = LocalClock::default();
        let at = vietnam_time(date(2026, 12, 2), 14, 5, 59);
        assert_eq!(
            (
                clock.format_date_time_input(at),
                clock.parse_date_time(&clock.format_date_time_input(at))
            ),
            (
                String::from("2026-12-02T14:05"),
                Some(vietnam_time(date(2026, 12, 2), 14, 5, 0))
            )
        );
    }

    #[test]
    fn period_bounds_cover_the_business_days_of_the_period_holding_the_instant() {
        let clock = LocalClock::default();
        let before_eight = vietnam_time(date(2026, 12, 12), 3, 0, 0);
        assert_eq!(
            [PeriodKind::Day, PeriodKind::Month, PeriodKind::Quarter]
                .map(|kind| clock.period_bounds(kind, before_eight)),
            [
                (
                    vietnam_time(date(2026, 12, 11), 8, 0, 0),
                    vietnam_time(date(2026, 12, 12), 8, 0, 0)
                ),
                (
                    vietnam_time(date(2026, 12, 1), 8, 0, 0),
                    vietnam_time(date(2027, 1, 1), 8, 0, 0)
                ),
                (
                    vietnam_time(date(2026, 10, 1), 8, 0, 0),
                    vietnam_time(date(2027, 1, 1), 8, 0, 0)
                ),
            ]
        );
    }

    #[test]
    fn clock_with_another_offset_and_day_start_moves_both() {
        let clock = LocalClock {
            offset_min: 0,
            day_start_min: 0,
        };
        assert_eq!(clock.minute_of_day(UtcMs(0)), 0);
        assert_eq!(clock.business_day(UtcMs(-1)), date(1969, 12, 31));
    }

    #[test]
    fn local_date_saturates_for_out_of_range_instants() {
        let clock = LocalClock::default();
        assert_eq!(clock.local_date(UtcMs(i64::MAX / 2)), NaiveDate::MAX);
        assert_eq!(clock.local_date(UtcMs(i64::MIN / 2)), NaiveDate::MIN);
    }

    #[test]
    fn containing_week_starts_on_monday() {
        assert_eq!(
            Period::containing(PeriodKind::Week, date(2026, 12, 16)).bounds(),
            (date(2026, 12, 14), date(2026, 12, 20))
        );
        assert_eq!(
            Period::containing(PeriodKind::Week, date(2026, 12, 20)),
            Period::Week(date(2026, 12, 14))
        );
    }

    #[test]
    fn containing_picks_the_period_of_each_kind() {
        let day = date(2026, 8, 5);
        assert_eq!(Period::containing(PeriodKind::Day, day), Period::Day(day));
        assert_eq!(
            Period::containing(PeriodKind::Month, day),
            Period::Month(2026, 8)
        );
        assert_eq!(
            Period::containing(PeriodKind::Quarter, day),
            Period::Quarter(2026, 3)
        );
        assert_eq!(
            Period::containing(PeriodKind::Half, day),
            Period::Half(2026, 2)
        );
        assert_eq!(
            Period::containing(PeriodKind::Year, day),
            Period::Year(2026)
        );
    }

    #[test]
    fn kind_names_the_variant() {
        assert_eq!(Period::Day(date(2026, 1, 1)).kind(), PeriodKind::Day);
        assert_eq!(Period::Week(date(2026, 1, 5)).kind(), PeriodKind::Week);
        assert_eq!(Period::Month(2026, 1).kind(), PeriodKind::Month);
        assert_eq!(Period::Quarter(2026, 1).kind(), PeriodKind::Quarter);
        assert_eq!(Period::Half(2026, 1).kind(), PeriodKind::Half);
        assert_eq!(Period::Year(2026).kind(), PeriodKind::Year);
    }

    #[test]
    fn shift_crosses_year_boundaries() {
        assert_eq!(Period::Month(2026, 1).shift(-1), Period::Month(2025, 12));
        assert_eq!(Period::Month(2026, 11).shift(14), Period::Month(2028, 1));
        assert_eq!(Period::Quarter(2026, 4).shift(1), Period::Quarter(2027, 1));
        assert_eq!(Period::Half(2026, 1).shift(-3), Period::Half(2024, 2));
        assert_eq!(Period::Year(2026).shift(-2), Period::Year(2024));
    }

    #[test]
    fn shift_moves_days_and_weeks() {
        assert_eq!(
            Period::Day(date(2026, 12, 31)).shift(1),
            Period::Day(date(2027, 1, 1))
        );
        assert_eq!(
            Period::Week(date(2026, 12, 28)).shift(1),
            Period::Week(date(2027, 1, 4))
        );
    }

    #[test]
    fn previous_steps_back_one_period() {
        assert_eq!(
            Period::Quarter(2026, 1).previous(),
            Period::Quarter(2025, 4)
        );
        assert_eq!(
            Period::Week(date(2026, 12, 14)).previous(),
            Period::Week(date(2026, 12, 7))
        );
    }

    #[test]
    fn bounds_include_both_ends() {
        assert_eq!(
            Period::Day(date(2026, 12, 12)).bounds(),
            (date(2026, 12, 12), date(2026, 12, 12))
        );
        assert_eq!(
            Period::Half(2026, 2).bounds(),
            (date(2026, 7, 1), date(2026, 12, 31))
        );
        assert_eq!(
            Period::Half(2026, 1).bounds(),
            (date(2026, 1, 1), date(2026, 6, 30))
        );
        assert_eq!(
            Period::Year(2026).bounds(),
            (date(2026, 1, 1), date(2026, 12, 31))
        );
        assert_eq!(
            Period::Quarter(2026, 4).bounds(),
            (date(2026, 10, 1), date(2026, 12, 31))
        );
    }

    #[test]
    fn bounds_follow_leap_years() {
        assert_eq!(
            Period::Quarter(2028, 1).bounds(),
            (date(2028, 1, 1), date(2028, 3, 31))
        );
        assert_eq!(
            Period::Month(2028, 2).bounds(),
            (date(2028, 2, 1), date(2028, 2, 29))
        );
        assert_eq!(
            Period::Month(2026, 2).bounds(),
            (date(2026, 2, 1), date(2026, 2, 28))
        );
    }

    #[test]
    fn bounds_of_an_out_of_range_number_roll_into_the_next_year() {
        assert_eq!(
            Period::Month(2026, 13).bounds(),
            (date(2027, 1, 1), date(2027, 1, 31))
        );
    }

    #[test]
    fn period_kind_reads_snake_case_query_values() {
        assert_eq!(period_kind_from_query("quarter"), PeriodKind::Quarter);
        assert_eq!(period_kind_from_query("week"), PeriodKind::Week);
    }

    #[test]
    fn every_period_kind_name_reads_back_as_the_same_kind() {
        let kinds = [
            PeriodKind::Day,
            PeriodKind::Week,
            PeriodKind::Month,
            PeriodKind::Quarter,
            PeriodKind::Half,
            PeriodKind::Year,
        ];
        assert_eq!(kinds.map(|kind| period_kind_from_query(kind.name())), kinds);
    }

    #[test]
    fn period_serializes_with_a_snake_case_tag() {
        assert_eq!(
            period_json(Period::Month(2026, 12)),
            "{\"month\":[2026,12]}"
        );
        assert_eq!(
            period_json(Period::Week(date(2026, 12, 14))),
            "{\"week\":\"2026-12-14\"}"
        );
    }

    #[test]
    fn a_calendar_day_starts_at_midnight_whatever_the_business_day_does() {
        let clock = LocalClock::default();
        let early = clock.from_local(date(2026, 12, 12), 90);
        let midnight = clock.from_local(date(2026, 12, 12), 0);
        assert_eq!(clock.calendar_day_start(early), midnight);
        assert_eq!(
            clock
                .with_calendar_days()
                .period_bounds(PeriodKind::Day, early)
                .0,
            midnight
        );
    }
}
