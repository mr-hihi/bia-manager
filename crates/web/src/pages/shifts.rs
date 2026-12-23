use bia_core::clock::LocalClock;
use bia_core::ids::Id;
use bia_core::money::{MONEY_UNIT, MoneyTextProblem, Vnd, format_vnd, parse_vnd};
use bia_core::perm;
use bia_core::shift::{
    DayEnd, DayEndReply, HandoverReply, MAX_COUNTED_CASH, MAX_SHIFT_NOTE_CHARS, Shift, ShiftFilter,
    ShiftHandover, ShiftPreview, ShiftStaff, compare_cash,
};
use bia_core::sync::paths;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{ApiError, use_api, use_auth};
use crate::components::load_state::{
    COUNTER_PC_OFF_TEXT, describe_counter_error, recheck_connection_when_lost, render_load_state,
    render_online_state,
};
use crate::components::period_filter::{PeriodChoice, PeriodFilter, PeriodInput};
use crate::sync::{load_or_create_device_id, use_sync};
use crate::ui::{
    ChoiceSelect, Field, Money, RequirePerm, Sheet, ToastKind, build_choice_options,
    pick_chosen_id, render_table, use_toast,
};

const LIST_HEADERS: [&str; 15] = [
    "Giờ chốt",
    "Loại",
    "Người giao",
    "Người nhận",
    "Từ lúc",
    "Tiền đầu ca",
    "Tiền mặt bán được",
    "Tiền mặt đếm",
    "Chênh tiền mặt",
    "Chuyển khoản theo máy",
    "Chuyển khoản thấy",
    "Chênh chuyển khoản",
    "Để lại két",
    "Đồng bộ muộn",
    "Chú thích",
];
const CASH_LABEL: &str = "Tiền mặt";
const TRANSFER_LABEL: &str = "Tiền trong thẻ";
const LEFT_CASH_LABEL: &str = "Tiền để lại két";
const RECEIVER_MISSING: &str = "Vui lòng chọn người nhận ca";
const PASSWORD_MISSING: &str = "Vui lòng nhập mật khẩu người nhận ca";
const LEFT_CASH_TOO_HIGH: &str = "Tiền để lại két không được lớn hơn tiền mặt đếm được";
const NOT_COUNTED: &str = "—";

fn parse_cash(text: &str, label: &str) -> Result<Vnd, String> {
    match parse_vnd(text) {
        Ok(amount) if amount <= MAX_COUNTED_CASH => Ok(amount),
        Ok(_) | Err(MoneyTextProblem::Negative) => Err(format!(
            "{label} phải từ 0 đến {}{MONEY_UNIT}",
            format_vnd(MAX_COUNTED_CASH)
        )),
        Err(MoneyTextProblem::Empty) => Err(format!("Vui lòng nhập {}", label.to_lowercase())),
        Err(MoneyTextProblem::Unreadable) => Err(format!("{label} không hợp lệ")),
    }
}

fn parse_left_cash(text: &str, counted_cash: Vnd) -> Result<Vnd, String> {
    let left_cash = parse_cash(text, LEFT_CASH_LABEL)?;
    if left_cash > counted_cash {
        return Err(LEFT_CASH_TOO_HIGH.to_owned());
    }
    Ok(left_cash)
}

fn describe_live_gap(text: &str, expected: Vnd) -> Option<String> {
    parse_cash(text, "")
        .ok()
        .map(|amount| compare_cash(amount, expected).describe())
}

fn describe_open_tables(count: u64) -> Option<String> {
    (count > 0).then(|| format!("Còn {count} bàn đang chơi"))
}

fn describe_still_working(preview: &ShiftPreview, own_id: Option<&Id>) -> Option<String> {
    let names: Vec<&str> = preview
        .working_staff
        .iter()
        .filter(|staff| Some(&staff.id) != own_id)
        .map(|staff| staff.name.as_str())
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "Còn đang làm, sẽ được chấm giờ về cùng lúc: {}",
            names.join(", ")
        )
    })
}

fn describe_result(title: &str, shift: &Shift) -> String {
    format!(
        "{title} · Tiền mặt: {} · Chuyển khoản: {}",
        shift.cash_gap().describe(),
        shift.transfer_gap().describe()
    )
}

