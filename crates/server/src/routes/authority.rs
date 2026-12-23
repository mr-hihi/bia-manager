use bia_core::catalog::Role;
use bia_core::ids::Id;
use bia_core::perm::{self, PermSet};
use bia_core::staff::StaffMember;
use rusqlite::{Connection, Transaction};

use crate::auth::{self, CurrentStaff};
use crate::catalog_change::CatalogOutcome;
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{self, AuditEntry, actions};
use crate::store::{catalog, staff};

// Being clocked in is a duty, not a power: a manager who is not clocked in still manages, and
// decides on, the staff who are.
const DUTY_CODES: [&str; 1] = [perm::NHANVIEN_CHAMCONG];

pub struct Authority {
    perms: PermSet,
    role_id: Id,
    is_director: bool,
}

pub struct Attempt {
    pub actor_id: Id,
    pub table_name: &'static str,
    pub record_id: String,
    pub description: String,
    pub source: String,
}

impl Authority {
    pub fn load(conn: &Connection, actor: &CurrentStaff) -> ApiResult<Authority> {
        let member = staff::find_member(conn, &actor.id)?.ok_or_else(auth::session_expired)?;
        let role = catalog::find_role(conn, &member.role_id)?.ok_or_else(auth::session_expired)?;
        Ok(Authority {
            perms: actor.perms.clone(),
            role_id: member.role_id,
            is_director: role.is_director,
        })
    }

    pub fn check_may_create(&self, role: &Role) -> ApiResult<()> {
        self.check_may_assign(role)?;
        if role.id != self.role_id && !self.perms.has(perm::NHANVIEN_DOIVAITRO) {
            return Err(ApiError::forbidden(perm::NHANVIEN_DOIVAITRO));
        }
        Ok(())
    }

    pub fn check_may_edit(
        &self,
        current: &StaffMember,
        current_role: &Role,
        updated: &StaffMember,
        updated_role: &Role,
    ) -> ApiResult<()> {
        self.check_may_manage(current, current_role)?;
        if updated.role_id != current.role_id {
            self.check_may_assign(updated_role)?;
        }
        let held_before = PermSet::from_role(current_role, &current.extra, &current.denied);
        let held_after = PermSet::from_role(updated_role, &updated.extra, &updated.denied);
        self.check_may_grant(&newly_effective_codes(&held_before, &held_after))
    }

    pub fn check_may_manage(&self, target: &StaffMember, target_role: &Role) -> ApiResult<()> {
        if self.is_director {
            return Ok(());
        }
        if target_role.is_director {
            return Err(ApiError::forbidden_because(
                "Chỉ giám đốc mới được thao tác trên tài khoản giám đốc",
            ));
        }
        let held = PermSet::from_role(target_role, &target.extra, &target.denied).codes();
        self.check_covers(
            &held,
            "Không thể thao tác trên tài khoản có quyền mà bạn không có",
        )
    }

    pub fn check_may_edit_role(&self, role: &Role, new_codes: &[String]) -> ApiResult<()> {
        if self.is_director {
            return Ok(());
        }
        self.check_covers(
            &role.codes,
            "Không thể sửa vai trò có quyền mà bạn không có",
        )?;
        self.check_covers(new_codes, "Không thể thêm quyền mà bạn không có")
    }

    fn check_may_assign(&self, role: &Role) -> ApiResult<()> {
        if self.is_director {
            return Ok(());
        }
        if role.is_director {
            return Err(ApiError::forbidden_because(
                "Chỉ giám đốc mới được gán vai trò giám đốc",
            ));
        }
        self.check_covers(
            &role.codes,
            "Không thể gán vai trò có quyền mà bạn không có",
        )
    }

    fn check_may_grant(&self, codes: &[String]) -> ApiResult<()> {
        if self.is_director {
            return Ok(());
        }
        self.check_covers(codes, "Không thể thêm quyền mà bạn không có")
    }

