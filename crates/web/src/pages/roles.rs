use std::collections::BTreeSet;

use bia_core::catalog::Role;
use bia_core::perm::{self, Permission};
use bia_core::staff::{RoleCodes, StaffChanges, StaffMember};
use bia_core::sync::{fill_path_id, paths};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{use_api, use_auth};
use crate::components::role_select::RoleSelect;
use crate::shell::{Banner, BannerKind};
use crate::sync::use_sync;
use crate::ui::{ChipOption, Chips, DataTable, RequirePerm, Sheet, ToastKind, use_toast};

const TAB_STAFF: &str = "staff";
const TAB_ROLES: &str = "roles";
const INHERIT_KEY: &str = "inherit";
const FLIP_KEY: &str = "flip";
const STAFF_PERMISSION_HEADERS: [&str; 5] =
    ["Họ tên", "Tài khoản", "Vai trò", "Quyền riêng", "Thao tác"];
const DIRECTOR_HINT: &str = "Giám đốc luôn có đủ mọi quyền, không đổi được.";
const FOLLOWS_ROLE_TEXT: &str = "Theo vai trò";

#[derive(Clone, Debug, PartialEq, Eq)]
struct PermissionGroup {
    key: String,
    title: String,
    items: Vec<Permission>,
}

fn group_permissions(permissions: &[Permission]) -> Vec<PermissionGroup> {
    let mut groups: Vec<PermissionGroup> = Vec::new();
    for permission in permissions {
        match groups
            .iter_mut()
            .find(|group| group.key == permission.group_key)
        {
            Some(group) => group.items.push(permission.clone()),
            None => groups.push(PermissionGroup {
                key: permission.group_key.clone(),
                title: permission.group_title.clone(),
                items: vec![permission.clone()],
            }),
        }
    }
    groups
}

fn set_membership(codes: &mut BTreeSet<String>, code: &str, is_member: bool) {
    if is_member {
        codes.insert(code.to_owned());
    } else {
        codes.remove(code);
    }
}

fn find_flipped_codes(role: &Role, member: &StaffMember) -> BTreeSet<String> {
    role.codes
        .iter()
        .chain(&member.extra)
        .chain(&member.denied)
        .filter(|code| {
            let has_by_role = role.codes.contains(code);
            let has_now =
                (has_by_role || member.extra.contains(code)) && !member.denied.contains(code);
            has_now != has_by_role
        })
        .cloned()
        .collect()
}

fn split_overrides(role: &Role, flipped: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    flipped
        .iter()
        .cloned()
        .partition(|code| !role.codes.contains(code))
}

fn describe_overrides(member: &StaffMember) -> String {
    let mut parts = Vec::new();
    if !member.extra.is_empty() {
        parts.push(format!("Thêm {}", member.extra.len()));
    }
    if !member.denied.is_empty() {
        parts.push(format!("Bớt {}", member.denied.len()));
    }
    if parts.is_empty() {
        return FOLLOWS_ROLE_TEXT.to_owned();
    }
    parts.join(" · ")
}

fn describe_override_choice(has_by_role: bool, is_flipped: bool) -> &'static str {
    match (has_by_role, is_flipped) {
        (true, false) => "Theo vai trò (có)",
        (false, false) => "Theo vai trò (không)",
        (true, true) => "Bớt quyền",
        (false, true) => "Thêm quyền",
    }
}

#[component]
pub fn RolesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_PHANQUYEN>
            <RolesAndPermissions />
        </RequirePerm>
    }
}

#[component]
fn RolesAndPermissions() -> impl IntoView {
    let api = use_api();
    let permissions = LocalResource::new(move || async move {
        api.get::<Vec<Permission>>(paths::ADMIN_PERMISSIONS).await
    });
    view! {
        <section class="roles-page">
            <header class="page-header">
                <h1>"Phân quyền"</h1>
            </header>
            {move || match permissions.get() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được danh sách quyền: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(permissions)) => {
                    view! { <RolesTabs groups=group_permissions(&permissions) /> }.into_any()
                }
            }}
        </section>
    }
}

