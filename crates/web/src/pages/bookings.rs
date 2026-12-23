use bia_core::booking::{Booking, BookingSettings, BookingStatus, MAX_BOOKING_MINUTES};
use bia_core::catalog::{Catalog, MAX_CUSTOMER_PHONE_CHARS, Table};
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{
    BookingApprove, BookingArrive, BookingCancel, BookingCreate, BookingReject, BookingReschedule,
    Op,
};
use bia_core::perm;
use bia_core::state::SalesState;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::api::use_auth;
use crate::components::admin_form::{EditorFooter, EditorState, require_name};
use crate::components::booking_card::BookingCard;
use crate::components::booking_settings::{BookingSettingsCache, use_booking_settings};
use crate::sync::{SyncEngine, use_submit_op, use_sync, use_ticking_now};
use crate::ui::{
    ChipOption, Chips, ChoiceSelect, Field, ReasonDialog, RequirePerm, Sheet, ToastKind,
    build_choice_options, use_toast,
};

const MS_PER_MINUTE: i64 = 60_000;
const MS_PER_DAY: i64 = 24 * 60 * MS_PER_MINUTE;
const MAX_REASON_CHARS: usize = 200;
const MAX_NOTE_CHARS: usize = 200;
const MAX_NAME_CHARS: usize = 100;
const DEFAULT_PARTY_SIZE: &str = "2";
const NAME_LABEL: &str = "Tên khách";
const EMPTY_LIST_TEXT: &str = "Chưa có lượt đặt bàn nào";
const SAVED_TEXT: &str = "Đã lưu lượt đặt bàn";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BookingTab {
    Pending,
    Held,
    Recent,
}

impl BookingTab {
    const ALL: [BookingTab; 3] = [BookingTab::Pending, BookingTab::Held, BookingTab::Recent];

    fn key(self) -> &'static str {
        match self {
            BookingTab::Pending => "pending",
            BookingTab::Held => "held",
            BookingTab::Recent => "recent",
        }
    }

    fn label(self) -> &'static str {
        match self {
            BookingTab::Pending => "Chờ duyệt",
            BookingTab::Held => "Đang giữ",
            BookingTab::Recent => "Gần đây",
        }
    }

    fn from_key(key: &str) -> BookingTab {
        BookingTab::ALL
            .into_iter()
            .find(|tab| tab.key() == key)
            .unwrap_or(BookingTab::Pending)
    }

    fn holds(self, status: BookingStatus) -> bool {
        match self {
            BookingTab::Pending => status == BookingStatus::Pending,
            BookingTab::Held => status == BookingStatus::Held,
            BookingTab::Recent => status.is_final(),
        }
    }
}

fn count_tab(view: &SalesState, tab: BookingTab) -> usize {
    view.bookings
        .values()
        .filter(|booking| tab.holds(booking.status))
        .count()
}

fn list_tab_bookings(view: &SalesState, tab: BookingTab) -> Vec<Booking> {
    let mut bookings: Vec<Booking> = view
        .bookings
        .values()
        .filter(|booking| tab.holds(booking.status))
        .cloned()
        .collect();
    match tab {
        BookingTab::Recent => bookings
            .sort_by(|left, right| (right.updated_at, &left.id).cmp(&(left.updated_at, &right.id))),
        BookingTab::Pending | BookingTab::Held => bookings
            .sort_by(|left, right| (left.start_at, &left.id).cmp(&(right.start_at, &right.id))),
    }
    bookings
}

fn build_tab_chips(view: &SalesState) -> Vec<ChipOption> {
    BookingTab::ALL
        .into_iter()
        .map(|tab| ChipOption {
            key: tab.key().to_owned(),
            label: tab.label().to_owned(),
            count: Some(count_tab(view, tab)),
        })
        .collect()
}

