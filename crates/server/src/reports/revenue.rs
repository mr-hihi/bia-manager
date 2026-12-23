use bia_core::catalog::Catalog;
use bia_core::clock::Period;
use bia_core::ids::Id;
use bia_core::report::RevenueReport;
use chrono::NaiveDate;
use rusqlite::{Connection, named_params};

use super::breakdown::{find_sales_by_category, find_sales_by_table_type, find_top_promotions};
use super::{find_day_rows, find_totals};
use crate::error::ApiResult;
use crate::store::get_id;
use crate::store::sales::bill_statuses;

pub fn find_revenue_report(
    conn: &Connection,
    catalog: &Catalog,
    period: Period,
) -> ApiResult<RevenueReport> {
    let (from, to) = period.bounds();
    let (previous_from, previous_to) = period.previous().bounds();
    Ok(RevenueReport {
        from,
        to,
        totals: find_totals(conn, from, to)?,
        previous: find_totals(conn, previous_from, previous_to)?,
        by_day: find_day_rows(conn, from, to)?,
        by_table_type: find_sales_by_table_type(conn, catalog, from, to)?,
        by_category: find_sales_by_category(conn, catalog, from, to)?,
        top_promotions: find_top_promotions(conn, catalog, from, to)?,
        zero_bill_ids: find_zero_bill_ids(conn, from, to)?,
    })
}

fn find_zero_bill_ids(conn: &Connection, from: NaiveDate, to: NaiveDate) -> ApiResult<Vec<Id>> {
    let ids = conn
        .prepare(
            "SELECT id FROM bills \
             WHERE status = :paid AND total = 0 AND business_day BETWEEN :from AND :to \
             ORDER BY paid_at, rowid",
        )?
        .query_map(
            named_params! {
                ":paid": bill_statuses::PAID,
                ":from": from.to_string(),
                ":to": to.to_string(),
            },
            |row| get_id(row, 0),
        )?
        .collect::<rusqlite::Result<Vec<Id>>>()?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use bia_core::clock::PeriodKind;
    use bia_core::money::Vnd;
    use bia_core::testkit::ids;

    use super::*;
    use crate::reports::test_support::{Ledger, Sale, date, on_day};

    fn period_of(kind: PeriodKind) -> Period {
        Period::containing(kind, date(0))
    }

    fn ledger_over_two_weeks() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)))
            .sell(
                Sale::new("sess-b", on_day(-2, 16, 0))
                    .on_table(ids::TEA_TABLE)
                    .by_transfer(),
            )
            .sell(Sale::new("sess-gone", on_day(-1, 17, 0)))
            .cancel("sess-gone")
            .sell(Sale::new("sess-last-week", on_day(-7, 15, 0)))
            .sell(Sale::new("sess-zero", on_day(-3, 15, 0)))
            .set_total("sess-zero", 0)
            .save();
        ledger
    }

    fn week_report() -> RevenueReport {
        let ledger = ledger_over_two_weeks();
        find_revenue_report(&ledger.conn, &ledger.catalog, period_of(PeriodKind::Week)).unwrap()
    }

    fn quarter_report() -> RevenueReport {
        let ledger = ledger_over_two_weeks();
        find_revenue_report(
            &ledger.conn,
            &ledger.catalog,
            period_of(PeriodKind::Quarter),
        )
        .unwrap()
    }

    #[test]
    fn the_week_runs_from_monday_to_sunday_around_today() {
        let report = week_report();
        assert_eq!((report.from, report.to), (date(-5), date(1)));
    }

    #[test]
    fn the_totals_add_the_paid_bills_of_the_week_and_leave_out_the_cancelled_one() {
        let ledger = ledger_over_two_weeks();
        let report = week_report();
        assert_eq!(
            (report.totals.bill_count, report.totals.received),
            (3, ledger.paid_total("sess-a") + ledger.paid_total("sess-b"))
        );
    }

    #[test]
    fn the_previous_totals_are_those_of_the_week_before() {
        let ledger = ledger_over_two_weeks();
        let report = week_report();
        assert_eq!(
            (report.previous.bill_count, report.previous.received),
            (1, ledger.paid_total("sess-last-week"))
        );
    }

    #[test]
    fn the_days_of_the_week_are_all_listed_and_add_up_to_the_totals() {
        let report = week_report();
        let day_money: Vnd = report.by_day.iter().map(|row| row.game + row.product).sum();
        assert_eq!((report.by_day.len(), day_money), (7, report.totals.gross));
    }

    #[test]
    fn the_money_by_table_type_adds_up_to_the_game_money() {
        let report = week_report();
        assert_eq!(
            report
                .by_table_type
                .iter()
                .map(|row| row.amount)
                .sum::<Vnd>(),
            report.totals.game
        );
    }

    #[test]
    fn the_table_types_are_named_and_counted_by_bill() {
        let report = week_report();
        assert_eq!(
            report
                .by_table_type
                .iter()
                .map(|row| (row.name.as_str(), row.qty))
                .collect::<Vec<_>>(),
            vec![("Bàn lỗ", 2), ("Bàn trà", 1)]
        );
    }

    #[test]
    fn the_categories_add_the_item_lines_of_the_paid_bills_only() {
        let report = week_report();
        assert_eq!(
            report
                .by_category
                .iter()
                .map(|row| (row.name.as_str(), row.qty, row.amount))
                .collect::<Vec<_>>(),
            vec![("Đồ uống", 6, 60_000)]
        );
    }

    #[test]
    fn the_zero_bills_are_listed_by_id() {
        let ledger = ledger_over_two_weeks();
        let report = week_report();
        let zero_bill = ledger
            .state
            .bills
            .values()
            .find(|bill| bill.session_id.as_str() == "sess-zero")
            .unwrap();
        assert_eq!(
            (report.totals.zero_bills, report.zero_bill_ids),
            (1, vec![zero_bill.id.clone()])
        );
    }

    #[test]
    fn a_quarter_with_a_month_of_thirty_one_days_lists_ninety_two_days() {
        let report = quarter_report();
        assert_eq!(
            (report.from, report.to, report.by_day.len()),
            (
                NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                92
            )
        );
    }

    #[test]
    fn a_quarter_takes_in_the_bills_of_the_weeks_before_it_too() {
        let report = quarter_report();
        assert_eq!(report.totals.bill_count, 4);
    }

    #[test]
    fn the_promotions_of_the_period_are_ranked_with_the_discount_they_gave() {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)).with_promotion(ids::STUDENT_PROMOTION))
            .save();
        let report =
            find_revenue_report(&ledger.conn, &ledger.catalog, period_of(PeriodKind::Month))
                .unwrap();
        assert_eq!(
            report
                .top_promotions
                .iter()
                .map(|row| (row.name.as_str(), row.qty, row.amount > 0))
                .collect::<Vec<_>>(),
            vec![("Học Sinh", 1, true)]
        );
    }
}
