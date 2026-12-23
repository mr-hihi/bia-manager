use std::collections::BTreeMap;

use bia_core::bill_list::{
    BillCancellation, BillDetail, BillFilter, BillList, BillRow, BillStatusFilter, BillTotals,
};
use bia_core::catalog::TaxGroup;
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::list::{PAGE_SIZE, Page, page_number, page_offset};
use bia_core::money::Vnd;
use bia_core::state::{Bill, BillStatus, SalesState, Session, SessionStatus};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, Transaction, named_params, params};

use super::bookings::find_hot_bookings;
use super::{
    get_count, get_id, parse_enum_column, parse_json_column, to_enum_column, to_json_column,
};
use crate::error::ApiResult;

pub(super) const BILL_ROW_COLUMNS: &str = "b.id, b.bill_no, b.provisional_code, b.paid_at, \
     COALESCE(t.name, b.table_id), c.name, COALESCE(s.name, b.cashier_id), p.name, b.method, \
     b.total_game, b.total_product, b.discount_game + b.discount_product, b.total, \
     b.cancel_reason, COALESCE(cs.name, b.cancelled_by), b.cancelled_at";
pub(super) const BILL_ROW_SOURCE: &str = "bills b \
     LEFT JOIN tables t ON t.id = b.table_id \
     LEFT JOIN staff s ON s.id = b.cashier_id \
     LEFT JOIN staff cs ON cs.id = b.cancelled_by \
     LEFT JOIN customers c ON c.id = b.customer_id \
     LEFT JOIN promotions p ON p.id = b.promotion_id";
const BILL_FILTER: &str = "(:from IS NULL OR b.paid_at >= :from) \
     AND (:to IS NULL OR b.paid_at < :to) \
     AND (:staff IS NULL OR b.cashier_id = :staff) \
     AND (:promotion IS NULL OR b.promotion_id = :promotion) \
     AND (:table IS NULL OR b.table_id = :table) \
     AND (:no IS NULL OR b.bill_no = :no) \
     AND (:status IS NULL OR b.status = :status)";
const BILL_DATA_COLUMN: usize = 16;

pub mod bill_statuses {
    pub const PAID: &str = "paid";
    pub const CANCELLED: &str = "cancelled";
}

pub mod line_kinds {
    pub const PLAY: &str = "play";
    pub const ITEM: &str = "item";
}

pub const PLAY_LINE_NAME: &str = "Tiền giờ";
pub const PLAY_LINE_UNIT: &str = "phút";

pub fn save_session(tx: &Transaction, session: &Session) -> ApiResult<()> {
    tx.execute(
        "INSERT INTO sessions (id, table_id, status, opened_at, updated_at, data) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT (id) DO UPDATE SET table_id = excluded.table_id, status = excluded.status, \
         opened_at = excluded.opened_at, updated_at = excluded.updated_at, data = excluded.data",
        params![
            session.id.as_str(),
            session.table_id.as_str(),
            to_enum_column(&session.status)?,
            session.opened_at.0,
            session.updated_at.0,
            to_json_column(session)?,
        ],
    )?;
    Ok(())
}

pub fn save_bill(tx: &Transaction, bill: &mut Bill, clock: &LocalClock) -> ApiResult<i64> {
    let bill_no = match bill.bill_no {
        Some(bill_no) => bill_no,
        None => tx.query_row(
            "SELECT COALESCE(MAX(bill_no), 0) + 1 FROM bills",
            [],
            |row| row.get(0),
        )?,
    };
    bill.bill_no = Some(bill_no);
    upsert_bill_row(tx, bill, clock)?;
    replace_bill_lines(tx, bill)?;
    Ok(bill_no)
}

pub fn load_hot(conn: &Connection, since: UtcMs) -> ApiResult<SalesState> {
    let paid = to_enum_column(&SessionStatus::Paid)?;
    let sessions: Vec<Session> = find_json_rows(
        conn,
        "SELECT data FROM sessions WHERE status != ?1 OR updated_at >= ?2",
        params![paid, since.0],
    )?;
    let bills: Vec<Bill> = find_json_rows(
        conn,
        "SELECT data FROM bills WHERE paid_at >= ?2 OR session_id IN \
         (SELECT id FROM sessions WHERE status != ?1 OR updated_at >= ?2)",
        params![paid, since.0],
    )?;
    Ok(SalesState {
        sessions: sessions
            .into_iter()
            .map(|session| (session.id.clone(), session))
            .collect(),
        bills: bills
            .into_iter()
            .map(|bill| (bill.id.clone(), bill))
            .collect(),
        bookings: find_hot_bookings(conn, since)?
            .into_iter()
            .map(|booking| (booking.id.clone(), booking))
            .collect(),
    })
}

