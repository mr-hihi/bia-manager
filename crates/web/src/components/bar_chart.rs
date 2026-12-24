use bia_core::money::{Vnd, format_money, format_vnd};
use leptos::prelude::*;

use crate::ui::render_table;

const CHART_WIDTH: f64 = 640.0;
const CHART_HEIGHT: f64 = 240.0;
const PLOT_TOP: f64 = 12.0;
const PLOT_RIGHT_PADDING: f64 = 8.0;
const AXIS_LABEL_HEIGHT: f64 = 28.0;
const AXIS_LABEL_GAP: f64 = 8.0;
const AXIS_LABEL_BASELINE_SHIFT: f64 = 4.0;
const AXIS_CHAR_WIDTH: f64 = 7.0;
const COLUMN_LABEL_OFFSET: f64 = 18.0;
const MAX_BAR_WIDTH: f64 = 24.0;
const MIN_BAR_WIDTH: f64 = 1.0;
const BAR_SLOT_GAP: f64 = 2.0;
const STACK_GAP: f64 = 2.0;
const CAP_RADIUS: f64 = 4.0;
const MIN_SEGMENT_HEIGHT: f64 = 1.0;
const MIN_LABEL_SPACING: f64 = 48.0;
const MAX_TICK_INTERVALS: Vnd = 5;
const MIN_TICK_STEP: Vnd = 1_000;
const TICK_STEP_MULTIPLIERS: [Vnd; 3] = [1, 2, 5];
const TICK_STEP_SCALE: Vnd = 10;
const NO_DATA_TEXT: &str = "Chưa có số liệu";
const TOTAL_HEADER: &str = "Tổng";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarRow {
    pub label: String,
    pub values: Vec<Vnd>,
}

impl BarRow {
    pub fn total(&self) -> Vnd {
        self.values
            .iter()
            .fold(0, |sum, value| sum.saturating_add((*value).max(0)))
    }

