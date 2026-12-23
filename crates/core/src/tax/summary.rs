use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::profile::{Branch, MAX_TAX_YEAR, MIN_TAX_YEAR, TaxProfile};
use crate::bill::TAX_GROUP_COUNT;
use crate::clock::{Period, PeriodKind};
use crate::list::QueryString;
use crate::money::Vnd;
use crate::report::describe_date_range;

const BASIS_POINTS_DENOMINATOR: i128 = 10_000;
const PERCENT_DENOMINATOR: i128 = 100;
const MONTH_COUNT: u32 = 12;
const QUARTER_COUNT: u32 = 4;
const HALF_COUNT: u32 = 2;
const FIRST_NUMBER: u32 = 1;

pub const TAX_PERIOD_KINDS: [PeriodKind; 4] = [
    PeriodKind::Month,
    PeriodKind::Quarter,
    PeriodKind::Half,
    PeriodKind::Year,
];

fn first_number() -> u32 {
    FIRST_NUMBER
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxQuery {
    pub kind: PeriodKind,
    pub year: i32,
    #[serde(default = "first_number")]
    pub n: u32,
}

impl TaxQuery {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add("kind", self.kind.name())
            .add("year", self.year)
            .add("n", self.n)
            .render()
    }

    pub fn resolve_period(&self) -> Option<Period> {
        if !(MIN_TAX_YEAR..=MAX_TAX_YEAR).contains(&self.year) {
            return None;
        }
        let year = self.year;
        let number = self.n;
        let is_within = |count: u32| (FIRST_NUMBER..=count).contains(&number);
        match self.kind {
            PeriodKind::Month => is_within(MONTH_COUNT).then_some(Period::Month(year, number)),
            PeriodKind::Quarter => {
                is_within(QUARTER_COUNT).then_some(Period::Quarter(year, number))
            }
            PeriodKind::Half => is_within(HALF_COUNT).then_some(Period::Half(year, number)),
            PeriodKind::Year => Some(Period::Year(year)),
            PeriodKind::Day | PeriodKind::Week => None,
        }
    }
}

pub fn describe_tax_period(period: Period) -> String {
    match period {
        Period::Month(year, month) => format!("Tháng {month}/{year}"),
        Period::Quarter(year, quarter) => format!("Quý {quarter}/{year}"),
        Period::Half(year, 1) => format!("6 tháng đầu năm {year}"),
        Period::Half(year, _) => format!("6 tháng cuối năm {year}"),
        Period::Year(year) => format!("Năm {year}"),
        Period::Day(_) | Period::Week(_) => {
            let (from, to) = period.bounds();
            describe_date_range(from, to)
        }
    }
}

