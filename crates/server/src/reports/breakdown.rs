use std::collections::BTreeMap;

use bia_core::catalog::Catalog;
use bia_core::ids::Id;
use bia_core::money::Vnd;
use bia_core::report::NameAmount;
use chrono::NaiveDate;
use rusqlite::{Connection, named_params};

use crate::error::ApiResult;
use crate::store::sales::{bill_statuses, line_kinds};

pub const UNKNOWN_NAME: &str = "Không rõ";

type IdTally = (String, i64, Vnd);

pub fn find_top_products(
    conn: &Connection,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<NameAmount>> {
    let tallies = conn
        .prepare(
            "SELECT MAX(l.name), SUM(l.qty), SUM(l.amount) \
             FROM bill_lines l JOIN bills b ON b.id = l.bill_id \
             WHERE l.kind = :item AND b.status = :paid AND b.business_day BETWEEN :from AND :to \
             GROUP BY l.product_id",
        )?
        .query_map(
            named_params! {
                ":item": line_kinds::ITEM,
                ":paid": bill_statuses::PAID,
                ":from": from.to_string(),
                ":to": to.to_string(),
            },
            tally_of_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rank_by_amount(tallies))
}

pub fn find_sales_by_category(
    conn: &Connection,
    catalog: &Catalog,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<NameAmount>> {
    let tallies = conn
        .prepare(
            "SELECT l.category_id, SUM(l.qty), SUM(l.amount) \
             FROM bill_lines l JOIN bills b ON b.id = l.bill_id \
             WHERE l.kind = :item AND b.status = :paid AND b.business_day BETWEEN :from AND :to \
             GROUP BY l.category_id",
        )?
        .query_map(
            named_params! {
                ":item": line_kinds::ITEM,
                ":paid": bill_statuses::PAID,
                ":from": from.to_string(),
                ":to": to.to_string(),
            },
            tally_of_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rank_by_amount(tallies.into_iter().map(
        |(category_id, qty, amount)| {
            let name = catalog
                .categories
                .iter()
                .find(|category| category.id.as_str() == category_id)
                .map(|category| category.name.clone());
            (name.unwrap_or_default(), qty, amount)
        },
    )))
}

pub fn find_sales_by_table_type(
    conn: &Connection,
    catalog: &Catalog,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<NameAmount>> {
    let tallies = conn
        .prepare(
            "SELECT table_id, COUNT(*), SUM(total_game) FROM bills \
             WHERE status = :paid AND business_day BETWEEN :from AND :to GROUP BY table_id",
        )?
        .query_map(
            named_params! {
                ":paid": bill_statuses::PAID,
                ":from": from.to_string(),
                ":to": to.to_string(),
            },
            tally_of_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rank_by_amount(tallies.into_iter().map(
        |(table_id, qty, amount)| {
            let type_name = catalog
                .table(&Id::from(table_id))
                .and_then(|table| {
                    catalog
                        .table_types
                        .iter()
                        .find(|table_type| table_type.id == table.type_id)
                })
                .map(|table_type| table_type.name.clone());
            (type_name.unwrap_or_default(), qty, amount)
        },
    )))
}

pub fn find_top_promotions(
    conn: &Connection,
    catalog: &Catalog,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<NameAmount>> {
    let tallies = conn
        .prepare(
            "SELECT promotion_id, COUNT(*), SUM(discount_game + discount_product) FROM bills \
             WHERE status = :paid AND business_day BETWEEN :from AND :to \
             AND promotion_id IS NOT NULL GROUP BY promotion_id",
        )?
        .query_map(
            named_params! {
                ":paid": bill_statuses::PAID,
                ":from": from.to_string(),
                ":to": to.to_string(),
            },
            tally_of_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rank_by_amount(tallies.into_iter().map(
        |(promotion_id, qty, amount)| {
            let name = catalog
                .promotion(&Id::from(promotion_id))
                .map(|promotion| promotion.name.clone());
            (name.unwrap_or_default(), qty, amount)
        },
    )))
}

fn tally_of_row(row: &rusqlite::Row) -> rusqlite::Result<IdTally> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
}

fn rank_by_amount(tallies: impl IntoIterator<Item = IdTally>) -> Vec<NameAmount> {
    let mut merged: BTreeMap<String, NameAmount> = BTreeMap::new();
    for (name, qty, amount) in tallies {
        let name = if name.is_empty() {
            String::from(UNKNOWN_NAME)
        } else {
            name
        };
        merged
            .entry(name.clone())
            .and_modify(|entry| {
                entry.qty += qty;
                entry.amount += amount;
            })
            .or_insert(NameAmount { name, qty, amount });
    }
    let mut ranked: Vec<NameAmount> = merged.into_values().collect();
    ranked.sort_by(|left, right| {
        right
            .amount
            .cmp(&left.amount)
            .then_with(|| right.qty.cmp(&left.qty))
            .then_with(|| left.name.cmp(&right.name))
    });
    ranked
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::ids;

    use super::*;
    use crate::reports::test_support::{Ledger, Sale, date, on_day};

    fn name_amount(name: &str, qty: i64, amount: Vnd) -> NameAmount {
        NameAmount {
            name: name.to_owned(),
            qty,
            amount,
        }
    }

    fn ledger_with_mixed_sales() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(
                Sale::new("sess-a", on_day(0, 15, 0))
                    .with_items(&[(ids::WATER, 2), (ids::COFFEE, 1)])
                    .with_promotion(ids::STUDENT_PROMOTION),
            )
            .sell(
                Sale::new("sess-b", on_day(0, 16, 0))
                    .on_table(ids::TEA_TABLE)
                    .with_items(&[(ids::WATER, 3), (ids::RICE_PAPER, 1)]),
            )
            .sell(Sale::new("sess-c", on_day(0, 17, 0)).with_items(&[(ids::COFFEE, 5)]))
            .sell(Sale::new("sess-old", on_day(-3, 17, 0)).with_items(&[(ids::COFFEE, 9)]))
            .sell(Sale::new("sess-gone", on_day(0, 18, 0)).with_items(&[(ids::COFFEE, 4)]))
            .cancel("sess-gone")
            .save();
        ledger
    }

    #[test]
    fn top_products_rank_by_amount_and_leave_out_cancelled_bills_and_other_days() {
        let ledger = ledger_with_mixed_sales();
        assert_eq!(
            find_top_products(&ledger.conn, date(0), date(0)).unwrap(),
            vec![
                name_amount("Cà phê đá", 6, 120_000),
                name_amount("Nước suối", 5, 50_000),
                name_amount("Bánh tráng", 1, 15_000),
            ]
        );
    }

    #[test]
    fn sales_by_category_add_the_item_lines_before_any_discount() {
        let ledger = ledger_with_mixed_sales();
        assert_eq!(
            find_sales_by_category(&ledger.conn, &ledger.catalog, date(0), date(0)).unwrap(),
            vec![
                name_amount("Đồ uống", 11, 170_000),
                name_amount("Đồ ăn vặt", 1, 15_000),
            ]
        );
    }

    #[test]
    fn sales_by_table_type_add_the_game_money_of_each_type() {
        let ledger = ledger_with_mixed_sales();
        let by_type =
            find_sales_by_table_type(&ledger.conn, &ledger.catalog, date(0), date(0)).unwrap();
        assert_eq!(
            by_type
                .iter()
                .map(|row| (row.name.as_str(), row.qty))
                .collect::<Vec<_>>(),
            vec![("Bàn lỗ", 2), ("Bàn trà", 1)]
        );
    }

    #[test]
    fn sales_by_table_type_add_up_to_the_game_money_of_the_range() {
        let ledger = ledger_with_mixed_sales();
        let by_type =
            find_sales_by_table_type(&ledger.conn, &ledger.catalog, date(0), date(0)).unwrap();
        let totals = crate::reports::find_totals(&ledger.conn, date(0), date(0)).unwrap();
        assert_eq!(
            by_type.iter().map(|row| row.amount).sum::<Vnd>(),
            totals.game
        );
    }

    #[test]
    fn top_promotions_count_the_bills_and_add_the_discount_given() {
        let ledger = ledger_with_mixed_sales();
        let promotions =
            find_top_promotions(&ledger.conn, &ledger.catalog, date(0), date(0)).unwrap();
        let discount = ledger
            .state
            .bills
            .values()
            .find(|bill| bill.session_id == Id::from("sess-a"))
            .map(|bill| bill.draft.discount_game + bill.draft.discount_product)
            .unwrap();
        assert_eq!(promotions, vec![name_amount("Học Sinh", 1, discount)]);
    }

    #[test]
    fn a_product_category_or_table_missing_from_the_catalog_is_listed_as_unknown() {
        let mut ledger = ledger_with_mixed_sales();
        ledger.catalog.categories.clear();
        ledger.catalog.table_types.clear();
        assert_eq!(
            (
                find_sales_by_category(&ledger.conn, &ledger.catalog, date(0), date(0))
                    .unwrap()
                    .iter()
                    .map(|row| (row.name.clone(), row.qty))
                    .collect::<Vec<_>>(),
                find_sales_by_table_type(&ledger.conn, &ledger.catalog, date(0), date(0))
                    .unwrap()
                    .iter()
                    .map(|row| (row.name.clone(), row.qty))
                    .collect::<Vec<_>>(),
            ),
            (
                vec![(String::from(UNKNOWN_NAME), 12)],
                vec![(String::from(UNKNOWN_NAME), 3)]
            )
        );
    }
}
