use std::net::SocketAddr;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{Method, Request, StatusCode};
use bia_core::sync::{ServerEvent, event_kinds, paths};
use bia_server::app::test_support::open_seeded_state;
use bia_server::app::{AppState, router};
use bia_server::error::codes;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const PHONE: ([u8; 4], u16) = ([192, 168, 1, 20], 50_000);
const PHONE_IP: &str = "192.168.1.20";
const DIRECTOR_ACCOUNT: &str = "chuquan";
const DIRECTOR_PASSWORD: &str = "viet1234";
const CASHIER_ACCOUNT: &str = "thungan";
const CASHIER_PASSWORD: &str = "matkhau1";
const MANAGER_ROLE: &str = "role-2";
const CASHIER_ROLE: &str = "role-3";
const DIRECTOR_ROLE: &str = "role-1";
const WAITER_ROLE: &str = "role-4";
const LOG_VIEW: &str = "HETHONG.LOG.XEM";
const NOT_DIRECTOR_REASON: &str = "Chỉ giám đốc mới được thao tác trên tài khoản giám đốc";

struct Shop {
    _dir: TempDir,
    state: AppState,
    app: Router,
    director_token: String,
}

struct Hired {
    id: String,
    token: String,
}

impl Shop {
    async fn open() -> Shop {
        let (dir, state) = open_seeded_state().await;
        let app = router(state.clone()).layer(MockConnectInfo(SocketAddr::from(PHONE)));
        let mut shop = Shop {
            _dir: dir,
            state,
            app,
            director_token: String::new(),
        };
        let (status, body) = shop
            .send(
                Method::POST,
                paths::AUTH_SETUP,
                None,
                Some(json!({
                    "name": "Chủ quán",
                    "account": DIRECTOR_ACCOUNT,
                    "password": DIRECTOR_PASSWORD,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        shop.director_token = body["token"].as_str().unwrap().to_owned();
        shop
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
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn as_director(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.send(method, path, Some(&self.director_token), body)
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

    async fn add_staff(&self, account: &str, role_id: &str) -> (StatusCode, Value) {
        self.as_director(
            Method::POST,
            paths::ADMIN_STAFF,
            Some(json!({
                "account": account,
                "name": "Thu ngân 1",
                "password": CASHIER_PASSWORD,
                "role_id": role_id,
            })),
        )
        .await
    }

    async fn hire(&self, account: &str, role_id: &str) -> Hired {
        let (status, body) = self.add_staff(account, role_id).await;
        assert_eq!(status, StatusCode::CREATED);
        let (login_status, login) = self.log_in(account, CASHIER_PASSWORD).await;
        assert_eq!(login_status, StatusCode::OK);
        Hired {
            id: body["id"].as_str().unwrap().to_owned(),
            token: login["token"].as_str().unwrap().to_owned(),
        }
    }

    async fn hire_cashier(&self) -> Hired {
        self.hire_cashier_named(CASHIER_ACCOUNT).await
    }

    async fn hire_cashier_named(&self, account: &str) -> Hired {
        self.hire(account, CASHIER_ROLE).await
    }

    async fn director_id(&self) -> String {
        let (_, staff) = self
            .as_director(Method::GET, paths::ADMIN_STAFF, None)
            .await;
        staff[0]["id"].as_str().unwrap().to_owned()
    }

    async fn change_staff(&self, staff_id: &str, body: Value) -> (StatusCode, Value) {
        self.as_director(Method::PUT, &staff_path(staff_id), Some(body))
            .await
    }

    async fn list_staff_status(&self, token: &str) -> StatusCode {
        self.send(Method::GET, paths::ADMIN_STAFF, Some(token), None)
            .await
            .0
    }

    async fn change_staff_status(&self, token: &str, staff_id: &str, body: Value) -> StatusCode {
        self.send(Method::PUT, &staff_path(staff_id), Some(token), Some(body))
            .await
            .0
    }

    async fn audit_actions(&self) -> Vec<(String, String)> {
        self.state
            .db
            .call(|conn| {
                let mut statement = conn.prepare(
                    "SELECT action, table_name FROM audit_log \
                     WHERE action IN ('DATA_ADD', 'DATA_EDIT', 'ROLE_PERMISSION_CHANGE') \
                     ORDER BY id",
                )?;
                let rows = statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await
            .unwrap()
    }

    async fn add_staff_as(&self, token: &str, account: &str, role_id: &str) -> (StatusCode, Value) {
        self.send(
            Method::POST,
            paths::ADMIN_STAFF,
            Some(token),
            Some(new_staff_body(account, role_id)),
        )
        .await
    }

    async fn change_staff_as(
        &self,
        token: &str,
        staff_id: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        self.send(Method::PUT, &staff_path(staff_id), Some(token), Some(body))
            .await
    }

    async fn reset_password_as(&self, token: &str, staff_id: &str) -> (StatusCode, Value) {
        self.send(
            Method::POST,
            &password_path(staff_id),
            Some(token),
            Some(json!({ "password": "matkhaumoi" })),
        )
        .await
    }

    async fn change_role_codes_as(
        &self,
        token: &str,
        role_id: &str,
        codes: &[&str],
    ) -> (StatusCode, Value) {
        self.send(
            Method::PUT,
            &role_path(role_id),
            Some(token),
            Some(json!({ "codes": codes })),
        )
        .await
    }

    async fn set_role_codes(&self, role_id: &str, codes: &[&str]) {
        let (status, _) = self
            .change_role_codes_as(&self.director_token, role_id, codes)
            .await;
        assert_eq!(status, StatusCode::OK);
    }

    async fn catalog_version(&self) -> i64 {
        self.state.catalog.read().await.version
    }

    async fn staff_count(&self) -> usize {
        let (_, staff) = self
            .as_director(Method::GET, paths::ADMIN_STAFF, None)
            .await;
        staff.as_array().unwrap().len()
    }

    async fn refusal_audits(&self) -> Vec<(String, String)> {
        self.state
            .db
            .call(|conn| {
                let mut statement = conn.prepare(
                    "SELECT table_name, description FROM audit_log \
                     WHERE action = 'PERMISSION_DENIED' ORDER BY id",
                )?;
                let rows = statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await
            .unwrap()
    }

    async fn latest_audit_source(&self) -> String {
        self.state
            .db
            .call(|conn| {
                Ok(conn.query_row(
                    "SELECT source FROM audit_log ORDER BY id DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )?)
            })
            .await
            .unwrap()
    }
}

fn new_staff_body(account: &str, role_id: &str) -> Value {
    json!({
        "account": account,
        "name": "Nhân viên mới",
        "password": CASHIER_PASSWORD,
        "role_id": role_id,
    })
}

fn staff_path(staff_id: &str) -> String {
    paths::ADMIN_STAFF_ONE.replace("{id}", staff_id)
}

fn password_path(staff_id: &str) -> String {
    paths::ADMIN_STAFF_PASSWORD.replace("{id}", staff_id)
}

fn role_path(role_id: &str) -> String {
    paths::ADMIN_ROLE.replace("{id}", role_id)
}

fn code_of(reply: &(StatusCode, Value)) -> (StatusCode, &Value) {
    (reply.0, &reply.1["code"])
}

async fn statuses_of_every_admin_call_as_a_cashier() -> Vec<StatusCode> {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    let token = Some(cashier.token.as_str());
    let some_id = cashier.id.as_str();
    let calls = [
        (Method::GET, paths::ADMIN_STAFF.to_owned(), None),
        (
            Method::POST,
            paths::ADMIN_STAFF.to_owned(),
            Some(
                json!({ "account": "x", "name": "X", "password": "123456", "role_id": CASHIER_ROLE }),
            ),
        ),
        (
            Method::PUT,
            staff_path(some_id),
            Some(json!({ "name": "Y" })),
        ),
        (
            Method::POST,
            password_path(some_id),
            Some(json!({ "password": "654321" })),
        ),
        (Method::GET, paths::ADMIN_ROLES.to_owned(), None),
        (
            Method::PUT,
            role_path(CASHIER_ROLE),
            Some(json!({ "codes": [] })),
        ),
        (Method::GET, paths::ADMIN_PERMISSIONS.to_owned(), None),
        (Method::GET, paths::ADMIN_CLUB.to_owned(), None),
        (
            Method::PUT,
            paths::ADMIN_CLUB.to_owned(),
            Some(json!({ "name": "Z" })),
        ),
    ];
    let mut statuses = Vec::new();
    for (method, path, body) in calls {
        statuses.push(shop.send(method, &path, token, body).await.0);
    }
    statuses
}

async fn statuses_of_admin_calls_without_a_token() -> Vec<StatusCode> {
    let shop = Shop::open().await;
    let mut statuses = Vec::new();
    for path in [paths::ADMIN_STAFF, paths::ADMIN_ROLES, paths::ADMIN_CLUB] {
        statuses.push(shop.send(Method::GET, path, None, None).await.0);
    }
    statuses
}

async fn staff_list_after_hiring_a_cashier() -> Value {
    let shop = Shop::open().await;
    shop.hire_cashier().await;
    shop.as_director(Method::GET, paths::ADMIN_STAFF, None)
        .await
        .1
}

async fn replies_when_hiring_the_same_account_twice() -> [(StatusCode, Value); 2] {
    let shop = Shop::open().await;
    [
        shop.add_staff(CASHIER_ACCOUNT, CASHIER_ROLE).await,
        shop.add_staff("THUNGAN", CASHIER_ROLE).await,
    ]
}

async fn replies_when_hiring_with_bad_input() -> [(StatusCode, Value); 3] {
    let shop = Shop::open().await;
    let short_password = shop
        .as_director(
            Method::POST,
            paths::ADMIN_STAFF,
            Some(json!({ "account": "ngan", "name": "Ngân", "password": "123", "role_id": CASHIER_ROLE })),
        )
        .await;
    [
        shop.add_staff("ngan", "role-404").await,
        short_password,
        shop.add_staff("thu ngan", CASHIER_ROLE).await,
    ]
}

async fn replies_when_the_cashier_uses_the_old_password_after_a_change()
-> (StatusCode, StatusCode, StatusCode, StatusCode) {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    let (changed, _) = shop
        .as_director(
            Method::POST,
            &password_path(&cashier.id),
            Some(json!({ "password": "matkhaumoi" })),
        )
        .await;
    let old_token = shop
        .send(Method::GET, paths::ME, Some(&cashier.token), None)
        .await
        .0;
    let old_password = shop.log_in(CASHIER_ACCOUNT, CASHIER_PASSWORD).await.0;
    let new_password = shop.log_in(CASHIER_ACCOUNT, "matkhaumoi").await.0;
    (changed, old_token, old_password, new_password)
}

async fn replies_when_changing_a_password_badly() -> [(StatusCode, Value); 2] {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    [
        shop.as_director(
            Method::POST,
            &password_path(&cashier.id),
            Some(json!({ "password": "123" })),
        )
        .await,
        shop.as_director(
            Method::POST,
            &password_path("staff-404"),
            Some(json!({ "password": "matkhaumoi" })),
        )
        .await,
    ]
}

async fn replies_around_locking_the_cashier() -> (StatusCode, (StatusCode, Value), StatusCode) {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    shop.change_staff(&cashier.id, json!({ "active": false }))
        .await;
    let old_session = shop
        .send(Method::GET, paths::ME, Some(&cashier.token), None)
        .await
        .0;
    let login_while_locked = shop.log_in(CASHIER_ACCOUNT, CASHIER_PASSWORD).await;
    shop.change_staff(&cashier.id, json!({ "active": true }))
        .await;
    let login_after_unlock = shop.log_in(CASHIER_ACCOUNT, CASHIER_PASSWORD).await.0;
    (old_session, login_while_locked, login_after_unlock)
}

async fn replies_when_the_only_director_is_locked_or_demoted() -> [(StatusCode, Value); 2] {
    let shop = Shop::open().await;
    let director_id = shop.director_id().await;
    [
        shop.change_staff(&director_id, json!({ "active": false }))
            .await,
        shop.change_staff(&director_id, json!({ "role_id": MANAGER_ROLE }))
            .await,
    ]
}

async fn statuses_when_a_second_director_lets_the_first_be_demoted() -> [StatusCode; 3] {
    let shop = Shop::open().await;
    let director_id = shop.director_id().await;
    let second = shop.hire("giamdoc2", DIRECTOR_ROLE).await;
    [
        shop.change_staff(&director_id, json!({ "role_id": MANAGER_ROLE }))
            .await
            .0,
        shop.change_staff_as(&second.token, &second.id, json!({ "active": false }))
            .await
            .0,
        shop.change_staff_as(
            &second.token,
            &second.id,
            json!({ "role_id": MANAGER_ROLE }),
        )
        .await
        .0,
    ]
}

async fn cashier_statuses_while_the_role_gains_staff_view() -> [StatusCode; 3] {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    let before = shop
        .send(Method::GET, paths::ADMIN_STAFF, Some(&cashier.token), None)
        .await
        .0;
    let (changed, _) = shop
        .as_director(
            Method::PUT,
            &role_path(CASHIER_ROLE),
            Some(json!({ "codes": ["NHANVIEN.XEM", "BANHANG.XEM"] })),
        )
        .await;
    let after = shop
        .send(Method::GET, paths::ADMIN_STAFF, Some(&cashier.token), None)
        .await
        .0;
    [before, changed, after]
}

async fn cashier_statuses_around_a_staff_override() -> [StatusCode; 3] {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    let before = shop.list_staff_status(&cashier.token).await;
    shop.change_staff(&cashier.id, json!({ "extra": ["NHANVIEN.XEM"] }))
        .await;
    let with_extra = shop.list_staff_status(&cashier.token).await;
    shop.change_staff(
        &cashier.id,
        json!({ "extra": [], "denied": ["NHANVIEN.XEM"] }),
    )
    .await;
    let denied = shop.list_staff_status(&cashier.token).await;
    [before, with_extra, denied]
}

async fn role_reply_after_saving_unsorted_repeated_codes() -> (StatusCode, Value) {
    let shop = Shop::open().await;
    shop.as_director(
        Method::PUT,
        &role_path(CASHIER_ROLE),
        Some(json!({ "codes": ["DOANHTHU.XEM", "BANHANG.XEM", "DOANHTHU.XEM"] })),
    )
    .await
}

async fn replies_when_saving_bad_role_codes() -> [(StatusCode, Value); 3] {
    let shop = Shop::open().await;
    [
        shop.as_director(
            Method::PUT,
            &role_path(CASHIER_ROLE),
            Some(json!({ "codes": ["NOPE.CODE"] })),
        )
        .await,
        shop.as_director(
            Method::PUT,
            &role_path(DIRECTOR_ROLE),
            Some(json!({ "codes": ["BANHANG.XEM"] })),
        )
        .await,
        shop.as_director(
            Method::PUT,
            &role_path("role-404"),
            Some(json!({ "codes": [] })),
        )
        .await,
    ]
}

async fn club_after_saving_a_new_name_and_time_zone() -> (StatusCode, Value, Value, i64, i64) {
    let shop = Shop::open().await;
    let before = shop.state.catalog.read().await.clone();
    let (_, current) = shop.as_director(Method::GET, paths::ADMIN_CLUB, None).await;
    let mut edited = current.clone();
    edited["name"] = json!("  CLB Bi-a Mới ");
    edited["vat_game_pct"] = json!(8);
    edited["tz_offset_min"] = json!(-300);
    let (status, saved) = shop
        .as_director(Method::PUT, paths::ADMIN_CLUB, Some(edited))
        .await;
    let (_, read_back) = shop.as_director(Method::GET, paths::ADMIN_CLUB, None).await;
    let after = shop.state.catalog.read().await.clone();
    assert_eq!(saved, read_back);
    (
        status,
        current["tz_offset_min"].clone(),
        saved,
        before.version,
        after.version,
    )
}

async fn replies_when_saving_a_bad_club() -> [(StatusCode, Value); 3] {
    let shop = Shop::open().await;
    let (_, current) = shop.as_director(Method::GET, paths::ADMIN_CLUB, None).await;
    let with = |field: &str, value: Value| {
        let mut edited = current.clone();
        edited[field] = value;
        edited
    };
    [
        shop.as_director(
            Method::PUT,
            paths::ADMIN_CLUB,
            Some(with("name", json!(" "))),
        )
        .await,
        shop.as_director(
            Method::PUT,
            paths::ADMIN_CLUB,
            Some(with("fee_product_pct", json!(101))),
        )
        .await,
        shop.as_director(
            Method::PUT,
            paths::ADMIN_CLUB,
            Some(with("business_day_start_min", json!(1440))),
        )
        .await,
    ]
}

async fn event_after_saving_the_club() -> (ServerEvent, i64) {
    let shop = Shop::open().await;
    let mut events = shop.state.events.subscribe();
    let (_, mut current) = shop.as_director(Method::GET, paths::ADMIN_CLUB, None).await;
    current["vat_game_pct"] = json!(9);
    shop.as_director(Method::PUT, paths::ADMIN_CLUB, Some(current))
        .await;
    let event = events.recv().await.unwrap();
    let version = shop.state.catalog.read().await.version;
    (event, version)
}

async fn club_after_saving_it_unchanged() -> (StatusCode, Value, Value, i64, i64, bool) {
    let shop = Shop::open().await;
    let mut events = shop.state.events.subscribe();
    let before = shop.state.catalog.read().await.version;
    let (_, current) = shop.as_director(Method::GET, paths::ADMIN_CLUB, None).await;
    let (status, saved) = shop
        .as_director(Method::PUT, paths::ADMIN_CLUB, Some(current.clone()))
        .await;
    let after = shop.state.catalog.read().await.version;
    (
        status,
        current,
        saved,
        before,
        after,
        events.try_recv().is_ok(),
    )
}

async fn audit_after_hiring_editing_and_saving() -> (Vec<(String, String)>, String) {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    shop.change_staff(
        &cashier.id,
        json!({ "name": "Ca tối", "role_id": MANAGER_ROLE }),
    )
    .await;
    shop.as_director(
        Method::POST,
        &password_path(&cashier.id),
        Some(json!({ "password": "matkhaumoi" })),
    )
    .await;
    shop.as_director(
        Method::PUT,
        &role_path(CASHIER_ROLE),
        Some(json!({ "codes": ["BANHANG.XEM"] })),
    )
    .await;
    let (_, mut current) = shop.as_director(Method::GET, paths::ADMIN_CLUB, None).await;
    current["hotline"] = json!("0900 000 000");
    shop.as_director(Method::PUT, paths::ADMIN_CLUB, Some(current))
        .await;
    (shop.audit_actions().await, shop.latest_audit_source().await)
}

async fn permission_listing() -> (StatusCode, Vec<Value>) {
    let shop = Shop::open().await;
    let (status, body) = shop
        .as_director(Method::GET, paths::ADMIN_PERMISSIONS, None)
        .await;
    (status, body.as_array().unwrap().clone())
}

async fn role_listing() -> (StatusCode, Vec<(String, bool)>) {
    let shop = Shop::open().await;
    let (status, body) = shop
        .as_director(Method::GET, paths::ADMIN_ROLES, None)
        .await;
    let roles = body
        .as_array()
        .unwrap()
        .iter()
        .map(|role| {
            (
                role["name"].as_str().unwrap().to_owned(),
                role["is_director"].as_bool().unwrap(),
            )
        })
        .collect();
    (status, roles)
}

async fn statuses_of_an_editor_holding_only_the_edit_permission() -> [StatusCode; 3] {
    let shop = Shop::open().await;
    let editor = shop.hire("bien-tap", CASHIER_ROLE).await;
    let cashier = shop.hire_cashier_named("thungan2").await;
    shop.as_director(
        Method::PUT,
        &role_path(CASHIER_ROLE),
        Some(json!({ "codes": ["NHANVIEN.SUA"] })),
    )
    .await;
    let (token, staff_id) = (editor.token.as_str(), cashier.id.as_str());
    [
        shop.change_staff_status(token, staff_id, json!({ "name": "Thu ngân ca sáng" }))
            .await,
        shop.change_staff_status(token, staff_id, json!({ "role_id": MANAGER_ROLE }))
            .await,
        shop.change_staff_status(token, staff_id, json!({ "active": false }))
            .await,
    ]
}

struct HiringAboveReach {
    replies: [(StatusCode, Value); 3],
    versions_around_the_refusals: (i64, i64),
    staff_after_the_refusals: usize,
    refusal_audits: Vec<(String, String)>,
}

async fn hiring_as_a_manager_above_and_within_reach() -> HiringAboveReach {
    let shop = Shop::open().await;
    let manager = shop.hire("quanly", MANAGER_ROLE).await;
    shop.set_role_codes(CASHIER_ROLE, &["BANHANG.XEM", LOG_VIEW])
        .await;
    let version_before = shop.catalog_version().await;
    let as_director = shop
        .add_staff_as(&manager.token, "giamdoc2", DIRECTOR_ROLE)
        .await;
    let stronger_role = shop
        .add_staff_as(&manager.token, "thungan", CASHIER_ROLE)
        .await;
    let version_after = shop.catalog_version().await;
    let staff_after_the_refusals = shop.staff_count().await;
    shop.set_role_codes(CASHIER_ROLE, &["BANHANG.XEM"]).await;
    let within_reach = shop
        .add_staff_as(&manager.token, "thungan", CASHIER_ROLE)
        .await;
    HiringAboveReach {
        replies: [as_director, stronger_role, within_reach],
        versions_around_the_refusals: (version_before, version_after),
        staff_after_the_refusals,
        refusal_audits: shop.refusal_audits().await,
    }
}

async fn replies_when_hiring_in_another_role_with_and_without_the_change_role_permission()
-> (Vec<(StatusCode, Value)>, StatusCode) {
    let shop = Shop::open().await;
    let recruiter = shop.hire("nhansu", CASHIER_ROLE).await;
    shop.set_role_codes(CASHIER_ROLE, &["NHANVIEN.THEM", "BANHANG.XEM"])
        .await;
    shop.set_role_codes(WAITER_ROLE, &["BANHANG.XEM"]).await;
    let other_role = shop
        .add_staff_as(&recruiter.token, "phucvu1", WAITER_ROLE)
        .await;
    let own_role = shop
        .add_staff_as(&recruiter.token, "thungan2", CASHIER_ROLE)
        .await;
    let (granted, _) = shop
        .change_staff(&recruiter.id, json!({ "extra": ["NHANVIEN.DOIVAITRO"] }))
        .await;
    let other_role_after_the_grant = shop
        .add_staff_as(&recruiter.token, "phucvu2", WAITER_ROLE)
        .await;
    (
        vec![other_role, own_role, other_role_after_the_grant],
        granted,
    )
}

async fn replies_when_a_manager_promotes_a_cashier() -> (Vec<(StatusCode, Value)>, Vec<String>) {
    let shop = Shop::open().await;
    let manager = shop.hire("quanly", MANAGER_ROLE).await;
    let cashier = shop.hire_cashier().await;
    shop.set_role_codes(WAITER_ROLE, &["BANHANG.XEM", LOG_VIEW])
        .await;
    let mut replies = Vec::new();
    for body in [
        json!({ "role_id": DIRECTOR_ROLE }),
        json!({ "role_id": WAITER_ROLE }),
        json!({ "extra": [LOG_VIEW] }),
        json!({ "extra": ["BANHANG.GIAMGIA"] }),
        json!({ "role_id": MANAGER_ROLE }),
    ] {
        replies.push(
            shop.change_staff_as(&manager.token, &cashier.id, body)
                .await,
        );
    }
    let descriptions = shop
        .refusal_audits()
        .await
        .into_iter()
        .map(|(_, description)| description)
        .collect();
    (replies, descriptions)
}

async fn replies_when_a_manager_touches_the_director()
-> (Vec<(StatusCode, Value)>, StatusCode, Vec<(String, String)>) {
    let shop = Shop::open().await;
    let manager = shop.hire("quanly", MANAGER_ROLE).await;
    let director_id = shop.director_id().await;
    let mut replies = vec![shop.reset_password_as(&manager.token, &director_id).await];
    for body in [
        json!({ "active": false }),
        json!({ "name": "Chủ mới" }),
        json!({}),
    ] {
        replies.push(
            shop.change_staff_as(&manager.token, &director_id, body)
                .await,
        );
    }
    let director_login = shop.log_in(DIRECTOR_ACCOUNT, DIRECTOR_PASSWORD).await.0;
    (replies, director_login, shop.refusal_audits().await)
}

async fn statuses_when_a_manager_touches_a_cashier_who_holds_more()
-> ([StatusCode; 3], [StatusCode; 2]) {
    let shop = Shop::open().await;
    let manager = shop.hire("quanly", MANAGER_ROLE).await;
    let cashier = shop.hire_cashier().await;
    shop.change_staff(&cashier.id, json!({ "extra": [LOG_VIEW] }))
        .await;
    let refused = [
        shop.reset_password_as(&manager.token, &cashier.id).await.0,
        shop.change_staff_as(&manager.token, &cashier.id, json!({ "active": false }))
            .await
            .0,
        shop.change_staff_as(&manager.token, &cashier.id, json!({ "name": "Đổi tên" }))
            .await
            .0,
    ];
    shop.change_staff(&cashier.id, json!({ "extra": [] })).await;
    let allowed = [
        shop.reset_password_as(&manager.token, &cashier.id).await.0,
        shop.change_staff_as(&manager.token, &cashier.id, json!({ "active": false }))
            .await
            .0,
    ];
    (refused, allowed)
}

async fn replies_of_an_editor_holding_only_the_matrix_permission() -> [(StatusCode, Value); 3] {
    let shop = Shop::open().await;
    let editor = shop.hire("phanquyen", CASHIER_ROLE).await;
    let colleague = shop.hire_cashier_named("thungan2").await;
    shop.set_role_codes(CASHIER_ROLE, &["CAIDAT.PHANQUYEN", "BANHANG.XEM"])
        .await;
    let extra_only = shop
        .change_staff_as(
            &editor.token,
            &colleague.id,
            json!({ "extra": ["BANHANG.XEM"] }),
        )
        .await;
    let name_only = shop
        .change_staff_as(&editor.token, &colleague.id, json!({ "name": "Đổi tên" }))
        .await;
    let name_and_extra = shop
        .change_staff_as(
            &editor.token,
            &colleague.id,
            json!({ "name": "Đổi tên", "extra": [] }),
        )
        .await;
    [extra_only, name_only, name_and_extra]
}

async fn replies_when_a_manager_lifts_denials_on_a_cashier()
-> (Vec<(StatusCode, Value)>, Vec<String>) {
    let shop = Shop::open().await;
    let manager = shop.hire("quanly", MANAGER_ROLE).await;
    let cashier = shop.hire_cashier().await;
    shop.set_role_codes(CASHIER_ROLE, &["BANHANG.XEM", "BANHANG.GIAMGIA", LOG_VIEW])
        .await;
    shop.change_staff(
        &cashier.id,
        json!({ "denied": ["BANHANG.GIAMGIA", LOG_VIEW] }),
    )
    .await;
    let mut replies = Vec::new();
    for denied in [json!(["BANHANG.GIAMGIA"]), json!([LOG_VIEW]), json!([])] {
        replies.push(
            shop.change_staff_as(&manager.token, &cashier.id, json!({ "denied": denied }))
                .await,
        );
    }
    let descriptions = shop
        .refusal_audits()
        .await
        .into_iter()
        .map(|(_, description)| description)
        .collect();
    (replies, descriptions)
}

async fn replies_when_a_manager_moves_a_cashier_into_a_role_with_a_code_the_manager_lacks()
-> (Vec<(StatusCode, Value)>, Value) {
    let shop = Shop::open().await;
    let manager = shop.hire("quanly", MANAGER_ROLE).await;
    let cashier = shop.hire_cashier().await;
    shop.set_role_codes(WAITER_ROLE, &["BANHANG.XEM", LOG_VIEW])
        .await;
    shop.change_staff(&cashier.id, json!({ "denied": [LOG_VIEW] }))
        .await;
    let mut replies = Vec::new();
    for body in [
        json!({ "role_id": WAITER_ROLE }),
        json!({ "role_id": WAITER_ROLE, "denied": [] }),
    ] {
        replies.push(
            shop.change_staff_as(&manager.token, &cashier.id, body)
                .await,
        );
    }
    let (_, staff) = shop
        .as_director(Method::GET, paths::ADMIN_STAFF, None)
        .await;
    (replies, staff[2]["role_id"].clone())
}

async fn replies_when_a_manager_edits_roles() -> (Vec<(StatusCode, Value)>, Vec<(String, String)>) {
    let shop = Shop::open().await;
    let manager = shop.hire("quanly", MANAGER_ROLE).await;
    let adding_a_permission = shop
        .change_role_codes_as(&manager.token, CASHIER_ROLE, &["BANHANG.XEM", LOG_VIEW])
        .await;
    let within_reach = shop
        .change_role_codes_as(
            &manager.token,
            CASHIER_ROLE,
            &["BANHANG.XEM", "BANHANG.MOBAN"],
        )
        .await;
    shop.set_role_codes(WAITER_ROLE, &[LOG_VIEW]).await;
    let stronger_role = shop
        .change_role_codes_as(&manager.token, WAITER_ROLE, &[])
        .await;
    (
        vec![adding_a_permission, within_reach, stronger_role],
        shop.refusal_audits().await,
    )
}

async fn versions_around_staff_edits_that_change_nothing()
-> ([StatusCode; 3], [i64; 3], usize, bool) {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    let mut events = shop.state.events.subscribe();
    let version_before = shop.catalog_version().await;
    let audits_before = shop.audit_actions().await.len();
    let mut statuses = Vec::new();
    for body in [
        json!({ "name": "Thu ngân 1" }),
        json!({}),
        json!({ "role_id": CASHIER_ROLE, "extra": [], "denied": [], "active": true }),
    ] {
        statuses.push(shop.change_staff(&cashier.id, body).await.0);
    }
    let version_after_nothing = shop.catalog_version().await;
    let audits_after_nothing = shop.audit_actions().await.len();
    let was_told = events.try_recv().is_ok();
    shop.change_staff(&cashier.id, json!({ "name": "Ca tối" }))
        .await;
    (
        statuses.try_into().unwrap(),
        [
            version_before,
            version_after_nothing,
            shop.catalog_version().await,
        ],
        audits_after_nothing - audits_before,
        was_told,
    )
}

#[tokio::test]
async fn a_cashier_is_refused_every_staff_role_and_club_call() {
    assert_eq!(
        statuses_of_every_admin_call_as_a_cashier().await,
        vec![StatusCode::FORBIDDEN; 9]
    );
}

#[tokio::test]
async fn the_admin_calls_need_a_session() {
    assert_eq!(
        statuses_of_admin_calls_without_a_token().await,
        vec![StatusCode::UNAUTHORIZED; 3]
    );
}

#[tokio::test]
async fn the_staff_list_names_account_role_and_overrides_but_never_a_password() {
    let list = staff_list_after_hiring_a_cashier().await;
    let members = list.as_array().unwrap();
    assert_eq!(members.len(), 2);
    assert_eq!(
        (
            members[1]["account"].clone(),
            members[1]["name"].clone(),
            members[1]["role_id"].clone(),
            members[1]["extra"].clone(),
            members[1]["denied"].clone(),
            members[1]["active"].clone(),
        ),
        (
            json!(CASHIER_ACCOUNT),
            json!("Thu ngân 1"),
            json!(CASHIER_ROLE),
            json!([]),
            json!([]),
            json!(true)
        )
    );
    assert!(members.iter().all(|member| member.get("password_hash").is_none()
        && member.get("password").is_none()));
}

#[tokio::test]
async fn a_new_staff_can_sign_in_with_the_password_the_director_set() {
    let shop = Shop::open().await;
    let cashier = shop.hire_cashier().await;
    let (status, me) = shop
        .send(Method::GET, paths::ME, Some(&cashier.token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (me["name"].clone(), me["role"].clone()),
        (json!("Thu ngân 1"), json!("Thu Ngân"))
    );
}

#[tokio::test]
async fn an_account_already_taken_is_refused_with_409_whatever_its_letter_case() {
    let replies = replies_when_hiring_the_same_account_twice().await;
    assert_eq!(replies[0].0, StatusCode::CREATED);
    assert_eq!(
        code_of(&replies[1]),
        (StatusCode::CONFLICT, &json!(codes::ACCOUNT_TAKEN))
    );
}

#[tokio::test]
async fn hiring_refuses_an_unknown_role_a_short_password_and_an_account_with_a_space() {
    let replies = replies_when_hiring_with_bad_input().await;
    assert_eq!(
        replies.iter().map(code_of).collect::<Vec<_>>(),
        vec![(StatusCode::BAD_REQUEST, &json!(codes::INVALID_INPUT)); 3]
    );
    assert_eq!(replies[0].1["message"], json!("Vai trò không tồn tại"));
}

#[tokio::test]
async fn changing_a_password_signs_every_old_session_out_and_swaps_the_password() {
    assert_eq!(
        replies_when_the_cashier_uses_the_old_password_after_a_change().await,
        (
            StatusCode::NO_CONTENT,
            StatusCode::UNAUTHORIZED,
            StatusCode::UNAUTHORIZED,
            StatusCode::OK
        )
    );
}

#[tokio::test]
async fn a_password_change_refuses_a_short_password_and_an_unknown_staff() {
    let replies = replies_when_changing_a_password_badly().await;
    assert_eq!(
        (replies[0].0, replies[1].0),
        (StatusCode::BAD_REQUEST, StatusCode::NOT_FOUND)
    );
}

#[tokio::test]
async fn locking_a_staff_ends_their_session_and_blocks_login_until_unlocked() {
    let (old_session, login_while_locked, login_after_unlock) =
        replies_around_locking_the_cashier().await;
    assert_eq!(old_session, StatusCode::UNAUTHORIZED);
    assert_eq!(
        code_of(&login_while_locked),
        (StatusCode::UNAUTHORIZED, &json!(codes::ACCOUNT_LOCKED))
    );
    assert_eq!(login_after_unlock, StatusCode::OK);
}

#[tokio::test]
async fn the_last_active_director_can_be_neither_locked_nor_demoted() {
    let replies = replies_when_the_only_director_is_locked_or_demoted().await;
    assert_eq!(
        replies.iter().map(code_of).collect::<Vec<_>>(),
        vec![(StatusCode::CONFLICT, &json!(codes::LAST_DIRECTOR)); 2]
    );
}

#[tokio::test]
async fn with_a_second_director_either_can_step_down_until_one_is_left() {
    assert_eq!(
        statuses_when_a_second_director_lets_the_first_be_demoted().await,
        [StatusCode::OK, StatusCode::CONFLICT, StatusCode::CONFLICT]
    );
}

#[tokio::test]
async fn a_role_change_gives_its_staff_the_new_permission_on_their_next_request() {
    assert_eq!(
        cashier_statuses_while_the_role_gains_staff_view().await,
        [StatusCode::FORBIDDEN, StatusCode::OK, StatusCode::OK]
    );
}

#[tokio::test]
async fn a_staff_override_adds_a_permission_and_a_denied_code_takes_it_away_at_once() {
    assert_eq!(
        cashier_statuses_around_a_staff_override().await,
        [StatusCode::FORBIDDEN, StatusCode::OK, StatusCode::FORBIDDEN]
    );
}

#[tokio::test]
async fn role_codes_are_saved_sorted_and_without_repeats() {
    let (status, role) = role_reply_after_saving_unsorted_repeated_codes().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(role["codes"], json!(["BANHANG.XEM", "DOANHTHU.XEM"]));
}

#[tokio::test]
async fn a_role_save_refuses_an_unknown_code_the_director_role_and_an_unknown_role() {
    let replies = replies_when_saving_bad_role_codes().await;
    assert_eq!(
        replies.iter().map(|reply| reply.0).collect::<Vec<_>>(),
        vec![
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::NOT_FOUND
        ]
    );
    assert_eq!(
        replies[0].1["message"],
        json!("Mã quyền không tồn tại: NOPE.CODE")
    );
}

#[tokio::test]
async fn saving_the_club_trims_it_keeps_the_time_zone_and_raises_the_catalog_version() {
    let (status, stored_tz, saved, version_before, version_after) =
        club_after_saving_a_new_name_and_time_zone().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["name"], json!("CLB Bi-a Mới"));
    assert_eq!(saved["vat_game_pct"], json!(8));
    assert_eq!(saved["tz_offset_min"], stored_tz);
    assert_eq!(version_after, version_before + 1);
}

#[tokio::test]
async fn saving_the_club_unchanged_answers_it_and_keeps_the_catalog_version_and_sends_no_event() {
    let (status, current, saved, version_before, version_after, was_told) =
        club_after_saving_it_unchanged().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved, current);
    assert_eq!(version_after, version_before);
    assert!(!was_told);
}

#[tokio::test]
async fn saving_a_club_with_no_name_or_a_percent_over_100_or_a_day_start_past_midnight_is_refused()
{
    let replies = replies_when_saving_a_bad_club().await;
    assert_eq!(
        replies.iter().map(code_of).collect::<Vec<_>>(),
        vec![(StatusCode::BAD_REQUEST, &json!(codes::INVALID_INPUT)); 3]
    );
}

#[tokio::test]
async fn a_catalog_change_tells_every_open_device_with_the_new_catalog_version() {
    let (event, version) = event_after_saving_the_club().await;
    assert_eq!(event.kind, event_kinds::CATALOG);
    assert_eq!(event.catalog_version, version);
}

#[tokio::test]
async fn every_staff_role_and_club_change_is_audited_with_the_address_it_came_from() {
    let (actions, source) = audit_after_hiring_editing_and_saving().await;
    assert_eq!(
        actions,
        [
            ("DATA_ADD", "staff"),
            ("DATA_ADD", "staff"),
            ("DATA_EDIT", "staff"),
            ("ROLE_PERMISSION_CHANGE", "staff"),
            ("DATA_EDIT", "staff"),
            ("ROLE_PERMISSION_CHANGE", "roles"),
            ("DATA_EDIT", "club"),
        ]
        .map(|(action, table)| (action.to_owned(), table.to_owned()))
        .to_vec()
    );
    assert_eq!(source, PHONE_IP);
}

#[tokio::test]
async fn the_permission_list_has_the_nine_groups_in_order_with_the_dangerous_flag() {
    let (status, permissions) = permission_listing().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(permissions.len(), 98);
    assert_eq!(
        (
            permissions[0]["code"].clone(),
            permissions[0]["group_key"].clone(),
            permissions[0]["dangerous"].clone()
        ),
        (json!("BANHANG.XEM"), json!("BANHANG"), json!(false))
    );
    let dangerous = permissions
        .iter()
        .find(|permission| permission["code"] == "BANHANG.GIAMGIA")
        .unwrap();
    assert_eq!(dangerous["dangerous"], json!(true));
}

#[tokio::test]
async fn the_role_list_has_the_five_seeded_roles_with_one_director() {
    let (status, roles) = role_listing().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        roles,
        [
            ("Giám đốc", true),
            ("Quản lý", false),
            ("Thu Ngân", false),
            ("Phục vụ", false),
            ("Lễ tân", false),
        ]
        .map(|(name, is_director)| (name.to_owned(), is_director))
        .to_vec()
    );
}

#[tokio::test]
async fn an_editor_holding_only_the_edit_permission_renames_but_cannot_change_role_or_lock() {
    assert_eq!(
        statuses_of_an_editor_holding_only_the_edit_permission().await,
        [StatusCode::OK, StatusCode::FORBIDDEN, StatusCode::FORBIDDEN]
    );
}

#[tokio::test]
async fn a_manager_cannot_hire_a_director_or_a_role_holding_a_permission_the_manager_lacks() {
    let hiring = hiring_as_a_manager_above_and_within_reach().await;
    assert_eq!(
        hiring
            .replies
            .iter()
            .map(|reply| reply.0)
            .collect::<Vec<_>>(),
        [
            StatusCode::FORBIDDEN,
            StatusCode::FORBIDDEN,
            StatusCode::CREATED
        ]
    );
    assert_eq!(
        (
            hiring.replies[0].1["message"].clone(),
            hiring.replies[1].1["message"].clone()
        ),
        (
            json!("Chỉ giám đốc mới được gán vai trò giám đốc"),
            json!("Không thể gán vai trò có quyền mà bạn không có: HETHONG.LOG.XEM")
        )
    );
    assert_eq!(hiring.staff_after_the_refusals, 2);
    assert_eq!(
        hiring.versions_around_the_refusals.0,
        hiring.versions_around_the_refusals.1
    );
}

#[tokio::test]
async fn a_refused_hire_leaves_an_audit_row_naming_the_account_the_role_and_the_reason() {
    let hiring = hiring_as_a_manager_above_and_within_reach().await;
    assert_eq!(
        hiring.refusal_audits,
        [
            (
                "staff",
                "Tạo tài khoản giamdoc2 (vai trò Giám đốc): Chỉ giám đốc mới được gán vai trò giám đốc",
            ),
            (
                "staff",
                "Tạo tài khoản thungan (vai trò Thu Ngân): Không thể gán vai trò có quyền mà bạn không có: HETHONG.LOG.XEM",
            ),
        ]
        .map(|(table, description)| (table.to_owned(), description.to_owned()))
        .to_vec()
    );
}

#[tokio::test]
async fn hiring_in_a_role_other_than_ones_own_needs_the_change_role_permission() {
    let (replies, granted) =
        replies_when_hiring_in_another_role_with_and_without_the_change_role_permission().await;
    assert_eq!(
        replies.iter().map(|reply| reply.0).collect::<Vec<_>>(),
        [
            StatusCode::FORBIDDEN,
            StatusCode::CREATED,
            StatusCode::CREATED
        ]
    );
    assert_eq!(
        replies[0].1["message"],
        json!("Bạn không có quyền thực hiện thao tác này (NHANVIEN.DOIVAITRO)")
    );
    assert_eq!(granted, StatusCode::OK);
}

#[tokio::test]
async fn a_manager_cannot_give_a_staff_the_director_role_a_stronger_role_or_a_permission_the_manager_lacks()
 {
    let (replies, descriptions) = replies_when_a_manager_promotes_a_cashier().await;
    assert_eq!(
        replies.iter().map(|reply| reply.0).collect::<Vec<_>>(),
        [
            StatusCode::FORBIDDEN,
            StatusCode::FORBIDDEN,
            StatusCode::FORBIDDEN,
            StatusCode::OK,
            StatusCode::OK
        ]
    );
    assert_eq!(
        descriptions,
        [
            "Sửa nhân viên thungan: Chỉ giám đốc mới được gán vai trò giám đốc",
            "Sửa nhân viên thungan: Không thể gán vai trò có quyền mà bạn không có: HETHONG.LOG.XEM",
            "Sửa nhân viên thungan: Không thể thêm quyền mà bạn không có: HETHONG.LOG.XEM",
        ]
        .map(str::to_owned)
        .to_vec()
    );
    assert_eq!(replies[4].1["role_id"], json!(MANAGER_ROLE));
}

#[tokio::test]
async fn a_manager_lifts_a_denial_only_on_a_permission_the_manager_holds() {
    let (replies, descriptions) = replies_when_a_manager_lifts_denials_on_a_cashier().await;
    assert_eq!(
        replies.iter().map(|reply| reply.0).collect::<Vec<_>>(),
        [StatusCode::FORBIDDEN, StatusCode::OK, StatusCode::FORBIDDEN]
    );
    assert_eq!(replies[1].1["denied"], json!([LOG_VIEW]));
    assert_eq!(
        descriptions,
        [
            "Sửa nhân viên thungan: Không thể thêm quyền mà bạn không có: HETHONG.LOG.XEM",
            "Sửa nhân viên thungan: Không thể thêm quyền mà bạn không có: HETHONG.LOG.XEM",
        ]
        .map(str::to_owned)
        .to_vec()
    );
}

#[tokio::test]
async fn a_manager_cannot_move_a_cashier_into_a_role_with_a_code_the_manager_lacks_even_while_lifting_denials()
 {
    let (replies, role_id) =
        replies_when_a_manager_moves_a_cashier_into_a_role_with_a_code_the_manager_lacks().await;
    assert_eq!(
        replies.iter().map(|reply| reply.0).collect::<Vec<_>>(),
        [StatusCode::FORBIDDEN, StatusCode::FORBIDDEN]
    );
    assert_eq!(role_id, json!(CASHIER_ROLE));
}

#[tokio::test]
async fn a_manager_can_neither_reset_lock_nor_edit_a_director_and_the_director_keeps_the_password()
{
    let (replies, director_login, audits) = replies_when_a_manager_touches_the_director().await;
    assert_eq!(
        replies.iter().map(code_of).collect::<Vec<_>>(),
        vec![(StatusCode::FORBIDDEN, &json!(codes::FORBIDDEN)); 4]
    );
    assert!(
        replies
            .iter()
            .all(|reply| reply.1["message"] == json!(NOT_DIRECTOR_REASON))
    );
    assert_eq!(director_login, StatusCode::OK);
    assert_eq!(
        audits,
        [
            "Đổi mật khẩu chuquan",
            "Sửa nhân viên chuquan",
            "Sửa nhân viên chuquan",
            "Sửa nhân viên chuquan",
        ]
        .map(|what| (
            String::from("staff"),
            format!("{what}: {NOT_DIRECTOR_REASON}")
        ))
        .to_vec()
    );
}

#[tokio::test]
async fn a_manager_cannot_touch_a_staff_who_holds_a_permission_the_manager_lacks_until_it_is_removed()
 {
    assert_eq!(
        statuses_when_a_manager_touches_a_cashier_who_holds_more().await,
        (
            [StatusCode::FORBIDDEN; 3],
            [StatusCode::NO_CONTENT, StatusCode::OK]
        )
    );
}

#[tokio::test]
async fn an_editor_holding_only_the_matrix_permission_changes_the_extra_codes_but_not_the_name() {
    let replies = replies_of_an_editor_holding_only_the_matrix_permission().await;
    assert_eq!(
        replies.iter().map(|reply| reply.0).collect::<Vec<_>>(),
        [StatusCode::OK, StatusCode::FORBIDDEN, StatusCode::FORBIDDEN]
    );
    assert_eq!(replies[0].1["extra"], json!(["BANHANG.XEM"]));
}

#[tokio::test]
async fn a_manager_edits_a_role_only_within_the_permissions_the_manager_holds() {
    let (replies, audits) = replies_when_a_manager_edits_roles().await;
    assert_eq!(
        replies.iter().map(|reply| reply.0).collect::<Vec<_>>(),
        [StatusCode::FORBIDDEN, StatusCode::OK, StatusCode::FORBIDDEN]
    );
    assert_eq!(
        audits,
        [
            (
                "roles",
                "Đổi quyền vai trò Thu Ngân: Không thể thêm quyền mà bạn không có: HETHONG.LOG.XEM",
            ),
            (
                "roles",
                "Đổi quyền vai trò Phục vụ: Không thể sửa vai trò có quyền mà bạn không có: HETHONG.LOG.XEM",
            ),
        ]
        .map(|(table, description)| (table.to_owned(), description.to_owned()))
        .to_vec()
    );
}

#[tokio::test]
async fn a_staff_edit_that_changes_nothing_keeps_the_catalog_version_and_writes_no_audit_row() {
    let (statuses, versions, audit_rows, was_told) =
        versions_around_staff_edits_that_change_nothing().await;
    assert_eq!(statuses, [StatusCode::OK; 3]);
    assert_eq!(versions, [versions[0], versions[0], versions[0] + 1]);
    assert_eq!(audit_rows, 0);
    assert!(!was_told);
}
