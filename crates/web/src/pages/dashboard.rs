use std::time::Duration;

use bia_core::bill_list::BillRow;
use bia_core::clock::LocalClock;
use bia_core::money::format_money;
use bia_core::perm;
use bia_core::report::Dashboard;
use bia_core::sync::paths;
use leptos::logging::warn;
use leptos::prelude::*;

use crate::api::use_api;
use crate::app::routes;
use crate::components::bar_chart::BarChart;
use crate::components::load_state::{OnlineOnly, render_report_state};
use crate::components::report_cards::{
    CATEGORY_HEADERS, CardSpec, DAY_SERIES, NameAmountCard, PRODUCT_HEADERS, PROMOTION_HEADERS,
    SINCE_YESTERDAY, StatGrid, ZeroBillsBanner, build_bill_count_card, build_day_bars,
    build_money_cards, build_purchases_card,
};
use crate::sync::use_sync;
use crate::ui::{RequirePerm, render_table};

const REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const RECENT_HEADERS: [&str; 6] = [
    "Số hóa đơn",
    "Giờ thanh toán",
    "Bàn",
    "Khách",
    "Thành tiền",
    "Nhân viên",
];
const NO_BILLS_TEXT: &str = "Chưa có hóa đơn nào";
const NO_VALUE: &str = "—";
const EXPECTED_HINT: &str = "Thực nhận cộng tiền tạm tính của các bàn chưa thanh toán";

fn build_dashboard_cards(dashboard: &Dashboard) -> Vec<CardSpec> {
    let today = &dashboard.today;
    let yesterday = &dashboard.yesterday;
    let mut cards =
        vec![CardSpec::plain("Dự kiến", format_money(dashboard.expected)).with_hint(EXPECTED_HINT)];
    cards.extend(build_money_cards(today, yesterday, SINCE_YESTERDAY));
    cards.push(build_purchases_card(today, yesterday, SINCE_YESTERDAY));
    cards.push(CardSpec::plain(
        "Đang chơi",
        format!("{} / {} bàn", dashboard.playing, dashboard.tables_active),
    ));
    cards.push(build_bill_count_card(today, yesterday, SINCE_YESTERDAY));
    cards
}

fn describe_recent_bill(row: &BillRow, clock: &LocalClock) -> Vec<String> {
    vec![
        row.describe_number(),
        clock.describe_date_time(row.paid_at),
        row.table_name.clone(),
        row.customer_name
            .clone()
            .unwrap_or_else(|| NO_VALUE.to_owned()),
        format_money(row.total),
        row.cashier_name.clone(),
    ]
}

fn use_refresh_ticks() -> RwSignal<u32> {
    let ticks = RwSignal::new(0_u32);
    match set_interval_with_handle(
        move || ticks.update(|count| *count = count.wrapping_add(1)),
        REFRESH_INTERVAL,
    ) {
        Ok(handle) => on_cleanup(move || handle.clear()),
        Err(_) => warn!("Cannot start the dashboard refresh timer"),
    }
    ticks
}

#[component]
pub fn DashboardPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::DOANHTHU_XEM>
            <Home />
        </RequirePerm>
    }
}