fn describe_counts(view: &SalesState) -> String {
    format!(
        "{} chờ duyệt • {} đang giữ bàn • {} lượt gần đây",
        count_tab(view, BookingTab::Pending),
        count_tab(view, BookingTab::Held),
        count_tab(view, BookingTab::Recent)
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BookingAction {
    Approve,
    Reject,
    Move,
    Arrive,
    Cancel,
}

impl BookingAction {
    fn label(self) -> &'static str {
        match self {
            BookingAction::Approve => "Duyệt",
            BookingAction::Reject => "Từ chối",
            BookingAction::Move => "Dời",
            BookingAction::Arrive => "Khách tới",
            BookingAction::Cancel => "Hủy",
        }
    }

    fn button_class(self) -> &'static str {
        match self {
            BookingAction::Approve | BookingAction::Arrive => "button button-primary",
            BookingAction::Reject | BookingAction::Cancel => "button button-danger",
            BookingAction::Move => "button",
        }
    }

    fn needs_reason(self) -> bool {
        matches!(self, BookingAction::Reject | BookingAction::Cancel)
    }
}

fn list_actions(status: BookingStatus) -> &'static [BookingAction] {
    match status {
        BookingStatus::Pending => &[
            BookingAction::Approve,
            BookingAction::Reject,
            BookingAction::Move,
        ],
        BookingStatus::Held => &[
            BookingAction::Arrive,
            BookingAction::Move,
            BookingAction::Cancel,
        ],
        BookingStatus::Rejected | BookingStatus::Arrived | BookingStatus::Cancelled => &[],
    }
}

fn describe_reason_question(action: BookingAction, booking: &Booking) -> String {
    format!("{} lượt đặt của {}?", action.label(), booking.customer_name)
}

fn build_action_op(
    action: BookingAction,
    booking: &Booking,
    reason: &str,
    at: UtcMs,
) -> Option<Op> {
    let booking_id = booking.id.clone();
    let op = match action {
        BookingAction::Approve => Op::BookingApprove(BookingApprove {
            booking_id,
            table_id: booking.table_id.clone(),
            at,
        }),
        BookingAction::Reject => Op::BookingReject(BookingReject {
            booking_id,
            reason: reason.to_owned(),
            at,
        }),
        BookingAction::Arrive => Op::BookingArrive(BookingArrive {
            booking_id,
            session_id: None,
            at,
        }),
        BookingAction::Cancel => Op::BookingCancel(BookingCancel {
            booking_id,
            reason: reason.to_owned(),
            at,
        }),
        BookingAction::Move => return None,
    };
    Some(op)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BookingText {
    customer_name: String,
    phone: String,
    party_size: String,
    table_key: String,
    start: String,
    end: String,
    note: String,
}

struct FormContext<'a> {
    clock: LocalClock,
    settings: &'a BookingSettings,
    catalog: &'a Catalog,
    now: UtcMs,
}

struct Window {
    start_at: UtcMs,
    end_at: UtcMs,
    hold_until: UtcMs,
}

fn build_new_text(form: &FormContext) -> BookingText {
    BookingText {
        customer_name: String::new(),
        phone: String::new(),
        party_size: DEFAULT_PARTY_SIZE.to_owned(),
        table_key: String::new(),
        start: form.clock.format_date_time_input(form.now),
        end: String::new(),
        note: String::new(),
    }
}

fn build_move_text(booking: &Booking, clock: &LocalClock) -> BookingText {
    BookingText {
        customer_name: booking.customer_name.clone(),
        phone: booking.phone.clone(),
        party_size: booking.party_size.to_string(),
        table_key: booking
            .table_id
            .as_ref()
            .map(Id::to_string)
            .unwrap_or_default(),
        start: clock.format_date_time_input(booking.start_at),
        end: clock.format_date_time_input(booking.end_at),
        note: booking.note.clone(),
    }
}

