pub mod breakdown;
pub mod dashboard;
pub mod day_sheet;
pub mod kpi;
pub mod names;
pub mod returns;
pub mod revenue;

#[cfg(test)]
pub(crate) mod test_support;

use std::collections::BTreeMap;

use bia_core::money::Vnd;
use bia_core::ops::PayMethod;
use bia_core::report::{DayRow, Totals};
use chrono::NaiveDate;
use rusqlite::{Connection, named_params};

use crate::error::ApiResult;
use crate::inventory::docs;
use crate::store::sales::bill_statuses;
use crate::store::{parse_date_column, to_enum_column};

pub fn find_totals(conn: &Connection, from: NaiveDate, to: NaiveDate) -> ApiResult<Totals> {
    let totals = conn.query_row(
        "SELECT COALESCE(SUM(total_game), 0), COALESCE(SUM(total_product), 0), \
         COALESCE(SUM(discount_game), 0), COALESCE(SUM(discount_product), 0), \
         COALESCE(SUM(rounding), 0), COALESCE(SUM(total), 0), \
         COALESCE(SUM(CASE WHEN method = :cash THEN total ELSE 0 END), 0), \
         COALESCE(SUM(CASE WHEN method = :transfer THEN total ELSE 0 END), 0), \
         COUNT(*), COALESCE(SUM(CASE WHEN total = 0 THEN 1 ELSE 0 END), 0) \
         FROM bills WHERE status = :paid AND business_day BETWEEN :from AND :to",
        named_params! {
            ":cash": to_enum_column(&PayMethod::Cash)?,
            ":transfer": to_enum_column(&PayMethod::Transfer)?,
            ":paid": bill_statuses::PAID,
            ":from": from.to_string(),
            ":to": to.to_string(),
        },
        |row| {
            let game: Vnd = row.get(0)?;
            let product: Vnd = row.get(1)?;
            Ok(Totals {
                gross: game + product,
                game,
                product,
                discount_game: row.get(2)?,
                discount_product: row.get(3)?,
                rounding: row.get(4)?,
                received: row.get(5)?,
                cash: row.get(6)?,
                transfer: row.get(7)?,
                bill_count: row.get(8)?,
                zero_bills: row.get(9)?,
                purchases: 0,
            })
        },
    )?;
    Ok(Totals {
        purchases: docs::find_purchase_total(conn, from, to)?,
        ..totals
    })
}

