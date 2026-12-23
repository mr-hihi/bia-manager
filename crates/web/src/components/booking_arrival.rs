use bia_core::booking::Booking;
use bia_core::clock::LocalClock;
use bia_core::ids::Id;
use bia_core::ops::{BookingArrive, Op};
use leptos::prelude::*;

use crate::ui::close_on_escape;

pub fn build_arrival_question(booking: &Booking, clock: &LocalClock) -> String {
    format!(
        "Bàn đang giữ cho {} lúc {}. Khách đã tới?",
        booking.customer_name,
        clock.local_hm(booking.start_at)
    )
}

pub fn build_arrival_ops(open: Op, booking_id: &Id) -> Vec<Op> {
    let arrive = Op::BookingArrive(BookingArrive {
        booking_id: booking_id.clone(),
        session_id: open.session_id().cloned(),
        at: open.at(),
    });
    vec![open, arrive]
}

#[component]
pub fn ArrivalDialog(
    open: RwSignal<bool>,
    #[prop(into)] message: Signal<String>,
    on_arrived: Callback<()>,
    on_other_guest: Callback<()>,
) -> impl IntoView {
    close_on_escape(open);
    let choose = move |callback: Callback<()>| {
        open.set(false);
        callback.run(());
    };
    view! {
        <div class="dialog-layer" hidden=move || !open.get()>
            <div class="dialog" role="alertdialog" aria-modal="true">
                <p class="dialog-message">{move || message.get()}</p>
                <div class="dialog-actions dialog-actions-wrap">
                    <button type="button" class="button" on:click=move |_| open.set(false)>
                        "Thôi"
                    </button>
                    <button type="button" class="button" on:click=move |_| choose(on_other_guest)>
                        "Mở cho khách khác"
                    </button>
                    <button
                        type="button"
                        class="button button-primary"
                        on:click=move |_| choose(on_arrived)
                    >
                        "Đã tới"
                    </button>
                </div>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::booking::BookingStatus;
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;

    #[test]
    fn the_question_names_the_guest_and_the_hour_the_table_is_held_for() {
        let booking = Booking {
            customer_name: String::from("Anh Nam"),
            start_at: local_time(19, 30),
            ..testkit::booking("book-1", BookingStatus::Held)
        };
        assert_eq!(
            build_arrival_question(&booking, &sample_catalog().clock()),
            "Bàn đang giữ cho Anh Nam lúc 19:30. Khách đã tới?"
        );
    }

    #[test]
    fn an_arrival_opens_the_table_first_and_marks_the_booking_with_the_new_session() {
        let open =
            testkit::open_table(&sample_catalog(), "sess-a", ids::TABLE_1, local_time(19, 5));
        let ops = build_arrival_ops(open.clone(), &Id::from("book-1"));
        assert_eq!(
            ops,
            vec![
                open,
                Op::BookingArrive(BookingArrive {
                    booking_id: Id::from("book-1"),
                    session_id: Some(Id::from("sess-a")),
                    at: local_time(19, 5),
                }),
            ]
        );
    }
}
