use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::catalog::PriceBand;
use crate::clock::LocalClock;
use crate::ids::UtcMs;
use crate::money::Vnd;

const MS_PER_MINUTE: i64 = 60_000;
pub const MINUTES_PER_DAY: u16 = 1_440;
const DAYS_PER_WEEK: u8 = 7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateCard {
    pub base_per_minute: Vnd,
    pub bands: Vec<PriceBand>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RatePart {
    pub price_per_minute: Vnd,
    pub minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PlayCharge {
    pub minutes: u32,
    pub raw: Vnd,
    pub parts: Vec<RatePart>,
}

pub fn play_charge(start: UtcMs, end: UtcMs, rate: &RateCard, clock: &LocalClock) -> PlayCharge {
    let minutes = count_started_minutes(start, end);
    let mut parts: Vec<RatePart> = Vec::new();
    let mut run_start = start;
    let mut minutes_left = minutes;
    while minutes_left > 0 {
        let minute_of_day = clock.minute_of_day(run_start);
        let price_per_minute = find_price_per_minute(rate, clock.weekday(run_start), minute_of_day);
        let run_minutes = minutes_left.min(minutes_to_next_edge(rate, minute_of_day));
        append_run(&mut parts, price_per_minute, run_minutes);
        run_start = run_start.plus_minutes(run_minutes);
        minutes_left -= run_minutes;
    }
    let raw = parts
        .iter()
        .map(|part| part.price_per_minute * i64::from(part.minutes))
        .sum();
    PlayCharge {
        minutes,
        raw,
        parts,
    }
}

fn count_started_minutes(start: UtcMs, end: UtcMs) -> u32 {
    if end <= start {
        return 0;
    }
    let elapsed_ms = end.0.saturating_sub(start.0);
    let started_minutes = elapsed_ms / MS_PER_MINUTE + i64::from(elapsed_ms % MS_PER_MINUTE != 0);
    u32::try_from(started_minutes).unwrap_or(u32::MAX)
}

fn find_price_per_minute(rate: &RateCard, weekday: u8, minute_of_day: u16) -> Vnd {
    rate.bands
        .iter()
        .find(|band| is_band_covering(band, weekday, minute_of_day))
        .map_or(rate.base_per_minute, |band| band.price_per_minute)
}

fn is_band_covering(band: &PriceBand, weekday: u8, minute_of_day: u16) -> bool {
    match band.start_min.cmp(&band.end_min) {
        Ordering::Equal => is_band_day(band, weekday),
        Ordering::Less => {
            (band.start_min..band.end_min).contains(&minute_of_day) && is_band_day(band, weekday)
        }
        Ordering::Greater if minute_of_day >= band.start_min => is_band_day(band, weekday),
        Ordering::Greater if minute_of_day < band.end_min => {
            is_band_day(band, previous_weekday(weekday))
        }
        Ordering::Greater => false,
    }
}

fn is_band_day(band: &PriceBand, weekday: u8) -> bool {
    weekday < DAYS_PER_WEEK && band.days & (1 << weekday) != 0
}

fn previous_weekday(weekday: u8) -> u8 {
    (weekday + DAYS_PER_WEEK - 1) % DAYS_PER_WEEK
}

fn minutes_to_next_edge(rate: &RateCard, minute_of_day: u16) -> u32 {
    if rate.bands.is_empty() {
        return u32::MAX;
    }
    let next_edge = rate
        .bands
        .iter()
        .flat_map(|band| [band.start_min, band.end_min])
        .filter(|&edge| edge > minute_of_day)
        .fold(MINUTES_PER_DAY, u16::min);
    u32::from(next_edge - minute_of_day)
}

fn append_run(parts: &mut Vec<RatePart>, price_per_minute: Vnd, minutes: u32) {
    match parts.last_mut() {
        Some(last) if last.price_per_minute == price_per_minute => last.minutes += minutes,
        _ => parts.push(RatePart {
            price_per_minute,
            minutes,
        }),
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::ids::Id;

    const TABLE_PRICE: Vnd = 917;
    const MORNING_PRICE: Vnd = 484;
    const MONDAY: u8 = 0b000_0001;
    const SATURDAY: u8 = 0b010_0000;

    fn vietnam_time(day: u32, hour: u16, minute: u16, second: i64) -> UtcMs {
        let date = NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let at = LocalClock::default().from_local(date, hour * 60 + minute);
        UtcMs(at.0 + second * 1_000)
    }

    fn band(start_min: u16, end_min: u16, price_per_minute: Vnd, days: u8) -> PriceBand {
        PriceBand {
            id: Id::from("b-1"),
            table_type_id: Id::from("pool"),
            start_min,
            end_min,
            price_per_minute,
            days,
        }
    }

    fn pool_rate(bands: Vec<PriceBand>) -> RateCard {
        RateCard {
            base_per_minute: TABLE_PRICE,
            bands,
        }
    }

    fn morning_rate() -> RateCard {
        pool_rate(vec![band(480, 720, MORNING_PRICE, PriceBand::EVERY_DAY)])
    }

    fn charge(start: UtcMs, end: UtcMs, rate: &RateCard) -> PlayCharge {
        play_charge(start, end, rate, &LocalClock::default())
    }

    fn part(price_per_minute: Vnd, minutes: u32) -> RatePart {
        RatePart {
            price_per_minute,
            minutes,
        }
    }

    fn table_2_charge() -> PlayCharge {
        charge(
            vietnam_time(12, 11, 53, 34),
            vietnam_time(12, 13, 52, 0),
            &morning_rate(),
        )
    }

    fn monday_night_rate() -> RateCard {
        pool_rate(vec![band(1_320, 120, MORNING_PRICE, MONDAY)])
    }

    #[test]
    fn table_2_from_11_53_34_crosses_out_of_the_morning_band() {
        assert_eq!(
            table_2_charge(),
            PlayCharge {
                minutes: 119,
                raw: 106_092,
                parts: vec![part(MORNING_PRICE, 7), part(TABLE_PRICE, 112)],
            }
        );
    }

    #[test]
    fn a_started_minute_counts_as_a_whole_minute() {
        assert_eq!(
            charge(
                vietnam_time(12, 14, 0, 0),
                vietnam_time(12, 15, 0, 20),
                &morning_rate()
            ),
            PlayCharge {
                minutes: 61,
                raw: 55_937,
                parts: vec![part(TABLE_PRICE, 61)],
            }
        );
    }

    #[test]
    fn a_272_minute_line_outside_any_band_uses_the_table_price() {
        assert_eq!(
            charge(
                vietnam_time(12, 13, 0, 0),
                vietnam_time(12, 17, 32, 0),
                &morning_rate()
            )
            .raw,
            249_424
        );
    }

    #[test]
    fn each_minute_takes_the_price_at_its_own_start() {
        assert_eq!(
            charge(
                vietnam_time(12, 11, 59, 30),
                vietnam_time(12, 12, 0, 10),
                &morning_rate()
            )
            .parts,
            vec![part(MORNING_PRICE, 1)]
        );
    }

    #[test]
    fn end_not_after_start_charges_nothing() {
        assert_eq!(
            charge(
                vietnam_time(12, 14, 0, 0),
                vietnam_time(12, 14, 0, 0),
                &morning_rate()
            ),
            PlayCharge::default()
        );
        assert_eq!(
            charge(
                vietnam_time(12, 14, 0, 0),
                vietnam_time(12, 13, 0, 0),
                &morning_rate()
            ),
            PlayCharge::default()
        );
    }

    #[test]
    fn overnight_band_after_midnight_belongs_to_the_previous_day() {
        assert_eq!(
            charge(
                vietnam_time(15, 1, 0, 0),
                vietnam_time(15, 1, 1, 0),
                &monday_night_rate()
            )
            .raw,
            MORNING_PRICE
        );
        assert_eq!(
            charge(
                vietnam_time(14, 1, 0, 0),
                vietnam_time(14, 1, 1, 0),
                &monday_night_rate()
            )
            .raw,
            TABLE_PRICE
        );
    }

    #[test]
    fn overnight_band_before_midnight_belongs_to_the_same_day() {
        assert_eq!(
            charge(
                vietnam_time(14, 23, 0, 0),
                vietnam_time(14, 23, 1, 0),
                &monday_night_rate()
            )
            .raw,
            MORNING_PRICE
        );
        assert_eq!(
            charge(
                vietnam_time(15, 23, 0, 0),
                vietnam_time(15, 23, 1, 0),
                &monday_night_rate()
            )
            .raw,
            TABLE_PRICE
        );
    }

    #[test]
    fn a_session_across_an_overnight_band_splits_into_three_parts() {
        let night_rate = pool_rate(vec![band(1_320, 120, MORNING_PRICE, PriceBand::EVERY_DAY)]);
        assert_eq!(
            charge(
                vietnam_time(14, 21, 30, 0),
                vietnam_time(15, 2, 30, 0),
                &night_rate
            )
            .parts,
            vec![
                part(TABLE_PRICE, 30),
                part(MORNING_PRICE, 240),
                part(TABLE_PRICE, 30)
            ]
        );
    }

    #[test]
    fn band_with_equal_start_and_end_covers_the_whole_day() {
        let all_day_rate = pool_rate(vec![band(600, 600, MORNING_PRICE, SATURDAY)]);
        assert_eq!(
            charge(
                vietnam_time(12, 3, 0, 0),
                vietnam_time(12, 3, 10, 0),
                &all_day_rate
            )
            .raw,
            10 * MORNING_PRICE
        );
        assert_eq!(
            charge(
                vietnam_time(13, 3, 0, 0),
                vietnam_time(13, 3, 10, 0),
                &all_day_rate
            )
            .raw,
            10 * TABLE_PRICE
        );
    }

    #[test]
    fn band_applies_only_on_its_days() {
        let saturday_rate = pool_rate(vec![band(480, 720, MORNING_PRICE, SATURDAY)]);
        assert_eq!(
            charge(
                vietnam_time(12, 9, 0, 0),
                vietnam_time(12, 9, 5, 0),
                &saturday_rate
            )
            .raw,
            5 * MORNING_PRICE
        );
        assert_eq!(
            charge(
                vietnam_time(13, 9, 0, 0),
                vietnam_time(13, 9, 5, 0),
                &saturday_rate
            )
            .raw,
            5 * TABLE_PRICE
        );
    }

    #[test]
    fn the_first_listed_band_wins_where_bands_overlap() {
        let overlapping_rate = pool_rate(vec![
            band(480, 720, MORNING_PRICE, PriceBand::EVERY_DAY),
            band(600, 900, 600, PriceBand::EVERY_DAY),
        ]);
        assert_eq!(
            charge(
                vietnam_time(12, 11, 0, 0),
                vietnam_time(12, 13, 0, 0),
                &overlapping_rate
            )
            .parts,
            vec![part(MORNING_PRICE, 60), part(600, 60)]
        );
    }

    #[test]
    fn a_rate_without_bands_is_one_part_even_over_several_days() {
        assert_eq!(
            charge(
                vietnam_time(12, 20, 0, 0),
                vietnam_time(15, 20, 0, 0),
                &pool_rate(Vec::new())
            )
            .parts,
            vec![part(TABLE_PRICE, 3 * 1_440)]
        );
    }
}
