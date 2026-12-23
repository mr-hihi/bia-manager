use std::collections::BTreeMap;

use bia_core::bill::{BillDraft, compute_bill};
use bia_core::catalog::{PriceKind, Product, Table};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{AddItems, MAX_NOTE_CHARS, Op};
use bia_core::state::{SalesState, Session};
use leptos::prelude::*;

use crate::app::routes;
use crate::components::add_items::{Cart, CartRow, build_category_chips, list_products_for_sale};
use crate::components::product_photo::ProductPhoto;
use crate::components::table_card::{
    PickedBadge, TableState, TableSummary, format_played_minutes, summarize_table,
};
use crate::components::table_power::{TablePower, build_card_power};
use crate::components::table_sessions::{
    build_session_chips, list_table_sessions, pick_order_session,
};
use crate::shell::use_shell_layout;
use crate::sync::{use_submit_op, use_sync};
use crate::ui::{ALL_CHIP_KEY, Chips, Money, Sheet, ToastKind, use_toast};
use crate::viewport::{ROOMY_MIN_PX, WIDE_MIN_PX, read_viewport_width, use_viewport_width};

/// The items picked for each table and not added to it yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableCarts {
    by_table: BTreeMap<Id, Cart>,
}

impl TableCarts {
    pub fn count_units(&self, table_id: &Id) -> i32 {
        self.by_table.get(table_id).map_or(0, Cart::count_units)
    }

    fn cart_of(&self, table_id: &Id) -> Cart {
        self.by_table.get(table_id).cloned().unwrap_or_default()
    }

    fn cart_mut(&mut self, table_id: &Id) -> &mut Cart {
        self.by_table.entry(table_id.clone()).or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Previous,
    Next,
}

/// The nearest other table with guests, going around at either end of the floor.
fn find_neighbor_in_use(tables: &[Table], view: &SalesState, shown: &Id, step: Step) -> Option<Id> {
    let position = tables.iter().position(|table| &table.id == shown)?;
    let count = tables.len();
    (1..count)
        .map(|distance| match step {
            Step::Next => (position + distance) % count,
            Step::Previous => (position + count - distance) % count,
        })
        .map(|index| &tables[index].id)
        .find(|table_id| !view.open_sessions_of(table_id).is_empty())
        .cloned()
}

fn describe_ordered(draft: &BillDraft) -> Option<String> {
    let mut quantities: Vec<(&str, i32)> = Vec::new();
    for line in &draft.item_lines {
        match quantities.iter_mut().find(|(name, _)| *name == line.name) {
            Some((_, qty)) => *qty += line.qty,
            None => quantities.push((&line.name, line.qty)),
        }
    }
    let parts: Vec<String> = quantities
        .into_iter()
        .map(|(name, qty)| format!("{name} ×{qty}"))
        .collect();
    (!parts.is_empty()).then(|| format!("Đã gọi: {}", parts.join(", ")))
}

fn is_menu_in_the_way(viewport_width: u32) -> bool {
    (WIDE_MIN_PX..ROOMY_MIN_PX).contains(&viewport_width)
}

fn make_room_for_the_panel() {
    let layout = use_shell_layout();
    let was_nav_collapsed = layout.is_nav_collapsed.get_untracked();
    let is_nav_folded_here = is_menu_in_the_way(read_viewport_width());
    layout.is_order_panel_open.set(true);
    if is_nav_folded_here {
        layout.is_nav_collapsed.set(true);
    }
    on_cleanup(move || {
        layout.is_order_panel_open.set(false);
        if is_nav_folded_here {
            layout.is_nav_collapsed.set(was_nav_collapsed);
        }
    });
}

#[derive(Clone, Copy)]
struct ShownOrder {
    table_id: Memo<Id>,
    table_name: Memo<String>,
    session: Memo<Option<Session>>,
    carts: RwSignal<TableCarts>,
    cart: Memo<Cart>,
    rows: Memo<Vec<CartRow>>,
    unit_count: Memo<i32>,
    amount: Memo<i64>,
    can_pick: Memo<bool>,
    add_to_table: Callback<()>,
}

impl ShownOrder {
    fn change_cart(&self, change: impl FnOnce(&mut Cart)) {
        let table_id = self.table_id.get_untracked();
        self.carts.update(|carts| change(carts.cart_mut(&table_id)));
    }

