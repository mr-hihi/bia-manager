use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::use_api;
use crate::download::{DownloadFile, save_file};
use crate::ui::{ToastKind, use_toast};

const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportFile {
    pub path: String,
    pub name: String,
}

#[component]
pub fn ExportButton(#[prop(into)] file: Signal<Option<ExportFile>>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let is_exporting = RwSignal::new(false);
    let export = move |_| {
        let Some(file) = file.get_untracked() else {
            return;
        };
        is_exporting.set(true);
        spawn_local(async move {
            match api.get_bytes(&file.path).await {
                Ok(bytes) => {
                    let download = DownloadFile {
                        name: &file.name,
                        mime: XLSX_MIME,
                        bytes: &bytes,
                    };
                    match save_file(&download) {
                        Ok(()) => toast.show(String::from("Đã tải file Excel"), ToastKind::Success),
                        Err(problem) => toast.show(problem, ToastKind::Error),
                    }
                }
                Err(error) => toast.show(
                    format!("Không xuất được file Excel: {error}"),
                    ToastKind::Error,
                ),
            }
            is_exporting.set(false);
        });
    };
    view! {
        <button
            type="button"
            class="button button-primary"
            disabled=move || is_exporting.get()
            on:click=export
        >
            "Xuất Excel"
        </button>
    }
}
