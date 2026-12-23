use std::collections::BTreeSet;

use bia_core::catalog::{Catalog, Table, TableForm};
use bia_core::ids::Id;
use bia_core::money::{MONEY_UNIT, Vnd, format_vnd};
use bia_core::perm;
use bia_core::state::SalesState;
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RUNNING_SESSION_PRICE_NOTE, RowActions,
    SaveRequest, Switch, delete_entity, parse_whole_vnd, require_name, save_entity,
};
use crate::sync::use_sync;
use crate::ui::{
    ALL_CHIP_KEY, ChipOption, Chips, ChoiceSelect, ConfirmDialog, Field, RequirePerm, Sheet,
    build_choice_options, pick_chosen_id, use_toast,
};

const TABLE_PATHS: EntityPaths = EntityPaths {
    collection: paths::ADMIN_TABLES,
    item: paths::ADMIN_TABLE,
};
const ACTIVE_KEY: &str = "active";
const OFF_KEY: &str = "off";
const BUSY_KEY: &str = "busy";
const DEFAULT_TABLE_COLOR: &str = "#2f8f9d";
const NAME_LABEL: &str = "Tên bàn";
const PRICE_LABEL: &str = "Giá mặc định mỗi phút";
const TYPE_MISSING: &str = "Vui lòng chọn loại bàn";

#[derive(Clone, Debug, PartialEq, Eq)]
struct TableRow {
    table: Table,
    type_name: String,
    is_busy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TableFields {
    name: String,
    type_key: String,
    price: String,
    color: String,
    active: bool,
}

impl TableFields {
    fn blank() -> TableFields {
        TableFields {
            name: String::new(),
            type_key: String::new(),
            price: String::new(),
            color: DEFAULT_TABLE_COLOR.to_owned(),
            active: true,
        }
    }

    fn of_table(table: &Table) -> TableFields {
        TableFields {
            name: table.name.clone(),
            type_key: table.type_id.to_string(),
            price: table.price_per_minute.to_string(),
            color: table.color.clone(),
            active: table.active,
        }
    }
}

fn fields_to_form(fields: &TableFields) -> Result<TableForm, String> {
    Ok(TableForm {
        name: require_name(NAME_LABEL, &fields.name)?,
        type_id: pick_chosen_id(&fields.type_key).ok_or_else(|| TYPE_MISSING.to_owned())?,
        price_per_minute: parse_whole_vnd(PRICE_LABEL, &fields.price)?,
        color: fields.color.clone(),
        active: fields.active,
    })
}

fn describe_table_price(price: Vnd) -> String {
    format!("{} {MONEY_UNIT} mỗi phút", format_vnd(price))
}

fn describe_delete_question(table: &Table) -> String {
    format!(
        "Xóa bàn {}?\nBàn đã có lịch sử chơi được tắt thay vì xóa. Bàn đang có đơn không xóa được.",
        table.name
    )
}

fn list_busy_table_ids(tables: &[Table], state: &SalesState) -> BTreeSet<Id> {
    tables
        .iter()
        .filter(|table| !state.open_sessions_of(&table.id).is_empty())
        .map(|table| table.id.clone())
        .collect()
}

fn is_table_shown(table: &Table, busy_ids: &BTreeSet<Id>, filter_key: &str) -> bool {
    match filter_key {
        ACTIVE_KEY => table.active,
        OFF_KEY => !table.active,
        BUSY_KEY => busy_ids.contains(&table.id),
        _ => true,
    }
}

fn build_table_chips(tables: &[Table], busy_ids: &BTreeSet<Id>) -> Vec<ChipOption> {
    [
        (ALL_CHIP_KEY, "Tất cả"),
        (ACTIVE_KEY, "Đang bật"),
        (OFF_KEY, "Tắt"),
        (BUSY_KEY, "Có đơn"),
    ]
    .into_iter()
    .map(|(key, label)| ChipOption {
        key: key.to_owned(),
        label: label.to_owned(),
        count: Some(
            tables
                .iter()
                .filter(|table| is_table_shown(table, busy_ids, key))
                .count(),
        ),
    })
    .collect()
}

fn build_table_rows(catalog: &Catalog, busy_ids: &BTreeSet<Id>, filter_key: &str) -> Vec<TableRow> {
    let mut tables: Vec<_> = catalog
        .tables
        .iter()
        .filter(|table| is_table_shown(table, busy_ids, filter_key))
        .collect();
    tables.sort_by_key(|table| table.sort);
    tables
        .into_iter()
        .map(|table| TableRow {
            table: table.clone(),
            type_name: catalog
                .table_types
                .iter()
                .find(|table_type| table_type.id == table.type_id)
                .map(|table_type| table_type.name.clone())
                .unwrap_or_default(),
            is_busy: busy_ids.contains(&table.id),
        })
        .collect()
}

#[component]
pub fn TablesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_BAN>
            <Tables />
        </RequirePerm>
    }
}

