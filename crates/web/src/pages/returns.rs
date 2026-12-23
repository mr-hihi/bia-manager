use bia_core::clock::LocalClock;
use bia_core::perm;
use bia_core::report::{ReturnFilter, ReturnReport, ReturnRow};
use bia_core::sync::paths;
use chrono::NaiveDate;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::load_state::{OnlineOnly, render_report_state};
use crate::components::report_cards::ReloadBar;
use crate::components::report_filters::{
    NO_DAYS_TEXT, ReportFilterValues, ReportFilters, ReportInputs, pick_text,
};
use crate::sync::use_sync;
use crate::ui::{RequirePerm, pick_chosen_id, render_table};

const HEADERS: [&str; 7] = [
    "Giờ trả",
    "Bàn",
    "Tên món",
    "Danh mục",
    "Khu vực",
    "SL",
    "Nhân viên",
];
const NO_ROWS_TEXT: &str = "Không có lượt trả đồ nào";

fn build_return_filter(days: (NaiveDate, NaiveDate), values: &ReportFilterValues) -> ReturnFilter {
    ReturnFilter {
        from: days.0,
        to: days.1,
        staff: pick_chosen_id(&values.staff),
        category: pick_chosen_id(&values.category),
        print_area: pick_text(&values.print_area),
    }
}

fn describe_return_row(row: &ReturnRow, clock: &LocalClock) -> Vec<String> {
    vec![
        clock.describe_date_time(row.at),
        row.table.clone(),
        row.product.clone(),
        row.category.clone(),
        row.print_area.clone(),
        row.qty.to_string(),
        row.staff.clone(),
    ]
}

fn describe_return_totals(report: &ReturnReport) -> String {
    format!(
        "{} lượt trả • tổng {} sản phẩm",
        report.count, report.total_qty
    )
}

#[component]
pub fn ReturnsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::DOANHTHU_XEM>
            <Returns />
        </RequirePerm>
    }
}

#[component]
fn Returns() -> impl IntoView {
    let sync = use_sync();
    let inputs = ReportInputs::default();
    let filter = Memo::new(move |_| {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        inputs
            .read_business_days(&clock, sync.now())
            .map(|days| build_return_filter(days, &inputs.values()))
    });
    view! {
        <section class="returns-page">
            <header class="page-header">
                <h1>"Trả đồ"</h1>
            </header>
            <ReportFilters inputs staff_label="Nhân viên" />
            <OnlineOnly>
                <ReturnsReportView filter />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn ReturnsReportView(filter: Memo<Option<ReturnFilter>>) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let report = LocalResource::new(move || {
        let path = filter
            .get()
            .map(|filter| format!("{}{}", paths::REPORT_RETURNS, filter.to_query()));
        async move {
            match path {
                Some(path) => api.get::<ReturnReport>(&path).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let reload = Callback::new(move |()| report.refetch());
    view! {
        <ReloadBar on_reload=reload />
        {move || {
            render_report_state(
                report.get(),
                "Không tải được báo cáo trả đồ",
                |loaded| match loaded {
                    Some(report) => {
                        let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                        let rows = report
                            .rows
                            .iter()
                            .map(|row| describe_return_row(row, &clock))
                            .collect();
                        view! {
                            <p class="report-summary">{describe_return_totals(&report)}</p>
                            {render_table(&HEADERS, rows, NO_ROWS_TEXT)}
                        }
                            .into_any()
                    }
                    None => view! { <p class="empty-state">{NO_DAYS_TEXT}</p> }.into_any(),
                },
            )
        }}
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::testkit::local_time;

    use super::*;

    fn days() -> (NaiveDate, NaiveDate) {
        let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        (day(1), day(12))
    }

    fn row() -> ReturnRow {
        ReturnRow {
            at: local_time(14, 20),
            table: String::from("Bàn 1"),
            product: String::from("Nước suối"),
            category: String::from("Đồ uống"),
            print_area: String::from("Bar"),
            qty: 2,
            staff: String::from("Thu ngân 1"),
        }
    }

    #[test]
    fn the_staff_category_and_area_narrow_the_filter_and_the_product_is_not_offered() {
        let values = ReportFilterValues {
            staff: String::from("s-1"),
            category: String::from("c-1"),
            print_area: String::from("Bar"),
            product: String::from("p-1"),
        };
        assert_eq!(
            build_return_filter(days(), &values),
            ReturnFilter {
                from: days().0,
                to: days().1,
                staff: Some(Id::from("s-1")),
                category: Some(Id::from("c-1")),
                print_area: Some(String::from("Bar")),
            }
        );
    }

    #[test]
    fn nothing_chosen_gives_the_days_alone() {
        assert_eq!(
            build_return_filter(days(), &ReportFilterValues::default()),
            ReturnFilter {
                from: days().0,
                to: days().1,
                staff: None,
                category: None,
                print_area: None,
            }
        );
    }

    #[test]
    fn a_row_reads_each_column_in_the_header_order() {
        assert_eq!(
            describe_return_row(&row(), &LocalClock::default()),
            [
                "12/12/2026 14:20",
                "Bàn 1",
                "Nước suối",
                "Đồ uống",
                "Bar",
                "2",
                "Thu ngân 1"
            ]
            .map(str::to_owned)
        );
        assert_eq!(HEADERS.len(), 7);
    }

    #[test]
    fn the_summary_counts_the_returns_and_the_products() {
        let report = ReturnReport {
            rows: vec![row()],
            count: 3,
            total_qty: 5,
        };
        assert_eq!(
            describe_return_totals(&report),
            "3 lượt trả • tổng 5 sản phẩm"
        );
    }
}
