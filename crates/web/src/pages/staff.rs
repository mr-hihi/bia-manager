use bia_core::auth::MIN_PASSWORD_CHARS;
use bia_core::catalog::Catalog;
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::staff::{NewStaffRequest, PasswordChange, StaffChanges, StaffMember};
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{use_api, use_auth};
use crate::components::role_select::RoleSelect;
use crate::shell::{Banner, BannerKind};
use crate::sync::use_sync;
use crate::ui::{ConfirmDialog, DataTable, Field, RequirePerm, Sheet, ToastKind, use_toast};

const STAFF_HEADERS: [&str; 5] = ["Họ tên", "Tài khoản", "Vai trò", "Trạng thái", "Thao tác"];
const NAME_MISSING: &str = "Vui lòng nhập họ tên";
const ACCOUNT_MISSING: &str = "Vui lòng nhập tài khoản";
const ROLE_MISSING: &str = "Vui lòng chọn vai trò";
const UNKNOWN_ROLE_NAME: &str = "—";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct NewStaffForm {
    name: String,
    account: String,
    password: String,
    role_id: String,
}

pub(crate) fn check_password(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(format!(
            "Mật khẩu phải có ít nhất {MIN_PASSWORD_CHARS} ký tự"
        ));
    }
    Ok(())
}

fn form_to_new_staff(form: NewStaffForm) -> Result<NewStaffRequest, String> {
    let name = form.name.trim();
    if name.is_empty() {
        return Err(NAME_MISSING.to_owned());
    }
    let account = form.account.trim();
    if account.is_empty() {
        return Err(ACCOUNT_MISSING.to_owned());
    }
    check_password(&form.password)?;
    if form.role_id.is_empty() {
        return Err(ROLE_MISSING.to_owned());
    }
    Ok(NewStaffRequest {
        account: account.to_owned(),
        name: name.to_owned(),
        password: form.password,
        role_id: Id::from(form.role_id),
    })
}

fn build_changes(member: &StaffMember, name: &str, role_id: &str) -> StaffChanges {
    let name = name.trim();
    StaffChanges {
        name: (name != member.name).then(|| name.to_owned()),
        role_id: (role_id != member.role_id.as_str()).then(|| Id::from(role_id)),
        ..StaffChanges::default()
    }
}

fn find_role_name(catalog: &Catalog, role_id: &Id) -> String {
    catalog
        .roles
        .iter()
        .find(|role| &role.id == role_id)
        .map_or_else(|| UNKNOWN_ROLE_NAME.to_owned(), |role| role.name.clone())
}

fn describe_status(is_active: bool) -> &'static str {
    if is_active {
        "Đang hoạt động"
    } else {
        "Đã khóa"
    }
}

fn describe_lock_question(member: &StaffMember) -> String {
    if member.active {
        format!(
            "Khóa tài khoản {}?\nNgười này sẽ bị đăng xuất khỏi mọi thiết bị và không đăng nhập được nữa.",
            member.name
        )
    } else {
        format!("Mở khóa tài khoản {}?", member.name)
    }
}

#[derive(Clone, Copy)]
struct StaffDialogs {
    selected: RwSignal<Option<StaffMember>>,
    is_edit_open: RwSignal<bool>,
    is_password_open: RwSignal<bool>,
    is_lock_open: RwSignal<bool>,
}

impl StaffDialogs {
    fn new() -> StaffDialogs {
        StaffDialogs {
            selected: RwSignal::new(None),
            is_edit_open: RwSignal::new(false),
            is_password_open: RwSignal::new(false),
            is_lock_open: RwSignal::new(false),
        }
    }

    fn open(&self, member: &StaffMember, dialog: RwSignal<bool>) {
        self.selected.set(Some(member.clone()));
        dialog.set(true);
    }
}

#[component]
pub fn StaffPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::NHANVIEN_XEM>
            <StaffAccounts />
        </RequirePerm>
    }
}