pub fn describe_tax_file_name(period: Period) -> String {
    match period {
        Period::Month(year, month) => format!("thue-{year}-thang-{month:02}.xlsx"),
        Period::Quarter(year, quarter) => format!("thue-{year}-quy-{quarter}.xlsx"),
        Period::Half(year, half) => format!("thue-{year}-6-thang-{half}.xlsx"),
        Period::Year(year) => format!("thue-{year}-nam.xlsx"),
        Period::Day(_) | Period::Week(_) => {
            let (from, to) = period.bounds();
            format!("thue-{from}-{to}.xlsx")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxDayRow {
    pub date: NaiveDate,
    pub by_group: [Vnd; TAX_GROUP_COUNT],
    pub total: Vnd,
}

impl TaxDayRow {
    pub fn new(date: NaiveDate, by_group: [Vnd; TAX_GROUP_COUNT]) -> TaxDayRow {
        TaxDayRow {
            date,
            by_group,
            total: by_group.iter().sum(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxLedger {
    pub days: Vec<TaxDayRow>,
    pub cancelled_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxSummary {
    pub period: Period,
    pub branch: Branch,
    pub threshold: Vnd,
    pub days: Vec<TaxDayRow>,
    pub by_group: [Vnd; TAX_GROUP_COUNT],
    pub total: Vnd,
    pub ytd_total: Vnd,
    pub crossed_on: Option<NaiveDate>,
    pub vat: [Vnd; TAX_GROUP_COUNT],
    pub pit_deducted: [Vnd; TAX_GROUP_COUNT],
    pub pit: [Vnd; TAX_GROUP_COUNT],
    pub pit_reduction: Vnd,
    pub pit_due: Vnd,
    pub deduction_left: Vnd,
    pub cancelled_count: i64,
}

impl TaxSummary {
    pub fn vat_total(&self) -> Vnd {
        self.vat.iter().sum()
    }

    pub fn pit_total(&self) -> Vnd {
        self.pit.iter().sum()
    }

    pub fn is_taxed(&self) -> bool {
        self.branch == Branch::Over1B
    }
}

#[derive(Debug, Default)]
struct TaxAmounts {
    vat: [Vnd; TAX_GROUP_COUNT],
    pit_deducted: [Vnd; TAX_GROUP_COUNT],
    pit: [Vnd; TAX_GROUP_COUNT],
}

pub fn summarize_period(profile: &TaxProfile, period: Period, ledger: TaxLedger) -> TaxSummary {
    let (first_day, last_day) = period.bounds();
    let year_start = NaiveDate::from_ymd_opt(first_day.year(), 1, 1).unwrap_or(first_day);
    let mut days = ledger.days;
    days.retain(|day| day.date >= year_start && day.date <= last_day);
    days.sort_by_key(|day| day.date);
    let (before, in_period): (Vec<TaxDayRow>, Vec<TaxDayRow>) =
        days.into_iter().partition(|day| day.date < first_day);
    let ytd_before: Vnd = before.iter().map(|day| day.total).sum();
    let by_group = sum_by_group(&in_period);
    let total = by_group.iter().sum();
    let ytd_total = ytd_before + total;
    let branch = resolve_branch(profile, ytd_total);
    let amounts = match branch {
        Branch::Over1B => compute_amounts(
            profile,
            &in_period,
            find_deduction_left(profile, ytd_before),
        ),
        Branch::Auto | Branch::UpTo1B => TaxAmounts::default(),
    };
    let pit_total: Vnd = amounts.pit.iter().sum();
    let pit_reduction = match branch {
        Branch::Over1B => compute_pit_reduction(profile, first_day.year(), pit_total),
        Branch::Auto | Branch::UpTo1B => 0,
    };
    TaxSummary {
        period,
        branch,
        threshold: profile.threshold,
        crossed_on: find_crossed_on(&before, &in_period, profile.threshold),
        days: in_period,
        by_group,
        total,
        ytd_total,
        vat: amounts.vat,
        pit_deducted: amounts.pit_deducted,
        pit: amounts.pit,
        pit_reduction,
        pit_due: pit_total - pit_reduction,
        deduction_left: find_deduction_left(profile, ytd_total),
        cancelled_count: ledger.cancelled_count,
    }
}

fn find_deduction_left(profile: &TaxProfile, revenue_so_far: Vnd) -> Vnd {
    let cap = profile.pit_deduction_cap.max(0);
    cap - revenue_so_far.max(0).min(cap)
}

fn resolve_branch(profile: &TaxProfile, ytd_total: Vnd) -> Branch {
    match profile.branch {
        Branch::Auto if ytd_total > profile.threshold => Branch::Over1B,
        Branch::Auto => Branch::UpTo1B,
        chosen => chosen,
    }
}

fn sum_by_group(days: &[TaxDayRow]) -> [Vnd; TAX_GROUP_COUNT] {
    let mut sums = [0; TAX_GROUP_COUNT];
    for day in days {
        for (sum, amount) in sums.iter_mut().zip(day.by_group) {
            *sum += amount;
        }
    }
    sums
}

fn find_crossed_on(
    before: &[TaxDayRow],
    in_period: &[TaxDayRow],
    threshold: Vnd,
) -> Option<NaiveDate> {
    let mut cumulative: Vnd = 0;
    before.iter().chain(in_period).find_map(|day| {
        cumulative += day.total;
        (cumulative > threshold).then_some(day.date)
    })
}

fn compute_amounts(
    profile: &TaxProfile,
    days: &[TaxDayRow],
    deduction_available: Vnd,
) -> TaxAmounts {
    let by_group = sum_by_group(days);
    let pit_deducted = allocate_deduction(profile, by_group, deduction_available);
    let mut vat = [0; TAX_GROUP_COUNT];
    let mut pit = [0; TAX_GROUP_COUNT];
    for (index, rate) in profile.rates.iter().enumerate() {
        vat[index] = compute_vat(profile, days, index);
        pit[index] = round_half_up(
            i128::from(by_group[index] - pit_deducted[index]) * i128::from(rate.pit_bp),
            BASIS_POINTS_DENOMINATOR,
        );
    }
    TaxAmounts {
        vat,
        pit_deducted,
        pit,
    }
}

fn compute_pit_reduction(profile: &TaxProfile, year: i32, pit_total: Vnd) -> Vnd {
    if !profile.pit_reduction_years.contains(&year) {
        return 0;
    }
    round_half_up(
        i128::from(pit_total) * i128::from(profile.pit_reduction_pct),
        PERCENT_DENOMINATOR,
    )
}

fn compute_vat(profile: &TaxProfile, days: &[TaxDayRow], group_index: usize) -> Vnd {
    let vat_bp = i128::from(profile.rates[group_index].vat_bp);
    let (reduced, full): (Vec<&TaxDayRow>, Vec<&TaxDayRow>) = days.iter().partition(|day| {
        profile
            .vat_reduction_until
            .is_some_and(|last_reduced_day| day.date <= last_reduced_day)
    });
    let sum_of = |rows: Vec<&TaxDayRow>| -> i128 {
        rows.iter()
            .map(|day| i128::from(day.by_group[group_index]))
            .sum()
    };
    let reduced_rate = vat_bp * (PERCENT_DENOMINATOR - i128::from(profile.vat_reduction_pct));
    let full_rate = vat_bp * PERCENT_DENOMINATOR;
    round_half_up(
        sum_of(reduced) * reduced_rate + sum_of(full) * full_rate,
        BASIS_POINTS_DENOMINATOR * PERCENT_DENOMINATOR,
    )
}

fn allocate_deduction(
    profile: &TaxProfile,
    by_group: [Vnd; TAX_GROUP_COUNT],
    available: Vnd,
) -> [Vnd; TAX_GROUP_COUNT] {
    let mut order: Vec<usize> = (0..TAX_GROUP_COUNT).collect();
    order.sort_by_key(|index| std::cmp::Reverse(profile.rates[*index].pit_bp));
    let mut left = available.max(0);
    let mut deducted = [0; TAX_GROUP_COUNT];
    for index in order {
        let taken = left.min(by_group[index].max(0));
        deducted[index] = taken;
        left -= taken;
    }
    deducted
}

fn round_half_up(numerator: i128, denominator: i128) -> Vnd {
    let rounded = (2 * numerator + denominator).div_euclid(2 * denominator);
    Vnd::try_from(rounded).unwrap_or(if rounded < 0 { Vnd::MIN } else { Vnd::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::TaxGroup;

    const BILLION: Vnd = 1_000_000_000;

    fn day(month: u32, day_of_month: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day_of_month).unwrap()
    }

    fn revenue_of(group: TaxGroup, amount: Vnd) -> [Vnd; TAX_GROUP_COUNT] {
        let mut by_group = [0; TAX_GROUP_COUNT];
        by_group[group.index()] = amount;
        by_group
    }

    fn service_day(month: u32, day_of_month: u32, amount: Vnd) -> TaxDayRow {
        TaxDayRow::new(
            day(month, day_of_month),
            revenue_of(TaxGroup::Service, amount),
        )
    }

    fn without_vat_reduction() -> TaxProfile {
        TaxProfile {
            vat_reduction_pct: 0,
            ..TaxProfile::default()
        }
    }

    fn summarize(profile: &TaxProfile, period: Period, days: Vec<TaxDayRow>) -> TaxSummary {
        summarize_period(
            profile,
            period,
            TaxLedger {
                days,
                cancelled_count: 0,
            },
        )
    }

    fn quarterly_year() -> Vec<TaxDayRow> {
        vec![
            service_day(1, 10, 400_000_000),
            service_day(4, 10, 400_000_000),
            service_day(8, 10, 500_000_000),
            service_day(10, 10, 500_000_000),
        ]
    }

    fn quarter_summary(quarter: u32) -> TaxSummary {
        summarize(
            &without_vat_reduction(),
            Period::Quarter(2026, quarter),
            quarterly_year(),
        )
    }

    #[test]
    fn a_year_of_one_and_a_half_billion_gives_the_research_example() {
        let days = vec![
            TaxDayRow::new(day(3, 1), revenue_of(TaxGroup::Service, BILLION)),
            TaxDayRow::new(
                day(9, 1),
                revenue_of(TaxGroup::GoodsLinkedService, BILLION / 2),
            ),
        ];
        let summary = summarize(&without_vat_reduction(), Period::Year(2026), days);
        assert_eq!(
            (
                summary.branch,
                summary.total,
                summary.vat_total(),
                summary.pit_deducted,
                summary.pit_total(),
                summary.pit_reduction,
                summary.pit_due,
                summary.deduction_left,
            ),
            (
                Branch::Over1B,
                1_500_000_000,
                65_000_000,
                [0, BILLION, 0, 0],
                7_500_000,
                2_250_000,
                5_250_000,
                0,
            )
        );
    }

    #[test]
    fn the_vat_of_a_group_is_its_revenue_times_the_group_rate() {
        let summary = summarize(
            &without_vat_reduction(),
            Period::Year(2026),
            vec![
                TaxDayRow::new(day(3, 1), [BILLION, 0, 0, 0]),
                TaxDayRow::new(day(3, 2), [0, 0, 0, BILLION]),
            ],
        );
        assert_eq!(summary.vat, [10_000_000, 0, 0, 20_000_000]);
    }

    #[test]
    fn the_vat_rate_is_cut_only_for_days_up_to_the_last_reduced_day() {
        let profile = TaxProfile {
            vat_reduction_until: Some(day(2, 14)),
            ..TaxProfile::default()
        };
        let summary = summarize(
            &profile,
            Period::Month(2026, 2),
            vec![
                service_day(2, 14, 600_000_000),
                service_day(2, 15, 600_000_000),
            ],
        );
        assert_eq!(
            summary.vat[TaxGroup::Service.index()],
            24_000_000 + 30_000_000
        );
    }

    #[test]
    fn no_reduced_day_means_the_full_rate_for_every_day() {
        let profile = TaxProfile {
            vat_reduction_until: None,
            ..TaxProfile::default()
        };
        let summary = summarize(
            &profile,
            Period::Year(2026),
            vec![service_day(2, 14, 2 * BILLION)],
        );
        assert_eq!(summary.vat[TaxGroup::Service.index()], 100_000_000);
    }

    #[test]
    fn money_is_rounded_to_the_dong_with_half_up() {
        let profile = TaxProfile {
            branch: Branch::Over1B,
            pit_reduction_years: Vec::new(),
            ..without_vat_reduction()
        };
        let vat_of = |amount| {
            summarize(
                &profile,
                Period::Month(2026, 5),
                vec![service_day(5, 5, amount)],
            )
            .vat[TaxGroup::Service.index()]
        };
        assert_eq!(
            [vat_of(9), vat_of(10), vat_of(29), vat_of(30)],
            [0, 1, 1, 2]
        );
    }

    #[test]
    fn the_first_two_quarters_only_report_revenue_and_the_third_one_that_crosses_pays() {
        let [first, second, third] = [1, 2, 3].map(quarter_summary);
        assert_eq!(
            (
                first.branch,
                first.vat_total(),
                second.branch,
                second.pit_total(),
                third.branch,
                third.crossed_on,
                third.vat_total(),
            ),
            (
                Branch::UpTo1B,
                0,
                Branch::UpTo1B,
                0,
                Branch::Over1B,
                Some(day(8, 10)),
                25_000_000,
            )
        );
    }

    #[test]
    fn the_deduction_moves_from_one_quarter_to_the_next() {
        let summaries = [1, 2, 3, 4].map(quarter_summary);
        assert_eq!(
            summaries.map(|summary| (
                summary.deduction_left,
                summary.pit_deducted[1],
                summary.pit[1]
            )),
            [
                (600_000_000, 0, 0),
                (200_000_000, 0, 0),
                (0, 200_000_000, 6_000_000),
                (0, 0, 10_000_000),
            ]
        );
    }

    #[test]
    fn the_quarter_after_the_crossing_keeps_the_crossing_date_and_the_year_total() {
        let fourth = quarter_summary(4);
        assert_eq!(
            (fourth.crossed_on, fourth.ytd_total, fourth.total),
            (Some(day(8, 10)), 1_800_000_000, 500_000_000)
        );
    }

    #[test]
    fn the_pit_reduction_applies_only_to_the_years_listed() {
        let days_of_year = |year: i32| {
            vec![TaxDayRow::new(
                NaiveDate::from_ymd_opt(year, 6, 1).unwrap(),
                revenue_of(TaxGroup::Service, 2 * BILLION),
            )]
        };
        let [reduced, not_reduced] = [2026, 2028].map(|year| {
            let summary = summarize(
                &without_vat_reduction(),
                Period::Year(year),
                days_of_year(year),
            );
            (summary.pit_total(), summary.pit_reduction, summary.pit_due)
        });
        assert_eq!(
            (reduced, not_reduced),
            (
                (20_000_000, 6_000_000, 14_000_000),
                (20_000_000, 0, 20_000_000)
            )
        );
    }

    #[test]
    fn the_deduction_goes_to_the_group_with_the_highest_pit_rate_first() {
        let profile = TaxProfile {
            pit_deduction_cap: 800_000_000,
            ..without_vat_reduction()
        };
        let summary = summarize(
            &profile,
            Period::Year(2026),
            vec![TaxDayRow::new(
                day(6, 1),
                [BILLION, 300_000_000, 700_000_000, 0],
            )],
        );
        assert_eq!(
            (summary.pit_deducted, summary.deduction_left),
            ([0, 300_000_000, 500_000_000, 0], 0)
        );
    }

    #[test]
    fn a_forced_branch_overrides_the_revenue_of_the_year() {
        let branch_of = |branch: Branch, amount: Vnd| {
            let profile = TaxProfile {
                branch,
                ..without_vat_reduction()
            };
            summarize(
                &profile,
                Period::Year(2026),
                vec![service_day(6, 1, amount)],
            )
            .branch
        };
        assert_eq!(
            [
                branch_of(Branch::UpTo1B, 5 * BILLION),
                branch_of(Branch::Over1B, 100_000),
                branch_of(Branch::Auto, 5 * BILLION),
                branch_of(Branch::Auto, 100_000),
            ],
            [
                Branch::UpTo1B,
                Branch::Over1B,
                Branch::Over1B,
                Branch::UpTo1B
            ]
        );
    }

    #[test]
    fn a_year_at_the_threshold_exactly_stays_in_the_notice_branch() {
        let summary = summarize(
            &without_vat_reduction(),
            Period::Year(2026),
            vec![service_day(6, 1, BILLION)],
        );
        assert_eq!(
            (summary.branch, summary.crossed_on, summary.vat_total()),
            (Branch::UpTo1B, None, 0)
        );
    }

    #[test]
    fn the_summary_carries_the_threshold_of_the_profile_it_was_made_with() {
        let profile = TaxProfile {
            threshold: 2 * BILLION,
            ..without_vat_reduction()
        };
        assert_eq!(
            summarize(&profile, Period::Year(2026), Vec::new()).threshold,
            2 * BILLION
        );
    }

    #[test]
    fn days_outside_the_year_up_to_the_period_end_are_ignored() {
        let summary = summarize(
            &without_vat_reduction(),
            Period::Month(2026, 5),
            vec![
                TaxDayRow::new(
                    NaiveDate::from_ymd_opt(2025, 12, 31).unwrap(),
                    revenue_of(TaxGroup::Service, 7),
                ),
                service_day(5, 5, 100),
                service_day(6, 1, 900),
            ],
        );
        assert_eq!(
            (summary.days.len(), summary.total, summary.ytd_total),
            (1, 100, 100)
        );
    }

    #[test]
    fn the_cancelled_count_is_carried_over() {
        let summary = summarize_period(
            &TaxProfile::default(),
            Period::Year(2026),
            TaxLedger {
                days: Vec::new(),
                cancelled_count: 3,
            },
        );
        assert_eq!(summary.cancelled_count, 3);
    }

    #[test]
    fn a_query_resolves_to_a_month_quarter_half_or_year_and_refuses_the_rest() {
        let resolve = |kind, year, n| TaxQuery { kind, year, n }.resolve_period();
        assert_eq!(
            [
                resolve(PeriodKind::Month, 2026, 12),
                resolve(PeriodKind::Quarter, 2026, 3),
                resolve(PeriodKind::Half, 2026, 2),
                resolve(PeriodKind::Year, 2026, 99),
            ],
            [
                Some(Period::Month(2026, 12)),
                Some(Period::Quarter(2026, 3)),
                Some(Period::Half(2026, 2)),
                Some(Period::Year(2026)),
            ]
        );
        assert_eq!(
            [
                resolve(PeriodKind::Month, 2026, 0),
                resolve(PeriodKind::Month, 2026, 13),
                resolve(PeriodKind::Quarter, 2026, 5),
                resolve(PeriodKind::Half, 2026, 3),
                resolve(PeriodKind::Day, 2026, 1),
                resolve(PeriodKind::Week, 2026, 1),
                resolve(PeriodKind::Year, 1999, 1),
                resolve(PeriodKind::Year, 2101, 1),
            ],
            [None; 8]
        );
    }

    #[test]
    fn a_query_without_n_reads_the_first_period_and_writes_its_three_fields() {
        let query: TaxQuery = serde_json::from_str(r#"{"kind":"quarter","year":2026}"#).unwrap();
        assert_eq!(
            (query.n, query.to_query()),
            (1, String::from("?kind=quarter&year=2026&n=1"))
        );
    }

    #[test]
    fn periods_are_named_in_vietnamese() {
        assert_eq!(
            [
                Period::Month(2026, 3),
                Period::Quarter(2026, 4),
                Period::Half(2026, 1),
                Period::Half(2026, 2),
                Period::Year(2026),
            ]
            .map(describe_tax_period),
            [
                "Tháng 3/2026",
                "Quý 4/2026",
                "6 tháng đầu năm 2026",
                "6 tháng cuối năm 2026",
                "Năm 2026",
            ]
        );
    }

    #[test]
    fn the_export_file_name_is_ascii_and_names_the_period() {
        assert_eq!(
            [
                Period::Month(2026, 3),
                Period::Quarter(2026, 4),
                Period::Half(2026, 1),
                Period::Half(2026, 2),
                Period::Year(2026),
            ]
            .map(describe_tax_file_name),
            [
                "thue-2026-thang-03.xlsx",
                "thue-2026-quy-4.xlsx",
                "thue-2026-6-thang-1.xlsx",
                "thue-2026-6-thang-2.xlsx",
                "thue-2026-nam.xlsx",
            ]
        );
    }
}
