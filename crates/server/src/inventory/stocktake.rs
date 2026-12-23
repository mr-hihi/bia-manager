use std::collections::{HashMap, HashSet};

use bia_core::ids::{Id, UtcMs};
use bia_core::inventory::{
    CountLine, STOCKTAKE_CODE_PREFIX, Stocktake, StocktakeHead, StocktakeLine, StocktakeStatus,
    tally_stocktake,
};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::{Stamp, next_code, stock};
use crate::error::{ApiError, ApiResult, codes};
use crate::store::{get_id, parse_enum_column, to_enum_column};

const STOCKTAKE_LIST_LIMIT: i64 = 200;
const HEAD_COLUMNS: &str = "s.id, s.code, s.status, s.period_start, s.period_end, \
     COALESCE(c.name, s.created_by), s.created_at, s.applied_at, COALESCE(a.name, s.applied_by), \
     s.total_items, s.total_short, s.total_over";
const HEAD_JOINS: &str = "FROM stocktakes s LEFT JOIN staff c ON c.id = s.created_by \
     LEFT JOIN staff a ON a.id = s.applied_by";

pub fn create(tx: &Transaction, stamp: &Stamp) -> ApiResult<Stocktake> {
    let id = Id::new_v7();
    let code = next_code(tx, STOCKTAKE_CODE_PREFIX, stamp.day)?;
    let period_start: Option<i64> = tx.query_row(
        "SELECT MAX(applied_at) FROM stocktakes WHERE status = ?1",
        [to_enum_column(&StocktakeStatus::Applied)?],
        |row| row.get(0),
    )?;
    tx.execute(
        "INSERT INTO stocktakes (id, code, status, period_start, period_end, created_by, \
         created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5)",
        params![
            id.as_str(),
            code,
            to_enum_column(&StocktakeStatus::Draft)?,
            period_start,
            stamp.at.0,
            stamp.staff_id.as_str(),
        ],
    )?;
    let mut statement = tx.prepare(
        "INSERT INTO stocktake_lines (stocktake_id, product_id, system_qty) VALUES (?1, ?2, ?3)",
    )?;
    for line in find_sheet(tx, stamp.day)? {
        statement.execute(params![
            id.as_str(),
            line.product_id.as_str(),
            line.system_qty
        ])?;
    }
    require(tx, &id)
}

pub fn count(tx: &Transaction, id: &Id, counts: &[CountLine]) -> ApiResult<Stocktake> {
    let mut lines = require_draft(tx, id)?.lines;
    let positions: HashMap<Id, usize> = lines
        .iter()
        .enumerate()
        .map(|(position, line)| (line.product_id.clone(), position))
        .collect();
    for line in &mut lines {
        line.set_count(None);
    }
    for count in counts {
        let position = positions
            .get(&count.product_id)
            .ok_or_else(|| ApiError::invalid_input("Mặt hàng không có trong phiếu kiểm kho"))?;
        lines[*position].set_count(Some(count.counted_qty));
    }
    let mut statement = tx.prepare(
        "UPDATE stocktake_lines SET counted_qty = ?3, diff = ?4 \
         WHERE stocktake_id = ?1 AND product_id = ?2",
    )?;
    for line in &lines {
        statement.execute(params![
            id.as_str(),
            line.product_id.as_str(),
            line.counted_qty,
            line.diff
        ])?;
    }
    let tally = tally_stocktake(&lines);
    tx.execute(
        "UPDATE stocktakes SET total_items = ?2, total_short = ?3, total_over = ?4 WHERE id = ?1",
        params![id.as_str(), tally.items, tally.short, tally.over],
    )?;
    require(tx, id)
}

pub fn apply(tx: &Transaction, id: &Id, stamp: &Stamp) -> ApiResult<Stocktake> {
    let sheet = require_draft(tx, id)?;
    if sheet.head.total_items == 0 {
        return Err(ApiError::invalid_input(
            "Chưa đếm mặt hàng nào, không thể áp dụng phiếu kiểm kho",
        ));
    }
    tx.execute(
        "UPDATE stocktakes SET status = ?2, applied_at = ?3, applied_day = ?4, applied_by = ?5 \
         WHERE id = ?1",
        params![
            id.as_str(),
            to_enum_column(&StocktakeStatus::Applied)?,
            stamp.at.0,
            stamp.day.to_string(),
            stamp.staff_id.as_str(),
        ],
    )?;
    require(tx, id)
}

pub fn cancel(tx: &Transaction, id: &Id) -> ApiResult<Stocktake> {
    require_draft(tx, id)?;
    tx.execute(
        "UPDATE stocktakes SET status = ?2 WHERE id = ?1",
        params![id.as_str(), to_enum_column(&StocktakeStatus::Cancelled)?],
    )?;
    require(tx, id)
}

