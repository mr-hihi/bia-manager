//! Scripted tests of `docs/test-cases/1-shift-attendance.md`: one module per feature, one test per
//! test case, joined by the test case ID.

mod common;

use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::PayMethod;
use bia_core::sync::{fill_path_id, paths};
use bia_server::clock;
use common::club::{
    ATTENDANCE, CASHIER_ROLE, COUNTER_PC, Club, MANAGER_ROLE, Member, PASSWORD, RECEPTIONIST_ROLE,
    STAFF_PHONE, WAITER_ROLE, XLSX_MIME, day_before_today, hours_ago, local_time_on, text,
    whole_minute,
};
use serde_json::{Value, json};

const MINE: &str = "/api/attendance/mine";
const CLOCK_NOW: &str = "/api/attendance/now";
const CLOCK_IN: &str = "/api/attendance/clock-in";
const CLOCK_OUT: &str = "/api/attendance/clock-out";
const ATTENDANCE_EXPORT: &str = "/api/attendance/export";
const HANDOVER: &str = "/api/shifts/handover";
const END_DAY: &str = "/api/shifts/end-day";
const RECEIVERS: &str = "/api/shifts/receivers";
const CLOCK_IN_AND_OUT: &str = "NHANVIEN.CHAMCONG";
const VIEW_ATTENDANCE: &str = "NHANVIEN.GIOCONG.XEM";
const EDIT_ATTENDANCE: &str = "NHANVIEN.GIOCONG.SUA";
const MANAGE_SHIFT: &str = "BANHANG.CHOTCA";

async fn hire_an(club: &Club) -> Member {
    club.hire("an", "An", CASHIER_ROLE).await
}

async fn hire_binh(club: &Club) -> Member {
    club.hire("binh", "Bình", CASHIER_ROLE).await
}

/// Chi never holds the drawer, so the role Phục vụ gives up "Chốt ca" for these cases.
async fn hire_chi(club: &Club) -> Member {
    club.revoke(WAITER_ROLE, MANAGE_SHIFT).await;
    club.hire("chi", "Chi", WAITER_ROLE).await
}

async fn sign_in_chi(club: &Club) -> Member {
    let chi = hire_chi(club).await;
    club.sign_in(&chi, COUNTER_PC).await
}

async fn hire_dung(club: &Club) -> Member {
    club.hire("dung", "Dũng", MANAGER_ROLE).await
}

fn handover_body(receiver: &Member, password: &str, counted_cash: i64) -> Value {
    json!({
        "receiver_id": receiver.id,
        "receiver_password": password,
        "device_id": COUNTER_PC,
        "counted_cash": counted_cash,
        "note": "đổi 1tr5",
    })
}

async fn try_handover(
    club: &Club,
    giver: &Member,
    receiver: &Member,
    password: &str,
) -> (StatusCode, Value) {
    club.send(
        Method::POST,
        HANDOVER,
        &giver.token,
        Some(handover_body(receiver, password, 0)),
    )
    .await
}

async fn hand_over_cash(
    club: &Club,
    giver: &Member,
    receiver: &Member,
    counted_cash: i64,
) -> Value {
    let (status, reply) = club
        .send(
            Method::POST,
            HANDOVER,
            &giver.token,
            Some(handover_body(receiver, PASSWORD, counted_cash)),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "the handover answered {reply}");
    reply
}

async fn hand_over(club: &Club, giver: &Member, receiver: &Member) -> Value {
    hand_over_cash(club, giver, receiver, 0).await
}

fn receiver_after(reply: &Value, receiver: &Member) -> Member {
    Member {
        id: receiver.id.clone(),
        account: receiver.account.clone(),
        token: text(&reply["login"]["token"]),
    }
}

fn end_day_body(counted_cash: i64, left_cash: i64) -> Value {
    json!({
        "counted_cash": counted_cash,
        "left_cash": left_cash,
        "note": "",
    })
}

async fn try_end_day(club: &Club, staff: &Member, body: Value) -> (StatusCode, Value) {
    club.send(Method::POST, END_DAY, &staff.token, Some(body))
        .await
}

async fn end_day(club: &Club, staff: &Member, body: Value) -> Value {
    let (status, reply) = try_end_day(club, staff, body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the end of the day answered {reply}"
    );
    reply["shift"].clone()
}

async fn statuses_of(club: &Club, member: &Member) -> Vec<String> {
    club.attendance_of(member)
        .await
        .iter()
        .map(|row| text(&row["status"]))
        .collect()
}

async fn count_shifts(club: &Club) -> usize {
    club.get(paths::SHIFTS).await.as_array().unwrap().len()
}

mod automatic_clock_in {
    use super::*;

