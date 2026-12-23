use bia_core::catalog::{MAX_PHOTO_BYTES, PHOTO_TOO_LARGE, Product};
use bia_core::ids::Id;
use bia_core::sync::{encode_url_component, fill_path_id, paths};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use serde::de::IgnoredAny;
use web_sys::{Event, File, HtmlInputElement, Url};

use crate::api::use_api;
use crate::components::icons::{Icon, IconKind};
use crate::download::create_object_url;
use crate::sync::use_sync;
use crate::ui::{ToastKind, use_toast};

const PHOTO_MIME: &str = "image/jpeg";
const ACCEPTED_TYPES: &str = "image/jpeg,image/png,image/webp";

// `v` makes a new photo a new address, so the browser and the service worker can keep each one.
fn build_photo_path(product_id: &Id, key: &str) -> String {
    format!(
        "{}?v={}",
        fill_path_id(paths::PRODUCT_PHOTO, product_id),
        encode_url_component(key)
    )
}

fn release_object_url(url: &str) {
    if Url::revoke_object_url(url).is_err() {
        leptos::logging::warn!("Cannot release the address of a product photo");
    }
}

// An `<img>` cannot send the sign-in header and its address must not carry the token, so the
// photo is fetched like any other request and shown from memory.
fn use_photo_url(path: Option<String>) -> RwSignal<Option<String>> {
    let api = use_api();
    let sync = use_sync();
    let shown_url = RwSignal::new(None::<String>);
    Effect::new(move |_| {
        // Tried at once for a photo this device kept, and again each time the server is back.
        sync.online.track();
        let Some(path) = path.clone() else {
            return;
        };
        if shown_url.with_untracked(Option::is_some) {
            return;
        }
        spawn_local(async move {
            let Ok(bytes) = api.get_bytes(&path).await else {
                return;
            };
            let Ok(url) = create_object_url(&bytes, PHOTO_MIME) else {
                return;
            };
            let is_still_missing = shown_url.try_with_untracked(Option::is_none) == Some(true);
            if is_still_missing {
                shown_url.set(Some(url));
            } else {
                release_object_url(&url);
            }
        });
    });
    on_cleanup(move || {
        if let Some(url) = shown_url.try_get_untracked().flatten() {
            release_object_url(&url);
        }
    });
    shown_url
}

#[component]
pub fn ProductPhoto(product_id: Id, photo: Option<String>) -> impl IntoView {
    let shown_url = use_photo_url(photo.map(|key| build_photo_path(&product_id, &key)));
    view! {
        <span class="product-photo">
            <Icon kind=IconKind::Cup />
            {move || shown_url.get().map(|url| view! { <img src=url alt="" /> })}
        </span>
    }
}

pub fn take_chosen_file(event: &Event) -> Option<File> {
    let input = event.target()?.dyn_into::<HtmlInputElement>().ok()?;
    let file = input.files()?.get(0);
    // Without this, choosing the same file again fires no change event.
    input.set_value("");
    file
}

#[component]
pub fn ProductPhotoEditor(product: Product) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let is_saving = RwSignal::new(false);
    let name = StoredValue::new(product.name);
    let product_id = StoredValue::new(product.id);
    let photo = Memo::new(move |_| {
        sync.catalog.with(|catalog| {
            product_id.with_value(|id| catalog.product(id).and_then(|found| found.photo.clone()))
        })
    });
    let path = move || product_id.with_value(|id| fill_path_id(paths::ADMIN_PRODUCT_PHOTO, id));
    let send = move |event: Event| {
        let Some(file) = take_chosen_file(&event) else {
            return;
        };
        if file.size() > MAX_PHOTO_BYTES as f64 {
            toast.show(PHOTO_TOO_LARGE.to_owned(), ToastKind::Error);
            return;
        }
        is_saving.set(true);
        spawn_local(async move {
            match api.put_file::<IgnoredAny>(&path(), file).await {
                Ok(_) => toast.show(
                    format!("Đã đổi ảnh món {}", name.get_value()),
                    ToastKind::Success,
                ),
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
            is_saving.set(false);
        });
    };
    let remove = move |_| {
        is_saving.set(true);
        spawn_local(async move {
            match api.delete::<IgnoredAny>(&path()).await {
                Ok(_) => toast.show(
                    format!("Đã xóa ảnh món {}", name.get_value()),
                    ToastKind::Success,
                ),
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
            is_saving.set(false);
        });
    };
    view! {
        <div class="photo-editor">
            {move || {
                view! { <ProductPhoto product_id=product_id.get_value() photo=photo.get() /> }
            }}
            <label class="button photo-editor-choose" class:is-busy=move || is_saving.get()>
                "Chọn ảnh"
                <input
                    type="file"
                    accept=ACCEPTED_TYPES
                    disabled=move || is_saving.get()
                    on:change=send
                />
            </label>
            <Show when=move || photo.with(Option::is_some)>
                <button
                    type="button"
                    class="button"
                    disabled=move || is_saving.get()
                    on:click=remove
                >
                    "Xóa ảnh"
                </button>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_photo_gets_a_new_address() {
        assert_eq!(
            build_photo_path(&Id::from("prd-1"), "key-2"),
            "/api/products/prd-1/photo?v=key-2"
        );
    }
}
