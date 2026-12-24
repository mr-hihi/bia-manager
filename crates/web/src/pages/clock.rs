use bia_core::attendance::{
    AttendanceFilter, AttendanceList, AttendanceNow, AttendanceRow, count_minutes, describe_minutes,
};
use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use bia_core::perm;
use bia_core::sync::paths;
use chrono::NaiveDate;
use leptos::prelude::*;
use leptos::task::spawn_local;

use super::attendance::{NO_ROWS_TEXT, read_calendar_bounds};
use crate::api::use_api;
use crate::app::routes;
use crate::components::load_state::{
    COUNTER_PC_OFF_TEXT, OnlineOnly, describe_counter_error, recheck_connection_when_lost,
    render_online_state,
};
use crate::components::period_filter::{PeriodChoice, PeriodFilter, PeriodInput};
use crate::sync::{use_sync, use_ticking_now};
use crate::ui::{ConfirmDialog, RequirePerm, ToastKind, render_table, use_toast};

const OWN_HEADERS: [&str; 5] = ["Ngày", "Giờ vào", "Giờ về", "Thời gian", "Trạng thái"];
pub(super) const NOT_WORKING_TEXT: &str = "Chưa vào ca";
const DRAWER_HOLDER_TEXT: &str =
    "Bạn đang giữ két. Giao ca hoặc kết thúc ngày làm việc để chấm giờ về.";
const LEAVE_QUESTION: &str = "Chấm giờ về bây giờ?";

fn describe_time_seen_from(day: NaiveDate, at: UtcMs, clock: &LocalClock) -> String {
    if clock.local_date(at) == day {
        clock.local_hm(at)
    } else {
        clock.describe_date_time(at)
    }
}

pub(super) fn describe_working_since(since: UtcMs, now: UtcMs, clock: &LocalClock) -> String {
    let time = describe_time_seen_from(clock.local_date(now), since, clock);
    format!("Đang làm từ {time}")
}

fn own_row_to_cells(row: &AttendanceRow, clock: &LocalClock) -> Vec<String> {
    let status = row.status.label();
    vec![
        row.day.format("%d/%m/%Y").to_string(),
        clock.local_hm(row.clock_in_at),
        row.clock_out_at
            .map(|at| describe_time_seen_from(row.day, at, clock))
            .unwrap_or_default(),
        row.minutes.map(describe_minutes).unwrap_or_default(),
        row.reason.as_ref().map_or_else(
            || status.to_owned(),
            |reason| format!("{status} · {reason}"),
        ),
    ]
}

pub(super) fn describe_clock_in(row: &AttendanceRow, clock: &LocalClock) -> String {
    format!("Đã chấm giờ vào · {}", clock.local_hm(row.clock_in_at))
}

pub(super) fn describe_clock_out(row: &AttendanceRow, _clock: &LocalClock) -> String {
    format!(
        "Đã chấm giờ về · {}",
        describe_minutes(row.minutes.unwrap_or_default())
    )
}

#[component]
pub fn ClockPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::NHANVIEN_CHAMCONG>
            <section class="clock-page">
                <header class="page-header">
                    <h1>"Chấm công"</h1>
                </header>
                <OnlineOnly text=COUNTER_PC_OFF_TEXT>
                    <ClockBoard />
                </OnlineOnly>
            </section>
        </RequirePerm>
    }
}

#[component]
fn ClockBoard() -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let load_count = RwSignal::new(0_u32);
    let reload = Callback::new(move |()| load_count.update(|count| *count += 1));
    let state = LocalResource::new(move || {
        load_count.track();
        async move { api.get::<AttendanceNow>(paths::ATTENDANCE_NOW).await }
    });
    let period = PeriodInput::new(PeriodChoice::Month);
    let filter = Memo::new(move |_| {
        let bounds = read_calendar_bounds(period, sync);
        AttendanceFilter {
            from: bounds.from,
            to: bounds.to,
            staff_id: None,
        }
    });
    let own_hours = LocalResource::new(move || {
        load_count.track();
        let path = format!("{}{}", paths::ATTENDANCE_MINE, filter.get().to_query());
        async move { api.get::<AttendanceList>(&path).await }
    });
    recheck_connection_when_lost(state);
    recheck_connection_when_lost(own_hours);
    let read_clock = move || sync.catalog.with_untracked(|catalog| catalog.clock());
    view! {
        <section class="card clock-card">
            {move || {
                render_online_state(
                    COUNTER_PC_OFF_TEXT,
                    state.get(),
                    "Không tải được trạng thái chấm công",
                    |state| {
                        let clock = read_clock();
                        view! { <ClockCard state clock reload /> }.into_any()
                    },
                )
            }}
        </section>
        <h2 class="section-title">"Giờ công của bạn"</h2>
        <PeriodFilter input=period />
        {move || {
            render_online_state(
                COUNTER_PC_OFF_TEXT,
                own_hours.get(),
                "Không tải được giờ công",
                |list| {
                    let clock = read_clock();
                    let rows = list.rows.iter().map(|row| own_row_to_cells(row, &clock)).collect();
                    let total = format!("Tổng cộng: {}", describe_minutes(list.total_minutes));
                    view! {
                        {render_table(&OWN_HEADERS, rows, NO_ROWS_TEXT)}
                        <p class="list-total">{total}</p>
                    }
                        .into_any()
                },
            )
        }}
    }
}

