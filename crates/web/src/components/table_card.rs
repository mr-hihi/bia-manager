use bia_core::bill::{BillDraft, compute_bill};
use bia_core::catalog::{Catalog, Table};
use bia_core::ids::{Id, UtcMs};
use bia_core::money::Vnd;
use bia_core::state::{Session, SessionStatus};
use leptos::prelude::*;

use crate::components::icons::{Icon, IconKind};
use crate::components::table_power::{PowerAction, TablePower, build_card_power};
use crate::components::table_sessions::list_table_sessions;
use crate::sync::use_sync;
use crate::ui::Money;

const MINUTES_PER_HOUR: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableState {
    Free,
    Running,
    Paused,
    AwaitingPayment,
}

impl TableState {
    pub const FILTER_ORDER: [TableState; 4] = [
        TableState::Running,
        TableState::Paused,
        TableState::AwaitingPayment,
        TableState::Free,
    ];

    pub fn of_sessions(sessions: &[Session]) -> TableState {
        let has_status = |status| sessions.iter().any(|session| session.status == status);
        if has_status(SessionStatus::Running) {
            TableState::Running
        } else if has_status(SessionStatus::Paused) {
            TableState::Paused
        } else if has_status(SessionStatus::AwaitingPayment) {
            TableState::AwaitingPayment
        } else {
            TableState::Free
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TableState::Free => "Trống",
            TableState::Running => "Đang chơi",
            TableState::Paused => "Tạm dừng",
            TableState::AwaitingPayment => "Chờ thanh toán",
        }
    }