    fn add_one(&self, product_id: &Id) {
        if self.can_pick.get_untracked() {
            self.change_cart(|cart| cart.add_one(product_id));
        }
    }

    fn remove_one(&self, product_id: &Id) {
        self.change_cart(|cart| cart.remove_one(product_id));
    }

    fn is_addable(&self) -> bool {
        self.can_pick.get() && self.unit_count.get() > 0
    }
}

fn use_shown_order(
    table_id: Memo<Id>,
    table_name: Memo<String>,
    session: Memo<Option<Session>>,
    carts: RwSignal<TableCarts>,
) -> ShownOrder {
    let sync = use_sync();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let cart = Memo::new(move |_| table_id.with(|id| carts.with(|carts| carts.cart_of(id))));
    let rows =
        Memo::new(move |_| cart.with(|cart| sync.catalog.with(|catalog| cart.list_rows(catalog))));
    let add_to_table = Callback::new(move |()| {
        let Some(session_id) =
            session.with_untracked(|session| session.as_ref().map(|session| session.id.clone()))
        else {
            return;
        };
        let (lines, added_count) = cart.with_untracked(|cart| {
            let lines = sync
                .catalog
                .with_untracked(|catalog| cart.build_new_lines(catalog));
            (lines, cart.count_units())
        });
        if lines.is_empty() {
            return;
        }
        let op = Op::AddItems(AddItems {
            session_id,
            lines,
            at: sync.now(),
        });
        if submit_op(op) {
            let table_id = table_id.get_untracked();
            carts.update(|carts| carts.cart_mut(&table_id).clear_items());
            toast.show(
                format!(
                    "Đã thêm {added_count} món vào {}",
                    table_name.get_untracked()
                ),
                ToastKind::Success,
            );
        }
    });
    ShownOrder {
        table_id,
        table_name,
        session,
        carts,
        cart,
        rows,
        unit_count: Memo::new(move |_| cart.with(Cart::count_units)),
        amount: Memo::new(move |_| rows.with(|rows| rows.iter().map(|row| row.amount).sum())),
        can_pick: Memo::new(move |_| session.with(Option::is_some)),
        add_to_table,
    }
}

#[component]
pub fn OrderPanel(
    open_table: RwSignal<Option<Id>>,
    tables: Memo<Vec<Table>>,
    carts: RwSignal<TableCarts>,
    now: ReadSignal<UtcMs>,
    power: TablePower,
) -> impl IntoView {
    let sync = use_sync();
    make_room_for_the_panel();
    let viewport_width = use_viewport_width();
    let is_wide = Memo::new(move |_| viewport_width.get() >= WIDE_MIN_PX);
    // The last table stays shown while the panel closes, so nothing in here sees "no table".
    let table_id = Memo::new(move |last: Option<&Id>| {
        open_table
            .get()
            .or_else(|| last.cloned())
            .unwrap_or_else(|| Id::from(""))
    });
    let table_name = Memo::new(move |_| {
        table_id.with(|id| {
            tables.with(|tables| {
                tables
                    .iter()
                    .find(|table| &table.id == id)
                    .map(|table| table.name.clone())
                    .unwrap_or_default()
            })
        })
    });
    let sessions = Memo::new(move |_| {
        table_id.with(|id| sync.view.with(|view| list_table_sessions(view, id)))
    });
    let chosen_session_key = RwSignal::new(ALL_CHIP_KEY.to_owned());
    let session = Memo::new(move |_| {
        sessions.with(|sessions| chosen_session_key.with(|key| pick_order_session(sessions, key)))
    });
    let order = use_shown_order(table_id, table_name, session, carts);
    let close = move |_| {
        carts.set(TableCarts::default());
        open_table.set(None);
    };
    let is_items_sheet_open = RwSignal::new(false);
    let is_table_sheet_open = RwSignal::new(false);
    let items_title = Memo::new(move |_| format!("Món đã chọn cho {}", table_name.get()));
    let find_neighbor = move |step| {
        tables.with(|tables| {
            sync.view
                .with(|view| table_id.with(|id| find_neighbor_in_use(tables, view, id, step)))
        })
    };
    let previous = Memo::new(move |_| find_neighbor(Step::Previous));
    let next = Memo::new(move |_| find_neighbor(Step::Next));
    view! {
        <section class="order-panel" aria-label=move || format!("Chọn món cho {}", table_name.get())>
            <Show when=move || !is_wide.get()>
                <header class="order-topbar">
                    <button type="button" class="icon-button" aria-label="Đóng" on:click=close>
                        "✕"
                    </button>
                    <StepButton label="Bàn trước" sign="‹" target=previous open_table />
                    <button
                        type="button"
                        class="order-table-name"
                        on:click=move |_| is_table_sheet_open.set(true)
                    >
                        {move || table_name.get()}
                        " ▾"
                    </button>
                    <StepButton label="Bàn sau" sign="›" target=next open_table />
                </header>
            </Show>
            <OrderHeader order sessions chosen_session_key now power is_wide />
            <ProductPicker order />
            <Show
                when=move || is_wide.get()
                fallback=move || {
                    view! {
                        <footer class="order-footer">
                            <div class="order-picked-bar">
                                <strong>
                                    {move || format!("Món đã chọn ({})", order.unit_count.get())}
                                    " · "
                                    <Money value=order.amount />
                                </strong>
                                <button
                                    type="button"
                                    class="link-button"
                                    on:click=move |_| is_items_sheet_open.set(true)
                                >
                                    "Xem & ghi chú ▴"
                                </button>
                            </div>
                            <AddButton order is_amount_shown=false />
                        </footer>
                    }
                }
            >
                <footer class="order-footer">
                    <section class="picked-items" aria-label="Món đã chọn">
                        <div class="cart-header">
                            <h3 class="cart-title">{move || items_title.get()}</h3>
                            <ClearButton order />
                        </div>
                        <PickedItems order />
                    </section>
                    <div class="order-actions">
                        <button type="button" class="button order-close" on:click=close>
                            {move || if order.unit_count.get() > 0 { "Hủy" } else { "Đóng" }}
                        </button>
                        <AddButton order is_amount_shown=true />
                    </div>
                </footer>
            </Show>
            <Show when=move || !is_wide.get()>
                <Sheet open=is_items_sheet_open title=items_title>
                    <div class="order-sheet-clear">
                        <ClearButton order />
                    </div>
                    <PickedItems order />
                    <AddButton order is_amount_shown=true />
                </Sheet>
                <Sheet open=is_table_sheet_open title="Chọn bàn">
                    <TableTiles
                        tables
                        carts
                        now
                        shown=table_id
                        on_choose=Callback::new(move |id| {
                            open_table.set(Some(id));
                            is_table_sheet_open.set(false);
                        })
                    />
                </Sheet>
            </Show>
        </section>
    }
}

#[component]
fn StepButton(
    label: &'static str,
    sign: &'static str,
    target: Memo<Option<Id>>,
    open_table: RwSignal<Option<Id>>,
) -> impl IntoView {
    view! {
        <button
            type="button"
            class="order-step"
            aria-label=label
            disabled=move || target.with(Option::is_none)
            on:click=move |_| {
                if let Some(table_id) = target.get_untracked() {
                    open_table.set(Some(table_id));
                }
            }
        >
            {sign}
        </button>
    }
}

#[component]
fn OrderHeader(
    order: ShownOrder,
    sessions: Memo<Vec<Session>>,
    chosen_session_key: RwSignal<String>,
    now: ReadSignal<UtcMs>,
    power: TablePower,
    is_wide: Memo<bool>,
) -> impl IntoView {
    let sync = use_sync();
    let shown_sessions = Memo::new(move |_| match order.session.get() {
        Some(session) => vec![session],
        None => sessions.get(),
    });
    let summary: Memo<TableSummary> = Memo::new(move |_| {
        let now = now.get();
        shown_sessions.with(|sessions| {
            sync.catalog
                .with(|catalog| summarize_table(sessions, catalog, now))
        })
    });
    let state = Memo::new(move |_| summary.with(|summary| summary.state));
    let is_free = Memo::new(move |_| state.get() == TableState::Free);
    let ordered = Memo::new(move |_| {
        let session = order.session.get()?;
        let now = now.get();
        sync.catalog
            .with(|catalog| describe_ordered(&compute_bill(&session.bill_input(catalog, now))))
    });
    let session_chips = Memo::new(move |_| {
        sessions.with(|sessions| {
            sync.catalog
                .with(|catalog| build_session_chips(sessions, &catalog.clock()))
        })
    });
    let turn_on = move |_| {
        let action = order.table_id.with_untracked(|table_id| {
            sessions.with_untracked(|sessions| build_card_power(table_id, sessions).on)
        });
        if let Some(action) = action {
            power.run.run(action);
        }
    };
    let detail_label = move || match (is_free.get(), is_wide.get()) {
        (true, _) => "Chi tiết ›",
        (false, true) => "Chi tiết & thanh toán ›",
        (false, false) => "Thanh toán ›",
    };
    view! {
        <header class="order-header">
            <Show when=move || is_wide.get()>
                <h2 class="order-title">{move || order.table_name.get()}</h2>
            </Show>
            <span class=move || {
                format!("status-badge {}", state.get().class_name())
            }>{move || state.get().label()}</span>
            <Show
                when=move || !is_free.get()
                fallback=|| {
                    view! {
                        <span class="order-hint">"Bật bàn để bắt đầu tính giờ và gọi món"</span>
                    }
                }
            >
                <strong class="order-time">
                    {move || format_played_minutes(summary.with(|summary| summary.played_minutes))}
                </strong>
                <strong>
                    <Money value=Signal::derive(move || {
                        summary.with(|summary| summary.total_amount)
                    }) />
                </strong>
            </Show>
            <span class="order-ordered">{move || ordered.get()}</span>
            <Show when=move || is_free.get()>
                <button type="button" class="button button-primary" on:click=turn_on>
                    "Bật bàn"
                </button>
            </Show>
            <a
                class="order-detail-link"
                href=move || order.table_id.with(routes::build_table_detail_path)
            >
                {detail_label}
            </a>
        </header>
        <Show when=move || sessions.with(|sessions| sessions.len() > 1)>
            <div class="order-sessions">
                <Show when=move || !order.can_pick.get()>
                    <p class="detail-warning" role="status">
                        "Bàn đang có nhiều phiên, chọn một phiên để gọi món"
                    </p>
                </Show>
                <Chips options=session_chips selected=chosen_session_key />
            </div>
        </Show>
    }
}

#[component]
fn ProductPicker(order: ShownOrder) -> impl IntoView {
    let sync = use_sync();
    let category_key = RwSignal::new(ALL_CHIP_KEY.to_owned());
    let query = RwSignal::new(String::new());
    let category_chips = Memo::new(move |_| sync.catalog.with(build_category_chips));
    let products = Memo::new(move |_| {
        category_key.with(|category_key| {
            query.with(|query| {
                sync.catalog
                    .with(|catalog| list_products_for_sale(catalog, category_key, query))
            })
        })
    });
    view! {
        <div class="order-filters">
            <div class="order-search">
                <input
                    type="search"
                    class="search-input"
                    placeholder="Tìm món, ví dụ: Cocacola"
                    aria-label="Tìm món"
                    bind:value=query
                />
                <div class="price-kinds" role="group" aria-label="Giá áp dụng">
                    <PriceKindButton order kind=PriceKind::Common label="Giá chung" />
                    <PriceKindButton order kind=PriceKind::Special label="☆ Giá đặc biệt" />
                </div>
            </div>
            <Chips options=category_chips selected=category_key />
        </div>
        <div class="order-products" class:is-locked=move || !order.can_pick.get()>
            <Show when=move || products.with(Vec::is_empty)>
                <p class="empty-state">"Không tìm thấy món nào"</p>
            </Show>
            <div class="order-product-grid">
                <For
                    each=move || products.get()
                    key=|product| {
                        (
                            product.id.clone(),
                            product.name.clone(),
                            product.price,
                            product.special_price,
                            product.photo.clone(),
                        )
                    }
                    let(product)
                >
                    <ProductTile order product />
                </For>
            </div>
        </div>
    }
}

#[component]
fn PriceKindButton(order: ShownOrder, kind: PriceKind, label: &'static str) -> impl IntoView {
    let is_chosen = move || order.cart.with(|cart| cart.price_kind() == kind);
    view! {
        <button
            type="button"
            class="price-kind"
            class:is-selected=is_chosen
            aria-pressed=move || is_chosen().to_string()
            on:click=move |_| order.change_cart(|cart| cart.set_price_kind(kind))
        >
            {label}
        </button>
    }
}

#[component]
fn ProductTile(order: ShownOrder, product: Product) -> impl IntoView {
    let product = StoredValue::new(product);
    let product_id = product.with_value(|product| product.id.clone());
    let photo = product.with_value(|product| product.photo.clone());
    let name = product.with_value(|product| product.name.clone());
    let qty = Memo::new(move |_| {
        product.with_value(|product| order.cart.with(|cart| cart.count_of(&product.id)))
    });
    let price = Signal::derive(move || {
        let kind = order.cart.with(Cart::price_kind);
        product.with_value(|product| product.price_at(kind))
    });
    let add_one = move |_| product.with_value(|product| order.add_one(&product.id));
    let remove_one = move |_| product.with_value(|product| order.remove_one(&product.id));
    view! {
        <div class="order-product" class:is-picked=move || { qty.get() > 0 }>
            <button
                type="button"
                class="order-product-pick"
                disabled=move || !order.can_pick.get()
                on:click=add_one
            >
                <ProductPhoto product_id photo />
                <span class="order-product-name">{name}</span>
                <Money value=price />
            </button>
            <span class="qty-stepper">
                <button
                    type="button"
                    class="qty-button"
                    aria-label="Bớt một"
                    disabled=move || !order.can_pick.get()
                    on:click=remove_one
                >
                    "−"
                </button>
                <span class="qty-value">{move || qty.get()}</span>
                <button
                    type="button"
                    class="qty-button"
                    aria-label="Thêm một"
                    disabled=move || !order.can_pick.get()
                    on:click=add_one
                >
                    "+"
                </button>
            </span>
        </div>
    }
}

#[component]
fn PickedItems(order: ShownOrder) -> impl IntoView {
    let picked_keys = Memo::new(move |_| {
        let table_id = order.table_id.get();
        order.rows.with(|rows| {
            rows.iter()
                .map(|row| (table_id.clone(), row.product_id.clone()))
                .collect::<Vec<(Id, Id)>>()
        })
    });
    view! {
        <Show when=move || picked_keys.with(Vec::is_empty)>
            <p class="empty-note">"Chưa chọn món nào"</p>
        </Show>
        <ul class="picked-rows">
            <For each=move || picked_keys.get() key=|key| key.clone() let(key)>
                <PickedRow order product_id=key.1 />
            </For>
        </ul>
    }
}

#[component]
fn PickedRow(order: ShownOrder, product_id: Id) -> impl IntoView {
    let product_id = StoredValue::new(product_id);
    let row = Memo::new(move |_| {
        product_id.with_value(|id| {
            order
                .rows
                .with(|rows| rows.iter().find(|row| &row.product_id == id).cloned())
        })
    });
    // Read once: writing the text back into the box on every key would break Vietnamese typing.
    let first_note = row.get_untracked().map(|row| row.note).unwrap_or_default();
    let name = move || row.with(|row| row.as_ref().map(|row| row.name.clone()));
    let qty = move || row.with(|row| row.as_ref().map_or(0, |row| row.qty));
    let amount = Signal::derive(move || row.with(|row| row.as_ref().map_or(0, |row| row.amount)));
    view! {
        <li class="picked-row">
            <div class="picked-row-main">
                <span class="cart-row-name">{name}</span>
                <span class="qty-stepper">
                    <button
                        type="button"
                        class="icon-button"
                        aria-label="Bớt một"
                        on:click=move |_| product_id.with_value(|id| order.remove_one(id))
                    >
                        "−"
                    </button>
                    <span class="qty-value">{qty}</span>
                    <button
                        type="button"
                        class="icon-button"
                        aria-label="Thêm một"
                        on:click=move |_| product_id.with_value(|id| order.add_one(id))
                    >
                        "+"
                    </button>
                </span>
                <Money value=amount />
            </div>
            <input
                type="text"
                class="search-input"
                aria-label="Ghi chú"
                placeholder="Ghi chú cho bếp / quầy bar"
                maxlength=MAX_NOTE_CHARS
                prop:value=first_note
                on:input=move |event| {
                    let note = event_target_value(&event);
                    product_id
                        .with_value(|id| order.change_cart(|cart| cart.set_note(id, note)));
                }
            />
        </li>
    }
}

#[component]
fn ClearButton(order: ShownOrder) -> impl IntoView {
    view! {
        <Show when=move || { order.unit_count.get() > 0 }>
            <button
                type="button"
                class="button button-small"
                on:click=move |_| order.change_cart(Cart::clear_items)
            >
                "Xóa tất cả"
            </button>
        </Show>
    }
}

#[component]
fn AddButton(order: ShownOrder, is_amount_shown: bool) -> impl IntoView {
    view! {
        <button
            type="button"
            class="button button-primary order-add"
            disabled=move || !order.is_addable()
            on:click=move |_| order.add_to_table.run(())
        >
            {move || {
                let count = order.unit_count.get();
                if count == 0 {
                    return view! { "Thêm vào bàn" }.into_any();
                }
                let label = format!("Thêm {count} món vào {}", order.table_name.get());
                view! {
                    <span>
                        {label}
                        {is_amount_shown
                            .then(|| {
                                view! {
                                    " · "
                                    <Money value=order.amount />
                                }
                            })}
                    </span>
                }
                    .into_any()
            }}
        </button>
    }
}

#[component]
fn TableTiles(
    tables: Memo<Vec<Table>>,
    carts: RwSignal<TableCarts>,
    now: ReadSignal<UtcMs>,
    shown: Memo<Id>,
    on_choose: Callback<Id>,
) -> impl IntoView {
    view! {
        <div class="table-tiles">
            <For
                each=move || tables.get()
                key=|table| (table.id.clone(), table.name.clone())
                let(table)
            >
                <TableTile table carts now shown on_choose />
            </For>
        </div>
    }
}

#[component]
fn TableTile(
    table: Table,
    carts: RwSignal<TableCarts>,
    now: ReadSignal<UtcMs>,
    shown: Memo<Id>,
    on_choose: Callback<Id>,
) -> impl IntoView {
    let sync = use_sync();
    let table_id = StoredValue::new(table.id);
    let summary = Memo::new(move |_| {
        let now = now.get();
        let sessions = table_id
            .with_value(|table_id| sync.view.with(|view| list_table_sessions(view, table_id)));
        sync.catalog
            .with(|catalog| summarize_table(&sessions, catalog, now))
    });
    let state = Memo::new(move |_| summary.with(|summary| summary.state));
    let picked_count = Signal::derive(move || {
        table_id.with_value(|table_id| carts.with(|carts| carts.count_units(table_id)))
    });
    view! {
        <button
            type="button"
            class=move || format!("table-tile {}", state.get().class_name())
            class:is-selected=move || table_id.with_value(|id| shown.with(|shown| shown == id))
            on:click=move |_| on_choose.run(table_id.get_value())
        >
            <span class="table-tile-name">{table.name}</span>
            <Show
                when=move || state.get() != TableState::Free
                fallback=|| view! { <span>{TableState::Free.label()}</span> }
            >
                <span class="table-tile-time">
                    {move || format_played_minutes(summary.with(|summary| summary.played_minutes))}
                </span>
                <Money value=Signal::derive(move || {
                    summary.with(|summary| summary.total_amount)
                }) />
            </Show>
            <PickedBadge count=picked_count />
        </button>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;

    fn floor_of(count: usize) -> Vec<Table> {
        let template = sample_catalog().tables[0].clone();
        (1..=count)
            .map(|number| Table {
                id: Id::from(format!("t-{number}")),
                ..template.clone()
            })
            .collect()
    }

    fn view_with_guests_at(tables: &[&str]) -> SalesState {
        let catalog = sample_catalog();
        state_after(
            tables
                .iter()
                .map(|table| {
                    let mut op = testkit::open_table(
                        &catalog,
                        &format!("sess-{table}"),
                        ids::TABLE_1,
                        local_time(14, 0),
                    );
                    if let Op::OpenTable(open) = &mut op {
                        open.table_id = Id::from(*table);
                    }
                    op
                })
                .collect(),
        )
    }

    fn step_from(guests_at: &[&str], shown: &str, step: Step) -> Option<String> {
        find_neighbor_in_use(
            &floor_of(8),
            &view_with_guests_at(guests_at),
            &Id::from(shown),
            step,
        )
        .map(|table_id| table_id.to_string())
    }

    #[test]
    fn stepping_goes_around_the_tables_with_guests() {
        let guests_at = ["t-2", "t-4", "t-7"];
        assert_eq!(
            [
                step_from(&guests_at, "t-4", Step::Next),
                step_from(&guests_at, "t-7", Step::Next),
                step_from(&guests_at, "t-2", Step::Previous),
            ],
            ["t-7", "t-2", "t-7"].map(|id| Some(String::from(id)))
        );
    }

    #[test]
    fn there_is_no_step_when_only_the_shown_table_has_guests() {
        assert_eq!(
            [Step::Previous, Step::Next].map(|step| step_from(&["t-4"], "t-4", step)),
            [None, None]
        );
    }

    #[test]
    fn ordered_items_read_once_per_product_with_their_total() {
        let catalog = sample_catalog();
        let state = state_after(vec![
            testkit::open_table(&catalog, "sess-a", ids::TABLE_1, local_time(14, 0)),
            testkit::add_items(
                &catalog,
                "sess-a",
                &[(ids::WATER, 1), (ids::COFFEE, 1)],
                local_time(14, 5),
            ),
            testkit::add_items(&catalog, "sess-a", &[(ids::WATER, 1)], local_time(14, 9)),
        ]);
        let session = &state.sessions[&Id::from("sess-a")];
        let draft = compute_bill(&session.bill_input(&catalog, local_time(15, 0)));
        assert_eq!(
            [
                describe_ordered(&draft),
                describe_ordered(&BillDraft::default())
            ],
            [
                Some(String::from("Đã gọi: Nước suối ×2, Cà phê đá ×1")),
                None
            ]
        );
    }

    #[test]
    fn each_table_counts_its_own_picked_items() {
        let mut carts = TableCarts::default();
        let (table_1, table_2) = (Id::from("t-1"), Id::from("t-2"));
        carts.cart_mut(&table_1).add_one(&Id::from(ids::WATER));
        carts.cart_mut(&table_1).set_price_kind(PriceKind::Special);
        assert_eq!(
            [&table_1, &table_2].map(|id| (carts.count_units(id), carts.cart_of(id).price_kind())),
            [(1, PriceKind::Special), (0, PriceKind::Common)]
        );
    }

    #[test]
    fn the_menu_folds_only_where_it_leaves_no_room_for_the_panel() {
        assert_eq!(
            [390, 1_023, 1_024, 1_366, 1_599, 1_600, 1_920].map(is_menu_in_the_way),
            [false, false, true, true, true, false, false]
        );
    }
}
