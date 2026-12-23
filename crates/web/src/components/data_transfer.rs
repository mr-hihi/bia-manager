use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use bia_core::sync::paths;
use leptos::ev::Event;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::IgnoredAny;
use web_sys::File;

use super::product_photo::take_chosen_file;
use crate::api::{use_api, use_auth};
use crate::app_update::reload_page;
use crate::download::{DownloadFile, save_file};
use crate::sync::use_sync;
use crate::ui::{ConfirmDialog, ToastKind, use_toast};

const DATA_FILE_MIME: &str = "application/vnd.sqlite3";
const ABOUT_TEXT: &str = "File chứa toàn bộ dữ liệu quán: hóa đơn, thực đơn, kho, khách hàng, nhân viên, lương và tài khoản đăng nhập. Hãy cất file ở nơi an toàn, không gửi cho người lạ.";
const IMPORT_QUESTION: &str = "Thay toàn bộ dữ liệu hiện tại bằng dữ liệu trong file? Chương trình tự giữ một bản dữ liệu cũ trong thư mục backups. Mọi người phải đăng nhập lại bằng tài khoản có trong file; file chưa có giám đốc thì dùng tài khoản của bạn.";

fn build_file_name(clock: &LocalClock, at: UtcMs) -> String {
    format!(
        "bia-du-lieu-{}-{}.db",
        clock.local_date(at).format("%Y%m%d"),
        clock.local_hm(at).replace(':', "")
    )
}

#[component]
pub fn DataTransfer() -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let sync = use_sync();
    let toast = use_toast();
    let is_busy = RwSignal::new(false);
    let is_confirm_open = RwSignal::new(false);
    let chosen = RwSignal::new_local(None::<File>);
    let export = move |_| {
        is_busy.set(true);
        spawn_local(async move {
            match api.get_data_file(paths::DATA_EXPORT).await {
                Ok(bytes) => {
                    let name = sync
                        .catalog
                        .with_untracked(|catalog| build_file_name(&catalog.clock(), sync.now()));
                    let file = DownloadFile {
                        name: &name,
                        mime: DATA_FILE_MIME,
                        bytes: &bytes,
                    };
                    match save_file(&file) {
                        Ok(()) => toast.show(format!("Đã tải {name}"), ToastKind::Success),
                        Err(problem) => toast.show(problem, ToastKind::Error),
                    }
                }
                Err(error) => toast.show(
                    format!("Không xuất được dữ liệu: {error}"),
                    ToastKind::Error,
                ),
            }
            is_busy.set(false);
        });
    };
    let choose = move |event: Event| {
        if let Some(file) = take_chosen_file(&event) {
            chosen.set(Some(file));
            is_confirm_open.set(true);
        }
    };
    let import = Callback::new(move |()| {
        let Some(file) = chosen.get_untracked() else {
            return;
        };
        is_busy.set(true);
        spawn_local(async move {
            match api
                .put_data_file::<IgnoredAny>(paths::DATA_IMPORT, file)
                .await
            {
                Ok(_) => {
                    auth.clear();
                    reload_page();
                }
                Err(error) => toast.show(
                    format!("Không nhập được dữ liệu: {error}"),
                    ToastKind::Error,
                ),
            }
            is_busy.set(false);
        });
    });
    view! {
        <h2 class="section-title">"Xuất / nhập toàn bộ dữ liệu"</h2>
        <article class="card data-transfer">
            <p>{ABOUT_TEXT}</p>
            <div class="data-transfer-actions">
                <button
                    type="button"
                    class="button button-primary"
                    disabled=move || is_busy.get()
                    on:click=export
                >
                    "Xuất dữ liệu"
                </button>
                <label class="button photo-editor-choose" class:is-busy=move || is_busy.get()>
                    "Nhập dữ liệu từ file"
                    <input
                        type="file"
                        name="data_file"
                        accept=".db"
                        disabled=move || is_busy.get()
                        on:change=choose
                    />
                </label>
            </div>
        </article>
        <ConfirmDialog
            open=is_confirm_open
            message=Signal::stored(IMPORT_QUESTION.to_owned())
            on_confirm=import
        />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_carries_the_club_date_and_time() {
        let at = UtcMs(5 * 60 * 60 * 1000);
        assert_eq!(
            build_file_name(&LocalClock::default(), at),
            "bia-du-lieu-19700101-1200.db"
        );
    }
}
