use bia_core::attendance::describe_minutes;
use bia_core::catalog::Catalog;
use bia_core::ids::Id;
use bia_core::money::{MONEY_UNIT, MoneyTextProblem, Vnd, format_money, format_vnd, parse_vnd};
use bia_core::payroll::{
    AdjustmentChange, HourlyRate, MAX_ADJUSTMENT_NOTE_CHARS, MAX_HOURLY_RATE, PayMonth,
    PayrollLine, PayrollMonthChoice, PayrollSheet, RateChange,
};
use bia_core::perm;
use bia_core::sync::paths;
use chrono::NaiveDate;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::use_api;
use crate::components::export_button::{ExportButton, ExportFile};
use crate::components::load_state::{
    COUNTER_PC_OFF_TEXT, OnlineOnly, describe_counter_error, render_online_state,
};
use crate::sync::use_sync;
use crate::ui::{
    ChangeInput, ChipOption, ChoiceSelect, ConfirmDialog, DataTable, Field, RequirePerm, Sheet,
    ToastKind, build_choice_options, pick_chosen_id, render_table, use_toast,
};

const LINE_HEADERS: [&str; 8] = [
    "Nhân viên",
    "Giờ công",
    "Tiền lương",
    "Thưởng / trừ",
    "Ghi chú",
    "Thực nhận",
    "Lưu ý",
    "",
];
const RATE_HEADERS: [&str; 3] = ["Nhân viên", "Đơn giá giờ", "Áp dụng từ"];
const NO_LINES_TEXT: &str = "Chưa có giờ công trong tháng này";
const NO_RATES_TEXT: &str = "Chưa đặt đơn giá cho ai";
const INVALID_MONTH_TEXT: &str = "Chọn tháng để xem bảng lương";
const STAFF_MISSING: &str = "Vui lòng chọn nhân viên";
const FROM_DAY_INVALID: &str = "Ngày áp dụng không hợp lệ";
const AMOUNT_INVALID: &str = "Số tiền không hợp lệ";
const NOTE_MISSING: &str = "Vui lòng nhập ghi chú";

fn line_to_cells(line: &PayrollLine) -> Vec<String> {
    vec![
        line.staff_name.clone(),
        describe_minutes(line.minutes),
        format_money(line.pay),
        format_money(line.adjustment),
        line.adjustment_note.clone(),
        format_money(line.total),
        line.warnings().join(" · "),
    ]
}

fn rate_to_cells(rate: &HourlyRate) -> Vec<String> {
    vec![
        rate.staff_name.clone(),
        format_money(rate.per_hour),
        rate.from_day.format("%d/%m/%Y").to_string(),
    ]
}

fn list_payable_staff(catalog: &Catalog) -> Vec<ChipOption> {
    let is_director = |role_id: &Id| {
        catalog
            .roles
            .iter()
            .any(|role| role.id == *role_id && role.is_director)
    };
    build_choice_options(
        catalog
            .staff
            .iter()
            .filter(|staff| staff.active && !is_director(&staff.role_id))
            .map(|staff| (&staff.id, staff.name.as_str())),
    )
}

fn read_rate(staff_key: &str, per_hour: &str, from_day: &str) -> Result<RateChange, String> {
    let staff_id = pick_chosen_id(staff_key).ok_or_else(|| STAFF_MISSING.to_owned())?;
    let per_hour = parse_vnd(per_hour)
        .ok()
        .filter(|amount| (1..=MAX_HOURLY_RATE).contains(amount))
        .ok_or_else(|| {
            format!(
                "Đơn giá giờ phải từ 1 đến {}{MONEY_UNIT}",
                format_vnd(MAX_HOURLY_RATE)
            )
        })?;
    let from_day = from_day
        .trim()
        .parse::<NaiveDate>()
        .map_err(|_| FROM_DAY_INVALID.to_owned())?;
    Ok(RateChange {
        staff_id,
        per_hour,
        from_day,
    })
}

fn parse_signed_amount(text: &str) -> Result<Vnd, MoneyTextProblem> {
    let text = text.trim();
    match text.strip_prefix('-') {
        Some(deduction) => parse_vnd(deduction).map(|amount| -amount),
        None => parse_vnd(text.strip_prefix('+').unwrap_or(text)),
    }
}

fn read_adjustment(amount: &str, note: &str) -> Result<(Vnd, String), &'static str> {
    let amount = parse_signed_amount(amount).map_err(|_| AMOUNT_INVALID)?;
    let note = note.trim();
    if amount != 0 && note.is_empty() {
        return Err(NOTE_MISSING);
    }
    Ok((amount, note.to_owned()))
}