#[component]
fn StaffAccounts() -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let members =
        LocalResource::new(
            move || async move { api.get::<Vec<StaffMember>>(paths::ADMIN_STAFF).await },
        );
    let dialogs = StaffDialogs::new();
    let is_create_open = RwSignal::new(false);
    let reload = Callback::new(move |()| members.refetch());
    view! {
        <section class="staff-page">
            <header class="page-header">
                <h1>"Tài khoản nhân viên"</h1>
                <Show when=move || auth.can(perm::NHANVIEN_THEM)>
                    <button
                        type="button"
                        class="button button-primary"
                        on:click=move |_| is_create_open.set(true)
                    >
                        "Thêm nhân viên"
                    </button>
                </Show>
            </header>
            {move || match members.get() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được danh sách nhân viên: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(members)) => view! { <StaffTable members dialogs /> }.into_any(),
            }}
            <Sheet open=is_create_open title="Thêm nhân viên">
                <CreateStaffForm open=is_create_open on_saved=reload />
            </Sheet>
            <Sheet open=dialogs.is_edit_open title="Sửa nhân viên">
                <EditStaffForm dialogs on_saved=reload />
            </Sheet>
            <Sheet open=dialogs.is_password_open title="Đổi mật khẩu">
                <PasswordForm dialogs />
            </Sheet>
            <LockDialog dialogs on_saved=reload />
        </section>
    }
}

#[component]
fn StaffTable(members: Vec<StaffMember>, dialogs: StaffDialogs) -> impl IntoView {
    let rows = members
        .into_iter()
        .map(|member| view! { <StaffRow member dialogs /> })
        .collect_view();
    view! { <DataTable headers=STAFF_HEADERS.to_vec()>{rows}</DataTable> }
}

#[component]
fn StaffRow(member: StaffMember, dialogs: StaffDialogs) -> impl IntoView {
    let auth = use_auth();
    let sync = use_sync();
    let role_name = {
        let role_id = member.role_id.clone();
        move || {
            sync.catalog
                .with(|catalog| find_role_name(catalog, &role_id))
        }
    };
    let edit_button = {
        let member = member.clone();
        move || {
            auth.can(perm::NHANVIEN_SUA).then(|| {
                let member = member.clone();
                view! {
                    <button
                        type="button"
                        class="button"
                        on:click=move |_| dialogs.open(&member, dialogs.is_edit_open)
                    >
                        "Sửa"
                    </button>
                }
            })
        }
    };
    let password_button = {
        let member = member.clone();
        move || {
            auth.can(perm::NHANVIEN_DOIMATKHAU).then(|| {
                let member = member.clone();
                view! {
                    <button
                        type="button"
                        class="button"
                        on:click=move |_| dialogs.open(&member, dialogs.is_password_open)
                    >
                        "Đổi mật khẩu"
                    </button>
                }
            })
        }
    };
    let lock_button = {
        let member = member.clone();
        move || {
            auth.can(perm::NHANVIEN_XOA).then(|| {
                let member = member.clone();
                let label = if member.active { "Khóa" } else { "Mở khóa" };
                view! {
                    <button
                        type="button"
                        class="button"
                        on:click=move |_| dialogs.open(&member, dialogs.is_lock_open)
                    >
                        {label}
                    </button>
                }
            })
        }
    };
    view! {
        <tr>
            <td>{member.name.clone()}</td>
            <td>{member.account.clone()}</td>
            <td>{role_name}</td>
            <td>{describe_status(member.active)}</td>
            <td>
                <div class="row-actions">{edit_button} {password_button} {lock_button}</div>
            </td>
        </tr>
    }
}

