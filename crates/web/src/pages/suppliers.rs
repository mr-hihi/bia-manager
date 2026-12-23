use bia_core::inventory::{
    MAX_SUPPLIER_ADDRESS_CHARS, MAX_SUPPLIER_NAME_CHARS, MAX_SUPPLIER_NOTE_CHARS,
    MAX_SUPPLIER_PHONE_CHARS, Supplier, SupplierForm,
};
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use bia_core::text;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RowActions, SaveRequest,
    delete_entity_then, require_name, save_entity_then,
};
use crate::components::load_state::{
    OFFLINE_INVENTORY_TEXT, OnlineOnly, ServerOnlyNote, derive_is_server_unreachable,
    render_online_state,
};
use crate::ui::{ConfirmDialog, Field, RequirePerm, Sheet, use_toast};

const SUPPLIER_PATHS: EntityPaths = EntityPaths {
    collection: paths::INVENTORY_SUPPLIERS,
    item: paths::INVENTORY_SUPPLIER,
};
const NAME_LABEL: &str = "Tên nhà cung cấp";
const META_SEPARATOR: &str = " · ";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SupplierFields {
    pub name: String,
    pub phone: String,
    pub address: String,
    pub note: String,
}

pub fn fields_of_supplier(supplier: &Supplier) -> SupplierFields {
    SupplierFields {
        name: supplier.name.clone(),
        phone: supplier.phone.clone(),
        address: supplier.address.clone(),
        note: supplier.note.clone(),
    }
}

pub fn fields_to_form(fields: &SupplierFields) -> Result<SupplierForm, String> {
    Ok(SupplierForm {
        name: require_name(NAME_LABEL, &fields.name)?,
        phone: fields.phone.trim().to_owned(),
        address: fields.address.trim().to_owned(),
        note: fields.note.trim().to_owned(),
    })
}

fn filter_suppliers(suppliers: &[Supplier], query: &str) -> Vec<Supplier> {
    let folded_query = text::fold(query);
    suppliers
        .iter()
        .filter(|supplier| {
            text::fold(&supplier.name).contains(&folded_query)
                || text::fold(&supplier.phone).contains(&folded_query)
        })
        .cloned()
        .collect()
}

fn describe_contact(supplier: &Supplier) -> String {
    let phone = (!supplier.phone.is_empty()).then(|| format!("SĐT {}", supplier.phone));
    [
        phone,
        Some(supplier.address.clone()).filter(|address| !address.is_empty()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(META_SEPARATOR)
}

fn describe_delete_question(supplier: &Supplier) -> String {
    format!(
        "Xóa nhà cung cấp {}?\nNhà cung cấp sẽ không còn trong danh sách; các phiếu nhập cũ vẫn giữ tên.",
        supplier.name
    )
}

#[component]
pub fn SuppliersPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::HANGHOA_NHACUNGCAP>
            <section class="suppliers-page">
                <header class="page-header">
                    <h1>"Nhà cung cấp"</h1>
                </header>
                <OnlineOnly text=OFFLINE_INVENTORY_TEXT>
                    <SupplierDirectory />
                </OnlineOnly>
            </section>
        </RequirePerm>
    }
}

