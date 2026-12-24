use bia_core::clock::{LocalClock, PeriodKind};
use bia_core::money::format_vnd;
use bia_core::perm;
use bia_core::report::{
    DAY_TABLE_HEADERS, DAY_TABLE_TOTAL_LABEL, DayRow, MAX_PERIOD_OFFSET, RevenueQuery,
    RevenueReport, day_to_cells, describe_day_table_title, name_revenue_file,
};
use bia_core::sync::paths;
use leptos::prelude::*;

use crate::api::{ApiError, use_api};
use crate::app::routes;
use crate::components::bar_chart::BarChart;
use crate::components::export_button::{ExportButton, ExportFile};
use crate::components::load_state::{OnlineOnly, render_report_state};
use crate::components::report_cards::{
    CATEGORY_HEADERS, CardSpec, DAY_SERIES, NameAmountCard, PROMOTION_HEADERS, ReloadBar,
    SINCE_PREVIOUS_PERIOD, StatGrid, TABLE_TYPE_HEADERS, ZeroBillsBanner, build_bill_count_card,
    build_day_bars, build_money_cards,
};
use crate::sync::use_sync;
use crate::ui::{ChipOption, Chips, RequirePerm, render_table};

const KIND_CHOICES: [(PeriodKind, &str); 3] = [
    (PeriodKind::Week, "Tuần"),
    (PeriodKind::Month, "Tháng"),
    (PeriodKind::Quarter, "Quý"),
];
const DEFAULT_KIND: PeriodKind = PeriodKind::Week;
const NET_NOTE: &str = "Thực Thu là tiền khách đã trả, đã làm tròn, trừ Mua Đồ";

fn list_kind_options() -> Vec<ChipOption> {
    KIND_CHOICES
        .iter()
        .map(|(kind, label)| ChipOption {
            key: kind.name().to_owned(),
            label: (*label).to_owned(),
            count: None,
        })
        .collect()
}

fn pick_kind(key: &str) -> PeriodKind {
    KIND_CHOICES
        .iter()
        .find(|(kind, _)| kind.name() == key)
        .map_or(DEFAULT_KIND, |(kind, _)| *kind)
}

fn step_offset(offset: i32, delta: i32) -> i32 {
    (offset + delta).clamp(-MAX_PERIOD_OFFSET, 0)
}

fn read_offset(shown: PeriodKind, stepped: (PeriodKind, i32)) -> i32 {
    if stepped.0 == shown { stepped.1 } else { 0 }
}

fn build_revenue_cards(report: &RevenueReport) -> Vec<CardSpec> {
    let mut cards = build_money_cards(&report.totals, &report.previous, SINCE_PREVIOUS_PERIOD);
    cards.push(build_bill_count_card(
        &report.totals,
        &report.previous,
        SINCE_PREVIOUS_PERIOD,
    ));
    cards
}

fn build_day_table(days: &[DayRow], clock: &LocalClock) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = (1..)
        .zip(days)
        .map(|(number, day)| day_to_cells(number, day, clock).to_vec())
        .collect();
    let mut total_row: [String; DAY_TABLE_HEADERS.len()] = Default::default();
    let [.., label, net] = &mut total_row;
    *label = DAY_TABLE_TOTAL_LABEL.to_owned();
    *net = format_vnd(days.iter().map(DayRow::net_received).sum());
    rows.push(total_row.to_vec());
    rows
}

fn build_export_file(query: RevenueQuery, report: &RevenueReport) -> ExportFile {
    ExportFile {
        path: format!("{}{}", paths::REPORT_REVENUE_EXPORT, query.to_query()),
        name: name_revenue_file(report.from, report.to),
    }
}

#[component]
pub fn RevenueReportPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::DOANHTHU_XEM>
            <Revenue />
        </RequirePerm>
    }
}