    fn check_covers(&self, codes: &[String], reason: &str) -> ApiResult<()> {
        let missing: Vec<&str> = codes
            .iter()
            .map(String::as_str)
            .filter(|code| !self.perms.has(code) && !DUTY_CODES.contains(code))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(ApiError::forbidden_because(format!(
            "{reason}: {}",
            missing.join(", ")
        )))
    }
}

fn newly_effective_codes(before: &PermSet, after: &PermSet) -> Vec<String> {
    after
        .codes()
        .into_iter()
        .filter(|code| !before.has(code))
        .collect()
}

pub fn record_refusal(tx: &Transaction, attempt: Attempt, error: &ApiError) -> ApiResult<()> {
    audit::record(
        tx,
        &AuditEntry {
            actor_id: Some(attempt.actor_id),
            action: actions::PERMISSION_DENIED,
            table_name: attempt.table_name,
            record_id: attempt.record_id,
            description: format!("{}: {}", attempt.description, error.message),
            source: attempt.source,
        },
    )
}

pub fn refuse<T>(
    tx: &Transaction,
    attempt: Attempt,
    error: ApiError,
) -> ApiResult<CatalogOutcome<T>> {
    record_refusal(tx, attempt, &error)?;
    Ok(CatalogOutcome::Refused(error))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::*;

    fn role(id: &str, is_director: bool, codes: &[&str]) -> Role {
        Role {
            id: Id::from(id),
            name: String::from(id),
            is_director,
            codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        }
    }

    fn codes(values: &[&str]) -> Vec<String> {
        values.iter().map(|code| (*code).to_owned()).collect()
    }

    fn actor_with(held: &[&str]) -> Authority {
        let own_role = role("role-manager", false, held);
        Authority {
            perms: PermSet::from_role(&own_role, &[], &[]),
            role_id: own_role.id,
            is_director: false,
        }
    }

    fn director_actor() -> Authority {
        Authority {
            perms: PermSet::from_role(&role("role-director", true, &[]), &[], &[]),
            role_id: Id::from("role-director"),
            is_director: true,
        }
    }

    fn member(role_id: &str, extra: &[&str], denied: &[&str]) -> StaffMember {
        StaffMember {
            id: Id::from("staff-1"),
            account: String::from("thungan"),
            name: String::from("Thu ngân"),
            role_id: Id::from(role_id),
            extra: codes(extra),
            denied: codes(denied),
            active: true,
        }
    }

    fn message_of(result: ApiResult<()>) -> Result<(), (StatusCode, String)> {
        result.map_err(|error| (error.status, error.message))
    }

    #[test]
    fn a_non_director_may_create_staff_in_their_own_role_with_only_the_create_permission() {
        let manager = actor_with(&[perm::NHANVIEN_THEM, perm::BANHANG_XEM]);
        let own_role = role(
            "role-manager",
            false,
            &[perm::NHANVIEN_THEM, perm::BANHANG_XEM],
        );
        assert_eq!(message_of(manager.check_may_create(&own_role)), Ok(()));
    }

    #[test]
    fn creating_staff_in_another_role_needs_the_change_role_permission() {
        let other = role("role-cashier", false, &[perm::BANHANG_XEM]);
        let without = actor_with(&[perm::NHANVIEN_THEM, perm::BANHANG_XEM]);
        let with = actor_with(&[
            perm::NHANVIEN_THEM,
            perm::NHANVIEN_DOIVAITRO,
            perm::BANHANG_XEM,
        ]);
        assert_eq!(
            [
                message_of(without.check_may_create(&other)),
                message_of(with.check_may_create(&other))
            ],
            [
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Bạn không có quyền thực hiện thao tác này (NHANVIEN.DOIVAITRO)")
                )),
                Ok(())
            ]
        );
    }

    #[test]
    fn only_a_director_may_assign_the_director_role() {
        let director_role = role("role-director", true, &[]);
        assert_eq!(
            [
                message_of(
                    actor_with(&[perm::NHANVIEN_DOIVAITRO]).check_may_create(&director_role)
                ),
                message_of(director_actor().check_may_create(&director_role)),
            ],
            [
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Chỉ giám đốc mới được gán vai trò giám đốc")
                )),
                Ok(())
            ]
        );
    }

    #[test]
    fn a_role_holding_a_permission_the_actor_lacks_is_not_assignable_by_a_non_director() {
        let strong = role(
            "role-strong",
            false,
            &[perm::BANHANG_XEM, perm::DOANHTHU_XOAHD],
        );
        let manager = actor_with(&[perm::NHANVIEN_DOIVAITRO, perm::BANHANG_XEM]);
        assert_eq!(
            [
                message_of(manager.check_may_create(&strong)),
                message_of(director_actor().check_may_create(&strong)),
            ],
            [
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Không thể gán vai trò có quyền mà bạn không có: DOANHTHU.XOAHD")
                )),
                Ok(())
            ]
        );
    }

    #[test]
    fn a_director_target_and_a_target_with_a_higher_permission_are_off_limits_to_a_non_director() {
        let manager = actor_with(&[perm::BANHANG_XEM]);
        let director_role = role("role-director", true, &[]);
        let cashier_role = role("role-cashier", false, &[perm::BANHANG_XEM]);
        assert_eq!(
            [
                message_of(
                    manager.check_may_manage(&member("role-director", &[], &[]), &director_role)
                ),
                message_of(manager.check_may_manage(
                    &member("role-cashier", &[perm::DOANHTHU_XEM], &[]),
                    &cashier_role
                )),
                message_of(
                    manager.check_may_manage(&member("role-cashier", &[], &[]), &cashier_role)
                ),
                message_of(
                    director_actor()
                        .check_may_manage(&member("role-director", &[], &[]), &director_role)
                ),
            ],
            [
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Chỉ giám đốc mới được thao tác trên tài khoản giám đốc")
                )),
                Err((
                    StatusCode::FORBIDDEN,
                    String::from(
                        "Không thể thao tác trên tài khoản có quyền mà bạn không có: DOANHTHU.XEM"
                    )
                )),
                Ok(()),
                Ok(())
            ]
        );
    }

    #[test]
    fn a_target_permission_the_role_gives_but_the_target_denies_does_not_count_against_the_actor() {
        let manager = actor_with(&[perm::BANHANG_XEM]);
        let strong_role = role(
            "role-strong",
            false,
            &[perm::BANHANG_XEM, perm::DOANHTHU_XOAHD],
        );
        assert_eq!(
            message_of(manager.check_may_manage(
                &member("role-strong", &[], &[perm::DOANHTHU_XOAHD]),
                &strong_role
            )),
            Ok(())
        );
    }

    #[test]
    fn an_edit_checks_the_target_the_new_role_and_the_new_extra_codes() {
        let manager = actor_with(&[
            perm::BANHANG_XEM,
            perm::BANHANG_GIAMGIA,
            perm::NHANVIEN_DOIVAITRO,
        ]);
        let cashier_role = role("role-cashier", false, &[perm::BANHANG_XEM]);
        let current = member("role-cashier", &[], &[]);
        let edit = |updated: StaffMember, updated_role: &Role| {
            message_of(manager.check_may_edit(&current, &cashier_role, &updated, updated_role))
        };
        let strong_role = role("role-strong", false, &[perm::DOANHTHU_XOAHD]);
        assert_eq!(
            [
                edit(
                    member("role-cashier", &[perm::BANHANG_GIAMGIA], &[]),
                    &cashier_role
                ),
                edit(
                    member("role-cashier", &[perm::DOANHTHU_XOAHD], &[]),
                    &cashier_role
                ),
                edit(member("role-strong", &[], &[]), &strong_role),
            ],
            [
                Ok(()),
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Không thể thêm quyền mà bạn không có: DOANHTHU.XOAHD")
                )),
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Không thể gán vai trò có quyền mà bạn không có: DOANHTHU.XOAHD")
                )),
            ]
        );
    }

    #[test]
    fn lifting_a_denial_needs_the_permission_unless_the_actor_is_a_director() {
        let manager = actor_with(&[perm::BANHANG_XEM, perm::BANHANG_GIAMGIA]);
        let strong_role = role(
            "role-strong",
            false,
            &[
                perm::BANHANG_XEM,
                perm::BANHANG_GIAMGIA,
                perm::DOANHTHU_XOAHD,
            ],
        );
        let current = member(
            "role-strong",
            &[],
            &[perm::BANHANG_GIAMGIA, perm::DOANHTHU_XOAHD],
        );
        let lift = |actor: &Authority, denied: &[&str]| {
            message_of(actor.check_may_edit(
                &current,
                &strong_role,
                &member("role-strong", &[], denied),
                &strong_role,
            ))
        };
        assert_eq!(
            [
                lift(&manager, &[perm::DOANHTHU_XOAHD]),
                lift(&manager, &[perm::BANHANG_GIAMGIA]),
                lift(&manager, &[]),
                lift(&director_actor(), &[]),
            ],
            [
                Ok(()),
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Không thể thêm quyền mà bạn không có: DOANHTHU.XOAHD")
                )),
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Không thể thêm quyền mà bạn không có: DOANHTHU.XOAHD")
                )),
                Ok(())
            ]
        );
    }

    #[test]
    fn an_extra_code_the_target_denies_gives_nothing_new_and_needs_no_permission() {
        let manager = actor_with(&[perm::BANHANG_XEM]);
        let cashier_role = role("role-cashier", false, &[perm::BANHANG_XEM]);
        let current = member("role-cashier", &[], &[perm::DOANHTHU_XOAHD]);
        let updated = member(
            "role-cashier",
            &[perm::DOANHTHU_XOAHD],
            &[perm::DOANHTHU_XOAHD],
        );
        assert_eq!(
            message_of(manager.check_may_edit(&current, &cashier_role, &updated, &cashier_role)),
            Ok(())
        );
    }

    #[test]
    fn a_role_change_that_drops_a_code_the_actor_lacks_gives_nothing_new() {
        let manager = actor_with(&[perm::BANHANG_XEM, perm::NHANVIEN_DOIVAITRO]);
        let strong_role = role(
            "role-strong",
            false,
            &[perm::BANHANG_XEM, perm::DOANHTHU_XOAHD],
        );
        let cashier_role = role("role-cashier", false, &[perm::BANHANG_XEM]);
        let current = member("role-strong", &[], &[perm::DOANHTHU_XOAHD]);
        let updated = member("role-cashier", &[], &[]);
        assert_eq!(
            message_of(manager.check_may_edit(&current, &strong_role, &updated, &cashier_role)),
            Ok(())
        );
    }

    #[test]
    fn a_non_director_edits_a_role_only_within_the_permissions_they_hold() {
        let manager = actor_with(&[perm::BANHANG_XEM, perm::BANHANG_MOBAN]);
        let cashier_role = role("role-cashier", false, &[perm::BANHANG_XEM]);
        let strong_role = role("role-strong", false, &[perm::DOANHTHU_XOAHD]);
        assert_eq!(
            [
                message_of(
                    manager.check_may_edit_role(&cashier_role, &codes(&[perm::BANHANG_MOBAN]))
                ),
                message_of(
                    manager.check_may_edit_role(&cashier_role, &codes(&[perm::DOANHTHU_XOAHD]))
                ),
                message_of(manager.check_may_edit_role(&strong_role, &codes(&[]))),
                message_of(
                    director_actor()
                        .check_may_edit_role(&strong_role, &codes(&[perm::DOANHTHU_XOAHD]))
                ),
            ],
            [
                Ok(()),
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Không thể thêm quyền mà bạn không có: DOANHTHU.XOAHD")
                )),
                Err((
                    StatusCode::FORBIDDEN,
                    String::from("Không thể sửa vai trò có quyền mà bạn không có: DOANHTHU.XOAHD")
                )),
                Ok(())
            ]
        );
    }
}
