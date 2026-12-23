use bia_core::catalog::MAX_CATALOG_NAME_CHARS;
use bia_core::ids::Id;
use bia_core::sync::fill_path_id;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use serde::Serialize;

use crate::api::use_api;
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RowActions, SaveRequest, delete_entity,
    require_name, save_entity,
};
use crate::ui::{ConfirmDialog, Field, Sheet, use_toast};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedItem {
    pub id: Id,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedRow {
    pub item: NamedItem,
    pub meta: String,
}

#[derive(Clone, Copy)]
pub struct NamedTexts {
    pub heading: &'static str,
    pub create_label: &'static str,
    pub edit_title: &'static str,
    pub name_label: &'static str,
    pub empty_text: &'static str,
    pub entity: &'static str,
    pub delete_hint: &'static str,
}

impl NamedTexts {
    fn describe_delete_question(&self, item: &NamedItem) -> String {
        format!("Xóa {} {}?\n{}", self.entity, item.name, self.delete_hint)
    }
}

#[component]
pub fn NamedSection<B>(
    texts: NamedTexts,
    paths: EntityPaths,
    #[prop(into)] rows: Signal<Vec<NamedRow>>,
    into_form: fn(String) -> B,
    #[prop(into)] can_change: Signal<bool>,
) -> impl IntoView
where
    B: Serialize + 'static,
{
    let api = use_api();
    let toast = use_toast();
    let selected = RwSignal::new(None::<NamedItem>);
    let is_create_open = RwSignal::new(false);
    let is_edit_open = RwSignal::new(false);
    let is_delete_open = RwSignal::new(false);
    let delete_message = Signal::derive(move || {
        selected.with(|item| {
            item.as_ref()
                .map(|item| texts.describe_delete_question(item))
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(item) = selected.get_untracked() else {
            return;
        };
        delete_entity(DeleteRequest {
            api,
            toast,
            path: fill_path_id(paths.item, &item.id),
            done_message: format!("Đã xóa {} {}", texts.entity, item.name),
        });
    });
    let open_edit = Callback::new(move |item: NamedItem| {
        selected.set(Some(item));
        is_edit_open.set(true);
    });
    let open_delete = Callback::new(move |item: NamedItem| {
        selected.set(Some(item));
        is_delete_open.set(true);
    });
    view! {
        <section class="named-section">
            <div class="section-toolbar">
                {(!texts.heading.is_empty())
                    .then(|| view! { <h2 class="section-title">{texts.heading}</h2> })}
                <Show when=move || can_change.get()>
                    <button
                        type="button"
                        class="button button-primary"
                        on:click=move |_| is_create_open.set(true)
                    >
                        {texts.create_label}
                    </button>
                </Show>
            </div>
            {move || {
                let rows = rows.get();
                if rows.is_empty() {
                    return view! { <p class="empty-state">{texts.empty_text}</p> }.into_any();
                }
                let cards = rows
                    .into_iter()
                    .map(|row| view! { <NamedCard row can_change open_edit open_delete /> })
                    .collect_view();
                view! { <ul class="entity-list">{cards}</ul> }.into_any()
            }}
            <Sheet open=is_create_open title=texts.create_label>
                <NameEditor
                    open=is_create_open
                    editing=Signal::stored(None::<NamedItem>)
                    paths
                    label=texts.name_label
                    into_form
                />
            </Sheet>
            <Sheet open=is_edit_open title=texts.edit_title>
                <NameEditor
                    open=is_edit_open
                    editing=selected
                    paths
                    label=texts.name_label
                    into_form
                />
            </Sheet>
            <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
        </section>
    }
}

#[component]
fn NamedCard(
    row: NamedRow,
    can_change: Signal<bool>,
    open_edit: Callback<NamedItem>,
    open_delete: Callback<NamedItem>,
) -> impl IntoView {
    let NamedRow { item, meta } = row;
    let edit_target = item.clone();
    let delete_target = item.clone();
    view! {
        <li class="card entity-card">
            <div class="entity-main">
                <span class="entity-name">{item.name}</span>
                <span class="entity-meta">{meta}</span>
            </div>
            <RowActions
                on_edit=Callback::new(move |()| open_edit.run(edit_target.clone()))
                on_delete=Callback::new(move |()| open_delete.run(delete_target.clone()))
                can_edit=can_change
                can_delete=can_change
            />
        </li>
    }
}

#[component]
fn NameEditor<B>(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<NamedItem>>,
    paths: EntityPaths,
    label: &'static str,
    into_form: fn(String) -> B,
) -> impl IntoView
where
    B: Serialize + 'static,
{
    let api = use_api();
    let toast = use_toast();
    let editor = EditorState::new(open);
    let name = RwSignal::new(String::new());
    Effect::new(move |_| {
        if open.get() {
            name.set(
                editing
                    .get_untracked()
                    .map(|item| item.name)
                    .unwrap_or_default(),
            );
            editor.error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let name = match require_name(label, &name.get_untracked()) {
            Ok(name) => name,
            Err(problem) => return editor.reject(problem),
        };
        save_entity(
            editor,
            SaveRequest {
                api,
                toast,
                paths,
                editing_id: editing.get_untracked().map(|item| item.id),
                saved_message: format!("Đã lưu {name}"),
                form: into_form(name),
            },
        );
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label=label>
                <input type="text" name="name" maxlength=MAX_CATALOG_NAME_CHARS bind:value=name />
            </Field>
            <EditorFooter editor submit_label="Lưu" />
        </form>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTS: NamedTexts = NamedTexts {
        heading: "",
        create_label: "Thêm loại bàn",
        edit_title: "Sửa loại bàn",
        name_label: "Tên loại bàn",
        empty_text: "Chưa có loại bàn nào",
        entity: "loại bàn",
        delete_hint: "Chỉ xóa được khi không còn bàn nào thuộc loại này.",
    };

    #[test]
    fn the_delete_question_names_the_entity_and_its_hint() {
        let item = NamedItem {
            id: Id::from("tt-1"),
            name: String::from("Pool"),
        };
        assert_eq!(
            TEXTS.describe_delete_question(&item),
            "Xóa loại bàn Pool?\nChỉ xóa được khi không còn bàn nào thuộc loại này."
        );
    }
}