fn shift_to_cells(shift: &Shift, clock: &LocalClock) -> Vec<String> {
    vec![
        clock.describe_date_time(shift.closed_at),
        shift.kind.label().to_owned(),
        shift.staff_name.clone(),
        shift.receiver_name.clone().unwrap_or_default(),
        clock.describe_date_time(shift.from_at),
        format_vnd(shift.opening_cash),
        format_vnd(shift.computed_cash),
        format_vnd(shift.counted_cash),
        shift.cash_gap().describe(),
        format_vnd(shift.computed_transfer),
        shift
            .counted_transfer
            .map_or_else(|| NOT_COUNTED.to_owned(), format_vnd),
        shift.counted_transfer.map_or_else(
            || NOT_COUNTED.to_owned(),
            |_| shift.transfer_gap().describe(),
        ),
        format_vnd(shift.left_cash),
        shift.late_bill_count.to_string(),
        shift.note.clone(),
    ]
}

#[component]
pub fn ShiftsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::BANHANG_CHOTCA>
            <Shifts />
        </RequirePerm>
    }
}

#[component]
fn Shifts() -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let sync = use_sync();
    let load_count = RwSignal::new(0_u32);
    let current = LocalResource::new(move || {
        load_count.track();
        async move {
            let preview = api.get::<ShiftPreview>(paths::SHIFT_PREVIEW).await?;
            let receivers = api.get::<Vec<ShiftStaff>>(paths::SHIFT_RECEIVERS).await?;
            Ok::<_, ApiError>((preview, receivers))
        }
    });
    recheck_connection_when_lost(current);
    let reload = Callback::new(move |()| load_count.update(|count| *count += 1));
    Effect::new(move |_| {
        let has_failed = current.with_untracked(|state| matches!(state, Some(Err(_))));
        if sync.online.get() && has_failed {
            reload.run(());
        }
    });
    view! {
        <section class="shifts-page">
            <header class="page-header">
                <h1>"Giao ca"</h1>
            </header>
            <section class="card">
                <h2 class="section-title">"Nhân viên bán hàng giao ca"</h2>
                {move || {
                    render_online_state(
                        COUNTER_PC_OFF_TEXT,
                        current.get(),
                        "Không tải được ca hiện tại",
                        |(preview, receivers)| {
                            let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                            view! { <HandoverForm preview receivers clock reload /> }.into_any()
                        },
                    )
                }}
            </section>
            <Show when=move || auth.can(perm::DOANHTHU_XEM)>
                <ClosedShifts load_count />
            </Show>
        </section>
    }
}

#[component]
fn ClosedShifts(load_count: RwSignal<u32>) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let period = PeriodInput::new(PeriodChoice::Month);
    let filter = Memo::new(move |_| {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        let bounds = period.bounds(&clock, sync.now());
        ShiftFilter {
            from: bounds.from,
            to: bounds.to,
        }
    });
    let shifts = LocalResource::new(move || {
        load_count.track();
        let path = format!("{}{}", paths::SHIFTS, filter.get().to_query());
        async move { api.get::<Vec<Shift>>(&path).await }
    });
    view! {
        <h2 class="section-title">"Các ca đã chốt"</h2>
        <PeriodFilter input=period />
        {move || {
            render_load_state(
                shifts.get(),
                "Không tải được danh sách ca",
                |loaded| {
                    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                    render_table(
                        &LIST_HEADERS,
                        loaded.iter().map(|shift| shift_to_cells(shift, &clock)).collect(),
                        "Chưa có ca nào được chốt trong kỳ này",
                    )
                },
            )
        }}
    }
}

#[derive(Clone, Copy)]
struct CountInputs {
    cash: RwSignal<String>,
    transfer: RwSignal<String>,
    note: RwSignal<String>,
}

impl CountInputs {
    fn read(&self) -> Result<(Vnd, Vnd), String> {
        Ok((
            parse_cash(&self.cash.get_untracked(), CASH_LABEL)?,
            parse_cash(&self.transfer.get_untracked(), TRANSFER_LABEL)?,
        ))
    }
}

