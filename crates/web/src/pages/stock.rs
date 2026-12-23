use bia_core::inventory::{StockQuery, StockRow, StockSummary, describe_qty, summarize_stock};
use bia_core::money::format_money;
use bia_core::perm;
use bia_core::sync::paths;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::load_state::{OFFLINE_INVENTORY_TEXT, OnlineOnly, render_online_state};
use crate::components::period_filter::{PeriodChoice, PeriodFilter, PeriodInput};
use crate::components::report_cards::{CardSpec, ReloadBar, StatGrid};
use crate::components::report_filters::NO_DAYS_TEXT;
use crate::sync::use_sync;
use crate::ui::{DataTable, RequirePerm};

const STOCK_HEADERS: [&str; 9] = [
    "Mặt hàng",
    "Đơn vị",
    "Đầu kỳ",
    "Nhập",
    "Bán",
    "Xuất",
    "Điều chỉnh",
    "Tồn cuối",
    "Giá trị",
];
const FIRST_NUMBER_COLUMN: usize = 2;
const VALUE_COLUMN: usize = 8;
const VALUE_HINT: &str = "Ước tính theo FIFO từ lịch sử nhập";
const ESTIMATED_MARK: &str = "⚠";
const ESTIMATED_TITLE: &str = "Không đủ lịch sử nhập, phần còn lại tính theo giá nhập gần nhất";
const NO_STOCK_TEXT: &str = "Chưa có mặt hàng nào";

pub fn build_stock_cards(summary: &StockSummary) -> Vec<CardSpec> {
    vec![
        CardSpec::plain("SP tồn", summary.in_stock.to_string()),
        CardSpec::plain("Giá trị tồn", format_money(summary.value)).with_hint(VALUE_HINT),
    ]
}

pub fn describe_estimated_rows(summary: &StockSummary) -> Option<String> {
    (summary.estimated > 0).then(|| {
        format!(
            "{ESTIMATED_MARK} {} mặt hàng thiếu lịch sử nhập, giá trị tính theo giá nhập gần nhất",
            summary.estimated
        )
    })
}

pub fn describe_stock_cells(row: &StockRow) -> Vec<String> {
    let value = if row.estimated {
        format!("{ESTIMATED_MARK} {}", format_money(row.value))
    } else {
        format_money(row.value)
    };
    vec![
        row.name.clone(),
        row.unit.clone(),
        describe_qty(row.opening),
        describe_qty(row.purchased),
        describe_qty(row.sold),
        describe_qty(row.out),
        describe_qty(row.adjusted),
        describe_qty(row.closing),
        value,
    ]
}

pub fn is_oversold(row: &StockRow) -> bool {
    row.closing < 0.0
}

#[component]
pub fn StockPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::HANGHOA_KIEMKHO_XEM>
            <section class="stock-page">
                <header class="page-header">
                    <h1>"Tồn kho"</h1>
                </header>
                <OnlineOnly text=OFFLINE_INVENTORY_TEXT>
                    <StockView />
                </OnlineOnly>
            </section>
        </RequirePerm>
    }
}

