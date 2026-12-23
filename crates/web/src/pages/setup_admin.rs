use bia_core::auth::{LoginReply, MIN_PASSWORD_CHARS, SetupRequest};
use bia_core::sync::paths;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{use_api, use_auth};
use crate::app::routes;
use crate::components::admin_form::require_name;
use crate::pages::staff::check_password;
use crate::ui::{Field, ToastKind, use_toast};

const PASSWORD_MISMATCH: &str = "Hai lần nhập mật khẩu không khớp";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SetupForm {
    name: String,
    account: String,
    password: String,
    password_again: String,
}

fn build_setup_request(form: SetupForm) -> Result<SetupRequest, String> {
    require_name("Họ tên", &form.name)?;
    require_name("Tài khoản", &form.account)?;
    check_password(&form.password)?;
    if form.password != form.password_again {
        return Err(PASSWORD_MISMATCH.to_owned());
    }
    Ok(SetupRequest {
        name: form.name,
        account: form.account,
        password: form.password,
    })
}

#[component]
pub fn SetupAdminPage() -> impl IntoView {
    let auth = use_auth();
    let api = use_api();
    let toast = use_toast();
    let name = RwSignal::new(String::new());
    let account = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let password_again = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_submitting = RwSignal::new(false);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let form = SetupForm {
            name: name.get_untracked(),
            account: account.get_untracked(),
            password: password.get_untracked(),
            password_again: password_again.get_untracked(),
        };
        let request = match build_setup_request(form) {
            Ok(request) => request,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        is_submitting.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api.post::<_, LoginReply>(paths::AUTH_SETUP, &request).await {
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
                <h1 class="auth-title">"Tạo tài khoản giám đốc"</h1>
                <p class="auth-hint">"Lần đầu dùng: tạo tài khoản giám đốc để quản lý quán."</p>
                <Field label="Họ tên">
                    <input type="text" name="name" autocomplete="name" required bind:value=name />
                </Field>
                <Field label="Tài khoản">
                    <input type="text" name="account" autocomplete="username" required bind:value=account />
                </Field>
                <Field label="Mật khẩu">
                    <input
                        type="password"
                        name="password"
                        autocomplete="new-password"
                        required
                        minlength=MIN_PASSWORD_CHARS
                        bind:value=password
                    />
                </Field>
                <Field label="Nhập lại mật khẩu">
                    <input
                        type="password"
                        name="password_again"
                        autocomplete="new-password"
                        required
                        minlength=MIN_PASSWORD_CHARS
                        bind:value=password_again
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
                    "Tạo tài khoản"
                </button>
                <a class="auth-link" href=routes::LOGIN>
                    "Đã có tài khoản? Đăng nhập"
                </a>
            </form>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled_form(password_again: &str) -> SetupForm {
        SetupForm {
            name: String::from("Chủ quán"),
            account: String::from("chuquan"),
            password: String::from("viet1234"),
            password_again: password_again.to_owned(),
        }
    }

    fn request_fields(request: SetupRequest) -> (String, String, String) {
        (request.name, request.account, request.password)
    }

    #[test]
    fn matching_passwords_build_the_setup_request() {
        assert_eq!(
            build_setup_request(filled_form("viet1234")).map(request_fields),
            Ok((
                String::from("Chủ quán"),
                String::from("chuquan"),
                String::from("viet1234")
            ))
        );
    }

    #[test]
    fn different_passwords_are_refused_before_the_request() {
        assert_eq!(
            build_setup_request(filled_form("viet12345")).map(request_fields),
            Err(PASSWORD_MISMATCH.to_owned())
        );
    }

    #[test]
    fn a_blank_name_or_account_is_refused_with_the_app_wording() {
        let blank_name = SetupForm {
            name: String::from("  "),
            ..filled_form("viet1234")
        };
        let blank_account = SetupForm {
            account: String::new(),
            ..filled_form("viet1234")
        };
        assert_eq!(
            [blank_name, blank_account].map(|form| build_setup_request(form).map(request_fields)),
            [
                Err(String::from("Vui lòng nhập họ tên")),
                Err(String::from("Vui lòng nhập tài khoản"))
            ]
        );
    }

    #[test]
    fn a_short_password_is_refused_with_the_app_wording() {
        let form = SetupForm {
            password: String::from("abc"),
            password_again: String::from("abc"),
            ..filled_form("viet1234")
        };
        assert_eq!(
            build_setup_request(form).map(request_fields),
            Err(format!(
                "Mật khẩu phải có ít nhất {MIN_PASSWORD_CHARS} ký tự"
            ))
        );
    }
}