pub fn find(conn: &Connection, id: &Id) -> ApiResult<Option<Stocktake>> {
    let head = conn
        .query_row(
            &format!("SELECT {HEAD_COLUMNS} {HEAD_JOINS} WHERE s.id = ?1"),
            [id.as_str()],
            row_to_head,
        )
        .optional()?;
    let Some(head) = head else {
        return Ok(None);
    };
    let lines = conn
        .prepare(
            "SELECT sl.product_id, COALESCE(p.name, sl.product_id), COALESCE(p.unit, ''), \
             sl.system_qty, sl.counted_qty, sl.diff \
             FROM stocktake_lines sl LEFT JOIN products p ON p.id = sl.product_id \
             WHERE sl.stocktake_id = ?1 ORDER BY sl.rowid",
        )?
        .query_map([id.as_str()], row_to_line)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(Stocktake { head, lines }))
}

pub fn list(conn: &Connection) -> ApiResult<Vec<StocktakeHead>> {
    let heads = conn
        .prepare(&format!(
            "SELECT {HEAD_COLUMNS} {HEAD_JOINS} \
             ORDER BY s.created_at DESC, s.rowid DESC LIMIT {STOCKTAKE_LIST_LIMIT}"
        ))?
        .query_map([], row_to_head)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(heads)
}

fn require(conn: &Connection, id: &Id) -> ApiResult<Stocktake> {
    find(conn, id)?.ok_or_else(|| ApiError::not_found("Không tìm thấy phiếu kiểm kho"))
}

fn require_draft(conn: &Connection, id: &Id) -> ApiResult<Stocktake> {
    let sheet = require(conn, id)?;
    if sheet.head.status != StocktakeStatus::Draft {
        return Err(ApiError::conflict(
            codes::STOCKTAKE_CLOSED,
            format!(
                "Phiếu kiểm kho {} đã đóng ({})",
                sheet.head.code,
                sheet.head.status.label()
            ),
        ));
    }
    Ok(sheet)
}

fn find_sheet(conn: &Connection, day: NaiveDate) -> ApiResult<Vec<StocktakeLine>> {
    let selling: HashSet<String> = conn
        .prepare("SELECT id FROM products WHERE active = 1")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(stock::stock(conn, day, day)?
        .into_iter()
        .filter(|row| selling.contains(row.product_id.as_str()) || row.closing != 0.0)
        .map(|row| StocktakeLine {
            product_id: row.product_id,
            name: row.name,
            unit: row.unit,
            system_qty: row.closing,
            counted_qty: None,
            diff: 0.0,
        })
        .collect())
}

fn row_to_head(row: &Row) -> rusqlite::Result<StocktakeHead> {
    Ok(StocktakeHead {
        id: get_id(row, 0)?,
        code: row.get(1)?,
        status: parse_enum_column(row, 2)?,
        period_start: row.get::<_, Option<i64>>(3)?.map(UtcMs),
        period_end: UtcMs(row.get(4)?),
        created_by: row.get(5)?,
        created_at: UtcMs(row.get(6)?),
        applied_at: row.get::<_, Option<i64>>(7)?.map(UtcMs),
        applied_by: row.get(8)?,
        total_items: row.get(9)?,
        total_short: row.get(10)?,
        total_over: row.get(11)?,
    })
}