#[component]
fn RolesTabs(groups: Vec<PermissionGroup>) -> impl IntoView {
    let auth = use_auth();
    let can_manage_staff = auth.can(perm::NHANVIEN_XEM) && auth.can(perm::NHANVIEN_SUA);
    let mut tab_options = Vec::new();
    if can_manage_staff {
        tab_options.push(ChipOption {
            key: TAB_STAFF.to_owned(),
            label: String::from("Nhân viên"),
            count: None,
        });
    }
    tab_options.push(ChipOption {
        key: TAB_ROLES.to_owned(),
        label: String::from("Vai trò"),
        count: None,
    });
    let tab = RwSignal::new(tab_options[0].key.clone());
    view! {
        <Chips options=Signal::stored(tab_options) selected=tab />
        {move || {
            if tab.with(|tab| tab == TAB_STAFF) {
                view! { <StaffPermissions groups=groups.clone() /> }.into_any()
            } else {
                view! { <RolePermissions groups=groups.clone() /> }.into_any()
            }
        }}
    }
}

#[component]
fn PermissionGroups(
    groups: Vec<PermissionGroup>,
    row: Callback<Permission, AnyView>,
) -> impl IntoView {
    groups
        .into_iter()
        .map(|group| {
            let rows = group
                .items
                .into_iter()
                .map(|permission| row.run(permission))
                .collect_view();
            view! {
                <section class="permission-group">
                    <h3 class="section-title">{group.title}</h3>
                    <ul class="permission-list">{rows}</ul>
                </section>
            }
        })
        .collect_view()
}

#[component]
fn PermissionTitle(permission: Permission) -> impl IntoView {
    let danger = permission
        .dangerous
        .then(|| view! { <span class="badge badge-danger">"Nguy hiểm"</span> });
    view! {
        <span class="permission-title">{permission.title}</span>
        {danger}
    }
}

#[component]
fn RolePermissions(groups: Vec<PermissionGroup>) -> impl IntoView {
    let sync = use_sync();
    let selected = RwSignal::new(String::new());
    let chips = Memo::new(move |_| {
        sync.catalog.with(|catalog| {
            catalog
                .roles
                .iter()
                .map(|role| ChipOption {
                    key: role.id.to_string(),
                    label: role.name.clone(),
                    count: None,
                })
                .collect::<Vec<_>>()
        })
    });
    Effect::new(move |_| {
        if selected.with(String::is_empty)
            && let Some(first) = chips.with(|chips| chips.first().map(|chip| chip.key.clone()))
        {
            selected.set(first);
        }
    });
    let role = Memo::new(move |_| {
        let key = selected.get();
        sync.catalog.with(|catalog| {
            catalog
                .roles
                .iter()
                .find(|role| role.id.as_str() == key)
                .cloned()
        })
    });
    view! {
        <Chips options=chips selected />
        {move || {
            role.get().map(|role| view! { <RoleMatrix role groups=groups.clone() /> })
        }}
    }
}