pub fn load_session(conn: &Connection, id: &Id) -> ApiResult<Option<(Session, Vec<Bill>)>> {
    let session: Option<Session> = conn
        .query_row(
            "SELECT data FROM sessions WHERE id = ?1",
            [id.as_str()],
            |row| parse_json_column(row, 0),
        )
        .optional()?;
    let Some(session) = session else {
        return Ok(None);
    };
    let bills = find_json_rows(
        conn,
        "SELECT data FROM bills WHERE session_id = ?1 ORDER BY paid_at, rowid",
        [id.as_str()],
    )?;
    Ok(Some((session, bills)))
}

pub fn find_bill(conn: &Connection, id: &Id) -> ApiResult<Option<Bill>> {
    Ok(conn
        .query_row(
            "SELECT data FROM bills WHERE id = ?1",
            [id.as_str()],
            |row| parse_json_column(row, 0),
        )
        .optional()?)
}

pub fn find_spent_by_customer(conn: &Connection) -> ApiResult<BTreeMap<Id, Vnd>> {
    let mut statement = conn.prepare(
        "SELECT customer_id, SUM(total) FROM bills \
         WHERE status = ?1 AND customer_id IS NOT NULL GROUP BY customer_id",
    )?;
    let spent = statement
        .query_map([bill_statuses::PAID], |row| {
            Ok((get_id(row, 0)?, row.get::<_, Vnd>(1)?))
        })?
        .collect::<rusqlite::Result<BTreeMap<Id, Vnd>>>()?;
    Ok(spent)
}

pub fn find_bill_list(conn: &Connection, filter: &BillFilter) -> ApiResult<BillList> {
    let bound = BoundBillFilter::new(filter);
    let page = page_number(filter.page);
    let offset = i64::try_from(page_offset(page)).unwrap_or(i64::MAX);
    let rows = find_bill_rows(conn, &bound, i64::from(PAGE_SIZE), offset)?;
    let paid = bill_statuses::PAID;
    let mut total_params = bound.named();
    total_params.push((":paid", &paid));
    let (total, totals) = conn.query_row(
        &format!(
            "SELECT COUNT(*), \
             COALESCE(SUM(CASE WHEN b.status = :paid THEN 1 ELSE 0 END), 0), \
             COALESCE(SUM(CASE WHEN b.status = :paid THEN b.total_game ELSE 0 END), 0), \
             COALESCE(SUM(CASE WHEN b.status = :paid THEN b.total_product ELSE 0 END), 0), \
             COALESCE(SUM(CASE WHEN b.status = :paid \
                 THEN b.discount_game + b.discount_product ELSE 0 END), 0), \
             COALESCE(SUM(CASE WHEN b.status = :paid THEN b.total ELSE 0 END), 0) \
             FROM bills b WHERE {BILL_FILTER}"
        ),
        total_params.as_slice(),
        |row| {
            Ok((
                get_count(row, 0)?,
                BillTotals {
                    count: get_count(row, 1)?,
                    total_game: row.get(2)?,
                    total_product: row.get(3)?,
                    discount: row.get(4)?,
                    total: row.get(5)?,
                },
            ))
        },
    )?;
    Ok(BillList {
        page: Page { rows, total, page },
        totals,
    })
}

pub fn find_recent_paid_bills(conn: &Connection, limit: u32) -> ApiResult<Vec<BillRow>> {
    let filter = BillFilter {
        status: BillStatusFilter::Paid,
        ..BillFilter::default()
    };
    find_bill_rows(conn, &BoundBillFilter::new(&filter), i64::from(limit), 0)
}

fn find_bill_rows(
    conn: &Connection,
    bound: &BoundBillFilter,
    limit: i64,
    offset: i64,
) -> ApiResult<Vec<BillRow>> {
    let mut page_params = bound.named();
    page_params.push((":limit", &limit));
    page_params.push((":offset", &offset));
    let rows = conn
        .prepare(&format!(
            "SELECT {BILL_ROW_COLUMNS} FROM {BILL_ROW_SOURCE} WHERE {BILL_FILTER} \
             ORDER BY b.paid_at DESC, b.rowid DESC LIMIT :limit OFFSET :offset"
        ))?
        .query_map(page_params.as_slice(), row_to_bill_row)?
        .collect::<rusqlite::Result<Vec<BillRow>>>()?;
    Ok(rows)
}

