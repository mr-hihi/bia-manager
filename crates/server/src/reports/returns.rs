use bia_core::catalog::Catalog;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::kinds;
use bia_core::report::{ReturnFilter, ReturnReport, ReturnRow};
use bia_core::sync::OpStatus;
use rusqlite::{Connection, named_params};

use super::names::{get_category_name, get_staff_name, get_table_name};
use crate::error::ApiResult;
use crate::store::{get_id, to_enum_column};

struct ReturnRecord {
    at: UtcMs,
    table_id: Id,
    product: String,
    category_id: Id,
    print_area: String,
    qty: i32,
    staff_id: Id,
}

pub fn find_return_report(
    conn: &Connection,
    catalog: &Catalog,
    filter: &ReturnFilter,
) -> ApiResult<ReturnReport> {
    let clock = catalog.clock();
    let (range_start, _) = clock.day_bounds(filter.from);
    let (_, range_end) = clock.day_bounds(filter.to);
    let records = conn
        .prepare(
            "SELECT o.client_ts, s.table_id, json_extract(line.value, '$.name'), \
             json_extract(line.value, '$.category_id'), \
             json_extract(line.value, '$.print_area'), json_extract(ret.value, '$.qty'), \
             o.actor_id \
             FROM ops o \
             JOIN sessions s ON s.id = json_extract(o.payload, '$.session_id') \
             JOIN json_each(s.data, '$.lines') line \
                 ON json_extract(line.value, '$.id') = json_extract(o.payload, '$.line_id') \
             JOIN json_each(line.value, '$.returns') ret \
                 ON json_extract(ret.value, '$.id') = json_extract(o.payload, '$.return_id') \
             WHERE o.kind = :return_item AND o.status IN (:applied, :flagged) \
             AND o.client_ts >= :range_start AND o.client_ts < :range_end \
             AND json_extract(ret.value, '$.qty') > 0 \
             AND (:staff IS NULL OR o.actor_id = :staff) \
             AND (:category IS NULL OR json_extract(line.value, '$.category_id') = :category) \
             AND (:print_area IS NULL OR json_extract(line.value, '$.print_area') = :print_area) \
             ORDER BY o.client_ts DESC, o.seq DESC",
        )?
        .query_map(
            named_params! {
                ":return_item": kinds::RETURN_ITEM,
                ":applied": to_enum_column(&OpStatus::Applied)?,
                ":flagged": to_enum_column(&OpStatus::Flagged)?,
                ":range_start": range_start.0,
                ":range_end": range_end.0,
                ":staff": filter.staff.as_ref().map(Id::as_str),
                ":category": filter.category.as_ref().map(Id::as_str),
                ":print_area": filter.print_area.as_deref(),
            },
            |row| {
                Ok(ReturnRecord {
                    at: UtcMs(row.get(0)?),
                    table_id: get_id(row, 1)?,
                    product: row.get(2)?,
                    category_id: get_id(row, 3)?,
                    print_area: row.get(4)?,
                    qty: row.get(5)?,
                    staff_id: get_id(row, 6)?,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let rows: Vec<ReturnRow> = records
        .into_iter()
        .map(|record| name_record(catalog, record))
        .collect();
    Ok(ReturnReport {
        count: i64::try_from(rows.len()).unwrap_or(i64::MAX),
        total_qty: rows.iter().map(|row| i64::from(row.qty)).sum(),
        rows,
    })
}

fn name_record(catalog: &Catalog, record: ReturnRecord) -> ReturnRow {
    ReturnRow {
        at: record.at,
        table: get_table_name(catalog, &record.table_id),
        product: record.product,
        category: get_category_name(catalog, &record.category_id),
        print_area: record.print_area,
        qty: record.qty,
        staff: get_staff_name(catalog, &record.staff_id),
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ops::{Op, ReturnItem};
    use bia_core::testkit::ids;

    use super::*;
    use crate::reports::test_support::{ItemReturn, Ledger, Sale, date, on_day};

    const SOLD_WATER: i32 = 5;

    fn filter_of(from_offset: i64, to_offset: i64) -> ReturnFilter {
        ReturnFilter {
            from: date(from_offset),
            to: date(to_offset),
            staff: None,
            category: None,
            print_area: None,
        }
    }

    fn ledger_with_a_sale_of_water() -> Ledger {
        let mut ledger = Ledger::new();
        ledger.sell(
            Sale::new("sess-a", on_day(0, 15, 0))
                .with_items(&[(ids::WATER, SOLD_WATER), (ids::RICE_PAPER, 2)])
                .with_returns(&[
                    ItemReturn::new(ids::WATER, 1),
                    ItemReturn::new(ids::WATER, 2),
                    ItemReturn::new(ids::RICE_PAPER, 1).by(ids::DIRECTOR),
                ]),
        );
        ledger
    }

    fn report_of(ledger: &mut Ledger, filter: &ReturnFilter) -> ReturnReport {
        ledger.save();
        find_return_report(&ledger.conn, &ledger.catalog, filter).unwrap()
    }

    fn report_after_returning_more_than_was_left(sold: i32) -> ReturnReport {
        let mut ledger = Ledger::new();
        ledger.sell(
            Sale::new("sess-a", on_day(0, 15, 0))
                .with_items(&[(ids::WATER, sold), (ids::COFFEE, 1)])
                .with_returns(&[
                    ItemReturn::new(ids::WATER, 2),
                    ItemReturn::new(ids::WATER, 4),
                ]),
        );
        report_of(&mut ledger, &filter_of(0, 0))
    }

    fn report_after_a_rejected_return() -> ReturnReport {
        let mut ledger = Ledger::new();
        ledger.sell(Sale::new("sess-a", on_day(0, 15, 0)));
        let line_id = ledger.state.sessions[&Id::from("sess-a")].lines[0]
            .id
            .clone();
        let unknown_session = Op::ReturnItem(ReturnItem {
            session_id: Id::from("sess-none"),
            line_id,
            return_id: Id::from("ret-none"),
            qty: 1,
            at: on_day(0, 15, 30),
        });
        ledger.apply(unknown_session);
        report_of(&mut ledger, &filter_of(0, 0))
    }

    fn report_after_a_return_once_the_bill_is_paid() -> ReturnReport {
        let mut ledger = Ledger::new();
        ledger.sell(Sale::new("sess-a", on_day(0, 15, 0)));
        ledger.return_item("sess-a", &ItemReturn::new(ids::WATER, 1), on_day(0, 15, 30));
        report_of(&mut ledger, &filter_of(0, 0))
    }

    fn report_of_two_days_with_a_return_each() -> [ReturnReport; 3] {
        let mut ledger = Ledger::new();
        ledger
            .sell(
                Sale::new("sess-today", on_day(0, 15, 0))
                    .with_returns(&[ItemReturn::new(ids::WATER, 1)]),
            )
            .sell(
                Sale::new("sess-before", on_day(-1, 15, 0))
                    .with_returns(&[ItemReturn::new(ids::WATER, 2)]),
            );
        [filter_of(0, 0), filter_of(-1, -1), filter_of(-1, 0)]
            .map(|filter| report_of(&mut ledger, &filter))
    }

    #[test]
    fn each_applied_return_is_one_row_and_the_quantities_add_up() {
        let mut ledger = ledger_with_a_sale_of_water();
        let report = report_of(&mut ledger, &filter_of(0, 0));
        assert_eq!(
            (
                report.count,
                report.total_qty,
                report
                    .rows
                    .iter()
                    .map(|row| (row.product.as_str(), row.qty))
                    .collect::<Vec<_>>(),
            ),
            (
                3,
                4,
                vec![("Bánh tráng", 1), ("Nước suối", 2), ("Nước suối", 1)]
            )
        );
    }

    #[test]
    fn a_row_names_the_table_the_category_the_area_and_the_staff_member() {
        let mut ledger = ledger_with_a_sale_of_water();
        let report = report_of(&mut ledger, &filter_of(0, 0));
        let snack_row = &report.rows[0];
        assert_eq!(
            (
                snack_row.table.as_str(),
                snack_row.category.as_str(),
                snack_row.print_area.as_str(),
                snack_row.staff.as_str(),
            ),
            ("Bàn 1", "Đồ ăn vặt", "Bar", "Chủ quán")
        );
    }

    #[test]
    fn the_staff_filter_keeps_the_returns_that_staff_member_made() {
        let mut ledger = ledger_with_a_sale_of_water();
        let filter = ReturnFilter {
            staff: Some(Id::from(ids::DIRECTOR)),
            ..filter_of(0, 0)
        };
        let report = report_of(&mut ledger, &filter);
        assert_eq!((report.count, report.total_qty), (1, 1));
    }

    #[test]
    fn the_category_and_area_filters_narrow_the_rows() {
        let mut ledger = ledger_with_a_sale_of_water();
        let drinks = ReturnFilter {
            category: Some(Id::from(ids::DRINKS)),
            ..filter_of(0, 0)
        };
        let kitchen = ReturnFilter {
            print_area: Some(String::from("Kitchen")),
            ..filter_of(0, 0)
        };
        let bar = ReturnFilter {
            print_area: Some(String::from("Bar")),
            ..filter_of(0, 0)
        };
        assert_eq!(
            [drinks, kitchen, bar].map(|filter| {
                let report = report_of(&mut ledger, &filter);
                (report.count, report.total_qty)
            }),
            [(2, 3), (0, 0), (3, 4)]
        );
    }

    #[test]
    fn a_return_above_what_is_left_counts_only_the_quantity_that_was_applied() {
        let report = report_after_returning_more_than_was_left(3);
        assert_eq!(
            report.rows.iter().map(|row| row.qty).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!((report.count, report.total_qty), (2, 3));
    }

    #[test]
    fn a_return_when_nothing_is_left_applies_zero_and_is_not_counted() {
        let report = report_after_returning_more_than_was_left(2);
        assert_eq!((report.count, report.total_qty), (1, 2));
    }

    #[test]
    fn a_rejected_return_is_not_counted() {
        let report = report_after_a_rejected_return();
        assert_eq!((report.count, report.total_qty), (0, 0));
    }

    #[test]
    fn a_return_after_the_bill_is_paid_is_not_counted() {
        let report = report_after_a_return_once_the_bill_is_paid();
        assert_eq!((report.count, report.total_qty), (0, 0));
    }

    #[test]
    fn the_range_is_cut_by_the_business_day_of_the_time_of_the_return() {
        let [today, before, both] = report_of_two_days_with_a_return_each();
        assert_eq!(
            (
                (today.count, today.total_qty),
                (before.count, before.total_qty),
                (both.count, both.total_qty)
            ),
            ((1, 1), (1, 2), (2, 3))
        );
    }
}
