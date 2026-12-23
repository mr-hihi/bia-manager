use bia_core::attendance::{
    ATTENDANCE_FILE_NAME, AttendanceCorrection, AttendanceFilter, AttendanceList, AttendanceRow,
    AttendanceStatus, MAX_CORRECTION_REASON_CHARS, describe_minutes,
};
use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{use_api, use_auth};
use crate::components::export_button::{ExportButton, ExportFile};
use crate::components::load_state::{
    COUNTER_PC_OFF_TEXT, OnlineOnly, describe_counter_error, render_online_state,
};
use crate::components::period_filter::{PeriodBounds, PeriodChoice, PeriodFilter, PeriodInput};
use crate::sync::{SyncEngine, use_sync};
use crate::ui::{
    ChoiceSelect, DataTable, Field, RequirePerm, Sheet, ToastKind, build_choice_options,
    pick_chosen_id, use_toast,
};

const HEADERS: [&str; 10] = [
    "Ngày",
    "Nhân viên",
    "Giờ vào",
    "Giờ về",
    "Thời gian",
    "Vào bằng",
    "Về bằng",
    "Trạng thái",
    "Lý do sửa",
    "",
];
pub const NO_ROWS_TEXT: &str = "Chưa có giờ công trong kỳ này";
const CLOCK_IN_INVALID: &str = "Giờ vào không hợp lệ";
const CLOCK_OUT_INVALID: &str = "Giờ về không hợp lệ";
const CLOCK_OUT_TOO_EARLY: &str = "Giờ về phải sau giờ vào";
const REASON_MISSING: &str = "Vui lòng nhập lý do";

fn row_to_cells(row: &AttendanceRow, clock: &LocalClock) -> Vec<String> {
    vec![
        row.day.format("%d/%m/%Y").to_string(),
        row.staff_name.clone(),
        clock.describe_date_time(row.clock_in_at),
        row.clock_out_at
            .map(|at| clock.describe_date_time(at))
            .unwrap_or_default(),
        row.minutes.map(describe_minutes).unwrap_or_default(),
        row.way_in.label().to_owned(),
        row.way_out
            .map(|way| way.label().to_owned())
            .unwrap_or_default(),
        row.status.label().to_owned(),
        row.reason.clone().unwrap_or_default(),
    ]
}

/// The inputs hold minutes only: a time left untouched keeps its seconds, so it cannot slip into
/// the row before it.
fn read_time(text: &str, original: Option<UtcMs>, clock: &LocalClock) -> Option<UtcMs> {
    original
        .filter(|at| clock.format_date_time_input(*at) == text.trim())
        .or_else(|| clock.parse_date_time(text))
}

fn read_correction(
    row: &AttendanceRow,
    clock_in: &str,
    clock_out: &str,
    reason: &str,
    clock: &LocalClock,
) -> Result<AttendanceCorrection, &'static str> {
    let clock_in_at = read_time(clock_in, Some(row.clock_in_at), clock).ok_or(CLOCK_IN_INVALID)?;
    let clock_out_at = read_time(clock_out, row.clock_out_at, clock).ok_or(CLOCK_OUT_INVALID)?;
    if clock_out_at <= clock_in_at {
        return Err(CLOCK_OUT_TOO_EARLY);
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(REASON_MISSING);
    }
    Ok(AttendanceCorrection {
        clock_in_at,
        clock_out_at,
        reason: reason.to_owned(),
    })
}

#[component]
pub fn AttendancePage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::NHANVIEN_GIOCONG_XEM>
            <Attendance />
        </RequirePerm>
    }
}

/// A working day is the calendar day of the clock-in, so these periods run from midnight.
pub fn read_calendar_bounds(period: PeriodInput, sync: SyncEngine) -> PeriodBounds {
    let clock = sync
        .catalog
        .with(|catalog| catalog.clock())
        .with_calendar_days();
    period.bounds(&clock, sync.now())
}