#[component]
fn Revenue() -> impl IntoView {
    let sync = use_sync();
    let kind_key = RwSignal::new(DEFAULT_KIND.name().to_owned());
    let stepped = RwSignal::new((DEFAULT_KIND, 0_i32));
    let query = Memo::new(move |_| {
        let kind = pick_kind(&kind_key.get());
        RevenueQuery {
            kind,
            offset: read_offset(kind, stepped.get()),
        }
    });
    let step = move |delta: i32| {
        let shown = query.get_untracked();
        stepped.set((shown.kind, step_offset(shown.offset, delta)));
    };
    let is_oldest_period = move || query.get().offset <= -MAX_PERIOD_OFFSET;
    let is_current_period = move || query.get().offset >= 0;
    let period_label = move || {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        query
            .get()
            .describe_period(clock.business_day(sync.now()))
            .unwrap_or_default()
    };
    view! {
        <section class="revenue-report-page">
            <header class="page-header">
                <h1>"Báo cáo doanh thu"</h1>
            </header>
            <Chips options=list_kind_options() selected=kind_key />
            <div class="period-nav">
                <button
                    type="button"
                    class="button"
                    aria-label="Kỳ trước"
                    disabled=is_oldest_period
                    on:click=move |_| step(-1)
                >
                    "◀"
                </button>
                <span class="period-label">{period_label}</span>
                <button
                    type="button"
                    class="button"
                    aria-label="Kỳ sau"
                    disabled=is_current_period
                    on:click=move |_| step(1)
                >
                    "▶"
                </button>
            </div>
            <OnlineOnly>
                <RevenueReportView query />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn RevenueReportView(query: Memo<RevenueQuery>) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let report = LocalResource::new(move || {
        let query = query.get();
        let path = format!("{}{}", paths::REPORT_REVENUE, query.to_query());
        async move {
            let report = api.get::<RevenueReport>(&path).await?;
            Ok::<_, ApiError>((query, report))
        }
    });
    let reload = Callback::new(move |()| report.refetch());
    view! {
        <ReloadBar on_reload=reload />
        {move || {
            render_report_state(
                report.get(),
                "Không tải được báo cáo doanh thu",
                |(query, report)| {
                    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                    view! { <RevenueView report query clock /> }.into_any()
                },
            )
        }}
    }
}

#[component]
fn RevenueView(report: RevenueReport, query: RevenueQuery, clock: LocalClock) -> impl IntoView {
    let cards = build_revenue_cards(&report);
    let day_bars = Signal::stored(build_day_bars(&report.by_day));
    let export_file = Signal::stored(Some(build_export_file(query, &report)));
    let day_table = render_table(
        &DAY_TABLE_HEADERS,
        build_day_table(&report.by_day, &clock),
        "",
    );
    view! {
        <ZeroBillsBanner
            count=report.totals.zero_bills
            bills_path=routes::build_bills_path(report.from, report.to)
        />
        <StatGrid cards />
        <section class="card report-card">
            <h2>"Doanh thu theo ngày"</h2>
            <BarChart rows=day_bars series=DAY_SERIES has_table=false />
        </section>
        <section class="card report-card">
            <header class="page-header">
                <h2>"Bảng doanh thu theo ngày"</h2>
                <ExportButton file=export_file />
            </header>
            <p class="settings-hint">
                {describe_day_table_title(report.from, report.to, &clock)}
            </p>
            {day_table}
            <p class="settings-hint">{NET_NOTE}</p>
        </section>
        <div class="report-columns">
            <NameAmountCard
                title="Theo loại bàn"
                headers=TABLE_TYPE_HEADERS
                rows=report.by_table_type
            />
            <NameAmountCard
                title="Theo danh mục"
                headers=CATEGORY_HEADERS
                rows=report.by_category
            />
            <NameAmountCard
                title="Khuyến mãi"
                headers=PROMOTION_HEADERS
                rows=report.top_promotions
            />
        </div>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::report::Totals;

    use super::*;

    fn report() -> RevenueReport {
        RevenueReport {
            from: chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
            to: chrono::NaiveDate::from_ymd_opt(2026, 12, 13).unwrap(),
            totals: Totals {
                gross: 150_000,
                received: 144_000,
                bill_count: 4,
                ..Totals::default()
            },
            previous: Totals {
                gross: 100_000,
                received: 100_000,
                bill_count: 2,
                ..Totals::default()
            },
            by_day: vec![],
            by_table_type: vec![],
            by_category: vec![],
            top_promotions: vec![],
            zero_bill_ids: vec![],
        }
    }

    #[test]
    fn the_chips_offer_the_week_the_month_and_the_quarter() {
        assert_eq!(
            list_kind_options()
                .into_iter()
                .map(|option| (option.key, option.label))
                .collect::<Vec<_>>(),
            vec![
                (String::from("week"), String::from("Tuần")),
                (String::from("month"), String::from("Tháng")),
                (String::from("quarter"), String::from("Quý")),
            ]
        );
    }

    #[test]
    fn a_kind_key_picks_its_kind_and_anything_else_falls_back_to_the_week() {
        assert_eq!(
            ["week", "month", "quarter", "day", "bogus", ""].map(pick_kind),
            [
                PeriodKind::Week,
                PeriodKind::Month,
                PeriodKind::Quarter,
                PeriodKind::Week,
                PeriodKind::Week,
                PeriodKind::Week,
            ]
        );
    }

    #[test]
    fn stepping_goes_back_freely_forward_up_to_now_and_back_no_further_than_the_limit() {
        assert_eq!(
            [
                step_offset(0, -1),
                step_offset(-3, 1),
                step_offset(0, 1),
                step_offset(-MAX_PERIOD_OFFSET, -1),
            ],
            [-1, -2, 0, -MAX_PERIOD_OFFSET]
        );
    }

    #[test]
    fn an_offset_belongs_to_the_kind_it_was_stepped_in_and_a_new_kind_starts_at_now() {
        assert_eq!(
            [
                read_offset(PeriodKind::Month, (PeriodKind::Month, -2)),
                read_offset(PeriodKind::Quarter, (PeriodKind::Month, -2)),
            ],
            [-2, 0]
        );
    }

    #[test]
    fn the_cards_compare_every_figure_and_the_bill_count_with_the_previous_period() {
        let cards = build_revenue_cards(&report());
        assert_eq!(
            (
                cards.len(),
                cards[0].label,
                cards[0].value.as_str(),
                cards[0].compare.map(|compare| compare.describe()),
                cards.last().map(|card| card.label),
                cards
                    .last()
                    .and_then(|card| card.compare)
                    .map(|compare| compare.describe()),
            ),
            (
                8,
                "Doanh thu",
                "150.000 đ",
                Some(String::from("▲ 50% so với kỳ trước")),
                Some("Số hóa đơn"),
                Some(String::from("▲ 100% so với kỳ trước")),
            )
        );
    }

    #[test]
    fn the_day_table_numbers_the_days_and_ends_with_the_total_under_the_net_column() {
        let days = [
            DayRow {
                day: chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
                game: 100_000,
                product: 50_000,
                discount_game: 5_000,
                discount_product: 1_000,
                received: 144_000,
                purchases: 30_000,
            },
            DayRow {
                day: chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap(),
                purchases: 200_000,
                ..DayRow::default()
            },
        ];
        assert_eq!(
            build_day_table(&days, &LocalClock::default()),
            [
                [
                    "1",
                    "07/12/2026 8:00:00 SA",
                    "08/12/2026 7:59:00 SA",
                    "100.000",
                    "50.000",
                    "5.000",
                    "1.000",
                    "30.000",
                    "114.000",
                ],
                [
                    "2",
                    "08/12/2026 8:00:00 SA",
                    "09/12/2026 7:59:00 SA",
                    "0",
                    "0",
                    "0",
                    "0",
                    "200.000",
                    "-200.000",
                ],
                ["", "", "", "", "", "", "", "Tổng cộng", "-86.000"],
            ]
        );
    }

    #[test]
    fn the_export_file_covers_the_period_on_screen_and_is_named_by_its_first_and_last_day() {
        let query = RevenueQuery {
            kind: PeriodKind::Week,
            offset: -2,
        };
        assert_eq!(
            build_export_file(query, &report()),
            ExportFile {
                path: String::from("/api/reports/revenue/export?kind=week&offset=-2"),
                name: String::from("doanh-thu-2026-12-07_2026-12-13.xlsx"),
            }
        );
    }
}