fn read_window(text: &BookingText, form: &FormContext) -> Result<Window, String> {
    let start_at = form
        .clock
        .parse_date_time(&text.start)
        .ok_or_else(|| String::from("Giờ bắt đầu không hợp lệ"))?;
    let latest_start = form.now.0 + i64::from(form.settings.max_days_ahead) * MS_PER_DAY;
    if start_at.0 > latest_start {
        return Err(format!(
            "Chỉ đặt trước tối đa {} ngày",
            form.settings.max_days_ahead
        ));
    }
    let end_at = match text.end.trim() {
        "" => start_at.plus_minutes(form.settings.default_minutes),
        end => form
            .clock
            .parse_date_time(end)
            .ok_or_else(|| String::from("Giờ kết thúc không hợp lệ"))?,
    };
    if end_at <= start_at {
        return Err(String::from("Giờ kết thúc phải sau giờ bắt đầu"));
    }
    if end_at.0 - start_at.0 > i64::from(MAX_BOOKING_MINUTES) * MS_PER_MINUTE {
        return Err(format!("Mỗi lượt đặt tối đa {MAX_BOOKING_MINUTES} phút"));
    }
    Ok(Window {
        start_at,
        end_at,
        hold_until: start_at.plus_minutes(form.settings.hold_minutes),
    })
}

fn read_table<'a>(text: &BookingText, form: &'a FormContext) -> Result<Option<&'a Table>, String> {
    if text.table_key.is_empty() {
        return Ok(None);
    }
    form.catalog
        .table(&Id::from(text.table_key.as_str()))
        .map(Some)
        .ok_or_else(|| String::from("Bàn không có trong danh sách"))
}

fn read_party_size(text: &BookingText) -> Result<u16, String> {
    text.party_size
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|party_size| *party_size > 0)
        .ok_or_else(|| String::from("Số người phải từ 1 trở lên"))
}

fn read_create_op(text: &BookingText, form: &FormContext, booking_id: Id) -> Result<Op, String> {
    let customer_name = require_name(NAME_LABEL, &text.customer_name)?;
    let party_size = read_party_size(text)?;
    let table = read_table(text, form)?;
    let window = read_window(text, form)?;
    let note = text.note.trim().to_owned();
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(format!("Ghi chú tối đa {MAX_NOTE_CHARS} ký tự"));
    }
    Ok(Op::BookingCreate(BookingCreate {
        booking_id,
        customer_name,
        phone: text.phone.trim().to_owned(),
        party_size,
        table_type_id: table.map(|table| table.type_id.clone()),
        table_id: table.map(|table| table.id.clone()),
        start_at: window.start_at,
        end_at: window.end_at,
        hold_until: window.hold_until,
        note,
        held: true,
        at: form.now,
    }))
}

fn read_move_op(text: &BookingText, form: &FormContext, booking: &Booking) -> Result<Op, String> {
    let table = read_table(text, form)?;
    if table.is_none() && booking.table_id.is_some() {
        return Err(String::from("Chọn bàn khác để dời, không bỏ xếp bàn được"));
    }
    let window = read_window(text, form)?;
    Ok(Op::BookingReschedule(BookingReschedule {
        booking_id: booking.id.clone(),
        table_id: table.map(|table| table.id.clone()),
        start_at: window.start_at,
        end_at: window.end_at,
        hold_until: window.hold_until,
        at: form.now,
    }))
}

fn with_form<T>(
    sync: SyncEngine,
    settings: BookingSettingsCache,
    read: impl FnOnce(&FormContext) -> T,
) -> T {
    let settings = settings.get_untracked();
    let now = sync.now();
    sync.catalog.with_untracked(|catalog| {
        read(&FormContext {
            clock: catalog.clock(),
            settings: &settings,
            catalog,
            now,
        })
    })
}

#[derive(Clone, Copy)]
struct BookingFields {
    customer_name: RwSignal<String>,
    phone: RwSignal<String>,
    party_size: RwSignal<String>,
    table_key: RwSignal<String>,
    start: RwSignal<String>,
    end: RwSignal<String>,
    note: RwSignal<String>,
}

