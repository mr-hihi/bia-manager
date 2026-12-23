use bia_core::catalog::TaxGroup;
use bia_core::clock::{LocalClock, Period, PeriodKind};
use bia_core::ids::UtcMs;
use bia_core::money::{Vnd, format_money};
use bia_core::perm;
use bia_core::report::describe_date_range;
use bia_core::sync::paths;
use bia_core::tax::profile::Branch;
use bia_core::tax::summary::{
    TAX_PERIOD_KINDS, TaxQuery, TaxSummary, describe_tax_file_name, describe_tax_period,
};
use chrono::Datelike;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::export_button::{ExportButton, ExportFile};
use crate::components::load_state::{OnlineOnly, render_report_state};
use crate::components::report_cards::{CardSpec, ReloadBar, StatGrid};
use crate::shell::{Banner, BannerKind};
use crate::sync::use_sync;
use crate::ui::{ChangeInput, ChipOption, Chips, Field, RequirePerm, render_table};

const NO_DAYS_TEXT: &str = "Chưa có doanh thu trong kỳ này";
const INVALID_PERIOD_TEXT: &str = "Chọn năm và kỳ hợp lệ để xem thuế";
const TAX_HEADERS: [&str; 5] = ["Nhóm", "Doanh thu", "GTGT", "TNCN được trừ", "TNCN"];
const FOOTER_NOTE: &str = "Số liệu là bảng đối chiếu để nhập vào eTax / dịch vụ công; các điểm \"Chưa kiểm\" xem ở trang Cài đặt thuế.";
const MONTHS_PER_YEAR: u32 = 12;
const QUARTERS_PER_YEAR: u32 = 4;
const HALVES_PER_YEAR: u32 = 2;
const MONTHS_PER_QUARTER: u32 = 3;
const FIRST_NUMBER: u32 = 1;
const HUNDRED_MILLION: Vnd = 100_000_000;
const TENTHS_PER_BILLION: i64 = 10;

fn describe_kind(kind: PeriodKind) -> &'static str {
    match kind {
        PeriodKind::Month => "Tháng",
        PeriodKind::Quarter => "Quý",
        PeriodKind::Half => "6 tháng",
        PeriodKind::Year => "Năm",
        PeriodKind::Day => "Ngày",
        PeriodKind::Week => "Tuần",
    }
}

fn build_kind_options() -> Vec<ChipOption> {
    TAX_PERIOD_KINDS
        .into_iter()
        .map(|kind| ChipOption {
            key: kind.name().to_owned(),
            label: describe_kind(kind).to_owned(),
            count: None,
        })
        .collect()
}

fn parse_kind(key: &str) -> Option<PeriodKind> {
    TAX_PERIOD_KINDS.into_iter().find(|kind| kind.name() == key)
}

fn count_numbers(kind: PeriodKind) -> u32 {
    match kind {
        PeriodKind::Month => MONTHS_PER_YEAR,
        PeriodKind::Quarter => QUARTERS_PER_YEAR,
        PeriodKind::Half => HALVES_PER_YEAR,
        PeriodKind::Year | PeriodKind::Day | PeriodKind::Week => FIRST_NUMBER,
    }
}

fn describe_number(kind: PeriodKind, number: u32) -> String {
    match (kind, number) {
        (PeriodKind::Half, 1) => String::from("6 tháng đầu"),
        (PeriodKind::Half, _) => String::from("6 tháng cuối"),
        _ => format!("{} {number}", describe_kind(kind)),
    }
}

fn build_number_options(kind_key: &str) -> Vec<ChipOption> {
    let Some(kind) = parse_kind(kind_key).filter(|kind| *kind != PeriodKind::Year) else {
        return Vec::new();
    };
    (FIRST_NUMBER..=count_numbers(kind))
        .map(|number| ChipOption {
            key: number.to_string(),
            label: describe_number(kind, number),
            count: None,
        })
        .collect()
}

fn fit_number(kind_key: &str, number_text: &str) -> String {
    let fitted = parse_kind(kind_key)
        .zip(number_text.trim().parse::<u32>().ok())
        .filter(|(kind, number)| (FIRST_NUMBER..=count_numbers(*kind)).contains(number))
        .map_or(FIRST_NUMBER, |(_, number)| number);
    fitted.to_string()
}

fn read_query(kind_key: &str, year_text: &str, number_text: &str) -> Option<TaxQuery> {
    let query = TaxQuery {
        kind: parse_kind(kind_key)?,
        year: year_text.trim().parse().ok()?,
        n: fit_number(kind_key, number_text).parse().ok()?,
    };
    query.resolve_period().map(|_| query)
}

