use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bia_core::auth::MIN_PASSWORD_CHARS;
use bia_core::catalog::Role;
use bia_core::ids::Id;
use bia_core::perm::{self, Permission};
use bia_core::staff::{NewStaffRequest, PasswordChange, StaffChanges, StaffMember};
use bia_core::sync::paths;
use rusqlite::{Connection, Transaction};

use super::authority::{Attempt, Authority, record_refusal, refuse};
use super::roles::{list_codes, normalize_known_codes};
use crate::app::{AppState, run_to_completion};
use crate::auth::{self, CurrentStaff};
use crate::catalog_change::{CatalogOutcome, commit_catalog_outcome};
use crate::error::{ApiError, ApiResult, codes};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::catalog;
use crate::store::staff::{self, NewStaff};

const MAX_ACCOUNT_CHARS: usize = 50;
const MAX_NAME_CHARS: usize = 100;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::ADMIN_STAFF, get(list_staff).post(post_staff))
        .route(paths::ADMIN_STAFF_ONE, put(put_staff))
        .route(paths::ADMIN_STAFF_PASSWORD, post(post_staff_password))
}

async fn list_staff(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<StaffMember>>> {
    actor.require(perm::NHANVIEN_XEM)?;
    let members = state.db.call(|conn| staff::find_members(conn)).await?;
    Ok(Json(members))
}

async fn post_staff(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(request): Json<NewStaffRequest>,
) -> ApiResult<(StatusCode, Json<StaffMember>)> {
    actor.require(perm::NHANVIEN_THEM)?;
    let request = validate_new_staff(request)?;
    let creation = StaffCreation {
        password_hash: auth::hash_password(request.password).await?,
        actor,
        account: request.account,
        name: request.name,
        role_id: request.role_id,
        source: client.ip().to_string(),
    };
    let created = run_to_completion(add_staff(state, creation)).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn put_staff(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(staff_id): Path<Id>,
    Json(changes): Json<StaffChanges>,
) -> ApiResult<Json<StaffMember>> {
    require_permissions_to_change(&actor, &changes)?;
    let edit = StaffEdit {
        actor,
        staff_id,
        changes: validate_changes(changes)?,
        source: client.ip().to_string(),
    };
    run_to_completion(change_staff(state, edit)).await.map(Json)
}

async fn post_staff_password(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(staff_id): Path<Id>,
    Json(change): Json<PasswordChange>,
) -> ApiResult<StatusCode> {
    actor.require(perm::NHANVIEN_DOIMATKHAU)?;
    validate_password(&change.password)?;
    let reset = PasswordReset {
        password_hash: auth::hash_password(change.password).await?,
        actor,
        staff_id,
        source: client.ip().to_string(),
    };
    state
        .db
        .call(move |conn| reset_password(conn, reset))
        .await??;
    Ok(StatusCode::NO_CONTENT)
}

struct StaffCreation {
    actor: CurrentStaff,
    account: String,
    name: String,
    password_hash: String,
    role_id: Id,
    source: String,
}

struct StaffEdit {
    actor: CurrentStaff,
    staff_id: Id,
    changes: StaffChanges,
    source: String,
}

struct PasswordReset {
    actor: CurrentStaff,
    staff_id: Id,
    password_hash: String,
    source: String,
}

fn staff_attempt(
    actor: &CurrentStaff,
    source: &str,
    record_id: String,
    description: String,
) -> Attempt {
    Attempt {
        actor_id: actor.id.clone(),
        table_name: tables::STAFF,
        record_id,
        description,
        source: source.to_owned(),
    }
}

fn reset_password(conn: &mut Connection, reset: PasswordReset) -> ApiResult<ApiResult<()>> {
    let tx = conn.transaction()?;
    let member = staff::find_member(&tx, &reset.staff_id)?.ok_or_else(staff_not_found)?;
    let role = find_role_held_by(&tx, &member)?;
    let authority = Authority::load(&tx, &reset.actor)?;
    if let Err(refusal) = authority.check_may_manage(&member, &role) {
        let attempt = staff_attempt(
            &reset.actor,
            &reset.source,
            reset.staff_id.to_string(),
            format!("Đổi mật khẩu {}", member.account),
        );
        record_refusal(&tx, attempt, &refusal)?;
        tx.commit()?;
        return Ok(Err(refusal));
    }
    staff::update_password_hash(&tx, &reset.staff_id, &reset.password_hash)?;
    staff::delete_tokens_of(&tx, &reset.staff_id)?;
    audit::record(
        &tx,
        &AuditEntry {
            actor_id: Some(reset.actor.id),
            action: actions::DATA_EDIT,
            table_name: tables::STAFF,
            record_id: reset.staff_id.to_string(),
            description: format!("Đổi mật khẩu {}", member.account),
            source: reset.source,
        },
    )?;
    tx.commit()?;
    Ok(Ok(()))
}

fn validate_new_staff(request: NewStaffRequest) -> ApiResult<NewStaffRequest> {
    let account = request.account.trim();
    let is_account_valid = !account.is_empty()
        && account.chars().count() <= MAX_ACCOUNT_CHARS
        && !account.chars().any(char::is_whitespace);
    if !is_account_valid {
        return Err(ApiError::invalid_input(
            "Tài khoản gồm 1 đến 50 ký tự, không có khoảng trắng",
        ));
    }
    validate_password(&request.password)?;
    Ok(NewStaffRequest {
        account: account.to_owned(),
        name: validate_name(&request.name)?,
        password: request.password,
        role_id: request.role_id,
    })
}

fn validate_changes(changes: StaffChanges) -> ApiResult<StaffChanges> {
    let name = changes.name.as_deref().map(validate_name).transpose()?;
    Ok(StaffChanges { name, ..changes })
}

fn validate_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(ApiError::invalid_input(
            "Vui lòng nhập họ tên, tối đa 100 ký tự",
        ));
    }
    Ok(name.to_owned())
}