#[component]
fn Attendance() -> impl IntoView {
    let sync = use_sync();
    let period = PeriodInput::new(PeriodChoice::Month);
    let staff = RwSignal::new(String::new());
    let staff_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .staff
                    .iter()
                    .map(|staff| (&staff.id, staff.name.as_str())),
            )
        })
    });
    let filter = Memo::new(move |_| {
        let bounds = read_calendar_bounds(period, sync);
        AttendanceFilter {
            from: bounds.from,
            to: bounds.to,
            staff_id: staff.with(|key| pick_chosen_id(key)),
        }
    });
    let export_file = Signal::derive(move || {
        Some(ExportFile {
            path: format!("{}{}", paths::ATTENDANCE_EXPORT, filter.get().to_query()),
            name: ATTENDANCE_FILE_NAME.to_owned(),
        })
    });
    view! {
        <section class="attendance-page">
            <header class="page-header">
                <h1>"Giờ công"</h1>
                <ExportButton file=export_file />
            </header>
            <PeriodFilter input=period />
            <div class="form-grid">
                <Field label="Nhân viên">
                    <ChoiceSelect
                        selected=staff
                        name="staff_id"
                        all_label="Tất cả nhân viên"
                        options=staff_options
                    />
                </Field>
            </div>
            <OnlineOnly text=COUNTER_PC_OFF_TEXT>
                <AttendanceRows filter />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn AttendanceRows(filter: Memo<AttendanceFilter>) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let list = LocalResource::new(move || {
        let path = format!("{}{}", paths::ATTENDANCE, filter.get().to_query());
        async move { api.get::<AttendanceList>(&path).await }
    });
    let selected = RwSignal::new(None::<AttendanceRow>);
    let is_edit_open = RwSignal::new(false);
    let edit = Callback::new(move |row: AttendanceRow| {
        selected.set(Some(row));
        is_edit_open.set(true);
    });
    let reload = Callback::new(move |()| list.refetch());
    view! {
        {move || {
            render_online_state(
                COUNTER_PC_OFF_TEXT,
                list.get(),
                "Không tải được giờ công",
                |loaded| {
                    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                    view! { <AttendanceTable list=loaded clock edit /> }.into_any()
                },
            )
        }}
        <Sheet open=is_edit_open title="Sửa giờ công">
            <CorrectionForm selected open=is_edit_open on_saved=reload />
        </Sheet>
    }
}

#[component]
fn AttendanceTable(
    list: AttendanceList,
    clock: LocalClock,
    edit: Callback<AttendanceRow>,
) -> impl IntoView {
    let auth = use_auth();
    if list.rows.is_empty() {
        return view! { <p class="empty-state">{NO_ROWS_TEXT}</p> }.into_any();
    }
    let may_edit = auth.can(perm::NHANVIEN_GIOCONG_SUA);
    let total = format!("Tổng cộng: {}", describe_minutes(list.total_minutes));
    let rows = list
        .rows
        .into_iter()
        .map(|row| {
            let cells = row_to_cells(&row, &clock)
                .into_iter()
                .map(|cell| view! { <td>{cell}</td> })
                .collect_view();
            let is_editable = may_edit && row.status != AttendanceStatus::Working;
            let edit_button = is_editable.then(|| {
                view! {
                    <button type="button" class="button" on:click=move |_| edit.run(row.clone())>
                        "Sửa"
                    </button>
                }
            });
            view! { <tr>{cells} <td>{edit_button}</td></tr> }
        })
        .collect_view();
    view! {
        <DataTable headers=HEADERS.to_vec()>{rows}</DataTable>
        <p class="list-total">{total}</p>
    }
    .into_any()
}