fn find_default_query(clock: &LocalClock, now: UtcMs) -> TaxQuery {
    let today = clock.local_date(now);
    TaxQuery {
        kind: PeriodKind::Quarter,
        year: today.year(),
        n: (today.month() - 1) / MONTHS_PER_QUARTER + FIRST_NUMBER,
    }
}

fn describe_threshold(threshold: Vnd) -> String {
    if threshold % HUNDRED_MILLION != 0 {
        return format_money(threshold);
    }
    let tenths = threshold / HUNDRED_MILLION;
    let whole = tenths / TENTHS_PER_BILLION;
    match tenths % TENTHS_PER_BILLION {
        0 => format!("{whole} tỷ"),
        tenth => format!("{whole},{tenth} tỷ"),
    }
}

fn describe_branch(branch: Branch, threshold: Vnd) -> String {
    let limit = describe_threshold(threshold);
    match branch {
        Branch::Over1B => format!("> {limit}: nộp GTGT và TNCN theo tỷ lệ"),
        Branch::UpTo1B | Branch::Auto => format!("≤ {limit}: chỉ thông báo doanh thu"),
    }
}

fn describe_period_unit(period: Period) -> &'static str {
    match period {
        Period::Month(..) => "tháng",
        Period::Quarter(..) => "quý",
        _ => "kỳ",
    }
}

fn describe_crossing(summary: &TaxSummary) -> Option<String> {
    let (first_day, last_day) = summary.period.bounds();
    let crossed_on = summary
        .crossed_on
        .filter(|day| (first_day..=last_day).contains(day))?;
    Some(format!(
        "Doanh thu lũy kế đã vượt {} ngày {} — khai thuế từ {} này, đăng ký hóa đơn điện tử trong 30 ngày",
        describe_threshold(summary.threshold),
        crossed_on.format("%d/%m"),
        describe_period_unit(summary.period),
    ))
}

fn build_day_headers() -> Vec<&'static str> {
    ["Ngày"]
        .into_iter()
        .chain(TaxGroup::ALL.map(TaxGroup::label))
        .chain(["Tổng"])
        .collect()
}

fn describe_amounts(amounts: &[Vnd]) -> Vec<String> {
    amounts.iter().map(|amount| format_money(*amount)).collect()
}

fn build_day_rows(summary: &TaxSummary) -> Vec<Vec<String>> {
    if summary.days.is_empty() {
        return Vec::new();
    }
    let days = summary.days.iter().map(|day| {
        let mut cells = vec![describe_date_range(day.date, day.date)];
        cells.extend(describe_amounts(&day.by_group));
        cells.push(format_money(day.total));
        cells
    });
    let mut total = vec![String::from("Cộng kỳ")];
    total.extend(describe_amounts(&summary.by_group));
    total.push(format_money(summary.total));
    days.chain(std::iter::once(total)).collect()
}

fn build_tax_rows(summary: &TaxSummary) -> Vec<Vec<String>> {
    let groups = TaxGroup::ALL.into_iter().map(|group| {
        let index = group.index();
        let mut cells = vec![group.label().to_owned()];
        cells.extend(describe_amounts(&[
            summary.by_group[index],
            summary.vat[index],
            summary.pit_deducted[index],
            summary.pit[index],
        ]));
        cells
    });
    let mut total = vec![String::from("Cộng")];
    total.extend(describe_amounts(&[
        summary.total,
        summary.vat_total(),
        summary.pit_deducted.iter().sum(),
        summary.pit_total(),
    ]));
    groups.chain(std::iter::once(total)).collect()
}

fn build_revenue_cards(summary: &TaxSummary) -> Vec<CardSpec> {
    vec![
        CardSpec::plain("Doanh thu kỳ", format_money(summary.total)),
        CardSpec::plain("Lũy kế từ đầu năm", format_money(summary.ytd_total)),
        CardSpec::plain("Hóa đơn hủy", summary.cancelled_count.to_string())
            .with_hint("Không tính vào doanh thu"),
    ]
}

fn build_tax_cards(summary: &TaxSummary) -> Vec<CardSpec> {
    vec![
        CardSpec::plain("GTGT phải nộp", format_money(summary.vat_total())),
        CardSpec::plain("TNCN trước giảm", format_money(summary.pit_total())),
        CardSpec::plain("Giảm TNCN", format_money(summary.pit_reduction)),
        CardSpec::plain("TNCN còn nộp", format_money(summary.pit_due)),
        CardSpec::plain("Mức trừ còn lại", format_money(summary.deduction_left))
            .with_hint("Còn được trừ vào doanh thu tính thuế TNCN của kỳ sau"),
    ]
}

