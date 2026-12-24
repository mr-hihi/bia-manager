use std::collections::{BTreeMap, HashMap};

use bia_core::ids::Id;
use bia_core::inventory::{
    DocFilter, DocInput, DocKind, DocLine, DocLineInput, DocList, StockDoc, line_amount,
};
use bia_core::money::Vnd;
use chrono::NaiveDate;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, Transaction, params};

use super::{Stamp, next_code, suppliers};
use crate::error::{ApiError, ApiResult};
use crate::store::catalog;
use crate::store::{get_id, parse_date_column, parse_enum_column, to_enum_column};

const DOC_LIST_LIMIT: i64 = 500;
const DOC_COLUMNS: &str = "d.id, d.code, d.kind, d.warehouse, d.supplier_id, sp.name, d.at, \
     d.business_day, d.note, d.paid, d.total, COALESCE(st.name, d.created_by)";
const DOC_JOINS: &str = "FROM stock_docs d LEFT JOIN suppliers sp ON sp.id = d.supplier_id \
     LEFT JOIN staff st ON st.id = d.created_by";
const LINE_COLUMNS: &str =
    "l.doc_id, l.product_id, COALESCE(p.name, l.product_id), l.unit, l.qty, l.price, l.amount";
const LINE_JOINS: &str = "FROM stock_doc_lines l JOIN stock_docs d ON d.id = l.doc_id \
     LEFT JOIN products p ON p.id = l.product_id";
const LIST_FILTER: &str = "d.status = :active AND d.kind = :kind \
     AND d.business_day BETWEEN :from AND :to \
     AND (:supplier IS NULL OR d.supplier_id = :supplier) \
     AND (:warehouse IS NULL OR d.warehouse = :warehouse)";

pub mod doc_statuses {
    pub const ACTIVE: &str = "active";
    pub const DELETED: &str = "deleted";
}

pub struct NewDoc<'a> {
    pub kind: DocKind,
    pub warehouse: i32,
    pub supplier_id: Option<&'a Id>,
    pub note: &'a str,
    pub paid: bool,
    pub lines: &'a [DocLine],
}

pub fn create(
    tx: &Transaction,
    kind: DocKind,
    input: &DocInput,
    stamp: &Stamp,
) -> ApiResult<StockDoc> {
    let supplier_id = check_header(tx, kind, input)?;
    let lines = resolve_lines(tx, kind, &input.lines)?;
    let id = insert_doc(
        tx,
        &NewDoc {
            kind,
            warehouse: input.warehouse,
            supplier_id: supplier_id.as_ref(),
            note: input.note.trim(),
            paid: input.paid,
            lines: &lines,
        },
        stamp,
    )?;
    require_doc(tx, kind, &id)
}

pub fn update(tx: &Transaction, kind: DocKind, id: &Id, input: &DocInput) -> ApiResult<StockDoc> {
    require_doc(tx, kind, id)?;
    let supplier_id = check_header(tx, kind, input)?;
    let lines = resolve_lines(tx, kind, &input.lines)?;
    let total: Vnd = lines.iter().map(|line| line.amount).sum();
    tx.execute(
        "UPDATE stock_docs SET warehouse = ?2, supplier_id = ?3, note = ?4, paid = ?5, \
         total = ?6 WHERE id = ?1",
        params![
            id.as_str(),
            input.warehouse,
            supplier_id.as_ref().map(Id::as_str),
            input.note.trim(),
            input.paid,
            total,
        ],
    )?;
    tx.execute(
        "DELETE FROM stock_doc_lines WHERE doc_id = ?1",
        [id.as_str()],
    )?;
    insert_lines(tx, id, &lines)?;
    require_doc(tx, kind, id)
}

pub fn delete(tx: &Transaction, kind: DocKind, id: &Id) -> ApiResult<StockDoc> {
    let doc = require_doc(tx, kind, id)?;
    tx.execute(
        "UPDATE stock_docs SET status = ?2 WHERE id = ?1",
        params![id.as_str(), doc_statuses::DELETED],
    )?;
    Ok(doc)
}