pub fn find_bill_detail(conn: &Connection, id: &Id) -> ApiResult<Option<BillDetail>> {
    Ok(conn
        .query_row(
            &format!("SELECT {BILL_ROW_COLUMNS}, b.data FROM {BILL_ROW_SOURCE} WHERE b.id = ?1"),
            [id.as_str()],
            |row| {
                Ok(BillDetail {
                    row: row_to_bill_row(row)?,
                    bill: parse_json_column(row, BILL_DATA_COLUMN)?,
                })
            },
        )
        .optional()?)
}

struct BoundBillFilter {
    values: [(&'static str, Value); 7],
}

impl BoundBillFilter {
    fn new(filter: &BillFilter) -> BoundBillFilter {
        let status = match filter.status {
            BillStatusFilter::All => None,
            BillStatusFilter::Paid => Some(bill_statuses::PAID),
            BillStatusFilter::Cancelled => Some(bill_statuses::CANCELLED),
        };
        let id_text = |id: &Option<Id>| id.as_ref().map(|id| id.as_str().to_owned());
        BoundBillFilter {
            values: [
                (":from", filter.from.map(|at| at.0).into()),
                (":to", filter.to.map(|at| at.0).into()),
                (":staff", id_text(&filter.staff).into()),
                (":promotion", id_text(&filter.promotion).into()),
                (":table", id_text(&filter.table).into()),
                (":no", filter.no.into()),
                (":status", status.map(str::to_owned).into()),
            ],
        }
    }

    fn named(&self) -> Vec<(&str, &dyn ToSql)> {
        self.values
            .iter()
            .map(|(name, value)| (*name, value as &dyn ToSql))
            .collect()
    }
}

pub(super) fn row_to_bill_row(row: &Row) -> rusqlite::Result<BillRow> {
    let cancellation = row
        .get::<_, Option<String>>(13)?
        .zip(row.get::<_, Option<String>>(14)?)
        .zip(row.get::<_, Option<i64>>(15)?)
        .map(|((reason, by_name), at)| BillCancellation {
            reason,
            by_name,
            at: UtcMs(at),
        });
    Ok(BillRow {
        id: get_id(row, 0)?,
        bill_no: row.get(1)?,
        provisional_code: row.get(2)?,
        paid_at: UtcMs(row.get(3)?),
        table_name: row.get(4)?,
        customer_name: row.get(5)?,
        cashier_name: row.get(6)?,
        promotion_name: row.get(7)?,
        method: parse_enum_column(row, 8)?,
        total_game: row.get(9)?,
        total_product: row.get(10)?,
        discount: row.get(11)?,
        total: row.get(12)?,
        cancellation,
    })
}

fn upsert_bill_row(tx: &Transaction, bill: &Bill, clock: &LocalClock) -> ApiResult<()> {
    let draft = &bill.draft;
    let (status, cancel_reason, cancelled_by, cancelled_at) = match &bill.status {
        BillStatus::Paid => (bill_statuses::PAID, None, None, None),
        BillStatus::Cancelled { reason, by, at } => (
            bill_statuses::CANCELLED,
            Some(reason.as_str()),
            Some(by.as_str()),
            Some(at.0),
        ),
    };
    tx.execute(
        "INSERT INTO bills (id, bill_no, provisional_code, session_id, table_id, device_id, \
         cashier_id, method, paid_at, business_day, total_game, total_product, discount_game, \
         discount_product, fee, vat, rounding, total, tg_goods, tg_service, tg_linked, tg_other, \
         customer_id, promotion_id, status, cancel_reason, cancelled_by, cancelled_at, data) \
         VALUES (:id, :bill_no, :provisional_code, :session_id, :table_id, :device_id, \
         :cashier_id, :method, :paid_at, :business_day, :total_game, :total_product, \
         :discount_game, :discount_product, :fee, :vat, :rounding, :total, :tg_goods, \
         :tg_service, :tg_linked, :tg_other, :customer_id, :promotion_id, :status, \
         :cancel_reason, :cancelled_by, :cancelled_at, :data) \
         ON CONFLICT (id) DO UPDATE SET bill_no = excluded.bill_no, \
         provisional_code = excluded.provisional_code, session_id = excluded.session_id, \
         table_id = excluded.table_id, device_id = excluded.device_id, \
         cashier_id = excluded.cashier_id, method = excluded.method, paid_at = excluded.paid_at, \
         business_day = excluded.business_day, total_game = excluded.total_game, \
         total_product = excluded.total_product, discount_game = excluded.discount_game, \
         discount_product = excluded.discount_product, fee = excluded.fee, vat = excluded.vat, \
         rounding = excluded.rounding, total = excluded.total, tg_goods = excluded.tg_goods, \
         tg_service = excluded.tg_service, tg_linked = excluded.tg_linked, \
         tg_other = excluded.tg_other, customer_id = excluded.customer_id, \
         promotion_id = excluded.promotion_id, status = excluded.status, \
         cancel_reason = excluded.cancel_reason, cancelled_by = excluded.cancelled_by, \
         cancelled_at = excluded.cancelled_at, data = excluded.data",
        named_params! {
            ":id": bill.id.as_str(),
            ":bill_no": bill.bill_no,
            ":provisional_code": bill.provisional_code,
            ":session_id": bill.session_id.as_str(),
            ":table_id": bill.table_id.as_str(),
            ":device_id": bill.device_id.as_str(),
            ":cashier_id": bill.cashier_id.as_str(),
            ":method": to_enum_column(&bill.method)?,
            ":paid_at": bill.paid_at.0,
            ":business_day": clock.business_day(bill.paid_at).to_string(),
            ":total_game": draft.total_game,
            ":total_product": draft.total_product,
            ":discount_game": draft.discount_game,
            ":discount_product": draft.discount_product,
            ":fee": draft.fee_game + draft.fee_product,
            ":vat": draft.vat_game + draft.vat_product,
            ":rounding": draft.rounding,
            ":total": draft.total,
            ":tg_goods": draft.by_tax_group[TaxGroup::Goods.index()],
            ":tg_service": draft.by_tax_group[TaxGroup::Service.index()],
            ":tg_linked": draft.by_tax_group[TaxGroup::GoodsLinkedService.index()],
            ":tg_other": draft.by_tax_group[TaxGroup::Other.index()],
            ":customer_id": bill.customer_id.as_ref().map(Id::as_str),
            ":promotion_id": bill.promotion_id.as_ref().map(Id::as_str),
            ":status": status,
            ":cancel_reason": cancel_reason,
            ":cancelled_by": cancelled_by,
            ":cancelled_at": cancelled_at,
            ":data": to_json_column(bill)?,
        },
    )?;
    Ok(())
}

fn replace_bill_lines(tx: &Transaction, bill: &Bill) -> ApiResult<()> {
    tx.execute(
        "DELETE FROM bill_lines WHERE bill_id = ?1",
        [bill.id.as_str()],
    )?;
    let mut statement = tx.prepare(
        "INSERT INTO bill_lines (bill_id, kind, ref_id, product_id, category_id, name, unit, \
         qty, unit_price, amount, tax_group, ordered_by) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
    )?;
    let service = to_enum_column(&TaxGroup::Service)?;
    for play in &bill.draft.play_lines {
        statement.execute(params![
            bill.id.as_str(),
            line_kinds::PLAY,
            play.segment_id.as_str(),
            None::<&str>,
            None::<&str>,
            PLAY_LINE_NAME,
            PLAY_LINE_UNIT,
            play.minutes,
            0,
            play.amount,
            service,
            None::<&str>,
        ])?;
    }
    for item in &bill.draft.item_lines {
        statement.execute(params![
            bill.id.as_str(),
            line_kinds::ITEM,
            item.line_id.as_str(),
            item.product_id.as_str(),
            item.category_id.as_str(),
            item.name,
            item.unit,
            item.qty,
            item.unit_price,
            item.amount,
            to_enum_column(&item.tax_group)?,
            item.ordered_by.as_str(),
        ])?;
    }
    Ok(())
}

pub(super) fn find_json_rows<T: serde::de::DeserializeOwned>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> ApiResult<Vec<T>> {
    let mut statement = conn.prepare(sql)?;
    let rows = statement
        .query_map(params, |row| parse_json_column(row, 0))?
        .collect::<rusqlite::Result<Vec<T>>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::Catalog;
    use bia_core::ops::OpEnvelope;
    use bia_core::testkit::{self, ids, local_time, sample_catalog};
    use tempfile::TempDir;

    use super::*;
    use crate::db::Db;
    use crate::store::test_db::{migrated_connection, seed_staff};

    const SESSION: &str = "sess-a";
    const OLD_SESSION: &str = "sess-old";

    struct Sale {
        catalog: Catalog,
        state: SalesState,
        seq: u64,
    }

    impl Sale {
        fn new() -> Sale {
            Sale {
                catalog: sample_catalog(),
                state: SalesState::default(),
                seq: 0,
            }
        }

        fn apply(&mut self, op: bia_core::ops::Op) -> &mut Sale {
            self.seq += 1;
            let env: OpEnvelope = testkit::env("dev-a", self.seq, ids::CASHIER, op);
            self.state.apply(&env, &self.catalog).unwrap();
            self
        }

        fn open_with_water(&mut self, session: &str, at: UtcMs) -> &mut Sale {
            let open = testkit::open_table(&self.catalog, session, ids::TABLE_1, at);
            let water = testkit::add_items(&self.catalog, session, &[(ids::WATER, 2)], at);
            self.apply(open).apply(water)
        }

        fn pay(&mut self, session: &str, at: UtcMs) -> &mut Sale {
            let payment = testkit::pay_cash(&self.state, &self.catalog, session, at);
            self.apply(payment)
        }

        fn assign_customer(&mut self, session: &str, customer: &str) -> &mut Sale {
            self.apply(bia_core::ops::Op::SetDiscounts(
                bia_core::ops::SetDiscounts {
                    session_id: Id::from(session),
                    customer_id: Some(Id::from(customer)),
                    promotion_id: None,
                    manual: None,
                    at: local_time(14, 5),
                },
            ))
        }
    }

    fn spent_by_customer_after_four_sales() -> BTreeMap<Id, Vnd> {
        let mut conn = migrated_connection();
        let mut sale = Sale::new();
        sale.open_with_water("sess-a", local_time(14, 0))
            .assign_customer("sess-a", "k-1")
            .pay("sess-a", local_time(15, 0))
            .open_with_water("sess-b", local_time(14, 0))
            .assign_customer("sess-b", "k-1")
            .pay("sess-b", local_time(15, 0))
            .open_with_water("sess-c", local_time(14, 0))
            .assign_customer("sess-c", "k-2")
            .pay("sess-c", local_time(16, 0))
            .open_with_water("sess-d", local_time(14, 0))
            .pay("sess-d", local_time(15, 0));
        let cancelled = sale
            .state
            .bills
            .values_mut()
            .find(|bill| bill.session_id == Id::from("sess-b"))
            .unwrap();
        cancelled.status = BillStatus::Cancelled {
            reason: String::from("Nhập nhầm"),
            by: Id::from(ids::DIRECTOR),
            at: local_time(15, 30),
        };
        let clock = sale.catalog.clock();
        save_all(&mut conn, &mut sale.state, &clock);
        find_spent_by_customer(&conn).unwrap()
    }

    fn save_all(conn: &mut Connection, state: &mut SalesState, clock: &LocalClock) -> Vec<i64> {
        let tx = conn.transaction().unwrap();
        for session in state.sessions.values() {
            save_session(&tx, session).unwrap();
        }
        let bill_numbers = state
            .bills
            .values_mut()
            .map(|bill| save_bill(&tx, bill, clock).unwrap())
            .collect();
        tx.commit().unwrap();
        bill_numbers
    }

    fn two_paid_tables() -> Sale {
        let mut sale = Sale::new();
        sale.open_with_water(SESSION, local_time(14, 0))
            .pay(SESSION, local_time(15, 0))
            .open_with_water("sess-b", local_time(14, 30))
            .pay("sess-b", local_time(15, 30));
        sale
    }

    fn bill_numbers_saved_twice() -> (Vec<i64>, Vec<i64>, i64) {
        let mut conn = migrated_connection();
        let mut sale = two_paid_tables();
        let clock = sale.catalog.clock();
        let first = save_all(&mut conn, &mut sale.state, &clock);
        let second = save_all(&mut conn, &mut sale.state, &clock);
        let bill_rows = conn
            .query_row("SELECT COUNT(*) FROM bills", [], |row| row.get(0))
            .unwrap();
        (first, second, bill_rows)
    }

    type BillRowParts = (String, i64, i64, i64, i64, String, String);

    fn saved_bill_row() -> BillRowParts {
        let mut conn = migrated_connection();
        let mut sale = Sale::new();
        sale.open_with_water(SESSION, local_time(14, 0))
            .pay(SESSION, local_time(15, 1));
        let clock = sale.catalog.clock();
        save_all(&mut conn, &mut sale.state, &clock);
        conn.query_row(
            "SELECT business_day, total_game, total_product, total, tg_service + tg_linked, \
             status, method FROM bills",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )
        .unwrap()
    }

    type BillLineParts = (
        String,
        String,
        Option<String>,
        i64,
        i64,
        String,
        Option<String>,
    );

    fn saved_bill_lines(save_count: usize) -> Vec<BillLineParts> {
        let mut conn = migrated_connection();
        let mut sale = Sale::new();
        sale.open_with_water(SESSION, local_time(14, 0))
            .pay(SESSION, local_time(15, 1));
        let clock = sale.catalog.clock();
        for _ in 0..save_count {
            save_all(&mut conn, &mut sale.state, &clock);
        }
        let mut statement = conn
            .prepare(
                "SELECT kind, name, category_id, qty, amount, tax_group, ordered_by \
                 FROM bill_lines ORDER BY rowid",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }

    fn mixed_day() -> Sale {
        let mut sale = Sale::new();
        sale.open_with_water(OLD_SESSION, local_time(8, 0))
            .pay(OLD_SESSION, local_time(9, 0))
            .open_with_water(SESSION, local_time(14, 0))
            .pay(SESSION, local_time(15, 0))
            .open_with_water("sess-open", local_time(7, 0));
        sale
    }

    async fn state_saved_then_loaded_after_reopen(since: UtcMs) -> (SalesState, SalesState) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("bia.db");
        let sale = mixed_day();
        let clock = sale.catalog.clock();
        let mut state = sale.state;
        let db = Db::open(&path).unwrap();
        let saved = db
            .call(move |conn| {
                save_all(conn, &mut state, &clock);
                Ok(state)
            })
            .await
            .unwrap();
        drop(db);
        let reopened = Db::open(&path).unwrap();
        let loaded = reopened
            .call(move |conn| load_hot(conn, since))
            .await
            .unwrap();
        (saved, loaded)
    }

    fn loaded_session(id: &str) -> (Option<(Session, Vec<Bill>)>, SalesState) {
        let mut conn = migrated_connection();
        let mut sale = two_paid_tables();
        let clock = sale.catalog.clock();
        save_all(&mut conn, &mut sale.state, &clock);
        (load_session(&conn, &Id::from(id)).unwrap(), sale.state)
    }

    #[test]
    fn save_bill_numbers_new_bills_one_after_another() {
        let (first, _, _) = bill_numbers_saved_twice();
        assert_eq!(first, vec![1, 2]);
    }

    #[test]
    fn saving_a_bill_again_keeps_its_number_and_row() {
        let (first, second, bill_rows) = bill_numbers_saved_twice();
        assert_eq!(second, first);
        assert_eq!(bill_rows, 2);
    }

    #[test]
    fn save_bill_writes_the_totals_business_day_and_tax_groups() {
        assert_eq!(
            saved_bill_row(),
            (
                String::from("2026-12-12"),
                56_000,
                20_000,
                76_000,
                76_000,
                String::from("paid"),
                String::from("cash")
            )
        );
    }

    #[test]
    fn save_bill_writes_one_line_per_play_and_item_line() {
        assert_eq!(
            saved_bill_lines(1),
            vec![
                (
                    String::from("play"),
                    String::from("Tiền giờ"),
                    None,
                    61,
                    56_000,
                    String::from("service"),
                    None
                ),
                (
                    String::from("item"),
                    String::from("Nước suối"),
                    Some(String::from(ids::DRINKS)),
                    2,
                    20_000,
                    String::from("goods_linked_service"),
                    Some(String::from(ids::CASHIER))
                ),
            ]
        );
    }

    #[test]
    fn saving_a_bill_again_replaces_its_lines() {
        assert_eq!(saved_bill_lines(2), saved_bill_lines(1));
    }

    #[tokio::test]
    async fn load_hot_after_reopening_gives_back_the_saved_state() {
        let (saved, loaded) = state_saved_then_loaded_after_reopen(UtcMs(0)).await;
        assert_eq!(loaded, saved);
    }

    #[tokio::test]
    async fn load_hot_leaves_out_paid_sessions_and_their_bills_before_the_cutoff() {
        let (mut saved, loaded) = state_saved_then_loaded_after_reopen(local_time(12, 0)).await;
        saved.prune(local_time(12, 0));
        assert_eq!(loaded, saved);
        assert!(!loaded.sessions.contains_key(&Id::from(OLD_SESSION)));
        assert!(loaded.sessions.contains_key(&Id::from("sess-open")));
    }

    #[test]
    fn load_session_gives_the_session_with_its_bills() {
        let (loaded, state) = loaded_session(SESSION);
        let (session, bills) = loaded.unwrap();
        assert_eq!(session, state.sessions[&Id::from(SESSION)]);
        assert_eq!(bills, vec![state.bills[&session.bill_ids[0]].clone()]);
    }

    #[test]
    fn load_session_of_an_unknown_id_is_none() {
        assert_eq!(loaded_session("sess-404").0, None);
    }

    fn found_bill_of_session(session: &str) -> (Option<Bill>, Option<Bill>) {
        let mut conn = migrated_connection();
        let mut sale = two_paid_tables();
        let clock = sale.catalog.clock();
        save_all(&mut conn, &mut sale.state, &clock);
        let saved = sale
            .state
            .sessions
            .get(&Id::from(session))
            .and_then(|found| sale.state.bills.get(&found.bill_ids[0]))
            .cloned();
        let bill_id = saved
            .as_ref()
            .map_or_else(|| Id::from("bill-404"), |bill| bill.id.clone());
        (find_bill(&conn, &bill_id).unwrap(), saved)
    }

    #[test]
    fn find_bill_gives_the_saved_bill_with_its_number() {
        let (found, saved) = found_bill_of_session(SESSION);
        assert_eq!(found, saved);
        assert_eq!(found.and_then(|bill| bill.bill_no), Some(1));
    }

    #[test]
    fn find_bill_of_an_unknown_id_is_none() {
        assert_eq!(found_bill_of_session("sess-404").0, None);
    }

    #[test]
    fn find_spent_by_customer_adds_up_paid_bills_and_skips_cancelled_and_anonymous_ones() {
        assert_eq!(
            spent_by_customer_after_four_sales(),
            BTreeMap::from([(Id::from("k-1"), 76_000), (Id::from("k-2"), 131_000)])
        );
    }

    fn insert_shop_names(conn: &Connection, catalog: &Catalog) {
        seed_staff(conn, catalog);
        for table_type in &catalog.table_types {
            crate::store::catalog::insert_table_type(conn, table_type).unwrap();
        }
        for table in &catalog.tables {
            crate::store::catalog::insert_table(conn, table).unwrap();
        }
        for promotion in &catalog.promotions {
            crate::store::catalog::insert_promotion(conn, promotion).unwrap();
        }
    }

    struct ShopDay {
        conn: Connection,
        state: SalesState,
    }

    fn shop_day() -> ShopDay {
        let mut conn = migrated_connection();
        let mut sale = Sale::new();
        insert_shop_names(&conn, &sale.catalog);
        sale.open_with_water("sess-a", local_time(14, 0))
            .pay("sess-a", local_time(15, 0))
            .open_with_water("sess-b", local_time(14, 0))
            .pay("sess-b", local_time(16, 0))
            .open_with_water("sess-c", local_time(14, 0))
            .pay("sess-c", local_time(17, 0))
            .open_with_water("sess-d", local_time(14, 0))
            .pay("sess-d", local_time(18, 0));
        let mut state = sale.state;
        edit_bill(&mut state, "sess-b", |bill| {
            bill.table_id = Id::from(ids::TABLE_2);
            bill.promotion_id = Some(Id::from(ids::STUDENT_PROMOTION));
        });
        edit_bill(&mut state, "sess-c", |bill| {
            bill.cashier_id = Id::from(ids::DIRECTOR);
        });
        edit_bill(&mut state, "sess-d", |bill| {
            bill.status = BillStatus::Cancelled {
                reason: String::from("Nhập nhầm"),
                by: Id::from(ids::DIRECTOR),
                at: local_time(18, 30),
            };
        });
        save_all(&mut conn, &mut state, &sale.catalog.clock());
        ShopDay { conn, state }
    }

    fn edit_bill(state: &mut SalesState, session: &str, edit: impl FnOnce(&mut Bill)) {
        let bill = state
            .bills
            .values_mut()
            .find(|bill| bill.session_id == Id::from(session))
            .unwrap();
        edit(bill);
    }

    fn listed_bill_numbers(day: &ShopDay, filter: BillFilter) -> Vec<Option<i64>> {
        find_bill_list(&day.conn, &filter)
            .unwrap()
            .page
            .rows
            .iter()
            .map(|row| row.bill_no)
            .collect()
    }

    fn numbers(listed: &[i64]) -> Vec<Option<i64>> {
        listed.iter().copied().map(Some).collect()
    }

    #[test]
    fn find_bill_list_gives_every_bill_newest_first_with_names_and_the_cancellation() {
        let day = shop_day();
        let rows = find_bill_list(&day.conn, &BillFilter::default())
            .unwrap()
            .page
            .rows;
        assert_eq!(
            rows.iter().map(|row| row.bill_no).collect::<Vec<_>>(),
            numbers(&[4, 3, 2, 1])
        );
        assert_eq!(
            (
                rows[0].cancellation.clone(),
                rows[1].cashier_name.as_str(),
                rows[2].promotion_name.as_deref(),
                rows[2].table_name.as_str(),
                rows[3].promotion_name.as_deref()
            ),
            (
                Some(BillCancellation {
                    reason: String::from("Nhập nhầm"),
                    by_name: String::from("Chủ quán"),
                    at: local_time(18, 30),
                }),
                "Chủ quán",
                Some("Học Sinh"),
                "Bàn 2",
                None
            )
        );
    }

    #[test]
    fn find_bill_list_narrows_by_each_filter() {
        let day = shop_day();
        let filtered = |filter: BillFilter| listed_bill_numbers(&day, filter);
        assert_eq!(
            [
                filtered(BillFilter {
                    from: Some(local_time(16, 0)),
                    to: Some(local_time(18, 0)),
                    ..BillFilter::default()
                }),
                filtered(BillFilter {
                    staff: Some(Id::from(ids::DIRECTOR)),
                    ..BillFilter::default()
                }),
                filtered(BillFilter {
                    promotion: Some(Id::from(ids::STUDENT_PROMOTION)),
                    ..BillFilter::default()
                }),
                filtered(BillFilter {
                    table: Some(Id::from(ids::TABLE_2)),
                    ..BillFilter::default()
                }),
                filtered(BillFilter {
                    no: Some(1),
                    ..BillFilter::default()
                }),
                filtered(BillFilter {
                    status: BillStatusFilter::Cancelled,
                    ..BillFilter::default()
                }),
                filtered(BillFilter {
                    status: BillStatusFilter::Paid,
                    ..BillFilter::default()
                }),
            ],
            [
                numbers(&[3, 2]),
                numbers(&[3]),
                numbers(&[2]),
                numbers(&[2]),
                numbers(&[1]),
                numbers(&[4]),
                numbers(&[3, 2, 1]),
            ]
        );
    }

    #[test]
    fn find_bill_list_adds_up_the_paid_bills_only() {
        let day = shop_day();
        let paid: Vec<&Bill> = day
            .state
            .bills
            .values()
            .filter(|bill| bill.status == BillStatus::Paid)
            .collect();
        let expected = BillTotals {
            count: 3,
            total_game: paid.iter().map(|bill| bill.draft.total_game).sum(),
            total_product: paid.iter().map(|bill| bill.draft.total_product).sum(),
            discount: paid
                .iter()
                .map(|bill| bill.draft.discount_game + bill.draft.discount_product)
                .sum(),
            total: paid.iter().map(|bill| bill.draft.total).sum(),
        };
        let all = find_bill_list(&day.conn, &BillFilter::default()).unwrap();
        let cancelled_only = find_bill_list(
            &day.conn,
            &BillFilter {
                status: BillStatusFilter::Cancelled,
                ..BillFilter::default()
            },
        )
        .unwrap();
        assert_eq!(
            (all.totals, all.page.total, cancelled_only.totals),
            (expected, 4, BillTotals::default())
        );
    }

    fn fifty_one_paid_bills() -> ShopDay {
        let mut conn = migrated_connection();
        let mut sale = Sale::new();
        for index in 0..51 {
            let session = format!("sess-{index:02}");
            sale.open_with_water(&session, local_time(14, 0))
                .pay(&session, local_time(15, 0));
        }
        let mut state = sale.state;
        save_all(&mut conn, &mut state, &sale.catalog.clock());
        ShopDay { conn, state }
    }

    #[test]
    fn find_bill_list_pages_fifty_bills_at_a_time() {
        let day = fifty_one_paid_bills();
        let page_of = |page: u32| {
            let list = find_bill_list(
                &day.conn,
                &BillFilter {
                    page,
                    ..BillFilter::default()
                },
            )
            .unwrap();
            (list.page.rows.len(), list.page.total, list.page.page)
        };
        assert_eq!(
            [page_of(0), page_of(1), page_of(2), page_of(3)],
            [(50, 51, 1), (50, 51, 1), (1, 51, 2), (0, 51, 3)]
        );
    }

    #[test]
    fn find_bill_detail_gives_the_row_and_the_stored_bill() {
        let day = shop_day();
        let bill = day
            .state
            .bills
            .values()
            .find(|bill| bill.session_id == Id::from("sess-d"))
            .unwrap()
            .clone();
        let detail = find_bill_detail(&day.conn, &bill.id).unwrap().unwrap();
        assert_eq!(
            (detail.row.bill_no, detail.row.is_cancelled(), detail.bill),
            (Some(4), true, bill)
        );
    }

    #[test]
    fn find_bill_detail_of_an_unknown_id_is_none() {
        assert_eq!(
            find_bill_detail(&shop_day().conn, &Id::from("bill-404")).unwrap(),
            None
        );
    }
}
