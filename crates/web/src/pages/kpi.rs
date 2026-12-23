use bia_core::clock::LocalClock;
use bia_core::money::format_money;
use bia_core::perm;
use bia_core::report::{KpiFilter, KpiReport, KpiRow};
use bia_core::sync::paths;
use chrono::NaiveDate;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::load_state::{OnlineOnly, render_report_state};
use crate::components::report_cards::{CardSpec, ReloadBar, StatGrid};
use crate::components::report_filters::{
    NO_DAYS_TEXT, ReportFilterValues, ReportFilters, ReportInputs, pick_text,
};
use crate::sync::use_sync;
use crate::ui::{RequirePerm, pick_chosen_id, render_table};

const HEADERS: [&str; 10] = [
    "Giờ gọi món",
    "Bàn",
    "Khách hàng",
    "Người gọi món",
    "Tên món",
    "SL",
    "Đơn giá",
    "Thành tiền",
    "Thu ngân",
    "Giờ thanh toán",
];
const NO_ROWS_TEXT: &str = "Không có món nào";
const NO_VALUE: &str = "—";

fn build_kpi_filter(days: (NaiveDate, NaiveDate), values: &ReportFilterValues) -> KpiFilter {
    KpiFilter {
        from: days.0,
        to: days.1,
        staff: pick_chosen_id(&values.staff),
        category: pick_chosen_id(&values.category),
        print_area: pick_text(&values.print_area),
        product: pick_chosen_id(&values.product),
    }
}

fn describe_kpi_row(row: &KpiRow, clock: &LocalClock) -> Vec<String> {
    vec![
        clock.describe_date_time(row.ordered_at),
        row.table.clone(),
        row.customer.clone().unwrap_or_else(|| NO_VALUE.to_owned()),
        row.ordered_by.clone(),
        row.product.clone(),
        row.qty.to_string(),
        format_money(row.unit_price),
        format_money(row.amount),
        row.cashier.clone(),
        clock.describe_date_time(row.paid_at),
    ]
}

fn build_kpi_summary(report: &KpiReport) -> Vec<CardSpec> {
    vec![
        CardSpec::plain("Tổng số món", report.total_qty.to_string()),
        CardSpec::plain("Tổng tiền đồ", format_money(report.total_amount)),
    ]
}

#[component]
pub fn KpiPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::DOANHTHU_XEM>
            <Kpi />
        </RequirePerm>
    }
}

#[component]
fn Kpi() -> impl IntoView {
    let sync = use_sync();
    let inputs = ReportInputs::default();
    let filter = Memo::new(move |_| {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        inputs
            .read_business_days(&clock, sync.now())
            .map(|days| build_kpi_filter(days, &inputs.values()))
    });
    view! {
        <section class="kpi-page">
            <header class="page-header">
                <h1>"KPI nhân viên"</h1>
            </header>
            <ReportFilters inputs staff_label="Người gọi món" with_product=true />
            <OnlineOnly>
                <KpiReportView filter />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn KpiReportView(filter: Memo<Option<KpiFilter>>) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let report = LocalResource::new(move || {
        let path = filter
            .get()
            .map(|filter| format!("{}{}", paths::REPORT_KPI, filter.to_query()));
        async move {
            match path {
                Some(path) => api.get::<KpiReport>(&path).await.map(Some),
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
                "Không tải được báo cáo KPI",
                |loaded| match loaded {
                    Some(report) => {
                        let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                        let rows = report
                            .rows
                            .iter()
                            .map(|row| describe_kpi_row(row, &clock))
                            .collect();
                        view! {
                            <StatGrid cards=build_kpi_summary(&report) />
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

    fn row() -> KpiRow {
        KpiRow {
            ordered_at: local_time(14, 5),
            table: String::from("Bàn 1"),
            customer: None,
            ordered_by: String::from("Thu ngân 1"),
            product: String::from("Nước suối"),
            qty: 2,
            unit_price: 10_000,
            amount: 20_000,
            cashier: String::from("Chủ quán"),
            paid_at: local_time(15, 0),
        }
    }

    #[test]
    fn nothing_chosen_gives_the_days_alone() {
        assert_eq!(
            build_kpi_filter(days(), &ReportFilterValues::default()),
            KpiFilter {
                from: days().0,
                to: days().1,
                staff: None,
                category: None,
                print_area: None,
                product: None,
            }
        );
    }

    #[test]
    fn each_choice_narrows_its_own_filter() {
        let values = ReportFilterValues {
            staff: String::from("s-1"),
            category: String::from("c-1"),
            print_area: String::from("Bar"),
            product: String::from("p-1"),
        };
        assert_eq!(
            build_kpi_filter(days(), &values),
            KpiFilter {
                from: days().0,
                to: days().1,
                staff: Some(Id::from("s-1")),
                category: Some(Id::from("c-1")),
                print_area: Some(String::from("Bar")),
                product: Some(Id::from("p-1")),
            }
        );
    }

    #[test]
    fn a_row_reads_each_column_in_the_header_order() {
        assert_eq!(
            describe_kpi_row(&row(), &LocalClock::default()),
            [
                "12/12/2026 14:05",
                "Bàn 1",
                "—",
                "Thu ngân 1",
                "Nước suối",
                "2",
                "10.000 đ",
                "20.000 đ",
                "Chủ quán",
                "12/12/2026 15:00"
            ]
            .map(str::to_owned)
        );
        assert_eq!(HEADERS.len(), 10);
    }

    #[test]
    fn the_summary_gives_the_total_items_and_the_total_money() {
        let report = KpiReport {
            rows: vec![row()],
            total_qty: 6,
            total_amount: 95_000,
        };
        assert_eq!(
            build_kpi_summary(&report)
                .into_iter()
                .map(|card| (card.label, card.value))
                .collect::<Vec<_>>(),
            vec![
                ("Tổng số món", String::from("6")),
                ("Tổng tiền đồ", String::from("95.000 đ"))
            ]
        );
    }
}
