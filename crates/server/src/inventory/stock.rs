use std::collections::HashMap;

use bia_core::inventory::{DocKind, StockRow, StocktakeStatus, fifo_value, round_qty};
use bia_core::money::Vnd;
use chrono::NaiveDate;
use rusqlite::{Connection, Row, named_params};

use super::docs::doc_statuses;
use crate::error::ApiResult;
use crate::store::sales::{bill_statuses, line_kinds};
use crate::store::{get_id, to_enum_column};

const MOVE_SOLD: &str = "sold";
const MOVE_ADJUSTED: &str = "adjusted";

const STOCK_QUERY: &str = "\
WITH baseline AS ( \
    SELECT COALESCE(MIN(at), 0) AS at FROM stock_docs WHERE kind = :opening AND status = :active \
), moves AS ( \
    SELECT l.product_id AS product_id, d.kind AS kind, d.business_day AS day, l.qty AS qty, \
           CASE WHEN d.kind = :out THEN -l.qty ELSE l.qty END AS signed \
    FROM stock_doc_lines l JOIN stock_docs d ON d.id = l.doc_id WHERE d.status = :active \
    UNION ALL \
    SELECT l.product_id, :sold, b.business_day, l.qty, -l.qty \
    FROM bill_lines l JOIN bills b ON b.id = l.bill_id \
    WHERE l.kind = :item AND l.product_id IS NOT NULL AND b.status = :paid \
      AND b.paid_at >= (SELECT at FROM baseline) \
    UNION ALL \
    SELECT sl.product_id, :adjusted, s.applied_day, sl.diff, sl.diff \
    FROM stocktake_lines sl JOIN stocktakes s ON s.id = sl.stocktake_id \
    WHERE s.status = :applied AND sl.counted_qty IS NOT NULL \
) \
SELECT p.id, p.name, p.unit, p.cost_price, \
    COALESCE(SUM(CASE WHEN m.day < :from OR m.kind = :opening THEN m.signed END), 0), \
    COALESCE(SUM(CASE WHEN m.kind = :purchase AND m.day >= :from THEN m.qty END), 0), \
    COALESCE(SUM(CASE WHEN m.kind = :sold AND m.day >= :from THEN m.qty END), 0), \
    COALESCE(SUM(CASE WHEN m.kind = :out AND m.day >= :from THEN m.qty END), 0), \
    COALESCE(SUM(CASE WHEN m.kind = :adjusted AND m.day >= :from THEN m.qty END), 0) \
FROM products p LEFT JOIN moves m ON m.product_id = p.id AND m.day <= :to \
GROUP BY p.id HAVING p.active = 1 OR COUNT(m.kind) > 0 \
ORDER BY fold(p.name), p.id";

const LOTS_QUERY: &str = "\
SELECT l.product_id, l.qty, l.price \
FROM stock_doc_lines l JOIN stock_docs d ON d.id = l.doc_id \
WHERE d.status = :active AND d.kind = :purchase AND d.business_day <= :to \
ORDER BY d.at DESC, d.rowid DESC, l.rowid DESC";

type PurchaseLots = HashMap<String, Vec<(f64, Vnd)>>;

pub fn stock(conn: &Connection, from: NaiveDate, to: NaiveDate) -> ApiResult<Vec<StockRow>> {
    let lots = find_purchase_lots(conn, to)?;
    let rows = conn
        .prepare(STOCK_QUERY)?
        .query_map(
            named_params! {
                ":opening": to_enum_column(&DocKind::Opening)?,
                ":purchase": to_enum_column(&DocKind::Purchase)?,
                ":out": to_enum_column(&DocKind::Out)?,
                ":sold": MOVE_SOLD,
                ":adjusted": MOVE_ADJUSTED,
                ":active": doc_statuses::ACTIVE,
                ":item": line_kinds::ITEM,
                ":paid": bill_statuses::PAID,
                ":applied": to_enum_column(&StocktakeStatus::Applied)?,
                ":from": from.to_string(),
                ":to": to.to_string(),
            },
            row_to_stock,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .map(|(row, cost_price)| price_stock(row, &lots, cost_price))
        .collect())
}