    #[tokio::test]
    async fn tc_sha_01_login_opens_an_attendance_row() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        club.sign_in(&an, COUNTER_PC).await;
        let rows = club.attendance_of(&an).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (
                rows[0]["staff_name"].as_str(),
                rows[0]["status"].as_str(),
                rows[0]["way_in"].as_str(),
                &rows[0]["clock_out_at"],
                &rows[0]["minutes"],
            ),
            (
                Some("An"),
                Some("working"),
                Some("login"),
                &Value::Null,
                &Value::Null
            )
        );
        assert_eq!(club.count_audits("CLOCK_IN").await, 1);
    }

    #[tokio::test]
    async fn tc_sha_02_login_again_while_working_keeps_the_first_clock_in() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        club.sign_in(&an, COUNTER_PC).await;
        let first_clock_in = hours_ago(2);
        club.set_open_clock_in(&an, first_clock_in).await;
        club.sign_in(&an, STAFF_PHONE).await;
        let rows = club.attendance_of(&an).await;
        assert_eq!(
            (rows.len(), rows[0]["clock_in_at"].as_i64()),
            (1, Some(first_clock_in.0))
        );
    }

    #[tokio::test]
    async fn tc_sha_03_login_after_leaving_starts_a_second_row() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        club.set_open_clock_in(&an, hours_ago(1)).await;
        hand_over(&club, &an, &binh).await;
        club.sign_in(&an, COUNTER_PC).await;
        assert_eq!(statuses_of(&club, &an).await, ["left", "working"]);
    }

    #[tokio::test]
    async fn tc_sha_04_turn_attendance_on_for_a_role() {
        let club = Club::open().await;
        club.revoke(WAITER_ROLE, CLOCK_IN_AND_OUT).await;
        let chi = hire_chi(&club).await;
        club.sign_in(&chi, COUNTER_PC).await;
        let before = statuses_of(&club, &chi).await;
        club.grant(WAITER_ROLE, CLOCK_IN_AND_OUT).await;
        club.sign_in(&chi, COUNTER_PC).await;
        assert_eq!(before, Vec::<String>::new());
        assert_eq!(statuses_of(&club, &chi).await, ["working"]);
    }

    #[tokio::test]
    async fn tc_sha_05_the_director_is_never_clocked_in() {
        let club = Club::open().await;
        let director = club.sign_in(&club.director, COUNTER_PC).await;
        let (now, refusal) = club
            .send(Method::GET, CLOCK_NOW, &director.token, None)
            .await;
        let (clock_in, _) = club
            .send(Method::POST, CLOCK_IN, &director.token, None)
            .await;
        assert_eq!(
            (now, clock_in, refusal["code"].as_str()),
            (
                StatusCode::FORBIDDEN,
                StatusCode::FORBIDDEN,
                Some("forbidden")
            )
        );
        assert_eq!(statuses_of(&club, &director).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn tc_sha_06_a_session_of_an_earlier_day_needs_a_new_login() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        let (left, _) = club.send(Method::POST, CLOCK_OUT, &binh.token, None).await;
        club.set_session_start(&binh, hours_ago(24)).await;
        let (stale, stale_body) = club.send(Method::GET, paths::ME, &binh.token, None).await;
        let fresh = club.sign_in(&binh, COUNTER_PC).await;
        assert_eq!(left, StatusCode::OK);
        assert_eq!(
            (stale, stale_body["code"].as_str()),
            (StatusCode::UNAUTHORIZED, Some("unauthorized"))
        );
        assert_eq!(
            [
                club.session_status(&fresh).await,
                club.session_status(&an).await
            ],
            [StatusCode::OK; 2]
        );
        assert_eq!(statuses_of(&club, &binh).await, ["left", "working"]);
    }

    #[tokio::test]
    async fn tc_sha_07_a_shift_running_past_midnight_keeps_its_session() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        club.set_session_start(&an, hours_ago(24)).await;
        club.set_open_clock_in(&an, hours_ago(15)).await;
        assert_eq!(club.session_status(&an).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn tc_sha_08_default_roles_of_the_attendance_permissions() {
        let club = Club::open().await;
        let mut held = Vec::new();
        for role in [CASHIER_ROLE, MANAGER_ROLE, WAITER_ROLE, RECEPTIONIST_ROLE] {
            let codes = club.role_codes(role).await;
            held.push(
                [CLOCK_IN_AND_OUT, VIEW_ATTENDANCE, EDIT_ATTENDANCE]
                    .map(|code| codes.iter().any(|held_code| held_code == code)),
            );
        }
        assert_eq!(
            held,
            [
                [true, false, false],
                [false, true, true],
                [true, false, false],
                [true, false, false]
            ]
        );
    }

    #[test]
    #[ignore = "manual: needs a data folder of an older version"]
    fn tc_sha_09_a_running_club_receives_the_permissions_on_upgrade() {}

    #[tokio::test]
    async fn tc_sha_45_a_manager_without_cham_cong_still_manages_the_cashiers() {
        let club = Club::open().await;
        let dung = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let (hired, body) = club
            .send(
                Method::POST,
                paths::ADMIN_STAFF,
                &dung.token,
                Some(json!({
                    "account": "an",
                    "name": "An",
                    "password": PASSWORD,
                    "role_id": CASHIER_ROLE,
                })),
            )
            .await;
        let (renamed, _) = club
            .send(
                Method::PUT,
                &format!("{}/{}", paths::ADMIN_STAFF, text(&body["id"])),
                &dung.token,
                Some(json!({ "name": "An ca tối" })),
            )
            .await;
        let role_path = format!("{}/{WAITER_ROLE}", paths::ADMIN_ROLES);
        let mut codes = club.role_codes(WAITER_ROLE).await;
        codes.retain(|code| code != CLOCK_IN_AND_OUT);
        let (duty_removed, _) = club
            .send(
                Method::PUT,
                &role_path,
                &dung.token,
                Some(json!({ "codes": codes })),
            )
            .await;
        codes.push(CLOCK_IN_AND_OUT.to_owned());
        let (duty_added, _) = club
            .send(
                Method::PUT,
                &role_path,
                &dung.token,
                Some(json!({ "codes": codes })),
            )
            .await;
        codes.push(String::from("HETHONG.LOG.XEM"));
        let (power_added, _) = club
            .send(
                Method::PUT,
                &role_path,
                &dung.token,
                Some(json!({ "codes": codes })),
            )
            .await;
        assert_eq!(
            [hired, renamed, duty_removed, duty_added, power_added],
            [
                StatusCode::CREATED,
                StatusCode::OK,
                StatusCode::OK,
                StatusCode::OK,
                StatusCode::FORBIDDEN
            ]
        );
    }

    #[test]
    #[ignore = "manual: password manager of the browser"]
    fn tc_sha_52_the_browser_neither_keeps_nor_fills_the_login() {}
}

mod clock_page {
    use super::*;

    async fn read_clock(club: &Club, staff: &Member) -> (Option<i64>, Option<bool>) {
        let (status, body) = club.send(Method::GET, CLOCK_NOW, &staff.token, None).await;
        assert_eq!(status, StatusCode::OK, "the clock state answered {body}");
        (
            body["working_since"].as_i64(),
            body["is_drawer_holder"].as_bool(),
        )
    }

    #[tokio::test]
    async fn tc_sha_46_the_page_shows_since_when_the_staff_member_is_working() {
        let club = Club::open().await;
        let chi = sign_in_chi(&club).await;
        let clock_in_at = hours_ago(2);
        club.set_open_clock_in(&chi, clock_in_at).await;
        let working = read_clock(&club, &chi).await;
        club.send(Method::POST, CLOCK_OUT, &chi.token, None).await;
        assert_eq!(
            [working, read_clock(&club, &chi).await],
            [(Some(clock_in_at.0), Some(false)), (None, Some(false))]
        );
    }

    #[tokio::test]
    async fn tc_sha_47_vao_ca_starts_a_second_row_on_the_same_day() {
        let club = Club::open().await;
        let chi = sign_in_chi(&club).await;
        club.set_open_clock_in(&chi, hours_ago(2)).await;
        club.send(Method::POST, CLOCK_OUT, &chi.token, None).await;
        let (status, row) = club.send(Method::POST, CLOCK_IN, &chi.token, None).await;
        assert_eq!(
            (
                status,
                row["way_in"].as_str(),
                club.count_audits("CLOCK_IN").await
            ),
            (StatusCode::OK, Some("start"), 2)
        );
        assert_eq!(statuses_of(&club, &chi).await, ["left", "working"]);
    }

    #[tokio::test]
    async fn tc_sha_48_vao_ca_while_working_keeps_the_first_clock_in() {
        let club = Club::open().await;
        let chi = sign_in_chi(&club).await;
        let clock_in_at = hours_ago(2);
        club.set_open_clock_in(&chi, clock_in_at).await;
        let (status, row) = club.send(Method::POST, CLOCK_IN, &chi.token, None).await;
        assert_eq!(
            (status, row["clock_in_at"].as_i64()),
            (StatusCode::OK, Some(clock_in_at.0))
        );
        assert_eq!(statuses_of(&club, &chi).await, ["working"]);
    }

    #[tokio::test]
    async fn tc_sha_49_the_drawer_holder_is_sent_to_giao_ca() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        assert_eq!(
            [
                read_clock(&club, &an).await.1,
                read_clock(&club, &binh).await.1
            ],
            [Some(true), Some(false)]
        );
    }

    #[test]
    #[ignore = "manual: where the web app goes after a login"]
    fn tc_sha_50_staff_who_do_not_sell_start_on_cham_cong() {}
}

