use std::io::{Cursor, Read};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::request::Builder;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use bia_core::catalog::Catalog;
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, PayMethod};
use bia_core::state::SalesState;
use bia_core::sync::{fill_path_id, paths};
use bia_core::testkit::{self, ids, sample_catalog};
use bia_server::app::test_support::open_seeded_state;
use bia_server::app::{AppState, router};
use bia_server::clock;
use chrono::NaiveDate;
use rusqlite::params;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;
use zip::ZipArchive;

use super::PHONE;

pub const MANAGER_ROLE: &str = "role-2";
pub const CASHIER_ROLE: &str = "role-3";
pub const WAITER_ROLE: &str = "role-4";
pub const RECEPTIONIST_ROLE: &str = "role-5";
pub const PASSWORD: &str = "matkhau1";
pub const COUNTER_PC: &str = "dev-counter";
pub const STAFF_PHONE: &str = "dev-phone";
pub const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
pub const ATTENDANCE: &str = "/api/attendance";

const SALE_DEVICE: &str = "dev-sale";
const MINUTE_MS: i64 = 60_000;
const TEST_ROOM_MS: i64 = 12_000;

/// A seeded club whose staff sign in with real accounts, so each login runs the attendance rules.
pub struct Club {
    _dir: TempDir,
    pub state: AppState,
    app: Router,
    pub director: Member,
    next_seq: AtomicU64,
}

pub struct Member {
    pub id: String,
    pub account: String,
    pub token: String,
}

pub struct Download {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
}

impl Download {
    pub fn read_part(&self, name: &str) -> String {
        let mut text = String::new();
        ZipArchive::new(Cursor::new(&self.bytes))
            .unwrap()
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }
}