impl BookingFields {
    fn new() -> BookingFields {
        BookingFields {
            customer_name: RwSignal::new(String::new()),
            phone: RwSignal::new(String::new()),
            party_size: RwSignal::new(String::new()),
            table_key: RwSignal::new(String::new()),
            start: RwSignal::new(String::new()),
            end: RwSignal::new(String::new()),
            note: RwSignal::new(String::new()),
        }
    }

    fn read(&self) -> BookingText {
        BookingText {
            customer_name: self.customer_name.get_untracked(),
            phone: self.phone.get_untracked(),
            party_size: self.party_size.get_untracked(),
            table_key: self.table_key.get_untracked(),
            start: self.start.get_untracked(),
            end: self.end.get_untracked(),
            note: self.note.get_untracked(),
        }
    }

    fn show(&self, text: &BookingText) {
        self.customer_name.set(text.customer_name.clone());
        self.phone.set(text.phone.clone());
        self.party_size.set(text.party_size.clone());
        self.table_key.set(text.table_key.clone());
        self.start.set(text.start.clone());
        self.end.set(text.end.clone());
        self.note.set(text.note.clone());
    }
}

#[component]
pub fn BookingsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::BANHANG_DATBAN_XEM>
            <Bookings />
        </RequirePerm>
    }
}

#[component]
fn Bookings() -> impl IntoView {
    let sync = use_sync();
    let auth = use_auth();
    let settings = use_booking_settings();
    let submit_op = use_submit_op();
    let now = use_ticking_now();
    let selected_key = RwSignal::new(BookingTab::Pending.key().to_owned());
    let counts_text = Memo::new(move |_| sync.view.with(describe_counts));
    let chips = Memo::new(move |_| sync.view.with(build_tab_chips));
    let bookings = Memo::new(move |_| {
        let tab = selected_key.with(|key| BookingTab::from_key(key));
        sync.view.with(|view| list_tab_bookings(view, tab))
    });
    let fields = BookingFields::new();
    let is_form_open = RwSignal::new(false);
    let editing = RwSignal::new(None::<Booking>);
    let reason_target = RwSignal::new(None::<(BookingAction, Booking)>);
    let is_reason_open = RwSignal::new(false);
    let reason_question = Signal::derive(move || {
        reason_target.with(|target| {
            target
                .as_ref()
                .map(|(action, booking)| describe_reason_question(*action, booking))
                .unwrap_or_default()
        })
    });
    let can_handle = move || auth.can(perm::BANHANG_DATBAN_XULY);
    let open_new = move |_| {
        fields.show(&with_form(sync, settings, build_new_text));
        editing.set(None);
        is_form_open.set(true);
    };
    let run_action = Callback::new(move |(action, booking): (BookingAction, Booking)| {
        if action == BookingAction::Move {
            let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
            fields.show(&build_move_text(&booking, &clock));
            editing.set(Some(booking));
            is_form_open.set(true);
        } else if action.needs_reason() {
            reason_target.set(Some((action, booking)));
            is_reason_open.set(true);
        } else if let Some(op) = build_action_op(action, &booking, "", sync.now()) {
            submit_op(op);
        }
    });
    let confirm_reason = Callback::new(move |reason: String| {
        let Some((action, booking)) = reason_target.get_untracked() else {
            return;
        };
        if let Some(op) = build_action_op(action, &booking, &reason, sync.now()) {
            submit_op(op);
        }
    });
    let render_cards = move || {
        let items = bookings.get();
        if items.is_empty() {
            return view! { <p class="empty-state">{EMPTY_LIST_TEXT}</p> }.into_any();
        }
        let can_act = can_handle();
        items
            .into_iter()
            .map(|booking| {
                let buttons = can_act.then(|| {
                    list_actions(booking.status)
                        .iter()
                        .map(|action| {
                            let action = *action;
                            let target = booking.clone();
                            view! {
                                <button
                                    type="button"
                                    class=action.button_class()
                                    on:click=move |_| run_action.run((action, target.clone()))
                                >
                                    {action.label()}
                                </button>
                            }
                        })
                        .collect_view()
                });
                view! { <BookingCard booking now>{buttons}</BookingCard> }
            })
            .collect_view()
            .into_any()
    };
    view! {
        <section class="bookings-page">
            <header class="page-header">
                <h1>"Đặt bàn"</h1>
                <Show when=can_handle>
                    <button type="button" class="button button-primary" on:click=open_new>
                        "Thêm lượt"
                    </button>
                </Show>
            </header>
            <p class="booking-counts" role="status">
                {move || counts_text.get()}
            </p>
            <Chips options=chips selected=selected_key />
            <div class="booking-list">{render_cards}</div>
            <BookingFormSheet open=is_form_open editing fields />
            <ReasonDialog
                open=is_reason_open
                message=reason_question
                max_chars=MAX_REASON_CHARS
                on_confirm=confirm_reason
            />
        </section>
    }
}