fn row_to_line(row: &Row) -> rusqlite::Result<StocktakeLine> {
    Ok(StocktakeLine {
        product_id: get_id(row, 0)?,
        name: row.get(1)?,
        unit: row.get(2)?,
        system_qty: row.get(3)?,
        counted_qty: row.get(4)?,
        diff: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use bia_core::inventory::DocKind;

    use super::super::test_support::{
        COFFEE, RICE_PAPER, WATER, day, record_doc, shop_with_products, stamp_on,
    };
    use super::*;

    fn recorded_purchase(conn: &mut Connection, product: &str, qty: f64, stamp: &Stamp) {
        record_doc(conn, DocKind::Purchase, stamp, &[(product, qty, 1_000)]);
    }

    fn created(conn: &mut Connection, stamp: &Stamp) -> Stocktake {
        let tx = conn.transaction().unwrap();
        let sheet = create(&tx, stamp).unwrap();
        tx.commit().unwrap();
        sheet
    }

    fn counted(conn: &mut Connection, id: &Id, counts: &[(&str, f64)]) -> ApiResult<Stocktake> {
        let tx = conn.transaction().unwrap();
        let counts: Vec<_> = counts
            .iter()
            .map(|(product, counted_qty)| CountLine {
                product_id: Id::from(*product),
                counted_qty: *counted_qty,
            })
            .collect();
        let sheet = count(&tx, id, &counts)?;
        tx.commit().unwrap();
        Ok(sheet)
    }

    fn applied(conn: &mut Connection, id: &Id, stamp: &Stamp) -> ApiResult<Stocktake> {
        let tx = conn.transaction().unwrap();
        let sheet = apply(&tx, id, stamp)?;
        tx.commit().unwrap();
        Ok(sheet)
    }

    fn error_of<T>(result: ApiResult<T>) -> Option<(u16, String)> {
        result
            .err()
            .map(|error| (error.status.as_u16(), error.message))
    }

    fn system_quantities(sheet: &Stocktake) -> Vec<(&str, f64)> {
        sheet
            .lines
            .iter()
            .map(|line| (line.name.as_str(), line.system_qty))
            .collect()
    }

    #[test]
    fn a_new_sheet_lists_the_products_on_sale_with_the_stock_of_the_moment() {
        let mut conn = shop_with_products();
        recorded_purchase(&mut conn, WATER, 24.0, &stamp_on(8, 9));
        conn.execute("UPDATE products SET active = 0 WHERE id = ?1", [RICE_PAPER])
            .unwrap();
        let sheet = created(&mut conn, &stamp_on(9, 10));
        assert_eq!(
            (
                sheet.head.code.as_str(),
                sheet.head.status,
                sheet.head.period_start,
                sheet.head.total_items
            ),
            ("KK-20261209-001", StocktakeStatus::Draft, None, 0)
        );
        assert_eq!(
            system_quantities(&sheet),
            vec![("Cà phê đá", 0.0), ("Nước suối", 24.0)]
        );
        assert!(sheet.lines.iter().all(|line| line.counted_qty.is_none()));
    }

    #[test]
    fn a_hidden_product_that_still_has_stock_stays_on_the_sheet() {
        let mut conn = shop_with_products();
        recorded_purchase(&mut conn, RICE_PAPER, 3.0, &stamp_on(8, 9));
        conn.execute("UPDATE products SET active = 0 WHERE id = ?1", [RICE_PAPER])
            .unwrap();
        let sheet = created(&mut conn, &stamp_on(9, 10));
        assert_eq!(
            system_quantities(&sheet),
            vec![("Bánh tráng", 3.0), ("Cà phê đá", 0.0), ("Nước suối", 0.0)]
        );
    }

    #[test]
    fn counting_sets_the_difference_per_line_and_the_short_over_and_item_totals() {
        let mut conn = shop_with_products();
        recorded_purchase(&mut conn, WATER, 10.0, &stamp_on(8, 9));
        recorded_purchase(&mut conn, COFFEE, 4.0, &stamp_on(8, 9));
        let sheet = created(&mut conn, &stamp_on(9, 10));
        let sheet = counted(&mut conn, &sheet.head.id, &[(WATER, 7.5), (COFFEE, 6.0)]).unwrap();
        assert_eq!(
            sheet
                .lines
                .iter()
                .map(|line| (line.name.as_str(), line.counted_qty, line.diff))
                .collect::<Vec<_>>(),
            vec![
                ("Bánh tráng", None, 0.0),
                ("Cà phê đá", Some(6.0), 2.0),
                ("Nước suối", Some(7.5), -2.5)
            ]
        );
        assert_eq!(
            (
                sheet.head.total_items,
                sheet.head.total_short,
                sheet.head.total_over
            ),
            (2, 2.5, 2.0)
        );
    }

    #[test]
    fn a_new_count_replaces_the_one_before_and_a_product_off_the_sheet_is_refused() {
        let mut conn = shop_with_products();
        let sheet = created(&mut conn, &stamp_on(9, 10));
        counted(&mut conn, &sheet.head.id, &[(WATER, 5.0), (COFFEE, 1.0)]).unwrap();
        let second = counted(&mut conn, &sheet.head.id, &[(COFFEE, 2.0)]).unwrap();
        let refused = error_of(counted(&mut conn, &sheet.head.id, &[("prd-404", 1.0)]));
        assert_eq!(
            second
                .lines
                .iter()
                .map(|line| line.counted_qty)
                .collect::<Vec<_>>(),
            vec![None, Some(2.0), None]
        );
        assert_eq!(second.head.total_items, 1);
        assert_eq!(
            refused,
            Some((400, String::from("Mặt hàng không có trong phiếu kiểm kho")))
        );
    }

    #[test]
    fn applying_a_stocktake_makes_the_stock_equal_to_what_was_counted() {
        let mut conn = shop_with_products();
        recorded_purchase(&mut conn, WATER, 10.0, &stamp_on(8, 9));
        let sheet = created(&mut conn, &stamp_on(9, 10));
        counted(&mut conn, &sheet.head.id, &[(WATER, 7.0), (COFFEE, 3.0)]).unwrap();
        let closed = applied(&mut conn, &sheet.head.id, &stamp_on(9, 11)).unwrap();
        let stock_after = stock::stock(&conn, day(9), day(9)).unwrap();
        assert_eq!(
            (closed.head.status, closed.head.applied_by.as_deref()),
            (StocktakeStatus::Applied, Some("staff-1"))
        );
        assert_eq!(
            stock_after
                .iter()
                .map(|row| (row.name.as_str(), row.adjusted, row.closing))
                .collect::<Vec<_>>(),
            vec![
                ("Bánh tráng", 0.0, 0.0),
                ("Cà phê đá", 3.0, 3.0),
                ("Nước suối", -3.0, 7.0)
            ]
        );
    }

    #[test]
    fn a_draft_or_cancelled_stocktake_does_not_touch_the_stock() {
        let mut conn = shop_with_products();
        let draft = created(&mut conn, &stamp_on(9, 10));
        counted(&mut conn, &draft.head.id, &[(WATER, 9.0)]).unwrap();
        let cancelled = created(&mut conn, &stamp_on(9, 11));
        counted(&mut conn, &cancelled.head.id, &[(WATER, 4.0)]).unwrap();
        let tx = conn.transaction().unwrap();
        cancel(&tx, &cancelled.head.id).unwrap();
        tx.commit().unwrap();
        let water = stock::stock(&conn, day(9), day(9))
            .unwrap()
            .into_iter()
            .find(|row| row.product_id.as_str() == WATER)
            .unwrap();
        assert_eq!((water.adjusted, water.closing), (0.0, 0.0));
    }

    #[test]
    fn a_closed_stocktake_cannot_be_counted_applied_or_cancelled_again() {
        let mut conn = shop_with_products();
        let sheet = created(&mut conn, &stamp_on(9, 10));
        counted(&mut conn, &sheet.head.id, &[(WATER, 1.0)]).unwrap();
        applied(&mut conn, &sheet.head.id, &stamp_on(9, 11)).unwrap();
        let tx = conn.transaction().unwrap();
        let attempts = [
            error_of(count(&tx, &sheet.head.id, &[])),
            error_of(apply(&tx, &sheet.head.id, &stamp_on(9, 12))),
            error_of(cancel(&tx, &sheet.head.id)),
        ];
        tx.commit().unwrap();
        let closed = Some((
            409,
            String::from("Phiếu kiểm kho KK-20261209-001 đã đóng (Đã áp dụng)"),
        ));
        assert_eq!(attempts, [closed.clone(), closed.clone(), closed]);
    }

    #[test]
    fn a_stocktake_with_nothing_counted_cannot_be_applied() {
        let mut conn = shop_with_products();
        let sheet = created(&mut conn, &stamp_on(9, 10));
        assert_eq!(
            error_of(applied(&mut conn, &sheet.head.id, &stamp_on(9, 11))),
            Some((
                400,
                String::from("Chưa đếm mặt hàng nào, không thể áp dụng phiếu kiểm kho")
            ))
        );
    }

    #[test]
    fn a_missing_stocktake_is_not_found() {
        let mut conn = shop_with_products();
        let tx = conn.transaction().unwrap();
        assert_eq!(
            error_of(cancel(&tx, &Id::from("nothing"))),
            Some((404, String::from("Không tìm thấy phiếu kiểm kho")))
        );
    }

    #[test]
    fn the_period_of_a_sheet_starts_when_the_last_stocktake_was_applied() {
        let mut conn = shop_with_products();
        let first = created(&mut conn, &stamp_on(9, 10));
        counted(&mut conn, &first.head.id, &[(WATER, 1.0)]).unwrap();
        let applied_stamp = stamp_on(9, 11);
        applied(&mut conn, &first.head.id, &applied_stamp).unwrap();
        let second = created(&mut conn, &stamp_on(10, 12));
        assert_eq!(
            (
                second.head.code.as_str(),
                second.head.period_start,
                second.head.period_end
            ),
            (
                "KK-20261210-001",
                Some(applied_stamp.at),
                stamp_on(10, 12).at
            )
        );
    }

    #[test]
    fn the_list_shows_the_newest_sheet_first_with_the_names_of_the_staff() {
        let mut conn = shop_with_products();
        created(&mut conn, &stamp_on(9, 10));
        created(&mut conn, &stamp_on(9, 11));
        let codes: Vec<_> = list(&conn)
            .unwrap()
            .into_iter()
            .map(|head| (head.code, head.created_by))
            .collect();
        assert_eq!(
            codes,
            vec![
                (String::from("KK-20261209-002"), String::from("staff-1")),
                (String::from("KK-20261209-001"), String::from("staff-1")),
            ]
        );
    }
}