#[component]
fn CorrectionForm(
    selected: RwSignal<Option<AttendanceRow>>,
    open: RwSignal<bool>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let toast = use_toast();
    let clock_in = RwSignal::new(String::new());
    let clock_out = RwSignal::new(String::new());
    let reason = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let read_clock = move || sync.catalog.with_untracked(|catalog| catalog.clock());
    Effect::new(move |_| {
        if let Some(row) = selected.get() {
            let clock = read_clock();
            clock_in.set(clock.format_date_time_input(row.clock_in_at));
            clock_out.set(
                row.clock_out_at
                    .map(|at| clock.format_date_time_input(at))
                    .unwrap_or_default(),
            );
            reason.set(row.reason.unwrap_or_default());
            error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let Some(row) = selected.get_untracked() else {
            return;
        };
        let correction = match read_correction(
            &row,
            &clock_in.get_untracked(),
            &clock_out.get_untracked(),
            &reason.get_untracked(),
            &read_clock(),
        ) {
            Ok(correction) => correction,
            Err(problem) => {
                error_message.set(Some(problem.to_owned()));
                return;
            }
        };
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            let path = fill_path_id(paths::ATTENDANCE_ONE, &row.id);
            match api.put::<_, AttendanceRow>(&path, &correction).await {
                Ok(saved) => {
                    toast.show(
                        format!("Đã sửa giờ công của {}", saved.staff_name),
                        ToastKind::Success,
                    );
                    open.set(false);
                    on_saved.run(());
                }
                Err(error) => error_message.set(Some(describe_counter_error(&error))),
            }
            is_saving.set(false);
        });
    };
    view! {
        <form novalidate on:submit=submit>
            <p class="settings-hint">
                {move || selected.with(|row| row.as_ref().map(|row| row.staff_name.clone()))}
            </p>
            <Field label="Giờ vào">
                <input type="datetime-local" name="clock_in_at" bind:value=clock_in />
            </Field>
            <Field label="Giờ về">
                <input type="datetime-local" name="clock_out_at" bind:value=clock_out />
            </Field>
            <Field label="Lý do*">
                <input
                    type="text"
                    name="reason"
                    maxlength=MAX_CORRECTION_REASON_CHARS
                    bind:value=reason
                />
            </Field>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button
                type="submit"
                class="button button-primary button-block"
                disabled=move || is_saving.get()
            >
                "Lưu"
            </button>
        </form>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::attendance::{WayIn, WayOut};
    use bia_core::ids::Id;
    use bia_core::testkit::local_time;

    use super::*;

    fn row(clock_out_at: Option<UtcMs>) -> AttendanceRow {
        AttendanceRow {
            id: Id::from("att-1"),
            staff_id: Id::from("staff-1"),
            staff_name: String::from("An"),
            day: LocalClock::default().local_date(local_time(8, 0)),
            clock_in_at: UtcMs(local_time(8, 0).0 + 45_000),
            clock_out_at,
            minutes: clock_out_at.map(|_| 480),
            way_in: WayIn::Login,
            way_out: clock_out_at.map(|_| WayOut::Handover),
            status: if clock_out_at.is_some() {
                AttendanceStatus::Left
            } else {
                AttendanceStatus::Forgotten
            },
            reason: None,
        }
    }

    fn correct(
        clock_in: &str,
        clock_out: &str,
        reason: &str,
    ) -> Result<AttendanceCorrection, &'static str> {
        read_correction(
            &row(None),
            clock_in,
            clock_out,
            reason,
            &LocalClock::default(),
        )
    }

    #[test]
    fn a_row_lists_the_day_the_times_the_ways_and_the_status() {
        assert_eq!(
            row_to_cells(&row(Some(local_time(16, 0))), &LocalClock::default()),
            [
                "12/12/2026",
                "An",
                "12/12/2026 08:00",
                "12/12/2026 16:00",
                "8 giờ",
                "Đăng nhập",
                "Giao ca",
                "Đã về",
                ""
            ]
        );
    }

    #[test]
    fn a_forgotten_row_shows_no_leaving_time_and_no_hours() {
        let cells = row_to_cells(&row(None), &LocalClock::default());
        assert_eq!(
            [&cells[3], &cells[4], &cells[6], &cells[7]],
            ["", "", "", "Quên chấm về"]
        );
    }

    #[test]
    fn an_untouched_time_keeps_its_seconds_and_a_changed_one_is_read_as_typed() {
        assert_eq!(
            ["2026-12-12T08:00", "2026-12-12T08:05"].map(|clock_in| correct(
                clock_in,
                "2026-12-12T16:00",
                "Quên bấm"
            )
            .map(|correction| correction.clock_in_at)),
            [Ok(row(None).clock_in_at), Ok(local_time(8, 5))]
        );
    }

    #[test]
    fn a_correction_needs_readable_times_in_order_and_a_reason() {
        let clock_in = "2026-12-12T08:00";
        assert_eq!(
            [
                correct("", "2026-12-12T16:00", "Sửa"),
                correct(clock_in, "", "Sửa"),
                correct(clock_in, "2026-12-12T07:00", "Sửa"),
                correct(clock_in, "2026-12-12T16:00", "  "),
            ],
            [
                Err(CLOCK_IN_INVALID),
                Err(CLOCK_OUT_INVALID),
                Err(CLOCK_OUT_TOO_EARLY),
                Err(REASON_MISSING)
            ]
        );
    }
}
