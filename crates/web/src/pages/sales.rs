use bia_core::catalog::{Catalog, Table};
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::state::SalesState;
use leptos::prelude::*;

use crate::components::order_panel::{OrderPanel, TableCarts};
use crate::components::payment_panel::LastPaymentNotice;
use crate::components::table_card::{TableCard, TableState};
use crate::components::table_power::{TablePowerDialog, use_table_power};
use crate::components::table_sessions::list_table_sessions;
use crate::sync::{use_sync, use_ticking_now};
use crate::ui::{
    ALL_CHIP_KEY, ChipOption, Chips, RequirePerm, build_count_chips, is_chip_covering,
};
use crate::viewport::{ROOMY_MIN_PX, use_viewport_width};

fn list_floor_tables(catalog: &Catalog) -> Vec<Table> {
    catalog
        .tables
        .iter()
        .filter(|table| table.active)
        .cloned()
        .collect()
}

fn is_table_of_type(table: &Table, type_key: &str) -> bool {
    is_chip_covering(type_key, table.type_id.as_str())
}

fn list_tables_of_type(tables: &[Table], type_key: &str) -> Vec<Table> {
    tables
        .iter()
        .filter(|table| is_table_of_type(table, type_key))
        .cloned()
        .collect()
}

fn state_of_table(view: &SalesState, table: &Table) -> TableState {
    TableState::of_sessions(&list_table_sessions(view, &table.id))
}

fn list_tables_in_state(
    view: &SalesState,
    tables: &[Table],
    state: Option<TableState>,
) -> Vec<Table> {
    tables
        .iter()
        .filter(|table| state.is_none_or(|state| state_of_table(view, table) == state))
        .cloned()
        .collect()
}

/// One count per state, in `TableState::FILTER_ORDER`.
fn count_tables_by_state(
    view: &SalesState,
    tables: &[Table],
) -> [usize; TableState::FILTER_ORDER.len()] {
    TableState::FILTER_ORDER.map(|state| list_tables_in_state(view, tables, Some(state)).len())
}

fn build_type_chips(catalog: &Catalog) -> Vec<ChipOption> {
    build_count_chips(
        &list_floor_tables(catalog),
        catalog
            .table_types
            .iter()
            .map(|table_type| (&table_type.id, table_type.name.as_str())),
        |table| &table.type_id,
    )
}

fn count_tables_in_use(view: &SalesState, tables: &[Table]) -> usize {
    tables
        .iter()
        .filter(|table| !view.open_sessions_of(&table.id).is_empty())
        .count()
}

#[component]
pub fn SalesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::BANHANG_XEM>
            <SalesFloor />
        </RequirePerm>
    }
}

#[component]
fn SalesFloor() -> impl IntoView {
    let sync = use_sync();
    let now = use_ticking_now();
    let power = use_table_power();
    let viewport_width = use_viewport_width();
    let selected_type = RwSignal::new(ALL_CHIP_KEY.to_owned());
    let selected_state = RwSignal::new(None::<TableState>);
    let open_table = RwSignal::new(None::<Id>);
    let carts = RwSignal::new(TableCarts::default());
    let is_panel_open = Memo::new(move |_| open_table.with(Option::is_some));
    // Beside the open panel every table stays in reach, so a filter without its chips is off.
    let is_type_filter_shown =
        Memo::new(move |_| !is_panel_open.get() || viewport_width.get() >= ROOMY_MIN_PX);
    let floor_tables = Memo::new(move |_| sync.catalog.with(list_floor_tables));
    let type_chips = Memo::new(move |_| sync.catalog.with(build_type_chips));
    let typed_tables = Memo::new(move |_| {
        let type_key = if is_type_filter_shown.get() {
            selected_type.get()
        } else {
            ALL_CHIP_KEY.to_owned()
        };
        floor_tables.with(|tables| list_tables_of_type(tables, &type_key))
    });
    let state_counts = Memo::new(move |_| {
        typed_tables.with(|tables| sync.view.with(|view| count_tables_by_state(view, tables)))
    });
    let shown_tables = Memo::new(move |_| {
        let state = selected_state.get().filter(|_| !is_panel_open.get());
        typed_tables.with(|tables| {
            sync.view
                .with(|view| list_tables_in_state(view, tables, state))
        })
    });
    let heading = move || {
        let in_use =
            floor_tables.with(|tables| sync.view.with(|view| count_tables_in_use(view, tables)));
        let total = floor_tables.with(Vec::len);
        format!("Danh sách bàn ({in_use} / {total} bàn)")
    };
    Effect::new(move |_| {
        let is_table_gone = open_table.with(|open| {
            open.as_ref().is_some_and(|id| {
                floor_tables.with(|tables| tables.iter().all(|table| &table.id != id))
            })
        });
        if is_table_gone {
            open_table.set(None);
        }
    });
    let show_order_panel = Callback::new(move |table_id: Id| open_table.set(Some(table_id)));
    view! {
        <section class="sales-page">
            <header class="page-header">
                <h1>{heading}</h1>
            </header>
            <LastPaymentNotice />
            <div class="floor-filters">
                <Show when=move || is_type_filter_shown.get()>
                    <Chips options=type_chips selected=selected_type />
                </Show>
                <Show when=move || !is_panel_open.get()>
                    <StateFilter counts=state_counts selected=selected_state />
                </Show>
            </div>
            <Show when=move || shown_tables.with(Vec::is_empty)>
                <p class="empty-state">"Không có bàn nào"</p>
            </Show>
            <div class="table-grid">
                <For
                    each=move || shown_tables.get()
                    key=|table| (table.id.clone(), table.name.clone())
                    let(table)
                >
                    {
                        let counted_id = table.id.clone();
                        let outlined_id = table.id.clone();
                        view! {
                            <TableCard
                                table
                                now
                                picked_count=Signal::derive(move || {
                                    carts.with(|carts| carts.count_units(&counted_id))
                                })
                                is_selected=Signal::derive(move || {
                                    open_table.with(|open| open.as_ref() == Some(&outlined_id))
                                })
                                power
                                on_order=show_order_panel
                            />
                        }
                    }
                </For>
            </div>
            <Show when=move || is_panel_open.get()>
                <OrderPanel open_table tables=floor_tables carts now power />
            </Show>
            <TablePowerDialog power />
        </section>
    }
}

