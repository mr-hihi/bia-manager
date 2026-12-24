use bia_core::attendance::working_since_limit;
use bia_core::auth::{Me, WAITER_ROLE_ID};
use bia_core::catalog::{Role, StaffBrief};
use bia_core::clock::LocalClock;
use bia_core::ids::Id;
use bia_core::perm::{self, PermSet};
use bia_core::staff::StaffMember;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use sha2::{Digest, Sha256};

use super::catalog::row_to_staff_brief;
use super::{get_id, parse_json_column, to_json_column};
use crate::clock;
use crate::error::{ApiError, ApiResult};

const TOKEN_BYTES: usize = 32;
const MS_PER_DAY: i64 = 86_400_000;
const STAFF_PERMS_SELECT: &str = "SELECT staff.id, staff.name, staff.role_id, staff.active, \
     roles.name, roles.is_director, roles.codes, staff.extra, staff.denied \
     FROM staff JOIN roles ON roles.id = staff.role_id";
const ROLE_NAME_COLUMN: usize = 4;
const IS_DIRECTOR_COLUMN: usize = 5;
const MEMBER_SELECT: &str = "SELECT id, account, name, role_id, extra, denied, active FROM staff";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewStaff {
    pub account: String,
    pub name: String,
    pub password_hash: String,
    pub role_id: Id,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffLogin {
    pub id: Id,
    pub password_hash: String,
    pub active: bool,
}

pub fn create(tx: &Transaction, staff: &NewStaff) -> ApiResult<Id> {
    let id = Id::new_v7();
    let no_codes = to_json_column(&Vec::<String>::new())?;
    tx.execute(
        "INSERT INTO staff (id, account, name, password_hash, role_id, extra, denied, active) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 1)",
        params![
            id.as_str(),
            staff.account,
            staff.name,
            staff.password_hash,
            staff.role_id.as_str(),
            no_codes,
        ],
    )?;
    Ok(id)
}

pub fn has_any(conn: &Connection) -> ApiResult<bool> {
    let found = conn.query_row("SELECT EXISTS (SELECT 1 FROM staff)", [], |row| row.get(0))?;
    Ok(found)
}

pub fn find_by_account(conn: &Connection, account: &str) -> ApiResult<Option<StaffLogin>> {
    let found = conn
        .query_row(
            "SELECT id, password_hash, active FROM staff WHERE account = ?1",
            [account],
            |row| {
                Ok(StaffLogin {
                    id: get_id(row, 0)?,
                    password_hash: row.get(1)?,
                    active: row.get(2)?,
                })
            },
        )
        .optional()?;
    Ok(found)
}

pub fn find_members(conn: &Connection) -> ApiResult<Vec<StaffMember>> {
    let mut statement = conn.prepare(&format!("{MEMBER_SELECT} ORDER BY rowid"))?;
    let members = statement
        .query_map([], row_to_member)?
        .collect::<rusqlite::Result<Vec<StaffMember>>>()?;
    Ok(members)
}

pub fn find_member(conn: &Connection, staff_id: &Id) -> ApiResult<Option<StaffMember>> {
    let found = conn
        .query_row(
            &format!("{MEMBER_SELECT} WHERE id = ?1"),
            [staff_id.as_str()],
            row_to_member,
        )
        .optional()?;
    Ok(found)
}

pub fn update_member(tx: &Transaction, member: &StaffMember) -> ApiResult<()> {
    tx.execute(
        "UPDATE staff SET name = ?2, role_id = ?3, extra = ?4, denied = ?5, active = ?6 \
         WHERE id = ?1",
        params![
            member.id.as_str(),
            member.name,
            member.role_id.as_str(),
            to_json_column(&member.extra)?,
            to_json_column(&member.denied)?,
            member.active,
        ],
    )?;
    Ok(())
}

pub fn update_password_hash(tx: &Transaction, staff_id: &Id, password_hash: &str) -> ApiResult<()> {
    tx.execute(
        "UPDATE staff SET password_hash = ?2 WHERE id = ?1",
        params![staff_id.as_str(), password_hash],
    )?;
    Ok(())
}

pub fn delete_tokens_of(tx: &Transaction, staff_id: &Id) -> ApiResult<()> {
    tx.execute(
        "DELETE FROM staff_tokens WHERE staff_id = ?1",
        [staff_id.as_str()],
    )?;
    Ok(())
}

pub fn is_last_active_director(conn: &Connection, staff_id: &Id) -> ApiResult<bool> {
    let found = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM staff JOIN roles ON roles.id = staff.role_id \
                        WHERE staff.id = ?1 AND staff.active = 1 AND roles.is_director = 1) \
         AND NOT EXISTS (SELECT 1 FROM staff JOIN roles ON roles.id = staff.role_id \
                         WHERE staff.id <> ?1 AND staff.active = 1 AND roles.is_director = 1)",
        [staff_id.as_str()],
        |row| row.get(0),
    )?;
    Ok(found)
}

