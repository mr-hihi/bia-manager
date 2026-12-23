use std::net::SocketAddr;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{Method, Request, StatusCode};
use bia_core::ids::Id;
use bia_core::ops::{Op, SetDiscounts};
use bia_core::state::SalesState;
use bia_core::sync::paths;
use bia_core::testkit::{self, ids, local_time, sample_catalog};
use bia_server::app::test_support::open_state_with_token;
use bia_server::app::{AppState, router};
use bia_server::error::codes;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const PHONE: ([u8; 4], u16) = ([192, 168, 1, 20], 50_000);

struct Shop {
    _dir: TempDir,
    state: AppState,
    app: Router,
    token: String,
}

impl Shop {
    async fn open_as(staff_id: &'static str) -> Shop {
        let (dir, state, token) = open_state_with_token(staff_id).await;
        let app = router(state.clone()).layer(MockConnectInfo(SocketAddr::from(PHONE)));
        Shop {
            _dir: dir,
            state,
            app,
            token,
        }
    }

    async fn open() -> Shop {
        Shop::open_as(ids::DIRECTOR).await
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

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.send(method, path, Some(&self.token), body).await
    }

    async fn add(&self, name: &str, card_code: &str, phone: &str) -> (StatusCode, Value) {
        self.call(
            Method::POST,
            paths::ADMIN_CUSTOMERS,
            Some(customer_body(name, card_code, phone)),
        )
        .await
    }

    async fn add_lan(&self) -> String {
        let (status, created) = self.add("Nguyễn Văn Lân", "TV-07", "0912345678").await;
        assert_eq!(status, StatusCode::CREATED);
        created["id"].as_str().unwrap().to_owned()
    }