impl Club {
    pub async fn open() -> Club {
        leave_the_end_of_the_minute().await;
        let (dir, state) = open_seeded_state().await;
        let app = router(state.clone()).layer(MockConnectInfo(SocketAddr::from(PHONE)));
        let mut club = Club {
            _dir: dir,
            state,
            app,
            director: Member {
                id: String::new(),
                account: String::from("chuquan"),
                token: String::new(),
            },
            next_seq: AtomicU64::new(1),
        };
        let (status, reply) = club
            .send(
                Method::POST,
                paths::AUTH_SETUP,
                "",
                Some(json!({
                    "name": "Chủ quán",
                    "account": club.director.account,
                    "password": PASSWORD,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "setup answered {reply}");
        club.director.id = text(&reply["me"]["id"]);
        club.director.token = text(&reply["token"]);
        club
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let reply = self.request(method, path, token, body).await;
        (
            reply.status,
            serde_json::from_slice(&reply.bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn download(&self, path: &str, token: &str) -> Download {
        self.request(Method::GET, path, token, None).await
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> Download {
        let builder = start_request(method, path, token);
        let request = match body {
            Some(json) => builder
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string())),
            None => builder.body(Body::empty()),
        }
        .unwrap();
        self.answer(request).await
    }

    pub async fn upload(
        &self,
        path: &str,
        token: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> (StatusCode, Value) {
        let request = start_request(Method::PUT, path, token)
            .header(CONTENT_TYPE, mime)
            .body(Body::from(bytes))
            .unwrap();
        let reply = self.answer(request).await;
        (
            reply.status,
            serde_json::from_slice(&reply.bytes).unwrap_or(Value::Null),
        )
    }

    async fn answer(&self, request: Request<Body>) -> Download {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        Download {
            status,
            headers,
            bytes: bytes.to_vec(),
        }
    }

    pub async fn as_director(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.send(method, path, &self.director.token, body).await
    }

    pub async fn get(&self, path: &str) -> Value {
        let (status, body) = self.as_director(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "GET {path} answered {body}");
        body
    }

    pub async fn sales_state(&self) -> SalesState {
        let snapshot = self.get(paths::SNAPSHOT).await;
        serde_json::from_value(snapshot["state"].clone()).unwrap()
    }

    /// Creates the account without signing in, so the member has no attendance row yet.
    pub async fn hire(&self, account: &str, name: &str, role_id: &str) -> Member {
        let (status, body) = self
            .as_director(
                Method::POST,
                paths::ADMIN_STAFF,
                Some(json!({
                    "account": account,
                    "name": name,
                    "password": PASSWORD,
                    "role_id": role_id,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "hiring answered {body}");
        Member {
            id: text(&body["id"]),
            account: account.to_owned(),
            token: String::new(),
        }
    }

    pub async fn sign_in(&self, member: &Member, device: &str) -> Member {
        let (status, reply) = self
            .send(
                Method::POST,
                paths::AUTH_LOGIN,
                "",
                Some(json!({
                    "account": member.account,
                    "password": PASSWORD,
                    "device_id": device,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "login answered {reply}");
        Member {
            id: member.id.clone(),
            account: member.account.clone(),
            token: text(&reply["token"]),
        }
    }

    pub async fn hire_and_sign_in(&self, account: &str, name: &str, role_id: &str) -> Member {
        let member = self.hire(account, name, role_id).await;
        self.sign_in(&member, COUNTER_PC).await
    }

    pub async fn session_status(&self, member: &Member) -> StatusCode {
        self.send(Method::GET, paths::ME, &member.token, None)
            .await
            .0
    }

    pub async fn role_codes(&self, role_id: &str) -> Vec<String> {
        let roles = self.get(paths::ADMIN_ROLES).await;
        let role = roles
            .as_array()
            .unwrap()
            .iter()
            .find(|role| role["id"] == role_id)
            .unwrap();
        serde_json::from_value(role["codes"].clone()).unwrap()
    }

    pub async fn revoke(&self, role_id: &str, code: &str) {
        let mut codes = self.role_codes(role_id).await;
        codes.retain(|held| held != code);
        self.set_role_codes(role_id, codes).await;
    }

    pub async fn grant(&self, role_id: &str, code: &str) {
        let mut codes = self.role_codes(role_id).await;
        codes.push(code.to_owned());
        self.set_role_codes(role_id, codes).await;
    }

    async fn set_role_codes(&self, role_id: &str, codes: Vec<String>) {
        let (status, body) = self
            .as_director(
                Method::PUT,
                &fill_path_id(paths::ADMIN_ROLE, &Id::from(role_id)),
                Some(json!({ "codes": codes })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "saving the role answered {body}");
    }

    pub async fn set_open_clock_in(&self, member: &Member, at: UtcMs) {
        let staff_id = member.id.clone();
        self.state
            .db
            .call(move |conn| {
                let changed = conn.execute(
                    "UPDATE attendance SET clock_in_at = ?2 \
                     WHERE staff_id = ?1 AND clock_out_at IS NULL",
                    params![staff_id, at.0],
                )?;
                assert_eq!(changed, 1, "the member has one open attendance row");
                Ok(())
            })
            .await
            .unwrap();
    }

    pub async fn set_session_start(&self, member: &Member, at: UtcMs) {
        let staff_id = member.id.clone();
        self.state
            .db
            .call(move |conn| {
                conn.execute(
                    "UPDATE staff_tokens SET created_at = ?2 WHERE staff_id = ?1",
                    params![staff_id, at.0],
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }

    /// Records a closed row at a past time: a login moved back, then corrected by the director.
    pub async fn record_work(&self, member: &Member, from: UtcMs, minutes: u32) -> String {
        self.sign_in(member, STAFF_PHONE).await;
        self.set_open_clock_in(member, from).await;
        let rows = self.attendance_of(member).await;
        let row_id = rows
            .iter()
            .find(|row| row["clock_in_at"] == from.0)
            .map(|row| text(&row["id"]))
            .unwrap();
        let (status, body) = self
            .correct(
                &self.director.token,
                &row_id,
                from,
                from.plus_minutes(minutes),
                "Nhập tay",
            )
            .await;
        assert_eq!(status, StatusCode::OK, "the correction answered {body}");
        row_id
    }

    pub async fn correct(
        &self,
        token: &str,
        row_id: &str,
        clock_in_at: UtcMs,
        clock_out_at: UtcMs,
        reason: &str,
    ) -> (StatusCode, Value) {
        self.send(
            Method::PUT,
            &format!("{ATTENDANCE}/{row_id}"),
            token,
            Some(json!({
                "clock_in_at": clock_in_at,
                "clock_out_at": clock_out_at,
                "reason": reason,
            })),
        )
        .await
    }

    /// The rows of one member, oldest clock-in first.
    pub async fn attendance_of(&self, member: &Member) -> Vec<Value> {
        let body = self
            .get(&format!("{ATTENDANCE}?staff_id={}", member.id))
            .await;
        let mut rows = body["rows"].as_array().unwrap().clone();
        rows.sort_by_key(|row| row["clock_in_at"].as_i64());
        rows
    }

    pub async fn count_audits(&self, action: &'static str) -> i64 {
        self.state
            .db
            .call(move |conn| {
                Ok(conn.query_row(
                    "SELECT COUNT(*) FROM audit_log WHERE action = ?1",
                    [action],
                    |row| row.get(0),
                )?)
            })
            .await
            .unwrap()
    }

    pub async fn start_table(&self, session: &str) {
        let catalog = sample_catalog();
        let opened_at = clock::now().minus_hours(1);
        self.push(vec![testkit::open_table(
            &catalog,
            session,
            ids::TABLE_2,
            opened_at,
        )])
        .await;
    }

    /// Sells one hour of play and two drinks, and gives the total of the bill.
    pub async fn sell(&self, session: &str, paid_at: UtcMs, method: PayMethod) -> i64 {
        let catalog = sample_catalog();
        let opened_at = paid_at.minus_hours(1);
        let played = vec![
            testkit::open_table(&catalog, session, ids::TABLE_1, opened_at),
            testkit::add_items(
                &catalog,
                session,
                &[(ids::WATER, 2)],
                opened_at.plus_minutes(5),
            ),
        ];
        let state = testkit::state_after(played.clone());
        let payment = testkit::pay_by(&state, &catalog, session, method, paid_at);
        self.push(played.into_iter().chain([payment]).collect())
            .await;
        let bill_id = testkit::bill_id(session, paid_at);
        let bills = self.get(paths::BILLS).await;
        bills["page"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == bill_id.as_str())
            .and_then(|row| row["total"].as_i64())
            .unwrap()
    }

    pub async fn push(&self, ops: Vec<Op>) {
        let envs: Vec<_> = ops
            .into_iter()
            .map(|op| {
                let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
                testkit::env(SALE_DEVICE, seq, &self.director.id, op)
            })
            .collect();
        let (status, body) = self
            .as_director(
                Method::POST,
                paths::PUSH,
                Some(json!({
                    "device_id": SALE_DEVICE,
                    "client_now": clock::now(),
                    "ops": envs,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "push answered {body}");
    }
}

fn start_request(method: Method, path: &str, token: &str) -> Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(HOST, "localhost")
        .header(AUTHORIZATION, format!("Bearer {token}"))
}

pub fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

pub fn find_table_id(catalog: &Catalog, name: &str) -> Id {
    catalog
        .tables
        .iter()
        .find(|table| table.name == name)
        .map(|table| table.id.clone())
        .unwrap()
}

pub fn find_product_id(catalog: &Catalog, name: &str) -> Id {
    catalog
        .products
        .iter()
        .find(|product| product.name == name)
        .map(|product| product.id.clone())
        .unwrap()
}

/// Hours are counted from minute to minute, so a test that starts just before the next minute
/// would see one minute more between two moments of its own.
async fn leave_the_end_of_the_minute() {
    let now = clock::now();
    let left = MINUTE_MS - (now.0 - whole_minute(now).0);
    if left < TEST_ROOM_MS {
        tokio::time::sleep(Duration::from_millis(left.unsigned_abs())).await;
    }
}

pub fn whole_minute(at: UtcMs) -> UtcMs {
    UtcMs(at.0 - at.0.rem_euclid(MINUTE_MS))
}

pub fn hours_ago(hours: u32) -> UtcMs {
    clock::now().minus_hours(hours)
}

pub fn day_before_today(days: i64) -> NaiveDate {
    LocalClock::default().local_date(clock::now()) - chrono::Duration::days(days)
}

pub fn local_time_on(day: NaiveDate, hour: u16, minute: u16) -> UtcMs {
    LocalClock::default().from_local(day, hour * 60 + minute)
}
