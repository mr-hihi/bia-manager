use leptos::prelude::*;

#[component]
pub fn Pager(page: RwSignal<u32>, page_count: u32) -> impl IntoView {
    let is_first = move || page.get() <= 1;
    let is_last = move || page.get() >= page_count;
    let has_pages = move || page_count > 1;
    view! {
        <Show when=has_pages>
            <nav class="pager" aria-label="Phân trang">
                <button
                    type="button"
                    class="button"
                    disabled=is_first
                    on:click=move |_| page.update(|current| *current = current.saturating_sub(1).max(1))
                >
                    "Trang trước"
                </button>
                <span class="pager-status">
                    {move || format!("Trang {} / {page_count}", page.get())}
                </span>
                <button
                    type="button"
                    class="button"
                    disabled=is_last
                    on:click=move |_| page.update(|current| *current += 1)
                >
                    "Trang sau"
                </button>
            </nav>
        </Show>
    }
}