mod waiters_at_the_counter {
    use super::*;

    const WAITER_REFUSAL: &str =
        "Tài khoản Phục vụ không mở được mục này, hãy nhờ thu ngân mở giúp";

    async fn stamp(
        club: &Club,
        path: &str,
        caller: &Member,
        waiter: &Member,
        password: &str,
    ) -> (StatusCode, Value) {
        club.send(
            Method::POST,
            &fill_path_id(path, &Id::from(waiter.id.as_str())),
            &caller.token,
            Some(json!({ "password": password })),
        )
        .await
    }

    async fn listed(club: &Club, caller: &Member) -> Vec<(String, Option<i64>)> {
        let (status, body) = club
            .send(Method::GET, paths::WAITERS, &caller.token, None)
            .await;
        assert_eq!(status, StatusCode::OK, "the waiters answered {body}");
        body.as_array()
            .unwrap()
            .iter()
            .map(|waiter| (text(&waiter["name"]), waiter["working_since"].as_i64()))
            .collect()
    }

    async fn edit_staff(club: &Club, member: &Member, changes: Value) {
        let (status, body) = club
            .as_director(
                Method::PUT,
                &format!("{}/{}", paths::ADMIN_STAFF, member.id),
                Some(changes),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "editing the staff answered {body}");
    }

