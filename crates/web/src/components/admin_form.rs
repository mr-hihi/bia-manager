use bia_core::ids::Id;
use bia_core::money::{MoneyTextProblem, Vnd, parse_vnd};
use bia_core::sync::fill_path_id;
use leptos::ev::Event;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Serialize;
use serde::de::IgnoredAny;

use crate::api::{ApiClient, ApiError};
use crate::ui::{Toast, ToastKind, use_toast};

pub const RUNNING_SESSION_PRICE_NOTE: &str = "Bàn đang chơi giữ giá cũ tới khi tắt.";

#[derive(Clone, Copy)]
pub struct EntityPaths {
    pub collection: &'static str,
    pub item: &'static str,
}

#[derive(Clone, Copy)]
pub struct EditorState {
    pub open: RwSignal<bool>,
    pub error_message: RwSignal<Option<String>>,
    pub is_saving: RwSignal<bool>,
}

impl EditorState {
    pub fn new(open: RwSignal<bool>) -> EditorState {
        EditorState {
            open,
            error_message: RwSignal::new(None),
            is_saving: RwSignal::new(false),
        }
    }

    pub fn reject(&self, problem: String) {
        self.error_message.set(Some(problem));
    }
}

pub struct SaveRequest<B> {
    pub api: ApiClient,
    pub toast: Toast,
    pub paths: EntityPaths,
    pub editing_id: Option<Id>,
    pub form: B,
    pub saved_message: String,
}

pub struct DeleteRequest {
    pub api: ApiClient,
    pub toast: Toast,
    pub path: String,
    pub done_message: String,
}

fn describe_missing(label: &str) -> String {
    format!("Vui lòng nhập {}", label.to_lowercase())
}

pub fn require_name(label: &str, text: &str) -> Result<String, String> {
    let name = text.trim();
    if name.is_empty() {
        return Err(describe_missing(label));
    }
    Ok(name.to_owned())
}

pub fn parse_whole_vnd(label: &str, text: &str) -> Result<Vnd, String> {
    parse_vnd(text).map_err(|problem| match problem {
        MoneyTextProblem::Empty => describe_missing(label),
        MoneyTextProblem::Negative => format!("{label} không được âm"),
        MoneyTextProblem::Unreadable => format!("{label} không hợp lệ"),
    })
}

pub fn parse_optional_vnd(label: &str, text: &str) -> Result<Option<Vnd>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse_whole_vnd(label, text).map(Some)
}

pub fn save_entity<B: Serialize + 'static>(editor: EditorState, request: SaveRequest<B>) {
    save_entity_then(editor, request, || {});
}

pub fn save_entity_then<B: Serialize + 'static>(
    editor: EditorState,
    request: SaveRequest<B>,
    on_saved: impl FnOnce() + 'static,
) {
    editor.error_message.set(None);
    editor.is_saving.set(true);
    spawn_local(async move {
        let SaveRequest {
            api,
            toast,
            paths,
            editing_id,
            form,
            saved_message,
        } = request;
        let saved = match &editing_id {
            Some(id) => {
                api.put::<_, IgnoredAny>(&fill_path_id(paths.item, id), &form)
                    .await
            }
            None => api.post::<_, IgnoredAny>(paths.collection, &form).await,
        };
        match saved {
            Ok(_) => {
                toast.show(saved_message, ToastKind::Success);
                editor.open.set(false);
                on_saved();
            }
            Err(error) => editor.reject(error.to_string()),
        }
        editor.is_saving.set(false);
    });
}

pub fn delete_entity(request: DeleteRequest) {
    delete_entity_then(request, || {});
}

pub fn delete_entity_then(request: DeleteRequest, on_done: impl FnOnce() + 'static) {
    spawn_local(async move {
        let DeleteRequest {
            api,
            toast,
            path,
            done_message,
        } = request;
        match api.delete::<IgnoredAny>(&path).await {
            Ok(_) => {
                toast.show(done_message, ToastKind::Success);
                on_done();
            }
            Err(error) => toast.show(error.to_string(), ToastKind::Error),
        }
    });
}

#[component]
pub fn EditorFooter(editor: EditorState, submit_label: &'static str) -> impl IntoView {
    view! {
        {move || {
            editor
                .error_message
                .get()
                .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
        }}
        <button
            type="submit"
            class="button button-primary button-block"
            disabled=move || editor.is_saving.get()
        >
            {submit_label}
        </button>
    }
}