fn validate_password(password: &str) -> ApiResult<()> {
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(ApiError::invalid_input(format!(
            "Mật khẩu phải có ít nhất {MIN_PASSWORD_CHARS} ký tự"
        )));
    }
    Ok(())
}

fn require_permissions_to_change(actor: &CurrentStaff, changes: &StaffChanges) -> ApiResult<()> {
    let is_overrides_only = changes.name.is_none()
        && changes.role_id.is_none()
        && changes.active.is_none()
        && (changes.extra.is_some() || changes.denied.is_some());
    if !is_overrides_only {
        actor.require(perm::NHANVIEN_SUA)?;
    }
    if changes.role_id.is_some() {
        actor.require(perm::NHANVIEN_DOIVAITRO)?;
    }
    if changes.extra.is_some() || changes.denied.is_some() {
        actor.require(perm::CAIDAT_PHANQUYEN)?;
    }
    if changes.active.is_some() {
        actor.require(perm::NHANVIEN_XOA)?;
    }
    Ok(())
}

async fn add_staff(state: AppState, creation: StaffCreation) -> ApiResult<StaffMember> {
    commit_catalog_outcome(&state, move |tx| {
        if staff::find_by_account(tx, &creation.account)?.is_some() {
            return Err(ApiError::conflict(
                codes::ACCOUNT_TAKEN,
                "Tài khoản này đã có người dùng",
            ));
        }
        let role = find_role_to_assign(tx, &creation.role_id)?;
        let authority = Authority::load(tx, &creation.actor)?;
        if let Err(refusal) = authority.check_may_create(&role) {
            let attempt = staff_attempt(
                &creation.actor,
                &creation.source,
                creation.account.clone(),
                format!("Tạo tài khoản {} (vai trò {})", creation.account, role.name),
            );
            return refuse(tx, attempt, refusal);
        }
        let staff_id = staff::create(
            tx,
            &NewStaff {
                account: creation.account.clone(),
                name: creation.name,
                password_hash: creation.password_hash,
                role_id: creation.role_id,
            },
        )?;
        audit::record(
            tx,
            &AuditEntry {
                actor_id: Some(creation.actor.id),
                action: actions::DATA_ADD,
                table_name: tables::STAFF,
                record_id: staff_id.to_string(),
                description: format!("Tạo tài khoản {} (vai trò {})", creation.account, role.name),
                source: creation.source,
            },
        )?;
        let created = staff::find_member(tx, &staff_id)?
            .ok_or_else(|| ApiError::internal(format!("Staff {staff_id} was not saved")))?;
        Ok(CatalogOutcome::Changed(created))
    })
    .await
}

