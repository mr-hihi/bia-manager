#![allow(dead_code)]

pub mod club;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, PayBill, PayMethod};
use bia_core::state::SalesState;
use bia_core::sync::paths;
use bia_core::testkit::{self, ids, sample_catalog};
use bia_server::app::test_support::open_state_with_token;
use bia_server::app::{AppState, router};
use bia_server::store::{catalog, staff};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const PHONE: ([u8; 4], u16) = ([192, 168, 1, 20], 50_000);
const TOKEN_DAYS: i64 = 30;
const SALE_DEVICE: &str = "dev-a";

pub struct Shop {
    _dir: TempDir,
    pub state: AppState,
    app: Router,
    director_token: String,
    cashier_token: String,
    next_seq: AtomicU64,
}

impl Shop {
    pub async fn open() -> Shop {
        let (dir, state, director_token) = open_state_with_token(ids::DIRECTOR).await;
        let cashier_token = state
            .db
            .call(|conn| {
                let tx = conn.transaction()?;
                let token = staff::issue_token(&tx, &Id::from(ids::CASHIER), None, TOKEN_DAYS)?;
                tx.commit()?;
                Ok(token)
            })
            .await
            .unwrap();
        let app = router(state.clone()).layer(MockConnectInfo(SocketAddr::from(PHONE)));
        Shop {
            _dir: dir,
            state,
            app,
            director_token,
            cashier_token,
            next_seq: AtomicU64::new(1),
        }
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (status, _, bytes) = self.send_raw(method, path, token, body).await;
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn download(&self, path: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        self.send_raw(Method::GET, path, &self.director_token, None)
            .await
    }

    async fn send_raw(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let builder = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, "localhost")
            .header(AUTHORIZATION, format!("Bearer {token}"));
        let request = match body {
            Some(json) => builder
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string())),
            None => builder.body(Body::empty()),
        }
        .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, bytes.to_vec())
    }

    pub async fn as_director(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.send(method, path, &self.director_token, body).await
    }

    pub async fn as_cashier(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.send(method, path, &self.cashier_token, body).await
    }

    pub async fn get(&self, path: &str) -> Value {
        let (status, body) = self.as_director(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "GET {path} answered {body}");
        body
    }

    pub async fn push(&self, device: &str, ops: Vec<(&str, Op)>) -> Value {
        let envs: Vec<_> = ops
            .into_iter()
            .map(|(actor, op)| {
                let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
                testkit::env(device, seq, actor, op)
            })
            .collect();
        let (status, body) = self
            .as_director(
                Method::POST,
                paths::PUSH,
                Some(json!({
                    "device_id": device,
                    "client_now": bia_server::clock::now(),
                    "ops": envs,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "push answered {body}");
        body
    }

    pub async fn open_and_add_items(&self, session: &str, opened_at: UtcMs) {
        let catalog = sample_catalog();
        let open = testkit::open_table(&catalog, session, ids::TABLE_1, opened_at);
        let items = testkit::add_items(
            &catalog,
            session,
            &[(ids::WATER, 2)],
            opened_at.plus_minutes(5),
        );
        self.push(
            SALE_DEVICE,
            vec![(ids::CASHIER, open), (ids::CASHIER, items)],
        )
        .await;
    }

    pub async fn pay_by(&self, session: &str, paid_at: UtcMs, method: PayMethod) -> Id {
        let catalog = sample_catalog();
        let state = self.sales_state().await;
        let Op::PayBill(cash_payment) = testkit::pay_cash(&state, &catalog, session, paid_at)
        else {
            unreachable!("pay_cash builds a payment");
        };
        let payment = Op::PayBill(PayBill {
            method,
            ..cash_payment
        });
        self.push(SALE_DEVICE, vec![(ids::DIRECTOR, payment)]).await;
        testkit::bill_id(session, paid_at)
    }

    pub async fn pay(&self, session: &str, paid_at: UtcMs) -> Id {
        self.pay_by(session, paid_at, PayMethod::Cash).await
    }

    pub async fn sell_by(&self, session: &str, paid_at: UtcMs, method: PayMethod) -> Id {
        self.open_and_add_items(session, paid_at.minus_hours(1))
            .await;
        self.pay_by(session, paid_at, method).await
    }

    pub async fn sell(&self, session: &str, paid_at: UtcMs) -> Id {
        self.sell_by(session, paid_at, PayMethod::Cash).await
    }

    pub async fn grant_cashier(&self, codes: &[&str]) {
        let codes: Vec<String> = codes.iter().map(|code| (*code).to_owned()).collect();
        self.state
            .db
            .call(move |conn| {
                let tx = conn.transaction()?;
                catalog::update_role_codes(&tx, &Id::from(ids::CASHIER_ROLE), &codes)?;
                tx.commit()?;
                Ok(())
            })
            .await
            .unwrap();
    }

    /// Ends the working day as the director, in a session of its own because it is signed out.
    pub async fn end_day(&self, counted_cash: i64, note: &str) -> (StatusCode, Value) {
        let token = self
            .state
            .db
            .call(|conn| {
                let tx = conn.transaction()?;
                let token = staff::issue_token(&tx, &Id::from(ids::DIRECTOR), None, TOKEN_DAYS)?;
                tx.commit()?;
                Ok(token)
            })
            .await
            .unwrap();
        let (status, body) = self
            .send(
                Method::POST,
                paths::SHIFT_END_DAY,
                &token,
                Some(json!({
                    "counted_cash": counted_cash,
                    "counted_transfer": 0,
                    "left_cash": 0,
                    "note": note,
                })),
            )
            .await;
        if status == StatusCode::OK {
            (status, body["shift"].clone())
        } else {
            (status, body)
        }
    }

    pub async fn sales_state(&self) -> SalesState {
        let snapshot = self.get(paths::SNAPSHOT).await;
        serde_json::from_value(snapshot["state"].clone()).unwrap()
    }
}

pub fn bill_path(template: &str, bill_id: &Id) -> String {
    bia_core::sync::fill_path_id(template, bill_id)
}
