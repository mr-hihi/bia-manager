use bia_core::booking::{Booking, BookingStatus};
use bia_core::catalog::Catalog;
use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use bia_core::state::Flag;
use leptos::prelude::*;

use crate::sync::use_sync;

const PHONE_MASK: &str = "***";
const PHONE_MASK_WIDTH: usize = 3;
const NO_PHONE_TEXT: &str = "Chưa có SĐT";
const UNASSIGNED_TABLE_TEXT: &str = "Chưa xếp bàn";
const CONFLICT_TEXT: &str = "Trùng giờ với lượt khác, cần kiểm tra lại";
const OVERDUE_TEXT: &str = "Quá giờ giữ";

pub fn mask_phone(phone: &str) -> String {
    let letters: Vec<char> = phone.chars().collect();
    if letters.is_empty() {
        return String::new();
    }
    if letters.len() <= PHONE_MASK_WIDTH {
        return PHONE_MASK.to_owned();
    }
    let head_width = (letters.len() - PHONE_MASK_WIDTH).div_ceil(2);
    let head: String = letters[..head_width].iter().collect();
    let tail: String = letters[head_width + PHONE_MASK_WIDTH..].iter().collect();
    format!("{head}{PHONE_MASK}{tail}")
}

pub fn describe_booking_window(booking: &Booking, clock: &LocalClock) -> String {
    let end = if clock.local_date(booking.start_at) == clock.local_date(booking.end_at) {
        clock.local_hm(booking.end_at)
    } else {
        clock.describe_date_time(booking.end_at)
    };
    format!("{} – {end}", clock.describe_date_time(booking.start_at))
}

pub fn describe_booking_table(booking: &Booking, catalog: &Catalog) -> String {
    booking
        .table_id
        .as_ref()
        .and_then(|table_id| catalog.table(table_id))
        .map_or_else(
            || UNASSIGNED_TABLE_TEXT.to_owned(),
            |table| table.name.clone(),
        )
}

pub fn has_booking_conflict(booking: &Booking) -> bool {
    booking
        .flags
        .iter()
        .any(|note| note.flag == Flag::BookingConflict)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CardText {
    name: String,
    phone: String,
    window: String,
    table: String,
    party: String,
    note: String,
}

fn build_card_text(booking: &Booking, catalog: &Catalog) -> CardText {
    let phone = match mask_phone(&booking.phone) {
        masked if masked.is_empty() => NO_PHONE_TEXT.to_owned(),
        masked => masked,
    };
    CardText {
        name: booking.customer_name.clone(),
        phone,
        window: describe_booking_window(booking, &catalog.clock()),
        table: describe_booking_table(booking, catalog),
        party: format!("{} người", booking.party_size),
        note: booking.note.clone(),
    }
}

fn pick_status_class(status: BookingStatus) -> &'static str {
    match status {
        BookingStatus::Pending => "booking-status-pending",
        BookingStatus::Held => "booking-status-held",
        BookingStatus::Arrived => "booking-status-arrived",
        BookingStatus::Rejected | BookingStatus::Cancelled => "booking-status-closed",
    }
}

#[component]
pub fn BookingCard(
    booking: Booking,
    now: ReadSignal<UtcMs>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    let sync = use_sync();
    let text = sync
        .catalog
        .with_untracked(|catalog| build_card_text(&booking, catalog));
    let status = booking.status;
    let has_conflict = has_booking_conflict(&booking);
    let overdue_booking = booking.clone();
    let has_note = !text.note.is_empty();
    view! {
        <article class="card booking-card">
            <header class="booking-card-head">
                <h2 class="booking-card-name">{text.name}</h2>
                <span class=format!("status-badge {}", pick_status_class(status))>
                    {status.label()}
                </span>
                {move || {
                    overdue_booking
                        .is_overdue(now.get())
                        .then(|| view! { <span class="badge booking-overdue">{OVERDUE_TEXT}</span> })
                }}
            </header>
            <p class="booking-card-line">{text.window}</p>
            <p class="booking-card-line">
                {format!("{} · {} · {}", text.table, text.party, text.phone)}
            </p>
            {has_note.then(|| view! { <p class="booking-card-note">{text.note.clone()}</p> })}
            {has_conflict
                .then(|| view! { <p class="booking-card-warning" role="status">{CONFLICT_TEXT}</p> })}
            {children.map(|children| view! { <div class="row-actions">{children()}</div> })}
        </article>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::state::FlagNote;
    use bia_core::testkit::{self, local_time, sample_catalog};

    use super::*;

    #[test]
    fn a_phone_hides_three_digits_in_the_middle() {
        assert_eq!(
            ["0912345678", "09123456789", "1234", "123", "12", ""].map(mask_phone),
            ["0912***678", "0912***6789", "1***", "***", "***", ""]
        );
    }

    #[test]
    fn a_booking_inside_one_day_shows_the_end_hour_only() {
        let booking = testkit::booking("book-1", BookingStatus::Held);
        assert_eq!(
            describe_booking_window(&booking, &sample_catalog().clock()),
            "12/12/2026 19:00 – 20:00"
        );
    }

    #[test]
    fn a_booking_that_ends_the_next_day_shows_the_end_date_too() {
        let booking = Booking {
            end_at: local_time(26, 0),
            ..testkit::booking("book-1", BookingStatus::Held)
        };
        assert_eq!(
            describe_booking_window(&booking, &sample_catalog().clock()),
            "12/12/2026 19:00 – 13/12/2026 02:00"
        );
    }

    #[test]
    fn a_booking_shows_its_table_name_or_says_none_is_assigned() {
        let catalog = sample_catalog();
        let unassigned = Booking {
            table_id: None,
            ..testkit::booking("book-1", BookingStatus::Pending)
        };
        let removed = Booking {
            table_id: Some(Id::from("table-gone")),
            ..testkit::booking("book-2", BookingStatus::Pending)
        };
        assert_eq!(
            [
                describe_booking_table(&testkit::booking("book-3", BookingStatus::Held), &catalog),
                describe_booking_table(&unassigned, &catalog),
                describe_booking_table(&removed, &catalog),
            ],
            ["Bàn 1", "Chưa xếp bàn", "Chưa xếp bàn"]
        );
    }

    #[test]
    fn the_card_masks_the_phone_and_says_so_when_there_is_none() {
        let catalog = sample_catalog();
        let without_phone = Booking {
            phone: String::new(),
            ..testkit::booking("book-1", BookingStatus::Held)
        };
        assert_eq!(
            [
                build_card_text(&testkit::booking("book-2", BookingStatus::Held), &catalog),
                build_card_text(&without_phone, &catalog),
            ]
            .map(|text| (text.phone, text.party)),
            [
                (String::from("0912***678"), String::from("4 người")),
                (String::from("Chưa có SĐT"), String::from("4 người")),
            ]
        );
    }

    #[test]
    fn a_booking_is_in_conflict_only_when_a_conflict_flag_is_noted() {
        let mut flagged = testkit::booking("book-1", BookingStatus::Held);
        flagged.flags.push(FlagNote {
            flag: Flag::BookingConflict,
            op_id: Id::from("op-1"),
        });
        assert_eq!(
            [
                has_booking_conflict(&testkit::booking("book-2", BookingStatus::Held)),
                has_booking_conflict(&flagged),
            ],
            [false, true]
        );
    }
}
