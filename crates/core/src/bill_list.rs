use serde::{Deserialize, Serialize};

use crate::ids::{Id, UtcMs};
use crate::list::{Page, QueryString, page_number};
use crate::money::Vnd;
use crate::ops::PayMethod;
use crate::state::Bill;

pub const MAX_BILL_REASON_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillStatusFilter {
    #[default]
    All,
    Paid,
    Cancelled,
}

impl BillStatusFilter {
    pub fn name(self) -> &'static str {
        match self {
            BillStatusFilter::All => "all",
            BillStatusFilter::Paid => "paid",
            BillStatusFilter::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BillFilter {
    pub from: Option<UtcMs>,
    pub to: Option<UtcMs>,
    pub staff: Option<Id>,
    pub promotion: Option<Id>,
    pub table: Option<Id>,
    pub no: Option<i64>,
    pub status: BillStatusFilter,
    pub page: u32,
}

impl BillFilter {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add_some("from", self.from.map(|at| at.0))
            .add_some("to", self.to.map(|at| at.0))
            .add_some("staff", self.staff.as_ref())
            .add_some("promotion", self.promotion.as_ref())
            .add_some("table", self.table.as_ref())
            .add_some("no", self.no)
            .add("status", self.status.name())
            .add("page", page_number(self.page))
            .render()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillCancellation {
    pub reason: String,
    pub by_name: String,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillRow {
    pub id: Id,
    pub bill_no: Option<i64>,
    pub provisional_code: String,
    pub paid_at: UtcMs,
    pub table_name: String,
    pub customer_name: Option<String>,
    pub cashier_name: String,
    pub promotion_name: Option<String>,
    pub method: PayMethod,
    pub total_game: Vnd,
    pub total_product: Vnd,
    pub discount: Vnd,
    pub total: Vnd,
    pub cancellation: Option<BillCancellation>,
}

impl BillRow {
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_some()
    }

    pub fn describe_number(&self) -> String {
        self.bill_no.map_or_else(
            || self.provisional_code.clone(),
            |bill_no| bill_no.to_string(),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BillTotals {
    pub count: u64,
    pub total_game: Vnd,
    pub total_product: Vnd,
    pub discount: Vnd,
    pub total: Vnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillList {
    pub page: Page<BillRow>,
    pub totals: BillTotals,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillDetail {
    pub row: BillRow,
    pub bill: Bill,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillReason {
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bill_no: Option<i64>, cancellation: Option<BillCancellation>) -> BillRow {
        BillRow {
            id: Id::from("b-1"),
            bill_no,
            provisional_code: String::from("9c0d-4"),
            paid_at: UtcMs(0),
            table_name: String::from("Bàn 1"),
            customer_name: None,
            cashier_name: String::from("Thu ngân 1"),
            promotion_name: None,
            method: PayMethod::Cash,
            total_game: 0,
            total_product: 0,
            discount: 0,
            total: 0,
            cancellation,
        }
    }

    #[test]
    fn a_filter_writes_only_what_it_sets_plus_its_status_and_page() {
        assert_eq!(BillFilter::default().to_query(), "?status=all&page=1");
        assert_eq!(
            BillFilter {
                from: Some(UtcMs(1_000)),
                to: Some(UtcMs(2_000)),
                staff: Some(Id::from("staff 1")),
                promotion: Some(Id::from("promo-1")),
                table: Some(Id::from("table-1")),
                no: Some(12),
                status: BillStatusFilter::Cancelled,
                page: 3,
            }
            .to_query(),
            "?from=1000&to=2000&staff=staff%201&promotion=promo-1&table=table-1&no=12\
             &status=cancelled&page=3"
        );
    }

    #[test]
    fn a_row_shows_its_number_once_the_server_gave_one_else_its_provisional_code() {
        assert_eq!(
            [row(Some(7), None), row(None, None)].map(|row| row.describe_number()),
            [String::from("7"), String::from("9c0d-4")]
        );
    }

    #[test]
    fn a_row_with_a_cancellation_is_cancelled() {
        let cancellation = BillCancellation {
            reason: String::from("Nhập nhầm"),
            by_name: String::from("Chủ quán"),
            at: UtcMs(5),
        };
        assert_eq!(
            [row(Some(7), None), row(Some(7), Some(cancellation))].map(|row| row.is_cancelled()),
            [false, true]
        );
    }
}