#[component]
fn BookingFormSheet(
    open: RwSignal<bool>,
    editing: RwSignal<Option<Booking>>,
    fields: BookingFields,
) -> impl IntoView {
    let sync = use_sync();
    let settings = use_booking_settings();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let editor = EditorState::new(open);
    Effect::new(move |_| {
        if open.get() {
            editor.error_message.set(None);
        }
    });
    let is_new = move || editing.with(Option::is_none);
    let table_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .tables
                    .iter()
                    .filter(|table| table.active)
                    .map(|table| (&table.id, table.name.as_str())),
            )
        })
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let text = fields.read();
        let outcome = with_form(sync, settings, |form| match editing.get_untracked() {
            Some(booking) => read_move_op(&text, form, &booking),
            None => read_create_op(&text, form, Id::new_v7()),
        });
        match outcome {
            Ok(op) => {
                if submit_op(op) {
                    open.set(false);
                    toast.show(SAVED_TEXT.to_owned(), ToastKind::Success);
                }
            }
            Err(problem) => editor.reject(problem),
        }
    };
    view! {
        <Sheet open title="Lượt đặt bàn">
            <form novalidate on:submit=submit>
                <Show when=is_new>
                    <Field label="Tên khách*">
                        <input
                            type="text"
                            name="customer_name"
                            maxlength=MAX_NAME_CHARS
                            bind:value=fields.customer_name
                        />
                    </Field>
                    <div class="form-grid">
                        <Field label="Số điện thoại">
                            <input
                                type="tel"
                                name="phone"
                                maxlength=MAX_CUSTOMER_PHONE_CHARS
                                bind:value=fields.phone
                            />
                        </Field>
                        <Field label="Số người*">
                            <input
                                type="number"
                                name="party_size"
                                min="1"
                                step="1"
                                bind:value=fields.party_size
                            />
                        </Field>
                    </div>
                </Show>
                <Field label="Bàn">
                    <ChoiceSelect
                        selected=fields.table_key
                        name="table"
                        all_label="Chưa xếp bàn"
                        options=table_options
                    />
                </Field>
                <div class="form-grid">
                    <Field label="Bắt đầu*">
                        <input type="datetime-local" name="start" bind:value=fields.start />
                    </Field>
                    <Field label="Kết thúc (để trống = theo thời lượng mặc định)">
                        <input type="datetime-local" name="end" bind:value=fields.end />
                    </Field>
                </div>
                <Show when=is_new>
                    <Field label="Ghi chú">
                        <input
                            type="text"
                            name="note"
                            maxlength=MAX_NOTE_CHARS
                            bind:value=fields.note
                        />
                    </Field>
                </Show>
                <EditorFooter editor submit_label="Lưu lượt đặt" />
            </form>
        </Sheet>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;

    fn state_with(bookings: Vec<Booking>) -> SalesState {
        let mut state = SalesState::default();
        for booking in bookings {
            state.bookings.insert(booking.id.clone(), booking);
        }
        state
    }

    fn sample_bookings() -> SalesState {
        let later = |id: &str, status, hour| Booking {
            start_at: local_time(hour, 0),
            end_at: local_time(hour + 1, 0),
            ..testkit::booking(id, status)
        };
        state_with(vec![
            later("pending-late", BookingStatus::Pending, 21),
            later("pending-early", BookingStatus::Pending, 19),
            later("held-1", BookingStatus::Held, 20),
            Booking {
                updated_at: local_time(12, 0),
                ..later("cancelled-old", BookingStatus::Cancelled, 11)
            },
            Booking {
                updated_at: local_time(13, 0),
                ..later("arrived-new", BookingStatus::Arrived, 12)
            },
            later("rejected-1", BookingStatus::Rejected, 10),
        ])
    }

    fn ids_in(view: &SalesState, tab: BookingTab) -> Vec<String> {
        list_tab_bookings(view, tab)
            .into_iter()
            .map(|booking| booking.id.to_string())
            .collect()
    }

    fn form_of<'a>(settings: &'a BookingSettings, catalog: &'a Catalog) -> FormContext<'a> {
        FormContext {
            clock: catalog.clock(),
            settings,
            catalog,
            now: local_time(18, 0),
        }
    }

    fn filled_text() -> BookingText {
        BookingText {
            customer_name: String::from(" Anh Nam "),
            phone: String::from(" 0912345678 "),
            party_size: String::from("4"),
            table_key: String::from(ids::TABLE_1),
            start: String::from("2026-12-12T19:00"),
            end: String::new(),
            note: String::from(" gần cửa sổ "),
        }
    }

    fn create_problem(change: fn(&mut BookingText)) -> String {
        let (settings, catalog) = (BookingSettings::default(), sample_catalog());
        let mut text = filled_text();
        change(&mut text);
        read_create_op(&text, &form_of(&settings, &catalog), Id::from("book-1")).unwrap_err()
    }

    #[test]
    fn the_counts_line_and_chips_count_each_tab() {
        let view = sample_bookings();
        assert_eq!(
            (
                describe_counts(&view),
                build_tab_chips(&view)
                    .into_iter()
                    .map(|chip| (chip.key, chip.label, chip.count))
                    .collect::<Vec<_>>()
            ),
            (
                String::from("2 chờ duyệt • 1 đang giữ bàn • 3 lượt gần đây"),
                vec![
                    (String::from("pending"), String::from("Chờ duyệt"), Some(2)),
                    (String::from("held"), String::from("Đang giữ"), Some(1)),
                    (String::from("recent"), String::from("Gần đây"), Some(3)),
                ]
            )
        );
    }

    #[test]
    fn open_requests_list_by_start_time_and_recent_ones_by_latest_change() {
        let view = sample_bookings();
        assert_eq!(
            [BookingTab::Pending, BookingTab::Held, BookingTab::Recent]
                .map(|tab| ids_in(&view, tab)),
            [
                vec![String::from("pending-early"), String::from("pending-late")],
                vec![String::from("held-1")],
                vec![
                    String::from("rejected-1"),
                    String::from("arrived-new"),
                    String::from("cancelled-old")
                ],
            ]
        );
    }

    #[test]
    fn an_unknown_tab_key_falls_back_to_the_pending_tab() {
        assert_eq!(
            ["pending", "held", "recent", "other"].map(BookingTab::from_key),
            [
                BookingTab::Pending,
                BookingTab::Held,
                BookingTab::Recent,
                BookingTab::Pending
            ]
        );
    }

    #[test]
    fn each_open_status_offers_its_own_actions_and_a_closed_one_offers_none() {
        assert_eq!(
            [
                BookingStatus::Pending,
                BookingStatus::Held,
                BookingStatus::Rejected,
                BookingStatus::Arrived,
                BookingStatus::Cancelled
            ]
            .map(|status| list_actions(status)
                .iter()
                .map(|action| action.label())
                .collect::<Vec<_>>()),
            [
                vec!["Duyệt", "Từ chối", "Dời"],
                vec!["Khách tới", "Dời", "Hủy"],
                vec![],
                vec![],
                vec![]
            ]
        );
    }

    #[test]
    fn only_rejecting_and_cancelling_ask_for_a_reason() {
        assert_eq!(
            [
                BookingAction::Approve,
                BookingAction::Reject,
                BookingAction::Move,
                BookingAction::Arrive,
                BookingAction::Cancel
            ]
            .map(BookingAction::needs_reason),
            [false, true, false, false, true]
        );
    }

    #[test]
    fn an_action_becomes_the_op_that_carries_its_booking_and_reason() {
        let booking = testkit::booking("book-1", BookingStatus::Held);
        let at = local_time(18, 30);
        let id = || Id::from("book-1");
        assert_eq!(
            [
                BookingAction::Approve,
                BookingAction::Reject,
                BookingAction::Arrive,
                BookingAction::Cancel,
                BookingAction::Move
            ]
            .map(|action| build_action_op(action, &booking, "khách báo bận", at)),
            [
                Some(Op::BookingApprove(BookingApprove {
                    booking_id: id(),
                    table_id: Some(Id::from(ids::TABLE_1)),
                    at
                })),
                Some(Op::BookingReject(BookingReject {
                    booking_id: id(),
                    reason: String::from("khách báo bận"),
                    at
                })),
                Some(Op::BookingArrive(BookingArrive {
                    booking_id: id(),
                    session_id: None,
                    at
                })),
                Some(Op::BookingCancel(BookingCancel {
                    booking_id: id(),
                    reason: String::from("khách báo bận"),
                    at
                })),
                None
            ]
        );
    }

    #[test]
    fn the_reason_question_names_the_action_and_the_guest() {
        let booking = testkit::booking("book-1", BookingStatus::Pending);
        assert_eq!(
            [BookingAction::Reject, BookingAction::Cancel]
                .map(|action| describe_reason_question(action, &booking)),
            [
                "Từ chối lượt đặt của Khách Lan?",
                "Hủy lượt đặt của Khách Lan?"
            ]
        );
    }

    #[test]
    fn a_new_booking_starts_now_with_two_guests_and_no_table() {
        let (settings, catalog) = (BookingSettings::default(), sample_catalog());
        assert_eq!(
            build_new_text(&form_of(&settings, &catalog)),
            BookingText {
                customer_name: String::new(),
                phone: String::new(),
                party_size: String::from("2"),
                table_key: String::new(),
                start: String::from("2026-12-12T18:00"),
                end: String::new(),
                note: String::new(),
            }
        );
    }

    #[test]
    fn a_filled_form_becomes_a_held_booking_of_the_default_length() {
        let (settings, catalog) = (BookingSettings::default(), sample_catalog());
        assert_eq!(
            read_create_op(
                &filled_text(),
                &form_of(&settings, &catalog),
                Id::from("book-1")
            ),
            Ok(Op::BookingCreate(BookingCreate {
                booking_id: Id::from("book-1"),
                customer_name: String::from("Anh Nam"),
                phone: String::from("0912345678"),
                party_size: 4,
                table_type_id: Some(Id::from(ids::POOL_TYPE)),
                table_id: Some(Id::from(ids::TABLE_1)),
                start_at: local_time(19, 0),
                end_at: local_time(20, 0),
                hold_until: local_time(19, 15),
                note: String::from("gần cửa sổ"),
                held: true,
                at: local_time(18, 0),
            }))
        );
    }

    #[test]
    fn an_explicit_end_and_no_table_are_kept() {
        let (settings, catalog) = (BookingSettings::default(), sample_catalog());
        let text = BookingText {
            table_key: String::new(),
            end: String::from("2026-12-12T21:30"),
            ..filled_text()
        };
        let Ok(Op::BookingCreate(create)) =
            read_create_op(&text, &form_of(&settings, &catalog), Id::from("book-1"))
        else {
            panic!("expected a booking op");
        };
        assert_eq!(
            (create.table_id, create.table_type_id, create.end_at),
            (None, None, local_time(21, 30))
        );
    }

    #[test]
    fn a_bad_field_stops_the_save_with_its_own_message() {
        assert_eq!(
            [
                create_problem(|text| text.customer_name = String::from("  ")),
                create_problem(|text| text.party_size = String::from("0")),
                create_problem(|text| text.party_size = String::from("x")),
                create_problem(|text| text.table_key = String::from("table-gone")),
                create_problem(|text| text.start = String::new()),
                create_problem(|text| text.end = String::from("2026-12-12T19:00")),
                create_problem(|text| text.end = String::from("soon")),
                create_problem(|text| text.end = String::from("2026-12-30T19:00")),
                create_problem(|text| text.note = "a".repeat(201)),
            ],
            [
                "Vui lòng nhập tên khách",
                "Số người phải từ 1 trở lên",
                "Số người phải từ 1 trở lên",
                "Bàn không có trong danh sách",
                "Giờ bắt đầu không hợp lệ",
                "Giờ kết thúc phải sau giờ bắt đầu",
                "Giờ kết thúc không hợp lệ",
                "Mỗi lượt đặt tối đa 10080 phút",
                "Ghi chú tối đa 200 ký tự",
            ]
        );
    }

    #[test]
    fn a_start_beyond_the_days_ahead_limit_is_refused() {
        let (settings, catalog) = (BookingSettings::default(), sample_catalog());
        let form = form_of(&settings, &catalog);
        let beyond = form.clock.format_date_time_input(UtcMs(
            form.now.0 + i64::from(settings.max_days_ahead) * MS_PER_DAY + 60_000,
        ));
        let text = BookingText {
            start: beyond,
            ..filled_text()
        };
        assert_eq!(
            read_create_op(&text, &form, Id::from("book-1")),
            Err(String::from("Chỉ đặt trước tối đa 7 ngày"))
        );
    }

    #[test]
    fn moving_a_booking_sends_the_new_times_and_table_and_keeps_the_guest() {
        let (settings, catalog) = (BookingSettings::default(), sample_catalog());
        let booking = testkit::booking("book-1", BookingStatus::Held);
        let text = BookingText {
            table_key: String::from(ids::TABLE_2),
            start: String::from("2026-12-12T20:00"),
            end: String::from("2026-12-12T21:00"),
            ..build_move_text(&booking, &catalog.clock())
        };
        assert_eq!(
            read_move_op(&text, &form_of(&settings, &catalog), &booking),
            Ok(Op::BookingReschedule(BookingReschedule {
                booking_id: Id::from("book-1"),
                table_id: Some(Id::from(ids::TABLE_2)),
                start_at: local_time(20, 0),
                end_at: local_time(21, 0),
                hold_until: local_time(20, 15),
                at: local_time(18, 0),
            }))
        );
    }

    #[test]
    fn the_move_form_starts_from_the_booking_as_it_is() {
        let booking = testkit::booking("book-1", BookingStatus::Held);
        assert_eq!(
            build_move_text(&booking, &sample_catalog().clock()),
            BookingText {
                customer_name: String::from("Khách Lan"),
                phone: String::from("0912345678"),
                party_size: String::from("4"),
                table_key: String::from(ids::TABLE_1),
                start: String::from("2026-12-12T19:00"),
                end: String::from("2026-12-12T20:00"),
                note: String::new(),
            }
        );
    }

    #[test]
    fn a_booking_with_a_table_cannot_be_moved_to_no_table() {
        let (settings, catalog) = (BookingSettings::default(), sample_catalog());
        let booking = testkit::booking("book-1", BookingStatus::Held);
        let text = BookingText {
            table_key: String::new(),
            ..build_move_text(&booking, &catalog.clock())
        };
        assert_eq!(
            read_move_op(&text, &form_of(&settings, &catalog), &booking),
            Err(String::from("Chọn bàn khác để dời, không bỏ xếp bàn được"))
        );
    }
}