pub fn find_me(conn: &Connection, staff_id: &Id) -> ApiResult<Option<Me>> {
    let found = conn
        .query_row(
            &format!("{STAFF_PERMS_SELECT} WHERE staff.id = ?1 AND staff.active = 1"),
            [staff_id.as_str()],
            row_to_me,
        )
        .optional()?;
    Ok(found)
}

pub fn delete_token(tx: &Transaction, token_hash: &str) -> ApiResult<bool> {
    let deleted = tx.execute(
        "DELETE FROM staff_tokens WHERE token_hash = ?1",
        [token_hash],
    )?;
    Ok(deleted > 0)
}

pub fn hash_token(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

pub fn issue_token(
    tx: &Transaction,
    staff_id: &Id,
    device_id: Option<&Id>,
    days: i64,
) -> ApiResult<String> {
    let mut random_bytes = [0_u8; TOKEN_BYTES];
    getrandom::fill(&mut random_bytes).map_err(ApiError::internal)?;
    let token: String = random_bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let now = clock::now();
    tx.execute(
        "INSERT INTO staff_tokens (token_hash, staff_id, device_id, created_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            hash_token(&token),
            staff_id.as_str(),
            device_id.map(Id::as_str),
            now.0,
            now.0.saturating_add(days.saturating_mul(MS_PER_DAY)),
        ],
    )?;
    Ok(token)
}

/// A session lasts until midnight, so everybody signs in, and is clocked in, once a day; a shift
/// that runs past midnight keeps its session.
pub fn find_by_token(
    conn: &Connection,
    token: &str,
    clock: &LocalClock,
) -> ApiResult<Option<(StaffBrief, PermSet)>> {
    let now = clock::now();
    let found = conn
        .query_row(
            &format!(
                "{STAFF_PERMS_SELECT} JOIN staff_tokens ON staff_tokens.staff_id = staff.id \
                 WHERE staff_tokens.token_hash = ?1 AND staff_tokens.expires_at > ?2 \
                 AND staff.active = 1 \
                 AND (staff_tokens.created_at >= ?3 OR EXISTS ( \
                     SELECT 1 FROM attendance WHERE attendance.staff_id = staff.id \
                     AND attendance.clock_out_at IS NULL AND attendance.clock_in_at >= ?4))"
            ),
            params![
                hash_token(token),
                now.0,
                clock.calendar_day_start(now).0,
                working_since_limit(now).0,
            ],
            row_to_staff_perms,
        )
        .optional()?;
    Ok(found)
}

pub fn perm_set(conn: &Connection, staff_id: &Id) -> ApiResult<Option<PermSet>> {
    Ok(find_me(conn, staff_id)?.map(|me| me.perms))
}

fn row_to_member(row: &Row) -> rusqlite::Result<StaffMember> {
    Ok(StaffMember {
        id: get_id(row, 0)?,
        account: row.get(1)?,
        name: row.get(2)?,
        role_id: get_id(row, 3)?,
        extra: parse_json_column(row, 4)?,
        denied: parse_json_column(row, 5)?,
        active: row.get(6)?,
    })
}

