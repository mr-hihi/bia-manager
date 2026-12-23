use bia_core::bill::compute_bill;
use bia_core::catalog::Table;
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::print::PrintRequest;
use leptos::prelude::*;
use leptos_router::hooks::use_params_map;

use crate::api::use_auth;
use crate::app::routes;
use crate::components::add_items::AddItemsSheet;
use crate::components::payment_panel::PaymentPanel;
use crate::components::session_lines::SessionLines;
use crate::components::table_card::{TableState, count_played_minutes, format_played_minutes};
use crate::components::table_power::{TablePowerDialog, list_power_actions, use_table_power};
use crate::components::table_sessions::{
    build_session_chips, list_table_sessions, pick_selected_session,
};
use crate::components::transfer_dialog::TransferDialog;
use crate::print_station::use_submit_print;
use crate::sync::{use_sync, use_ticking_now};
use crate::ui::{ALL_CHIP_KEY, Chips, RequirePerm};

#[component]
pub fn TableDetailPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::BANHANG_XEM>
            <TableDetail />
        </RequirePerm>
    }
}

#[component]
fn TableDetail() -> impl IntoView {
    let sync = use_sync();
    let params = use_params_map();
    let table_id = Memo::new(move |_| {
        Id::from(params.with(|params| params.get(routes::TABLE_ID_PARAM).unwrap_or_default()))
    });
    let table = Memo::new(move |_| {
        table_id.with(|table_id| {
            sync.catalog
                .with(|catalog| catalog.table(table_id).cloned())
        })
    });
    move || match table.get() {
        Some(table) => view! { <TableDesk table /> }.into_any(),
        None => view! {
            <section class="empty-state">
                <h1>"Không tìm thấy bàn"</h1>
                <a class="back-link" href=routes::SALES>
                    "Về danh sách bàn"
                </a>
            </section>
        }
        .into_any(),
    }
}

#[component]
fn TableDesk(table: Table) -> impl IntoView {
    let sync = use_sync();
    let auth = use_auth();
    let submit_print = use_submit_print();
    let now = use_ticking_now();
    let table_id = StoredValue::new(table.id.clone());
    let sessions = Memo::new(move |_| {
        table_id.with_value(|table_id| sync.view.with(|view| list_table_sessions(view, table_id)))
    });
    let selected_session_key = RwSignal::new(ALL_CHIP_KEY.to_owned());
    let session = Memo::new(move |_| {
        sessions
            .with(|sessions| selected_session_key.with(|key| pick_selected_session(sessions, key)))
    });
    let session_chips = Memo::new(move |_| {
        sessions.with(|sessions| {
            sync.catalog
                .with(|catalog| build_session_chips(sessions, &catalog.clock()))
        })
    });
    Effect::new(move |_| {
        let shown_key = session.with(|session| {
            session
                .as_ref()
                .map_or_else(|| ALL_CHIP_KEY.to_owned(), |session| session.id.to_string())
        });
        if selected_session_key.with_untracked(|key| key != &shown_key) {
            selected_session_key.set(shown_key);
        }
    });
    let draft = Memo::new(move |_| {
        let now = now.get();
        session.with(|session| {
            session
                .as_ref()
                .map(|session| {
                    sync.catalog
                        .with(|catalog| compute_bill(&session.bill_input(catalog, now)))
                })
                .unwrap_or_default()
        })
    });
    let session_id = Memo::new(move |_| {
        session.with(|session| session.as_ref().map(|session| session.id.clone()))
    });
    let is_add_items_open = RwSignal::new(false);
    let is_transfer_open = RwSignal::new(false);
    let state = move || session.with(|session| TableState::of_sessions(session.as_slice()));
    let power_actions = Memo::new(move |_| {
        table_id.with_value(|table_id| {
            session.with(|session| list_power_actions(table_id, session.as_ref()))
        })
    });
    let is_temp_print_allowed = move || sync.catalog.with(|catalog| catalog.club.allow_print_temp);
    let print_temp_bill = move |_| {
        if let Some(session_id) = session_id.get_untracked() {
            submit_print(PrintRequest::Temp { session_id });
        }
    };
    let power = use_table_power();
    view! {
        <section class="table-detail">
            <a class="back-link" href=routes::SALES>
                "← Danh sách bàn"
            </a>
            <header class="detail-header">
                <h1 class="detail-title">{table.name}</h1>
                <span class=move || {
                    format!("status-badge {}", state().class_name())
                }>{move || state().label()}</span>
                <span class="detail-clock">
                    {move || format_played_minutes(draft.with(count_played_minutes))}
                </span>
            </header>
            <Show when=move || sessions.with(|sessions| sessions.len() > 1)>
                <p class="detail-warning" role="status">
                    "Bàn đang có nhiều phiên cùng lúc — chọn đúng phiên trước khi tắt, thêm đồ hay thanh toán"
                </p>
                <Chips options=session_chips selected=selected_session_key />
            </Show>
            <div class="detail-actions">
                {move || {
                    power_actions
                        .get()
                        .into_iter()
                        .filter(|action| auth.can(action.required_perm()))
                        .map(|action| {
                            let class = action.button_class();
                            let label = action.label();
                            view! {
                                <button
                                    type="button"
                                    class=class
                                    on:click=move |_| power.run.run(action.clone())
                                >
                                    {label}
                                </button>
                            }
                        })
                        .collect_view()
                }}
                {move || {
                    auth.can(perm::BANHANG_THEMMON)
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="button button-large"
                                    disabled=move || session_id.with(Option::is_none)
                                    on:click=move |_| is_add_items_open.set(true)
                                >
                                    "Thêm đồ"
                                </button>
                            }
                        })
                }}
                {move || {
                    auth.can(perm::BANHANG_CHUYENBAN)
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="button button-large"
                                    disabled=move || session_id.with(Option::is_none)
                                    on:click=move |_| is_transfer_open.set(true)
                                >
                                    "Chuyển bàn"
                                </button>
                            }
                        })
                }}
                <Show when=is_temp_print_allowed>
                    <button
                        type="button"
                        class="button button-large"
                        disabled=move || session_id.with(Option::is_none) || !sync.online.get()
                        on:click=print_temp_bill
                    >
                        "In tạm tính"
                    </button>
                </Show>
            </div>
            <div class="detail-body">
                <SessionLines session now />
                <PaymentPanel session draft />
            </div>
            <AddItemsSheet open=is_add_items_open session_id />
            <TablePowerDialog power />
            {move || {
                session_id
                    .get()
                    .map(|session_id| {
                        view! { <TransferDialog open=is_transfer_open session_id /> }
                    })
            }}
        </section>
    }
}