#[component]
fn HandoverForm(
    preview: ShiftPreview,
    receivers: Vec<ShiftStaff>,
    clock: LocalClock,
    reload: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let count = CountInputs {
        cash: RwSignal::new(String::new()),
        transfer: RwSignal::new(format_vnd(preview.transfer)),
        note: RwSignal::new(String::new()),
    };
    let receiver = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let is_password_shown = RwSignal::new(false);
    let error_message = RwSignal::new(None::<String>);
    let is_sending = RwSignal::new(false);
    let day_end_preview = RwSignal::new(None::<ShiftPreview>);
    let is_day_end_open = RwSignal::new(false);
    let receiver_options = build_choice_options(
        receivers
            .iter()
            .map(|receiver| (&receiver.id, receiver.name.as_str())),
    );
    let (expected_cash, machine_transfer) = (preview.expected_cash, preview.transfer);
    let read_handover = move || -> Result<ShiftHandover, String> {
        let receiver_id =
            pick_chosen_id(&receiver.get_untracked()).ok_or_else(|| RECEIVER_MISSING.to_owned())?;
        let (counted_cash, counted_transfer) = count.read()?;
        let receiver_password = password.get_untracked();
        if receiver_password.is_empty() {
            return Err(PASSWORD_MISSING.to_owned());
        }
        Ok(ShiftHandover {
            receiver_id,
            receiver_password,
            device_id: load_or_create_device_id(),
            counted_cash,
            counted_transfer,
            note: count.note.get_untracked(),
        })
    };
    let hand_over = move |event: SubmitEvent| {
        event.prevent_default();
        let request = match read_handover() {
            Ok(request) => request,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        error_message.set(None);
        is_sending.set(true);
        spawn_local(async move {
            match api
                .post::<_, HandoverReply>(paths::SHIFT_HANDOVER, &request)
                .await
            {
                Ok(reply) => {
                    let title = format!("Đã giao ca cho {}", reply.login.me.name);
                    toast.show(describe_result(&title, &reply.shift), ToastKind::Success);
                    if let Err(error) = auth.set_session(reply.login.token, reply.login.me) {
                        toast.show(error.to_string(), ToastKind::Error);
                    }
                    reload.run(());
                }
                Err(error) => error_message.set(Some(describe_counter_error(&error))),
            }
            is_sending.set(false);
        });
    };
    let ask_day_end = move |_| {
        if let Err(problem) = count.read() {
            error_message.set(Some(problem));
            return;
        }
        error_message.set(None);
        is_sending.set(true);
        spawn_local(async move {
            match api.get::<ShiftPreview>(paths::SHIFT_PREVIEW).await {
                Ok(fresh) => {
                    day_end_preview.set(Some(fresh));
                    is_day_end_open.set(true);
                }
                Err(error) => error_message.set(Some(describe_counter_error(&error))),
            }
            is_sending.set(false);
        });
    };
    view! {
        <dl class="system-facts">
            <dt>"Từ lúc"</dt>
            <dd>{clock.describe_date_time(preview.from_at)}</dd>
            <dt>"Tiền đầu ca"</dt>
            <dd>
                <Money value=preview.opening_cash />
            </dd>
            <dt>"Tiền mặt bán được"</dt>
            <dd>
                <Money value=preview.cash />
            </dd>
            <dt>"Tiền mặt phải có"</dt>
            <dd>
                <Money value=preview.expected_cash />
            </dd>
            <dt>"Chuyển khoản theo máy"</dt>
            <dd>
                <Money value=preview.transfer />
            </dd>
            <dt>"Số hóa đơn"</dt>
            <dd>{preview.bill_count}</dd>
            <LateBillFact count=preview.late_bill_count />
        </dl>
        <form class="settings-form" novalidate on:submit=hand_over>
            <Field label="Chọn người nhận ca">
                <ChoiceSelect
                    selected=receiver
                    name="receiver_id"
                    all_label="Chọn người nhận ca"
                    options=Signal::stored(receiver_options)
                />
            </Field>
            <Field label=CASH_LABEL>
                <input type="text" inputmode="numeric" name="counted_cash" bind:value=count.cash />
            </Field>
            <p class="shift-gap">{move || describe_live_gap(&count.cash.get(), expected_cash)}</p>
            <Field label=TRANSFER_LABEL>
                <input
                    type="text"
                    inputmode="numeric"
                    name="counted_transfer"
                    bind:value=count.transfer
                />
            </Field>
            <p class="shift-gap">
                {move || describe_live_gap(&count.transfer.get(), machine_transfer)}
            </p>
            <Field label="Chú thích">
                <input
                    type="text"
                    name="note"
                    maxlength=MAX_SHIFT_NOTE_CHARS
                    bind:value=count.note
                />
            </Field>
            <Field label="Mật khẩu người nhận ca">
                <span class="password-field">
                    <input
                        type=move || if is_password_shown.get() { "text" } else { "password" }
                        name="receiver_password"
                        autocomplete="off"
                        bind:value=password
                    />
                    <button
                        type="button"
                        class="button"
                        on:click=move |_| is_password_shown.update(|is_shown| *is_shown = !*is_shown)
                    >
                        {move || if is_password_shown.get() { "Ẩn" } else { "Hiện" }}
                    </button>
                </span>
            </Field>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <div class="dialog-actions dialog-actions-wrap">
                <button
                    type="button"
                    class="button"
                    disabled=move || is_sending.get()
                    on:click=ask_day_end
                >
                    "Kết thúc ngày làm việc"
                </button>
                <button
                    type="submit"
                    class="button button-primary"
                    disabled=move || is_sending.get()
                >
                    "Giao ca"
                </button>
            </div>
        </form>
        <Sheet open=is_day_end_open title="Kết thúc ngày làm việc">
            <DayEndForm preview=day_end_preview count open=is_day_end_open />
        </Sheet>
    }
}

#[component]
fn DayEndForm(
    preview: RwSignal<Option<ShiftPreview>>,
    count: CountInputs,
    open: RwSignal<bool>,
) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let left_cash = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_sending = RwSignal::new(false);
    let summary = move || {
        let own_id = auth.me.with(|me| me.as_ref().map(|me| me.id.clone()));
        preview.with(|preview| {
            preview.as_ref().map(|preview| {
                let lines = [
                    count
                        .cash
                        .with(|text| describe_live_gap(text, preview.expected_cash))
                        .map(|gap| format!("{CASH_LABEL}: {gap}")),
                    count
                        .transfer
                        .with(|text| describe_live_gap(text, preview.transfer))
                        .map(|gap| format!("{TRANSFER_LABEL}: {gap}")),
                ];
                let warnings = [
                    describe_open_tables(preview.open_table_count),
                    describe_still_working(preview, own_id.as_ref()),
                ];
                view! {
                    {lines
                        .into_iter()
                        .flatten()
                        .map(|line| view! { <p class="settings-hint">{line}</p> })
                        .collect_view()}
                    {warnings
                        .into_iter()
                        .flatten()
                        .map(|warning| view! { <p class="detail-warning">{warning}</p> })
                        .collect_view()}
                }
            })
        })
    };
    let read_day_end = move || -> Result<DayEnd, String> {
        let (counted_cash, counted_transfer) = count.read()?;
        Ok(DayEnd {
            counted_cash,
            counted_transfer,
            left_cash: parse_left_cash(&left_cash.get_untracked(), counted_cash)?,
            note: count.note.get_untracked(),
        })
    };
    let end_day = move |event: SubmitEvent| {
        event.prevent_default();
        let request = match read_day_end() {
            Ok(request) => request,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        error_message.set(None);
        is_sending.set(true);
        spawn_local(async move {
            match api
                .post::<_, DayEndReply>(paths::SHIFT_END_DAY, &request)
                .await
            {
                Ok(reply) => {
                    toast.show(
                        describe_result("Đã kết thúc ngày làm việc", &reply.shift),
                        ToastKind::Success,
                    );
                    open.set(false);
                    auth.clear();
                }
                Err(error) => {
                    error_message.set(Some(describe_counter_error(&error)));
                    is_sending.set(false);
                }
            }
        });
    };
    view! {
        <form novalidate on:submit=end_day>
            {summary}
            <Field label="Tiền để lại két*">
                <input type="text" inputmode="numeric" name="left_cash" bind:value=left_cash />
            </Field>
            <p class="settings-hint">"Số tiền này là tiền đầu ca của ngày hôm sau."</p>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button
                type="submit"
                class="button button-primary button-block"
                disabled=move || is_sending.get()
            >
                "Xác nhận kết thúc ngày"
            </button>
        </form>
    }
}

#[component]
fn LateBillFact(count: u64) -> impl IntoView {
    (count > 0).then(|| {
        view! {
            <dt>"Đồng bộ muộn"</dt>
            <dd>{format!("{count} hóa đơn")}</dd>
        }
    })
}

#[cfg(test)]
mod tests {
    use bia_core::ids::UtcMs;
    use bia_core::shift::ShiftKind;
    use bia_core::testkit::local_time;

    use super::*;

    fn shift() -> Shift {
        Shift {
            id: Id::from("shift-1"),
            kind: ShiftKind::Handover,
            closed_at: local_time(22, 0),
            staff_id: Id::from("staff-an"),
            staff_name: String::from("An"),
            receiver_id: Some(Id::from("staff-binh")),
            receiver_name: Some(String::from("Bình")),
            from_at: local_time(8, 0),
            opening_cash: 500_000,
            counted_cash: 1_490_000,
            computed_cash: 1_000_000,
            counted_transfer: Some(250_000),
            computed_transfer: 250_000,
            late_bill_count: 2,
            lost: 10_000,
            excess: 0,
            transfer_lost: 0,
            transfer_excess: 0,
            left_cash: 1_490_000,
            note: String::from("đổi 1tr5"),
        }
    }

    fn preview_with(names: &[&str]) -> ShiftPreview {
        ShiftPreview {
            from_at: UtcMs(0),
            opening_cash: 0,
            cash: 0,
            expected_cash: 0,
            transfer: 0,
            bill_count: 0,
            late_bill_count: 0,
            open_table_count: 0,
            working_staff: names
                .iter()
                .map(|name| ShiftStaff {
                    id: Id::from(*name),
                    name: (*name).to_owned(),
                })
                .collect(),
        }
    }

    #[test]
    fn an_amount_reads_with_or_without_thousand_separators() {
        assert_eq!(
            ["1.250.000", "1,250,000", " 1 250 000 ", "0", "950000"]
                .map(|text| parse_cash(text, CASH_LABEL)),
            [
                Ok(1_250_000),
                Ok(1_250_000),
                Ok(1_250_000),
                Ok(0),
                Ok(950_000)
            ]
        );
    }

    #[test]
    fn an_amount_that_is_missing_unreadable_or_out_of_range_names_its_field() {
        assert_eq!(
            ["", "abc", "9,5", "-5", "10.000.000.001"].map(|text| parse_cash(text, CASH_LABEL)),
            [
                Err(String::from("Vui lòng nhập tiền mặt")),
                Err(String::from("Tiền mặt không hợp lệ")),
                Err(String::from("Tiền mặt không hợp lệ")),
                Err(String::from("Tiền mặt phải từ 0 đến 10.000.000.000đ")),
                Err(String::from("Tiền mặt phải từ 0 đến 10.000.000.000đ")),
            ]
        );
    }

    #[test]
    fn the_cash_left_may_reach_the_counted_cash_and_not_pass_it() {
        assert_eq!(
            ["500.000", "500.001"].map(|text| parse_left_cash(text, 500_000)),
            [Ok(500_000), Err(LEFT_CASH_TOO_HIGH.to_owned())]
        );
    }

    #[test]
    fn the_gap_shows_only_once_the_amount_can_be_read() {
        assert_eq!(
            ["", "900.000", "1.000.000", "1.050.000"]
                .map(|text| describe_live_gap(text, 1_000_000)),
            [
                None,
                Some(String::from("Thiếu 100.000đ")),
                Some(String::from("Khớp")),
                Some(String::from("Thừa 50.000đ")),
            ]
        );
    }

    #[test]
    fn the_end_of_the_day_warns_about_running_tables_and_the_others_still_working() {
        assert_eq!(
            [0, 1].map(describe_open_tables),
            [None, Some(String::from("Còn 1 bàn đang chơi"))]
        );
        assert_eq!(
            [&["An"][..], &["An", "Bình"][..]]
                .map(|names| describe_still_working(&preview_with(names), Some(&Id::from("An")))),
            [
                None,
                Some(String::from(
                    "Còn đang làm, sẽ được chấm giờ về cùng lúc: Bình"
                ))
            ]
        );
    }

    #[test]
    fn a_shift_row_lists_the_people_the_money_and_the_note() {
        assert_eq!(
            shift_to_cells(&shift(), &LocalClock::default()),
            [
                "12/12/2026 22:00",
                "Giao ca",
                "An",
                "Bình",
                "12/12/2026 08:00",
                "500.000",
                "1.000.000",
                "1.490.000",
                "Thiếu 10.000đ",
                "250.000",
                "250.000",
                "Khớp",
                "1.490.000",
                "2",
                "đổi 1tr5"
            ]
            .map(str::to_owned)
        );
    }

    #[test]
    fn a_shift_of_an_older_version_shows_no_transfer_count() {
        let old = Shift {
            counted_transfer: None,
            ..shift()
        };
        assert_eq!(
            shift_to_cells(&old, &LocalClock::default())[10..12],
            [NOT_COUNTED, NOT_COUNTED]
        );
    }
}
