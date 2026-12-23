use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::clock::Period;
use crate::ids::{Id, UtcMs};
use crate::money::{Vnd, round_half_up_1000};

pub const MAX_HOURLY_RATE: Vnd = 10_000_000;
pub const MAX_ADJUSTMENT_NOTE_CHARS: usize = 300;
const MINUTES_PER_HOUR: i64 = 60;
const YEAR_DIGITS: usize = 4;
const MONTH_DIGITS: usize = 2;

/// A calendar month, written `YYYY-MM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PayMonth {
    first_day: NaiveDate,
}

impl PayMonth {
    pub fn containing(day: NaiveDate) -> PayMonth {
        PayMonth {
            first_day: Period::Month(day.year(), day.month()).bounds().0,
        }
    }

    pub fn first_day(self) -> NaiveDate {
        self.first_day
    }

    pub fn last_day(self) -> NaiveDate {
        self.period().bounds().1
    }

    pub fn previous(self) -> PayMonth {
        PayMonth {
            first_day: self.period().previous().bounds().0,
        }
    }

    pub fn is_finished(self, today: NaiveDate) -> bool {
        self.last_day() < today
    }

    pub fn label(self) -> String {
        self.first_day.format("tháng %m/%Y").to_string()
    }

    pub fn file_name(self) -> String {
        format!("bang-luong-{self}.xlsx")
    }

    fn period(self) -> Period {
        Period::Month(self.first_day.year(), self.first_day.month())
    }
}