#[component]
fn RoleMatrix(role: Role, groups: Vec<PermissionGroup>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let is_director = role.is_director;
    let enabled = RwSignal::new(role.codes.iter().cloned().collect::<BTreeSet<String>>());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let role_id = role.id.clone();
    let save = move |_| {
        let request = RoleCodes {
            codes: enabled.with_untracked(|codes| codes.iter().cloned().collect()),
        };
        let path = fill_path_id(paths::ADMIN_ROLE, &role_id);
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api.put::<_, Role>(&path, &request).await {
                Ok(saved) => toast.show(
                    format!("Đã lưu quyền của vai trò {}", saved.name),
                    ToastKind::Success,
                ),
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    let row = Callback::new(move |permission: Permission| {
        let code = permission.code.clone();
        let is_checked = {
            let code = code.clone();
            move || is_director || enabled.with(|codes| codes.contains(&code))
        };
        view! {
            <li class="permission-row">
                <label class="checkbox-field">
                    <input
                        type="checkbox"
                        name=permission.code.clone()
                        prop:checked=is_checked
                        disabled=is_director
                        on:change=move |event| {
                            let is_on = event_target_checked(&event);
                            enabled.update(|codes| set_membership(codes, &code, is_on));
                        }
                    />
                    <PermissionTitle permission />
                </label>
            </li>
        }
        .into_any()
    });
    view! {
        <article class="card">
            {is_director.then(|| view! { <p class="settings-hint">{DIRECTOR_HINT}</p> })}
            <PermissionGroups groups row />
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button
                type="button"
                class="button button-primary"
                disabled=move || is_director || is_saving.get()
                on:click=save
            >
                "Lưu quyền của vai trò"
            </button>
        </article>
    }
}

#[component]
fn StaffPermissions(groups: Vec<PermissionGroup>) -> impl IntoView {
    let api = use_api();
    let members =
        LocalResource::new(
            move || async move { api.get::<Vec<StaffMember>>(paths::ADMIN_STAFF).await },
        );
    let target = RwSignal::new(None::<StaffMember>);
    let is_sheet_open = RwSignal::new(false);
    let reload = Callback::new(move |()| members.refetch());
    view! {
        {move || match members.get() {
            None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
            Some(Err(error)) => {
                let message = Some((
                    format!("Không tải được danh sách nhân viên: {error}"),
                    BannerKind::Error,
                ));
                view! { <Banner message=Signal::stored(message) /> }.into_any()
            }
            Some(Ok(members)) => {
                let rows = members
                    .into_iter()
                    .map(|member| {
                        view! { <StaffPermissionRow member target is_sheet_open on_role_saved=reload /> }
                    })
                    .collect_view();
                view! { <DataTable headers=STAFF_PERMISSION_HEADERS.to_vec()>{rows}</DataTable> }
                    .into_any()
            }
        }}
        <Sheet open=is_sheet_open title="Quyền riêng của nhân viên">
            <OverridesForm target is_open=is_sheet_open groups on_saved=reload />
        </Sheet>
    }
}

#[component]
fn StaffPermissionRow(
    member: StaffMember,
    target: RwSignal<Option<StaffMember>>,
    is_sheet_open: RwSignal<bool>,
    on_role_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let original_role = member.role_id.to_string();
    let role_id = RwSignal::new(original_role.clone());
    let is_saving = RwSignal::new(false);
    let staff_id = member.id.clone();
    Effect::new(move |_| {
        let chosen = role_id.get();
        if chosen.is_empty() || chosen == original_role {
            return;
        }
        let changes = StaffChanges {
            role_id: Some(chosen.into()),
            ..StaffChanges::default()
        };
        let path = fill_path_id(paths::ADMIN_STAFF_ONE, &staff_id);
        is_saving.set(true);
        spawn_local(async move {
            match api.put::<_, StaffMember>(&path, &changes).await {
                Ok(saved) => toast.show(
                    format!("Đã đổi vai trò của {}", saved.name),
                    ToastKind::Success,
                ),
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
            is_saving.set(false);
            on_role_saved.run(());
        });
    });
    let overrides_text = describe_overrides(&member);
    let open_overrides = {
        let member = member.clone();
        move |_| {
            target.set(Some(member.clone()));
            is_sheet_open.set(true);
        }
    };
    view! {
        <tr>
            <td>{member.name.clone()}</td>
            <td>{member.account.clone()}</td>
            <td>
                <RoleSelect
                    selected=role_id
                    disabled=Signal::derive(move || {
                        is_saving.get() || !auth.can(perm::NHANVIEN_DOIVAITRO)
                    })
                />
            </td>
            <td>{overrides_text}</td>
            <td>
                <button type="button" class="button" on:click=open_overrides>
                    "Quyền riêng"
                </button>
            </td>
        </tr>
    }
}

#[component]
fn OverridesForm(
    target: RwSignal<Option<StaffMember>>,
    is_open: RwSignal<bool>,
    groups: Vec<PermissionGroup>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let sync = use_sync();
    let api = use_api();
    let toast = use_toast();
    let flipped = RwSignal::new(BTreeSet::<String>::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let role = Memo::new(move |_| {
        let role_id = target.with(|target| target.as_ref().map(|member| member.role_id.clone()))?;
        sync.catalog.with(|catalog| {
            catalog
                .roles
                .iter()
                .find(|role| role.id == role_id)
                .cloned()
        })
    });
    Effect::new(move |_| {
        if let (Some(member), Some(role)) = (target.get(), role.get()) {
            flipped.set(find_flipped_codes(&role, &member));
            error_message.set(None);
        }
    });
    let save = move |_| {
        let (Some(member), Some(role)) = (target.get_untracked(), role.get_untracked()) else {
            return;
        };
        let (extra, denied) = flipped.with_untracked(|flipped| split_overrides(&role, flipped));
        let changes = StaffChanges {
            extra: Some(extra),
            denied: Some(denied),
            ..StaffChanges::default()
        };
        let path = fill_path_id(paths::ADMIN_STAFF_ONE, &member.id);
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api.put::<_, StaffMember>(&path, &changes).await {
                Ok(saved) => {
                    toast.show(
                        format!("Đã lưu quyền riêng của {}", saved.name),
                        ToastKind::Success,
                    );
                    is_open.set(false);
                    on_saved.run(());
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    move || match role.get() {
        None => {
            view! { <p class="empty-state">"Không tìm thấy vai trò của nhân viên"</p> }.into_any()
        }
        Some(role) if role.is_director => {
            view! { <p class="settings-hint">{DIRECTOR_HINT}</p> }.into_any()
        }
        Some(role) => {
            let role_codes: BTreeSet<String> = role.codes.into_iter().collect();
            let row = Callback::new(move |permission: Permission| {
                let has_by_role = role_codes.contains(&permission.code);
                let code = permission.code.clone();
                let is_inherit_selected = {
                    let code = code.clone();
                    move || !flipped.with(|flipped| flipped.contains(&code))
                };
                let is_flip_selected = {
                    let code = code.clone();
                    move || flipped.with(|flipped| flipped.contains(&code))
                };
                view! {
                    <li class="permission-row">
                        <PermissionTitle permission />
                        <select
                            class="permission-select"
                            on:change=move |event| {
                                let is_flip = event_target_value(&event) == FLIP_KEY;
                                flipped.update(|flipped| set_membership(flipped, &code, is_flip));
                            }
                        >
                            <option value=INHERIT_KEY selected=is_inherit_selected>
                                {describe_override_choice(has_by_role, false)}
                            </option>
                            <option value=FLIP_KEY selected=is_flip_selected>
                                {describe_override_choice(has_by_role, true)}
                            </option>
                        </select>
                    </li>
                }
                .into_any()
            });
            view! {
                <PermissionGroups groups=groups.clone() row />
                {move || {
                    error_message
                        .get()
                        .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
                }}
                <button
                    type="button"
                    class="button button-primary button-block"
                    disabled=move || is_saving.get()
                    on:click=save
                >
                    "Lưu quyền riêng"
                </button>
            }
            .into_any()
        }
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;

    use super::*;

    fn permission(code: &str, group_key: &str, group_title: &str) -> Permission {
        Permission {
            code: code.to_owned(),
            group_key: group_key.to_owned(),
            group_title: group_title.to_owned(),
            title: format!("Quyền {code}"),
            dangerous: false,
        }
    }

    fn role_with(codes: &[&str]) -> Role {
        Role {
            id: Id::from("role-3"),
            name: String::from("Thu Ngân"),
            is_director: false,
            codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        }
    }

    fn member_with(extra: &[&str], denied: &[&str]) -> StaffMember {
        StaffMember {
            id: Id::from("staff-1"),
            account: String::from("thungan"),
            name: String::from("Thu ngân 1"),
            role_id: Id::from("role-3"),
            extra: extra.iter().map(|code| (*code).to_owned()).collect(),
            denied: denied.iter().map(|code| (*code).to_owned()).collect(),
            active: true,
        }
    }

    fn codes(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|code| (*code).to_owned()).collect()
    }

    fn texts(values: &[&str]) -> Vec<String> {
        values.iter().map(|code| (*code).to_owned()).collect()
    }

    #[test]
    fn permissions_are_grouped_by_key_in_the_order_they_first_appear() {
        let groups = group_permissions(&[
            permission("BANHANG.XEM", "BANHANG", "Bán hàng"),
            permission("DOANHTHU.XEM", "DOANHTHU", "Doanh thu"),
            permission("BANHANG.MOBAN", "BANHANG", "Bán hàng"),
        ]);
        assert_eq!(
            groups
                .iter()
                .map(|group| {
                    (
                        group.key.as_str(),
                        group
                            .items
                            .iter()
                            .map(|item| item.code.as_str())
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>(),
            vec![
                ("BANHANG", vec!["BANHANG.XEM", "BANHANG.MOBAN"]),
                ("DOANHTHU", vec!["DOANHTHU.XEM"]),
            ]
        );
    }

    #[test]
    fn set_membership_adds_and_removes_a_code() {
        let mut set = codes(&["A"]);
        set_membership(&mut set, "B", true);
        set_membership(&mut set, "A", false);
        assert_eq!(set, codes(&["B"]));
    }

    #[test]
    fn a_code_is_flipped_when_the_staff_differs_from_the_role() {
        assert_eq!(
            find_flipped_codes(
                &role_with(&["BANHANG.XEM", "BANHANG.TRADO"]),
                &member_with(&["BANHANG.GIAMGIA"], &["BANHANG.TRADO"])
            ),
            codes(&["BANHANG.GIAMGIA", "BANHANG.TRADO"])
        );
    }

    #[test]
    fn a_redundant_extra_or_denied_code_is_not_a_flip() {
        assert_eq!(
            find_flipped_codes(
                &role_with(&["BANHANG.XEM"]),
                &member_with(&["BANHANG.XEM"], &["BANHANG.GIAMGIA"])
            ),
            BTreeSet::new()
        );
    }

    #[test]
    fn a_flipped_code_the_role_has_is_denied_and_one_it_lacks_is_extra() {
        assert_eq!(
            split_overrides(
                &role_with(&["BANHANG.XEM", "BANHANG.TRADO"]),
                &codes(&["BANHANG.GIAMGIA", "BANHANG.TRADO"])
            ),
            (texts(&["BANHANG.GIAMGIA"]), texts(&["BANHANG.TRADO"]))
        );
    }

    #[test]
    fn flipping_what_a_staff_already_has_round_trips() {
        let role = role_with(&["BANHANG.XEM", "BANHANG.TRADO"]);
        let member = member_with(&["BANHANG.GIAMGIA"], &["BANHANG.TRADO"]);
        let (extra, denied) = split_overrides(&role, &find_flipped_codes(&role, &member));
        assert_eq!((extra, denied), (member.extra, member.denied));
    }

    #[test]
    fn the_overrides_are_counted_or_the_role_is_followed() {
        assert_eq!(
            [
                describe_overrides(&member_with(&[], &[])),
                describe_overrides(&member_with(&["A", "B"], &[])),
                describe_overrides(&member_with(&[], &["C"])),
                describe_overrides(&member_with(&["A"], &["C", "D"])),
            ],
            [
                String::from("Theo vai trò"),
                String::from("Thêm 2"),
                String::from("Bớt 1"),
                String::from("Thêm 1 · Bớt 2"),
            ]
        );
    }

    #[test]
    fn each_override_choice_says_what_it_does_to_the_role() {
        assert_eq!(
            [
                describe_override_choice(true, false),
                describe_override_choice(false, false),
                describe_override_choice(true, true),
                describe_override_choice(false, true),
            ],
            [
                "Theo vai trò (có)",
                "Theo vai trò (không)",
                "Bớt quyền",
                "Thêm quyền"
            ]
        );
    }
}
