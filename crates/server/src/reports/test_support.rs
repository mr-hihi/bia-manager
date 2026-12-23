use bia_core::catalog::Catalog;
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::money::Vnd;
use bia_core::ops::{Op, PayBill, PayMethod, ReturnItem, SetDiscounts};
use bia_core::state::{BillStatus, SalesState};
use bia_core::sync::OpStatus;
use bia_core::testkit::{self, ids, sample_catalog};
use chrono::{NaiveDate, TimeDelta};
use rusqlite::Connection;

use crate::store::ops;
use crate::store::sales::{save_bill, save_session};
use crate::store::test_db::migrated_connection;

const DEVICE: &str = "dev-a";
const BASE_YEAR: i32 = 2026;
const BASE_MONTH: u32 = 12;
const BASE_DAY: u32 = 12;

pub fn date(day_offset: i64) -> NaiveDate {
    NaiveDate::from_ymd_opt(BASE_YEAR, BASE_MONTH, BASE_DAY).unwrap() + TimeDelta::days(day_offset)
}

pub fn on_day(day_offset: i64, hour: u16, minute: u16) -> UtcMs {
    LocalClock::default().from_local(date(day_offset), hour * 60 + minute)
}

pub struct ItemReturn<'a> {
    product: &'a str,
    qty: i32,
    staff: &'a str,
}

impl<'a> ItemReturn<'a> {
    pub fn new(product: &'a str, qty: i32) -> ItemReturn<'a> {
        ItemReturn {
            product,
            qty,
            staff: ids::CASHIER,
        }
    }

    pub fn by(self, staff: &'a str) -> ItemReturn<'a> {
        ItemReturn { staff, ..self }
    }
}

pub struct Sale<'a> {
    session: &'a str,
    table: &'a str,
    items: &'a [(&'a str, i32)],
    returns: &'a [ItemReturn<'a>],
    paid_at: UtcMs,
    method: PayMethod,
    staff: &'a str,
    cashier: &'a str,
    promotion: Option<&'a str>,
}

impl<'a> Sale<'a> {
    pub fn new(session: &'a str, paid_at: UtcMs) -> Sale<'a> {
        Sale {
            session,
            table: ids::TABLE_1,
            items: &[(ids::WATER, 2)],
            returns: &[],
            paid_at,
            method: PayMethod::Cash,
            staff: ids::CASHIER,
            cashier: ids::CASHIER,
            promotion: None,
        }
    }

    pub fn served_by(self, staff: &'a str) -> Sale<'a> {
        Sale { staff, ..self }
    }

    pub fn paid_by(self, cashier: &'a str) -> Sale<'a> {
        Sale { cashier, ..self }
    }

    pub fn with_returns(self, returns: &'a [ItemReturn<'a>]) -> Sale<'a> {
        Sale { returns, ..self }
    }

    pub fn on_table(self, table: &'a str) -> Sale<'a> {
        Sale { table, ..self }
    }

    pub fn with_items(self, items: &'a [(&'a str, i32)]) -> Sale<'a> {
        Sale { items, ..self }
    }

    pub fn by_transfer(self) -> Sale<'a> {
        Sale {
            method: PayMethod::Transfer,
            ..self
        }
    }

    pub fn with_promotion(self, promotion: &'a str) -> Sale<'a> {
        Sale {
            promotion: Some(promotion),
            ..self
        }
    }
}

pub struct Ledger {
    pub conn: Connection,
    pub catalog: Catalog,
    pub state: SalesState,
    seq: u64,
}

impl Ledger {
    pub fn new() -> Ledger {
        Ledger {
            conn: migrated_connection(),
            catalog: sample_catalog(),
            state: SalesState::default(),
            seq: 0,
        }
    }