pub fn find(conn: &Connection, kind: DocKind, id: &Id) -> ApiResult<Option<StockDoc>> {
    let doc = conn
        .query_row(
            &format!(
                "SELECT {DOC_COLUMNS} {DOC_JOINS} WHERE d.status = ?1 AND d.kind = ?2 AND d.id = ?3"
            ),
            params![doc_statuses::ACTIVE, to_enum_column(&kind)?, id.as_str()],
            row_to_doc,
        )
        .optional()?;
    let Some(mut doc) = doc else {
        return Ok(None);
    };
    doc.lines = conn
        .prepare(&format!(
            "SELECT {LINE_COLUMNS} {LINE_JOINS} WHERE l.doc_id = ?1 ORDER BY l.rowid"
        ))?
        .query_map([id.as_str()], |row| row_to_line(row).map(|(_, line)| line))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(doc))
}

pub fn list(conn: &Connection, kind: DocKind, filter: &DocFilter) -> ApiResult<DocList> {
    let bound = BoundFilter::new(kind, filter)?;
    let (count, total) = conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(d.total), 0) FROM stock_docs d WHERE {LIST_FILTER}"
        ),
        bound.named().as_slice(),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut rows = conn
        .prepare(&format!(
            "SELECT {DOC_COLUMNS} {DOC_JOINS} WHERE {LIST_FILTER} \
             ORDER BY d.at DESC, d.rowid DESC LIMIT {DOC_LIST_LIMIT}"
        ))?
        .query_map(bound.named().as_slice(), row_to_doc)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut lines_by_doc: HashMap<String, Vec<DocLine>> = HashMap::new();
    let lines = conn
        .prepare(&format!(
            "SELECT {LINE_COLUMNS} {LINE_JOINS} WHERE {LIST_FILTER} ORDER BY l.rowid"
        ))?
        .query_map(bound.named().as_slice(), row_to_line)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (doc_id, line) in lines {
        lines_by_doc.entry(doc_id).or_default().push(line);
    }
    for doc in &mut rows {
        doc.lines = lines_by_doc.remove(doc.id.as_str()).unwrap_or_default();
    }
    Ok(DocList { rows, count, total })
}

pub fn find_purchase_total(conn: &Connection, from: NaiveDate, to: NaiveDate) -> ApiResult<Vnd> {
    Ok(find_purchase_totals_by_day(conn, from, to)?.values().sum())
}