#[component]
pub fn PayrollPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::NHANVIEN_LUONG>
            <Payroll />
        </RequirePerm>
    }
}

#[component]
fn Payroll() -> impl IntoView {
    let sync = use_sync();
    let last_month = sync
        .catalog
        .with_untracked(|catalog| PayMonth::containing(catalog.clock().local_date(sync.now())))
        .previous();
    let month_text = RwSignal::new(last_month.to_string());
    let month = Memo::new(move |_| month_text.with(|text| text.trim().parse::<PayMonth>().ok()));
    let export_file = Signal::derive(move || {
        month.get().map(|month| ExportFile {
            path: format!("{}?month={month}", paths::PAYROLL_EXPORT),
            name: month.file_name(),
        })
    });
    view! {
        <section class="payroll-page">
            <header class="page-header">
                <h1>"Bảng lương"</h1>
                <ExportButton file=export_file />
            </header>
            <div class="form-grid">
                <Field label="Tháng">
                    <ChangeInput value=month_text name="month" kind="month" />
                </Field>
            </div>
            <OnlineOnly text=COUNTER_PC_OFF_TEXT>
                <PayrollView month />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn PayrollView(month: Memo<Option<PayMonth>>) -> impl IntoView {
    let api = use_api();
    let sheet = LocalResource::new(move || {
        let path = month
            .get()
            .map(|month| format!("{}?month={month}", paths::PAYROLL));
        async move {
            match path {
                Some(path) => api.get::<PayrollSheet>(&path).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let rates = LocalResource::new(move || async move {
        api.get::<Vec<HourlyRate>>(paths::PAYROLL_RATES).await
    });
    let reload = Callback::new(move |()| {
        sheet.refetch();
        rates.refetch();
    });
    let adjusting = RwSignal::new(None::<PayrollLine>);
    let is_adjust_open = RwSignal::new(false);
    let adjust = Callback::new(move |line: PayrollLine| {
        adjusting.set(Some(line));
        is_adjust_open.set(true);
    });
    let rate_staff = RwSignal::new(String::new());
    let is_rate_open = RwSignal::new(false);
    let set_rate = Callback::new(move |staff_id: Option<Id>| {
        rate_staff.set(staff_id.map(|id| id.to_string()).unwrap_or_default());
        is_rate_open.set(true);
    });
    view! {
        {move || {
            render_online_state(
                COUNTER_PC_OFF_TEXT,
                sheet.get(),
                "Không tải được bảng lương",
                |loaded| match loaded.zip(month.get_untracked()) {
                    Some((sheet, month)) => {
                        view! { <PayrollBody sheet month adjust set_rate reload /> }.into_any()
                    }
                    None => view! { <p class="empty-state">{INVALID_MONTH_TEXT}</p> }.into_any(),
                },
            )
        }}
        <div class="page-header">
            <h2 class="section-title">"Đơn giá giờ"</h2>
            <button type="button" class="button" on:click=move |_| set_rate.run(None)>
                "Đặt đơn giá"
            </button>
        </div>
        {move || {
            render_online_state(
                COUNTER_PC_OFF_TEXT,
                rates.get(),
                "Không tải được đơn giá",
                |loaded| {
                    render_table(
                        &RATE_HEADERS,
                        loaded.iter().map(rate_to_cells).collect(),
                        NO_RATES_TEXT,
                    )
                },
            )
        }}
        <Sheet open=is_adjust_open title="Thưởng / trừ">
            <AdjustmentForm month line=adjusting open=is_adjust_open on_saved=reload />
        </Sheet>
        <Sheet open=is_rate_open title="Đặt đơn giá giờ">
            <RateForm month staff=rate_staff open=is_rate_open on_saved=reload />
        </Sheet>
    }
}

#[component]
fn PayrollBody(
    sheet: PayrollSheet,
    month: PayMonth,
    adjust: Callback<PayrollLine>,
    set_rate: Callback<Option<Id>>,
    reload: Callback<()>,
) -> impl IntoView {
    let sync = use_sync();
    let is_closed = sheet.closed;
    let is_finished = sync
        .catalog
        .with_untracked(|catalog| month.is_finished(catalog.clock().local_date(sync.now())));
    let status = match (sheet.closed_at, is_finished) {
        (Some(closed_at), _) => format!(
            "Đã chốt · {}",
            sync.catalog
                .with_untracked(|catalog| catalog.clock().describe_date_time(closed_at))
        ),
        (None, true) => String::from("Chưa chốt"),
        (None, false) => String::from("Tháng chưa hết, số liệu còn thay đổi"),
    };
    let total = format!("Tổng thực nhận: {}", format_money(sheet.total()));
    let has_lines = !sheet.rows.is_empty();
    let rows = sheet
        .rows
        .into_iter()
        .map(|line| {
            let cells = line_to_cells(&line)
                .into_iter()
                .map(|cell| view! { <td>{cell}</td> })
                .collect_view();
            let actions = (!is_closed).then(|| {
                let staff_id = line.staff_id.clone();
                view! {
                    <div class="row-actions">
                        <button
                            type="button"
                            class="button"
                            on:click=move |_| set_rate.run(Some(staff_id.clone()))
                        >
                            "Đơn giá"
                        </button>
                        <button
                            type="button"
                            class="button"
                            on:click=move |_| adjust.run(line.clone())
                        >
                            "Thưởng / trừ"
                        </button>
                    </div>
                }
            });
            view! { <tr>{cells} <td>{actions}</td></tr> }
        })
        .collect_view();
    let table = if has_lines {
        view! {
            <DataTable headers=LINE_HEADERS.to_vec()>{rows}</DataTable>
            <p class="list-total">{total}</p>
        }
        .into_any()
    } else {
        view! { <p class="empty-state">{NO_LINES_TEXT}</p> }.into_any()
    };
    view! {
        <p class="settings-hint">{status}</p>
        {table}
        {(is_closed || is_finished).then(|| view! { <ClosingButton month is_closed reload /> })}
    }
}

#[component]
fn ClosingButton(month: PayMonth, is_closed: bool, reload: Callback<()>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let is_confirm_open = RwSignal::new(false);
    let is_sending = RwSignal::new(false);
    let label = if is_closed {
        "Mở lại"
    } else {
        "Chốt lương"
    };
    let question = if is_closed {
        format!(
            "Mở lại lương {}?\nGiờ công, đơn giá và thưởng / trừ của tháng này sẽ sửa được.",
            month.label()
        )
    } else {
        format!(
            "Chốt lương {}?\nGiờ công, đơn giá và thưởng / trừ của tháng này sẽ bị khóa.",
            month.label()
        )
    };
    let send = Callback::new(move |()| {
        let (path, done) = if is_closed {
            (paths::PAYROLL_REOPEN, "Đã mở lại lương")
        } else {
            (paths::PAYROLL_CLOSE, "Đã chốt lương")
        };
        is_sending.set(true);
        spawn_local(async move {
            let request = PayrollMonthChoice {
                month: month.to_string(),
            };
            match api.post::<_, PayrollSheet>(path, &request).await {
                Ok(_) => {
                    toast.show(format!("{done} {}", month.label()), ToastKind::Success);
                    reload.run(());
                }
                Err(error) => toast.show(describe_counter_error(&error), ToastKind::Error),
            }
            is_sending.set(false);
        });
    });
    view! {
        <button
            type="button"
            class="button"
            class:button-primary=!is_closed
            disabled=move || is_sending.get()
            on:click=move |_| is_confirm_open.set(true)
        >
            {label}
        </button>
        <ConfirmDialog
            open=is_confirm_open
            message=Signal::stored(question)
            on_confirm=send
        />
    }
}

#[component]
fn AdjustmentForm(
    month: Memo<Option<PayMonth>>,
    line: RwSignal<Option<PayrollLine>>,
    open: RwSignal<bool>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let amount = RwSignal::new(String::new());
    let note = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(line) = line.get() {
            amount.set(format_vnd(line.adjustment));
            note.set(line.adjustment_note);
            error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let Some((line, month)) = line.get_untracked().zip(month.get_untracked()) else {
            return;
        };
        let (amount, note) = match read_adjustment(&amount.get_untracked(), &note.get_untracked()) {
            Ok(read) => read,
            Err(problem) => {
                error_message.set(Some(problem.to_owned()));
                return;
            }
        };
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            let request = AdjustmentChange {
                staff_id: line.staff_id,
                month: month.to_string(),
                amount,
                note,
            };
            match api
                .put::<_, PayrollSheet>(paths::PAYROLL_ADJUSTMENTS, &request)
                .await
            {
                Ok(_) => {
                    toast.show(
                        format!("Đã lưu thưởng / trừ của {}", line.staff_name),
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
                {move || line.with(|line| line.as_ref().map(|line| line.staff_name.clone()))}
            </p>
            <Field label="Số tiền (thêm dấu trừ để trừ lương)">
                <input type="text" name="amount" bind:value=amount />
            </Field>
            <Field label="Ghi chú*">
                <input
                    type="text"
                    name="note"
                    maxlength=MAX_ADJUSTMENT_NOTE_CHARS
                    bind:value=note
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

#[component]
fn RateForm(
    month: Memo<Option<PayMonth>>,
    staff: RwSignal<String>,
    open: RwSignal<bool>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let toast = use_toast();
    let per_hour = RwSignal::new(String::new());
    let from_day = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let staff_options = Signal::derive(move || sync.catalog.with(list_payable_staff));
    Effect::new(move |_| {
        if open.get() {
            per_hour.set(String::new());
            from_day.set(
                month
                    .get_untracked()
                    .map(|month| month.first_day().to_string())
                    .unwrap_or_default(),
            );
            error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let request = match read_rate(
            &staff.get_untracked(),
            &per_hour.get_untracked(),
            &from_day.get_untracked(),
        ) {
            Ok(request) => request,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api
                .post::<_, HourlyRate>(paths::PAYROLL_RATES, &request)
                .await
            {
                Ok(saved) => {
                    toast.show(
                        format!("Đã lưu đơn giá của {}", saved.staff_name),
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
            <Field label="Nhân viên">
                <ChoiceSelect
                    selected=staff
                    name="staff_id"
                    all_label="Chọn nhân viên"
                    options=staff_options
                />
            </Field>
            <Field label="Đơn giá mỗi giờ">
                <input type="text" inputmode="numeric" name="per_hour" bind:value=per_hour />
            </Field>
            <Field label="Áp dụng từ ngày">
                <input type="date" name="from_day" bind:value=from_day />
            </Field>
            <p class="settings-hint">"Giờ công trước ngày áp dụng giữ đơn giá cũ."</p>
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
    use bia_core::testkit::{ids, sample_catalog};

    use super::*;

    #[test]
    fn a_line_shows_hours_money_and_what_to_fix() {
        let line = PayrollLine {
            staff_id: Id::from("staff-1"),
            staff_name: String::from("An"),
            minutes: 190,
            pay: 79_000,
            adjustment: -50_000,
            adjustment_note: String::from("Tạm ứng"),
            total: 29_000,
            has_rate: true,
            unresolved_count: 1,
        };
        assert_eq!(
            line_to_cells(&line),
            [
                "An",
                "3 giờ 10 phút",
                "79.000 đ",
                "-50.000 đ",
                "Tạm ứng",
                "29.000 đ",
                "1 dòng chưa có giờ về"
            ]
        );
    }

    #[test]
    fn the_director_is_left_out_of_the_staff_to_pay() {
        assert_eq!(
            list_payable_staff(&sample_catalog())
                .into_iter()
                .map(|option| option.key)
                .collect::<Vec<_>>(),
            [ids::CASHIER]
        );
    }

    #[test]
    fn a_rate_needs_a_staff_an_amount_in_range_and_a_day() {
        let problem = |staff: &str, per_hour: &str, from_day: &str| {
            read_rate(staff, per_hour, from_day).err()
        };
        let out_of_range = Some(String::from("Đơn giá giờ phải từ 1 đến 10.000.000đ"));
        assert_eq!(
            [
                problem("", "25.000", "2026-11-01"),
                problem("staff-1", "0", "2026-11-01"),
                problem("staff-1", "10.000.001", "2026-11-01"),
                problem("staff-1", "25.000", ""),
                problem("staff-1", "25.000", "2026-11-01"),
            ],
            [
                Some(STAFF_MISSING.to_owned()),
                out_of_range.clone(),
                out_of_range,
                Some(FROM_DAY_INVALID.to_owned()),
                None
            ]
        );
    }

    #[test]
    fn an_adjustment_reads_both_signs_and_needs_a_note_unless_it_is_zero() {
        assert_eq!(
            [
                read_adjustment("100.000", "Thưởng"),
                read_adjustment("+100.000", " Thưởng "),
                read_adjustment("-50.000", "Tạm ứng"),
                read_adjustment("0", ""),
                read_adjustment("100.000", "  "),
                read_adjustment("--5", "x"),
            ],
            [
                Ok((100_000, String::from("Thưởng"))),
                Ok((100_000, String::from("Thưởng"))),
                Ok((-50_000, String::from("Tạm ứng"))),
                Ok((0, String::new())),
                Err(NOTE_MISSING),
                Err(AMOUNT_INVALID),
            ]
        );
    }
}
