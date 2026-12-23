use bia_core::catalog::Catalog;
use bia_core::ids::{Id, UtcMs};
use bia_core::money::Vnd;
use bia_core::report::{KpiFilter, KpiReport, KpiRow};
use rusqlite::{Connection, named_params};

use super::names::{get_customer_name, get_staff_name, get_table_name};
use crate::error::ApiResult;
use crate::store::get_id;
use crate::store::sales::{bill_statuses, line_kinds};

struct KpiRecord {
    ordered_at: UtcMs,
    table_id: Id,
    customer_id: Option<Id>,
    ordered_by: Id,
    product: String,
    qty: i32,
    unit_price: Vnd,
    amount: Vnd,
    cashier_id: Id,
    paid_at: UtcMs,
}

pub fn find_kpi_report(
    conn: &Connection,
    catalog: &Catalog,
    filter: &KpiFilter,
) -> ApiResult<KpiReport> {
    let records = conn
        .prepare(
            "SELECT COALESCE(json_extract(ol.value, '$.added_at'), b.paid_at), b.table_id, \
             b.customer_id, l.ordered_by, l.name, l.qty, l.unit_price, l.amount, \
             b.cashier_id, b.paid_at \
             FROM bill_lines l \
             JOIN bills b ON b.id = l.bill_id \
             LEFT JOIN sessions s ON s.id = b.session_id \
             LEFT JOIN json_each(s.data, '$.lines') ol \
                 ON json_extract(ol.value, '$.id') = l.ref_id \
             WHERE l.kind = :item AND b.status = :paid AND b.business_day BETWEEN :from AND :to \
             AND (:staff IS NULL OR l.ordered_by = :staff) \
             AND (:category IS NULL OR l.category_id = :category) \
             AND (:product IS NULL OR l.product_id = :product) \
             AND (:print_area IS NULL OR json_extract(ol.value, '$.print_area') = :print_area) \
             ORDER BY b.paid_at DESC, b.rowid DESC, l.rowid",
        )?
        .query_map(
            named_params! {
                ":item": line_kinds::ITEM,
                ":paid": bill_statuses::PAID,
                ":from": filter.from.to_string(),
                ":to": filter.to.to_string(),
                ":staff": filter.staff.as_ref().map(Id::as_str),
                ":category": filter.category.as_ref().map(Id::as_str),
                ":product": filter.product.as_ref().map(Id::as_str),
                ":print_area": filter.print_area.as_deref(),
            },
            |row| {
                Ok(KpiRecord {
                    ordered_at: UtcMs(row.get(0)?),
                    table_id: get_id(row, 1)?,
                    customer_id: row.get::<_, Option<String>>(2)?.map(Id::from),
                    ordered_by: get_id(row, 3)?,
                    product: row.get(4)?,
                    qty: row.get(5)?,
                    unit_price: row.get(6)?,
                    amount: row.get(7)?,
                    cashier_id: get_id(row, 8)?,
                    paid_at: UtcMs(row.get(9)?),
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let rows: Vec<KpiRow> = records
        .into_iter()
        .map(|record| name_record(catalog, record))
        .collect();
    Ok(KpiReport {
        total_qty: rows.iter().map(|row| i64::from(row.qty)).sum(),
        total_amount: rows.iter().map(|row| row.amount).sum(),
        rows,
    })
}

fn name_record(catalog: &Catalog, record: KpiRecord) -> KpiRow {
    KpiRow {
        ordered_at: record.ordered_at,
        table: get_table_name(catalog, &record.table_id),
        customer: record
            .customer_id
            .map(|customer_id| get_customer_name(catalog, &customer_id)),
        ordered_by: get_staff_name(catalog, &record.ordered_by),
        product: record.product,
        qty: record.qty,
        unit_price: record.unit_price,
        amount: record.amount,
        cashier: get_staff_name(catalog, &record.cashier_id),
        paid_at: record.paid_at,
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::ids;

    use super::*;
    use crate::reports::test_support::{Ledger, Sale, date, on_day};

    const PAY_HOUR: u16 = 15;

    fn filter_of(from_offset: i64, to_offset: i64) -> KpiFilter {
        KpiFilter {
            from: date(from_offset),
            to: date(to_offset),
            staff: None,
            category: None,
            print_area: None,
            product: None,
        }
    }

    fn two_staff_ledger() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(
                Sale::new("sess-a", on_day(0, PAY_HOUR, 0))
                    .with_items(&[(ids::WATER, 2), (ids::RICE_PAPER, 1)])
                    .served_by(ids::DIRECTOR),
            )
            .sell(
                Sale::new("sess-b", on_day(0, PAY_HOUR + 1, 0))
                    .with_items(&[(ids::COFFEE, 3)])
                    .on_table(ids::TEA_TABLE)
                    .paid_by(ids::DIRECTOR),
            )
            .sell(Sale::new("sess-gone", on_day(0, PAY_HOUR + 2, 0)).with_items(&[(ids::WATER, 9)]))
            .cancel("sess-gone")
            .sell(Sale::new("sess-old", on_day(-5, PAY_HOUR, 0)).with_items(&[(ids::WATER, 7)]))
            .save();
        ledger
    }

    fn rows_of(ledger: &Ledger, filter: &KpiFilter) -> Vec<(String, String, i32)> {
        find_kpi_report(&ledger.conn, &ledger.catalog, filter)
            .unwrap()
            .rows
            .into_iter()
            .map(|row| (row.ordered_by, row.product, row.qty))
            .collect()
    }

    fn products_filtered_by(filter: impl FnOnce(&mut KpiFilter)) -> Vec<String> {
        let ledger = two_staff_ledger();
        let mut filter_today = filter_of(0, 0);
        filter(&mut filter_today);
        rows_of(&ledger, &filter_today)
            .into_iter()
            .map(|(_, product, _)| product)
            .collect()
    }

    #[test]
    fn the_report_lists_the_items_of_paid_bills_newest_bill_first() {
        let ledger = two_staff_ledger();
        assert_eq!(
            rows_of(&ledger, &filter_of(0, 0)),
            vec![
                (String::from("Thu ngân 1"), String::from("Cà phê đá"), 3),
                (String::from("Chủ quán"), String::from("Nước suối"), 2),
                (String::from("Chủ quán"), String::from("Bánh tráng"), 1),
            ]
        );
    }

    #[test]
    fn a_row_names_the_table_the_cashier_and_the_time_the_item_was_ordered() {
        let ledger = two_staff_ledger();
        let report = find_kpi_report(&ledger.conn, &ledger.catalog, &filter_of(0, 0)).unwrap();
        let tea_row = &report.rows[0];
        assert_eq!(
            (
                tea_row.table.as_str(),
                tea_row.cashier.as_str(),
                tea_row.customer.clone(),
                tea_row.ordered_at,
                tea_row.paid_at,
                tea_row.unit_price,
                tea_row.amount,
            ),
            (
                "Bàn trà 1",
                "Chủ quán",
                None,
                on_day(0, PAY_HOUR + 1, 0).minus_hours(1).plus_minutes(5),
                on_day(0, PAY_HOUR + 1, 0),
                20_000,
                60_000,
            )
        );
    }

    #[test]
    fn the_totals_add_the_quantity_and_the_amount_of_the_rows() {
        let ledger = two_staff_ledger();
        let report = find_kpi_report(&ledger.conn, &ledger.catalog, &filter_of(0, 0)).unwrap();
        assert_eq!(
            (report.rows.len(), report.total_qty, report.total_amount),
            (3, 6, 60_000 + 20_000 + 15_000)
        );
    }

    #[test]
    fn the_range_decides_which_paid_days_are_listed() {
        let ledger = two_staff_ledger();
        assert_eq!(
            [filter_of(-6, 0), filter_of(-4, 0), filter_of(-9, -6)]
                .map(|filter| rows_of(&ledger, &filter).len()),
            [4, 3, 0]
        );
    }

    #[test]
    fn a_cancelled_bill_adds_no_row() {
        let products = products_filtered_by(|_| {});
        assert_eq!(products.len(), 3);
    }

    #[test]
    fn the_orderer_filter_keeps_only_the_items_that_staff_member_ordered() {
        assert_eq!(
            products_filtered_by(|filter| filter.staff = Some(Id::from(ids::DIRECTOR))),
            ["Nước suối", "Bánh tráng"]
        );
    }

    #[test]
    fn the_category_filter_keeps_only_that_category() {
        assert_eq!(
            products_filtered_by(|filter| filter.category = Some(Id::from(ids::SNACKS))),
            ["Bánh tráng"]
        );
    }

    #[test]
    fn the_product_filter_keeps_only_that_product() {
        assert_eq!(
            products_filtered_by(|filter| filter.product = Some(Id::from(ids::COFFEE))),
            ["Cà phê đá"]
        );
    }

    #[test]
    fn the_print_area_filter_reads_the_area_saved_on_the_order_line() {
        assert_eq!(
            [
                products_filtered_by(|filter| filter.print_area = Some(String::from("Bar"))).len(),
                products_filtered_by(|filter| filter.print_area = Some(String::from("Kitchen")))
                    .len(),
            ],
            [3, 0]
        );
    }

    #[test]
    fn a_play_line_is_never_a_kpi_row() {
        let ledger = two_staff_ledger();
        let report = find_kpi_report(&ledger.conn, &ledger.catalog, &filter_of(-9, 0)).unwrap();
        assert!(report.rows.iter().all(|row| row.product != "Tiền giờ"));
    }

    #[test]
    fn a_range_without_bills_reports_nothing() {
        let ledger = two_staff_ledger();
        let report = find_kpi_report(&ledger.conn, &ledger.catalog, &filter_of(3, 4)).unwrap();
        assert_eq!(
            (report.rows.len(), report.total_qty, report.total_amount),
            (0, 0, 0)
        );
    }
}
