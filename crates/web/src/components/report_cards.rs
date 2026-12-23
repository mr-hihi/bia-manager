use bia_core::money::{Vnd, format_money};
use bia_core::report::{DayRow, NameAmount, Totals};
use leptos::prelude::*;

use crate::components::bar_chart::{BarRow, Series};
use crate::shell::{Banner, BannerKind};
use crate::ui::render_table;

pub const SINCE_YESTERDAY: &str = "hôm qua";
pub const SINCE_PREVIOUS_PERIOD: &str = "kỳ trước";
pub const DAY_SERIES: &[Series] = &[
    Series {
        name: "Tiền giờ",
        class: "series-1",
    },
    Series {
        name: "Tiền đồ",
        class: "series-2",
    },
];
pub const PRODUCT_HEADERS: [&str; 3] = ["Tên món", "Số lượng", "Thành tiền"];
pub const PROMOTION_HEADERS: [&str; 3] = ["Khuyến mãi", "Số hóa đơn", "Tổng giảm"];
pub const CATEGORY_HEADERS: [&str; 3] = ["Danh mục", "Số lượng", "Thành tiền"];
pub const TABLE_TYPE_HEADERS: [&str; 3] = ["Loại bàn", "Số hóa đơn", "Tiền giờ"];
const ROUNDING_HINT: &str = "Tổng tiền làm tròn đến nghìn sau khi cộng phí DV, VAT";
const NO_ROWS_TEXT: &str = "Chưa có số liệu";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Same,
}

impl Direction {
    fn class_name(self) -> &'static str {
        match self {
            Direction::Up => "is-up",
            Direction::Down => "is-down",
            Direction::Same => "is-same",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub current: i64,
    pub previous: i64,
    pub since: &'static str,
}

impl Comparison {
    fn percent(&self) -> Option<i64> {
        (self.previous != 0).then(|| {
            let change = (self.current - self.previous) as f64 * 100.0;
            (change / self.previous.abs() as f64).round() as i64
        })
    }

    pub fn direction(&self) -> Direction {
        match self.percent().unwrap_or(self.current).signum() {
            1 => Direction::Up,
            -1 => Direction::Down,
            _ => Direction::Same,
        }
    }