#[component]
fn SupplierDirectory() -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let suppliers = LocalResource::new(move || async move {
        api.get::<Vec<Supplier>>(paths::INVENTORY_SUPPLIERS).await
    });
    let is_unreachable = derive_is_server_unreachable(suppliers);
    let query = RwSignal::new(String::new());
    let selected = RwSignal::new(None::<Supplier>);
    let is_create_open = RwSignal::new(false);
    let is_edit_open = RwSignal::new(false);
    let is_delete_open = RwSignal::new(false);
    let reload = Callback::new(move |()| suppliers.refetch());
    let delete_message = Signal::derive(move || {
        selected.with(|supplier| {
            supplier
                .as_ref()
                .map(describe_delete_question)
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(supplier) = selected.get_untracked() else {
            return;
        };
        delete_entity_then(
            DeleteRequest {
                api,
                toast,
                path: fill_path_id(paths::INVENTORY_SUPPLIER, &supplier.id),
                done_message: format!("Đã xóa nhà cung cấp {}", supplier.name),
            },
            move || reload.run(()),
        );
    });
    let open_edit = Callback::new(move |supplier: Supplier| {
        selected.set(Some(supplier));
        is_edit_open.set(true);
    });
    let open_delete = Callback::new(move |supplier: Supplier| {
        selected.set(Some(supplier));
        is_delete_open.set(true);
    });
    view! {
        <div class="section-toolbar">
            <input
                class="search-input"
                type="search"
                name="supplier_search"
                placeholder="Tìm theo tên, số điện thoại"
                bind:value=query
            />
            <button
                type="button"
                class="button button-primary"
                disabled=move || is_unreachable.get()
                on:click=move |_| is_create_open.set(true)
            >
                "Thêm nhà cung cấp"
            </button>
            <ServerOnlyNote is_unreachable />
        </div>
        {move || {
            render_online_state(
                OFFLINE_INVENTORY_TEXT,
                suppliers.get(),
                "Không tải được danh sách nhà cung cấp",
                |list| view! { <SupplierCards list query open_edit open_delete /> }.into_any(),
            )
        }}
        <Sheet open=is_create_open title="Thêm nhà cung cấp">
            <SupplierEditor open=is_create_open editing=Signal::stored(None) on_saved=reload />
        </Sheet>
        <Sheet open=is_edit_open title="Sửa nhà cung cấp">
            <SupplierEditor open=is_edit_open editing=selected on_saved=reload />
        </Sheet>
        <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
    }
}

#[component]
fn SupplierCards(
    list: Vec<Supplier>,
    query: RwSignal<String>,
    open_edit: Callback<Supplier>,
    open_delete: Callback<Supplier>,
) -> impl IntoView {
    move || {
        let found = query.with(|query| filter_suppliers(&list, query));
        if found.is_empty() {
            return view! { <p class="empty-state">"Chưa có nhà cung cấp nào"</p> }.into_any();
        }
        let cards = found
            .into_iter()
            .map(|supplier| view! { <SupplierCard supplier open_edit open_delete /> })
            .collect_view();
        view! { <ul class="entity-list">{cards}</ul> }.into_any()
    }
}

#[component]
fn SupplierCard(
    supplier: Supplier,
    open_edit: Callback<Supplier>,
    open_delete: Callback<Supplier>,
) -> impl IntoView {
    let contact = describe_contact(&supplier);
    let note = supplier.note.clone();
    let edit_target = supplier.clone();
    let delete_target = supplier.clone();
    view! {
        <li class="card entity-card">
            <div class="entity-main">
                <span class="entity-name">{supplier.name}</span>
                <span class="entity-meta">{contact}</span>
                <span class="entity-meta">{note}</span>
            </div>
            <RowActions
                on_edit=Callback::new(move |()| open_edit.run(edit_target.clone()))
                on_delete=Callback::new(move |()| open_delete.run(delete_target.clone()))
            />
        </li>
    }
}

#[component]
fn SupplierEditor(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<Supplier>>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let editor = EditorState::new(open);
    let name = RwSignal::new(String::new());
    let phone = RwSignal::new(String::new());
    let address = RwSignal::new(String::new());
    let note = RwSignal::new(String::new());
    Effect::new(move |_| {
        if open.get() {
            let fields = editing
                .get_untracked()
                .map(|supplier| fields_of_supplier(&supplier))
                .unwrap_or_default();
            name.set(fields.name);
            phone.set(fields.phone);
            address.set(fields.address);
            note.set(fields.note);
            editor.error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let fields = SupplierFields {
            name: name.get_untracked(),
            phone: phone.get_untracked(),
            address: address.get_untracked(),
            note: note.get_untracked(),
        };
        let form = match fields_to_form(&fields) {
            Ok(form) => form,
            Err(problem) => return editor.reject(problem),
        };
        save_entity_then(
            editor,
            SaveRequest {
                api,
                toast,
                paths: SUPPLIER_PATHS,
                editing_id: editing.get_untracked().map(|supplier| supplier.id),
                saved_message: format!("Đã lưu nhà cung cấp {}", form.name),
                form,
            },
            move || on_saved.run(()),
        );
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label="Tên nhà cung cấp*">
                <input
                    type="text"
                    name="name"
                    maxlength=MAX_SUPPLIER_NAME_CHARS
                    bind:value=name
                />
            </Field>
            <Field label="Số điện thoại">
                <input
                    type="tel"
                    name="phone"
                    autocomplete="off"
                    maxlength=MAX_SUPPLIER_PHONE_CHARS
                    bind:value=phone
                />
            </Field>
            <Field label="Địa chỉ">
                <input
                    type="text"
                    name="address"
                    maxlength=MAX_SUPPLIER_ADDRESS_CHARS
                    bind:value=address
                />
            </Field>
            <Field label="Ghi chú">
                <input type="text" name="note" maxlength=MAX_SUPPLIER_NOTE_CHARS bind:value=note />
            </Field>
            <EditorFooter editor submit_label="Lưu nhà cung cấp" />
        </form>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;

    use super::*;

    fn supplier(name: &str, phone: &str, address: &str) -> Supplier {
        Supplier {
            id: Id::from("sup-1"),
            name: name.to_owned(),
            phone: phone.to_owned(),
            address: address.to_owned(),
            note: String::new(),
            active: true,
        }
    }

    #[test]
    fn a_supplier_form_is_trimmed_and_needs_a_name() {
        let fields = |name: &str| SupplierFields {
            name: name.to_owned(),
            phone: String::from(" 0912 "),
            address: String::new(),
            note: String::from(" giao sáng "),
        };
        assert_eq!(
            fields_to_form(&fields("  Cô Lan ")),
            Ok(SupplierForm {
                name: String::from("Cô Lan"),
                phone: String::from("0912"),
                address: String::new(),
                note: String::from("giao sáng"),
            })
        );
        assert_eq!(
            fields_to_form(&fields("   ")),
            Err(String::from("Vui lòng nhập tên nhà cung cấp"))
        );
    }

    #[test]
    fn the_fields_of_a_supplier_read_back_into_the_same_form() {
        let found = supplier("Đại lý Bia", "0912", "Hà Nội");
        assert_eq!(
            fields_to_form(&fields_of_supplier(&found)),
            Ok(SupplierForm {
                name: String::from("Đại lý Bia"),
                phone: String::from("0912"),
                address: String::from("Hà Nội"),
                note: String::new(),
            })
        );
    }

    #[test]
    fn the_search_ignores_accents_and_case_and_reads_the_name_and_the_phone() {
        let list = [
            supplier("Đại lý Bia Hà Nội", "0912345678", ""),
            supplier("Cô Lan", "0987", ""),
        ];
        let names = |query: &str| {
            filter_suppliers(&list, query)
                .into_iter()
                .map(|supplier| supplier.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("dai LY"), vec!["Đại lý Bia Hà Nội"]);
        assert_eq!(names("0987"), vec!["Cô Lan"]);
        assert_eq!(names(""), vec!["Đại lý Bia Hà Nội", "Cô Lan"]);
        assert_eq!(names("xyz"), Vec::<String>::new());
    }

    #[test]
    fn the_contact_line_joins_what_is_filled_in() {
        assert_eq!(
            [
                describe_contact(&supplier("A", "0912", "Hà Nội")),
                describe_contact(&supplier("A", "", "Hà Nội")),
                describe_contact(&supplier("A", "0912", "")),
                describe_contact(&supplier("A", "", "")),
            ],
            ["SĐT 0912 · Hà Nội", "Hà Nội", "SĐT 0912", ""]
        );
    }

    #[test]
    fn the_delete_question_names_the_supplier_and_says_old_documents_keep_it() {
        assert_eq!(
            describe_delete_question(&supplier("Cô Lan", "", "")),
            "Xóa nhà cung cấp Cô Lan?\nNhà cung cấp sẽ không còn trong danh sách; các phiếu nhập cũ vẫn giữ tên."
        );
    }
}