#[component]
pub fn RowActions(
    on_edit: Callback<()>,
    on_delete: Callback<()>,
    #[prop(into, default = Signal::stored(true))] can_edit: Signal<bool>,
    #[prop(into, default = Signal::stored(true))] can_delete: Signal<bool>,
) -> impl IntoView {
    view! {
        <div class="row-actions">
            <Show when=move || can_edit.get()>
                <button type="button" class="button" on:click=move |_| on_edit.run(())>
                    "Sửa"
                </button>
            </Show>
            <Show when=move || can_delete.get()>
                <button type="button" class="button" on:click=move |_| on_delete.run(())>
                    "Xóa"
                </button>
            </Show>
        </div>
    }
}

#[component]
pub fn Switch(label: &'static str, name: &'static str, checked: RwSignal<bool>) -> impl IntoView {
    view! {
        <label class="checkbox-field">
            <input type="checkbox" name=name bind:checked=checked />
            <span>{label}</span>
        </label>
    }
}

#[component]
pub fn InstantSwitch<S, F>(
    label: &'static str,
    name: &'static str,
    enabled: bool,
    save: S,
    describe_saved: fn(bool) -> &'static str,
    describe_error: fn(&ApiError) -> String,
) -> impl IntoView
where
    S: Fn(bool) -> F + 'static,
    F: Future<Output = Result<bool, ApiError>> + 'static,
{
    let toast = use_toast();
    let is_enabled = RwSignal::new(enabled);
    let is_saving = RwSignal::new(false);
    let change = move |event: Event| {
        let wanted = event_target_checked(&event);
        is_enabled.set(wanted);
        is_saving.set(true);
        let saving = save(wanted);
        spawn_local(async move {
            match saving.await {
                Ok(saved) => {
                    is_enabled.set(saved);
                    toast.show(describe_saved(saved).to_owned(), ToastKind::Success);
                }
                Err(error) => {
                    is_enabled.set(!wanted);
                    toast.show(describe_error(&error), ToastKind::Error);
                }
            }
            is_saving.set(false);
        });
    };
    view! {
        <label class="checkbox-field">
            <input
                type="checkbox"
                name=name
                prop:checked=move || is_enabled.get()
                disabled=move || is_saving.get()
                on:change=change
            />
            <span>{label}</span>
        </label>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_and_an_empty_one_asks_for_the_field() {
        assert_eq!(
            [
                require_name("Tên bàn", "  Bàn 1 "),
                require_name("Tên bàn", "   "),
            ],
            [
                Ok(String::from("Bàn 1")),
                Err(String::from("Vui lòng nhập tên bàn")),
            ]
        );
    }

    #[test]
    fn a_price_reads_whole_dong_with_dot_comma_or_space_grouping() {
        assert_eq!(
            [
                "917",
                " 1.000 ",
                "1,000",
                "1 000",
                "12 500",
                "1,250,000",
                "0"
            ]
            .map(|text| parse_whole_vnd("Giá", text)),
            [
                Ok(917),
                Ok(1_000),
                Ok(1_000),
                Ok(1_000),
                Ok(12_500),
                Ok(1_250_000),
                Ok(0)
            ]
        );
    }

    #[test]
    fn an_optional_price_may_stay_empty_but_a_filled_one_must_be_valid() {
        assert_eq!(
            ["", "  ", "5.000", "abc"].map(|text| parse_optional_vnd("Giá đặc biệt", text)),
            [
                Ok(None),
                Ok(None),
                Ok(Some(5_000)),
                Err(String::from("Giá đặc biệt không hợp lệ")),
            ]
        );
    }

    #[test]
    fn a_bad_price_names_the_field() {
        assert_eq!(
            [
                "",
                "  ",
                "abc",
                "9,5",
                "10.5",
                "1.00",
                "-5",
                "99999999999999999999"
            ]
            .map(|text| parse_whole_vnd("Giá mỗi phút", text)),
            [
                Err(String::from("Vui lòng nhập giá mỗi phút")),
                Err(String::from("Vui lòng nhập giá mỗi phút")),
                Err(String::from("Giá mỗi phút không hợp lệ")),
                Err(String::from("Giá mỗi phút không hợp lệ")),
                Err(String::from("Giá mỗi phút không hợp lệ")),
                Err(String::from("Giá mỗi phút không hợp lệ")),
                Err(String::from("Giá mỗi phút không được âm")),
                Err(String::from("Giá mỗi phút không hợp lệ")),
            ]
        );
    }
}