#[component]
fn Tables() -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let filter_key = RwSignal::new(String::new());
    let busy_ids = Memo::new(move |_| {
        sync.view.with(|state| {
            sync.catalog
                .with(|catalog| list_busy_table_ids(&catalog.tables, state))
        })
    });
    let chips = Memo::new(move |_| {
        sync.catalog
            .with(|catalog| busy_ids.with(|busy| build_table_chips(&catalog.tables, busy)))
    });
    let rows = Memo::new(move |_| {
        filter_key.with(|key| {
            sync.catalog
                .with(|catalog| busy_ids.with(|busy| build_table_rows(catalog, busy, key)))
        })
    });
    let selected = RwSignal::new(None::<Table>);
    let is_create_open = RwSignal::new(false);
    let is_edit_open = RwSignal::new(false);
    let is_delete_open = RwSignal::new(false);
    let delete_message = Signal::derive(move || {
        selected.with(|table| {
            table
                .as_ref()
                .map(describe_delete_question)
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(table) = selected.get_untracked() else {
            return;
        };
        delete_entity(DeleteRequest {
            api,
            toast,
            path: fill_path_id(TABLE_PATHS.item, &table.id),
            done_message: format!("Đã xóa hoặc tắt bàn {}", table.name),
        });
    });
    let open_edit = Callback::new(move |table: Table| {
        selected.set(Some(table));
        is_edit_open.set(true);
    });
    let open_delete = Callback::new(move |table: Table| {
        selected.set(Some(table));
        is_delete_open.set(true);
    });
    view! {
        <section class="tables-page">
            <header class="page-header">
                <h1>"Bàn"</h1>
                <button
                    type="button"
                    class="button button-primary"
                    on:click=move |_| is_create_open.set(true)
                >
                    "Thêm bàn"
                </button>
            </header>
            <p class="settings-hint">{RUNNING_SESSION_PRICE_NOTE}</p>
            <Chips options=chips selected=filter_key />
            {move || {
                let rows = rows.get();
                if rows.is_empty() {
                    return view! { <p class="empty-state">"Không có bàn nào"</p> }.into_any();
                }
                let cards = rows
                    .into_iter()
                    .map(|row| view! { <TableCard row open_edit open_delete /> })
                    .collect_view();
                view! { <ul class="entity-list">{cards}</ul> }.into_any()
            }}
            <Sheet open=is_create_open title="Thêm bàn">
                <TableEditor open=is_create_open editing=Signal::stored(None::<Table>) />
            </Sheet>
            <Sheet open=is_edit_open title="Sửa bàn">
                <TableEditor open=is_edit_open editing=selected />
            </Sheet>
            <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
        </section>
    }
}

#[component]
fn TableCard(
    row: TableRow,
    open_edit: Callback<Table>,
    open_delete: Callback<Table>,
) -> impl IntoView {
    let TableRow {
        table,
        type_name,
        is_busy,
    } = row;
    let meta = format!(
        "{type_name} • {}",
        describe_table_price(table.price_per_minute)
    );
    let edit_target = table.clone();
    let delete_target = table.clone();
    view! {
        <li class="card entity-card">
            <div class="entity-main">
                <span class="entity-name">
                    <span class="color-swatch" style:background-color=table.color.clone()></span>
                    {table.name.clone()}
                </span>
                <span class="entity-meta">{meta}</span>
                <span class="entity-badges">
                    {(!table.active).then(|| view! { <span class="badge badge-muted">"Tắt"</span> })}
                    {is_busy.then(|| view! { <span class="badge badge-info">"Có đơn"</span> })}
                </span>
            </div>
            <RowActions
                on_edit=Callback::new(move |()| open_edit.run(edit_target.clone()))
                on_delete=Callback::new(move |()| open_delete.run(delete_target.clone()))
            />
        </li>
    }
}

#[derive(Clone, Copy)]
struct TableInputs {
    name: RwSignal<String>,
    type_key: RwSignal<String>,
    price: RwSignal<String>,
    color: RwSignal<String>,
    active: RwSignal<bool>,
}

impl TableInputs {
    fn new() -> TableInputs {
        TableInputs {
            name: RwSignal::new(String::new()),
            type_key: RwSignal::new(String::new()),
            price: RwSignal::new(String::new()),
            color: RwSignal::new(String::new()),
            active: RwSignal::new(true),
        }
    }

    fn show(&self, fields: TableFields) {
        self.name.set(fields.name);
        self.type_key.set(fields.type_key);
        self.price.set(fields.price);
        self.color.set(fields.color);
        self.active.set(fields.active);
    }

    fn read(&self) -> TableFields {
        TableFields {
            name: self.name.get_untracked(),
            type_key: self.type_key.get_untracked(),
            price: self.price.get_untracked(),
            color: self.color.get_untracked(),
            active: self.active.get_untracked(),
        }
    }
}

#[component]
fn TableEditor(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<Table>>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let editor = EditorState::new(open);
    let inputs = TableInputs::new();
    let type_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .table_types
                    .iter()
                    .map(|table_type| (&table_type.id, table_type.name.as_str())),
            )
        })
    });
    Effect::new(move |_| {
        if open.get() {
            let fields = editing
                .get_untracked()
                .map_or_else(TableFields::blank, |table| TableFields::of_table(&table));
            inputs.show(fields);
            editor.error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let form = match fields_to_form(&inputs.read()) {
            Ok(form) => form,
            Err(problem) => return editor.reject(problem),
        };
        save_entity(
            editor,
            SaveRequest {
                api,
                toast,
                paths: TABLE_PATHS,
                editing_id: editing.get_untracked().map(|table| table.id),
                saved_message: format!("Đã lưu bàn {}", form.name),
                form,
            },
        );
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label=NAME_LABEL>
                <input type="text" name="name" bind:value=inputs.name />
            </Field>
            <Field label="Loại bàn">
                <ChoiceSelect
                    selected=inputs.type_key
                    name="type"
                    all_label="Chọn loại bàn"
                    options=type_options
                />
            </Field>
            <Field label=PRICE_LABEL>
                <input type="text" inputmode="numeric" name="price" bind:value=inputs.price />
            </Field>
            <Field label="Màu nền">
                <input type="color" name="color" bind:value=inputs.color />
            </Field>
            <Switch label="Đang bật" name="active" checked=inputs.active />
            <EditorFooter editor submit_label="Lưu bàn" />
        </form>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::TableType;

    use super::*;

    fn table(id: &str, type_id: &str, active: bool, sort: i32) -> Table {
        Table {
            id: Id::from(id),
            name: format!("Bàn {id}"),
            type_id: Id::from(type_id),
            price_per_minute: 917,
            color: String::from("#2f8f9d"),
            active,
            sort,
        }
    }

    fn club_catalog() -> Catalog {
        Catalog {
            table_types: vec![TableType {
                id: Id::from("pool"),
                name: String::from("Pool"),
                sort: 1,
            }],
            tables: vec![
                table("t-3", "pool", true, 3),
                table("t-1", "pool", true, 1),
                table("t-2", "pool", false, 2),
            ],
            ..Catalog::default()
        }
    }

    fn busy(ids: &[&str]) -> BTreeSet<Id> {
        ids.iter().map(|id| Id::from(*id)).collect()
    }

    fn names_shown(filter_key: &str) -> Vec<String> {
        build_table_rows(&club_catalog(), &busy(&["t-3"]), filter_key)
            .into_iter()
            .map(|row| row.table.name)
            .collect()
    }

    fn filled_fields() -> TableFields {
        TableFields {
            name: String::from(" Bàn 9 "),
            type_key: String::from("pool"),
            price: String::from("1.200"),
            color: String::from("#112233"),
            active: false,
        }
    }

    #[test]
    fn the_chips_count_all_active_off_and_busy_tables() {
        let counts: Vec<(String, Option<usize>)> =
            build_table_chips(&club_catalog().tables, &busy(&["t-3"]))
                .into_iter()
                .map(|chip| (chip.label, chip.count))
                .collect();
        assert_eq!(
            counts,
            vec![
                (String::from("Tất cả"), Some(3)),
                (String::from("Đang bật"), Some(2)),
                (String::from("Tắt"), Some(1)),
                (String::from("Có đơn"), Some(1)),
            ]
        );
    }

    #[test]
    fn each_filter_keeps_its_tables_in_sort_order() {
        assert_eq!(
            [ALL_CHIP_KEY, ACTIVE_KEY, OFF_KEY, BUSY_KEY].map(names_shown),
            [
                vec!["Bàn t-1", "Bàn t-2", "Bàn t-3"],
                vec!["Bàn t-1", "Bàn t-3"],
                vec!["Bàn t-2"],
                vec!["Bàn t-3"],
            ]
        );
    }

    #[test]
    fn a_row_carries_its_type_name_and_busy_flag() {
        let rows = build_table_rows(&club_catalog(), &busy(&["t-3"]), ALL_CHIP_KEY);
        assert_eq!(
            rows.iter()
                .map(|row| (row.type_name.as_str(), row.is_busy))
                .collect::<Vec<_>>(),
            vec![("Pool", false), ("Pool", false), ("Pool", true)]
        );
    }

    #[test]
    fn a_complete_form_turns_into_a_trimmed_request() {
        assert_eq!(
            fields_to_form(&filled_fields()),
            Ok(TableForm {
                name: String::from("Bàn 9"),
                type_id: Id::from("pool"),
                price_per_minute: 1_200,
                color: String::from("#112233"),
                active: false,
            })
        );
    }

    #[test]
    fn a_form_without_a_name_a_type_or_a_price_says_which() {
        let problem_with = |change: fn(&mut TableFields)| {
            let mut fields = filled_fields();
            change(&mut fields);
            fields_to_form(&fields).unwrap_err()
        };
        assert_eq!(
            [
                problem_with(|fields| fields.name = String::from("  ")),
                problem_with(|fields| fields.type_key = String::new()),
                problem_with(|fields| fields.price = String::new()),
                problem_with(|fields| fields.price = String::from("-1")),
            ],
            [
                "Vui lòng nhập tên bàn",
                "Vui lòng chọn loại bàn",
                "Vui lòng nhập giá mặc định mỗi phút",
                "Giá mặc định mỗi phút không được âm",
            ]
        );
    }

    #[test]
    fn the_price_reads_like_the_table_card_says_it() {
        assert_eq!(describe_table_price(917), "917 đ mỗi phút");
    }
}
