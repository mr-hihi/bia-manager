use leptos::prelude::*;

use crate::api::ApiError;
use crate::shell::{Banner, BannerKind};
use crate::sync::use_sync;

pub const OFFLINE_REPORT_TEXT: &str = "Cần kết nối máy tính để xem báo cáo";
pub const OFFLINE_INVENTORY_TEXT: &str = "Cần kết nối máy tính để xem và sửa kho";
pub const COUNTER_PC_OFF_TEXT: &str = "Cần máy tính ở quầy đang bật";

/// Words the failure of something only the counter PC can do.
pub fn describe_counter_error(error: &ApiError) -> String {
    match error {
        ApiError::Network => COUNTER_PC_OFF_TEXT.to_owned(),
        ApiError::Http { message, .. } => message.clone(),
    }
}

pub fn render_load_state<T>(
    state: Option<Result<T, ApiError>>,
    error_prefix: &str,
    render: impl FnOnce(T) -> AnyView,
) -> AnyView {
    match state {
        None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
        Some(Err(error)) => {
            let message = Some((format!("{error_prefix}: {error}"), BannerKind::Error));
            view! { <Banner message=Signal::stored(message) /> }.into_any()
        }
        Some(Ok(loaded)) => render(loaded),
    }
}

pub const SERVER_ONLY_ADD_TEXT: &str = "Cần kết nối máy tính để thêm hoặc tạo phiếu kho";

pub fn derive_is_server_unreachable<T: 'static>(
    list: LocalResource<Result<T, ApiError>>,
) -> Signal<bool> {
    let sync = use_sync();
    Signal::derive(move || {
        !sync.online.get() || list.with(|state| is_network_failure(state.as_ref()))
    })
}

fn is_network_failure<T>(state: Option<&Result<T, ApiError>>) -> bool {
    matches!(state, Some(Err(ApiError::Network)))
}

/// Lets a page load again by itself once the counter PC answers. The event stream can outlive the
/// network it runs on, so `online` may never have turned off when a request of the page is lost.
pub fn recheck_connection_when_lost<T: 'static>(loaded: LocalResource<Result<T, ApiError>>) {
    let sync = use_sync();
    Effect::new(move |_| {
        if loaded.with(|state| is_network_failure(state.as_ref())) {
            sync.recheck_connection();
        }
    });
}

#[component]
pub fn ServerOnlyNote(#[prop(into)] is_unreachable: Signal<bool>) -> impl IntoView {
    view! {
        <Show when=move || is_unreachable.get()>
            <span class="server-only-note" role="status">
                {SERVER_ONLY_ADD_TEXT}
            </span>
        </Show>
    }
}

fn render_offline(text: &'static str) -> AnyView {
    view! { <p class="empty-state">{text}</p> }.into_any()
}

pub fn render_online_state<T>(
    offline_text: &'static str,
    state: Option<Result<T, ApiError>>,
    error_prefix: &str,
    render: impl FnOnce(T) -> AnyView,
) -> AnyView {
    match state {
        Some(Err(ApiError::Network)) => render_offline(offline_text),
        other => render_load_state(other, error_prefix, render),
    }
}

pub fn render_report_state<T>(
    state: Option<Result<T, ApiError>>,
    error_prefix: &str,
    render: impl FnOnce(T) -> AnyView,
) -> AnyView {
    render_online_state(OFFLINE_REPORT_TEXT, state, error_prefix, render)
}

#[component]
pub fn OnlineOnly(
    children: ChildrenFn,
    #[prop(default = OFFLINE_REPORT_TEXT)] text: &'static str,
) -> impl IntoView {
    let sync = use_sync();
    move || {
        if sync.online.get() {
            children().into_any()
        } else {
            render_offline(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_connection_asks_for_the_counter_pc_and_a_refusal_keeps_its_message() {
        let refused = ApiError::Http {
            status: 409,
            code: String::from("drawer_holder"),
            message: String::from("Bạn đang giữ két"),
        };
        assert_eq!(
            [ApiError::Network, refused].map(|error| describe_counter_error(&error)),
            ["Cần máy tính ở quầy đang bật", "Bạn đang giữ két"]
        );
    }

    #[test]
    fn only_a_lost_connection_marks_the_server_unreachable() {
        let lost: Result<u8, ApiError> = Err(ApiError::Network);
        let refused: Result<u8, ApiError> = Err(ApiError::Http {
            status: 403,
            code: String::from("forbidden"),
            message: String::from("Không đủ quyền"),
        });
        let loaded: Result<u8, ApiError> = Ok(1);
        assert_eq!(
            [
                is_network_failure(Some(&lost)),
                is_network_failure(Some(&refused)),
                is_network_failure(Some(&loaded)),
                is_network_failure::<u8>(None),
            ],
            [true, false, false, false]
        );
    }
}