#[component]
fn StockView() -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let period = PeriodInput::new(PeriodChoice::Today);
    let query = Memo::new(move |_| {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        let (from, to) = period.read_business_days(&clock, sync.now())?;
        Some(StockQuery { from, to })
    });
    let rows = LocalResource::new(move || {
        let path = query
            .get()
            .map(|query| format!("{}{}", paths::INVENTORY_STOCK, query.to_query()));
        async move {
            match path {
                Some(path) => api.get::<Vec<StockRow>>(&path).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let reload = Callback::new(move |()| rows.refetch());
    view! {
        <PeriodFilter input=period />
        <ReloadBar on_reload=reload />
        {move || {
            render_online_state(
                OFFLINE_INVENTORY_TEXT,
                rows.get(),
                "Không tải được tồn kho",
                |loaded| match loaded {
                    Some(rows) => view! { <StockReport rows /> }.into_any(),
                    None => view! { <p class="empty-state">{NO_DAYS_TEXT}</p> }.into_any(),
                },
            )
        }}
    }
}

#[component]
fn StockReport(rows: Vec<StockRow>) -> impl IntoView {
    let summary = summarize_stock(&rows);
    let cards = build_stock_cards(&summary);
    let estimated_note =
        describe_estimated_rows(&summary).map(|note| view! { <p class="stat-hint">{note}</p> });
    let table = if rows.is_empty() {
        view! { <p class="empty-state">{NO_STOCK_TEXT}</p> }.into_any()
    } else {
        let body = rows.iter().map(render_stock_row).collect_view();
        view! { <DataTable headers=STOCK_HEADERS.to_vec()>{body}</DataTable> }.into_any()
    };
    view! {
        <StatGrid cards />
        {estimated_note}
        {table}
    }
}

fn render_stock_row(row: &StockRow) -> AnyView {
    let is_oversold = is_oversold(row);
    let is_estimated = row.estimated;
    let cells = describe_stock_cells(row)
        .into_iter()
        .enumerate()
        .map(|(column, text)| {
            let class = (column >= FIRST_NUMBER_COLUMN).then_some("num");
            let title = (is_estimated && column == VALUE_COLUMN).then_some(ESTIMATED_TITLE);
            view! {
                <td class=class title=title>
                    {text}
                </td>
            }
        })
        .collect_view();
    view! { <tr class:is-due=is_oversold>{cells}</tr> }.into_any()
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;

    use super::*;

    fn row(closing: f64, value: i64, estimated: bool) -> StockRow {
        StockRow {
            product_id: Id::from("prd-1"),
            name: String::from("Bia Tiger"),
            unit: String::from("Lon"),
            opening: 10.0,
            purchased: 24.5,
            sold: 1_030.0,
            out: 2.0,
            adjusted: -1.0,
            closing,
            value,
            estimated,
        }
    }

    #[test]
    fn a_row_reads_the_movements_with_the_decimal_comma_and_the_value_in_dong() {
        assert_eq!(
            describe_stock_cells(&row(0.5, 12_000, false)),
            [
                "Bia Tiger",
                "Lon",
                "10",
                "24,5",
                "1.030",
                "2",
                "-1",
                "0,5",
                "12.000 đ"
            ]
            .map(str::to_owned)
        );
    }

    #[test]
    fn an_estimated_value_carries_the_warning_mark() {
        assert_eq!(
            describe_stock_cells(&row(3.0, 45_000, true))
                .last()
                .cloned(),
            Some(String::from("⚠ 45.000 đ"))
        );
    }

    #[test]
    fn only_a_row_below_zero_is_oversold() {
        assert_eq!(
            [
                is_oversold(&row(-0.5, 0, false)),
                is_oversold(&row(0.0, 0, false)),
                is_oversold(&row(4.0, 0, false)),
            ],
            [true, false, false]
        );
    }

    #[test]
    fn the_cards_count_the_products_in_stock_and_total_their_value() {
        let summary = summarize_stock(&[
            row(3.0, 30_000, false),
            row(0.0, 0, false),
            row(-2.0, 0, false),
            row(1.0, 15_000, true),
        ]);
        assert_eq!(
            build_stock_cards(&summary)
                .iter()
                .map(|card| (card.label, card.value.as_str(), card.hint))
                .collect::<Vec<_>>(),
            vec![
                ("SP tồn", "2", None),
                ("Giá trị tồn", "45.000 đ", Some(VALUE_HINT))
            ]
        );
    }

    #[test]
    fn the_estimate_note_appears_only_when_a_row_is_estimated() {
        let plain = summarize_stock(&[row(3.0, 30_000, false)]);
        let estimated = summarize_stock(&[row(3.0, 30_000, true), row(1.0, 9_000, true)]);
        assert_eq!(
            [
                describe_estimated_rows(&plain),
                describe_estimated_rows(&estimated)
            ],
            [
                None,
                Some(String::from(
                    "⚠ 2 mặt hàng thiếu lịch sử nhập, giá trị tính theo giá nhập gần nhất"
                ))
            ]
        );
    }
}