#[component]
fn CreateStaffForm(open: RwSignal<bool>, on_saved: Callback<()>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let name = RwSignal::new(String::new());
    let account = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let role_id = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let form = NewStaffForm {
            name: name.get_untracked(),
            account: account.get_untracked(),
            password: password.get_untracked(),
            role_id: role_id.get_untracked(),
        };
        let request = match form_to_new_staff(form) {
            Ok(request) => request,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api
                .post::<_, StaffMember>(paths::ADMIN_STAFF, &request)
                .await
            {
                Ok(created) => {
                    toast.show(
                        format!("Đã thêm nhân viên {}", created.name),
                        ToastKind::Success,
                    );
                    for field in [name, account, password, role_id] {
                        field.set(String::new());
                    }
                    open.set(false);
                    on_saved.run(());
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label="Họ tên">
                <input type="text" name="name" required bind:value=name />
            </Field>
            <Field label="Tài khoản đăng nhập">
                <input type="text" name="account" autocomplete="off" required bind:value=account />
            </Field>
            <Field label="Mật khẩu">
                <input
                    type="password"
                    name="password"
                    autocomplete="new-password"
                    required
                    bind:value=password
                />
            </Field>
            <Field label="Vai trò">
                <RoleSelect selected=role_id />
            </Field>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button
                type="submit"
                class="button button-primary button-block"
                disabled=move || is_saving.get()
            >
                "Thêm nhân viên"
            </button>
        </form>
    }
}

#[component]
fn EditStaffForm(dialogs: StaffDialogs, on_saved: Callback<()>) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let name = RwSignal::new(String::new());
    let role_id = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(member) = dialogs.selected.get() {
            name.set(member.name);
            role_id.set(member.role_id.to_string());
            error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let Some(member) = dialogs.selected.get_untracked() else {
            return;
        };
        if name.with_untracked(|name| name.trim().is_empty()) {
            error_message.set(Some(NAME_MISSING.to_owned()));
            return;
        }
        let changes = build_changes(&member, &name.get_untracked(), &role_id.get_untracked());
        if changes == StaffChanges::default() {
            dialogs.is_edit_open.set(false);
            return;
        }
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            let path = fill_path_id(paths::ADMIN_STAFF_ONE, &member.id);
            match api.put::<_, StaffMember>(&path, &changes).await {
                Ok(saved) => {
                    toast.show(
                        format!("Đã lưu nhân viên {}", saved.name),
                        ToastKind::Success,
                    );
                    dialogs.is_edit_open.set(false);
                    on_saved.run(());
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label="Họ tên">
                <input type="text" name="name" required bind:value=name />
            </Field>
            <Field label="Vai trò">
                <RoleSelect
                    selected=role_id
                    disabled=Signal::derive(move || !auth.can(perm::NHANVIEN_DOIVAITRO))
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
                disabled=move || is_saving.get()
            >
                "Lưu"
            </button>
        </form>
    }
}

#[component]
fn PasswordForm(dialogs: StaffDialogs) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let password = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    Effect::new(move |_| {
        if dialogs.selected.with(Option::is_some) {
            password.set(String::new());
            error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let Some(member) = dialogs.selected.get_untracked() else {
            return;
        };
        let change = PasswordChange {
            password: password.get_untracked(),
        };
        if let Err(problem) = check_password(&change.password) {
            error_message.set(Some(problem));
            return;
        }
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            let path = fill_path_id(paths::ADMIN_STAFF_PASSWORD, &member.id);
            match api.post::<_, ()>(&path, &change).await {
                Ok(()) => {
                    toast.show(
                        format!("Đã đổi mật khẩu của {}", member.name),
                        ToastKind::Success,
                    );
                    password.set(String::new());
                    dialogs.is_password_open.set(false);
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    view! {
        <form novalidate on:submit=submit>
            <p class="settings-hint">
                {move || {
                    dialogs
                        .selected
                        .with(|selected| {
                            selected
                                .as_ref()
                                .map(|member| {
                                    format!(
                                        "Đặt mật khẩu mới cho {}. Người này sẽ bị đăng xuất khỏi mọi thiết bị.",
                                        member.name,
                                    )
                                })
                        })
                }}
            </p>
            <Field label="Mật khẩu mới">
                <input
                    type="password"
                    name="new_password"
                    autocomplete="new-password"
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
                disabled=move || is_saving.get()
            >
                "Đổi mật khẩu"
            </button>
        </form>
    }
}

#[component]
fn LockDialog(dialogs: StaffDialogs, on_saved: Callback<()>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let message = Signal::derive(move || {
        dialogs.selected.with(|selected| {
            selected
                .as_ref()
                .map(describe_lock_question)
                .unwrap_or_default()
        })
    });
    let confirm = Callback::new(move |()| {
        let Some(member) = dialogs.selected.get_untracked() else {
            return;
        };
        spawn_local(async move {
            let changes = StaffChanges {
                active: Some(!member.active),
                ..StaffChanges::default()
            };
            let path = fill_path_id(paths::ADMIN_STAFF_ONE, &member.id);
            match api.put::<_, StaffMember>(&path, &changes).await {
                Ok(saved) => {
                    let text = if saved.active {
                        format!("Đã mở khóa {}", saved.name)
                    } else {
                        format!("Đã khóa {}", saved.name)
                    };
                    toast.show(text, ToastKind::Success);
                    on_saved.run(());
                }
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
        });
    });
    view! { <ConfirmDialog open=dialogs.is_lock_open message on_confirm=confirm /> }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member() -> StaffMember {
        StaffMember {
            id: Id::from("staff-1"),
            account: String::from("thungan"),
            name: String::from("Thu ngân 1"),
            role_id: Id::from("role-3"),
            extra: Vec::new(),
            denied: Vec::new(),
            active: true,
        }
    }

    fn filled_form() -> NewStaffForm {
        NewStaffForm {
            name: String::from(" Thu ngân 2 "),
            account: String::from(" thungan2 "),
            password: String::from("matkhau1"),
            role_id: String::from("role-3"),
        }
    }

    fn problem_of(form: NewStaffForm) -> Option<String> {
        form_to_new_staff(form).err()
    }

    #[test]
    fn a_filled_form_becomes_a_request_with_the_name_and_account_trimmed() {
        let request = form_to_new_staff(filled_form()).unwrap();
        assert_eq!(
            (
                request.name.as_str(),
                request.account.as_str(),
                request.password.as_str(),
                request.role_id
            ),
            ("Thu ngân 2", "thungan2", "matkhau1", Id::from("role-3"))
        );
    }

    #[test]
    fn each_missing_field_is_named_in_the_problem() {
        assert_eq!(
            [
                problem_of(NewStaffForm {
                    name: String::from("  "),
                    ..filled_form()
                }),
                problem_of(NewStaffForm {
                    account: String::new(),
                    ..filled_form()
                }),
                problem_of(NewStaffForm {
                    password: String::from("12345"),
                    ..filled_form()
                }),
                problem_of(NewStaffForm {
                    role_id: String::new(),
                    ..filled_form()
                }),
            ],
            [
                Some(String::from(NAME_MISSING)),
                Some(String::from(ACCOUNT_MISSING)),
                Some(String::from("Mật khẩu phải có ít nhất 6 ký tự")),
                Some(String::from(ROLE_MISSING)),
            ]
        );
    }

    #[test]
    fn only_the_fields_that_changed_are_sent() {
        assert_eq!(
            [
                build_changes(&member(), "Thu ngân 1", "role-3"),
                build_changes(&member(), " Ca tối ", "role-3"),
                build_changes(&member(), "Thu ngân 1", "role-2"),
            ],
            [
                StaffChanges::default(),
                StaffChanges {
                    name: Some(String::from("Ca tối")),
                    ..StaffChanges::default()
                },
                StaffChanges {
                    role_id: Some(Id::from("role-2")),
                    ..StaffChanges::default()
                },
            ]
        );
    }

    #[test]
    fn a_role_is_named_from_the_catalog_or_shown_as_unknown() {
        let catalog = bia_core::testkit::sample_catalog();
        assert_eq!(
            [
                find_role_name(&catalog, &Id::from(bia_core::testkit::ids::CASHIER_ROLE)),
                find_role_name(&catalog, &Id::from("role-404")),
            ],
            [String::from("Thu ngân"), String::from(UNKNOWN_ROLE_NAME)]
        );
    }

    #[test]
    fn the_status_and_the_lock_question_follow_whether_the_account_is_active() {
        let locked = StaffMember {
            active: false,
            ..member()
        };
        assert_eq!(
            [describe_status(true), describe_status(false)],
            ["Đang hoạt động", "Đã khóa"]
        );
        assert_eq!(
            [
                describe_lock_question(&member()),
                describe_lock_question(&locked)
            ],
            [
                String::from(
                    "Khóa tài khoản Thu ngân 1?\nNgười này sẽ bị đăng xuất khỏi mọi thiết bị và không đăng nhập được nữa."
                ),
                String::from("Mở khóa tài khoản Thu ngân 1?"),
            ]
        );
    }
}