    pub fn apply_as(&mut self, staff: &str, op: Op) -> &mut Ledger {
        self.seq += 1;
        let env = testkit::env(DEVICE, self.seq, staff, op);
        let (status, reason) = match self.state.apply(&env, &self.catalog) {
            Ok(applied) if applied.flags.is_empty() => (OpStatus::Applied, None),
            Ok(_) => (OpStatus::Flagged, None),
            Err(error) => (OpStatus::Rejected, Some(error.to_string())),
        };
        let tx = self.conn.transaction().unwrap();
        ops::insert(&tx, &env, status, reason.as_deref()).unwrap();
        tx.commit().unwrap();
        self
    }

    pub fn apply(&mut self, op: Op) -> &mut Ledger {
        self.apply_as(ids::CASHIER, op)
    }

    pub fn sell(&mut self, sale: Sale) -> &mut Ledger {
        let opened = sale.paid_at.minus_hours(1);
        let open = testkit::open_table(&self.catalog, sale.session, sale.table, opened);
        let items = testkit::add_items(
            &self.catalog,
            sale.session,
            sale.items,
            opened.plus_minutes(5),
        );
        self.apply_as(sale.staff, open).apply_as(sale.staff, items);
        if let Some(promotion) = sale.promotion {
            let discounts = Op::SetDiscounts(SetDiscounts {
                session_id: Id::from(sale.session),
                customer_id: None,
                promotion_id: Some(Id::from(promotion)),
                manual: None,
                at: opened.plus_minutes(6),
            });
            self.apply_as(sale.staff, discounts);
        }
        for (position, item_return) in (0_u32..).zip(sale.returns) {
            self.return_item(
                sale.session,
                item_return,
                opened.plus_minutes(10 + position),
            );
        }
        let Op::PayBill(cash_payment) =
            testkit::pay_cash(&self.state, &self.catalog, sale.session, sale.paid_at)
        else {
            unreachable!("pay_cash builds a payment");
        };
        let payment = Op::PayBill(PayBill {
            method: sale.method,
            ..cash_payment
        });
        self.apply_as(sale.cashier, payment)
    }

    pub fn return_item(
        &mut self,
        session: &str,
        item_return: &ItemReturn,
        at: UtcMs,
    ) -> &mut Ledger {
        let line_id = self.state.sessions[&Id::from(session)]
            .lines
            .iter()
            .find(|line| line.product_id.as_str() == item_return.product)
            .map(|line| line.id.clone())
            .unwrap();
        let op = Op::ReturnItem(ReturnItem {
            session_id: Id::from(session),
            line_id,
            return_id: Id::from(format!("{session}-return-{}", self.seq + 1)),
            qty: item_return.qty,
            at,
        });
        self.apply_as(item_return.staff, op)
    }

    pub fn cancel(&mut self, session: &str) -> &mut Ledger {
        let bill = self.bill_of_mut(session);
        bill.status = BillStatus::Cancelled {
            reason: String::from("Nhập nhầm"),
            by: Id::from(ids::DIRECTOR),
            at: bill.paid_at,
        };
        self
    }

    pub fn set_total(&mut self, session: &str, total: Vnd) -> &mut Ledger {
        self.bill_of_mut(session).draft.total = total;
        self
    }

    pub fn paid_total(&self, session: &str) -> Vnd {
        self.state
            .bills
            .values()
            .find(|bill| bill.session_id == Id::from(session))
            .map(|bill| bill.draft.total)
            .unwrap()
    }

    pub fn save(&mut self) -> &mut Ledger {
        let clock = self.catalog.clock();
        let tx = self.conn.transaction().unwrap();
        for session in self.state.sessions.values() {
            save_session(&tx, session).unwrap();
        }
        for bill in self.state.bills.values_mut() {
            save_bill(&tx, bill, &clock).unwrap();
        }
        tx.commit().unwrap();
        self
    }

    fn bill_of_mut(&mut self, session: &str) -> &mut bia_core::state::Bill {
        self.state
            .bills
            .values_mut()
            .find(|bill| bill.session_id == Id::from(session))
            .unwrap()
    }
}
