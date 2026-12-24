use std::cell::RefCell;
use std::time::Duration;

use bia_core::ids::Id;
use bia_core::money::{MONEY_UNIT, Vnd, format_vnd};
use leptos::ev;
use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;
use web_sys::{Element, KeyboardEvent};

use crate::api::use_auth;

const ESCAPE_KEY: &str = "Escape";
const ENTER_KEY: &str = "Enter";
const MULTI_LINE_TAG: &str = "TEXTAREA";
const TOAST_DURATION_MS: u64 = 4_000;
pub const ALL_CHIP_KEY: &str = "";
const ALL_CHIP_LABEL: &str = "Tất cả";
// Browsers offer to save and refill a password field marked `off` or `current-password`.
pub const NEVER_SAVED: &str = "one-time-code";

#[derive(Debug, Default)]
struct DialogStack {
    next_id: u32,
    open_ids: Vec<u32>,
}

impl DialogStack {
    fn register(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn mark_open(&mut self, id: u32) {
        self.mark_closed(id);
        self.open_ids.push(id);
    }

    fn mark_closed(&mut self, id: u32) {
        self.open_ids.retain(|open_id| *open_id != id);
    }

    fn is_top(&self, id: u32) -> bool {
        self.open_ids.last() == Some(&id)
    }
}

thread_local! {
    static DIALOGS: RefCell<DialogStack> = RefCell::new(DialogStack::default());
}

pub fn close_on_escape(open: RwSignal<bool>) {
    let id = DIALOGS.with_borrow_mut(DialogStack::register);
    Effect::new(move |_| {
        let is_open = open.get();
        DIALOGS.with_borrow_mut(|dialogs| {
            if is_open {
                dialogs.mark_open(id);
            } else {
                dialogs.mark_closed(id);
            }
        });
    });
    let listener = window_event_listener(ev::keydown, move |event| {
        let is_top = DIALOGS.with_borrow(|dialogs| dialogs.is_top(id));
        if event.key() == ESCAPE_KEY && open.get_untracked() && is_top {
            event.stop_immediate_propagation();
            open.set(false);
        }
    });
    on_cleanup(move || {
        listener.remove();
        DIALOGS.with_borrow_mut(|dialogs| dialogs.mark_closed(id));
    });
}

fn is_enter_blocked(key: &str, target_tag: &str) -> bool {
    key == ENTER_KEY && target_tag != MULTI_LINE_TAG
}

fn read_target_tag(event: &KeyboardEvent) -> String {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .map(|element| element.tag_name())
        .unwrap_or_default()
}

pub fn block_enter_key() {
    let listener = window_event_listener(ev::keydown, |event| {
        if !event.is_composing() && is_enter_blocked(&event.key(), &read_target_tag(&event)) {
            event.prevent_default();
        }
    });
    on_cleanup(move || listener.remove());
}

#[component]
pub fn Sheet(
    open: RwSignal<bool>,
    #[prop(into)] title: Signal<String>,
    children: Children,
) -> impl IntoView {
    close_on_escape(open);
    view! {
        <div class="sheet-layer" hidden=move || !open.get()>
            <section class="sheet" role="dialog" aria-modal="true" aria-label=move || title.get()>
                <header class="sheet-header">
                    <h2 class="sheet-title">{move || title.get()}</h2>
                    <button
                        type="button"
                        class="icon-button"
                        aria-label="Đóng"
                        on:click=move |_| open.set(false)
                    >
                        "×"
                    </button>
                </header>
                <div class="sheet-body">{children()}</div>
            </section>
        </div>
    }
}

#[component]
pub fn ConfirmDialog(
    open: RwSignal<bool>,
    #[prop(into)] message: Signal<String>,
    on_confirm: Callback<()>,
) -> impl IntoView {
    close_on_escape(open);
    let confirm = move |_| {
        open.set(false);
        on_confirm.run(());
    };
    view! {
        <div class="dialog-layer" hidden=move || !open.get()>
            <div class="dialog" role="alertdialog" aria-modal="true">
                <p class="dialog-message">{move || message.get()}</p>
                <div class="dialog-actions">
                    <button type="button" class="button" on:click=move |_| open.set(false)>
                        "Hủy"
                    </button>
                    <button type="button" class="button button-primary" on:click=confirm>
                        "Xác nhận"
                    </button>
                </div>
            </div>
        </div>
    }
}

#[component]
pub fn ReasonDialog(
    open: RwSignal<bool>,
    #[prop(into)] message: Signal<String>,
    max_chars: usize,
    on_confirm: Callback<String>,
) -> impl IntoView {
    close_on_escape(open);
    let reason = RwSignal::new(String::new());
    let is_reason_missing = RwSignal::new(false);
    Effect::new(move |_| {
        if !open.get() {
            reason.set(String::new());
            is_reason_missing.set(false);
        }
    });
    let confirm = move |_| {
        let text = reason.get_untracked().trim().to_owned();
        if text.is_empty() {
            is_reason_missing.set(true);
            return;
        }
        open.set(false);
        on_confirm.run(text);
    };
    view! {
        <div class="dialog-layer" hidden=move || !open.get()>
            <div class="dialog" role="alertdialog" aria-modal="true">
                <p class="dialog-message">{move || message.get()}</p>
                <Field label="Lý do*">
                    <input type="text" name="reason" maxlength=max_chars bind:value=reason />
                </Field>
                <Show when=move || is_reason_missing.get()>
                    <p class="form-error" role="alert">
                        "Vui lòng nhập lý do"
                    </p>
                </Show>
                <div class="dialog-actions">
                    <button type="button" class="button" on:click=move |_| open.set(false)>
                        "Quay lại"
                    </button>
                    <button type="button" class="button button-primary" on:click=confirm>
                        "Xác nhận"
                    </button>
                </div>
            </div>
        </div>
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChipOption {
    pub key: String,
    pub label: String,
    pub count: Option<usize>,
}

pub fn is_chip_covering(selected_key: &str, item_key: &str) -> bool {
    selected_key == ALL_CHIP_KEY || selected_key == item_key
}

pub fn build_count_chips<'a, T>(
    items: &[T],
    groups: impl IntoIterator<Item = (&'a Id, &'a str)>,
    group_of: impl Fn(&T) -> &Id,
) -> Vec<ChipOption> {
    let all = ChipOption {
        key: ALL_CHIP_KEY.to_owned(),
        label: String::from(ALL_CHIP_LABEL),
        count: Some(items.len()),
    };
    let by_group = groups.into_iter().filter_map(|(group_id, label)| {
        let count = items
            .iter()
            .filter(|item| group_of(item) == group_id)
            .count();
        (count > 0).then(|| ChipOption {
            key: group_id.to_string(),
            label: label.to_owned(),
            count: Some(count),
        })
    });
    std::iter::once(all).chain(by_group).collect()
}

pub fn build_choice_options<'a>(
    choices: impl IntoIterator<Item = (&'a Id, &'a str)>,
) -> Vec<ChipOption> {
    choices
        .into_iter()
        .map(|(id, label)| ChipOption {
            key: id.to_string(),
            label: label.to_owned(),
            count: None,
        })
        .collect()
}

pub fn pick_chosen_id(key: &str) -> Option<Id> {
    (key != ALL_CHIP_KEY).then(|| Id::from(key))
}

#[component]
pub fn Chips(
    #[prop(into)] options: Signal<Vec<ChipOption>>,
    selected: RwSignal<String>,
) -> impl IntoView {
    view! {
        <div class="chips" role="group">
            {move || {
                options
                    .get()
                    .into_iter()
                    .map(|option| view! { <Chip option selected /> })
                    .collect_view()
            }}
        </div>
    }
}

#[component]
fn Chip(option: ChipOption, selected: RwSignal<String>) -> impl IntoView {
    let key = StoredValue::new(option.key);
    let is_selected = move || key.with_value(|key| selected.with(|current| current == key));
    view! {
        <button
            type="button"
            class="chip"
            class:is-selected=is_selected
            aria-pressed=move || is_selected().to_string()
            on:click=move |_| selected.set(key.get_value())
        >
            {option.label}
            {option.count.map(|count| view! { <span class="chip-count">{count}</span> })}
        </button>
    }
}

#[component]
pub fn Money(#[prop(into)] value: Signal<Vnd>) -> impl IntoView {
    view! {
        <span class="money">
            {move || format_vnd(value.get())}
            <span class="money-unit">{MONEY_UNIT}</span>
        </span>
    }
}

#[component]
pub fn DataTable(headers: Vec<&'static str>, children: Children) -> impl IntoView {
    view! {
        <div class="table-scroll">
            <table class="data-table">
                <thead>
                    <tr>
                        {headers
                            .into_iter()
                            .map(|header| view! { <th scope="col">{header}</th> })
                            .collect_view()}
                    </tr>
                </thead>
                <tbody>{children()}</tbody>
            </table>
        </div>
    }
}

pub fn render_table(
    headers: &[&'static str],
    rows: Vec<Vec<String>>,
    empty_text: &'static str,
) -> AnyView {
    if rows.is_empty() {
        return view! { <p class="empty-state">{empty_text}</p> }.into_any();
    }
    let body = rows
        .into_iter()
        .map(|cells| {
            let cells = cells
                .into_iter()
                .map(|cell| view! { <td>{cell}</td> })
                .collect_view();
            view! { <tr>{cells}</tr> }
        })
        .collect_view();
    view! { <DataTable headers=headers.to_vec()>{body}</DataTable> }.into_any()
}

#[component]
pub fn Field(label: &'static str, children: Children) -> impl IntoView {
    view! {
        <label class="field">
            <span class="field-label">{label}</span>
            {children()}
        </label>
    }
}

#[component]
pub fn ChangeInput(
    value: RwSignal<String>,
    name: &'static str,
    #[prop(default = "text")] kind: &'static str,
) -> impl IntoView {
    view! {
        <input
            type=kind
            name=name
            prop:value=move || value.get()
            on:change=move |event| value.set(event_target_value(&event))
        />
    }
}

fn pick_password_type(is_shown: bool) -> &'static str {
    if is_shown { "text" } else { "password" }
}

#[component]
pub fn PasswordInput(
    value: RwSignal<String>,
    name: &'static str,
    #[prop(into, default = Signal::stored(false))] is_shown: Signal<bool>,
) -> impl IntoView {
    view! {
        <input
            type=move || pick_password_type(is_shown.get())
            name=name
            autocomplete=NEVER_SAVED
            autocapitalize="none"
            spellcheck="false"
            bind:value=value
        />
    }
}

#[component]
pub fn ChoiceSelect(
    selected: RwSignal<String>,
    name: &'static str,
    all_label: &'static str,
    #[prop(into)] options: Signal<Vec<ChipOption>>,
) -> impl IntoView {
    view! {
        <select name=name on:change=move |event| selected.set(event_target_value(&event))>
            <option value=ALL_CHIP_KEY selected=move || selected.with(String::is_empty)>
                {all_label}
            </option>
            {move || {
                options
                    .get()
                    .into_iter()
                    .map(|option| {
                        let key = option.key.clone();
                        let is_selected = {
                            let key = key.clone();
                            move || selected.with(|current| *current == key)
                        };
                        view! {
                            <option value=key selected=is_selected>
                                {option.label}
                            </option>
                        }
                    })
                    .collect_view()
            }}
        </select>
    }
}

#[component]
pub fn RequirePerm(code: &'static str, children: ChildrenFn) -> impl IntoView {
    let auth = use_auth();
    let is_allowed = Memo::new(move |_| auth.can(code));
    move || {
        if is_allowed.get() {
            children().into_any()
        } else {
            view! {
                <section class="empty-state">
                    <h1>"Bạn không có quyền xem trang này"</h1>
                </section>
            }
            .into_any()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

impl ToastKind {
    fn class_name(self) -> &'static str {
        match self {
            ToastKind::Info => "toast toast-info",
            ToastKind::Success => "toast toast-success",
            ToastKind::Error => "toast toast-error",
        }
    }

    fn aria_role(self) -> &'static str {
        match self {
            ToastKind::Error => "alert",
            ToastKind::Info | ToastKind::Success => "status",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ToastMessage {
    id: u64,
    text: String,
    kind: ToastKind,
}

#[derive(Clone, Copy)]
pub struct Toast {
    messages: RwSignal<Vec<ToastMessage>>,
    next_id: StoredValue<u64>,
}

impl Toast {
    pub fn show(&self, msg: String, kind: ToastKind) {
        let id = self.next_id.get_value();
        self.next_id.set_value(id.wrapping_add(1));
        self.messages.update(|messages| {
            messages.push(ToastMessage {
                id,
                text: msg,
                kind,
            })
        });
        let messages = self.messages;
        set_timeout(
            move || {
                messages.try_update(|messages| messages.retain(|message| message.id != id));
            },
            Duration::from_millis(TOAST_DURATION_MS),
        );
    }
}

pub fn provide_toast() {
    provide_context(Toast {
        messages: RwSignal::new(Vec::new()),
        next_id: StoredValue::new(0),
    });
}

pub fn use_toast() -> Toast {
    expect_context::<Toast>()
}

#[component]
pub fn ToastHost() -> impl IntoView {
    let toast = use_toast();
    view! {
        <div class="toasts">
            <For each=move || toast.messages.get() key=|message| message.id let(message)>
                <div class=message.kind.class_name() role=message.kind.aria_role()>
                    {message.text}
                </div>
            </For>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Item {
        group_id: Id,
    }

    fn items_in(group_ids: &[&str]) -> Vec<Item> {
        group_ids
            .iter()
            .map(|group_id| Item {
                group_id: Id::from(*group_id),
            })
            .collect()
    }

    fn chips_over(items: &[Item]) -> Vec<(String, String, Option<usize>)> {
        let groups = [
            (Id::from("g-1"), "Nhóm 1"),
            (Id::from("g-2"), "Nhóm 2"),
            (Id::from("g-3"), "Nhóm 3"),
        ];
        build_count_chips(
            items,
            groups.iter().map(|(group_id, label)| (group_id, *label)),
            |item| &item.group_id,
        )
        .into_iter()
        .map(|chip| (chip.key, chip.label, chip.count))
        .collect()
    }

    fn stack_with_open_dialogs(open_order: &[usize]) -> (DialogStack, [u32; 3]) {
        let mut stack = DialogStack::default();
        let ids = [(); 3].map(|()| stack.register());
        for index in open_order {
            stack.mark_open(ids[*index]);
        }
        (stack, ids)
    }

    #[test]
    fn only_the_dialog_opened_last_is_on_top() {
        let (stack, ids) = stack_with_open_dialogs(&[0, 2]);
        assert_eq!(ids.map(|id| stack.is_top(id)), [false, false, true]);
    }

    #[test]
    fn closing_the_top_dialog_hands_the_top_to_the_one_below() {
        let (mut stack, ids) = stack_with_open_dialogs(&[0, 1]);
        stack.mark_closed(ids[1]);
        assert_eq!(ids.map(|id| stack.is_top(id)), [true, false, false]);
    }

    #[test]
    fn opening_a_dialog_again_puts_it_back_on_top() {
        let (mut stack, ids) = stack_with_open_dialogs(&[0, 1]);
        stack.mark_open(ids[0]);
        assert_eq!(ids.map(|id| stack.is_top(id)), [true, false, false]);
    }

    #[test]
    fn closing_a_dialog_that_is_not_open_changes_nothing() {
        let (mut stack, ids) = stack_with_open_dialogs(&[1]);
        stack.mark_closed(ids[0]);
        assert_eq!(ids.map(|id| stack.is_top(id)), [false, true, false]);
    }

    #[test]
    fn with_no_dialog_open_none_is_on_top() {
        let (stack, ids) = stack_with_open_dialogs(&[]);
        assert_eq!(ids.map(|id| stack.is_top(id)), [false; 3]);
    }

    #[test]
    fn enter_is_blocked_everywhere_but_in_a_multi_line_field() {
        assert_eq!(
            ["INPUT", "BUTTON", "A", "SELECT", "BODY", "TEXTAREA"]
                .map(|target_tag| is_enter_blocked("Enter", target_tag)),
            [true, true, true, true, true, false]
        );
    }

    #[test]
    fn every_other_key_keeps_working() {
        assert_eq!(
            ["Escape", " ", "Tab", "a"].map(|key| is_enter_blocked(key, "BUTTON")),
            [false; 4]
        );
    }

    #[test]
    fn count_chips_start_with_all_and_count_each_group_in_order() {
        assert_eq!(
            chips_over(&items_in(&["g-2", "g-1", "g-2"])),
            vec![
                (String::new(), String::from("Tất cả"), Some(3)),
                (String::from("g-1"), String::from("Nhóm 1"), Some(1)),
                (String::from("g-2"), String::from("Nhóm 2"), Some(2)),
            ]
        );
    }

    #[test]
    fn a_group_without_items_gets_no_chip() {
        assert_eq!(
            chips_over(&[]),
            vec![(String::new(), String::from("Tất cả"), Some(0))]
        );
    }

    #[test]
    fn choice_options_keep_the_order_and_carry_no_count() {
        let first = Id::from("s-1");
        let second = Id::from("s-2");
        assert_eq!(
            build_choice_options([(&first, "Thu ngân 1"), (&second, "Chủ quán")]),
            vec![
                ChipOption {
                    key: String::from("s-1"),
                    label: String::from("Thu ngân 1"),
                    count: None
                },
                ChipOption {
                    key: String::from("s-2"),
                    label: String::from("Chủ quán"),
                    count: None
                },
            ]
        );
    }

    #[test]
    fn the_empty_choice_means_no_id_and_any_other_key_is_that_id() {
        assert_eq!(
            [ALL_CHIP_KEY, "s-1"].map(pick_chosen_id),
            [None, Some(Id::from("s-1"))]
        );
    }

    #[test]
    fn the_all_chip_covers_every_item_and_a_group_chip_only_its_own() {
        assert_eq!(
            [ALL_CHIP_KEY, "g-1", "g-2"].map(|selected_key| is_chip_covering(selected_key, "g-1")),
            [true, true, false]
        );
    }

    #[test]
    fn a_password_field_shows_its_text_only_when_asked() {
        assert_eq!([false, true].map(pick_password_type), ["password", "text"]);
    }

    fn collect_sources(dir: &std::path::Path, sources: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("source directory is readable") {
            let path = entry.expect("directory entry is readable").path();
            if path.is_dir() {
                collect_sources(&path, sources);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = std::fs::read_to_string(&path).expect("source file is readable");
                sources.push((path.display().to_string(), text));
            }
        }
    }

    fn read_app_sources() -> Vec<(String, String)> {
        let mut sources = Vec::new();
        collect_sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut sources,
        );
        sources
    }

    #[test]
    fn no_page_declares_a_field_the_browser_would_keep_as_a_login() {
        let markers = [
            ["type=", "\"password\""],
            ["autocomplete=", "\"username\""],
            ["autocomplete=", "\"current-password\""],
            ["autocomplete=", "\"new-password\""],
        ]
        .map(|parts| parts.concat());
        let saved_fields: Vec<(String, &str)> = read_app_sources()
            .into_iter()
            .flat_map(|(path, text)| {
                markers
                    .iter()
                    .filter(move |marker| text.contains(marker.as_str()))
                    .map(move |marker| (path.clone(), marker.as_str()))
            })
            .collect();
        assert_eq!(saved_fields, Vec::<(String, &str)>::new());
    }

    #[test]
    fn every_form_turns_off_the_browser_validation_so_the_app_words_its_own_problems() {
        let form_tag_start = ["<", "form"].concat();
        let forms_without_novalidate: Vec<String> = read_app_sources()
            .iter()
            .flat_map(|(path, text)| {
                text.match_indices(&form_tag_start)
                    .filter_map(|(start, _)| {
                        let tag = &text[start..];
                        let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
                        (!tag.contains("novalidate")).then(|| path.clone())
                    })
            })
            .collect();
        assert_eq!(forms_without_novalidate, Vec::<String>::new());
    }
}