pub fn find_day_rows(conn: &Connection, from: NaiveDate, to: NaiveDate) -> ApiResult<Vec<DayRow>> {
    let paid_days = conn
        .prepare(
            "SELECT business_day, SUM(total_game), SUM(total_product), SUM(discount_game), \
             SUM(discount_product), SUM(total) FROM bills \
             WHERE status = :paid AND business_day BETWEEN :from AND :to GROUP BY business_day",
        )?
        .query_map(
            named_params! {
                ":paid": bill_statuses::PAID,
                ":from": from.to_string(),
                ":to": to.to_string(),
            },
            |row| {
                Ok(DayRow {
                    day: parse_date_column(row, 0)?.unwrap_or_default(),
                    game: row.get(1)?,
                    product: row.get(2)?,
                    discount_game: row.get(3)?,
                    discount_product: row.get(4)?,
                    received: row.get(5)?,
                    purchases: 0,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let paid_by_day: BTreeMap<NaiveDate, DayRow> =
        paid_days.into_iter().map(|row| (row.day, row)).collect();
    let purchases_by_day = docs::find_purchase_totals_by_day(conn, from, to)?;
    Ok(from
        .iter_days()
        .take_while(|day| *day <= to)
        .map(|day| DayRow {
            day,
            purchases: purchases_by_day.get(&day).copied().unwrap_or_default(),
            ..paid_by_day.get(&day).copied().unwrap_or_default()
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use bia_core::inventory::DocKind;
    use bia_core::testkit::ids;

    use super::*;
    use crate::inventory::test_support::{add_sample_products, record_doc, stamp_at};
    use crate::reports::test_support::{Ledger, Sale, date, on_day};

    fn three_days_of_bills() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)))
            .sell(Sale::new("sess-b", on_day(0, 16, 0)).by_transfer())
            .sell(Sale::new("sess-early", on_day(0, 7, 59)))
            .sell(Sale::new("sess-c", on_day(2, 15, 0)))
            .save();
        ledger
    }

    fn totals_of_the_first_day() -> (Totals, Vnd, Vnd) {
        let ledger = three_days_of_bills();
        (
            find_totals(&ledger.conn, date(0), date(0)).unwrap(),
            ledger.paid_total("sess-a"),
            ledger.paid_total("sess-b"),
        )
    }

    fn bill_counts_of_two_days() -> [i64; 2] {
        let ledger = three_days_of_bills();
        [date(-1), date(0)].map(|day| find_totals(&ledger.conn, day, day).unwrap().bill_count)
    }

    fn totals_with_a_cancelled_bill() -> (Totals, Vnd) {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)))
            .sell(Sale::new("sess-b", on_day(0, 16, 0)))
            .cancel("sess-b")
            .save();
        (
            find_totals(&ledger.conn, date(0), date(0)).unwrap(),
            ledger.paid_total("sess-a"),
        )
    }

    fn totals_with_a_zero_bill() -> Totals {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)))
            .set_total("sess-a", 0)
            .save();
        find_totals(&ledger.conn, date(0), date(0)).unwrap()
    }

    #[test]
    fn totals_add_the_paid_bills_of_the_range_by_method() {
        let (totals, cash_bill, transfer_bill) = totals_of_the_first_day();
        assert_eq!(
            (
                totals.bill_count,
                totals.received,
                totals.cash,
                totals.transfer,
                totals.zero_bills
            ),
            (2, cash_bill + transfer_bill, cash_bill, transfer_bill, 0)
        );
    }

    #[test]
    fn totals_split_the_gross_into_game_and_product() {
        let (totals, _, _) = totals_of_the_first_day();
        assert_eq!(
            (totals.gross, totals.product > 0, totals.game > 0),
            (totals.game + totals.product, true, true)
        );
    }

    #[test]
    fn a_bill_paid_before_the_day_start_belongs_to_the_day_before() {
        assert_eq!(bill_counts_of_two_days(), [1, 2]);
    }

    #[test]
    fn a_cancelled_bill_is_in_no_total() {
        let (totals, kept_bill) = totals_with_a_cancelled_bill();
        assert_eq!((totals.bill_count, totals.received), (1, kept_bill));
    }

    #[test]
    fn a_range_without_bills_has_zero_totals() {
        let ledger = three_days_of_bills();
        assert_eq!(
            find_totals(&ledger.conn, date(5), date(9)).unwrap(),
            Totals::default()
        );
    }

    #[test]
    fn a_bill_of_zero_dong_is_counted_as_a_zero_bill() {
        let totals = totals_with_a_zero_bill();
        assert_eq!((totals.bill_count, totals.zero_bills), (1, 1));
    }

    fn record_purchases_of_two_days(ledger: &mut Ledger) {
        add_sample_products(&ledger.conn);
        let stamp = |day_offset| stamp_at(on_day(day_offset, 9, 0));
        let mut record = |kind, day_offset, lines: &[(&str, f64, Vnd)]| {
            record_doc(&mut ledger.conn, kind, &stamp(day_offset), lines);
        };
        record(DocKind::Purchase, 0, &[(ids::WATER, 10.0, 5_000)]);
        record(DocKind::Purchase, 0, &[(ids::COFFEE, 2.0, 30_000)]);
        record(DocKind::Out, 0, &[(ids::WATER, 3.0, 0)]);
        record(DocKind::Purchase, 1, &[(ids::WATER, 1.0, 7_000)]);
        record(DocKind::Purchase, 1, &[(ids::WATER, 1.0, 9_000)]);
        ledger
            .conn
            .execute(
                "UPDATE stock_docs SET status = 'deleted' WHERE total = 9000",
                [],
            )
            .unwrap();
    }

    fn purchases_of_three_days() -> [Vnd; 4] {
        let mut ledger = Ledger::new();
        record_purchases_of_two_days(&mut ledger);
        [(0, 0), (1, 1), (0, 1), (2, 2)].map(|(from, to)| {
            find_totals(&ledger.conn, date(from), date(to))
                .unwrap()
                .purchases
        })
    }

    #[test]
    fn totals_add_the_purchase_documents_of_the_range_without_the_deleted_and_the_stock_outs() {
        assert_eq!(purchases_of_three_days(), [110_000, 7_000, 117_000, 0]);
    }

    #[test]
    fn day_rows_list_every_day_of_the_range_and_give_zero_to_a_day_without_bills() {
        let ledger = three_days_of_bills();
        let rows = find_day_rows(&ledger.conn, date(-1), date(2)).unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| (row.day, row.game + row.product > 0))
                .collect::<Vec<_>>(),
            vec![
                (date(-1), true),
                (date(0), true),
                (date(1), false),
                (date(2), true)
            ]
        );
    }

    #[test]
    fn a_day_row_adds_the_game_and_product_of_the_paid_bills_of_that_day() {
        let ledger = three_days_of_bills();
        let rows = find_day_rows(&ledger.conn, date(0), date(0)).unwrap();
        let totals = find_totals(&ledger.conn, date(0), date(0)).unwrap();
        assert_eq!(
            (rows[0].game, rows[0].product),
            (totals.game, totals.product)
        );
    }

    fn bills_and_purchases() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)).with_promotion(ids::STUDENT_PROMOTION))
            .sell(Sale::new("sess-b", on_day(0, 16, 0)))
            .sell(Sale::new("sess-c", on_day(2, 15, 0)))
            .set_total("sess-c", 61_000)
            .save();
        record_purchases_of_two_days(&mut ledger);
        ledger
    }

    #[test]
    fn the_day_rows_add_up_to_the_totals_of_the_range() {
        let ledger = bills_and_purchases();
        let rows = find_day_rows(&ledger.conn, date(-1), date(3)).unwrap();
        let totals = find_totals(&ledger.conn, date(-1), date(3)).unwrap();
        let sum_of = |amount: fn(&DayRow) -> Vnd| rows.iter().map(amount).sum::<Vnd>();
        assert!(totals.discount_game > 0, "the promotion gave a discount");
        assert_eq!(
            [
                sum_of(|row| row.game),
                sum_of(|row| row.product),
                sum_of(|row| row.discount_game),
                sum_of(|row| row.discount_product),
                sum_of(|row| row.received),
                sum_of(|row| row.purchases),
            ],
            [
                totals.game,
                totals.product,
                totals.discount_game,
                totals.discount_product,
                totals.received,
                totals.purchases,
            ]
        );
    }

    #[test]
    fn a_day_with_only_purchases_takes_in_less_than_nothing_and_leaves_out_the_deleted_one() {
        let ledger = bills_and_purchases();
        let rows = find_day_rows(&ledger.conn, date(1), date(1)).unwrap();
        assert_eq!(
            (rows[0], rows[0].net_received()),
            (
                DayRow {
                    day: date(1),
                    purchases: 7_000,
                    ..DayRow::default()
                },
                -7_000
            )
        );
    }
}