#[derive(Clone, Copy)]
struct TaxPeriodInput {
    kind: RwSignal<String>,
    year: RwSignal<String>,
    number: RwSignal<String>,
}

impl TaxPeriodInput {
    fn new(query: TaxQuery) -> TaxPeriodInput {
        TaxPeriodInput {
            kind: RwSignal::new(query.kind.name().to_owned()),
            year: RwSignal::new(query.year.to_string()),
            number: RwSignal::new(query.n.to_string()),
        }
    }

    fn read(&self) -> Option<TaxQuery> {
        self.kind.with(|kind| {
            self.year
                .with(|year| self.number.with(|number| read_query(kind, year, number)))
        })
    }
}

#[component]
pub fn TaxPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::DOANHTHU_XEM>
            <Tax />
        </RequirePerm>
    }
}

#[component]
fn Tax() -> impl IntoView {
    let sync = use_sync();
    let default_query = sync
        .catalog
        .with_untracked(|catalog| find_default_query(&catalog.clock(), sync.now()));
    let input = TaxPeriodInput::new(default_query);
    let query = Memo::new(move |_| input.read());
    Effect::new(move |_| {
        let kind = input.kind.get();
        let fitted = input
            .number
            .with_untracked(|number| fit_number(&kind, number));
        if input.number.with_untracked(|number| *number != fitted) {
            input.number.set(fitted);
        }
    });
    view! {
        <section class="tax-page">
            <header class="page-header">
                <h1>"Thuế"</h1>
            </header>
            <TaxPeriodPicker input />
            <OnlineOnly>
                <TaxSummaryView query />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn TaxPeriodPicker(input: TaxPeriodInput) -> impl IntoView {
    let numbers = Memo::new(move |_| input.kind.with(|kind| build_number_options(kind)));
    view! {
        <Chips options=Signal::stored(build_kind_options()) selected=input.kind />
        <Show when=move || numbers.with(|options| !options.is_empty())>
            <Chips options=numbers selected=input.number />
        </Show>
        <div class="form-grid">
            <Field label="Năm">
                <ChangeInput value=input.year name="year" kind="number" />
            </Field>
        </div>
    }
}

#[component]
fn TaxSummaryView(query: Memo<Option<TaxQuery>>) -> impl IntoView {
    let api = use_api();
    let report = LocalResource::new(move || {
        let path = query
            .get()
            .map(|query| format!("{}{}", paths::TAX_SUMMARY, query.to_query()));
        async move {
            match path {
                Some(path) => api.get::<TaxSummary>(&path).await.map(Some),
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
                "Không tải được số liệu thuế",
                |loaded| match loaded {
                    Some(summary) => view! { <TaxSummaryBody summary query /> }.into_any(),
                    None => view! { <p class="empty-state">{INVALID_PERIOD_TEXT}</p> }.into_any(),
                },
            )
        }}
    }
}

#[component]
fn TaxSummaryBody(summary: TaxSummary, query: Memo<Option<TaxQuery>>) -> impl IntoView {
    let crossing = describe_crossing(&summary).map(|text| (text, BannerKind::Warning));
    let tax_block = summary.is_taxed().then(|| {
        view! {
            <section class="tax-block">
                <h2>"Thuế phải nộp"</h2>
                <StatGrid cards=build_tax_cards(&summary) />
                {render_table(&TAX_HEADERS, build_tax_rows(&summary), "")}
            </section>
        }
    });
    view! {
        <div class="tax-summary">
            <p class="settings-hint">
                {describe_tax_period(summary.period)} " — "
                {describe_branch(summary.branch, summary.threshold)}
            </p>
            <Banner message=Signal::stored(crossing) />
            <StatGrid cards=build_revenue_cards(&summary) />
            {render_table(&build_day_headers(), build_day_rows(&summary), NO_DAYS_TEXT)}
            {tax_block}
            <ExportButton file=Signal::derive(move || query.get().and_then(build_export_file)) />
            <p class="settings-hint">{FOOTER_NOTE}</p>
        </div>
    }
}

fn build_export_file(query: TaxQuery) -> Option<ExportFile> {
    query.resolve_period().map(|period| ExportFile {
        path: format!("{}{}", paths::TAX_EXPORT, query.to_query()),
        name: describe_tax_file_name(period),
    })
}

#[cfg(test)]
mod tests {
    use bia_core::tax::profile::TaxProfile;
    use bia_core::tax::summary::{TaxDayRow, TaxLedger, summarize_period};
    use chrono::NaiveDate;

    use super::*;

    const ONE_BILLION: Vnd = 1_000_000_000;
    const AFTERNOON_MINUTE: u16 = 14 * 60;

    fn day(month: u32, day_of_month: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day_of_month).unwrap()
    }

    fn summary_of(profile: &TaxProfile, period: Period, days: Vec<TaxDayRow>) -> TaxSummary {
        summarize_period(
            profile,
            period,
            TaxLedger {
                days,
                cancelled_count: 2,
            },
        )
    }

    fn year_of_one_and_a_half_billion() -> TaxSummary {
        let profile = TaxProfile {
            vat_reduction_pct: 0,
            ..TaxProfile::default()
        };
        summary_of(
            &profile,
            Period::Year(2026),
            vec![
                TaxDayRow::new(day(3, 1), [0, ONE_BILLION, 0, 0]),
                TaxDayRow::new(day(9, 1), [0, 0, ONE_BILLION / 2, 0]),
            ],
        )
    }

    #[test]
    fn the_period_kinds_are_month_quarter_half_and_year_in_that_order() {
        assert_eq!(
            build_kind_options()
                .into_iter()
                .map(|option| (option.key, option.label))
                .collect::<Vec<_>>(),
            [
                ("month", "Tháng"),
                ("quarter", "Quý"),
                ("half", "6 tháng"),
                ("year", "Năm"),
            ]
            .map(|(key, label)| (key.to_owned(), label.to_owned()))
        );
    }

    #[test]
    fn each_kind_offers_the_numbers_it_has_and_a_year_offers_none() {
        let labels = |kind: &str| {
            build_number_options(kind)
                .into_iter()
                .map(|option| option.label)
                .collect::<Vec<_>>()
        };
        let months = labels("month");
        assert_eq!(
            (
                months.len(),
                months[11].as_str(),
                labels("quarter"),
                labels("half"),
                labels("year"),
                labels("week"),
            ),
            (
                12,
                "Tháng 12",
                ["Quý 1", "Quý 2", "Quý 3", "Quý 4"]
                    .map(String::from)
                    .to_vec(),
                ["6 tháng đầu", "6 tháng cuối"].map(String::from).to_vec(),
                Vec::<String>::new(),
                Vec::<String>::new(),
            )
        );
    }

    #[test]
    fn a_number_outside_the_kind_falls_back_to_the_first() {
        assert_eq!(
            [
                fit_number("month", "12"),
                fit_number("quarter", "5"),
                fit_number("half", "0"),
                fit_number("year", "3"),
                fit_number("quarter", "x"),
                fit_number("nothing", "2"),
            ],
            ["12", "1", "1", "1", "1", "1"]
        );
    }

    #[test]
    fn the_chosen_period_reads_into_a_query_only_when_the_year_is_in_range() {
        assert_eq!(
            [
                read_query("month", "2026", "3"),
                read_query("year", " 2026 ", "9"),
                read_query("quarter", "abc", "1"),
                read_query("day", "2026", "1"),
                read_query("year", "1999", "1"),
            ],
            [
                Some(TaxQuery {
                    kind: PeriodKind::Month,
                    year: 2026,
                    n: 3
                }),
                Some(TaxQuery {
                    kind: PeriodKind::Year,
                    year: 2026,
                    n: 1
                }),
                None,
                None,
                None,
            ]
        );
    }

    #[test]
    fn the_page_opens_on_the_quarter_of_today() {
        let clock = LocalClock::default();
        assert_eq!(
            find_default_query(&clock, clock.from_local(day(11, 5), AFTERNOON_MINUTE)),
            TaxQuery {
                kind: PeriodKind::Quarter,
                year: 2026,
                n: 4
            }
        );
    }

    #[test]
    fn the_threshold_reads_in_billions_and_the_branch_names_it() {
        assert_eq!(
            (
                [ONE_BILLION, 2_500_000_000, 1_150_000_000].map(describe_threshold),
                describe_branch(Branch::UpTo1B, ONE_BILLION),
                describe_branch(Branch::Over1B, 2_500_000_000),
            ),
            (
                [
                    String::from("1 tỷ"),
                    String::from("2,5 tỷ"),
                    String::from("1.150.000.000 đ")
                ],
                String::from("≤ 1 tỷ: chỉ thông báo doanh thu"),
                String::from("> 2,5 tỷ: nộp GTGT và TNCN theo tỷ lệ"),
            )
        );
    }

    #[test]
    fn the_crossing_warning_shows_only_in_the_period_where_the_threshold_was_crossed() {
        let profile = TaxProfile {
            vat_reduction_pct: 0,
            ..TaxProfile::default()
        };
        let days = vec![
            TaxDayRow::new(day(2, 10), [0, 600_000_000, 0, 0]),
            TaxDayRow::new(day(8, 20), [0, 600_000_000, 0, 0]),
        ];
        let warnings = [
            summary_of(&profile, Period::Quarter(2026, 1), days.clone()),
            summary_of(&profile, Period::Quarter(2026, 3), days.clone()),
            summary_of(&profile, Period::Quarter(2026, 4), days),
        ]
        .map(|summary| describe_crossing(&summary));
        assert_eq!(
            warnings,
            [
                None,
                Some(String::from(
                    "Doanh thu lũy kế đã vượt 1 tỷ ngày 20/08 — khai thuế từ quý này, đăng ký hóa đơn điện tử trong 30 ngày"
                )),
                None,
            ]
        );
    }

    #[test]
    fn the_day_table_lists_each_day_by_group_and_ends_with_the_period_total() {
        let summary = year_of_one_and_a_half_billion();
        assert_eq!(
            (build_day_headers(), build_day_rows(&summary)),
            (
                vec![
                    "Ngày",
                    "Hàng hóa",
                    "Dịch vụ — bi-a",
                    "Ăn uống tại bàn",
                    "Khác",
                    "Tổng"
                ],
                vec![
                    [
                        "01/03/2026",
                        "0 đ",
                        "1.000.000.000 đ",
                        "0 đ",
                        "0 đ",
                        "1.000.000.000 đ"
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                    [
                        "01/09/2026",
                        "0 đ",
                        "0 đ",
                        "500.000.000 đ",
                        "0 đ",
                        "500.000.000 đ"
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                    [
                        "Cộng kỳ",
                        "0 đ",
                        "1.000.000.000 đ",
                        "500.000.000 đ",
                        "0 đ",
                        "1.500.000.000 đ"
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                ]
            )
        );
    }

    #[test]
    fn a_period_without_revenue_has_no_day_rows() {
        let summary = summary_of(&TaxProfile::default(), Period::Month(2026, 5), Vec::new());
        assert_eq!(build_day_rows(&summary), Vec::<Vec<String>>::new());
    }

    #[test]
    fn the_tax_table_gives_each_group_its_revenue_vat_deduction_and_pit() {
        let summary = year_of_one_and_a_half_billion();
        assert_eq!(
            build_tax_rows(&summary),
            [
                ["Hàng hóa", "0 đ", "0 đ", "0 đ", "0 đ"],
                [
                    "Dịch vụ — bi-a",
                    "1.000.000.000 đ",
                    "50.000.000 đ",
                    "1.000.000.000 đ",
                    "0 đ"
                ],
                [
                    "Ăn uống tại bàn",
                    "500.000.000 đ",
                    "15.000.000 đ",
                    "0 đ",
                    "7.500.000 đ"
                ],
                ["Khác", "0 đ", "0 đ", "0 đ", "0 đ"],
                [
                    "Cộng",
                    "1.500.000.000 đ",
                    "65.000.000 đ",
                    "1.000.000.000 đ",
                    "7.500.000 đ"
                ],
            ]
            .map(|cells| cells.map(str::to_owned).to_vec())
            .to_vec()
        );
    }

    #[test]
    fn the_cards_carry_the_revenue_the_cancelled_count_and_the_tax_due() {
        let summary = year_of_one_and_a_half_billion();
        let pairs = |cards: Vec<CardSpec>| {
            cards
                .into_iter()
                .map(|card| (card.label, card.value))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (
                pairs(build_revenue_cards(&summary)),
                pairs(build_tax_cards(&summary))
            ),
            (
                vec![
                    ("Doanh thu kỳ", String::from("1.500.000.000 đ")),
                    ("Lũy kế từ đầu năm", String::from("1.500.000.000 đ")),
                    ("Hóa đơn hủy", String::from("2")),
                ],
                vec![
                    ("GTGT phải nộp", String::from("65.000.000 đ")),
                    ("TNCN trước giảm", String::from("7.500.000 đ")),
                    ("Giảm TNCN", String::from("2.250.000 đ")),
                    ("TNCN còn nộp", String::from("5.250.000 đ")),
                    ("Mức trừ còn lại", String::from("0 đ")),
                ]
            )
        );
    }
}
