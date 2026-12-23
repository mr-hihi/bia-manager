use std::collections::BTreeSet;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::routing::{get, put};
use axum::{Json, Router};
use bia_core::catalog::Role;
use bia_core::ids::Id;
use bia_core::perm::{self, Permission};
use bia_core::staff::RoleCodes;
use bia_core::sync::paths;

use super::authority::{Attempt, Authority, refuse};
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::catalog_change::{CatalogOutcome, commit_catalog_outcome};
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::catalog;

const NO_CODES: &str = "(không)";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::ADMIN_ROLES, get(list_roles))
        .route(paths::ADMIN_ROLE, put(put_role))
        .route(paths::ADMIN_PERMISSIONS, get(list_permissions))
}

pub(super) fn normalize_known_codes(
    codes: Vec<String>,
    known: &[Permission],
) -> ApiResult<Vec<String>> {
    let unknown: Vec<&str> = codes
        .iter()
        .map(String::as_str)
        .filter(|code| known.iter().all(|permission| permission.code != *code))
        .collect();
    if !unknown.is_empty() {
        return Err(ApiError::invalid_input(format!(
            "Mã quyền không tồn tại: {}",
            unknown.join(", ")
        )));
    }
    let unique: BTreeSet<String> = codes.into_iter().collect();
    Ok(unique.into_iter().collect())
}

pub(super) fn list_codes<Code: AsRef<str>>(codes: &[Code]) -> String {
    if codes.is_empty() {
        return String::from(NO_CODES);
    }
    codes
        .iter()
        .map(|code| code.as_ref())
        .collect::<Vec<&str>>()
        .join(", ")
}

async fn list_roles(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Role>>> {
    actor.require_any(&[perm::NHANVIEN_XEM, perm::CAIDAT_PHANQUYEN])?;
    let roles = state.catalog.read().await.roles.clone();
    Ok(Json(roles))
}

async fn list_permissions(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Permission>>> {
    actor.require_any(&[perm::NHANVIEN_XEM, perm::CAIDAT_PHANQUYEN])?;
    let permissions = state
        .db
        .call(|conn| catalog::find_permissions(conn))
        .await?;
    Ok(Json(permissions))
}

async fn put_role(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(role_id): Path<Id>,
    Json(request): Json<RoleCodes>,
) -> ApiResult<Json<Role>> {
    actor.require(perm::CAIDAT_PHANQUYEN)?;
    let edit = RoleEdit {
        actor,
        role_id,
        codes: request.codes,
        source: client.ip().to_string(),
    };
    run_to_completion(change_role_codes(state, edit))
        .await
        .map(Json)
}

struct RoleEdit {
    actor: CurrentStaff,
    role_id: Id,
    codes: Vec<String>,
    source: String,
}

async fn change_role_codes(state: AppState, edit: RoleEdit) -> ApiResult<Role> {
    commit_catalog_outcome(&state, move |tx| {
        let role = catalog::find_role(tx, &edit.role_id)?
            .ok_or_else(|| ApiError::not_found("Không tìm thấy vai trò"))?;
        if role.is_director {
            return Err(ApiError::invalid_input(
                "Vai trò giám đốc luôn có đủ mọi quyền, không đổi được",
            ));
        }
        let known = catalog::find_permissions(tx)?;
        let codes = normalize_known_codes(edit.codes, &known)?;
        let authority = Authority::load(tx, &edit.actor)?;
        if let Err(refusal) = authority.check_may_edit_role(&role, &codes) {
            let attempt = Attempt {
                actor_id: edit.actor.id.clone(),
                table_name: tables::ROLES,
                record_id: edit.role_id.to_string(),
                description: format!("Đổi quyền vai trò {}", role.name),
                source: edit.source,
            };
            return refuse(tx, attempt, refusal);
        }
        catalog::update_role_codes(tx, &edit.role_id, &codes)?;
        audit::record(
            tx,
            &AuditEntry {
                actor_id: Some(edit.actor.id),
                action: actions::ROLE_PERMISSION_CHANGE,
                table_name: tables::ROLES,
                record_id: edit.role_id.to_string(),
                description: describe_role_change(&role, &codes),
                source: edit.source,
            },
        )?;
        Ok(CatalogOutcome::Changed(Role { codes, ..role }))
    })
    .await
}

fn describe_role_change(role: &Role, new_codes: &[String]) -> String {
    let added: Vec<&str> = new_codes
        .iter()
        .filter(|code| !role.codes.contains(code))
        .map(String::as_str)
        .collect();
    let removed: Vec<&str> = role
        .codes
        .iter()
        .filter(|code| !new_codes.contains(code))
        .map(String::as_str)
        .collect();
    format!(
        "Đổi quyền vai trò {}: thêm {}; bớt {}",
        role.name,
        list_codes(&added),
        list_codes(&removed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known_permissions() -> Vec<Permission> {
        [perm::BANHANG_XEM, perm::BANHANG_MOBAN, perm::DOANHTHU_XEM]
            .map(|code| Permission {
                code: String::from(code),
                group_key: String::from("G"),
                group_title: String::from("Nhóm"),
                title: String::from("Quyền"),
                dangerous: false,
            })
            .to_vec()
    }

    fn codes(values: &[&str]) -> Vec<String> {
        values.iter().map(|code| (*code).to_owned()).collect()
    }

    fn cashier_role() -> Role {
        Role {
            id: Id::from("role-cashier"),
            name: String::from("Thu ngân"),
            is_director: false,
            codes: codes(&[perm::BANHANG_XEM, perm::BANHANG_MOBAN]),
        }
    }

    #[test]
    fn known_codes_come_back_sorted_and_without_repeats() {
        assert_eq!(
            normalize_known_codes(
                codes(&[perm::DOANHTHU_XEM, perm::BANHANG_XEM, perm::DOANHTHU_XEM]),
                &known_permissions()
            ),
            Ok(codes(&[perm::BANHANG_XEM, perm::DOANHTHU_XEM]))
        );
    }

    #[test]
    fn an_unknown_code_is_refused_by_name() {
        let refused = normalize_known_codes(
            codes(&[perm::BANHANG_XEM, "NOPE.ONE", "NOPE.TWO"]),
            &known_permissions(),
        )
        .unwrap_err();
        assert_eq!(
            (refused.status, refused.message),
            (
                axum::http::StatusCode::BAD_REQUEST,
                String::from("Mã quyền không tồn tại: NOPE.ONE, NOPE.TWO")
            )
        );
    }

    #[test]
    fn list_codes_joins_the_codes_or_says_there_are_none() {
        assert_eq!(
            (
                list_codes(&codes(&["A.X", "B.Y"])),
                list_codes::<String>(&[])
            ),
            (String::from("A.X, B.Y"), String::from("(không)"))
        );
    }

    #[test]
    fn a_role_change_lists_the_codes_added_and_removed() {
        assert_eq!(
            describe_role_change(
                &cashier_role(),
                &codes(&[perm::BANHANG_XEM, perm::DOANHTHU_XEM])
            ),
            "Đổi quyền vai trò Thu ngân: thêm DOANHTHU.XEM; bớt BANHANG.MOBAN"
        );
    }

    #[test]
    fn a_role_change_with_nothing_added_says_none() {
        assert_eq!(
            describe_role_change(&cashier_role(), &codes(&[perm::BANHANG_XEM])),
            "Đổi quyền vai trò Thu ngân: thêm (không); bớt BANHANG.MOBAN"
        );
    }
}
