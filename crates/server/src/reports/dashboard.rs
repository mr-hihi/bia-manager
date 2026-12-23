use std::collections::BTreeSet;

use bia_core::bill::compute_bill;
use bia_core::catalog::Catalog;
use bia_core::clock::{Period, PeriodKind};
use bia_core::ids::UtcMs;
use bia_core::money::Vnd;
use bia_core::report::{Dashboard, ReturnFilter};
use bia_core::state::{SalesState, SessionStatus};
use rusqlite::Connection;

use super::breakdown::{find_sales_by_category, find_top_products, find_top_promotions};
use super::returns::find_return_report;
use super::{find_day_rows, find_totals};
use crate::error::ApiResult;
use crate::store::sales::find_recent_paid_bills;

const RECENT_BILL_COUNT: u32 = 10;
const TOP_LIST_LENGTH: usize = 5;
const CHART_DAYS: i32 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenSessions {
    pub unsettled_total: Vnd,
    pub playing_tables: i64,
}

pub fn summarize_open_sessions(sales: &SalesState, catalog: &Catalog, now: UtcMs) -> OpenSessions {
    let open: Vec<_> = sales
        .sessions
        .values()
        .filter(|session| session.status != SessionStatus::Paid)
        .collect();
    let unsettled_total = open
        .iter()
        .map(|session| compute_bill(&session.bill_input(catalog, now)).total)
        .sum();
    let playing_tables = open
        .iter()
        .filter(|session| {
            matches!(
                session.status,
                SessionStatus::Running | SessionStatus::Paused
            )
        })
        .map(|session| &session.table_id)
        .collect::<BTreeSet<_>>()
        .len();
    OpenSessions {
        unsettled_total,
        playing_tables: i64::try_from(playing_tables).unwrap_or(i64::MAX),
    }
}