async fn change_staff(state: AppState, edit: StaffEdit) -> ApiResult<StaffMember> {
    commit_catalog_outcome(&state, move |tx| edit_staff(tx, edit)).await
}

fn edit_staff(tx: &Transaction, edit: StaffEdit) -> ApiResult<CatalogOutcome<StaffMember>> {
    let current = staff::find_member(tx, &edit.staff_id)?.ok_or_else(staff_not_found)?;
    let current_role = find_role_held_by(tx, &current)?;
    let known = catalog::find_permissions(tx)?;
    let updated = apply_changes(&current, edit.changes, &known)?;
    let role = find_role_to_assign(tx, &updated.role_id)?;
    let authority = Authority::load(tx, &edit.actor)?;
    if let Err(refusal) = authority.check_may_edit(&current, &current_role, &updated, &role) {
        let attempt = staff_attempt(
            &edit.actor,
            &edit.source,
            current.id.to_string(),
            format!("Sửa nhân viên {}", current.account),
        );
        return refuse(tx, attempt, refusal);
    }
    if updated == current {
        return Ok(CatalogOutcome::Unchanged(updated));
    }
    let keeps_director_seat = updated.active && role.is_director;
    if !keeps_director_seat && staff::is_last_active_director(tx, &edit.staff_id)? {
        return Err(ApiError::conflict(
            codes::LAST_DIRECTOR,
            "Phải còn ít nhất một giám đốc đang hoạt động",
        ));
    }
    staff::update_member(tx, &updated)?;
    if current.active && !updated.active {
        staff::delete_tokens_of(tx, &updated.id)?;
    }
    let audit_of = |action: &'static str, description: String| AuditEntry {
        actor_id: Some(edit.actor.id.clone()),
        action,
        table_name: tables::STAFF,
        record_id: updated.id.to_string(),
        description,
        source: edit.source.clone(),
    };
    if let Some(description) = describe_profile_change(&current, &updated) {
        audit::record(tx, &audit_of(actions::DATA_EDIT, description))?;
    }
    if let Some(description) = describe_permission_change(&current, &updated, &role.name) {
        audit::record(tx, &audit_of(actions::ROLE_PERMISSION_CHANGE, description))?;
    }
    Ok(CatalogOutcome::Changed(updated))
}

fn find_role_to_assign(tx: &Transaction, role_id: &Id) -> ApiResult<Role> {
    catalog::find_role(tx, role_id)?.ok_or_else(|| ApiError::invalid_input("Vai trò không tồn tại"))
}

fn find_role_held_by(conn: &Connection, member: &StaffMember) -> ApiResult<Role> {
    catalog::find_role(conn, &member.role_id)?.ok_or_else(|| {
        ApiError::internal(format!(
            "Role {} of staff {} is missing",
            member.role_id, member.id
        ))
    })
}

fn apply_changes(
    current: &StaffMember,
    changes: StaffChanges,
    known: &[Permission],
) -> ApiResult<StaffMember> {
    Ok(StaffMember {
        id: current.id.clone(),
        account: current.account.clone(),
        name: changes.name.unwrap_or_else(|| current.name.clone()),
        role_id: changes.role_id.unwrap_or_else(|| current.role_id.clone()),
        extra: replace_codes(changes.extra, &current.extra, known)?,
        denied: replace_codes(changes.denied, &current.denied, known)?,
        active: changes.active.unwrap_or(current.active),
    })
}