    pub fn class_name(self) -> &'static str {
        match self {
            TableState::Free => "st-free",
            TableState::Running => "st-running",
            TableState::Paused => "st-paused",
            TableState::AwaitingPayment => "st-awaiting",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSummary {
    pub state: TableState,
    pub played_minutes: u32,
    pub time_amount: Vnd,
    pub product_amount: Vnd,
    pub total_amount: Vnd,
    pub has_items: bool,
}

pub fn summarize_table(sessions: &[Session], catalog: &Catalog, now: UtcMs) -> TableSummary {
    let drafts: Vec<BillDraft> = sessions
        .iter()
        .map(|session| compute_bill(&session.bill_input(catalog, now)))
        .collect();
    TableSummary {
        state: TableState::of_sessions(sessions),
        played_minutes: drafts.iter().map(count_played_minutes).max().unwrap_or(0),
        time_amount: drafts.iter().map(|draft| draft.total_game).sum(),
        product_amount: drafts.iter().map(|draft| draft.total_product).sum(),
        total_amount: drafts.iter().map(|draft| draft.total).sum(),
        has_items: drafts.iter().any(|draft| !draft.item_lines.is_empty()),
    }
}

pub fn count_played_minutes(draft: &BillDraft) -> u32 {
    draft.play_lines.iter().map(|line| line.minutes).sum()
}

pub fn format_played_minutes(minutes: u32) -> String {
    format!(
        "{:02}:{:02}",
        minutes / MINUTES_PER_HOUR,
        minutes % MINUTES_PER_HOUR
    )
}

fn describe_session_count(session_count: usize) -> Option<String> {
    (session_count > 1).then(|| format!("⚠ {session_count} phiên"))
}

#[component]
pub fn TableCard(
    table: Table,
    now: ReadSignal<UtcMs>,
    picked_count: Signal<i32>,
    is_selected: Signal<bool>,
    power: TablePower,
    on_open: Callback<Id>,
) -> impl IntoView {
    let sync = use_sync();
    let table_id = StoredValue::new(table.id);
    let open_label = format!("Chọn món cho {}", table.name);
    let sessions = Memo::new(move |_| {
        table_id.with_value(|table_id| sync.view.with(|view| list_table_sessions(view, table_id)))
    });
    let summary = Memo::new(move |_| {
        let now = now.get();
        sessions.with(|sessions| {
            sync.catalog
                .with(|catalog| summarize_table(sessions, catalog, now))
        })
    });
    let state = Memo::new(move |_| summary.with(|summary| summary.state));
    let is_free = move || state.get() == TableState::Free;
    let card_power = Memo::new(move |_| {
        table_id
            .with_value(|table_id| sessions.with(|sessions| build_card_power(table_id, sessions)))
    });
    let open_panel = move |_| on_open.run(table_id.get_value());
    view! {
        <article
            class=move || format!("table-card {}", state.get().class_name())
            class:is-selected=is_selected
        >
            <div class="table-card-head">
                <button
                    type="button"
                    class="table-card-open"
                    aria-label=open_label
                    on:click=open_panel
                >
                    {table.name}
                </button>
                <span class="table-card-state">{move || state.get().label()}</span>
            </div>
            <div class="table-card-tags">
                <Show when=move || summary.with(|summary| summary.has_items)>
                    <span class="table-card-items">"Có đồ"</span>
                </Show>
                {move || {
                    sessions
                        .with(|sessions| describe_session_count(sessions.len()))
                        .map(|text| {
                            view! {
                                <span
                                    class="table-card-sessions"
                                    title="Bàn có nhiều phiên cùng lúc, kiểm tra trước khi thanh toán"
                                >
                                    {text}
                                </span>
                            }
                        })
                }}
            </div>
            <span class="table-card-time">
                {move || format_played_minutes(summary.with(|summary| summary.played_minutes))}
            </span>
            <Show when=move || !is_free()>
                <div class="table-card-amounts">
                    <CardAmount label="Tiền giờ" value=move || {
                        summary.with(|summary| summary.time_amount)
                    } />
                    <CardAmount label="Tiền đồ" value=move || {
                        summary.with(|summary| summary.product_amount)
                    } />
                    <CardAmount label="Tạm tính" value=move || {
                        summary.with(|summary| summary.total_amount)
                    } />
                </div>
            </Show>
            <div class="table-card-buttons">
                <PowerButton
                    label="Bật"
                    class="power-on"
                    icon=IconKind::PowerOn
                    action=move || card_power.with(|card_power| card_power.on.clone())
                    power
                />
                <PowerButton
                    label="Tạm dừng"
                    class="power-pause"
                    icon=IconKind::Pause
                    action=move || card_power.with(|card_power| card_power.pause.clone())
                    power
                />
                <PowerButton
                    label="Tắt"
                    class="power-off"
                    icon=IconKind::PowerOff
                    action=move || card_power.with(|card_power| card_power.off.clone())
                    power
                />
                <button
                    type="button"
                    class="table-card-button open-order"
                    aria-label="Giỏ hàng"
                    title="Giỏ hàng"
                    on:click=open_panel
                >
                    <Icon kind=IconKind::Cart />
                </button>
            </div>
            <PickedBadge count=picked_count />
        </article>
    }
}

#[component]
pub fn PickedBadge(count: Signal<i32>) -> impl IntoView {
    view! {
        <Show when=move || { count.get() > 0 }>
            <span class="picked-badge" title="Món đã chọn, chưa thêm vào bàn">
                {move || count.get()}
            </span>
        </Show>
    }
}

#[component]
fn CardAmount(
    label: &'static str,
    value: impl Fn() -> Vnd + Send + Sync + 'static,
) -> impl IntoView {
    view! {
        <span class="table-card-amount">
            <span class="table-card-amount-label">{label}</span>
            <Money value=Signal::derive(value) />
        </span>
    }
}

#[component]
fn PowerButton(
    label: &'static str,
    class: &'static str,
    icon: IconKind,
    action: impl Fn() -> Option<PowerAction> + Send + Sync + 'static,
    power: TablePower,
) -> impl IntoView {
    let action = Signal::derive(action);
    view! {
        <button
            type="button"
            class=format!("table-card-button {class}")
            aria-label=label
            title=label
            disabled=move || action.with(Option::is_none)
            on:click=move |_| {
                if let Some(action) = action.get_untracked() {
                    power.run.run(action);
                }
            }
        >
            <Icon kind=icon />
        </button>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::state::SalesState;
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;

    const SESSION: &str = "sess-a";

    fn sessions_of(state: &SalesState, table: &str) -> Vec<Session> {
        state
            .open_sessions_of(&Id::from(table))
            .into_iter()
            .cloned()
            .collect()
    }

    fn opened_with_two_waters() -> SalesState {
        let catalog = sample_catalog();
        state_after(vec![
            testkit::open_table(&catalog, SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::add_items(&catalog, SESSION, &[(ids::WATER, 2)], local_time(14, 5)),
        ])
    }

    fn stopped_at_three() -> SalesState {
        let catalog = sample_catalog();
        state_after(vec![
            testkit::open_table(&catalog, SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::stop_table(SESSION, 1, local_time(15, 0)),
        ])
    }

    fn running_and_awaiting_sessions() -> Vec<Session> {
        let mut sessions = sessions_of(&opened_with_two_waters(), ids::TABLE_1);
        sessions.extend(sessions_of(&stopped_at_three(), ids::TABLE_1));
        sessions
    }

    fn summary_at(state: &SalesState, now: UtcMs) -> TableSummary {
        summarize_table(&sessions_of(state, ids::TABLE_1), &sample_catalog(), now)
    }

    #[test]
    fn a_table_without_open_sessions_is_free() {
        assert_eq!(TableState::of_sessions(&[]), TableState::Free);
    }

    #[test]
    fn a_table_takes_the_state_of_its_most_active_session() {
        assert_eq!(
            [
                TableState::of_sessions(&sessions_of(&opened_with_two_waters(), ids::TABLE_1)),
                TableState::of_sessions(&sessions_of(&stopped_at_three(), ids::TABLE_1)),
                TableState::of_sessions(&running_and_awaiting_sessions()),
            ],
            [
                TableState::Running,
                TableState::AwaitingPayment,
                TableState::Running
            ]
        );
    }

    #[test]
    fn a_running_table_counts_started_minutes_and_rounded_money_until_now() {
        let now = UtcMs(local_time(15, 4).0 + 30_000);
        assert_eq!(
            summary_at(&opened_with_two_waters(), now),
            TableSummary {
                state: TableState::Running,
                played_minutes: 65,
                time_amount: 60_000,
                product_amount: 20_000,
                total_amount: 80_000,
                has_items: true,
            }
        );
    }

    #[test]
    fn a_stopped_table_keeps_its_time_and_money_after_the_stop() {
        assert_eq!(
            summary_at(&stopped_at_three(), local_time(18, 0)),
            TableSummary {
                state: TableState::AwaitingPayment,
                played_minutes: 60,
                time_amount: 56_000,
                product_amount: 0,
                total_amount: 56_000,
                has_items: false,
            }
        );
    }

    #[test]
    fn a_free_table_has_no_time_and_no_money() {
        assert_eq!(
            summarize_table(&[], &sample_catalog(), local_time(15, 0)),
            TableSummary {
                state: TableState::Free,
                played_minutes: 0,
                time_amount: 0,
                product_amount: 0,
                total_amount: 0,
                has_items: false,
            }
        );
    }

    #[test]
    fn a_card_warns_with_the_session_count_only_when_a_table_has_several_sessions() {
        assert_eq!(
            [0, 1, 2].map(describe_session_count),
            [None, None, Some(String::from("⚠ 2 phiên"))]
        );
    }

    #[test]
    fn played_minutes_read_as_hours_and_minutes() {
        assert_eq!(
            [0, 65, 600].map(format_played_minutes),
            ["00:00", "01:05", "10:00"]
        );
    }
}