#[component]
fn StateFilter(
    counts: Memo<[usize; TableState::FILTER_ORDER.len()]>,
    selected: RwSignal<Option<TableState>>,
) -> impl IntoView {
    let total = Signal::derive(move || counts.with(|counts| counts.iter().sum()));
    view! {
        <div class="chips" role="group" aria-label="Lọc theo trạng thái">
            <StateChip state=None count=total selected />
            {TableState::FILTER_ORDER
                .into_iter()
                .enumerate()
                .map(|(index, state)| {
                    let count = Signal::derive(move || counts.with(|counts| counts[index]));
                    view! { <StateChip state=Some(state) count selected /> }
                })
                .collect_view()}
        </div>
    }
}

#[component]
fn StateChip(
    state: Option<TableState>,
    count: Signal<usize>,
    selected: RwSignal<Option<TableState>>,
) -> impl IntoView {
    let is_selected = move || selected.get() == state;
    view! {
        <button
            type="button"
            class="chip"
            class:is-selected=is_selected
            aria-pressed=move || is_selected().to_string()
            on:click=move |_| selected.set(state)
        >
            {state
                .map(|state| {
                    view! {
                        <span
                            class=format!("state-dot {}", state.class_name())
                            aria-hidden="true"
                        ></span>
                    }
                })}
            {state.map_or("Tất cả", TableState::label)}
            <span class="chip-count">{move || count.get()}</span>
        </button>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;

    fn catalog_with_a_closed_table() -> Catalog {
        let mut catalog = sample_catalog();
        catalog
            .tables
            .iter_mut()
            .filter(|table| table.id == Id::from(ids::TEA_TABLE))
            .for_each(|table| table.active = false);
        catalog
    }

    fn chip_parts(chips: Vec<ChipOption>) -> Vec<(String, String, Option<usize>)> {
        chips
            .into_iter()
            .map(|chip| (chip.key, chip.label, chip.count))
            .collect()
    }

    fn state_with_table_1_open() -> SalesState {
        testkit::state_after(vec![testkit::open_table(
            &sample_catalog(),
            "sess-a",
            ids::TABLE_1,
            local_time(14, 0),
        )])
    }

    fn table_ids(tables: Vec<Table>) -> Vec<Id> {
        tables.into_iter().map(|table| table.id).collect()
    }

    #[test]
    fn the_type_chips_count_the_tables_of_each_type_after_an_all_chip() {
        assert_eq!(
            chip_parts(build_type_chips(&sample_catalog())),
            vec![
                (String::new(), String::from("Tất cả"), Some(3)),
                (
                    String::from(ids::POOL_TYPE),
                    String::from("Bàn lỗ"),
                    Some(2)
                ),
                (
                    String::from(ids::TEA_TYPE),
                    String::from("Bàn trà"),
                    Some(1)
                ),
            ]
        );
    }

    #[test]
    fn a_type_without_open_tables_gets_no_chip() {
        assert_eq!(
            chip_parts(build_type_chips(&catalog_with_a_closed_table())),
            vec![
                (String::new(), String::from("Tất cả"), Some(2)),
                (
                    String::from(ids::POOL_TYPE),
                    String::from("Bàn lỗ"),
                    Some(2)
                ),
            ]
        );
    }

    #[test]
    fn the_floor_lists_open_tables_in_catalog_order() {
        assert_eq!(
            table_ids(list_floor_tables(&catalog_with_a_closed_table())),
            vec![Id::from(ids::TABLE_1), Id::from(ids::TABLE_2)]
        );
    }

    #[test]
    fn the_all_chip_shows_every_table_and_a_type_chip_only_its_own() {
        let catalog = sample_catalog();
        let tea_table = &catalog.tables[2];
        assert_eq!(
            [ALL_CHIP_KEY, ids::TEA_TYPE, ids::POOL_TYPE]
                .map(|type_key| is_table_of_type(tea_table, type_key)),
            [true, true, false]
        );
    }

    #[test]
    fn the_state_filter_counts_every_state_and_lists_only_the_chosen_one() {
        let view = state_with_table_1_open();
        let tables = list_floor_tables(&sample_catalog());
        assert_eq!(count_tables_by_state(&view, &tables), [1, 0, 0, 2]);
        assert_eq!(
            [Some(TableState::Running), Some(TableState::Paused), None]
                .map(|state| list_tables_in_state(&view, &tables, state).len()),
            [1, 0, 3]
        );
    }

    #[test]
    fn the_state_and_the_type_filter_work_together() {
        let tea_tables = list_tables_of_type(&list_floor_tables(&sample_catalog()), ids::TEA_TYPE);
        let listed = |state| {
            table_ids(list_tables_in_state(
                &state_with_table_1_open(),
                &tea_tables,
                Some(state),
            ))
        };
        assert_eq!(
            [listed(TableState::Running), listed(TableState::Free)],
            [Vec::new(), vec![Id::from(ids::TEA_TABLE)]]
        );
    }

    #[test]
    fn tables_in_use_are_those_with_an_open_session() {
        assert_eq!(
            count_tables_in_use(
                &state_with_table_1_open(),
                &list_floor_tables(&sample_catalog())
            ),
            1
        );
    }
}