    async fn change(&self, id: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::PUT, &customer_path(id), Some(body)).await
    }

    async fn hide(&self, id: &str) -> StatusCode {
        self.call(Method::DELETE, &customer_path(id), None).await.0
    }

    async fn list(&self, query: &str) -> Vec<Value> {
        let (status, found) = self
            .call(
                Method::GET,
                &format!("{}?q={query}", paths::ADMIN_CUSTOMERS),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        found.as_array().unwrap().clone()
    }

    async fn catalog_customers(&self) -> Vec<Value> {
        let (_, catalog) = self.call(Method::GET, paths::CATALOG, None).await;
        catalog["customers"].as_array().unwrap().clone()
    }

    async fn catalog_version(&self) -> i64 {
        let (_, catalog) = self.call(Method::GET, paths::CATALOG, None).await;
        catalog["version"].as_i64().unwrap()
    }

    async fn audit_rows(&self) -> Vec<(String, String)> {
        self.state
            .db
            .call(|conn| {
                let mut statement = conn.prepare(
                    "SELECT action, table_name FROM audit_log \
                     WHERE action IN ('DATA_ADD', 'DATA_EDIT', 'DATA_DELETE') ORDER BY id",
                )?;
                let rows = statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await
            .unwrap()
    }

    async fn pay_a_table_for(&self, customer_id: &str) -> i64 {
        let catalog = sample_catalog();
        let mut device = SalesState::default();
        let mut envs = Vec::new();
        let ops = [
            testkit::open_table(&catalog, "sess-a", ids::TABLE_1, local_time(14, 0)),
            testkit::add_items(&catalog, "sess-a", &[(ids::WATER, 2)], local_time(14, 5)),
            Op::SetDiscounts(SetDiscounts {
                session_id: Id::from("sess-a"),
                customer_id: Some(Id::from(customer_id)),
                promotion_id: None,
                manual: None,
                at: local_time(14, 6),
            }),
        ];
        for (index, op) in ops.into_iter().enumerate() {
            let env = testkit::env("dev-a", index as u64 + 1, ids::DIRECTOR, op);
            device.apply(&env, &catalog).unwrap();
            envs.push(env);
        }
        let payment = testkit::pay_cash(&device, &catalog, "sess-a", local_time(15, 0));
        let Op::PayBill(pay) = &payment else {
            unreachable!("pay_cash builds a payment");
        };
        let total = pay.draft.total;
        envs.push(testkit::env("dev-a", 4, ids::DIRECTOR, payment));
        let (status, _) = self
            .call(
                Method::POST,
                paths::PUSH,
                Some(json!({
                    "device_id": "dev-a",
                    "client_now": local_time(15, 0),
                    "ops": envs,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        total
    }
}

fn customer_body(name: &str, card_code: &str, phone: &str) -> Value {
    json!({
        "name": name,
        "card_code": card_code,
        "phone": phone,
        "birth_date": "1990-05-17",
        "discount_game_pct": 10,
        "discount_product_pct": 5,
        "accumulate_pct": 2,
    })
}

fn customer_path(id: &str) -> String {
    paths::ADMIN_CUSTOMER.replace("{id}", id)
}

fn names_of(customers: &[Value]) -> Vec<&str> {
    customers
        .iter()
        .map(|customer| customer["name"].as_str().unwrap())
        .collect()
}

async fn statuses_of_every_customer_call_as_a_cashier() -> Vec<StatusCode> {
    let director = Shop::open().await;
    let id = director.add_lan().await;
    let cashier = Shop::open_as(ids::CASHIER).await;
    let body = || Some(customer_body("Lân", "TV-08", "0900000000"));
    let mut statuses = Vec::new();
    for (method, path, body) in [
        (Method::GET, paths::ADMIN_CUSTOMERS.to_owned(), None),
        (Method::POST, paths::ADMIN_CUSTOMERS.to_owned(), body()),
        (Method::PUT, customer_path(&id), body()),
        (Method::DELETE, customer_path(&id), None),
    ] {
        statuses.push(cashier.call(method, &path, body).await.0);
    }
    statuses
}

async fn status_of_a_list_without_a_token() -> StatusCode {
    Shop::open()
        .await
        .send(Method::GET, paths::ADMIN_CUSTOMERS, None, None)
        .await
        .0
}

async fn added_customer_in_the_list_and_the_catalog() -> (Value, Vec<Value>, Vec<Value>, i64, i64) {
    let shop = Shop::open().await;
    let version_before = shop.catalog_version().await;
    let (status, created) = shop.add("  Nguyễn Văn Lân ", " TV-07 ", "0912345678").await;
    assert_eq!(status, StatusCode::CREATED);
    (
        created,
        shop.list("").await,
        shop.catalog_customers().await,
        version_before,
        shop.catalog_version().await,
    )
}

async fn replies_when_two_customers_share_a_card_code() -> [(StatusCode, Value); 3] {
    let shop = Shop::open().await;
    shop.add_lan().await;
    let (_, second) = shop.add("Trần Bình", "TV-08", "0987654321").await;
    let second_id = second["id"].as_str().unwrap().to_owned();
    [
        shop.add("Người khác", "TV-07", "0900000000").await,
        shop.change(
            &second_id,
            customer_body("Trần Bình", "TV-07", "0987654321"),
        )
        .await,
        shop.change(
            &second_id,
            customer_body("Trần Bình", "TV-08", "0987654321"),
        )
        .await,
    ]
}

async fn reply_when_a_card_code_differs_only_in_letter_case() -> (StatusCode, Value) {
    let shop = Shop::open().await;
    shop.add_lan().await;
    shop.add("Trần Bình", "tv-07", "0987654321").await
}

async fn replies_to_bad_customer_bodies() -> Vec<(StatusCode, Value)> {
    let shop = Shop::open().await;
    let mut replies = Vec::new();
    for body in [
        customer_body("  ", "TV-07", "0912345678"),
        customer_body("Lân", "", "0912345678"),
        customer_body("Lân", "TV-07", " "),
        json!({
            "name": "Lân",
            "card_code": "TV-07",
            "phone": "0912345678",
            "discount_game_pct": 101,
            "discount_product_pct": 0,
            "accumulate_pct": 0,
        }),
    ] {
        replies.push(
            shop.call(Method::POST, paths::ADMIN_CUSTOMERS, Some(body))
                .await,
        );
    }
    replies.push(
        shop.call(
            Method::PUT,
            &customer_path("k-404"),
            Some(customer_body("Lân", "TV-07", "0912345678")),
        )
        .await,
    );
    replies
}

async fn names_found_by(queries: [&str; 5]) -> Vec<Vec<String>> {
    let shop = Shop::open().await;
    shop.add_lan().await;
    shop.add("Trần Bình", "KH-99", "0987654321").await;
    let mut found = Vec::new();
    for query in queries {
        found.push(
            names_of(&shop.list(query).await)
                .into_iter()
                .map(str::to_owned)
                .collect(),
        );
    }
    found
}

async fn spent_after_paying_a_table_for_a_customer() -> (i64, Vec<Value>) {
    let shop = Shop::open().await;
    let id = shop.add_lan().await;
    shop.add("Trần Bình", "KH-99", "0987654321").await;
    let total = shop.pay_a_table_for(&id).await;
    (total, shop.list("").await)
}

async fn replies_after_hiding_a_customer()
-> (StatusCode, Vec<Value>, Vec<Value>, StatusCode, StatusCode) {
    let shop = Shop::open().await;
    let id = shop.add_lan().await;
    let hidden = shop.hide(&id).await;
    let listed = shop.list("").await;
    let in_catalog = shop.catalog_customers().await;
    let hidden_again = shop.hide(&id).await;
    let (changed_while_hidden, _) = shop
        .change(&id, customer_body("Lân", "TV-07", "0912345678"))
        .await;
    (
        hidden,
        listed,
        in_catalog,
        hidden_again,
        changed_while_hidden,
    )
}

async fn replies_and_versions_around_an_edit_that_changes_nothing()
-> ((StatusCode, Value), [i64; 3]) {
    let shop = Shop::open().await;
    let id = shop.add_lan().await;
    let after_adding = shop.catalog_version().await;
    let unchanged = shop
        .change(
            &id,
            customer_body("  Nguyễn Văn Lân ", "TV-07", "0912345678"),
        )
        .await;
    let after_unchanged = shop.catalog_version().await;
    shop.change(&id, customer_body("Lân Nguyễn", "TV-07", "0912345678"))
        .await;
    let after_changed = shop.catalog_version().await;
    (unchanged, [after_adding, after_unchanged, after_changed])
}

async fn audit_rows_after_adding_editing_and_hiding() -> Vec<(String, String)> {
    let shop = Shop::open().await;
    let id = shop.add_lan().await;
    shop.change(&id, customer_body("Nguyễn Văn Lân", "TV-07", "0912345678"))
        .await;
    shop.change(&id, customer_body("Lân Nguyễn", "TV-07", "0912345678"))
        .await;
    shop.hide(&id).await;
    shop.audit_rows().await
}

#[tokio::test]
async fn a_cashier_without_the_customer_permissions_is_refused_every_call() {
    assert_eq!(
        statuses_of_every_customer_call_as_a_cashier().await,
        vec![StatusCode::FORBIDDEN; 4]
    );
}

#[tokio::test]
async fn the_customer_list_needs_a_token() {
    assert_eq!(
        status_of_a_list_without_a_token().await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_new_customer_is_trimmed_listed_and_in_the_catalog_under_a_new_version() {
    let (created, listed, in_catalog, version_before, version_after) =
        added_customer_in_the_list_and_the_catalog().await;
    assert_eq!(created["name"], "Nguyễn Văn Lân");
    assert_eq!(created["card_code"], "TV-07");
    assert_eq!(created["birth_date"], "1990-05-17");
    assert_eq!(created["active"], true);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], created["id"]);
    assert_eq!(listed[0]["total_spent"], 0);
    assert_eq!(in_catalog.len(), 1);
    assert_eq!(in_catalog[0]["id"], created["id"]);
    assert_eq!(version_after, version_before + 1);
}

#[tokio::test]
async fn a_card_code_another_customer_holds_is_a_conflict_and_your_own_is_not() {
    let [added, taken_by_edit, kept_own] = replies_when_two_customers_share_a_card_code().await;
    assert_eq!(added.0, StatusCode::CONFLICT);
    assert_eq!(added.1["code"], codes::CARD_CODE_TAKEN);
    assert_eq!(taken_by_edit.0, StatusCode::CONFLICT);
    assert_eq!(kept_own.0, StatusCode::OK);
}

#[tokio::test]
async fn a_card_code_that_differs_only_in_letter_case_is_a_conflict() {
    let (status, body) = reply_when_a_card_code_differs_only_in_letter_case().await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], codes::CARD_CODE_TAKEN);
}

#[tokio::test]
async fn a_customer_body_missing_a_required_text_or_over_a_percent_is_refused() {
    let replies = replies_to_bad_customer_bodies().await;
    assert_eq!(
        replies
            .iter()
            .map(|(status, body)| (*status, body["code"].as_str().unwrap_or_default()))
            .collect::<Vec<_>>(),
        vec![
            (StatusCode::BAD_REQUEST, codes::INVALID_INPUT),
            (StatusCode::BAD_REQUEST, codes::INVALID_INPUT),
            (StatusCode::BAD_REQUEST, codes::INVALID_INPUT),
            (StatusCode::BAD_REQUEST, codes::INVALID_INPUT),
            (StatusCode::NOT_FOUND, codes::NOT_FOUND),
        ]
    );
}

#[tokio::test]
async fn the_list_searches_name_phone_and_card_code_without_accents() {
    assert_eq!(
        names_found_by(["van%20lan", "0987", "kh-99", "", "zzz"]).await,
        vec![
            vec![String::from("Nguyễn Văn Lân")],
            vec![String::from("Trần Bình")],
            vec![String::from("Trần Bình")],
            vec![String::from("Nguyễn Văn Lân"), String::from("Trần Bình")],
            Vec::<String>::new(),
        ]
    );
}

#[tokio::test]
async fn the_list_shows_what_each_customer_has_spent_on_paid_bills() {
    let (total, listed) = spent_after_paying_a_table_for_a_customer().await;
    assert!(total > 0);
    assert_eq!(
        listed
            .iter()
            .map(|customer| customer["total_spent"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        vec![total, 0]
    );
}

#[tokio::test]
async fn a_hidden_customer_leaves_the_list_stays_in_the_catalog_and_cannot_be_hidden_or_edited_again()
 {
    let (hidden, listed, in_catalog, hidden_again, changed_while_hidden) =
        replies_after_hiding_a_customer().await;
    assert_eq!(hidden, StatusCode::NO_CONTENT);
    assert_eq!(listed, Vec::<Value>::new());
    assert_eq!(in_catalog.len(), 1);
    assert_eq!(in_catalog[0]["active"], false);
    assert_eq!(hidden_again, StatusCode::NOT_FOUND);
    assert_eq!(changed_while_hidden, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn every_customer_write_is_audited_and_an_edit_that_changes_nothing_is_not() {
    let rows = audit_rows_after_adding_editing_and_hiding().await;
    let customers = String::from("customers");
    assert_eq!(
        rows,
        vec![
            (String::from("DATA_ADD"), customers.clone()),
            (String::from("DATA_EDIT"), customers.clone()),
            (String::from("DATA_DELETE"), customers),
        ]
    );
}

#[tokio::test]
async fn an_edit_that_changes_nothing_answers_the_customer_and_keeps_the_catalog_version() {
    let ((status, customer), [after_adding, after_unchanged, after_changed]) =
        replies_and_versions_around_an_edit_that_changes_nothing().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(customer["name"], json!("Nguyễn Văn Lân"));
    assert_eq!(after_unchanged, after_adding);
    assert_eq!(after_changed, after_adding + 1);
}