    fn value_of(&self, series_index: usize) -> Vnd {
        self.values.get(series_index).copied().unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Series {
    pub name: &'static str,
    pub class: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Segment {
    series: usize,
    top: f64,
    height: f64,
    is_cap: bool,
}

fn count_intervals(max: Vnd, step: Vnd) -> Vnd {
    max / step + Vnd::from(max % step != 0)
}

fn pick_tick_step(max: Vnd) -> Vnd {
    let mut magnitude = MIN_TICK_STEP;
    loop {
        let fitting = TICK_STEP_MULTIPLIERS
            .iter()
            .map(|multiplier| magnitude.saturating_mul(*multiplier))
            .find(|step| count_intervals(max, *step) <= MAX_TICK_INTERVALS);
        if let Some(step) = fitting {
            return step;
        }
        magnitude = magnitude.saturating_mul(TICK_STEP_SCALE);
    }
}

pub fn nice_ticks(max: Vnd) -> Vec<Vnd> {
    let max = max.max(0);
    let step = pick_tick_step(max);
    let intervals = count_intervals(max, step).max(1);
    (0..=intervals)
        .map(|interval| interval.saturating_mul(step))
        .collect()
}

fn stack_segments(values: &[Vnd], axis_top: Vnd, plot_height: f64) -> Vec<Segment> {
    let axis_top = axis_top.max(1) as f64;
    let mut filled_height = 0.0;
    let mut segments: Vec<Segment> = Vec::new();
    for (series, value) in values.iter().enumerate().filter(|(_, value)| **value > 0) {
        let full_height = *value as f64 * plot_height / axis_top;
        let gap = if segments.is_empty() { 0.0 } else { STACK_GAP };
        segments.push(Segment {
            series,
            top: plot_height - filled_height - full_height,
            height: (full_height - gap).max(MIN_SEGMENT_HEIGHT),
            is_cap: false,
        });
        filled_height += full_height;
    }
    if let Some(cap) = segments.last_mut() {
        cap.is_cap = true;
    }
    segments
}

fn describe_segment_path(x: f64, width: f64, segment: &Segment) -> String {
    let radius = if segment.is_cap {
        CAP_RADIUS.min(width / 2.0).min(segment.height)
    } else {
        0.0
    };
    let (left, right) = (x, x + width);
    let (top, bottom) = (segment.top, segment.top + segment.height);
    format!(
        "M{left:.1} {bottom:.1} V{:.1} Q{left:.1} {top:.1} {:.1} {top:.1} H{:.1} Q{right:.1} {top:.1} {right:.1} {:.1} V{bottom:.1} Z",
        top + radius,
        left + radius,
        right - radius,
        top + radius,
    )
}

fn lay_out_bar(index: usize, slot_width: f64) -> (f64, f64) {
    let width = (slot_width - BAR_SLOT_GAP).clamp(MIN_BAR_WIDTH, MAX_BAR_WIDTH);
    let x = slot_width * index as f64 + (slot_width - width) / 2.0;
    (x, width)
}

fn pick_label_step(slot_width: f64) -> usize {
    ((MIN_LABEL_SPACING / slot_width).ceil() as usize).max(1)
}

fn describe_column(row: &BarRow, series: &[Series]) -> String {
    let parts: Vec<String> = series
        .iter()
        .enumerate()
        .map(|(index, entry)| format!("{} {}", entry.name, format_money(row.value_of(index))))
        .collect();
    format!(
        "{}: {} · {TOTAL_HEADER} {}",
        row.label,
        parts.join(" · "),
        format_money(row.total())
    )
}

fn coord(value: f64) -> String {
    format!("{value:.1}")
}

fn render_plot(rows: &[BarRow], series: &'static [Series]) -> AnyView {
    if rows.is_empty() {
        return view! { <p class="empty-state">{NO_DATA_TEXT}</p> }.into_any();
    }
    let ticks = nice_ticks(rows.iter().map(BarRow::total).max().unwrap_or(0));
    let axis_top = ticks.last().copied().unwrap_or(1);
    let tick_labels: Vec<String> = ticks.iter().map(|tick| format_vnd(*tick)).collect();
    let label_chars = tick_labels
        .iter()
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(1);
    let plot_left = label_chars as f64 * AXIS_CHAR_WIDTH + AXIS_LABEL_GAP * 2.0;
    let plot_width = CHART_WIDTH - plot_left - PLOT_RIGHT_PADDING;
    let plot_height = CHART_HEIGHT - PLOT_TOP - AXIS_LABEL_HEIGHT;
    let slot_width = plot_width / rows.len() as f64;
    let label_step = pick_label_step(slot_width);
    let grid = ticks
        .iter()
        .zip(&tick_labels)
        .map(|(tick, label)| {
            let y = plot_height - *tick as f64 * plot_height / axis_top.max(1) as f64;
            view! {
                <g>
                    <line
                        class="bar-chart-grid"
                        x1="0"
                        x2=coord(plot_width)
                        y1=coord(y)
                        y2=coord(y)
                    />
                    <text
                        class="bar-chart-axis"
                        x=coord(-AXIS_LABEL_GAP)
                        y=coord(y + AXIS_LABEL_BASELINE_SHIFT)
                        text-anchor="end"
                    >
                        {label.clone()}
                    </text>
                </g>
            }
        })
        .collect_view();
    let columns = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let (x, width) = lay_out_bar(index, slot_width);
            let bars = stack_segments(&row.values, axis_top, plot_height)
                .into_iter()
                .map(|segment| {
                    let class = series.get(segment.series).map_or("", |entry| entry.class);
                    view! { <path class=class d=describe_segment_path(x, width, &segment) /> }
                })
                .collect_view();
            let slot_start = slot_width * index as f64;
            let label = (index % label_step == 0).then(|| {
                view! {
                    <text
                        class="bar-chart-axis"
                        x=coord(slot_start + slot_width / 2.0)
                        y=coord(plot_height + COLUMN_LABEL_OFFSET)
                        text-anchor="middle"
                    >
                        {row.label.clone()}
                    </text>
                }
            });
            view! {
                <g class="bar-chart-column">
                    <title>{describe_column(row, series)}</title>
                    <rect
                        class="bar-chart-hit"
                        x=coord(slot_start)
                        y="0"
                        width=coord(slot_width)
                        height=coord(plot_height)
                    />
                    {bars}
                    {label}
                </g>
            }
        })
        .collect_view();
    view! {
        <svg
            class="bar-chart-plot"
            viewBox=format!("0 0 {CHART_WIDTH} {CHART_HEIGHT}")
            role="img"
            aria-label="Biểu đồ cột chồng"
        >
            <g transform=format!("translate({} {PLOT_TOP})", coord(plot_left))>{grid}{columns}</g>
        </svg>
    }
    .into_any()
}

fn render_data_table(rows: &[BarRow], series: &[Series], row_title: &'static str) -> AnyView {
    let headers: Vec<&'static str> = std::iter::once(row_title)
        .chain(series.iter().map(|entry| entry.name))
        .chain(std::iter::once(TOTAL_HEADER))
        .collect();
    let cells = rows
        .iter()
        .map(|row| {
            std::iter::once(row.label.clone())
                .chain((0..series.len()).map(|index| format_money(row.value_of(index))))
                .chain(std::iter::once(format_money(row.total())))
                .collect()
        })
        .collect();
    render_table(&headers, cells, NO_DATA_TEXT)
}

#[component]
pub fn BarChart(
    #[prop(into)] rows: Signal<Vec<BarRow>>,
    series: &'static [Series],
    #[prop(default = "Ngày")] row_title: &'static str,
    #[prop(default = true)] has_table: bool,
) -> impl IntoView {
    let table = has_table.then(|| {
        view! {
            <details class="bar-chart-table">
                <summary>"Xem bảng số liệu"</summary>
                {move || rows.with(|rows| render_data_table(rows, series, row_title))}
            </details>
        }
    });
    let legend = series
        .iter()
        .map(|entry| {
            view! {
                <li class="legend-item">
                    <span class=format!("legend-swatch {}", entry.class)></span>
                    {entry.name}
                </li>
            }
        })
        .collect_view();
    view! {
        <figure class="bar-chart">
            {move || rows.with(|rows| render_plot(rows, series))}
            <ul class="legend" aria-label="Chú thích">
                {legend}
            </ul>
            {table}
        </figure>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLOT_HEIGHT: f64 = 200.0;

    fn segments_of(values: &[Vnd]) -> Vec<(usize, f64, f64, bool)> {
        stack_segments(values, 100_000, PLOT_HEIGHT)
            .into_iter()
            .map(|segment| (segment.series, segment.top, segment.height, segment.is_cap))
            .collect()
    }

    fn two_series() -> [Series; 2] {
        [
            Series {
                name: "Tiền giờ",
                class: "series-1",
            },
            Series {
                name: "Tiền đồ",
                class: "series-2",
            },
        ]
    }

    #[test]
    fn nice_ticks_of_nothing_is_a_zero_and_one_step() {
        assert_eq!(nice_ticks(0), vec![0, 1_000]);
    }

    #[test]
    fn nice_ticks_climb_in_equal_steps_to_a_top_above_the_largest_total() {
        let ticks = nice_ticks(106_092);
        assert_eq!(ticks, vec![0, 50_000, 100_000, 150_000]);
        assert!(ticks.last().is_some_and(|top| *top >= 106_092));
    }

    #[test]
    fn nice_ticks_use_one_two_or_five_times_a_power_of_ten() {
        assert_eq!(
            [1_000, 8_000, 40_000, 55_000, 1_000_000].map(|max| *nice_ticks(max).last().unwrap()),
            [1_000, 8_000, 40_000, 60_000, 1_000_000]
        );
    }

    #[test]
    fn nice_ticks_keep_a_total_on_a_tick_as_the_top() {
        assert_eq!(
            nice_ticks(100_000),
            vec![0, 20_000, 40_000, 60_000, 80_000, 100_000]
        );
    }

    #[test]
    fn nice_ticks_survive_the_largest_amount() {
        assert!(nice_ticks(Vnd::MAX).len() > 1);
    }

    #[test]
    fn a_negative_maximum_reads_as_nothing() {
        assert_eq!(nice_ticks(-5), nice_ticks(0));
    }

    #[test]
    fn one_value_fills_its_share_of_the_plot_up_from_the_baseline() {
        assert_eq!(segments_of(&[50_000]), vec![(0, 100.0, 100.0, true)]);
    }

    #[test]
    fn stacked_values_are_separated_by_a_gap_and_only_the_last_is_the_cap() {
        assert_eq!(
            segments_of(&[50_000, 50_000]),
            vec![(0, 100.0, 100.0, false), (1, 0.0, 98.0, true)]
        );
    }

    #[test]
    fn an_empty_value_leaves_no_segment_and_the_next_one_sits_on_the_baseline() {
        assert_eq!(segments_of(&[0, 25_000]), vec![(1, 150.0, 50.0, true)]);
    }

    #[test]
    fn a_sliver_keeps_a_visible_height() {
        let segments = segments_of(&[50_000, 1]);
        assert_eq!(segments[1].2, 1.0);
    }

    #[test]
    fn the_cap_of_a_bar_is_rounded_and_the_rest_is_square() {
        let cap = Segment {
            series: 0,
            top: 100.0,
            height: 100.0,
            is_cap: true,
        };
        let body = Segment {
            is_cap: false,
            ..cap
        };
        assert_eq!(
            [
                describe_segment_path(10.0, 24.0, &cap),
                describe_segment_path(10.0, 24.0, &body)
            ],
            [
                "M10.0 200.0 V104.0 Q10.0 100.0 14.0 100.0 H30.0 Q34.0 100.0 34.0 104.0 V200.0 Z",
                "M10.0 200.0 V100.0 Q10.0 100.0 10.0 100.0 H34.0 Q34.0 100.0 34.0 100.0 V200.0 Z"
            ]
        );
    }

    #[test]
    fn a_bar_is_thin_in_a_wide_slot_and_fills_a_narrow_one() {
        assert_eq!(
            [
                lay_out_bar(0, 83.0),
                lay_out_bar(2, 10.0),
                lay_out_bar(0, 1.5)
            ],
            [(29.5, 24.0), (21.0, 8.0), (0.25, 1.0)]
        );
    }

    #[test]
    fn labels_thin_out_so_that_they_keep_their_distance() {
        assert_eq!([100.0, 48.0, 12.0, 7.0].map(pick_label_step), [1, 1, 4, 7]);
    }

    #[test]
    fn a_column_reads_each_series_and_the_total() {
        let row = BarRow {
            label: String::from("12/12"),
            values: vec![100_000, 50_000],
        };
        assert_eq!(
            describe_column(&row, &two_series()),
            "12/12: Tiền giờ 100.000 đ · Tiền đồ 50.000 đ · Tổng 150.000 đ"
        );
    }

    #[test]
    fn a_missing_value_counts_as_zero_and_a_negative_one_adds_nothing() {
        let row = BarRow {
            label: String::from("12/12"),
            values: vec![-7],
        };
        assert_eq!(
            (row.total(), describe_column(&row, &two_series())),
            (
                0,
                String::from("12/12: Tiền giờ -7 đ · Tiền đồ 0 đ · Tổng 0 đ")
            )
        );
    }
}