    async fn audits_of(club: &Club, member: &Member) -> Vec<(String, String)> {
        let staff_id = member.id.clone();
        club.state
            .db
            .call(move |conn| {
                Ok(conn
                    .prepare(
                        "SELECT action, description FROM audit_log \
                         WHERE actor_id = ?1 ORDER BY rowid",
                    )?
                    .query_map([staff_id], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?)
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn tc_sha_53_the_list_holds_the_active_waiters_who_are_clocked() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        club.hire("hoa", "Hoa", RECEPTIONIST_ROLE).await;
        club.hire("lan", "Lan", WAITER_ROLE).await;
        club.hire("dong", "Đông", WAITER_ROLE).await;
        let chi = club.hire("chi", "Chi", WAITER_ROLE).await;
        let locked = club.hire("khoa", "Khoa", WAITER_ROLE).await;
        edit_staff(&club, &locked, json!({ "active": false })).await;
        let not_clocked = club.hire("mai", "Mai", WAITER_ROLE).await;
        edit_staff(&club, &not_clocked, json!({ "denied": [CLOCK_IN_AND_OUT] })).await;
        let clock_in_at = hours_ago(2);
        club.sign_in(&chi, STAFF_PHONE).await;
        club.set_open_clock_in(&chi, clock_in_at).await;
        assert_eq!(
            listed(&club, &an).await,
            [
                (String::from("Chi"), Some(clock_in_at.0)),
                (String::from("Đông"), None),
                (String::from("Lan"), None),
            ]
        );
        for refused in [&locked, &not_clocked, &an] {
            let (status, refusal) =
                stamp(&club, paths::WAITER_CLOCK_IN, &an, refused, PASSWORD).await;
            assert_eq!(
                (status, refusal["message"].as_str()),
                (
                    StatusCode::BAD_REQUEST,
                    Some("Tài khoản này không chấm công ở mục Phục vụ")
                )
            );
        }
    }

    #[tokio::test]
    async fn tc_sha_54_a_waiter_clocks_in_and_out_on_the_counter_pc() {
        let club = Club::open().await;
        let chi = hire_chi(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let (came, arrival) = stamp(&club, paths::WAITER_CLOCK_IN, &an, &chi, PASSWORD).await;
        let first_clock_in = hours_ago(5);
        club.set_open_clock_in(&chi, first_clock_in).await;
        let (again, kept) = stamp(&club, paths::WAITER_CLOCK_IN, &an, &chi, PASSWORD).await;
        let (left, leaving) = stamp(&club, paths::WAITER_CLOCK_OUT, &an, &chi, PASSWORD).await;
        let (left_again, refusal) =
            stamp(&club, paths::WAITER_CLOCK_OUT, &an, &chi, PASSWORD).await;
        assert_eq!(
            [came, again, left, left_again],
            [
                StatusCode::OK,
                StatusCode::OK,
                StatusCode::OK,
                StatusCode::CONFLICT
            ]
        );
        assert_eq!(refusal["code"], "not_working");
        assert_eq!(
            (&arrival["way_in"], &arrival["status"]),
            (&json!("counter"), &json!("working"))
        );
        assert_eq!(kept["clock_in_at"].as_i64(), Some(first_clock_in.0));
        assert_eq!(
            (
                &leaving["way_in"],
                &leaving["way_out"],
                &leaving["status"],
                &leaving["minutes"]
            ),
            (
                &json!("counter"),
                &json!("leave"),
                &json!("left"),
                &json!(300)
            )
        );
        assert_eq!(club.attendance_of(&chi).await, [leaving]);
        assert_eq!(
            audits_of(&club, &chi).await,
            [
                ("CLOCK_IN", "Chấm giờ vào Chi · Mục Phục vụ"),
                ("CLOCK_OUT", "Chấm giờ về Chi · Ra về"),
            ]
            .map(|(action, description)| (action.to_owned(), description.to_owned()))
        );
        assert_eq!(club.session_status(&an).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn tc_sha_55_a_wrong_waiter_password_clocks_nobody_and_five_block_for_1_minute() {
        let club = Club::open().await;
        let chi = hire_chi(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        for _ in 0..5 {
            let (status, refusal) =
                stamp(&club, paths::WAITER_CLOCK_IN, &an, &chi, "saimatkhau").await;
            assert_eq!(
                (
                    status,
                    refusal["code"].as_str(),
                    refusal["message"].as_str()
                ),
                (
                    StatusCode::BAD_REQUEST,
                    Some("invalid_input"),
                    Some("Mật khẩu của phục vụ không đúng")
                )
            );
        }
        for path in [paths::WAITER_CLOCK_IN, paths::WAITER_CLOCK_OUT] {
            let (status, refusal) = stamp(&club, path, &an, &chi, PASSWORD).await;
            assert_eq!(
                (status, refusal["code"].as_str()),
                (StatusCode::TOO_MANY_REQUESTS, Some("too_many_requests"))
            );
        }
        assert_eq!(statuses_of(&club, &chi).await, Vec::<String>::new());
        assert_eq!(club.count_audits("LOGIN_FAIL").await, 5);
        assert_eq!(club.session_status(&an).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn tc_sha_56_a_waiter_clocked_in_at_the_counter_does_not_hold_the_drawer() {
        let club = Club::open().await;
        let chi = club.hire("chi", "Chi", WAITER_ROLE).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        stamp(&club, paths::WAITER_CLOCK_IN, &an, &chi, PASSWORD).await;
        club.set_open_clock_in(&chi, hours_ago(5)).await;
        let (_, clock_of_an) = club.send(Method::GET, CLOCK_NOW, &an.token, None).await;
        let (left, _) = stamp(&club, paths::WAITER_CLOCK_OUT, &an, &chi, PASSWORD).await;
        assert_eq!(clock_of_an["is_drawer_holder"], true);
        assert_eq!(left, StatusCode::OK);

        stamp(&club, paths::WAITER_CLOCK_IN, &an, &chi, PASSWORD).await;
        hand_over(&club, &an, &chi).await;
        let an = club.sign_in(&an, COUNTER_PC).await;
        let (refused, refusal) = stamp(&club, paths::WAITER_CLOCK_OUT, &an, &chi, PASSWORD).await;
        assert_eq!(
            (refused, refusal["code"].as_str()),
            (StatusCode::CONFLICT, Some("drawer_holder"))
        );
        assert_eq!(statuses_of(&club, &chi).await, ["left", "working"]);
    }

    #[tokio::test]
    async fn tc_sha_57_the_waiter_desk_is_for_the_staff_at_the_counter() {
        let club = Club::open().await;
        club.revoke(RECEPTIONIST_ROLE, MANAGE_SHIFT).await;
        let chi = club.hire("chi", "Chi", WAITER_ROLE).await;
        let hoa = club.hire_and_sign_in("hoa", "Hoa", RECEPTIONIST_ROLE).await;
        let lan = club.hire_and_sign_in("lan", "Lan", WAITER_ROLE).await;
        for (caller, message) in [
            (
                &hoa,
                "Bạn không có quyền thực hiện thao tác này (BANHANG.CHOTCA)",
            ),
            (&lan, WAITER_REFUSAL),
        ] {
            let replies = [
                club.send(Method::GET, paths::WAITERS, &caller.token, None)
                    .await,
                stamp(&club, paths::WAITER_CLOCK_IN, caller, &chi, PASSWORD).await,
                stamp(&club, paths::WAITER_CLOCK_OUT, caller, &chi, PASSWORD).await,
            ];
            for (status, refusal) in replies {
                assert_eq!(
                    (
                        status,
                        refusal["code"].as_str(),
                        refusal["message"].as_str()
                    ),
                    (StatusCode::FORBIDDEN, Some("forbidden"), Some(message))
                );
            }
        }
        assert_eq!(statuses_of(&club, &chi).await, Vec::<String>::new());
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sha_58_clock_a_waiter_in_and_out_on_the_page_phuc_vu() {}
}

mod leave_work {
    use super::*;

    #[tokio::test]
    async fn tc_sha_10_a_waiter_clocks_out_with_ra_ve() {
        let club = Club::open().await;
        let chi = sign_in_chi(&club).await;
        club.set_open_clock_in(&chi, hours_ago(5)).await;
        let (status, _) = club.send(Method::POST, CLOCK_OUT, &chi.token, None).await;
        let rows = club.attendance_of(&chi).await;
        assert_eq!(
            (
                status,
                rows[0]["status"].as_str(),
                rows[0]["way_out"].as_str(),
                rows[0]["minutes"].as_i64(),
                club.count_audits("CLOCK_OUT").await,
            ),
            (StatusCode::OK, Some("left"), Some("leave"), Some(300), 1)
        );
    }

    #[tokio::test]
    async fn tc_sha_11_the_drawer_holder_cannot_use_ra_ve() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        let (refused, refusal) = club.send(Method::POST, CLOCK_OUT, &an.token, None).await;
        let (left, _) = club.send(Method::POST, CLOCK_OUT, &binh.token, None).await;
        assert_eq!(
            (
                refused,
                refusal["code"].as_str(),
                refusal["message"].as_str(),
                left
            ),
            (
                StatusCode::CONFLICT,
                Some("drawer_holder"),
                Some("Bạn đang giữ két, hãy giao ca hoặc kết thúc ngày làm việc"),
                StatusCode::OK
            )
        );
        assert_eq!(statuses_of(&club, &an).await, ["working"]);
        assert_eq!(statuses_of(&club, &binh).await, ["left"]);
    }

    #[tokio::test]
    async fn tc_sha_12_dang_xuat_does_not_clock_out() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let (status, _) = club
            .send(Method::POST, paths::AUTH_LOGOUT, &an.token, None)
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(statuses_of(&club, &an).await, ["working"]);
    }
}

mod forgotten_clock_out {
    use super::*;

    #[tokio::test]
    async fn tc_sha_13_a_row_open_over_16_hours_is_marked_quen_cham_ve() {
        let club = Club::open().await;
        let dung = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        club.set_open_clock_in(&an, hours_ago(16).plus_minutes(1))
            .await;
        club.set_open_clock_in(&binh, hours_ago(17).plus_minutes(59))
            .await;
        let (status, body) = club.send(Method::GET, ATTENDANCE, &dung.token, None).await;
        let row_of = |member: &Member| {
            body["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["staff_id"] == member.id.as_str())
                .cloned()
                .unwrap()
        };
        assert_eq!(status, StatusCode::OK);
        assert_eq!(row_of(&an)["status"], "working");
        assert_eq!(
            (
                &row_of(&binh)["status"],
                &row_of(&binh)["clock_out_at"],
                &row_of(&binh)["minutes"]
            ),
            (&json!("forgotten"), &Value::Null, &Value::Null)
        );
    }

    #[tokio::test]
    async fn tc_sha_14_login_after_a_forgotten_row_opens_a_new_one() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        club.set_open_clock_in(&an, hours_ago(20)).await;
        club.sign_in(&an, COUNTER_PC).await;
        assert_eq!(statuses_of(&club, &an).await, ["forgotten", "working"]);
    }
}

mod shift_cash_count {
    use super::*;

    const HANDED_OVER: i64 = 1_640_000;
    const MAX_COUNTED: i64 = 10_000_000_000;

    #[tokio::test]
    async fn tc_sha_15_the_cash_handed_over_is_the_opening_cash_of_the_next_shift() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let reply = hand_over_cash(&club, &an, &binh, HANDED_OVER).await;
        let binh = receiver_after(&reply, &binh);
        let sold = club.sell("sess-1", clock::now(), PayMethod::Cash).await;
        let (_, preview) = club
            .send(Method::GET, paths::SHIFT_PREVIEW, &binh.token, None)
            .await;
        let shift = end_day(&club, &binh, end_day_body(HANDED_OVER + sold, 0)).await;
        assert_eq!(
            (
                preview["opening_cash"].as_i64(),
                preview["expected_cash"].as_i64(),
                shift["lost"].as_i64(),
                shift["excess"].as_i64(),
            ),
            (
                Some(HANDED_OVER),
                Some(HANDED_OVER + sold),
                Some(0),
                Some(0)
            )
        );
    }

    #[tokio::test]
    async fn tc_sha_16_the_shift_records_the_transfers_of_the_machine_only() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let sold = club.sell("sess-1", clock::now(), PayMethod::Transfer).await;
        let shift = end_day(&club, &an, end_day_body(0, 0)).await;
        assert_eq!(
            (
                shift["computed_transfer"].as_i64(),
                &shift["counted_transfer"],
                shift["transfer_lost"].as_i64(),
                shift["transfer_excess"].as_i64(),
            ),
            (Some(sold), &Value::Null, Some(0), Some(0))
        );
    }

    #[tokio::test]
    async fn tc_sha_17_cancelled_and_late_bills_in_the_count() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let early = club.sell("sess-1", hours_ago(3), PayMethod::Cash).await;
        hand_over_cash(&club, &an, &binh, early).await;
        let late_paid_at = hours_ago(1);
        let late = club.sell("sess-2", late_paid_at, PayMethod::Cash).await;
        let with_late = club.get(paths::SHIFT_PREVIEW).await;
        let late_bill = bia_core::testkit::bill_id("sess-2", late_paid_at);
        let (cancelled, _) = club
            .as_director(
                Method::POST,
                &common::bill_path(paths::BILL_CANCEL, &late_bill),
                Some(json!({ "reason": "Nhập nhầm" })),
            )
            .await;
        let without_late = club.get(paths::SHIFT_PREVIEW).await;
        assert_eq!(cancelled, StatusCode::OK);
        assert_eq!(
            (
                with_late["cash"].as_i64(),
                with_late["late_bill_count"].as_i64(),
                without_late["cash"].as_i64(),
                without_late["bill_count"].as_i64(),
            ),
            (Some(late), Some(1), Some(0), Some(0))
        );
    }

    #[tokio::test]
    async fn tc_sha_18_amounts_and_note_out_of_range_are_refused() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let mut long_note = end_day_body(0, 0);
        long_note["note"] = json!("x".repeat(301));
        let mut refusals = Vec::new();
        for body in [
            end_day_body(-1, 0),
            end_day_body(MAX_COUNTED + 1, 0),
            long_note,
        ] {
            let (status, reply) = try_end_day(&club, &an, body).await;
            refusals.push((status, reply["code"].as_str().map(str::to_owned)));
        }
        assert_eq!(
            refusals,
            vec![(StatusCode::BAD_REQUEST, Some(String::from("invalid_input"))); 3]
        );
        assert_eq!(count_shifts(&club).await, 0);
    }
}

mod shift_handover {
    use super::*;

    #[tokio::test]
    async fn tc_sha_19_hand_the_shift_over() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        club.set_open_clock_in(&an, hours_ago(8)).await;
        let reply = hand_over_cash(&club, &an, &binh, 1_640_000).await;
        let an_row = club.attendance_of(&an).await[0].clone();
        let binh_row = club.attendance_of(&binh).await[0].clone();
        assert_eq!(
            (
                reply["shift"]["kind"].as_str(),
                reply["shift"]["receiver_name"].as_str(),
                reply["shift"]["note"].as_str(),
                reply["login"]["me"]["id"].as_str(),
            ),
            (
                Some("handover"),
                Some("Bình"),
                Some("đổi 1tr5"),
                Some(binh.id.as_str())
            )
        );
        assert_eq!(
            (
                an_row["status"].as_str(),
                an_row["way_out"].as_str(),
                an_row["minutes"].as_i64()
            ),
            (Some("left"), Some("handover"), Some(480))
        );
        assert_eq!(
            (
                binh_row["status"].as_str(),
                binh_row["way_in"].as_str(),
                &binh_row["clock_in_at"]
            ),
            (Some("working"), Some("handover"), &an_row["clock_out_at"])
        );
        assert_eq!(
            [
                club.session_status(&an).await,
                club.session_status(&receiver_after(&reply, &binh)).await
            ],
            [StatusCode::UNAUTHORIZED, StatusCode::OK]
        );
        assert_eq!(club.count_audits("SHIFT_CLOSE").await, 1);
    }

    #[tokio::test]
    async fn tc_sha_20_a_receiver_already_working_keeps_the_first_clock_in() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        let first_clock_in = hours_ago(2);
        club.set_open_clock_in(&binh, first_clock_in).await;
        hand_over(&club, &an, &binh).await;
        let rows = club.attendance_of(&binh).await;
        assert_eq!(
            (
                rows.len(),
                rows[0]["clock_in_at"].as_i64(),
                rows[0]["status"].as_str()
            ),
            (1, Some(first_clock_in.0), Some("working"))
        );
    }

    #[tokio::test]
    async fn tc_sha_21_a_wrong_receiver_password_changes_nothing() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let (status, refusal) = try_handover(&club, &an, &binh, "saimatkhau").await;
        assert_eq!(
            (
                status,
                refusal["code"].as_str(),
                refusal["message"].as_str()
            ),
            (
                StatusCode::BAD_REQUEST,
                Some("invalid_input"),
                Some("Mật khẩu người nhận ca không đúng")
            )
        );
        assert_eq!(count_shifts(&club).await, 0);
        assert_eq!(statuses_of(&club, &an).await, ["working"]);
        assert_eq!(club.session_status(&an).await, StatusCode::OK);
        assert_eq!(statuses_of(&club, &binh).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn tc_sha_22_five_wrong_receiver_passwords_block_for_1_minute() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        for _ in 0..5 {
            try_handover(&club, &an, &binh, "saimatkhau").await;
        }
        let (status, refusal) = try_handover(&club, &an, &binh, PASSWORD).await;
        assert_eq!(
            (status, refusal["code"].as_str()),
            (StatusCode::TOO_MANY_REQUESTS, Some("too_many_requests"))
        );
        assert_eq!(count_shifts(&club).await, 0);
    }

    #[tokio::test]
    async fn tc_sha_23_who_can_receive_a_shift() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let chi = hire_chi(&club).await;
        let dung = hire_dung(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let (locked, _) = club
            .as_director(
                Method::PUT,
                &format!("{}/{}", paths::ADMIN_STAFF, binh.id),
                Some(json!({ "active": false })),
            )
            .await;
        let (_, receivers) = club.send(Method::GET, RECEIVERS, &an.token, None).await;
        let is_listed = |member: &Member| {
            receivers
                .as_array()
                .unwrap()
                .iter()
                .any(|receiver| receiver["id"] == member.id.as_str())
        };
        assert_eq!(locked, StatusCode::OK);
        assert_eq!(
            [&dung, &an, &binh, &chi].map(is_listed),
            [true, false, false, false]
        );
        for refused in [&an, &binh, &chi] {
            let (status, refusal) = try_handover(&club, &an, refused, PASSWORD).await;
            assert_eq!(
                (status, refusal["code"].as_str()),
                (StatusCode::BAD_REQUEST, Some("invalid_input"))
            );
        }
        assert_eq!(count_shifts(&club).await, 0);
    }

    #[tokio::test]
    async fn tc_sha_24_a_receiver_without_cham_cong_gets_no_attendance_row() {
        let club = Club::open().await;
        let dung = hire_dung(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        hand_over(&club, &an, &dung).await;
        assert_eq!(statuses_of(&club, &an).await, ["left"]);
        assert_eq!(statuses_of(&club, &dung).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn tc_sha_25_the_shift_needs_chot_ca() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        let chi = sign_in_chi(&club).await;
        let (preview, _) = club
            .send(Method::GET, paths::SHIFT_PREVIEW, &chi.token, None)
            .await;
        let (receivers, _) = club.send(Method::GET, RECEIVERS, &chi.token, None).await;
        let (handover, _) = try_handover(&club, &chi, &an, PASSWORD).await;
        let (ended, _) = try_end_day(&club, &chi, end_day_body(0, 0)).await;
        assert!(
            !club
                .role_codes(WAITER_ROLE)
                .await
                .contains(&MANAGE_SHIFT.to_owned())
        );
        assert_eq!(
            [preview, receivers, handover, ended],
            [StatusCode::FORBIDDEN; 4]
        );
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sha_26_the_handover_dialog() {}

    #[test]
    #[ignore = "manual: needs a phone and a stopped server"]
    fn tc_sha_27_no_handover_while_the_counter_pc_is_off() {}

    #[test]
    #[ignore = "manual: keyboard of the page"]
    fn tc_sha_51_enter_does_nothing() {}
}

mod end_of_working_day {
    use super::*;

    #[tokio::test]
    async fn tc_sha_28_end_the_day_for_everyone_still_working() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        club.set_open_clock_in(&an, hours_ago(8)).await;
        club.set_open_clock_in(&binh, hours_ago(3)).await;
        let preview = club.get(paths::SHIFT_PREVIEW).await;
        let mut working: Vec<&str> = preview["working_staff"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|staff| staff["name"].as_str())
            .collect();
        working.sort_unstable();
        let shift = end_day(&club, &an, end_day_body(0, 0)).await;
        let an_row = club.attendance_of(&an).await[0].clone();
        let binh_row = club.attendance_of(&binh).await[0].clone();
        assert_eq!(working, ["An", "Bình"]);
        assert_eq!(
            (shift["kind"].as_str(), &shift["receiver_id"]),
            (Some("end_day"), &Value::Null)
        );
        assert_eq!(
            [&an_row, &binh_row].map(|row| (
                row["status"].as_str(),
                row["way_out"].as_str(),
                row["minutes"].as_i64()
            )),
            [
                (Some("left"), Some("end_day"), Some(480)),
                (Some("left"), Some("end_day"), Some(180))
            ]
        );
        assert_eq!(an_row["clock_out_at"], binh_row["clock_out_at"]);
        assert_eq!(club.session_status(&an).await, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn tc_sha_29_the_cash_left_in_the_drawer_opens_the_next_day() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        end_day(&club, &an, end_day_body(2_000_000, 500_000)).await;
        let preview = club.get(paths::SHIFT_PREVIEW).await;
        assert_eq!(preview["opening_cash"].as_i64(), Some(500_000));
    }

    #[tokio::test]
    async fn tc_sha_30_the_cash_left_cannot_exceed_the_cash_counted() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let (status, refusal) = try_end_day(&club, &an, end_day_body(500_000, 500_001)).await;
        assert_eq!(
            (status, refusal["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_input"))
        );
        assert_eq!(count_shifts(&club).await, 0);
        assert_eq!(statuses_of(&club, &an).await, ["working"]);
    }

    #[tokio::test]
    async fn tc_sha_31_running_tables_warn_but_do_not_block() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        club.start_table("sess-running").await;
        let preview = club.get(paths::SHIFT_PREVIEW).await;
        end_day(&club, &an, end_day_body(0, 0)).await;
        assert_eq!(
            (
                preview["open_table_count"].as_i64(),
                count_shifts(&club).await
            ),
            (Some(1), 1)
        );
    }

    #[tokio::test]
    async fn tc_sha_32_a_forgotten_row_stays_forgotten() {
        let club = Club::open().await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        club.set_open_clock_in(&binh, hours_ago(20)).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        end_day(&club, &an, end_day_body(0, 0)).await;
        assert_eq!(statuses_of(&club, &an).await, ["left"]);
        assert_eq!(statuses_of(&club, &binh).await, ["forgotten"]);
    }
}

mod shift_history {
    use super::*;

    #[tokio::test]
    async fn tc_sha_33_the_closed_shifts() {
        let club = Club::open().await;
        let binh = hire_binh(&club).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let reply = hand_over(&club, &an, &binh).await;
        end_day(&club, &receiver_after(&reply, &binh), end_day_body(0, 0)).await;
        let shifts = club.get(paths::SHIFTS).await;
        let lines: Vec<_> = shifts
            .as_array()
            .unwrap()
            .iter()
            .map(|shift| {
                (
                    shift["kind"].as_str(),
                    shift["staff_name"].as_str(),
                    shift["receiver_name"].as_str(),
                )
            })
            .collect();
        assert_eq!(
            lines,
            [
                (Some("end_day"), Some("Bình"), None),
                (Some("handover"), Some("An"), Some("Bình"))
            ]
        );
    }

    #[tokio::test]
    async fn tc_sha_34_the_history_needs_doanh_thu() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let (status, _) = club.send(Method::GET, paths::SHIFTS, &an.token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

mod own_attendance {
    use super::*;

    #[tokio::test]
    async fn tc_sha_35_staff_see_only_their_own_hours() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        let (status, body) = club.send(Method::GET, MINE, &an.token, None).await;
        let owners: Vec<_> = body["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["staff_id"].as_str())
            .collect();
        let keys: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            (status, owners, keys),
            (
                StatusCode::OK,
                vec![Some(an.id.as_str())],
                vec!["rows", "total_minutes"]
            )
        );
    }

    #[tokio::test]
    async fn tc_sha_36_own_attendance_needs_cham_cong() {
        let club = Club::open().await;
        club.revoke(WAITER_ROLE, CLOCK_IN_AND_OUT).await;
        let chi = sign_in_chi(&club).await;
        let mut statuses = Vec::new();
        for (method, path) in [
            (Method::GET, MINE),
            (Method::GET, CLOCK_NOW),
            (Method::POST, CLOCK_IN),
            (Method::POST, CLOCK_OUT),
        ] {
            statuses.push(club.send(method, path, &chi.token, None).await.0);
        }
        assert_eq!(statuses, [StatusCode::FORBIDDEN; 4]);
    }
}

mod all_staff_attendance {
    use super::*;

    #[tokio::test]
    async fn tc_sha_37_filter_by_period_and_staff() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        let binh = hire_binh(&club).await;
        club.record_work(&an, local_time_on(day_before_today(10), 8, 0), 480)
            .await;
        club.record_work(&an, local_time_on(day_before_today(5), 8, 0), 300)
            .await;
        club.record_work(&binh, local_time_on(day_before_today(5), 8, 0), 240)
            .await;
        let last_7_days = format!(
            "{ATTENDANCE}?from={}",
            local_time_on(day_before_today(7), 0, 0).0
        );
        let everyone = club.get(&last_7_days).await;
        let only_an = club.get(&format!("{last_7_days}&staff_id={}", an.id)).await;
        assert_eq!(
            [&everyone, &only_an].map(|body| (
                body["rows"].as_array().map(Vec::len),
                body["total_minutes"].as_i64()
            )),
            [(Some(2), Some(540)), (Some(1), Some(300))]
        );
    }

    #[tokio::test]
    async fn tc_sha_38_the_working_day_is_the_calendar_day_of_the_clock_in() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        let day = day_before_today(5);
        club.record_work(&an, local_time_on(day, 7, 50), 250).await;
        club.record_work(&an, local_time_on(day, 17, 0), 480).await;
        let rows = club.attendance_of(&an).await;
        let expected_day = day.to_string();
        assert_eq!(
            rows.iter()
                .map(|row| (row["day"].as_str(), row["minutes"].as_i64()))
                .collect::<Vec<_>>(),
            [
                (Some(expected_day.as_str()), Some(250)),
                (Some(expected_day.as_str()), Some(480))
            ]
        );
    }

    #[tokio::test]
    async fn tc_sha_39_all_staff_attendance_needs_xem_gio_cong() {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let dung = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let (as_an, _) = club.send(Method::GET, ATTENDANCE, &an.token, None).await;
        let (as_dung, _) = club.send(Method::GET, ATTENDANCE, &dung.token, None).await;
        assert_eq!([as_an, as_dung], [StatusCode::FORBIDDEN, StatusCode::OK]);
    }
}

mod attendance_correction {
    use super::*;

    #[tokio::test]
    async fn tc_sha_40_correct_a_row() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        let dung = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let from = local_time_on(day_before_today(5), 8, 0);
        let row_id = club.record_work(&an, from, 480).await;
        let edits_before = club.count_audits("ATTENDANCE_EDIT").await;
        let (status, _) = club
            .correct(&dung.token, &row_id, from, from.plus_minutes(450), "Về sớm")
            .await;
        let row = club.attendance_of(&an).await[0].clone();
        assert_eq!(
            (
                status,
                row["status"].as_str(),
                row["minutes"].as_i64(),
                row["reason"].as_str(),
                club.count_audits("ATTENDANCE_EDIT").await - edits_before,
            ),
            (
                StatusCode::OK,
                Some("corrected"),
                Some(450),
                Some("Về sớm"),
                1
            )
        );
    }

    #[tokio::test]
    async fn tc_sha_41_fix_a_forgotten_clock_out() {
        let club = Club::open().await;
        let dung = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let from_on_screen = whole_minute(hours_ago(20));
        let from = UtcMs(from_on_screen.0 + 32_000);
        club.set_open_clock_in(&an, from).await;
        let row_id = text(&club.attendance_of(&an).await[0]["id"]);
        let (status, _) = club
            .correct(
                &dung.token,
                &row_id,
                from,
                from_on_screen.plus_minutes(480),
                "Quên bấm",
            )
            .await;
        let row = club.attendance_of(&an).await[0].clone();
        assert_eq!(
            (status, row["status"].as_str(), row["minutes"].as_i64()),
            (StatusCode::OK, Some("corrected"), Some(480))
        );
    }

    #[tokio::test]
    async fn tc_sha_42_corrections_that_are_refused() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        let older = local_time_on(day_before_today(6), 8, 0);
        let newer = local_time_on(day_before_today(5), 8, 0);
        let row_id = club.record_work(&an, older, 480).await;
        club.record_work(&an, newer, 480).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        let director = &club.director.token;
        for (clock_in, clock_out, reason) in [
            (older, older, "Sửa"),
            (older, clock::now().plus_minutes(60), "Sửa"),
            (newer.plus_minutes(60), newer.plus_minutes(120), "Sửa"),
            (older, older.plus_minutes(420), "   "),
        ] {
            let (status, refusal) = club
                .correct(director, &row_id, clock_in, clock_out, reason)
                .await;
            assert_eq!(
                (status, refusal["code"].as_str()),
                (StatusCode::BAD_REQUEST, Some("invalid_input"))
            );
        }
        let working = club.attendance_of(&binh).await[0].clone();
        let (still_working, refusal) = club
            .correct(
                director,
                &text(&working["id"]),
                hours_ago(3),
                hours_ago(1),
                "Sửa",
            )
            .await;
        assert_eq!(
            (still_working, refusal["code"].as_str()),
            (StatusCode::CONFLICT, Some("still_working"))
        );
        assert_eq!(club.attendance_of(&an).await[0]["minutes"], 480);
    }