pub fn find_purchase_totals_by_day(
    conn: &Connection,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<BTreeMap<NaiveDate, Vnd>> {
    let totals = conn
        .prepare(
            "SELECT business_day, SUM(total) FROM stock_docs \
             WHERE status = ?1 AND kind = ?2 AND business_day BETWEEN ?3 AND ?4 \
             GROUP BY business_day",
        )?
        .query_map(
            params![
                doc_statuses::ACTIVE,
                to_enum_column(&DocKind::Purchase)?,
                from.to_string(),
                to.to_string(),
            ],
            |row| Ok((parse_date_column(row, 0)?, row.get::<_, Vnd>(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(totals
        .into_iter()
        .filter_map(|(day, total)| Some((day?, total)))
        .collect())
}

pub fn insert_doc(tx: &Transaction, doc: &NewDoc, stamp: &Stamp) -> ApiResult<Id> {
    let id = Id::new_v7();
    let code = next_code(tx, doc.kind.code_prefix(), stamp.day)?;
    let total: Vnd = doc.lines.iter().map(|line| line.amount).sum();
    tx.execute(
        "INSERT INTO stock_docs (id, code, kind, warehouse, supplier_id, at, business_day, note, \
         paid, total, created_by, status) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id.as_str(),
            code,
            to_enum_column(&doc.kind)?,
            doc.warehouse,
            doc.supplier_id.map(Id::as_str),
            stamp.at.0,
            stamp.day.to_string(),
            doc.note,
            doc.paid,
            total,
            stamp.staff_id.as_str(),
            doc_statuses::ACTIVE,
        ],
    )?;
    insert_lines(tx, &id, doc.lines)?;
    Ok(id)
}

fn insert_lines(tx: &Transaction, doc_id: &Id, lines: &[DocLine]) -> ApiResult<()> {
    let mut statement = tx.prepare(
        "INSERT INTO stock_doc_lines (doc_id, product_id, unit, qty, price, amount) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for line in lines {
        statement.execute(params![
            doc_id.as_str(),
            line.product_id.as_str(),
            line.unit,
            line.qty,
            line.price,
            line.amount,
        ])?;
    }
    Ok(())
}

fn require_doc(conn: &Connection, kind: DocKind, id: &Id) -> ApiResult<StockDoc> {
    find(conn, kind, id)?
        .ok_or_else(|| ApiError::not_found(format!("Không tìm thấy phiếu {}", kind.label())))
}

fn check_header(conn: &Connection, kind: DocKind, input: &DocInput) -> ApiResult<Option<Id>> {
    if let Some(problem) = input.describe_problem() {
        return Err(ApiError::invalid_input(problem));
    }
    let has_warehouse = conn
        .query_row(
            "SELECT 1 FROM warehouses WHERE id = ?1",
            [input.warehouse],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !has_warehouse {
        return Err(ApiError::invalid_input("Kho không tồn tại"));
    }
    let Some(supplier_id) = input
        .supplier_id
        .clone()
        .filter(|_| kind == DocKind::Purchase)
    else {
        return Ok(None);
    };
    if suppliers::find_active(conn, &supplier_id)?.is_none() {
        return Err(ApiError::invalid_input("Nhà cung cấp không tồn tại"));
    }
    Ok(Some(supplier_id))
}

fn resolve_lines(
    conn: &Connection,
    kind: DocKind,
    inputs: &[DocLineInput],
) -> ApiResult<Vec<DocLine>> {
    inputs
        .iter()
        .map(|input| {
            let product = catalog::find_product(conn, &input.product_id)?
                .ok_or_else(|| ApiError::invalid_input("Mặt hàng không tồn tại"))?;
            let unit = match input.unit.trim() {
                "" => product.unit,
                unit => unit.to_owned(),
            };
            let price = if kind == DocKind::Out { 0 } else { input.price };
            Ok(DocLine {
                product_id: product.id,
                name: product.name,
                unit,
                qty: input.qty,
                price,
                amount: line_amount(input.qty, price),
            })
        })
        .collect()
}

struct BoundFilter {
    kind: String,
    from: String,
    to: String,
    supplier: Option<String>,
    warehouse: Option<i32>,
}

impl BoundFilter {
    fn new(kind: DocKind, filter: &DocFilter) -> ApiResult<BoundFilter> {
        Ok(BoundFilter {
            kind: to_enum_column(&kind)?,
            from: filter.from.to_string(),
            to: filter.to.to_string(),
            supplier: filter.supplier.as_ref().map(Id::to_string),
            warehouse: filter.warehouse,
        })
    }

    fn named(&self) -> [(&'static str, &dyn ToSql); 6] {
        [
            (":active", &doc_statuses::ACTIVE as &dyn ToSql),
            (":kind", &self.kind as &dyn ToSql),
            (":from", &self.from as &dyn ToSql),
            (":to", &self.to as &dyn ToSql),
            (":supplier", &self.supplier as &dyn ToSql),
            (":warehouse", &self.warehouse as &dyn ToSql),
        ]
    }
}

fn row_to_doc(row: &Row) -> rusqlite::Result<StockDoc> {
    let day: String = row.get(7)?;
    Ok(StockDoc {
        id: get_id(row, 0)?,
        code: row.get(1)?,
        kind: parse_enum_column(row, 2)?,
        warehouse: row.get(3)?,
        supplier_id: row.get::<_, Option<String>>(4)?.map(Id::from),
        supplier_name: row.get(5)?,
        at: bia_core::ids::UtcMs(row.get(6)?),
        business_day: day.parse::<NaiveDate>().map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(7, Type::Text, Box::new(error))
        })?,
        note: row.get(8)?,
        paid: row.get(9)?,
        total: row.get(10)?,
        created_by: row.get(11)?,
        lines: Vec::new(),
    })
}

fn row_to_line(row: &Row) -> rusqlite::Result<(String, DocLine)> {
    Ok((
        row.get(0)?,
        DocLine {
            product_id: get_id(row, 1)?,
            name: row.get(2)?,
            unit: row.get(3)?,
            qty: row.get(4)?,
            price: row.get(5)?,
            amount: row.get(6)?,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{
        COFFEE, WATER, WATER_COST, day, shop_with_products, stamp_on,
    };
    use super::*;

    fn line(product: &str, qty: f64, price: Vnd) -> DocLineInput {
        DocLineInput {
            product_id: Id::from(product),
            unit: String::new(),
            qty,
            price,
        }
    }

    fn purchase(lines: Vec<DocLineInput>) -> DocInput {
        DocInput {
            warehouse: 0,
            supplier_id: None,
            note: String::from("  giao buổi sáng "),
            paid: false,
            lines,
        }
    }

    fn range(from: u32, to: u32) -> DocFilter {
        DocFilter {
            from: day(from),
            to: day(to),
            supplier: None,
            warehouse: None,
        }
    }

    fn created(conn: &mut Connection, kind: DocKind, input: &DocInput, stamp: &Stamp) -> StockDoc {
        let tx = conn.transaction().unwrap();
        let doc = create(&tx, kind, input, stamp).unwrap();
        tx.commit().unwrap();
        doc
    }

    fn insert_supplier(conn: &Connection, id: &str, active: bool) {
        conn.execute(
            "INSERT INTO suppliers (id, name, active) VALUES (?1, ?1, ?2)",
            params![id, active],
        )
        .unwrap();
    }

    fn error_of<T>(result: ApiResult<T>) -> Option<(u16, String)> {
        result
            .err()
            .map(|error| (error.status.as_u16(), error.message))
    }

    #[test]
    fn a_purchase_keeps_its_lines_with_the_amounts_and_takes_the_code_of_its_business_day() {
        let mut conn = shop_with_products();
        let input = purchase(vec![
            line(WATER, 24.0, 5_000),
            DocLineInput {
                unit: String::from("Thùng"),
                ..line(COFFEE, 2.5, 100_000)
            },
        ]);
        let doc = created(&mut conn, DocKind::Purchase, &input, &stamp_on(9, 15));
        let next = created(&mut conn, DocKind::Purchase, &input, &stamp_on(9, 16));
        assert_eq!(
            (
                doc.code.as_str(),
                next.code.as_str(),
                doc.total,
                doc.note.as_str(),
                doc.business_day,
                doc.created_by.as_str(),
            ),
            (
                "PN-20261209-001",
                "PN-20261209-002",
                120_000 + 250_000,
                "giao buổi sáng",
                day(9),
                "staff-1"
            )
        );
        assert_eq!(
            doc.lines
                .iter()
                .map(|line| (line.name.as_str(), line.unit.as_str(), line.amount))
                .collect::<Vec<_>>(),
            vec![
                ("Nước suối", "Chai", 120_000),
                ("Cà phê đá", "Thùng", 250_000)
            ]
        );
    }

    #[test]
    fn a_purchase_of_the_night_belongs_to_the_business_day_that_started_in_the_morning() {
        let mut conn = shop_with_products();
        let doc = created(
            &mut conn,
            DocKind::Purchase,
            &purchase(vec![line(WATER, 1.0, 1_000)]),
            &stamp_on(10, 2),
        );
        assert_eq!(doc.business_day, day(9));
        assert_eq!(doc.code, "PN-20261209-001");
    }

    #[test]
    fn a_stock_out_has_no_money_and_no_supplier() {
        let mut conn = shop_with_products();
        insert_supplier(&conn, "sup-1", true);
        let input = DocInput {
            supplier_id: Some(Id::from("sup-1")),
            ..purchase(vec![line(WATER, 3.0, 9_000)])
        };
        let doc = created(&mut conn, DocKind::Out, &input, &stamp_on(9, 15));
        assert_eq!(
            (
                doc.code.as_str(),
                doc.total,
                doc.supplier_id,
                doc.lines[0].price,
                doc.lines[0].amount
            ),
            ("PX-20261209-001", 0, None, 0, 0)
        );
    }

    #[test]
    fn a_document_with_an_unknown_warehouse_product_or_supplier_is_refused_and_writes_nothing() {
        let mut conn = shop_with_products();
        insert_supplier(&conn, "sup-gone", false);
        let attempts = [
            DocInput {
                warehouse: 7,
                ..purchase(vec![line(WATER, 1.0, 1)])
            },
            purchase(vec![line("prd-404", 1.0, 1)]),
            DocInput {
                supplier_id: Some(Id::from("sup-404")),
                ..purchase(vec![line(WATER, 1.0, 1)])
            },
            DocInput {
                supplier_id: Some(Id::from("sup-gone")),
                ..purchase(vec![line(WATER, 1.0, 1)])
            },
            purchase(Vec::new()),
        ];
        let tx = conn.transaction().unwrap();
        let refused: Vec<_> = attempts
            .iter()
            .map(|input| error_of(create(&tx, DocKind::Purchase, input, &stamp_on(9, 15))))
            .collect();
        tx.commit().unwrap();
        assert_eq!(
            refused,
            vec![
                Some((400, String::from("Kho không tồn tại"))),
                Some((400, String::from("Mặt hàng không tồn tại"))),
                Some((400, String::from("Nhà cung cấp không tồn tại"))),
                Some((400, String::from("Nhà cung cấp không tồn tại"))),
                Some((400, String::from("Vui lòng thêm ít nhất một dòng hàng"))),
            ]
        );
        assert_eq!(
            list(&conn, DocKind::Purchase, &range(1, 31)).unwrap().count,
            0
        );
    }

    #[test]
    fn the_list_shows_one_kind_in_the_range_newest_first_with_the_count_and_the_total() {
        let mut conn = shop_with_products();
        insert_supplier(&conn, "sup-1", true);
        let from_supplier = DocInput {
            supplier_id: Some(Id::from("sup-1")),
            ..purchase(vec![line(WATER, 10.0, 5_000)])
        };
        let in_kitchen = DocInput {
            warehouse: 1,
            ..purchase(vec![line(COFFEE, 1.0, 70_000)])
        };
        created(
            &mut conn,
            DocKind::Purchase,
            &from_supplier,
            &stamp_on(8, 15),
        );
        created(&mut conn, DocKind::Purchase, &in_kitchen, &stamp_on(9, 15));
        created(
            &mut conn,
            DocKind::Purchase,
            &from_supplier,
            &stamp_on(12, 15),
        );
        created(&mut conn, DocKind::Out, &in_kitchen, &stamp_on(9, 16));
        let codes = |filter: &DocFilter| {
            let list = list(&conn, DocKind::Purchase, filter).unwrap();
            (
                list.rows
                    .iter()
                    .map(|doc| doc.code.clone())
                    .collect::<Vec<_>>(),
                list.count,
                list.total,
            )
        };
        assert_eq!(
            codes(&range(8, 12)),
            (
                vec![
                    String::from("PN-20261212-001"),
                    String::from("PN-20261209-001"),
                    String::from("PN-20261208-001")
                ],
                3,
                170_000
            )
        );
        assert_eq!(
            codes(&DocFilter {
                supplier: Some(Id::from("sup-1")),
                ..range(8, 11)
            }),
            (vec![String::from("PN-20261208-001")], 1, 50_000)
        );
        assert_eq!(
            codes(&DocFilter {
                warehouse: Some(1),
                ..range(1, 31)
            }),
            (vec![String::from("PN-20261209-001")], 1, 70_000)
        );
        assert_eq!(codes(&range(20, 25)), (Vec::new(), 0, 0));
    }

    #[test]
    fn each_listed_document_carries_only_its_own_lines() {
        let mut conn = shop_with_products();
        created(
            &mut conn,
            DocKind::Purchase,
            &purchase(vec![line(WATER, 1.0, 1_000), line(COFFEE, 2.0, 2_000)]),
            &stamp_on(9, 15),
        );
        created(
            &mut conn,
            DocKind::Purchase,
            &purchase(vec![line(COFFEE, 3.0, 3_000)]),
            &stamp_on(9, 16),
        );
        let rows = list(&conn, DocKind::Purchase, &range(9, 9)).unwrap().rows;
        assert_eq!(
            rows.iter()
                .map(|doc| doc.lines.iter().map(|line| line.qty).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            vec![vec![3.0], vec![1.0, 2.0]]
        );
    }

    #[test]
    fn an_update_replaces_the_header_and_the_lines_and_keeps_the_code() {
        let mut conn = shop_with_products();
        let doc = created(
            &mut conn,
            DocKind::Purchase,
            &purchase(vec![line(WATER, 10.0, 5_000)]),
            &stamp_on(9, 15),
        );
        let tx = conn.transaction().unwrap();
        let updated = update(
            &tx,
            DocKind::Purchase,
            &doc.id,
            &DocInput {
                warehouse: 1,
                paid: true,
                note: String::from("đã trả"),
                ..purchase(vec![line(COFFEE, 2.0, 30_000), line(WATER, 1.0, 6_000)])
            },
        )
        .unwrap();
        tx.commit().unwrap();
        assert_eq!(
            (
                updated.code.as_str(),
                updated.at,
                updated.warehouse,
                updated.paid,
                updated.note.as_str(),
                updated.total,
                updated.lines.len()
            ),
            (doc.code.as_str(), doc.at, 1, true, "đã trả", 66_000, 2)
        );
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM stock_doc_lines", [], |row| row.get(0))
            .unwrap();
        assert_eq!(remaining, 2);
    }

    #[test]
    fn a_deleted_document_leaves_the_list_and_the_totals_and_cannot_be_found_or_changed() {
        let mut conn = shop_with_products();
        let doc = created(
            &mut conn,
            DocKind::Purchase,
            &purchase(vec![line(WATER, 10.0, WATER_COST)]),
            &stamp_on(9, 15),
        );
        let tx = conn.transaction().unwrap();
        let removed = delete(&tx, DocKind::Purchase, &doc.id).unwrap();
        let second_removal = error_of(delete(&tx, DocKind::Purchase, &doc.id));
        let late_update = error_of(update(
            &tx,
            DocKind::Purchase,
            &doc.id,
            &purchase(vec![line(WATER, 1.0, 1)]),
        ));
        tx.commit().unwrap();
        let listed = list(&conn, DocKind::Purchase, &range(1, 31)).unwrap();
        assert_eq!(removed.id, doc.id);
        assert_eq!(
            (
                listed.count,
                listed.total,
                find(&conn, DocKind::Purchase, &doc.id).unwrap()
            ),
            (0, 0, None)
        );
        let not_found = Some((404, String::from("Không tìm thấy phiếu nhập")));
        assert_eq!(
            (second_removal, late_update),
            (not_found.clone(), not_found)
        );
    }

    #[test]
    fn a_purchase_cannot_be_reached_as_a_stock_out() {
        let mut conn = shop_with_products();
        let doc = created(
            &mut conn,
            DocKind::Purchase,
            &purchase(vec![line(WATER, 1.0, 1_000)]),
            &stamp_on(9, 15),
        );
        assert_eq!(find(&conn, DocKind::Out, &doc.id).unwrap(), None);
    }
}