fn row_to_me(row: &Row) -> rusqlite::Result<Me> {
    let (staff, perms) = row_to_staff_perms(row)?;
    let is_director: bool = row.get(IS_DIRECTOR_COLUMN)?;
    Ok(Me {
        is_clocked: !is_director && perms.has(perm::NHANVIEN_CHAMCONG),
        is_waiter: staff.role_id.as_str() == WAITER_ROLE_ID,
        id: staff.id,
        name: staff.name,
        role: row.get(ROLE_NAME_COLUMN)?,
        perms,
    })
}

fn row_to_staff_perms(row: &Row) -> rusqlite::Result<(StaffBrief, PermSet)> {
    let staff = row_to_staff_brief(row)?;
    let role = Role {
        id: staff.role_id.clone(),
        name: row.get(ROLE_NAME_COLUMN)?,
        is_director: row.get(IS_DIRECTOR_COLUMN)?,
        codes: parse_json_column(row, 6)?,
    };
    let extra: Vec<String> = parse_json_column(row, 7)?;
    let denied: Vec<String> = parse_json_column(row, 8)?;
    Ok((staff, PermSet::from_role(&role, &extra, &denied)))
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{ids, sample_catalog};

    use super::*;
    use crate::store::test_db::{migrated_connection, seed_staff};

    fn staff_conn() -> Connection {
        let conn = migrated_connection();
        seed_staff(&conn, &sample_catalog());
        conn
    }

    fn issue_for(conn: &mut Connection, staff_id: &str, days: i64) -> String {
        let tx = conn.transaction().unwrap();
        let token = issue_token(&tx, &Id::from(staff_id), Some(&Id::from("dev-a")), days).unwrap();
        tx.commit().unwrap();
        token
    }

    fn found_staff_for_issued_token(staff_id: &str) -> Option<(StaffBrief, PermSet)> {
        let mut conn = staff_conn();
        let token = issue_for(&mut conn, staff_id, 30);
        find_by_token(&conn, &token, &LocalClock::default()).unwrap()
    }

    fn found_staff_for(
        token_of: impl FnOnce(&mut Connection) -> String,
    ) -> Option<(StaffBrief, PermSet)> {
        let mut conn = staff_conn();
        let token = token_of(&mut conn);
        find_by_token(&conn, &token, &LocalClock::default()).unwrap()
    }

    fn found_after_deactivating_the_cashier() -> Option<(StaffBrief, PermSet)> {
        found_staff_for(|conn| {
            let token = issue_for(conn, ids::CASHIER, 30);
            conn.execute("UPDATE staff SET active = 0 WHERE id = ?1", [ids::CASHIER])
                .unwrap();
            token
        })
    }

    fn stored_token_row() -> (String, String, Option<String>) {
        let mut conn = staff_conn();
        let token = issue_for(&mut conn, ids::CASHIER, 30);
        let (token_hash, device_id) = conn
            .query_row(
                "SELECT token_hash, device_id FROM staff_tokens",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        (token, token_hash, device_id)
    }

    fn two_issued_tokens() -> (String, String) {
        let mut conn = staff_conn();
        (
            issue_for(&mut conn, ids::CASHIER, 30),
            issue_for(&mut conn, ids::CASHIER, 30),
        )
    }

    fn director_account() -> NewStaff {
        NewStaff {
            account: String::from("ChuQuan"),
            name: String::from("Chủ quán"),
            password_hash: String::from("argon2-hash"),
            role_id: Id::from(ids::DIRECTOR_ROLE),
        }
    }

    fn roles_conn() -> Connection {
        let conn = migrated_connection();
        let catalog = sample_catalog();
        seed_staff(
            &conn,
            &bia_core::catalog::Catalog {
                staff: Vec::new(),
                ..catalog
            },
        );
        conn
    }

    fn conn_with_created_director() -> (Connection, Id) {
        let mut conn = roles_conn();
        let tx = conn.transaction().unwrap();
        let staff_id = create(&tx, &director_account()).unwrap();
        tx.commit().unwrap();
        (conn, staff_id)
    }

    fn has_any_before_and_after_create() -> (bool, bool) {
        let before = has_any(&roles_conn()).unwrap();
        let (conn, _) = conn_with_created_director();
        (before, has_any(&conn).unwrap())
    }

    fn login_found_by(account: &str) -> (Id, Option<StaffLogin>) {
        let (conn, staff_id) = conn_with_created_director();
        (staff_id, find_by_account(&conn, account).unwrap())
    }

    fn me_of_created_director() -> (Id, Option<Me>) {
        let (conn, staff_id) = conn_with_created_director();
        let me = find_me(&conn, &staff_id).unwrap();
        (staff_id, me)
    }

    fn found_after_deleting_the_token() -> (bool, Option<(StaffBrief, PermSet)>) {
        let mut conn = staff_conn();
        let token = issue_for(&mut conn, ids::CASHIER, 30);
        let found_before = find_by_token(&conn, &token, &LocalClock::default())
            .unwrap()
            .is_some();
        let tx = conn.transaction().unwrap();
        delete_token(&tx, &hash_token(&token)).unwrap();
        tx.commit().unwrap();
        (
            found_before,
            find_by_token(&conn, &token, &LocalClock::default()).unwrap(),
        )
    }

    fn perm_set_of(staff_id: &str) -> Option<PermSet> {
        perm_set(&staff_conn(), &Id::from(staff_id)).unwrap()
    }

    fn perm_set_with_overrides() -> Option<PermSet> {
        let conn = staff_conn();
        conn.execute(
            "UPDATE staff SET extra = '[\"BANHANG.THANHTOAN_CK\"]', denied = '[\"BANHANG.TRADO\"]' \
             WHERE id = ?1",
            [ids::CASHIER],
        )
        .unwrap();
        perm_set(&conn, &Id::from(ids::CASHIER)).unwrap()
    }

    fn cashier_with_new_profile() -> StaffMember {
        StaffMember {
            id: Id::from(ids::CASHIER),
            account: String::from("ignored"),
            name: String::from("Thu ngân ca tối"),
            role_id: Id::from(ids::DIRECTOR_ROLE),
            extra: vec![String::from(perm::BANHANG_GIAMGIA)],
            denied: vec![String::from(perm::BANHANG_TRADO)],
            active: false,
        }
    }

    fn member_after_update_member() -> StaffMember {
        let mut conn = staff_conn();
        let tx = conn.transaction().unwrap();
        update_member(&tx, &cashier_with_new_profile()).unwrap();
        tx.commit().unwrap();
        find_member(&conn, &Id::from(ids::CASHIER))
            .unwrap()
            .unwrap()
    }

    fn password_hash_after_update_password_hash() -> Option<StaffLogin> {
        let mut conn = staff_conn();
        let tx = conn.transaction().unwrap();
        update_password_hash(&tx, &Id::from(ids::CASHIER), "new-hash").unwrap();
        tx.commit().unwrap();
        find_by_account(&conn, ids::CASHIER).unwrap()
    }

    fn token_owners_after_delete_tokens_of_the_cashier() -> Vec<String> {
        let mut conn = staff_conn();
        issue_for(&mut conn, ids::CASHIER, 30);
        issue_for(&mut conn, ids::CASHIER, 30);
        issue_for(&mut conn, ids::DIRECTOR, 30);
        let tx = conn.transaction().unwrap();
        delete_tokens_of(&tx, &Id::from(ids::CASHIER)).unwrap();
        tx.commit().unwrap();
        let mut statement = conn.prepare("SELECT staff_id FROM staff_tokens").unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap()
    }

    fn last_director_flags(conn: &Connection) -> [bool; 2] {
        [ids::DIRECTOR, ids::CASHIER]
            .map(|staff_id| is_last_active_director(conn, &Id::from(staff_id)).unwrap())
    }

    fn last_director_flags_with_a_second_director(is_second_active: bool) -> [bool; 2] {
        let conn = staff_conn();
        conn.execute(
            "INSERT INTO staff (id, account, name, password_hash, role_id, active) \
             VALUES ('staff-second', 'second', 'Giám đốc 2', 'hash', ?1, ?2)",
            params![ids::DIRECTOR_ROLE, is_second_active],
        )
        .unwrap();
        last_director_flags(&conn)
    }

    #[test]
    fn a_valid_token_finds_its_staff_and_their_permissions() {
        let (staff, perms) = found_staff_for_issued_token(ids::CASHIER).unwrap();
        assert_eq!(staff.id, Id::from(ids::CASHIER));
        assert_eq!(staff.name, "Thu ngân 1");
        assert!(perms.has(perm::BANHANG_THANHTOAN));
        assert!(!perms.has(perm::BANHANG_THANHTOAN_CK));
    }

    #[test]
    fn a_director_token_carries_every_permission() {
        let (_, perms) = found_staff_for_issued_token(ids::DIRECTOR).unwrap();
        assert!(perm::ALL_CODES.iter().all(|code| perms.has(code)));
    }

    #[test]
    fn an_unknown_expired_or_inactive_token_finds_nobody() {
        assert_eq!(found_staff_for(|_| String::from("not-a-token")), None);
        assert_eq!(
            found_staff_for(|conn| issue_for(conn, ids::CASHIER, -1)),
            None
        );
        assert_eq!(found_after_deactivating_the_cashier(), None);
    }

    #[test]
    fn a_token_of_an_earlier_day_finds_its_staff_only_while_they_are_working() {
        let found_with_row_opened = |hours: Option<u32>| {
            found_staff_for(|conn| {
                let token = issue_for(conn, ids::CASHIER, 30);
                conn.execute(
                    "UPDATE staff_tokens SET created_at = ?1",
                    [clock::now().minus_hours(24).0],
                )
                .unwrap();
                if let Some(hours) = hours {
                    conn.execute(
                        "INSERT INTO attendance (id, staff_id, clock_in_at, way_in) \
                         VALUES ('att-1', ?1, ?2, 'login')",
                        params![ids::CASHIER, clock::now().minus_hours(hours).0],
                    )
                    .unwrap();
                }
                token
            })
            .is_some()
        };
        assert_eq!(
            [None, Some(15), Some(17)].map(found_with_row_opened),
            [false, true, false]
        );
    }

    #[test]
    fn only_the_hash_of_the_token_is_stored() {
        let (token, token_hash, device_id) = stored_token_row();
        assert_eq!(token.len(), 64);
        assert!(token.chars().all(|character| character.is_ascii_hexdigit()));
        assert_eq!(token_hash, hash_token(&token));
        assert_ne!(token_hash, token);
        assert_eq!(device_id, Some(String::from("dev-a")));
    }

    #[test]
    fn every_issued_token_is_different() {
        let (first, second) = two_issued_tokens();
        assert_ne!(first, second);
    }

    #[test]
    fn hash_token_is_the_sha256_hex_digest() {
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn has_any_turns_true_once_a_staff_is_created() {
        assert_eq!(has_any_before_and_after_create(), (false, true));
    }

    #[test]
    fn find_by_account_ignores_letter_case() {
        let (staff_id, found) = login_found_by("chuquan");
        assert_eq!(
            found,
            Some(StaffLogin {
                id: staff_id,
                password_hash: String::from("argon2-hash"),
                active: true,
            })
        );
    }

    #[test]
    fn find_by_account_finds_nobody_for_an_unknown_account() {
        assert_eq!(login_found_by("nobody").1, None);
    }

    #[test]
    fn find_me_gives_the_name_role_and_permissions_of_active_staff() {
        let (staff_id, me) = me_of_created_director();
        let me = me.unwrap();
        assert_eq!(
            (me.id, me.name, me.role),
            (staff_id, String::from("Chủ quán"), String::from("Giám đốc"))
        );
        assert!(perm::ALL_CODES.iter().all(|code| me.perms.has(code)));
        assert!(!me.is_clocked);
    }

    #[test]
    fn find_me_marks_the_role_phuc_vu_as_a_waiter_and_no_other() {
        let conn = staff_conn();
        let is_waiter = || {
            find_me(&conn, &Id::from(ids::CASHIER))
                .unwrap()
                .unwrap()
                .is_waiter
        };
        let as_cashier = is_waiter();
        conn.execute(
            "INSERT INTO roles (id, name, is_director, codes) VALUES (?1, 'Phục vụ', 0, '[]')",
            [WAITER_ROLE_ID],
        )
        .unwrap();
        conn.execute(
            "UPDATE staff SET role_id = ?2 WHERE id = ?1",
            [ids::CASHIER, WAITER_ROLE_ID],
        )
        .unwrap();
        assert_eq!([as_cashier, is_waiter()], [false, true]);
    }

    #[test]
    fn find_me_finds_nobody_for_an_unknown_staff() {
        assert_eq!(
            find_me(&staff_conn(), &Id::from("staff-404")).unwrap(),
            None
        );
    }

    #[test]
    fn a_deleted_token_no_longer_finds_its_staff() {
        assert_eq!(found_after_deleting_the_token(), (true, None));
    }

    #[test]
    fn perm_set_answers_for_active_staff_only() {
        assert!(perm_set_of(ids::CASHIER).is_some_and(|perms| perms.has(perm::BANHANG_MOBAN)));
        assert_eq!(perm_set_of("staff-404"), None);
    }

    #[test]
    fn perm_set_applies_the_extra_and_denied_codes_of_the_staff() {
        let perms = perm_set_with_overrides().unwrap();
        assert!(perms.has(perm::BANHANG_THANHTOAN_CK));
        assert!(!perms.has(perm::BANHANG_TRADO));
    }

    #[test]
    fn find_members_lists_every_staff_in_creation_order_without_a_password() {
        let members = find_members(&staff_conn()).unwrap();
        assert_eq!(
            members
                .iter()
                .map(|member| (member.id.as_str(), member.name.as_str(), member.active))
                .collect::<Vec<_>>(),
            vec![
                (ids::DIRECTOR, "Chủ quán", true),
                (ids::CASHIER, "Thu ngân 1", true),
            ]
        );
        assert_eq!(members[1].role_id, Id::from(ids::CASHIER_ROLE));
        assert_eq!(members[1].extra, Vec::<String>::new());
    }

    #[test]
    fn find_member_finds_one_staff_or_nobody() {
        let conn = staff_conn();
        assert_eq!(
            find_member(&conn, &Id::from(ids::CASHIER))
                .unwrap()
                .map(|member| member.account),
            Some(String::from(ids::CASHIER))
        );
        assert_eq!(find_member(&conn, &Id::from("staff-404")).unwrap(), None);
    }

    #[test]
    fn update_member_saves_the_profile_the_role_and_the_overrides_but_not_the_account() {
        assert_eq!(
            member_after_update_member(),
            StaffMember {
                account: String::from(ids::CASHIER),
                ..cashier_with_new_profile()
            }
        );
    }

    #[test]
    fn update_password_hash_replaces_only_the_hash() {
        assert_eq!(
            password_hash_after_update_password_hash(),
            Some(StaffLogin {
                id: Id::from(ids::CASHIER),
                password_hash: String::from("new-hash"),
                active: true,
            })
        );
    }

    #[test]
    fn delete_tokens_of_removes_every_token_of_that_staff_and_no_other() {
        assert_eq!(
            token_owners_after_delete_tokens_of_the_cashier(),
            vec![String::from(ids::DIRECTOR)]
        );
    }

    #[test]
    fn the_only_active_director_is_the_last_one() {
        assert_eq!(last_director_flags(&staff_conn()), [true, false]);
    }

    #[test]
    fn a_second_active_director_means_nobody_is_the_last() {
        assert_eq!(
            last_director_flags_with_a_second_director(true),
            [false, false]
        );
    }

    #[test]
    fn a_locked_second_director_does_not_count() {
        assert_eq!(
            last_director_flags_with_a_second_director(false),
            [true, false]
        );
    }
}
