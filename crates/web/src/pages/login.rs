use bia_core::auth::{LoginReply, LoginRequest};
use bia_core::sync::paths;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{use_api, use_auth};
use crate::sync::load_or_create_device_id;
use crate::ui::{Field, ToastKind, use_toast};

const CREDENTIALS_MISSING: &str = "Vui lòng nhập tài khoản và mật khẩu";

fn check_credentials(account: &str, password: &str) -> Result<(), &'static str> {
    if account.trim().is_empty() || password.is_empty() {
        return Err(CREDENTIALS_MISSING);
    }
    Ok(())
}

#[component]
pub fn LoginPage() -> impl IntoView {
    let auth = use_auth();
    let api = use_api();
    let toast = use_toast();
    let account = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_submitting = RwSignal::new(false);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        if let Err(problem) = check_credentials(&account.get_untracked(), &password.get_untracked())
        {
            error_message.set(Some(problem.to_owned()));
            return;
        }
        let request = LoginRequest {
            account: account.get_untracked(),
            password: password.get_untracked(),
            device_id: load_or_create_device_id(),
        };
        is_submitting.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api.post::<_, LoginReply>(paths::AUTH_LOGIN, &request).await {
                Ok(reply) => {
                    if let Err(error) = auth.set_session(reply.token, reply.me) {
                        toast.show(error.to_string(), ToastKind::Error);
                    }
                }
                Err(error) => {
                    error_message.set(Some(error.to_string()));
                    is_submitting.set(false);
                }
            }
        });
    };
    view! {
        <section class="auth-page">
            <form class="card auth-card" novalidate on:submit=submit>
                <h1 class="auth-title">"Đăng nhập"</h1>
                <Field label="Tài khoản">
                    <input type="text" name="account" autocomplete="username" required bind:value=account />
                </Field>
                <Field label="Mật khẩu">
                    <input
                        type="password"
                        name="password"
                        autocomplete="current-password"
                        required
                        bind:value=password
                    />
                </Field>
                {move || {
                    error_message
                        .get()
                        .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
                }}
                <button
                    type="submit"
                    class="button button-primary button-block"
                    disabled=move || is_submitting.get()
                >
                    "Đăng nhập"
                </button>
            </form>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_account_or_an_empty_password_is_refused_before_the_request() {
        assert_eq!(
            [("", "viet1234"), ("  ", "viet1234"), ("chuquan", "")]
                .map(|(account, password)| check_credentials(account, password)),
            [Err(CREDENTIALS_MISSING); 3]
        );
    }

    #[test]
    fn an_account_with_a_password_passes_to_the_server() {
        assert_eq!(check_credentials("chuquan", "viet1234"), Ok(()));
    }
}