impl fmt::Display for PayMonth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.first_day.format("%Y-%m"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPayMonth;

impl FromStr for PayMonth {
    type Err = InvalidPayMonth;

    fn from_str(text: &str) -> Result<PayMonth, InvalidPayMonth> {
        let (year, month) = text.split_once('-').ok_or(InvalidPayMonth)?;
        let has_digits = |part: &str, count: usize| {
            part.len() == count && part.bytes().all(|byte| byte.is_ascii_digit())
        };
        if !has_digits(year, YEAR_DIGITS) || !has_digits(month, MONTH_DIGITS) {
            return Err(InvalidPayMonth);
        }
        let year = year.parse().map_err(|_| InvalidPayMonth)?;
        let month = month.parse().map_err(|_| InvalidPayMonth)?;
        NaiveDate::from_ymd_opt(year, month, 1)
            .map(|first_day| PayMonth { first_day })
            .ok_or(InvalidPayMonth)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourlyRate {
    pub staff_id: Id,
    pub staff_name: String,
    pub per_hour: Vnd,
    pub from_day: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateChange {
    pub staff_id: Id,
    pub per_hour: Vnd,
    pub from_day: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjustmentChange {
    pub staff_id: Id,
    pub month: String,
    pub amount: Vnd,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayrollMonthChoice {
    pub month: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayrollLine {
    pub staff_id: Id,
    pub staff_name: String,
    pub minutes: i64,
    pub pay: Vnd,
    pub adjustment: Vnd,
    pub adjustment_note: String,
    pub total: Vnd,
    pub has_rate: bool,
    pub unresolved_count: u64,
}

impl PayrollLine {
    pub fn warnings(&self) -> Vec<String> {
        let rate = (!self.has_rate).then(|| {
            String::from(if self.pay > 0 {
                "Có ngày chưa có đơn giá"
            } else {
                "Chưa có đơn giá"
            })
        });
        let unresolved = (self.unresolved_count > 0)
            .then(|| format!("{} dòng chưa có giờ về", self.unresolved_count));
        rate.into_iter().chain(unresolved).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayrollSheet {
    pub month: String,
    pub closed: bool,
    pub closed_at: Option<UtcMs>,
    pub rows: Vec<PayrollLine>,
}

impl PayrollSheet {
    pub fn total_adjustment(&self) -> Vnd {
        self.rows
            .iter()
            .fold(0, |sum: Vnd, line| sum.saturating_add(line.adjustment))
    }

    pub fn total(&self) -> Vnd {
        self.rows
            .iter()
            .fold(0, |sum: Vnd, line| sum.saturating_add(line.total))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkedRow {
    pub day: NaiveDate,
    pub minutes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Adjustment {
    pub amount: Vnd,
    pub note: String,
}

pub struct StaffMonth<'a> {
    pub staff_id: &'a Id,
    pub staff_name: &'a str,
    pub worked: &'a [WorkedRow],
    pub rates: &'a [HourlyRate],
    pub adjustment: Adjustment,
}

fn find_rate(rates: &[HourlyRate], day: NaiveDate) -> Option<Vnd> {
    rates
        .iter()
        .filter(|rate| rate.from_day <= day)
        .max_by_key(|rate| rate.from_day)
        .map(|rate| rate.per_hour)
}

/// Adds up the month before rounding, so many short shifts lose nothing to rounding.
pub fn compute_line(month: StaffMonth) -> PayrollLine {
    let mut minutes = 0;
    let mut dong_minutes = 0;
    let mut has_rate = !month.rates.is_empty();
    let mut unresolved_count = 0;
    for row in month.worked {
        let Some(row_minutes) = row.minutes else {
            unresolved_count += 1;
            continue;
        };
        minutes += row_minutes;
        match find_rate(month.rates, row.day) {
            Some(per_hour) => dong_minutes += row_minutes * per_hour,
            None => has_rate = false,
        }
    }
    let pay = round_half_up_1000(dong_minutes / MINUTES_PER_HOUR);
    PayrollLine {
        staff_id: month.staff_id.clone(),
        staff_name: month.staff_name.to_owned(),
        minutes,
        pay,
        adjustment: month.adjustment.amount,
        total: pay.saturating_add(month.adjustment.amount),
        adjustment_note: month.adjustment.note,
        has_rate,
        unresolved_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
    }

    fn rate(per_hour: Vnd, from_day: NaiveDate) -> HourlyRate {
        HourlyRate {
            staff_id: Id::from("staff-1"),
            staff_name: String::from("An"),
            per_hour,
            from_day,
        }
    }

    fn line_of(worked: &[(u32, Option<i64>)], rates: &[HourlyRate], amount: Vnd) -> PayrollLine {
        let worked: Vec<WorkedRow> = worked
            .iter()
            .map(|(day_of_month, minutes)| WorkedRow {
                day: day(*day_of_month),
                minutes: *minutes,
            })
            .collect();
        compute_line(StaffMonth {
            staff_id: &Id::from("staff-1"),
            staff_name: "An",
            worked: &worked,
            rates,
            adjustment: Adjustment {
                amount,
                note: String::new(),
            },
        })
    }

    #[test]
    fn a_month_reads_and_writes_year_dash_month_only() {
        assert_eq!(
            "2026-11".parse::<PayMonth>().map(|month| month.to_string()),
            Ok(String::from("2026-11"))
        );
        for text in [
            "",
            "2026",
            "2026-13",
            "2026-1",
            "26-11",
            "2026-11-01",
            "+026-11",
        ] {
            assert_eq!(text.parse::<PayMonth>(), Err(InvalidPayMonth), "{text}");
        }
    }

    #[test]
    fn a_month_is_finished_from_the_first_day_of_the_next_one() {
        let month = PayMonth::containing(day(15));
        assert_eq!(
            [
                month.is_finished(day(30)),
                month.is_finished(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
            ],
            [false, true]
        );
        assert_eq!(month.previous().to_string(), "2026-10");
    }

    #[test]
    fn pay_is_rounded_once_for_the_month_to_the_nearest_thousand() {
        let rates = [rate(25_000, day(1))];
        assert_eq!(
            [
                line_of(&[(10, Some(190))], &rates, 0).pay,
                line_of(&[(10, Some(455))], &rates, 0).pay,
                line_of(&[(10, Some(95)), (11, Some(95))], &rates, 0).pay,
            ],
            [79_000, 190_000, 79_000]
        );
    }

    #[test]
    fn each_day_is_paid_at_the_rate_in_force_that_day() {
        let rates = [rate(30_000, day(20)), rate(25_000, day(1))];
        let line = line_of(&[(19, Some(480)), (20, Some(480))], &rates, 0);
        assert_eq!((line.minutes, line.pay), (960, 440_000));
    }

    #[test]
    fn work_before_the_first_rate_is_unpaid_and_flagged() {
        let line = line_of(
            &[(5, Some(480)), (10, Some(480))],
            &[rate(25_000, day(10))],
            0,
        );
        assert_eq!((line.pay, line.has_rate), (200_000, false));
    }

    #[test]
    fn a_row_without_a_leaving_time_is_counted_as_unresolved_and_unpaid() {
        let line = line_of(&[(5, Some(60)), (6, None)], &[rate(25_000, day(1))], 0);
        assert_eq!(
            (line.minutes, line.pay, line.unresolved_count),
            (60, 25_000, 1)
        );
    }

    #[test]
    fn a_line_warns_about_missing_rates_and_rows_to_fix() {
        assert_eq!(
            [
                line_of(&[(5, Some(480))], &[rate(25_000, day(1))], 0).warnings(),
                line_of(&[(5, Some(480)), (6, None)], &[], 0).warnings(),
                line_of(
                    &[(5, Some(480)), (10, Some(480))],
                    &[rate(25_000, day(10))],
                    0
                )
                .warnings(),
            ],
            [
                Vec::new(),
                vec![
                    String::from("Chưa có đơn giá"),
                    String::from("1 dòng chưa có giờ về")
                ],
                vec![String::from("Có ngày chưa có đơn giá")],
            ]
        );
    }

    #[test]
    fn a_deduction_lowers_the_total_and_leaves_the_pay() {
        let line = line_of(&[(5, Some(480))], &[rate(25_000, day(1))], -50_000);
        assert_eq!((line.pay, line.total), (200_000, 150_000));
    }
}
