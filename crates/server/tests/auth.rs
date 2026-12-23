use std::net::SocketAddr;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{Method, Request, StatusCode};
use bia_core::auth::{AuthState, LoginReply};
use bia_core::catalog::StaffBrief;
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::sync::paths;
use bia_server::app::test_support::open_seeded_state;
use bia_server::app::{AppState, router};
use bia_server::error::codes;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const PHONE: ([u8; 4], u16) = ([192, 168, 1, 20], 50_000);
const PHONE_IP: &str = "192.168.1.20";
const ACCOUNT: &str = "chuquan";
const PASSWORD: &str = "viet1234";
const WRONG_PASSWORD: &str = "viet9999";

struct Club {
    _dir: TempDir,
    state: AppState,
    app: Router,
}

impl Club {
    async fn open() -> Club {
        let (dir, state) = open_seeded_state().await;
        let app = router(state.clone()).layer(MockConnectInfo(SocketAddr::from(PHONE)));
        Club {
            _dir: dir,
            state,
            app,
        }
    }

    async fn open_with_director() -> Club {
        let club = Club::open().await;
        assert_eq!(club.set_up(PASSWORD).await.0, StatusCode::OK);
        club
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let builder = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, "localhost");
        let builder = match token {
            Some(token) => builder.header(AUTHORIZATION, format!("Bearer {token}")),
            None => builder,
        };
        let request = match body {
            Some(json) => builder
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string())),
            None => builder.body(Body::empty()),
        }
        .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    async fn set_up(&self, password: &str) -> (StatusCode, Value) {
        self.send(
            Method::POST,
            paths::AUTH_SETUP,
            None,
            Some(json!({ "name": "Chủ quán", "account": ACCOUNT, "password": password })),
        )
        .await
    }

    async fn set_up_with(&self, name: &str, account: &str, password: &str) -> (StatusCode, Value) {
        self.send(
            Method::POST,
            paths::AUTH_SETUP,
            None,
            Some(json!({ "name": name, "account": account, "password": password })),
        )
        .await
    }

    async fn log_in(&self, account: &str, password: &str) -> (StatusCode, Value) {
        self.send(
            Method::POST,
            paths::AUTH_LOGIN,
            None,
            Some(json!({ "account": account, "password": password, "device_id": "dev-phone" })),
        )
        .await
    }

    async fn log_in_statuses(&self, passwords: &[&str]) -> Vec<StatusCode> {
        let mut statuses = Vec::new();
        for password in passwords {
            statuses.push(self.log_in(ACCOUNT, password).await.0);
        }
        statuses
    }

    async fn token_of_login(&self) -> String {
        let (status, body) = self.log_in(ACCOUNT, PASSWORD).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_value::<LoginReply>(body).unwrap().token
    }

    async fn needs_setup(&self) -> bool {
        let (_, body) = self.send(Method::GET, paths::AUTH_STATE, None, None).await;
        serde_json::from_value::<AuthState>(body)
            .unwrap()
            .needs_setup
    }

    async fn me_with(&self, token: &str) -> (StatusCode, Value) {
        self.send(Method::GET, paths::ME, Some(token), None).await
    }

    async fn lock_the_director(&self) {
        self.state
            .db
            .call(|conn| Ok(conn.execute("UPDATE staff SET active = 0", [])?))
            .await
            .unwrap();
    }

    async fn audit_rows(&self) -> Vec<(String, Option<String>, String, String)> {
        self.state
            .db
            .call(|conn| {
                let mut statement = conn.prepare(
                    "SELECT action, actor_id, record_id, source FROM audit_log ORDER BY id",
                )?;
                let rows = statement
                    .query_map([], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await
            .unwrap()
    }
}

async fn needs_setup_before_and_after_setup() -> (bool, bool) {
    let club = Club::open().await;
    let before = club.needs_setup().await;
    club.set_up(PASSWORD).await;
    (before, club.needs_setup().await)
}

async fn setup_reply_and_me_read_with_its_token() -> (StatusCode, LoginReply, (StatusCode, Value)) {
    let club = Club::open().await;
    let (status, body) = club.set_up(PASSWORD).await;
    let reply: LoginReply = serde_json::from_value(body).unwrap();
    let me = club.me_with(&reply.token).await;
    (status, reply, me)
}

async fn second_setup_reply() -> (StatusCode, Value) {
    let club = Club::open_with_director().await;
    club.set_up("another-password").await
}

async fn invalid_setup_replies() -> Vec<(StatusCode, Value)> {
    let club = Club::open().await;
    vec![
        club.set_up_with(" ", ACCOUNT, PASSWORD).await,
        club.set_up_with("Chủ quán", "  ", PASSWORD).await,
        club.set_up_with("Chủ quán", ACCOUNT, "12345").await,
    ]
}

async fn catalog_staff_and_version_after_setup() -> (Vec<StaffBrief>, i64) {
    let club = Club::open_with_director().await;
    let catalog = club.state.catalog.read().await;
    (catalog.staff.clone(), catalog.version)
}

async fn wrong_login_replies() -> Vec<(StatusCode, Value)> {
    let club = Club::open_with_director().await;
    vec![
        club.log_in(ACCOUNT, WRONG_PASSWORD).await,
        club.log_in("nobody", PASSWORD).await,
    ]
}

async fn names_read_with_tokens_of_logins_as(accounts: &[&str]) -> Vec<(StatusCode, Value)> {
    let club = Club::open_with_director().await;
    let mut names = Vec::new();
    for account in accounts {
        let (status, body) = club.log_in(account, PASSWORD).await;
        assert_eq!(status, StatusCode::OK);
        let reply: LoginReply = serde_json::from_value(body).unwrap();
        let (me_status, me) = club.me_with(&reply.token).await;
        names.push((me_status, me["name"].clone()));
    }
    names
}

async fn statuses_of_me_and_logout_without_a_token() -> (StatusCode, StatusCode) {
    let club = Club::open_with_director().await;
    let (me_status, _) = club.send(Method::GET, paths::ME, None, None).await;
    let (logout_status, _) = club
        .send(Method::POST, paths::AUTH_LOGOUT, None, None)
        .await;
    (me_status, logout_status)
}

async fn statuses_of_six_logins_after_five_wrong() -> Vec<StatusCode> {
    let club = Club::open_with_director().await;
    club.log_in_statuses(&[
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        PASSWORD,
    ])
    .await
}

async fn statuses_when_a_good_login_comes_between_failures() -> Vec<StatusCode> {
    let club = Club::open_with_director().await;
    club.log_in_statuses(&[
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
        WRONG_PASSWORD,
    ])
    .await
}

async fn login_reply_of_a_locked_director() -> (StatusCode, Value) {
    let club = Club::open_with_director().await;
    club.lock_the_director().await;
    club.log_in(ACCOUNT, PASSWORD).await
}

async fn logout_status_and_me_with_the_old_token() -> (StatusCode, StatusCode, Value) {
    let club = Club::open_with_director().await;
    let token = club.token_of_login().await;
    let (logout_status, _) = club
        .send(Method::POST, paths::AUTH_LOGOUT, Some(&token), None)
        .await;
    let (me_status, me_body) = club.me_with(&token).await;
    (logout_status, me_status, me_body)
}

async fn audit_rows_of_setup_failure_login_and_logout()
-> (Vec<(String, Option<String>, String, String)>, String) {
    let club = Club::open_with_director().await;
    club.log_in(ACCOUNT, WRONG_PASSWORD).await;
    let token = club.token_of_login().await;
    club.send(Method::POST, paths::AUTH_LOGOUT, Some(&token), None)
        .await;
    let director_id = club.state.catalog.read().await.staff[0].id.to_string();
    (club.audit_rows().await, director_id)
}

fn code_of(reply: &(StatusCode, Value)) -> (StatusCode, &Value) {
    (reply.0, &reply.1["code"])
}

#[tokio::test]
async fn the_shop_needs_setup_until_the_director_is_created() {
    assert_eq!(needs_setup_before_and_after_setup().await, (true, false));
}

#[tokio::test]
async fn setup_creates_the_director_and_signs_them_in() {
    let (status, reply, me) = setup_reply_and_me_read_with_its_token().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (reply.me.name.as_str(), reply.me.role.as_str()),
        ("Chủ quán", "Giám đốc")
    );
    assert!(perm::ALL_CODES.iter().all(|code| reply.me.perms.has(code)));
    assert_eq!(
        me,
        (StatusCode::OK, serde_json::to_value(&reply.me).unwrap())
    );
}

#[tokio::test]
async fn a_second_setup_is_refused_with_409() {
    let reply = second_setup_reply().await;
    assert_eq!(
        code_of(&reply),
        (StatusCode::CONFLICT, &Value::from(codes::ALREADY_SET_UP))
    );
}

#[tokio::test]
async fn setup_refuses_a_blank_name_a_blank_account_or_a_short_password() {
    let replies = invalid_setup_replies().await;
    assert_eq!(
        replies.iter().map(code_of).collect::<Vec<_>>(),
        vec![(StatusCode::BAD_REQUEST, &Value::from(codes::INVALID_INPUT)); 3]
    );
    assert_eq!(
        replies[2].1["message"],
        Value::from("Mật khẩu phải có ít nhất 6 ký tự")
    );
}

#[tokio::test]
async fn setup_adds_the_director_to_the_shared_catalog() {
    let (staff, version) = catalog_staff_and_version_after_setup().await;
    assert_eq!(
        staff
            .iter()
            .map(|brief| (brief.name.as_str(), brief.role_id.clone(), brief.active))
            .collect::<Vec<_>>(),
        vec![("Chủ quán", Id::from("role-1"), true)]
    );
    assert_eq!(version, 2);
}

#[tokio::test]
async fn a_wrong_password_or_an_unknown_account_is_401() {
    let replies = wrong_login_replies().await;
    assert_eq!(
        replies.iter().map(code_of).collect::<Vec<_>>(),
        vec![(StatusCode::UNAUTHORIZED, &Value::from(codes::INVALID_LOGIN)); 2]
    );
}

#[tokio::test]
async fn the_token_of_a_good_login_reads_me_whatever_the_account_letter_case() {
    assert_eq!(
        names_read_with_tokens_of_logins_as(&[ACCOUNT, "ChuQuan", "  chuquan "]).await,
        vec![(StatusCode::OK, Value::from("Chủ quán")); 3]
    );
}

#[tokio::test]
async fn the_sixth_login_after_five_wrong_ones_within_a_minute_is_429() {
    assert_eq!(
        statuses_of_six_logins_after_five_wrong().await,
        [
            [StatusCode::UNAUTHORIZED; 5].as_slice(),
            &[StatusCode::TOO_MANY_REQUESTS]
        ]
        .concat()
    );
}

#[tokio::test]
async fn a_good_login_clears_the_earlier_failures() {
    assert_eq!(
        statuses_when_a_good_login_comes_between_failures().await,
        [
            [StatusCode::UNAUTHORIZED; 4].as_slice(),
            &[StatusCode::OK],
            &[StatusCode::UNAUTHORIZED; 5],
            &[StatusCode::TOO_MANY_REQUESTS]
        ]
        .concat()
    );
}

#[tokio::test]
async fn a_locked_account_is_401_even_with_the_right_password() {
    let reply = login_reply_of_a_locked_director().await;
    assert_eq!(
        code_of(&reply),
        (
            StatusCode::UNAUTHORIZED,
            &Value::from(codes::ACCOUNT_LOCKED)
        )
    );
}

#[tokio::test]
async fn logout_ends_the_session_of_its_token() {
    let (logout_status, me_status, me_body) = logout_status_and_me_with_the_old_token().await;
    assert_eq!(logout_status, StatusCode::NO_CONTENT);
    assert_eq!(
        (me_status, &me_body["code"]),
        (StatusCode::UNAUTHORIZED, &Value::from(codes::UNAUTHORIZED))
    );
}

#[tokio::test]
async fn me_and_logout_without_a_token_are_401() {
    assert_eq!(
        statuses_of_me_and_logout_without_a_token().await,
        (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED)
    );
}

#[tokio::test]
async fn setup_login_failure_login_and_logout_are_audited_with_the_client_ip() {
    let (rows, director_id) = audit_rows_of_setup_failure_login_and_logout().await;
    let director = Some(director_id.clone());
    assert_eq!(
        rows,
        vec![
            (
                String::from("DATA_ADD"),
                director.clone(),
                director_id.clone(),
                String::from(PHONE_IP)
            ),
            (
                String::from("LOGIN_FAIL"),
                None,
                String::from(ACCOUNT),
                String::from(PHONE_IP)
            ),
            (
                String::from("LOGIN"),
                director.clone(),
                director_id.clone(),
                String::from(PHONE_IP)
            ),
            (
                String::from("LOGOUT"),
                director,
                director_id,
                String::from(PHONE_IP)
            ),
        ]
    );
}