pub fn find_dashboard(
    conn: &Connection,
    catalog: &Catalog,
    open: &OpenSessions,
    now: UtcMs,
) -> ApiResult<Dashboard> {
    let today = Period::containing(PeriodKind::Day, catalog.clock().business_day(now));
    let (today_from, today_to) = today.bounds();
    let (yesterday_from, yesterday_to) = today.previous().bounds();
    let (chart_from, _) = today.shift(1 - CHART_DAYS).bounds();
    let totals_today = find_totals(conn, today_from, today_to)?;
    let tables_active = catalog.tables.iter().filter(|table| table.active).count();
    let mut top_products = find_top_products(conn, today_from, today_to)?;
    top_products.truncate(TOP_LIST_LENGTH);
    let mut top_promotions = find_top_promotions(conn, catalog, today_from, today_to)?;
    top_promotions.truncate(TOP_LIST_LENGTH);
    let returns_today = find_return_report(
        conn,
        catalog,
        &ReturnFilter {
            from: today_from,
            to: today_to,
            staff: None,
            category: None,
            print_area: None,
        },
    )?;
    Ok(Dashboard {
        today: totals_today,
        yesterday: find_totals(conn, yesterday_from, yesterday_to)?,
        expected: totals_today.received + open.unsettled_total,
        playing: open.playing_tables,
        tables_active: i64::try_from(tables_active).unwrap_or(i64::MAX),
        last7: find_day_rows(conn, chart_from, today_to)?,
        recent: find_recent_paid_bills(conn, RECENT_BILL_COUNT)?,
        top_products,
        top_promotions,
        by_category: find_sales_by_category(conn, catalog, today_from, today_to)?,
        returns_today: returns_today.count,
    })
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{self, ids};

    use super::*;
    use crate::reports::test_support::{ItemReturn, Ledger, Sale, date, on_day};

    fn now() -> UtcMs {
        on_day(0, 18, 0)
    }

    fn dashboard_of(ledger: &Ledger) -> Dashboard {
        let open = summarize_open_sessions(&ledger.state, &ledger.catalog, now());
        find_dashboard(&ledger.conn, &ledger.catalog, &open, now()).unwrap()
    }

    fn ledger_over_two_days() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)))
            .sell(Sale::new("sess-b", on_day(0, 16, 0)).by_transfer())
            .sell(Sale::new("sess-early", on_day(0, 7, 59)))
            .sell(Sale::new("sess-gone", on_day(0, 17, 0)))
            .cancel("sess-gone")
            .save();
        ledger
    }

    fn ledger_with_a_running_table() -> Ledger {
        let mut ledger = Ledger::new();
        ledger.sell(Sale::new("sess-a", on_day(0, 15, 0)));
        let open = testkit::open_table(&ledger.catalog, "sess-run", ids::TABLE_2, on_day(0, 17, 0));
        ledger.apply(open).save();
        ledger
    }

    #[test]
    fn today_and_yesterday_are_the_business_days_ending_at_eight_in_the_morning() {
        let ledger = ledger_over_two_days();
        let dashboard = dashboard_of(&ledger);
        assert_eq!(
            (dashboard.today.bill_count, dashboard.yesterday.bill_count),
            (2, 1)
        );
        assert_eq!(
            dashboard.today.received,
            ledger.paid_total("sess-a") + ledger.paid_total("sess-b")
        );
    }

    #[test]
    fn a_running_table_adds_what_it_owes_to_the_expected_money_and_counts_as_playing() {
        let ledger = ledger_with_a_running_table();
        let dashboard = dashboard_of(&ledger);
        let owed = dashboard.expected - dashboard.today.received;
        assert_eq!(
            (dashboard.today.received, owed > 0, dashboard.playing),
            (ledger.paid_total("sess-a"), true, 1)
        );
    }

    #[test]
    fn the_expected_money_counts_each_open_session_once_at_its_bill_total() {
        let ledger = ledger_with_a_running_table();
        let session = &ledger.state.sessions[&bia_core::ids::Id::from("sess-run")];
        let owed = compute_bill(&session.bill_input(&ledger.catalog, now())).total;
        let dashboard = dashboard_of(&ledger);
        assert_eq!(dashboard.expected, dashboard.today.received + owed);
    }

    #[test]
    fn a_paid_session_is_neither_expected_nor_playing() {
        let ledger = ledger_over_two_days();
        let dashboard = dashboard_of(&ledger);
        assert_eq!(
            (dashboard.expected, dashboard.playing),
            (dashboard.today.received, 0)
        );
    }

    #[test]
    fn tables_active_counts_only_the_tables_in_use() {
        let mut ledger = ledger_over_two_days();
        ledger.catalog.tables[2].active = false;
        assert_eq!(dashboard_of(&ledger).tables_active, 2);
    }

    #[test]
    fn the_chart_has_seven_days_ending_today_including_days_without_bills() {
        let ledger = ledger_over_two_days();
        let dashboard = dashboard_of(&ledger);
        assert_eq!(
            dashboard
                .last7
                .iter()
                .map(|row| row.day)
                .collect::<Vec<_>>(),
            (-6..=0).map(date).collect::<Vec<_>>()
        );
        assert_eq!(
            dashboard
                .last7
                .iter()
                .map(|row| row.game + row.product > 0)
                .collect::<Vec<_>>(),
            vec![false, false, false, false, false, true, true]
        );
    }

    #[test]
    fn the_recent_list_has_the_newest_paid_bills_first_without_cancelled_ones() {
        let ledger = ledger_over_two_days();
        let dashboard = dashboard_of(&ledger);
        assert_eq!(
            dashboard
                .recent
                .iter()
                .map(|row| row.provisional_code.clone())
                .collect::<Vec<_>>(),
            ["sess-b", "sess-a", "sess-early"]
                .map(|session| {
                    ledger
                        .state
                        .bills
                        .values()
                        .find(|bill| bill.session_id.as_str() == session)
                        .unwrap()
                        .provisional_code
                        .clone()
                })
                .to_vec()
        );
    }

    #[test]
    fn the_recent_list_stops_at_ten_bills() {
        let mut ledger = Ledger::new();
        for number in 0..12 {
            ledger.sell(Sale::new(
                &format!("sess-{number}"),
                on_day(0, 9 + number % 9, 0),
            ));
        }
        ledger.save();
        assert_eq!(dashboard_of(&ledger).recent.len(), 10);
    }

    fn ledger_with_returns_on_two_days() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)).with_returns(&[
                ItemReturn::new(ids::WATER, 1),
                ItemReturn::new(ids::WATER, 1),
            ]))
            .sell(
                Sale::new("sess-before", on_day(-1, 15, 0))
                    .with_returns(&[ItemReturn::new(ids::WATER, 1)]),
            )
            .save();
        ledger
    }

    #[test]
    fn the_returns_of_today_count_every_applied_return_of_the_business_day() {
        let ledger = ledger_with_returns_on_two_days();
        assert_eq!(dashboard_of(&ledger).returns_today, 2);
    }

    #[test]
    fn the_top_lists_cover_today_only() {
        let ledger = ledger_over_two_days();
        let dashboard = dashboard_of(&ledger);
        assert_eq!(
            (
                dashboard
                    .top_products
                    .iter()
                    .map(|row| (row.name.as_str(), row.qty))
                    .collect::<Vec<_>>(),
                dashboard.by_category.len(),
                dashboard.top_promotions.len()
            ),
            (vec![("Nước suối", 4)], 1, 0)
        );
    }
}
