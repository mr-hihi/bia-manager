use bia_core::sync::paths;
use bia_core::system::DataDir;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::use_api;
use crate::shell::{Banner, BannerKind};
use crate::ui::{ConfirmDialog, Field, ToastKind, use_toast};

const HINT_TEXT: &str = "Nhập đường dẫn đầy đủ của một thư mục mới hoặc đang trống trên máy tính ở quầy; thư mục chưa có thì chương trình tự tạo. Chỉ dùng ổ đĩa gắn vào máy tính này, không dùng ổ mạng hay thư mục Google Drive, OneDrive.";
const MOVING_TEXT: &str =
    "Đang chuyển dữ liệu, có thể mất vài phút. Đừng tắt máy tính hoặc rút ổ đĩa.";

fn build_question(path: &str) -> String {
    format!(
        "Chuyển toàn bộ dữ liệu của quán sang thư mục {path}? Bán hàng có thể chậm trong lúc chuyển. Bản dữ liệu cũ vẫn được giữ trong thư mục cũ, mục backups."
    )
}

#[component]
pub fn DataDirControl(data_dir: RwSignal<String>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let typed = RwSignal::new(String::new());
    let is_moving = RwSignal::new(false);
    let is_confirm_open = RwSignal::new(false);
    let ask = move |event: SubmitEvent| {
        event.prevent_default();
        is_confirm_open.set(true);
    };
    let move_data = Callback::new(move |()| {
        is_moving.set(true);
        spawn_local(async move {
            let request = DataDir {
                path: typed.get_untracked(),
            };
            match api
                .put_awaiting_copy::<_, DataDir>(paths::SYSTEM_DATA_DIR, &request)
                .await
            {
                Ok(moved) => {
                    toast.show(
                        format!("Đã chuyển dữ liệu sang {}", moved.path),
                        ToastKind::Success,
                    );
                    data_dir.set(moved.path);
                    typed.set(String::new());
                }
                Err(error) => toast.show(
                    format!("Không chuyển được dữ liệu: {error}"),
                    ToastKind::Error,
                ),
            }
            is_moving.set(false);
        });
    });
    let progress = Signal::derive(move || {
        is_moving
            .get()
            .then(|| (MOVING_TEXT.to_owned(), BannerKind::Info))
    });
    view! {
        <h2 class="section-title">"Nơi lưu dữ liệu"</h2>
        <article class="card">
            <Banner message=progress />
            <form novalidate on:submit=ask>
                <Field label="Thư mục mới">
                    <input
                        type="text"
                        name="data_dir"
                        placeholder="D:\\BiaManager"
                        autocomplete="off"
                        spellcheck="false"
                        bind:value=typed
                    />
                </Field>
                <p class="settings-hint">{HINT_TEXT}</p>
                <button
                    type="submit"
                    class="button"
                    disabled=move || {
                        is_moving.get() || typed.with(|path| path.trim().is_empty())
                    }
                >
                    "Chuyển dữ liệu"
                </button>
            </form>
        </article>
        <ConfirmDialog
            open=is_confirm_open
            message=Signal::derive(move || typed.with(|path| build_question(path.trim())))
            on_confirm=move_data
        />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_names_the_new_folder_and_where_the_old_data_stays() {
        let question = build_question(r"D:\BiaManager");
        assert!(question.contains(r"D:\BiaManager"));
        assert!(question.contains("backups"));
    }
}