fn replace_codes(
    sent: Option<Vec<String>>,
    current: &[String],
    known: &[Permission],
) -> ApiResult<Vec<String>> {
    match sent {
        Some(codes) => normalize_known_codes(codes, known),
        None => Ok(current.to_vec()),
    }
}

fn staff_not_found() -> ApiError {
    ApiError::not_found("Không tìm thấy nhân viên")
}

fn describe_profile_change(current: &StaffMember, updated: &StaffMember) -> Option<String> {
    let mut parts = Vec::new();
    if updated.name != current.name {
        parts.push(format!(
            "đổi tên \"{}\" → \"{}\"",
            current.name, updated.name
        ));
    }
    match (current.active, updated.active) {
        (true, false) => parts.push(String::from("khóa tài khoản")),
        (false, true) => parts.push(String::from("mở khóa tài khoản")),
        _ => {}
    }
    (!parts.is_empty()).then(|| format!("Sửa nhân viên {}: {}", updated.account, parts.join("; ")))
}

fn describe_permission_change(
    current: &StaffMember,
    updated: &StaffMember,
    role_name: &str,
) -> Option<String> {
    let mut parts = Vec::new();
    if updated.role_id != current.role_id {
        parts.push(format!("vai trò → {role_name}"));
    }
    if updated.extra != current.extra {
        parts.push(format!("quyền thêm: {}", list_codes(&updated.extra)));
    }
    if updated.denied != current.denied {
        parts.push(format!("quyền bớt: {}", list_codes(&updated.denied)));
    }
    (!parts.is_empty()).then(|| {
        format!(
            "Đổi quyền nhân viên {}: {}",
            updated.account,
            parts.join("; ")
        )
    })
}

#[cfg(test)]
mod tests {
    use bia_core::perm::PermSet;

    use super::*;

    fn cashier() -> StaffMember {
        StaffMember {
            id: Id::from("staff-1"),
            account: String::from("thungan"),
            name: String::from("Thu ngân"),
            role_id: Id::from("role-cashier"),
            extra: Vec::new(),
            denied: Vec::new(),
            active: true,
        }
    }

    fn known_permissions() -> Vec<Permission> {
        [perm::BANHANG_GIAMGIA, perm::BANHANG_TRADO]
            .map(|code| Permission {
                code: String::from(code),
                group_key: String::from("BANHANG"),
                group_title: String::from("Bán hàng"),
                title: String::from("Quyền"),
                dangerous: false,
            })
            .to_vec()
    }

    fn new_staff_request(account: &str, name: &str, password: &str) -> NewStaffRequest {
        NewStaffRequest {
            account: String::from(account),
            name: String::from(name),
            password: String::from(password),
            role_id: Id::from("role-cashier"),
        }
    }

    fn problem_of_new_staff(account: &str, name: &str, password: &str) -> Option<String> {
        validate_new_staff(new_staff_request(account, name, password))
            .err()
            .map(|error| error.message)
    }

    #[test]
    fn a_new_staff_is_tidied_before_it_is_saved() {
        let tidy = validate_new_staff(new_staff_request(" thungan ", " Thu ngân ", "matkhau1"))
            .map(|request| (request.account, request.name));
        assert_eq!(
            tidy,
            Ok((String::from("thungan"), String::from("Thu ngân")))
        );
    }

    #[test]
    fn an_account_is_one_word_of_at_most_fifty_characters() {
        let too_long = "a".repeat(51);
        assert_eq!(
            ["", "  ", "thu ngan", too_long.as_str()].map(|account| problem_of_new_staff(
                account,
                "Thu ngân",
                "matkhau1"
            )),
            [(); 4].map(|()| Some(String::from(
                "Tài khoản gồm 1 đến 50 ký tự, không có khoảng trắng"
            )))
        );
    }

