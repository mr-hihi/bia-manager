use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::bill_list::BillRow;
use crate::clock::{Period, PeriodKind};
use crate::ids::{Id, UtcMs};
use crate::list::QueryString;
use crate::money::Vnd;

const DATE_FORMAT: &str = "%d/%m/%Y";

pub const MAX_PERIOD_OFFSET: i32 = 1_000;
pub const REVENUE_PERIOD_KINDS: [PeriodKind; 3] =
    [PeriodKind::Week, PeriodKind::Month, PeriodKind::Quarter];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Totals {
    pub gross: Vnd,
    pub game: Vnd,
    pub product: Vnd,
    pub discount_game: Vnd,
    pub discount_product: Vnd,
    pub rounding: Vnd,
    pub received: Vnd,
    pub cash: Vnd,
    pub transfer: Vnd,
    pub bill_count: i64,
    pub zero_bills: i64,
    #[serde(default)]
    pub purchases: Vnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameAmount {
    pub name: String,
    pub qty: i64,
    pub amount: Vnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayRow {
    pub day: NaiveDate,
    pub game: Vnd,
    pub product: Vnd,
}

impl DayRow {
    pub fn describe_day(&self) -> String {
        self.day.format("%d/%m").to_string()
    }
}

pub fn describe_date_range(from: NaiveDate, to: NaiveDate) -> String {
    let first = from.format(DATE_FORMAT);
    if from == to {
        return first.to_string();
    }
    format!("{first} – {}", to.format(DATE_FORMAT))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dashboard {
    pub today: Totals,
    pub yesterday: Totals,
    pub expected: Vnd,
    pub playing: i64,
    pub tables_active: i64,
    pub last7: Vec<DayRow>,
    pub recent: Vec<BillRow>,
    pub top_products: Vec<NameAmount>,
    pub top_promotions: Vec<NameAmount>,
    pub by_category: Vec<NameAmount>,
    pub returns_today: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevenueQuery {
    pub kind: PeriodKind,
    #[serde(default)]
    pub offset: i32,
}

impl RevenueQuery {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add("kind", self.kind.name())
            .add("offset", self.offset)
            .render()
    }

    pub fn resolve_period(&self, today: NaiveDate) -> Option<Period> {
        let is_reportable = REVENUE_PERIOD_KINDS.contains(&self.kind)
            && (-MAX_PERIOD_OFFSET..=MAX_PERIOD_OFFSET).contains(&self.offset);
        is_reportable.then(|| Period::containing(self.kind, today).shift(self.offset))
    }

    pub fn describe_period(&self, today: NaiveDate) -> Option<String> {
        self.resolve_period(today).map(|period| {
            let (from, to) = period.bounds();
            describe_date_range(from, to)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevenueReport {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub totals: Totals,
    pub previous: Totals,
    pub by_day: Vec<DayRow>,
    pub by_table_type: Vec<NameAmount>,
    pub by_category: Vec<NameAmount>,
    pub top_promotions: Vec<NameAmount>,
    pub zero_bill_ids: Vec<Id>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KpiFilter {
    pub from: NaiveDate,
    pub to: NaiveDate,
    #[serde(default)]
    pub staff: Option<Id>,
    #[serde(default)]
    pub category: Option<Id>,
    #[serde(default)]
    pub print_area: Option<String>,
    #[serde(default)]
    pub product: Option<Id>,
}

impl KpiFilter {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add("from", self.from)
            .add("to", self.to)
            .add_some("staff", self.staff.as_ref())
            .add_some("category", self.category.as_ref())
            .add_some("print_area", self.print_area.as_deref())
            .add_some("product", self.product.as_ref())
            .render()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KpiRow {
    pub ordered_at: UtcMs,
    pub table: String,
    pub customer: Option<String>,
    pub ordered_by: String,
    pub product: String,
    pub qty: i32,
    pub unit_price: Vnd,
    pub amount: Vnd,
    pub cashier: String,
    pub paid_at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KpiReport {
    pub rows: Vec<KpiRow>,
    pub total_qty: i64,
    pub total_amount: Vnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnFilter {
    pub from: NaiveDate,
    pub to: NaiveDate,
    #[serde(default)]
    pub staff: Option<Id>,
    #[serde(default)]
    pub category: Option<Id>,
    #[serde(default)]
    pub print_area: Option<String>,
}

impl ReturnFilter {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add("from", self.from)
            .add("to", self.to)
            .add_some("staff", self.staff.as_ref())
            .add_some("category", self.category.as_ref())
            .add_some("print_area", self.print_area.as_deref())
            .render()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnRow {
    pub at: UtcMs,
    pub table: String,
    pub product: String,
    pub category: String,
    pub print_area: String,
    pub qty: i32,
    pub staff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnReport {
    pub rows: Vec<ReturnRow>,
    pub count: i64,
    pub total_qty: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn query(kind: PeriodKind, offset: i32) -> RevenueQuery {
        RevenueQuery { kind, offset }
    }

    #[test]
    fn a_revenue_query_writes_its_kind_and_offset() {
        assert_eq!(
            query(PeriodKind::Quarter, -2).to_query(),
            "?kind=quarter&offset=-2"
        );
    }

    #[test]
    fn a_week_month_or_quarter_resolves_to_the_period_shifted_from_today() {
        let today = date(2026, 12, 12);
        assert_eq!(
            [
                query(PeriodKind::Week, 0),
                query(PeriodKind::Week, -1),
                query(PeriodKind::Month, 1),
                query(PeriodKind::Quarter, 0),
            ]
            .map(|query| query.resolve_period(today)),
            [
                Some(Period::Week(date(2026, 12, 7))),
                Some(Period::Week(date(2026, 11, 30))),
                Some(Period::Month(2027, 1)),
                Some(Period::Quarter(2026, 4)),
            ]
        );
    }

    #[test]
    fn a_day_half_or_year_and_a_far_offset_do_not_resolve() {
        let today = date(2026, 12, 12);
        assert_eq!(
            [
                query(PeriodKind::Day, 0),
                query(PeriodKind::Half, 0),
                query(PeriodKind::Year, 0),
                query(PeriodKind::Week, MAX_PERIOD_OFFSET + 1),
                query(PeriodKind::Month, i32::MIN),
            ]
            .map(|query| query.resolve_period(today)),
            [None; 5]
        );
    }

    #[test]
    fn the_offset_is_optional_in_a_serialized_query() {
        assert_eq!(
            serde_json::from_str::<RevenueQuery>("{\"kind\":\"month\"}").unwrap(),
            query(PeriodKind::Month, 0)
        );
    }

    #[test]
    fn a_period_reads_as_its_first_and_last_day_or_one_day() {
        let today = date(2026, 12, 12);
        assert_eq!(
            [
                query(PeriodKind::Week, 0).describe_period(today),
                query(PeriodKind::Month, -1).describe_period(today),
                query(PeriodKind::Day, 0).describe_period(today),
            ],
            [
                Some(String::from("07/12/2026 – 13/12/2026")),
                Some(String::from("01/11/2026 – 30/11/2026")),
                None
            ]
        );
        assert_eq!(describe_date_range(today, today), "12/12/2026");
    }

    #[test]
    fn a_day_row_reads_as_day_and_month() {
        let row = DayRow {
            day: date(2026, 12, 3),
            game: 0,
            product: 0,
        };
        assert_eq!(row.describe_day(), "03/12");
    }

    fn kpi_filter(staff: Option<&str>, print_area: Option<&str>) -> KpiFilter {
        KpiFilter {
            from: date(2026, 12, 1),
            to: date(2026, 12, 12),
            staff: staff.map(Id::from),
            category: None,
            print_area: print_area.map(str::to_owned),
            product: Some(Id::from("prod-1")),
        }
    }

    #[test]
    fn a_kpi_filter_writes_only_the_filters_that_are_set() {
        assert_eq!(
            [
                kpi_filter(None, None).to_query(),
                kpi_filter(Some("staff-1"), Some("Quầy bar")).to_query(),
            ],
            [
                "?from=2026-12-01&to=2026-12-12&product=prod-1".to_owned(),
                "?from=2026-12-01&to=2026-12-12&staff=staff-1&print_area=Qu%E1%BA%A7y%20bar&product=prod-1"
                    .to_owned(),
            ]
        );
    }

    #[test]
    fn a_return_filter_writes_its_range_and_the_filters_that_are_set() {
        let filter = ReturnFilter {
            from: date(2026, 12, 1),
            to: date(2026, 12, 12),
            staff: Some(Id::from("staff-1")),
            category: Some(Id::from("cat-1")),
            print_area: None,
        };
        assert_eq!(
            filter.to_query(),
            "?from=2026-12-01&to=2026-12-12&staff=staff-1&category=cat-1"
        );
    }
}
