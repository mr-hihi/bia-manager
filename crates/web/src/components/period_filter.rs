use bia_core::clock::{LocalClock, PeriodKind};
use bia_core::ids::UtcMs;
use chrono::NaiveDate;
use leptos::prelude::*;

use crate::ui::{ChangeInput, ChipOption, Chips, Field};

const MS_PER_MINUTE: i64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodChoice {
    Today,
    Month,
    Quarter,
    Range,
}

impl PeriodChoice {
    pub const ALL: [PeriodChoice; 4] = [
        PeriodChoice::Today,
        PeriodChoice::Month,
        PeriodChoice::Quarter,
        PeriodChoice::Range,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PeriodChoice::Today => "today",
            PeriodChoice::Month => "month",
            PeriodChoice::Quarter => "quarter",
            PeriodChoice::Range => "range",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PeriodChoice::Today => "Hôm nay",
            PeriodChoice::Month => "Tháng",
            PeriodChoice::Quarter => "Quý",
            PeriodChoice::Range => "Khoảng",
        }
    }

    pub fn from_key(key: &str) -> PeriodChoice {
        PeriodChoice::ALL
            .into_iter()
            .find(|choice| choice.key() == key)
            .unwrap_or(PeriodChoice::Today)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PeriodBounds {
    pub from: Option<UtcMs>,
    pub to: Option<UtcMs>,
}

pub fn resolve_period(
    choice: PeriodChoice,
    range_from: &str,
    range_to: &str,
    clock: &LocalClock,
    now: UtcMs,
) -> PeriodBounds {
    let kind = match choice {
        PeriodChoice::Today => PeriodKind::Day,
        PeriodChoice::Month => PeriodKind::Month,
        PeriodChoice::Quarter => PeriodKind::Quarter,
        PeriodChoice::Range => {
            return PeriodBounds {
                from: clock.parse_date_time(range_from),
                to: clock
                    .parse_date_time(range_to)
                    .map(|last_minute| UtcMs(last_minute.0 + MS_PER_MINUTE)),
            };
        }
    };
    let (from, to) = clock.period_bounds(kind, now);
    PeriodBounds {
        from: Some(from),
        to: Some(to),
    }
}

#[derive(Clone, Copy)]
pub struct PeriodInput {
    pub choice: RwSignal<String>,
    pub range_from: RwSignal<String>,
    pub range_to: RwSignal<String>,
}

impl PeriodInput {
    pub fn new(initial: PeriodChoice) -> PeriodInput {
        PeriodInput {
            choice: RwSignal::new(initial.key().to_owned()),
            range_from: RwSignal::new(String::new()),
            range_to: RwSignal::new(String::new()),
        }
    }

    pub fn bounds(&self, clock: &LocalClock, now: UtcMs) -> PeriodBounds {
        let choice = self.choice.with(|key| PeriodChoice::from_key(key));
        let range_from = self.range_from.get();
        let range_to = self.range_to.get();
        resolve_period(choice, &range_from, &range_to, clock, now)
    }

    pub fn show_range(&self, (range_from, range_to): (String, String)) {
        self.choice.set(PeriodChoice::Range.key().to_owned());
        self.range_from.set(range_from);
        self.range_to.set(range_to);
    }

    pub fn read_business_days(
        &self,
        clock: &LocalClock,
        now: UtcMs,
    ) -> Option<(NaiveDate, NaiveDate)> {
        let bounds = self.bounds(clock, now);
        clock.business_days_within(bounds.from?, bounds.to?)
    }
}

#[component]
pub fn PeriodFilter(input: PeriodInput) -> impl IntoView {
    let options: Vec<ChipOption> = PeriodChoice::ALL
        .into_iter()
        .map(|choice| ChipOption {
            key: choice.key().to_owned(),
            label: choice.label().to_owned(),
            count: None,
        })
        .collect();
    let is_range =
        move || input.choice.with(|key| PeriodChoice::from_key(key)) == PeriodChoice::Range;
    view! {
        <Chips options=Signal::stored(options) selected=input.choice />
        <Show when=is_range>
            <div class="form-grid">
                <Field label="Từ giờ">
                    <ChangeInput value=input.range_from name="range_from" kind="datetime-local" />
                </Field>
                <Field label="Đến giờ">
                    <ChangeInput value=input.range_to name="range_to" kind="datetime-local" />
                </Field>
            </div>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::local_time;

    use super::*;

    fn bounds_of(choice: PeriodChoice, range_from: &str, range_to: &str) -> PeriodBounds {
        resolve_period(
            choice,
            range_from,
            range_to,
            &LocalClock::default(),
            local_time(14, 0),
        )
    }

    #[test]
    fn every_choice_reads_back_from_its_key_and_an_unknown_key_means_today() {
        assert_eq!(
            PeriodChoice::ALL.map(|choice| PeriodChoice::from_key(choice.key())),
            PeriodChoice::ALL
        );
        assert_eq!(PeriodChoice::from_key("last-year"), PeriodChoice::Today);
    }

    #[test]
    fn today_is_the_business_day_from_eight_to_eight() {
        assert_eq!(
            bounds_of(PeriodChoice::Today, "", ""),
            PeriodBounds {
                from: Some(local_time(8, 0)),
                to: Some(local_time(8, 0).plus_minutes(24 * 60)),
            }
        );
    }

    #[test]
    fn a_month_and_a_quarter_start_on_their_first_business_day() {
        let clock = LocalClock::default();
        let first_of_month = bounds_of(PeriodChoice::Month, "", "").from.unwrap();
        let first_of_quarter = bounds_of(PeriodChoice::Quarter, "", "").from.unwrap();
        assert_eq!(
            (
                clock.describe_date_time(first_of_month),
                clock.describe_date_time(first_of_quarter)
            ),
            (
                String::from("01/12/2026 08:00"),
                String::from("01/10/2026 08:00")
            )
        );
    }

    #[test]
    fn a_range_reads_both_date_times_and_takes_the_last_minute_in() {
        assert_eq!(
            bounds_of(PeriodChoice::Range, "2026-12-12T08:00", "2026-12-12T10:30"),
            PeriodBounds {
                from: Some(local_time(8, 0)),
                to: Some(local_time(10, 31)),
            }
        );
    }

    #[test]
    fn a_range_with_an_empty_or_unreadable_side_is_open_on_that_side() {
        assert_eq!(
            [
                bounds_of(PeriodChoice::Range, "", "2026-12-12T10:30"),
                bounds_of(PeriodChoice::Range, "2026-12-12T08:00", "tomorrow"),
                bounds_of(PeriodChoice::Range, "", ""),
            ],
            [
                PeriodBounds {
                    from: None,
                    to: Some(local_time(10, 31)),
                },
                PeriodBounds {
                    from: Some(local_time(8, 0)),
                    to: None,
                },
                PeriodBounds::default(),
            ]
        );
    }
}