    #[test]
    fn a_name_is_required_and_a_password_needs_six_characters() {
        assert_eq!(
            [
                problem_of_new_staff("thungan", "  ", "matkhau1"),
                problem_of_new_staff("thungan", "Thu ngân", "12345"),
            ],
            [
                Some(String::from("Vui lòng nhập họ tên, tối đa 100 ký tự")),
                Some(String::from("Mật khẩu phải có ít nhất 6 ký tự")),
            ]
        );
    }

    #[test]
    fn only_a_changed_name_is_checked_and_tidied() {
        assert_eq!(
            validate_changes(StaffChanges {
                name: Some(String::from("  Ca tối ")),
                ..StaffChanges::default()
            })
            .map(|changes| changes.name),
            Ok(Some(String::from("Ca tối")))
        );
        assert_eq!(
            validate_changes(StaffChanges {
                name: Some(String::from(" ")),
                ..StaffChanges::default()
            })
            .map_err(|error| error.status),
            Err(StatusCode::BAD_REQUEST)
        );
    }

    fn manager_holding(codes: &[&str]) -> CurrentStaff {
        let role = Role {
            id: Id::from("role-manager"),
            name: String::from("Quản lý"),
            is_director: false,
            codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        };
        CurrentStaff {
            id: Id::from("staff-2"),
            name: String::from("Quản lý"),
            perms: PermSet::from_role(&role, &[], &[]),
            token_hash: String::new(),
        }
    }

    fn status_of_changing(changes: &StaffChanges, held_codes: &[&str]) -> Result<(), StatusCode> {
        require_permissions_to_change(&manager_holding(held_codes), changes)
            .map_err(|error| error.status)
    }

    fn changing_role() -> StaffChanges {
        StaffChanges {
            role_id: Some(Id::from("role-2")),
            ..StaffChanges::default()
        }
    }

    fn changing_extra() -> StaffChanges {
        StaffChanges {
            extra: Some(Vec::new()),
            ..StaffChanges::default()
        }
    }

    fn changing_denied() -> StaffChanges {
        StaffChanges {
            denied: Some(Vec::new()),
            ..StaffChanges::default()
        }
    }

    fn locking() -> StaffChanges {
        StaffChanges {
            active: Some(false),
            ..StaffChanges::default()
        }
    }

    fn renaming_and_changing_extra() -> StaffChanges {
        StaffChanges {
            name: Some(String::from("Ca tối")),
            extra: Some(Vec::new()),
            ..StaffChanges::default()
        }
    }

    #[test]
    fn changing_the_role_needs_the_edit_and_change_role_permissions() {
        assert_eq!(
            [
                status_of_changing(
                    &changing_role(),
                    &[perm::NHANVIEN_SUA, perm::NHANVIEN_DOIVAITRO]
                ),
                status_of_changing(&changing_role(), &[perm::NHANVIEN_SUA]),
                status_of_changing(&changing_role(), &[perm::NHANVIEN_DOIVAITRO]),
            ],
            [
                Ok(()),
                Err(StatusCode::FORBIDDEN),
                Err(StatusCode::FORBIDDEN)
            ]
        );
    }

    #[test]
    fn changing_only_the_extra_or_denied_codes_needs_the_role_permission_matrix_alone() {
        assert_eq!(
            [
                status_of_changing(&changing_extra(), &[perm::CAIDAT_PHANQUYEN]),
                status_of_changing(&changing_denied(), &[perm::CAIDAT_PHANQUYEN]),
                status_of_changing(&changing_extra(), &[perm::NHANVIEN_SUA]),
                status_of_changing(&changing_denied(), &[perm::NHANVIEN_SUA]),
            ],
            [
                Ok(()),
                Ok(()),
                Err(StatusCode::FORBIDDEN),
                Err(StatusCode::FORBIDDEN)
            ]
        );
    }

    #[test]
    fn changing_the_extra_codes_together_with_the_name_needs_both_permissions() {
        assert_eq!(
            [
                status_of_changing(
                    &renaming_and_changing_extra(),
                    &[perm::NHANVIEN_SUA, perm::CAIDAT_PHANQUYEN]
                ),
                status_of_changing(&renaming_and_changing_extra(), &[perm::CAIDAT_PHANQUYEN]),
                status_of_changing(&renaming_and_changing_extra(), &[perm::NHANVIEN_SUA]),
            ],
            [
                Ok(()),
                Err(StatusCode::FORBIDDEN),
                Err(StatusCode::FORBIDDEN)
            ]
        );
    }

