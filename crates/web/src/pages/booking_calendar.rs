use std::collections::BTreeMap;

use bia_core::booking::{Booking, BookingQuery, BookingStatus};
use bia_core::catalog::Table;
use bia_core::clock::{LocalClock, format_minute_of_day};
use bia_core::ids::{Id, UtcMs};
use bia_core::perm;
use bia_core::state::{HOT_WINDOW_HOURS, SalesState};
use bia_core::sync::paths;
use chrono::{NaiveDate, TimeDelta};
use leptos::prelude::*;

use crate::api::use_api;
use crate::app::routes;
use crate::components::booking_card::BookingCard;
use crate::sync::{use_sync, use_ticking_now};
use crate::ui::{RequirePerm, Sheet};

const CALENDAR_START_MIN: u16 = 360;
const MINUTES_PER_DAY: i64 = 1_440;
const MINUTES_PER_HOUR: u16 = 60;
const HOURS_PER_DAY: u16 = 24;
const MS_PER_MINUTE: i64 = 60_000;
const DAY_INPUT_FORMAT: &str = "%Y-%m-%d";
const DAY_TEXT_FORMAT: &str = "%d/%m/%Y";
const UNASSIGNED_ROW_NAME: &str = "Chưa xếp bàn";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DayBounds {
    from: UtcMs,
    to: UtcMs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlockPlace {
    start_min: u32,
    length_min: u32,
}

impl BlockPlace {
    fn describe_style(self) -> String {
        let total = MINUTES_PER_DAY as f64;
        format!(
            "left: {:.2}%; width: {:.2}%;",
            f64::from(self.start_min) / total * 100.0,
            f64::from(self.length_min) / total * 100.0
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CalendarBlock {
    booking: Booking,
    place: BlockPlace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CalendarRow {
    table_id: Id,
    table_name: String,
    blocks: Vec<CalendarBlock>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Calendar {
    rows: Vec<CalendarRow>,
    unassigned: Vec<CalendarBlock>,
}

fn pick_default_day(clock: &LocalClock, now: UtcMs) -> NaiveDate {
    clock.local_date(UtcMs(now.0 - i64::from(CALENDAR_START_MIN) * MS_PER_MINUTE))
}

fn find_day_bounds(clock: &LocalClock, day: NaiveDate) -> DayBounds {
    let from = clock.from_local(day, CALENDAR_START_MIN);
    DayBounds {
        from,
        to: UtcMs(from.0 + MINUTES_PER_DAY * MS_PER_MINUTE),
    }
}

fn shift_day(day: NaiveDate, days: i64) -> NaiveDate {
    day.checked_add_signed(TimeDelta::days(days)).unwrap_or(day)
}

fn format_day_input(day: NaiveDate) -> String {
    day.format(DAY_INPUT_FORMAT).to_string()
}

fn parse_day_input(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), DAY_INPUT_FORMAT).ok()
}

fn describe_day_range(day: NaiveDate) -> String {
    format!(
        "Từ 06:00 ngày {} đến 06:00 hôm sau",
        day.format(DAY_TEXT_FORMAT)
    )
}

fn list_hour_labels() -> Vec<String> {
    (0..HOURS_PER_DAY)
        .map(|hour| {
            format_minute_of_day(
                (CALENDAR_START_MIN + hour * MINUTES_PER_HOUR) % (HOURS_PER_DAY * MINUTES_PER_HOUR),
            )
        })
        .collect()
}

fn place_block(booking: &Booking, bounds: DayBounds) -> Option<BlockPlace> {
    let from = booking.start_at.max(bounds.from);
    let to = booking.end_at.min(bounds.to);
    if to <= from {
        return None;
    }
    Some(BlockPlace {
        start_min: u32::try_from((from.0 - bounds.from.0) / MS_PER_MINUTE).ok()?,
        length_min: u32::try_from((to.0 - from.0) / MS_PER_MINUTE).ok()?.max(1),
    })
}

fn is_drawn(status: BookingStatus) -> bool {
    !matches!(status, BookingStatus::Rejected | BookingStatus::Cancelled)
}

fn build_calendar(tables: &[Table], bookings: &[Booking], bounds: DayBounds) -> Calendar {
    let mut active_tables: Vec<&Table> = tables.iter().filter(|table| table.active).collect();
    active_tables.sort_by(|left, right| (left.sort, &left.id).cmp(&(right.sort, &right.id)));
    let mut rows: Vec<CalendarRow> = active_tables
        .into_iter()
        .map(|table| CalendarRow {
            table_id: table.id.clone(),
            table_name: table.name.clone(),
            blocks: Vec::new(),
        })
        .collect();
    let mut unassigned = Vec::new();
    for booking in bookings.iter().filter(|booking| is_drawn(booking.status)) {
        let Some(place) = place_block(booking, bounds) else {
            continue;
        };
        let block = CalendarBlock {
            booking: booking.clone(),
            place,
        };
        match rows
            .iter_mut()
            .find(|row| booking.table_id.as_ref() == Some(&row.table_id))
        {
            Some(row) => row.blocks.push(block),
            None => unassigned.push(block),
        }
    }
    let by_start = |left: &CalendarBlock, right: &CalendarBlock| {
        (left.place.start_min, &left.booking.id).cmp(&(right.place.start_min, &right.booking.id))
    };
    for row in &mut rows {
        row.blocks.sort_by(by_start);
    }
    unassigned.sort_by(by_start);
    Calendar { rows, unassigned }
}

fn needs_server_bookings(bounds: DayBounds, now: UtcMs) -> bool {
    bounds.from < now.minus_hours(HOT_WINDOW_HOURS)
}

fn merge_bookings(view: &SalesState, fetched: Vec<Booking>) -> Vec<Booking> {
    let mut merged: BTreeMap<Id, Booking> = fetched
        .into_iter()
        .map(|booking| (booking.id.clone(), booking))
        .collect();
    for booking in view.bookings.values() {
        merged.insert(booking.id.clone(), booking.clone());
    }
    merged.into_values().collect()
}

fn pick_block_class(status: BookingStatus) -> &'static str {
    match status {
        BookingStatus::Pending => "calendar-block booking-status-pending",
        BookingStatus::Held => "calendar-block booking-status-held",
        BookingStatus::Arrived => "calendar-block booking-status-arrived",
        BookingStatus::Rejected | BookingStatus::Cancelled => {
            "calendar-block booking-status-closed"
        }
    }
}

#[component]
pub fn BookingCalendarPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::BANHANG_DATBAN_XEM>
            <BookingCalendar />
        </RequirePerm>
    }
}

#[component]
fn BookingCalendar() -> impl IntoView {
    let sync = use_sync();
    let api = use_api();
    let now = use_ticking_now();
    let day_text = RwSignal::new(sync.catalog.with_untracked(|catalog| {
        format_day_input(pick_default_day(&catalog.clock(), sync.now()))
    }));
    let selected_day = Memo::new(move |_| {
        parse_day_input(&day_text.get()).unwrap_or_else(|| {
            sync.catalog
                .with_untracked(|catalog| pick_default_day(&catalog.clock(), sync.now()))
        })
    });
    let bounds = Memo::new(move |_| {
        let day = selected_day.get();
        sync.catalog
            .with(|catalog| find_day_bounds(&catalog.clock(), day))
    });
    let fetched = LocalResource::new(move || {
        let bounds = bounds.get();
        let should_fetch = sync.online.get() && needs_server_bookings(bounds, sync.now());
        let query = BookingQuery {
            from: Some(bounds.from),
            to: Some(bounds.to),
            status: None,
        };
        let path = format!("{}{}", paths::BOOKINGS, query.to_query());
        async move {
            if !should_fetch {
                return Ok(Vec::new());
            }
            api.get::<Vec<Booking>>(&path).await
        }
    });
    let calendar = Memo::new(move |_| {
        let fetched = fetched.get().and_then(Result::ok).unwrap_or_default();
        let bookings = sync.view.with(|view| merge_bookings(view, fetched));
        sync.catalog
            .with(|catalog| build_calendar(&catalog.tables, &bookings, bounds.get()))
    });
    let fetch_problem = Memo::new(move |_| {
        fetched
            .get()
            .and_then(Result::err)
            .map(|error| format!("Không tải được lượt đặt cũ: {error}"))
    });
    let selected = RwSignal::new(None::<Booking>);
    let is_detail_open = RwSignal::new(false);
    let pick_booking = Callback::new(move |booking: Booking| {
        selected.set(Some(booking));
        is_detail_open.set(true);
    });
    let shift = move |days: i64| {
        day_text.set(format_day_input(shift_day(
            selected_day.get_untracked(),
            days,
        )));
    };
    view! {
        <section class="booking-calendar-page">
            <header class="page-header">
                <h1>"Lịch đặt bàn"</h1>
                <a class="button" href=routes::BOOKINGS>
                    "Danh sách đặt bàn"
                </a>
            </header>
            <div class="calendar-toolbar">
                <button type="button" class="button" on:click=move |_| shift(-1)>
                    "← Hôm trước"
                </button>
                <input type="date" name="day" aria-label="Ngày" bind:value=day_text />
                <button type="button" class="button" on:click=move |_| shift(1)>
                    "Hôm sau →"
                </button>
            </div>
            <p class="booking-counts">{move || describe_day_range(selected_day.get())}</p>
            {move || {
                fetch_problem
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            {move || {
                let calendar = calendar.get();
                let clock = sync.catalog.with(|catalog| catalog.clock());
                view! { <CalendarGrid calendar clock pick_booking /> }
            }}
            <Sheet open=is_detail_open title="Chi tiết lượt đặt">
                {move || {
                    selected.get().map(|booking| view! { <BookingCard booking now /> })
                }}
            </Sheet>
        </section>
    }
}

#[component]
fn CalendarGrid(
    calendar: Calendar,
    clock: LocalClock,
    pick_booking: Callback<Booking>,
) -> impl IntoView {
    let unassigned_text = format!("{} lượt chưa xếp bàn", calendar.unassigned.len());
    let hour_labels = list_hour_labels()
        .into_iter()
        .map(|label| view! { <span class="calendar-hour">{label}</span> })
        .collect_view();
    let mut rows = calendar.rows;
    if !calendar.unassigned.is_empty() {
        rows.push(CalendarRow {
            table_id: Id::from(""),
            table_name: UNASSIGNED_ROW_NAME.to_owned(),
            blocks: calendar.unassigned,
        });
    }
    let row_views = rows
        .into_iter()
        .map(|row| view! { <CalendarRowView row clock pick_booking /> })
        .collect_view();
    view! {
        <div class="card booking-calendar">
            <p class="booking-counts" role="status">
                {unassigned_text}
            </p>
            <div class="calendar-scroll">
                <div class="calendar-grid">
                    <div class="calendar-row calendar-header">
                        <span class="calendar-label"></span>
                        <div class="calendar-hours">{hour_labels}</div>
                    </div>
                    {row_views}
                </div>
            </div>
        </div>
    }
}

#[component]
fn CalendarRowView(
    row: CalendarRow,
    clock: LocalClock,
    pick_booking: Callback<Booking>,
) -> impl IntoView {
    let blocks = row
        .blocks
        .into_iter()
        .map(|block| {
            let style = block.place.describe_style();
            let class = pick_block_class(block.booking.status);
            let title = format!(
                "{} · {}",
                block.booking.customer_name,
                clock.local_hm(block.booking.start_at)
            );
            let text = title.clone();
            let booking = block.booking;
            view! {
                <button
                    type="button"
                    class=class
                    style=style
                    title=title
                    on:click=move |_| pick_booking.run(booking.clone())
                >
                    {text}
                </button>
            }
        })
        .collect_view();
    view! {
        <div class="calendar-row">
            <span class="calendar-label">{row.table_name}</span>
            <div class="calendar-track">{blocks}</div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
    }

    fn bounds() -> DayBounds {
        find_day_bounds(&sample_catalog().clock(), day())
    }

    fn booking_between(id: &str, status: BookingStatus, start: UtcMs, end: UtcMs) -> Booking {
        Booking {
            start_at: start,
            end_at: end,
            ..testkit::booking(id, status)
        }
    }

    fn placed(start: UtcMs, end: UtcMs) -> Option<(u32, u32)> {
        place_block(
            &booking_between("book-1", BookingStatus::Held, start, end),
            bounds(),
        )
        .map(|place| (place.start_min, place.length_min))
    }

    #[test]
    fn the_day_runs_from_six_in_the_morning_to_six_the_next_morning() {
        assert_eq!(
            bounds(),
            DayBounds {
                from: local_time(6, 0),
                to: local_time(30, 0)
            }
        );
    }

    #[test]
    fn before_six_the_default_day_is_still_the_day_before() {
        let clock = sample_catalog().clock();
        assert_eq!(
            [
                local_time(2, 0),
                local_time(5, 59),
                local_time(6, 0),
                local_time(23, 0)
            ]
            .map(|now| pick_default_day(&clock, now)),
            [
                NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
                day(),
                day()
            ]
        );
    }

    #[test]
    fn a_block_sits_at_its_minute_from_six_with_its_length() {
        assert_eq!(
            placed(local_time(19, 0), local_time(20, 30)),
            Some((780, 90))
        );
    }

    #[test]
    fn a_block_is_clipped_to_the_day_on_both_sides() {
        assert_eq!(
            [
                placed(local_time(4, 0), local_time(7, 0)),
                placed(local_time(29, 0), local_time(32, 0)),
            ],
            [Some((0, 60)), Some((1_380, 60))]
        );
    }

    #[test]
    fn a_booking_outside_the_day_or_touching_its_edge_has_no_block() {
        assert_eq!(
            [
                placed(local_time(3, 0), local_time(6, 0)),
                placed(local_time(30, 0), local_time(31, 0)),
                placed(local_time(1, 0), local_time(2, 0)),
            ],
            [None, None, None]
        );
    }

    #[test]
    fn a_block_style_gives_its_share_of_the_day() {
        assert_eq!(
            BlockPlace {
                start_min: 720,
                length_min: 90
            }
            .describe_style(),
            "left: 50.00%; width: 6.25%;"
        );
    }

    #[test]
    fn the_hour_labels_run_from_six_around_to_five() {
        let labels = list_hour_labels();
        assert_eq!(
            (
                labels.len(),
                labels[0].as_str(),
                labels[18].as_str(),
                labels[23].as_str()
            ),
            (24, "06:00", "00:00", "05:00")
        );
    }

    #[test]
    fn the_calendar_draws_each_active_table_with_its_open_bookings_in_time_order() {
        let catalog = sample_catalog();
        let on_table = |id: &str, table: &str, status, hour| Booking {
            table_id: Some(Id::from(table)),
            ..booking_between(id, status, local_time(hour, 0), local_time(hour + 1, 0))
        };
        let bookings = vec![
            on_table("late", ids::TABLE_1, BookingStatus::Held, 21),
            on_table("early", ids::TABLE_1, BookingStatus::Pending, 19),
            on_table("done", ids::TABLE_2, BookingStatus::Arrived, 20),
            on_table("refused", ids::TABLE_2, BookingStatus::Rejected, 20),
            on_table("dropped", ids::TABLE_2, BookingStatus::Cancelled, 22),
            on_table("next-day", ids::TABLE_2, BookingStatus::Held, 31),
        ];
        let calendar = build_calendar(&catalog.tables, &bookings, bounds());
        assert_eq!(
            (
                calendar
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            row.table_name.as_str(),
                            row.blocks
                                .iter()
                                .map(|block| block.booking.id.to_string())
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect::<Vec<_>>(),
                calendar.unassigned.len()
            ),
            (
                vec![
                    ("Bàn 1", vec![String::from("early"), String::from("late")]),
                    ("Bàn 2", vec![String::from("done")]),
                    ("Bàn trà 1", Vec::new()),
                ],
                0
            )
        );
    }

    #[test]
    fn a_booking_without_a_usable_table_counts_as_not_yet_placed() {
        let mut catalog = sample_catalog();
        catalog.tables[1].active = false;
        let no_table = Booking {
            table_id: None,
            ..testkit::booking("no-table", BookingStatus::Pending)
        };
        let on_inactive = Booking {
            table_id: Some(Id::from(ids::TABLE_2)),
            ..testkit::booking("inactive", BookingStatus::Held)
        };
        let calendar = build_calendar(&catalog.tables, &[no_table, on_inactive], bounds());
        assert_eq!(
            (
                calendar
                    .rows
                    .iter()
                    .map(|row| row.table_name.as_str())
                    .collect::<Vec<_>>(),
                calendar
                    .unassigned
                    .iter()
                    .map(|block| block.booking.id.to_string())
                    .collect::<Vec<_>>()
            ),
            (
                vec!["Bàn 1", "Bàn trà 1"],
                vec![String::from("inactive"), String::from("no-table")]
            )
        );
    }

    #[test]
    fn only_days_older_than_the_local_window_ask_the_server() {
        let now = local_time(12, 0);
        let day_before = |days: i64| {
            let earlier_day = shift_day(day(), -days);
            find_day_bounds(&sample_catalog().clock(), earlier_day)
        };
        assert_eq!(
            [day_before(0), day_before(1), day_before(2), day_before(3)]
                .map(|bounds| needs_server_bookings(bounds, now)),
            [false, false, true, true]
        );
    }

    #[test]
    fn a_booking_held_on_this_phone_wins_over_the_server_copy_of_it() {
        let on_phone = Booking {
            status: BookingStatus::Cancelled,
            ..testkit::booking("book-1", BookingStatus::Held)
        };
        let mut view = SalesState::default();
        view.bookings.insert(on_phone.id.clone(), on_phone.clone());
        let from_server = vec![
            testkit::booking("book-1", BookingStatus::Held),
            testkit::booking("book-0", BookingStatus::Arrived),
        ];
        assert_eq!(
            merge_bookings(&view, from_server)
                .into_iter()
                .map(|booking| (booking.id.to_string(), booking.status))
                .collect::<Vec<_>>(),
            vec![
                (String::from("book-0"), BookingStatus::Arrived),
                (String::from("book-1"), BookingStatus::Cancelled)
            ]
        );
    }

    #[test]
    fn a_day_reads_from_its_input_text_and_moves_by_whole_days() {
        assert_eq!(
            (
                parse_day_input(" 2026-12-12 "),
                parse_day_input("12/12/2026"),
                format_day_input(shift_day(day(), 1)),
                format_day_input(shift_day(day(), -12)),
                describe_day_range(day()),
            ),
            (
                Some(day()),
                None,
                String::from("2026-12-13"),
                String::from("2026-11-30"),
                String::from("Từ 06:00 ngày 12/12/2026 đến 06:00 hôm sau"),
            )
        );
    }
}