    pub fn describe(&self) -> String {
        let since = self.since;
        match (self.direction(), self.percent()) {
            (Direction::Same, None) => format!("Không đổi so với {since}"),
            (Direction::Same, Some(_)) => format!("0% so với {since}"),
            (Direction::Up, Some(percent)) => format!("▲ {percent}% so với {since}"),
            (Direction::Down, Some(percent)) => format!("▼ {}% so với {since}", percent.abs()),
            (Direction::Up, None) => format!("▲ Mới (chưa có số {since})"),
            (Direction::Down, None) => format!("▼ Mới (chưa có số {since})"),
        }
    }
}

pub fn describe_zero_bills(count: i64) -> String {
    format!("Có {count} hóa đơn thu về 0 đ cần kiểm tra")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardSpec {
    pub label: &'static str,
    pub value: String,
    pub compare: Option<Comparison>,
    pub hint: Option<&'static str>,
}

impl CardSpec {
    pub fn plain(label: &'static str, value: String) -> CardSpec {
        CardSpec {
            label,
            value,
            compare: None,
            hint: None,
        }
    }

    pub fn compared(label: &'static str, value: String, compare: Comparison) -> CardSpec {
        CardSpec {
            compare: Some(compare),
            ..CardSpec::plain(label, value)
        }
    }

    pub fn with_hint(self, hint: &'static str) -> CardSpec {
        CardSpec {
            hint: Some(hint),
            ..self
        }
    }
}

pub fn build_money_cards(
    current: &Totals,
    previous: &Totals,
    since: &'static str,
) -> Vec<CardSpec> {
    let money = |label: &'static str, now: Vnd, before: Vnd| {
        CardSpec::compared(
            label,
            format_money(now),
            Comparison {
                current: now,
                previous: before,
                since,
            },
        )
    };
    vec![
        money("Doanh thu", current.gross, previous.gross),
        money("Thực nhận", current.received, previous.received),
        money("Tiền giờ", current.game, previous.game),
        money("Tiền đồ", current.product, previous.product),
        money("Giảm giờ", current.discount_game, previous.discount_game),
        money(
            "Giảm đồ",
            current.discount_product,
            previous.discount_product,
        ),
        money("Làm tròn", current.rounding, previous.rounding).with_hint(ROUNDING_HINT),
    ]
}

pub fn build_bill_count_card(current: &Totals, previous: &Totals, since: &'static str) -> CardSpec {
    CardSpec::compared(
        "Số hóa đơn",
        current.bill_count.to_string(),
        Comparison {
            current: current.bill_count,
            previous: previous.bill_count,
            since,
        },
    )
}

pub fn build_purchases_card(current: &Totals, previous: &Totals, since: &'static str) -> CardSpec {
    CardSpec::compared(
        "Mua đồ",
        format_money(current.purchases),
        Comparison {
            current: current.purchases,
            previous: previous.purchases,
            since,
        },
    )
}

pub fn build_day_bars(days: &[DayRow]) -> Vec<BarRow> {
    days.iter()
        .map(|day| BarRow {
            label: day.describe_day(),
            values: vec![day.game, day.product],
        })
        .collect()
}

#[component]
pub fn StatCard(card: CardSpec) -> impl IntoView {
    let change = card.compare.map(|comparison| {
        view! {
            <p class=format!("stat-change {}", comparison.direction().class_name())>
                {comparison.describe()}
            </p>
        }
    });
    let hint = card
        .hint
        .map(|text| view! { <p class="stat-hint">{text}</p> });
    view! {
        <div class="card stat-card">
            <p class="stat-label">{card.label}</p>
            <p class="stat-value">{card.value}</p>
            {change}
            {hint}
        </div>
    }
}

#[component]
pub fn ReloadBar(on_reload: Callback<()>) -> impl IntoView {
    view! {
        <div class="report-actions">
            <button type="button" class="button" on:click=move |_| on_reload.run(())>
                "Tải lại"
            </button>
        </div>
    }
}

#[component]
pub fn ZeroBillsBanner(count: i64, bills_path: String) -> impl IntoView {
    (count > 0).then(|| {
        let message = Some((describe_zero_bills(count), BannerKind::Warning));
        view! {
            <Banner message=Signal::stored(message)>
                <a class="button button-ghost" href=bills_path.clone()>
                    "Xem hóa đơn"
                </a>
            </Banner>
        }
    })
}

#[component]
pub fn StatGrid(cards: Vec<CardSpec>) -> impl IntoView {
    view! {
        <div class="stat-grid">
            {cards
                .into_iter()
                .map(|card| view! { <StatCard card /> })
                .collect_view()}
        </div>
    }
}

fn name_amount_cells(rows: &[NameAmount]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            vec![
                row.name.clone(),
                row.qty.to_string(),
                format_money(row.amount),
            ]
        })
        .collect()
}