    #[test]
    fn locking_or_unlocking_needs_the_edit_and_delete_permissions() {
        assert_eq!(
            [
                status_of_changing(&locking(), &[perm::NHANVIEN_SUA, perm::NHANVIEN_XOA]),
                status_of_changing(&locking(), &[perm::NHANVIEN_SUA]),
                status_of_changing(&locking(), &[perm::NHANVIEN_XOA]),
            ],
            [
                Ok(()),
                Err(StatusCode::FORBIDDEN),
                Err(StatusCode::FORBIDDEN)
            ]
        );
    }

    #[test]
    fn a_name_only_or_empty_change_needs_the_edit_permission() {
        assert_eq!(
            [
                status_of_changing(&StaffChanges::default(), &[perm::NHANVIEN_SUA]),
                status_of_changing(&StaffChanges::default(), &[]),
            ],
            [Ok(()), Err(StatusCode::FORBIDDEN)]
        );
    }

    #[test]
    fn changes_replace_only_what_is_sent_and_sort_the_codes() {
        let updated = apply_changes(
            &cashier(),
            StaffChanges {
                extra: Some(vec![
                    String::from(perm::BANHANG_TRADO),
                    String::from(perm::BANHANG_GIAMGIA),
                ]),
                active: Some(false),
                ..StaffChanges::default()
            },
            &known_permissions(),
        );
        assert_eq!(
            updated,
            Ok(StaffMember {
                extra: vec![
                    String::from(perm::BANHANG_GIAMGIA),
                    String::from(perm::BANHANG_TRADO)
                ],
                active: false,
                ..cashier()
            })
        );
    }

    #[test]
    fn changes_with_an_unknown_code_are_refused() {
        let refused = apply_changes(
            &cashier(),
            StaffChanges {
                denied: Some(vec![String::from("NOPE.ONE")]),
                ..StaffChanges::default()
            },
            &known_permissions(),
        );
        assert_eq!(
            refused.map_err(|error| error.message),
            Err(String::from("Mã quyền không tồn tại: NOPE.ONE"))
        );
    }

    #[test]
    fn a_profile_change_names_the_old_and_new_name_and_the_lock() {
        let updated = StaffMember {
            name: String::from("Ca tối"),
            active: false,
            ..cashier()
        };
        assert_eq!(
            describe_profile_change(&cashier(), &updated),
            Some(String::from(
                "Sửa nhân viên thungan: đổi tên \"Thu ngân\" → \"Ca tối\"; khóa tài khoản"
            ))
        );
    }

    #[test]
    fn unlocking_is_described_as_such() {
        let locked = StaffMember {
            active: false,
            ..cashier()
        };
        assert_eq!(
            describe_profile_change(&locked, &cashier()),
            Some(String::from("Sửa nhân viên thungan: mở khóa tài khoản"))
        );
    }

    #[test]
    fn a_permission_change_names_the_new_role_and_the_override_lists() {
        let updated = StaffMember {
            role_id: Id::from("role-manager"),
            extra: vec![String::from(perm::BANHANG_GIAMGIA)],
            ..cashier()
        };
        assert_eq!(
            describe_permission_change(&cashier(), &updated, "Quản lý"),
            Some(String::from(
                "Đổi quyền nhân viên thungan: vai trò → Quản lý; quyền thêm: BANHANG.GIAMGIA"
            ))
        );
    }

    #[test]
    fn a_change_that_touches_neither_profile_nor_permissions_is_not_described() {
        assert_eq!(describe_profile_change(&cashier(), &cashier()), None);
        assert_eq!(
            describe_permission_change(&cashier(), &cashier(), "Thu ngân"),
            None
        );
    }
}