#[component]
fn ClockCard(state: AttendanceNow, clock: LocalClock, reload: Callback<()>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let now = use_ticking_now();
    let is_sending = RwSignal::new(false);
    let is_confirm_open = RwSignal::new(false);
    let send = move |path: &'static str, describe: fn(&AttendanceRow, &LocalClock) -> String| {
        is_sending.set(true);
        spawn_local(async move {
            match api.post::<_, AttendanceRow>(path, &()).await {
                Ok(row) => toast.show(describe(&row, &clock), ToastKind::Success),
                Err(error) => toast.show(describe_counter_error(&error), ToastKind::Error),
            }
            is_sending.set(false);
            // A refusal means the page is out of date as well: another device clocked first.
            reload.run(());
        });
    };
    let Some(since) = state.working_since else {
        return view! {
            <p class="clock-status">{NOT_WORKING_TEXT}</p>
            <button
                type="button"
                class="button button-primary button-large"
                disabled=move || is_sending.get()
                on:click=move |_| send(paths::ATTENDANCE_CLOCK_IN, describe_clock_in)
            >
                "Vào ca"
            </button>
        }
        .into_any();
    };
    let action = if state.is_drawer_holder {
        view! {
            <p class="settings-hint">{DRAWER_HOLDER_TEXT}</p>
            <a class="button button-primary button-large" href=routes::SHIFTS>
                "Giao ca"
            </a>
        }
        .into_any()
    } else {
        let leave = Callback::new(move |()| send(paths::ATTENDANCE_CLOCK_OUT, describe_clock_out));
        view! {
            <button
                type="button"
                class="button button-primary button-large"
                disabled=move || is_sending.get()
                on:click=move |_| is_confirm_open.set(true)
            >
                "Ra về"
            </button>
            <ConfirmDialog
                open=is_confirm_open
                message=Signal::stored(LEAVE_QUESTION.to_owned())
                on_confirm=leave
            />
        }
        .into_any()
    };
    view! {
        <p class="clock-status">{move || describe_working_since(since, now.get(), &clock)}</p>
        <p class="settings-hint">
            {move || format!("Đã làm {}", describe_minutes(count_minutes(since, now.get())))}
        </p>
        {action}
    }
    .into_any()
}

#[cfg(test)]
pub(super) mod tests {
    use bia_core::attendance::{AttendanceStatus, WayIn, WayOut};
    use bia_core::ids::Id;
    use bia_core::testkit::local_time;

    use super::*;

    pub fn row(clock_out_at: Option<UtcMs>, reason: Option<&str>) -> AttendanceRow {
        AttendanceRow {
            id: Id::from("att-1"),
            staff_id: Id::from("staff-1"),
            staff_name: String::from("Chi"),
            day: LocalClock::default().local_date(local_time(20, 0)),
            clock_in_at: local_time(20, 0),
            clock_out_at,
            minutes: clock_out_at.map(|at| count_minutes(local_time(20, 0), at)),
            way_in: WayIn::Login,
            way_out: clock_out_at.map(|_| WayOut::Leave),
            status: match (clock_out_at, reason) {
                (None, _) => AttendanceStatus::Working,
                (Some(_), None) => AttendanceStatus::Left,
                (Some(_), Some(_)) => AttendanceStatus::Corrected,
            },
            reason: reason.map(str::to_owned),
        }
    }

    #[test]
    fn the_status_names_the_day_only_when_the_work_began_on_another_one() {
        let clock = LocalClock::default();
        assert_eq!(
            [local_time(23, 0), local_time(20, 0).plus_minutes(300)]
                .map(|now| describe_working_since(local_time(20, 0), now, &clock)),
            ["Đang làm từ 20:00", "Đang làm từ 12/12/2026 20:00"]
        );
    }

    #[test]
    fn an_own_row_shows_times_and_the_reason_of_a_correction() {
        let clock = LocalClock::default();
        let cells = [
            row(None, None),
            row(Some(local_time(23, 0)), None),
            row(Some(local_time(20, 0).plus_minutes(300)), Some("Quên bấm")),
        ]
        .map(|row| own_row_to_cells(&row, &clock));
        assert_eq!(
            cells,
            [
                ["12/12/2026", "20:00", "", "", "Đang làm"],
                ["12/12/2026", "20:00", "23:00", "3 giờ", "Đã về"],
                [
                    "12/12/2026",
                    "20:00",
                    "13/12/2026 01:00",
                    "5 giờ",
                    "Đã sửa · Quên bấm"
                ],
            ]
        );
    }
}