    #[tokio::test]
    async fn tc_sha_43_a_correction_needs_sua_gio_cong() {
        let club = Club::open().await;
        let an = hire_an(&club).await;
        let binh = club.hire_and_sign_in("binh", "Bình", CASHIER_ROLE).await;
        let from = local_time_on(day_before_today(5), 8, 0);
        let row_id = club.record_work(&an, from, 480).await;
        let (status, _) = club
            .correct(&binh.token, &row_id, from, from.plus_minutes(600), "Sửa")
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(club.attendance_of(&an).await[0]["minutes"], 480);
    }
}

mod attendance_excel_export {
    use super::*;

    #[tokio::test]
    async fn tc_sha_44_export_the_filtered_hours() {
        let club = Club::open().await;
        let an = club.hire("an", "Trần An", CASHIER_ROLE).await;
        let binh = club.hire("binh", "Lê Bình", CASHIER_ROLE).await;
        let from = local_time_on(day_before_today(5), 8, 0);
        club.record_work(&an, from, 480).await;
        club.record_work(&binh, from, 480).await;
        let dung = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let an = club.sign_in(&an, COUNTER_PC).await;
        let path = format!("{ATTENDANCE_EXPORT}?staff_id={}", an.id);
        let file = club.download(&path, &dung.token).await;
        let refused = club.download(&path, &an.token).await;
        assert_eq!(
            (file.status, file.headers[CONTENT_TYPE].to_str().unwrap()),
            (StatusCode::OK, XLSX_MIME)
        );
        let strings = file.read_part("xl/sharedStrings.xml");
        assert!(strings.contains("Trần An"));
        assert!(!strings.contains("Lê Bình"));
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
    }
}