fn find_purchase_lots(conn: &Connection, to: NaiveDate) -> ApiResult<PurchaseLots> {
    let lots = conn
        .prepare(LOTS_QUERY)?
        .query_map(
            named_params! {
                ":active": doc_statuses::ACTIVE,
                ":purchase": to_enum_column(&DocKind::Purchase)?,
                ":to": to.to_string(),
            },
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, Vnd>(2)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut lots_by_product = PurchaseLots::new();
    for (product_id, qty, price) in lots {
        lots_by_product
            .entry(product_id)
            .or_default()
            .push((qty, price));
    }
    Ok(lots_by_product)
}

fn row_to_stock(row: &Row) -> rusqlite::Result<(StockRow, Vnd)> {
    let opening: f64 = row.get(4)?;
    let purchased: f64 = row.get(5)?;
    let sold: f64 = row.get(6)?;
    let out: f64 = row.get(7)?;
    let adjusted: f64 = row.get(8)?;
    Ok((
        StockRow {
            product_id: get_id(row, 0)?,
            name: row.get(1)?,
            unit: row.get(2)?,
            opening: round_qty(opening),
            purchased: round_qty(purchased),
            sold: round_qty(sold),
            out: round_qty(out),
            adjusted: round_qty(adjusted),
            closing: round_qty(opening + purchased - sold - out + adjusted),
            value: 0,
            estimated: false,
        },
        row.get(3)?,
    ))
}

fn price_stock(mut row: StockRow, lots: &PurchaseLots, cost_price: Vnd) -> StockRow {
    let product_lots = lots
        .get(row.product_id.as_str())
        .map_or(&[][..], Vec::as_slice);
    let fallback = product_lots.first().map_or(cost_price, |&(_, price)| price);
    let (value, estimated) = fifo_value(row.closing, product_lots, fallback);
    row.value = value;
    row.estimated = estimated;
    row
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::ids;

    use super::super::test_support::{add_sample_products, record_doc, stamp_at};
    use super::*;
    use crate::reports::test_support::{Ledger, Sale, date, on_day};

    type Lines<'a> = &'a [(&'a str, f64, Vnd)];

    fn ledger_with_products() -> Ledger {
        let ledger = Ledger::new();
        add_sample_products(&ledger.conn);
        ledger
    }

    fn record(ledger: &mut Ledger, kind: DocKind, day_offset: i64, lines: Lines) {
        record_doc(
            &mut ledger.conn,
            kind,
            &stamp_at(on_day(day_offset, 9, 0)),
            lines,
        );
    }

    fn water_row(ledger: &Ledger, from: i64, to: i64) -> StockRow {
        stock(&ledger.conn, date(from), date(to))
            .unwrap()
            .into_iter()
            .find(|row| row.product_id.as_str() == ids::WATER)
            .unwrap()
    }

    fn movements(row: &StockRow) -> [f64; 6] {
        [
            row.opening,
            row.purchased,
            row.sold,
            row.out,
            row.adjusted,
            row.closing,
        ]
    }

    fn valuation(row: &StockRow) -> (f64, Vnd, bool) {
        (row.closing, row.value, row.estimated)
    }

    #[test]
    fn the_stock_of_a_range_opens_with_what_came_before_it_and_closes_after_its_movements() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Opening,
            -10,
            &[(ids::WATER, 100.0, 6_000)],
        );
        record(
            &mut ledger,
            DocKind::Purchase,
            -2,
            &[(ids::WATER, 24.0, 5_000)],
        );
        record(&mut ledger, DocKind::Out, -1, &[(ids::WATER, 3.0, 0)]);
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)))
            .sell(Sale::new("sess-before-the-range", on_day(-5, 15, 0)))
            .save();
        assert_eq!(
            movements(&water_row(&ledger, -3, 1)),
            [98.0, 24.0, 2.0, 3.0, 0.0, 117.0]
        );
    }

    #[test]
    fn a_sale_paid_before_the_opening_stock_was_recorded_is_not_taken_from_it() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Opening,
            -10,
            &[(ids::WATER, 50.0, 6_000)],
        );
        ledger
            .sell(Sale::new("sess-old", on_day(-12, 15, 0)))
            .sell(Sale::new("sess-new", on_day(-9, 15, 0)))
            .save();
        let water = water_row(&ledger, -15, 0);
        assert_eq!((water.sold, water.closing), (2.0, 48.0));
    }

    #[test]
    fn a_cancelled_bill_gives_its_goods_back_to_the_stock() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Opening,
            -10,
            &[(ids::WATER, 10.0, 6_000)],
        );
        ledger
            .sell(Sale::new("sess-a", on_day(0, 15, 0)))
            .sell(Sale::new("sess-b", on_day(0, 16, 0)))
            .cancel("sess-b")
            .save();
        let water = water_row(&ledger, 0, 0);
        assert_eq!((water.sold, water.closing), (2.0, 8.0));
    }

    #[test]
    fn a_deleted_document_is_not_in_the_stock() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Purchase,
            -1,
            &[(ids::WATER, 12.0, 5_000)],
        );
        record(&mut ledger, DocKind::Out, -1, &[(ids::WATER, 5.0, 0)]);
        ledger
            .conn
            .execute("UPDATE stock_docs SET status = 'deleted'", [])
            .unwrap();
        assert_eq!(movements(&water_row(&ledger, -3, 0)), [0.0; 6]);
    }

    #[test]
    fn the_opening_stock_inside_the_range_is_still_the_opening_and_one_after_it_is_not_there() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Opening,
            -2,
            &[(ids::WATER, 40.0, 6_000)],
        );
        assert_eq!(
            movements(&water_row(&ledger, -3, 0)),
            [40.0, 0.0, 0.0, 0.0, 0.0, 40.0]
        );
        assert_eq!(movements(&water_row(&ledger, -5, -4)), [0.0; 6]);
        assert_eq!(
            movements(&water_row(&ledger, 1, 2)),
            [40.0, 0.0, 0.0, 0.0, 0.0, 40.0]
        );
    }

    #[test]
    fn selling_more_than_the_stock_gives_a_negative_closing_with_no_value_and_no_warning() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Opening,
            -10,
            &[(ids::WATER, 1.0, 6_000)],
        );
        ledger.sell(Sale::new("sess-a", on_day(0, 15, 0))).save();
        assert_eq!(valuation(&water_row(&ledger, 0, 0)), (-1.0, 0, false));
    }

    #[test]
    fn the_stock_is_valued_from_the_latest_purchases_backwards() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Purchase,
            -5,
            &[(ids::WATER, 5.0, 4_000)],
        );
        record(
            &mut ledger,
            DocKind::Purchase,
            -3,
            &[(ids::WATER, 6.0, 5_000)],
        );
        record(&mut ledger, DocKind::Out, -2, &[(ids::WATER, 2.0, 0)]);
        assert_eq!(
            valuation(&water_row(&ledger, 0, 0)),
            (9.0, 6 * 5_000 + 3 * 4_000, false)
        );
    }

    #[test]
    fn the_stock_beyond_the_purchase_history_takes_the_last_price_and_is_marked_estimated() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Opening,
            -10,
            &[(ids::WATER, 10.0, 6_000)],
        );
        record(
            &mut ledger,
            DocKind::Purchase,
            -5,
            &[(ids::WATER, 5.0, 4_000)],
        );
        record(
            &mut ledger,
            DocKind::Purchase,
            -3,
            &[(ids::WATER, 6.0, 5_000)],
        );
        assert_eq!(
            valuation(&water_row(&ledger, 0, 0)),
            (21.0, 6 * 5_000 + 5 * 4_000 + 10 * 5_000, true)
        );
    }

    #[test]
    fn the_stock_without_any_purchase_takes_the_cost_price_of_the_product() {
        let mut ledger = ledger_with_products();
        record(&mut ledger, DocKind::Opening, -10, &[(ids::WATER, 4.0, 1)]);
        assert_eq!(valuation(&water_row(&ledger, 0, 0)), (4.0, 4 * 6_000, true));
    }

    #[test]
    fn a_purchase_after_the_end_of_the_range_is_not_a_lot_of_it() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Purchase,
            -3,
            &[(ids::WATER, 2.0, 5_000)],
        );
        record(
            &mut ledger,
            DocKind::Purchase,
            3,
            &[(ids::WATER, 2.0, 9_000)],
        );
        let water = water_row(&ledger, 0, 0);
        assert_eq!((water.closing, water.value), (2.0, 10_000));
    }

    #[test]
    fn the_products_are_listed_by_name_without_accents_and_a_hidden_one_only_with_movements() {
        let mut ledger = ledger_with_products();
        ledger
            .conn
            .execute(
                "UPDATE products SET active = 0 WHERE id IN (?1, ?2)",
                [ids::COFFEE, ids::RICE_PAPER],
            )
            .unwrap();
        record(
            &mut ledger,
            DocKind::Purchase,
            -1,
            &[(ids::RICE_PAPER, 1.0, 1_000)],
        );
        let names: Vec<_> = stock(&ledger.conn, date(0), date(0))
            .unwrap()
            .into_iter()
            .map(|row| row.name)
            .collect();
        assert_eq!(names, vec!["Bánh tráng", "Nước suối"]);
    }

    #[test]
    fn a_fraction_of_a_unit_is_kept_to_three_decimals() {
        let mut ledger = ledger_with_products();
        record(
            &mut ledger,
            DocKind::Purchase,
            -1,
            &[(ids::WATER, 0.1, 1_000), (ids::WATER, 0.2, 1_000)],
        );
        assert_eq!(water_row(&ledger, 0, 0).closing, 0.3);
    }
}
