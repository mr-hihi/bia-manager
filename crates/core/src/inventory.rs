use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::ids::{Id, UtcMs};
use crate::list::QueryString;
use crate::money::{Vnd, format_vnd};

pub const MAX_SUPPLIER_NAME_CHARS: usize = 100;
pub const MAX_SUPPLIER_PHONE_CHARS: usize = 20;
pub const MAX_SUPPLIER_ADDRESS_CHARS: usize = 200;
pub const MAX_SUPPLIER_NOTE_CHARS: usize = 300;
pub const MAX_DOC_NOTE_CHARS: usize = 300;
pub const MAX_DOC_LINES: usize = 200;
pub const MAX_LINE_QTY: f64 = 1_000_000.0;
pub const MAX_LINE_PRICE: Vnd = 1_000_000_000;
pub const SYSTEM_STAFF: &str = "system";

pub const MAX_STOCKTAKE_LINES: usize = 2_000;
pub const STOCKTAKE_CODE_PREFIX: &str = "KK";

const CODE_DATE_FORMAT: &str = "%Y%m%d";
const CODE_NUMBER_DIGITS: usize = 3;
const QTY_SCALE: f64 = 1_000.0;
const FIFO_EPSILON: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Supplier {
    pub id: Id,
    pub name: String,
    pub phone: String,
    pub address: String,
    pub note: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplierForm {
    pub name: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub note: String,
}

impl SupplierForm {
    pub fn into_supplier(self, id: Id) -> Supplier {
        Supplier {
            id,
            name: self.name,
            phone: self.phone,
            address: self.address,
            note: self.note,
            active: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warehouse {
    pub id: i32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    Opening,
    Purchase,
    Out,
}

impl DocKind {
    pub fn code_prefix(self) -> &'static str {
        match self {
            DocKind::Opening => "TD",
            DocKind::Purchase => "PN",
            DocKind::Out => "PX",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DocKind::Opening => "tồn đầu",
            DocKind::Purchase => "nhập",
            DocKind::Out => "xuất",
        }
    }
}

pub fn build_code_stem(prefix: &str, day: NaiveDate) -> String {
    format!("{prefix}-{}-", day.format(CODE_DATE_FORMAT))
}

pub fn build_code(prefix: &str, day: NaiveDate, number: u32) -> String {
    format!(
        "{}{number:0width$}",
        build_code_stem(prefix, day),
        width = CODE_NUMBER_DIGITS
    )
}

pub fn line_amount(qty: f64, price: Vnd) -> Vnd {
    (qty * price as f64).round() as Vnd
}

pub fn calculate_lines_total(lines: &[DocLineInput]) -> Vnd {
    lines
        .iter()
        .map(|line| line_amount(line.qty, line.price))
        .sum()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocLineInput {
    pub product_id: Id,
    #[serde(default)]
    pub unit: String,
    pub qty: f64,
    #[serde(default)]
    pub price: Vnd,
}

impl DocLineInput {
    fn describe_problem(&self) -> Option<String> {
        if !self.qty.is_finite() || self.qty <= 0.0 || self.qty > MAX_LINE_QTY {
            return Some(String::from(
                "Số lượng phải lớn hơn 0 và không quá 1.000.000",
            ));
        }
        if !(0..=MAX_LINE_PRICE).contains(&self.price) {
            return Some(String::from("Giá phải từ 0 đến 1.000.000.000 đ"));
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocInput {
    pub warehouse: i32,
    #[serde(default)]
    pub supplier_id: Option<Id>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub paid: bool,
    pub lines: Vec<DocLineInput>,
}

impl DocInput {
    pub fn describe_problem(&self) -> Option<String> {
        if self.lines.is_empty() {
            return Some(String::from("Vui lòng thêm ít nhất một dòng hàng"));
        }
        if self.lines.len() > MAX_DOC_LINES {
            return Some(format!("Phiếu tối đa {MAX_DOC_LINES} dòng"));
        }
        if self.note.chars().count() > MAX_DOC_NOTE_CHARS {
            return Some(format!("Ghi chú tối đa {MAX_DOC_NOTE_CHARS} ký tự"));
        }
        self.lines.iter().find_map(DocLineInput::describe_problem)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocLine {
    pub product_id: Id,
    pub name: String,
    pub unit: String,
    pub qty: f64,
    pub price: Vnd,
    pub amount: Vnd,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockDoc {
    pub id: Id,
    pub code: String,
    pub kind: DocKind,
    pub warehouse: i32,
    pub supplier_id: Option<Id>,
    pub supplier_name: Option<String>,
    pub at: UtcMs,
    pub business_day: NaiveDate,
    pub note: String,
    pub paid: bool,
    pub total: Vnd,
    pub created_by: String,
    pub lines: Vec<DocLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocFilter {
    pub from: NaiveDate,
    pub to: NaiveDate,
    #[serde(default)]
    pub supplier: Option<Id>,
    #[serde(default)]
    pub warehouse: Option<i32>,
}

impl DocFilter {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add("from", self.from)
            .add("to", self.to)
            .add_some("supplier", self.supplier.as_ref())
            .add_some("warehouse", self.warehouse)
            .render()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocList {
    pub rows: Vec<StockDoc>,
    pub count: i64,
    pub total: Vnd,
}

pub fn round_qty(qty: f64) -> f64 {
    (qty * QTY_SCALE).round() / QTY_SCALE
}

pub fn describe_qty(qty: f64) -> String {
    render_qty(qty, format_vnd)
}

pub fn format_qty_field(qty: f64) -> String {
    render_qty(qty, |whole| whole.to_string())
}

fn render_qty(qty: f64, render_whole: impl Fn(i64) -> String) -> String {
    let thousandths = (qty.abs() * QTY_SCALE).round() as i64;
    let sign = if qty < 0.0 && thousandths > 0 {
        "-"
    } else {
        ""
    };
    let mut text = format!("{sign}{}", render_whole(thousandths / 1_000));
    let fraction = thousandths % 1_000;
    if fraction > 0 {
        text.push(',');
        text.push_str(format!("{fraction:03}").trim_end_matches('0'));
    }
    text
}

pub fn parse_qty(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|qty| qty.is_finite())
}

pub fn fifo_value(qty: f64, purchases_newest_first: &[(f64, Vnd)], fallback: Vnd) -> (Vnd, bool) {
    if qty <= FIFO_EPSILON {
        return (0, false);
    }
    let mut remaining = qty;
    let mut value = 0.0;
    for &(lot_qty, lot_price) in purchases_newest_first {
        if remaining <= FIFO_EPSILON {
            break;
        }
        let taken = remaining.min(lot_qty.max(0.0));
        value += taken * lot_price as f64;
        remaining -= taken;
    }
    let is_estimated = remaining > FIFO_EPSILON;
    if is_estimated {
        value += remaining * fallback as f64;
    }
    (value.round() as Vnd, is_estimated)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockRow {
    pub product_id: Id,
    pub name: String,
    pub unit: String,
    pub opening: f64,
    pub purchased: f64,
    pub sold: f64,
    pub out: f64,
    pub adjusted: f64,
    pub closing: f64,
    pub value: Vnd,
    pub estimated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockQuery {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl StockQuery {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add("from", self.from)
            .add("to", self.to)
            .render()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StockSummary {
    pub in_stock: usize,
    pub value: Vnd,
    pub estimated: usize,
}

pub fn summarize_stock(rows: &[StockRow]) -> StockSummary {
    StockSummary {
        in_stock: rows.iter().filter(|row| row.closing > 0.0).count(),
        value: rows.iter().map(|row| row.value).sum(),
        estimated: rows.iter().filter(|row| row.estimated).count(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StocktakeStatus {
    Draft,
    Applied,
    Cancelled,
}

impl StocktakeStatus {
    pub fn label(self) -> &'static str {
        match self {
            StocktakeStatus::Draft => "Nháp",
            StocktakeStatus::Applied => "Đã áp dụng",
            StocktakeStatus::Cancelled => "Đã hủy",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StocktakeLine {
    pub product_id: Id,
    pub name: String,
    pub unit: String,
    pub system_qty: f64,
    pub counted_qty: Option<f64>,
    pub diff: f64,
}

impl StocktakeLine {
    pub fn set_count(&mut self, counted: Option<f64>) {
        self.counted_qty = counted;
        self.diff = counted.map_or(0.0, |qty| round_qty(qty - self.system_qty));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StocktakeTally {
    pub items: i64,
    pub short: f64,
    pub over: f64,
}

pub fn tally_stocktake(lines: &[StocktakeLine]) -> StocktakeTally {
    let counted = lines.iter().filter(|line| line.counted_qty.is_some());
    let (items, short, over) = counted.fold((0, 0.0, 0.0), |(items, short, over), line| {
        (
            items + 1,
            short + (-line.diff).max(0.0),
            over + line.diff.max(0.0),
        )
    });
    StocktakeTally {
        items,
        short: round_qty(short),
        over: round_qty(over),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StocktakeHead {
    pub id: Id,
    pub code: String,
    pub status: StocktakeStatus,
    pub period_start: Option<UtcMs>,
    pub period_end: UtcMs,
    pub created_by: String,
    pub created_at: UtcMs,
    pub applied_at: Option<UtcMs>,
    pub applied_by: Option<String>,
    pub total_items: i64,
    pub total_short: f64,
    pub total_over: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stocktake {
    #[serde(flatten)]
    pub head: StocktakeHead,
    pub lines: Vec<StocktakeLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountLine {
    pub product_id: Id,
    pub counted_qty: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountForm {
    pub lines: Vec<CountLine>,
}

impl CountForm {
    pub fn describe_problem(&self) -> Option<String> {
        if self.lines.len() > MAX_STOCKTAKE_LINES {
            return Some(format!("Phiếu tối đa {MAX_STOCKTAKE_LINES} dòng"));
        }
        self.lines
            .iter()
            .any(|line| {
                !line.counted_qty.is_finite() || !(0.0..=MAX_LINE_QTY).contains(&line.counted_qty)
            })
            .then(|| String::from("Số đếm phải từ 0 đến 1.000.000"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn line(qty: f64, price: Vnd) -> DocLineInput {
        DocLineInput {
            product_id: Id::from("prd-1"),
            unit: String::from("Chai"),
            qty,
            price,
        }
    }

    fn input_with(lines: Vec<DocLineInput>) -> DocInput {
        DocInput {
            warehouse: 0,
            supplier_id: None,
            note: String::new(),
            paid: false,
            lines,
        }
    }

    #[test]
    fn a_code_is_the_prefix_the_business_day_and_a_number_of_three_digits() {
        let day = date(2026, 12, 9);
        assert_eq!(
            [
                build_code(DocKind::Purchase.code_prefix(), day, 1),
                build_code(DocKind::Out.code_prefix(), day, 42),
                build_code("KK", day, 1_000),
            ],
            ["PN-20261209-001", "PX-20261209-042", "KK-20261209-1000"]
        );
    }

    #[test]
    fn a_code_stem_ends_where_the_number_starts() {
        assert_eq!(
            build_code_stem("PN", date(2026, 1, 31)),
            String::from("PN-20260131-")
        );
    }

    #[test]
    fn a_line_amount_is_the_quantity_times_the_price_rounded_to_the_dong() {
        assert_eq!(
            [
                line_amount(3.0, 12_000),
                line_amount(0.5, 15_001),
                line_amount(2.5, 0)
            ],
            [36_000, 7_501, 0]
        );
    }

    #[test]
    fn a_document_without_lines_or_with_too_many_is_refused() {
        assert_eq!(
            input_with(Vec::new()).describe_problem(),
            Some(String::from("Vui lòng thêm ít nhất một dòng hàng"))
        );
        assert_eq!(
            input_with(vec![line(1.0, 0); MAX_DOC_LINES + 1]).describe_problem(),
            Some(String::from("Phiếu tối đa 200 dòng"))
        );
        assert_eq!(
            input_with(vec![line(1.0, 0); MAX_DOC_LINES]).describe_problem(),
            None
        );
    }

    #[test]
    fn a_line_needs_a_quantity_above_zero_and_a_price_within_range() {
        let problems: Vec<_> = [
            line(0.0, 1),
            line(-1.0, 1),
            line(f64::NAN, 1),
            line(MAX_LINE_QTY + 1.0, 1),
            line(1.0, -1),
            line(1.0, MAX_LINE_PRICE + 1),
        ]
        .into_iter()
        .map(|line| input_with(vec![line]).describe_problem().is_some())
        .collect();
        assert_eq!(problems, [true; 6]);
        assert_eq!(
            input_with(vec![line(0.25, 0), line(MAX_LINE_QTY, MAX_LINE_PRICE)]).describe_problem(),
            None
        );
    }

    #[test]
    fn a_note_over_the_limit_is_refused_counting_characters() {
        let mut input = input_with(vec![line(1.0, 1)]);
        input.note = "ê".repeat(MAX_DOC_NOTE_CHARS);
        assert_eq!(input.describe_problem(), None);
        input.note.push('ê');
        assert_eq!(
            input.describe_problem(),
            Some(String::from("Ghi chú tối đa 300 ký tự"))
        );
    }

    #[test]
    fn a_document_filter_writes_its_range_and_the_filters_that_are_set() {
        let filter = DocFilter {
            from: date(2026, 12, 1),
            to: date(2026, 12, 31),
            supplier: Some(Id::from("sup-1")),
            warehouse: Some(1),
        };
        assert_eq!(
            filter.to_query(),
            "?from=2026-12-01&to=2026-12-31&supplier=sup-1&warehouse=1"
        );
        assert_eq!(
            DocFilter {
                supplier: None,
                warehouse: None,
                ..filter
            }
            .to_query(),
            "?from=2026-12-01&to=2026-12-31"
        );
    }

    #[test]
    fn a_document_input_reads_with_the_optional_fields_missing() {
        let input: DocInput = serde_json::from_str(
            "{\"warehouse\":1,\"lines\":[{\"product_id\":\"prd-1\",\"qty\":2.5}]}",
        )
        .unwrap();
        assert_eq!(
            input,
            DocInput {
                warehouse: 1,
                supplier_id: None,
                note: String::new(),
                paid: false,
                lines: vec![DocLineInput {
                    product_id: Id::from("prd-1"),
                    unit: String::new(),
                    qty: 2.5,
                    price: 0,
                }],
            }
        );
    }

    fn stock_row(closing: f64, value: Vnd, estimated: bool) -> StockRow {
        StockRow {
            product_id: Id::from("prd-1"),
            name: String::from("Nước suối"),
            unit: String::from("Chai"),
            opening: 0.0,
            purchased: 0.0,
            sold: 0.0,
            out: 0.0,
            adjusted: 0.0,
            closing,
            value,
            estimated,
        }
    }

    fn stocktake_line(system_qty: f64, counted_qty: Option<f64>) -> StocktakeLine {
        StocktakeLine {
            product_id: Id::from("prd-1"),
            name: String::from("Nước suối"),
            unit: String::from("Chai"),
            system_qty,
            counted_qty,
            diff: counted_qty.map_or(0.0, |counted| counted - system_qty),
        }
    }

    #[test]
    fn the_stock_is_priced_from_the_latest_purchases_backwards() {
        let lots = [(5.0, 120), (10.0, 100), (20.0, 80)];
        assert_eq!(
            [3.0, 5.0, 12.0, 35.0].map(|qty| fifo_value(qty, &lots, 120)),
            [(360, false), (600, false), (1_300, false), (3_200, false)]
        );
    }

    #[test]
    fn stock_beyond_the_purchase_history_takes_the_last_price_and_is_marked_estimated() {
        let lots = [(5.0, 120), (10.0, 100), (20.0, 80)];
        assert_eq!(fifo_value(40.0, &lots, 120), (3_800, true));
        assert_eq!(fifo_value(3.0, &[], 6_000), (18_000, true));
    }

    #[test]
    fn stock_at_or_below_zero_is_worth_nothing_and_needs_no_warning() {
        let lots = [(5.0, 120)];
        assert_eq!(
            [0.0, -4.0, 1e-12].map(|qty| fifo_value(qty, &lots, 9)),
            [(0, false); 3]
        );
    }

    #[test]
    fn a_fraction_of_a_lot_is_priced_by_its_fraction_and_rounded_to_the_dong() {
        assert_eq!(fifo_value(0.5, &[(1.0, 1_001)], 0), (501, false));
        assert_eq!(
            fifo_value(2.0, &[(0.0, 500), (-3.0, 700), (2.0, 40)], 0),
            (80, false)
        );
    }

    #[test]
    fn the_total_of_the_lines_adds_each_quantity_times_its_price() {
        let line = |qty, price| DocLineInput {
            product_id: Id::from("prd-1"),
            unit: String::new(),
            qty,
            price,
        };
        assert_eq!(
            calculate_lines_total(&[line(24.0, 5_000), line(2.5, 100_000), line(3.0, 0)]),
            370_000
        );
        assert_eq!(calculate_lines_total(&[]), 0);
    }

    #[test]
    fn a_quantity_reads_with_a_decimal_comma_and_dots_between_the_thousands() {
        assert_eq!(
            [
                12.0,
                2.5,
                -0.25,
                1_234.5,
                0.0004,
                -0.0004,
                0.125,
                1_000_000.0
            ]
            .map(describe_qty),
            [
                "12",
                "2,5",
                "-0,25",
                "1.234,5",
                "0",
                "0",
                "0,125",
                "1.000.000"
            ]
        );
    }

    #[test]
    fn a_quantity_for_an_input_field_has_no_grouping_and_reads_back_the_same() {
        let texts = [1_234.5, 12.0, 0.125, 1_000_000.0].map(format_qty_field);
        assert_eq!(texts, ["1234,5", "12", "0,125", "1000000"]);
        assert_eq!(
            texts.map(|text| parse_qty(&text)),
            [Some(1_234.5), Some(12.0), Some(0.125), Some(1_000_000.0)]
        );
    }

    #[test]
    fn a_typed_quantity_takes_a_comma_or_a_dot_and_nothing_else() {
        assert_eq!(
            [" 2,5 ", "2.5", "12", "-3", "", "abc", "1e400", "NaN"].map(parse_qty),
            [
                Some(2.5),
                Some(2.5),
                Some(12.0),
                Some(-3.0),
                None,
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn a_quantity_rounds_to_three_decimals() {
        assert_eq!(
            [0.1 + 0.2, 2.4 - 2.5, 12.0, 0.0004].map(round_qty),
            [0.3, -0.1, 12.0, 0.0]
        );
    }

    #[test]
    fn the_stock_summary_counts_what_is_in_stock_adds_the_value_and_counts_the_estimates() {
        assert_eq!(
            summarize_stock(&[
                stock_row(10.0, 50_000, false),
                stock_row(-2.0, 0, false),
                stock_row(0.0, 0, false),
                stock_row(3.0, 9_000, true),
            ]),
            StockSummary {
                in_stock: 2,
                value: 59_000,
                estimated: 1
            }
        );
        assert_eq!(
            summarize_stock(&[]),
            StockSummary {
                in_stock: 0,
                value: 0,
                estimated: 0
            }
        );
    }

    #[test]
    fn a_stocktake_tally_counts_the_counted_lines_and_adds_the_short_and_the_over_apart() {
        assert_eq!(
            tally_stocktake(&[
                stocktake_line(10.0, Some(7.5)),
                stocktake_line(4.0, Some(6.0)),
                stocktake_line(3.0, Some(3.0)),
                stocktake_line(9.0, None),
            ]),
            StocktakeTally {
                items: 3,
                short: 2.5,
                over: 2.0
            }
        );
    }

    #[test]
    fn counting_a_line_sets_the_difference_to_the_system_quantity_and_clearing_it_resets_it() {
        let mut line = stocktake_line(10.3, None);
        line.set_count(Some(7.1));
        assert_eq!((line.counted_qty, line.diff), (Some(7.1), -3.2));
        line.set_count(Some(12.0));
        assert_eq!((line.counted_qty, line.diff), (Some(12.0), 1.7));
        line.set_count(None);
        assert_eq!((line.counted_qty, line.diff), (None, 0.0));
    }

    #[test]
    fn a_stocktake_status_reads_in_vietnamese_and_in_snake_case_on_the_wire() {
        assert_eq!(
            [
                StocktakeStatus::Draft,
                StocktakeStatus::Applied,
                StocktakeStatus::Cancelled
            ]
            .map(StocktakeStatus::label),
            ["Nháp", "Đã áp dụng", "Đã hủy"]
        );
        assert_eq!(
            serde_json::to_string(&StocktakeStatus::Cancelled).unwrap(),
            "\"cancelled\""
        );
    }

    #[test]
    fn a_stocktake_is_flat_on_the_wire_with_its_lines_beside_the_head() {
        let stocktake = Stocktake {
            head: StocktakeHead {
                id: Id::from("kk-1"),
                code: String::from("KK-20261209-001"),
                status: StocktakeStatus::Draft,
                period_start: None,
                period_end: UtcMs(5),
                created_by: String::from("Chủ quán"),
                created_at: UtcMs(5),
                applied_at: None,
                applied_by: None,
                total_items: 0,
                total_short: 0.0,
                total_over: 0.0,
            },
            lines: vec![stocktake_line(2.0, None)],
        };
        let json = serde_json::to_value(&stocktake).unwrap();
        assert_eq!(
            (
                json["code"].as_str(),
                json["lines"][0]["system_qty"].as_f64()
            ),
            (Some("KK-20261209-001"), Some(2.0))
        );
        assert_eq!(
            serde_json::from_value::<Stocktake>(json).unwrap(),
            stocktake
        );
    }

    #[test]
    fn a_count_needs_quantities_from_zero_to_the_limit() {
        let form = |quantities: &[f64]| CountForm {
            lines: quantities
                .iter()
                .map(|counted_qty| CountLine {
                    product_id: Id::from("prd-1"),
                    counted_qty: *counted_qty,
                })
                .collect(),
        };
        assert_eq!(
            [
                form(&[0.0, 2.5, MAX_LINE_QTY]).describe_problem(),
                form(&[-1.0]).describe_problem(),
                form(&[f64::INFINITY]).describe_problem(),
                form(&[MAX_LINE_QTY + 1.0]).describe_problem(),
                form(&vec![1.0; MAX_STOCKTAKE_LINES + 1]).describe_problem(),
            ],
            [
                None,
                Some(String::from("Số đếm phải từ 0 đến 1.000.000")),
                Some(String::from("Số đếm phải từ 0 đến 1.000.000")),
                Some(String::from("Số đếm phải từ 0 đến 1.000.000")),
                Some(String::from("Phiếu tối đa 2000 dòng")),
            ]
        );
    }

    #[test]
    fn a_stock_query_writes_its_range() {
        assert_eq!(
            StockQuery {
                from: date(2026, 12, 1),
                to: date(2026, 12, 9)
            }
            .to_query(),
            "?from=2026-12-01&to=2026-12-09"
        );
    }
}