#[component]
pub fn NameAmountCard(
    title: &'static str,
    headers: [&'static str; 3],
    rows: Vec<NameAmount>,
) -> impl IntoView {
    view! {
        <section class="card report-card">
            <h2>{title}</h2>
            {render_table(&headers, name_amount_cells(&rows), NO_ROWS_TEXT)}
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn describe(current: i64, previous: i64) -> String {
        Comparison {
            current,
            previous,
            since: SINCE_YESTERDAY,
        }
        .describe()
    }

    #[test]
    fn a_rise_and_a_fall_read_as_whole_percents_of_the_earlier_figure() {
        assert_eq!(
            [describe(110, 100), describe(90, 100), describe(1, 3)],
            [
                "▲ 10% so với hôm qua",
                "▼ 10% so với hôm qua",
                "▼ 67% so với hôm qua"
            ]
        );
    }

    #[test]
    fn a_change_that_rounds_to_nothing_reads_as_zero_percent() {
        assert_eq!(describe(1_001, 1_000), "0% so với hôm qua");
    }

    #[test]
    fn nothing_before_and_nothing_now_is_no_change() {
        assert_eq!(describe(0, 0), "Không đổi so với hôm qua");
    }

    #[test]
    fn a_figure_that_did_not_exist_before_reads_as_new() {
        assert_eq!(
            [describe(5_000, 0), describe(-1_000, 0)],
            ["▲ Mới (chưa có số hôm qua)", "▼ Mới (chưa có số hôm qua)"]
        );
    }

    #[test]
    fn a_negative_earlier_figure_keeps_the_direction_of_the_change() {
        assert_eq!(describe(-500, -1_000), "▲ 50% so với hôm qua");
    }

    #[test]
    fn the_direction_follows_the_change() {
        let directions =
            [(110, 100), (90, 100), (100, 100), (3, 0), (0, 0)].map(|(current, previous)| {
                Comparison {
                    current,
                    previous,
                    since: SINCE_PREVIOUS_PERIOD,
                }
                .direction()
            });
        assert_eq!(
            directions,
            [
                Direction::Up,
                Direction::Down,
                Direction::Same,
                Direction::Up,
                Direction::Same
            ]
        );
    }

    #[test]
    fn the_zero_bill_warning_names_the_count() {
        assert_eq!(
            describe_zero_bills(2),
            "Có 2 hóa đơn thu về 0 đ cần kiểm tra"
        );
    }

    fn totals_of(gross: Vnd, bill_count: i64) -> Totals {
        Totals {
            gross,
            game: gross / 2,
            product: gross / 2,
            received: gross - 5_000,
            discount_game: 5_000,
            rounding: -1_000,
            bill_count,
            ..Totals::default()
        }
    }

    #[test]
    fn the_money_cards_follow_the_report_order_and_compare_with_the_earlier_totals() {
        let cards = build_money_cards(
            &totals_of(150_000, 4),
            &totals_of(100_000, 2),
            SINCE_YESTERDAY,
        );
        assert_eq!(
            cards
                .iter()
                .map(|card| (card.label, card.value.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("Doanh thu", "150.000 đ"),
                ("Thực nhận", "145.000 đ"),
                ("Tiền giờ", "75.000 đ"),
                ("Tiền đồ", "75.000 đ"),
                ("Giảm giờ", "5.000 đ"),
                ("Giảm đồ", "0 đ"),
                ("Làm tròn", "-1.000 đ"),
            ]
        );
        assert_eq!(
            cards[0].compare.map(|compare| compare.describe()),
            Some(String::from("▲ 50% so với hôm qua"))
        );
    }

    #[test]
    fn only_the_rounding_card_carries_a_hint() {
        let cards = build_money_cards(&totals_of(1, 1), &totals_of(1, 1), SINCE_PREVIOUS_PERIOD);
        assert_eq!(
            cards
                .iter()
                .filter_map(|card| card.hint)
                .collect::<Vec<_>>(),
            vec!["Tổng tiền làm tròn đến nghìn sau khi cộng phí DV, VAT"]
        );
    }

    #[test]
    fn the_bill_count_card_counts_bills_against_the_earlier_count() {
        let card = build_bill_count_card(&totals_of(1, 4), &totals_of(1, 2), SINCE_PREVIOUS_PERIOD);
        assert_eq!(
            (
                card.label,
                card.value,
                card.compare.map(|compare| compare.describe())
            ),
            (
                "Số hóa đơn",
                String::from("4"),
                Some(String::from("▲ 100% so với kỳ trước"))
            )
        );
    }

    #[test]
    fn a_day_becomes_a_bar_labelled_by_day_and_month_with_game_below_product() {
        let day: DayRow =
            serde_json::from_str(r#"{"day":"2026-12-03","game":100000,"product":50000}"#).unwrap();
        assert_eq!(
            build_day_bars(&[day]),
            vec![BarRow {
                label: String::from("03/12"),
                values: vec![100_000, 50_000]
            }]
        );
    }

    #[test]
    fn name_amount_rows_read_name_quantity_and_money() {
        let rows = [NameAmount {
            name: String::from("Nước suối"),
            qty: 4,
            amount: 40_000,
        }];
        assert_eq!(
            name_amount_cells(&rows),
            vec![vec![
                String::from("Nước suối"),
                String::from("4"),
                String::from("40.000 đ")
            ]]
        );
    }
}
