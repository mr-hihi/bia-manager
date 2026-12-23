use bia_core::clock::{LocalClock, Period};
use bia_core::tax::profile::TaxProfile;
use bia_core::tax::summary::{TaxLedger, TaxSummary, summarize_period};
use chrono::{Datelike, NaiveDate};
use rusqlite::Connection;

use crate::error::{ApiError, ApiResult};
use crate::store::tax::{count_cancelled_bills, find_tax_days};

pub fn summarize(
    conn: &Connection,
    clock: &LocalClock,
    profile: &TaxProfile,
    period: Period,
) -> ApiResult<TaxSummary> {
    let (first_day, last_day) = period.bounds();
    let year_start = NaiveDate::from_ymd_opt(first_day.year(), 1, 1)
        .ok_or_else(|| ApiError::invalid_input("Kỳ thuế không hợp lệ"))?;
    let ledger = TaxLedger {
        days: find_tax_days(conn, clock, year_start, last_day)?,
        cancelled_count: count_cancelled_bills(conn, clock, first_day, last_day)?,
    };
    Ok(summarize_period(profile, period, ledger))
}

#[cfg(test)]
mod tests {
    use bia_core::clock::PeriodKind;
    use bia_core::tax::profile::Branch;

    use super::*;
    use crate::reports::test_support::{Ledger, Sale, date, on_day};

    fn december_summary(ledger: &Ledger) -> TaxSummary {
        summarize(
            &ledger.conn,
            &LocalClock::default(),
            &TaxProfile::default(),
            Period::containing(PeriodKind::Month, date(0)),
        )
        .unwrap()
    }

    #[test]
    fn a_period_lists_its_days_by_calendar_date_and_counts_its_cancelled_bills() {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-late", on_day(0, 23, 30)))
            .sell(Sale::new("sess-after-midnight", on_day(1, 0, 30)))
            .sell(Sale::new("sess-gone", on_day(0, 12, 0)))
            .cancel("sess-gone")
            .save();
        let summary = december_summary(&ledger);
        assert_eq!(
            (
                summary.days.iter().map(|day| day.date).collect::<Vec<_>>(),
                summary.cancelled_count,
                summary.branch,
                summary.total,
            ),
            (
                vec![date(0), date(1)],
                1,
                Branch::UpTo1B,
                ledger.paid_total("sess-late") + ledger.paid_total("sess-after-midnight"),
            )
        );
    }

    #[test]
    fn a_bill_paid_before_the_period_counts_in_the_year_to_date_only() {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-earlier", on_day(-40, 12, 0)))
            .sell(Sale::new("sess-now", on_day(0, 12, 0)))
            .save();
        let summary = december_summary(&ledger);
        assert_eq!(
            (summary.days.len(), summary.total, summary.ytd_total),
            (
                1,
                ledger.paid_total("sess-now"),
                ledger.paid_total("sess-earlier") + ledger.paid_total("sess-now"),
            )
        );
    }
}