#[component]
fn Home() -> impl IntoView {
    view! {
        <section class="dashboard-page">
            <header class="page-header">
                <h1>"Trang chủ"</h1>
            </header>
            <OnlineOnly>
                <HomeReport />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn HomeReport() -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let ticks = use_refresh_ticks();
    let report = LocalResource::new(move || {
        ticks.track();
        sync.last_sync.track();
        async move { api.get::<Dashboard>(paths::REPORT_DASHBOARD).await }
    });
    view! {
        {move || {
            render_report_state(
                report.get(),
                "Không tải được báo cáo",
                |dashboard| {
                    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                    view! { <DashboardView dashboard clock /> }.into_any()
                },
            )
        }}
    }
}

#[component]
fn DashboardView(dashboard: Dashboard, clock: LocalClock) -> impl IntoView {
    let zero_bills = dashboard.today.zero_bills;
    let cards = build_dashboard_cards(&dashboard);
    let day_bars = Signal::stored(build_day_bars(&dashboard.last7));
    let recent = dashboard
        .recent
        .iter()
        .map(|row| describe_recent_bill(row, &clock))
        .collect();
    view! {
        <ZeroBillsBanner count=zero_bills bills_path=routes::BILLS.to_owned() />
        <StatGrid cards />
        <section class="card report-card">
            <h2>"7 ngày gần nhất"</h2>
            <BarChart rows=day_bars series=DAY_SERIES />
        </section>
        <section class="card report-card">
            <header class="page-header">
                <h2>"Hóa đơn gần nhất"</h2>
                <a class="button" href=routes::BILLS>
                    "Xem tất cả"
                </a>
            </header>
            {render_table(&RECENT_HEADERS, recent, NO_BILLS_TEXT)}
        </section>
        <div class="report-columns">
            <NameAmountCard
                title="Món bán chạy"
                headers=PRODUCT_HEADERS
                rows=dashboard.top_products
            />
            <NameAmountCard
                title="Khuyến mãi"
                headers=PROMOTION_HEADERS
                rows=dashboard.top_promotions
            />
            <NameAmountCard
                title="Theo danh mục"
                headers=CATEGORY_HEADERS
                rows=dashboard.by_category
            />
            <section class="card report-card">
                <h2>"Trả đồ hôm nay"</h2>
                <p class="stat-value">{format!("{} lượt trả", dashboard.returns_today)}</p>
                <a class="button" href=routes::REPORTS_RETURNS>
                    "Xem chi tiết"
                </a>
            </section>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::ops::PayMethod;
    use bia_core::testkit::local_time;

    use super::*;

    fn dashboard() -> Dashboard {
        serde_json::from_str(
            r#"{
                "today": {"gross":150000,"game":100000,"product":50000,"discount_game":5000,
                    "discount_product":0,"rounding":-1000,"received":144000,"cash":100000,
                    "transfer":44000,"bill_count":4,"zero_bills":1,"purchases":30000},
                "yesterday": {"gross":100000,"game":60000,"product":40000,"discount_game":0,
                    "discount_product":0,"rounding":0,"received":100000,"cash":100000,
                    "transfer":0,"bill_count":2,"zero_bills":0,"purchases":20000},
                "expected": 200000, "playing": 2, "tables_active": 5, "last7": [],
                "recent": [], "top_products": [], "top_promotions": [], "by_category": [],
                "returns_today": 3
            }"#,
        )
        .unwrap()
    }

    fn bill_row() -> BillRow {
        BillRow {
            id: Id::from("bill-1"),
            bill_no: Some(7),
            provisional_code: String::from("dev-a-3"),
            paid_at: local_time(15, 30),
            table_name: String::from("Bàn 1"),
            customer_name: None,
            cashier_name: String::from("Thu ngân 1"),
            promotion_name: None,
            method: PayMethod::Cash,
            total_game: 100_000,
            total_product: 20_000,
            discount: 0,
            total: 120_000,
            cancellation: None,
        }
    }

    #[test]
    fn the_cards_lead_with_the_expected_money_and_end_with_the_tables_and_the_bill_count() {
        let cards = build_dashboard_cards(&dashboard());
        assert_eq!(
            cards
                .iter()
                .map(|card| (card.label, card.value.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("Dự kiến", "200.000 đ"),
                ("Doanh thu", "150.000 đ"),
                ("Thực nhận", "144.000 đ"),
                ("Tiền giờ", "100.000 đ"),
                ("Tiền đồ", "50.000 đ"),
                ("Giảm giờ", "5.000 đ"),
                ("Giảm đồ", "0 đ"),
                ("Làm tròn", "-1.000 đ"),
                ("Mua đồ", "30.000 đ"),
                ("Đang chơi", "2 / 5 bàn"),
                ("Số hóa đơn", "4"),
            ]
        );
    }

    #[test]
    fn the_live_cards_have_nothing_to_compare_with_and_the_rest_compare_with_yesterday() {
        let cards = build_dashboard_cards(&dashboard());
        assert_eq!(
            cards
                .iter()
                .map(|card| card.compare.map(|compare| compare.describe()))
                .collect::<Vec<_>>()[..3],
            [
                None,
                Some(String::from("▲ 50% so với hôm qua")),
                Some(String::from("▲ 44% so với hôm qua")),
            ]
        );
        assert_eq!(
            cards[8].compare.map(|compare| compare.describe()),
            Some(String::from("▲ 50% so với hôm qua"))
        );
        assert_eq!(cards[9].compare, None);
    }

    #[test]
    fn a_recent_bill_reads_its_number_time_table_customer_total_and_cashier() {
        assert_eq!(
            describe_recent_bill(&bill_row(), &LocalClock::default()),
            [
                "7",
                "12/12/2026 15:30",
                "Bàn 1",
                "—",
                "120.000 đ",
                "Thu ngân 1"
            ]
            .map(str::to_owned)
        );
    }
}
