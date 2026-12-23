use leptos::prelude::*;

use crate::sync::use_sync;

const NO_ROLE_KEY: &str = "";

#[component]
pub fn RoleSelect(
    selected: RwSignal<String>,
    #[prop(into, optional)] disabled: Signal<bool>,
) -> impl IntoView {
    let sync = use_sync();
    let role_options = move || {
        sync.catalog.with(|catalog| {
            catalog
                .roles
                .iter()
                .map(|role| {
                    let key = role.id.to_string();
                    let is_selected = {
                        let key = key.clone();
                        move || selected.with(|current| *current == key)
                    };
                    view! {
                        <option value=key selected=is_selected>
                            {role.name.clone()}
                        </option>
                    }
                })
                .collect_view()
        })
    };
    view! {
        <select
            name="role"
            disabled=move || disabled.get()
            on:change=move |event| selected.set(event_target_value(&event))
        >
            <option value=NO_ROLE_KEY selected=move || selected.with(String::is_empty)>
                "Chọn vai trò"
            </option>
            {role_options}
        </select>
    }
}
