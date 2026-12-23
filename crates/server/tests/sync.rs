use std::collections::BTreeMap;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{Method, Request, StatusCode};
use bia_core::bill::{BillDraft, DiscountValue, ManualDiscount};
use bia_core::booking::BookingStatus;
use bia_core::catalog::Catalog;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{BookingCreate, Op, OpEnvelope, PayBill, PayMethod, ReturnItem, SetDiscounts};
use bia_core::perm;
use bia_core::state::{HOT_WINDOW_HOURS, SalesState};
use bia_core::sync::{
    MAX_PUSH_BATCH, OpResult, OpStatus, PullResponse, PushRequest, PushResponse, Snapshot,
    SyncIssue, paths,
};
use bia_core::testkit::{self, ids, sample_catalog};
use bia_server::app::test_support::open_state_with_token;
use bia_server::app::{AppState, router};
use bia_server::db::Db;
use bia_server::store;
use bia_server::{clock, error};
use futures_util::StreamExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tempfile::TempDir;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::time::timeout;
use tower::ServiceExt;

const DEVICE_A: &str = "dev-a";
const DEVICE_B: &str = "dev-b";
const DEVICE_C: &str = "dev-c";

struct Club {
    dir: TempDir,
    state: AppState,
    app: Router,
    token: String,
    start: UtcMs,
}

impl Club {
    async fn open() -> Club {
        Club::open_from(clock::now().minus_hours(3)).await
    }

    async fn open_from(start: UtcMs) -> Club {
        let (dir, state, token) = open_state_with_token(ids::DIRECTOR).await;
        let app = router(state.clone());
        Club {
            dir,
            state,
            app,
            token,
            start,
        }
    }

    fn at(&self, minutes: u32) -> UtcMs {
        self.start.plus_minutes(minutes)
    }

    async fn send<T: DeserializeOwned>(&self, request: Request<Body>) -> (StatusCode, T) {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    async fn push(&self, device: &str, envs: &[OpEnvelope]) -> Vec<OpResult> {
        let (status, response): (StatusCode, PushResponse) =
            self.send(self.push_request(device, envs)).await;
        assert_eq!(status, StatusCode::OK);
        response.results
    }

    fn push_request(&self, device: &str, envs: &[OpEnvelope]) -> Request<Body> {
        let body = PushRequest {
            device_id: Id::from(device),
            client_now: clock::now(),
            ops: envs.to_vec(),
        };
        json_request(Method::POST, "/api/sync/push", Some(&self.token), &body)
    }

    async fn pull(&self, query: &str) -> PullResponse {
        let uri = format!("/api/sync/pull?{query}");
        let (status, response) = self.send(get_request(&uri, Some(&self.token))).await;
        assert_eq!(status, StatusCode::OK);
        response
    }

    async fn snapshot(&self) -> Snapshot {
        let (status, snapshot) = self
            .send(get_request("/api/sync/snapshot", Some(&self.token)))
            .await;
        assert_eq!(status, StatusCode::OK);
        snapshot
    }

    async fn set_cashier_codes(&self, codes: &[&str]) {
        let stored = serde_json::to_string(codes).unwrap();
        self.state
            .db
            .call(move |conn| {
                conn.execute(
                    "UPDATE roles SET codes = ?1 WHERE id = ?2",
                    rusqlite::params![stored, ids::CASHIER_ROLE],
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }

    async fn count_rows(&self, table: &'static str) -> i64 {
        self.state
            .db
            .call(move |conn| {
                Ok(
                    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                        row.get(0)
                    })?,
                )
            })
            .await
            .unwrap()
    }
}

struct Device {
    name: &'static str,
    catalog: Catalog,
    state: SalesState,
    envs: Vec<OpEnvelope>,
}

impl Device {
    fn new(name: &'static str) -> Device {
        Device {
            name,
            catalog: sample_catalog(),
            state: SalesState::default(),
            envs: Vec::new(),
        }
    }

    fn record(&mut self, actor: &str, op: Op) -> &mut Device {
        let env = testkit::env(self.name, self.envs.len() as u64 + 1, actor, op);
        self.state.apply(&env, &self.catalog).unwrap();
        self.envs.push(env);
        self
    }

    fn sell(&mut self, session: &str, table: &str, times: [UtcMs; 3]) -> &mut Device {
        let [opened_at, ordered_at, paid_at] = times;
        let open = testkit::open_table(&self.catalog, session, table, opened_at);
        let items = testkit::add_items(
            &self.catalog,
            session,
            &[(ids::WATER, 2), (ids::RICE_PAPER, 1)],
            ordered_at,
        );
        self.record(ids::CASHIER, open).record(ids::CASHIER, items);
        let payment = testkit::pay_cash(&self.state, &self.catalog, session, paid_at);
        self.record(ids::CASHIER, payment)
    }
}

fn json_request<T: Serialize>(
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: &T,
) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(HOST, "localhost:8686")
        .header(CONTENT_TYPE, "application/json");
    with_token(builder, token)
        .body(Body::from(serde_json::to_vec(body).unwrap()))
        .unwrap()
}

fn get_request(uri: &str, token: Option<&str>) -> Request<Body> {
    let builder = Request::builder().uri(uri).header(HOST, "localhost:8686");
    with_token(builder, token).body(Body::empty()).unwrap()
}

fn with_token(
    builder: axum::http::request::Builder,
    token: Option<&str>,
) -> axum::http::request::Builder {
    match token {
        Some(token) => builder.header(AUTHORIZATION, format!("Bearer {token}")),
        None => builder,
    }
}

fn statuses(results: &[OpResult]) -> Vec<OpStatus> {
    results.iter().map(|result| result.status).collect()
}

fn seqs(results: &[OpResult]) -> Vec<Option<i64>> {
    results.iter().map(|result| result.seq).collect()
}

fn one_sale(club: &Club) -> Device {
    let mut device = Device::new(DEVICE_A);
    device.sell(
        "sess-a",
        ids::TABLE_1,
        [club.at(0), club.at(5), club.at(61)],
    );
    device
}

fn three_devices(club: &Club) -> [Device; 3] {
    let mut device_a = Device::new(DEVICE_A);
    device_a.sell(
        "sess-a",
        ids::TABLE_1,
        [club.at(0), club.at(10), club.at(70)],
    );
    let mut device_b = Device::new(DEVICE_B);
    device_b.sell(
        "sess-b",
        ids::TABLE_2,
        [club.at(3), club.at(4), club.at(95)],
    );
    let mut device_c = Device::new(DEVICE_C);
    device_c.sell(
        "sess-c",
        ids::TABLE_1,
        [club.at(20), club.at(21), club.at(80)],
    );
    [device_a, device_b, device_c]
}

type BillSet = BTreeMap<Id, i64>;

fn bill_set(snapshot: &Snapshot) -> BillSet {
    snapshot
        .state
        .bills
        .values()
        .map(|bill| (bill.session_id.clone(), bill.draft.total))
        .collect()
}

async fn push_same_batch_twice() -> (Club, Vec<OpResult>, Vec<OpResult>, (i64, i64)) {
    let club = Club::open().await;
    let sale = one_sale(&club);
    let first = club.push(DEVICE_A, &sale.envs).await;
    let second = club.push(DEVICE_A, &sale.envs).await;
    let counts = (club.count_rows("ops").await, club.count_rows("bills").await);
    (club, first, second, counts)
}

type BillsAndRows = (BillSet, i64, i64);

async fn bills_and_rows_after_one_pass(start: UtcMs) -> BillsAndRows {
    let club = Club::open_from(start).await;
    let devices = three_devices(&club);
    for device in &devices {
        club.push(device.name, &device.envs).await;
    }
    (
        bill_set(&club.snapshot().await),
        club.count_rows("ops").await,
        club.count_rows("bills").await,
    )
}

async fn bills_and_rows_after_resent_and_reordered_batches(start: UtcMs) -> BillsAndRows {
    let club = Club::open_from(start).await;
    let [device_a, device_b, device_c] = three_devices(&club);
    club.push(DEVICE_C, &device_c.envs).await;
    club.push(DEVICE_A, &device_a.envs[..2]).await;
    club.push(DEVICE_B, &device_b.envs[..1]).await;
    club.push(DEVICE_B, &device_b.envs).await;
    club.push(DEVICE_A, &device_a.envs).await;
    club.push(DEVICE_C, &device_c.envs).await;
    club.push(DEVICE_B, &device_b.envs[2..]).await;
    (
        bill_set(&club.snapshot().await),
        club.count_rows("ops").await,
        club.count_rows("bills").await,
    )
}

async fn one_pass_and_mixed_pass_from_one_start() -> (BillsAndRows, BillsAndRows) {
    let start = clock::now().minus_hours(3);
    (
        bills_and_rows_after_one_pass(start).await,
        bills_and_rows_after_resent_and_reordered_batches(start).await,
    )
}

async fn pulls_after_one_sale() -> [PullResponse; 4] {
    let club = Club::open().await;
    club.push(DEVICE_A, &one_sale(&club).envs).await;
    [
        club.pull("after=1").await,
        club.pull("after=0&limit=1").await,
        club.pull("after=3").await,
        club.pull("after=99").await,
    ]
}

fn logged_seqs(pull: &PullResponse) -> Vec<i64> {
    pull.ops.iter().map(|logged| logged.seq).collect()
}

fn transfer_payment_by_cashier(club: &Club) -> Vec<OpEnvelope> {
    let mut device = Device::new(DEVICE_A);
    device.sell(
        "sess-a",
        ids::TABLE_1,
        [club.at(0), club.at(5), club.at(61)],
    );
    let Op::PayBill(payment) = device.envs[2].op.clone() else {
        unreachable!("the third op of a sale is its payment");
    };
    let transfer = Op::PayBill(PayBill {
        method: PayMethod::Transfer,
        ..payment
    });
    vec![
        device.envs[0].clone(),
        testkit::env(DEVICE_A, 3, ids::CASHIER, transfer),
        testkit::env(
            DEVICE_A,
            4,
            "staff-404",
            testkit::stop_table("sess-a", 1, club.at(30)),
        ),
        testkit::env(
            DEVICE_A,
            5,
            ids::CASHIER,
            testkit::stop_table("sess-404", 1, club.at(30)),
        ),
    ]
}

async fn push_refused_ops() -> (Vec<OpResult>, Vec<OpResult>, (i64, i64)) {
    let club = Club::open().await;
    let envs = transfer_payment_by_cashier(&club);
    let first = club.push(DEVICE_A, &envs).await;
    let again = club.push(DEVICE_A, &envs).await;
    let counts = (club.count_rows("ops").await, club.count_rows("bills").await);
    (first, again, counts)
}

const UNREADABLE_OP_ID: &str = "op-from-a-newer-app";

fn op_of_an_unknown_kind(model: &OpEnvelope) -> serde_json::Value {
    let mut received = serde_json::to_value(model).unwrap();
    received["op_id"] = serde_json::Value::from(UNREADABLE_OP_ID);
    received["op"] = serde_json::json!({ "kind": "teleport_table" });
    received
}

async fn push_with_an_unreadable_op_between_two_good_ones() -> (Vec<OpResult>, i64) {
    let club = Club::open().await;
    let sale = one_sale(&club);
    let body = serde_json::json!({
        "device_id": DEVICE_A,
        "client_now": clock::now(),
        "ops": [&sale.envs[0], op_of_an_unknown_kind(&sale.envs[1]), &sale.envs[1]],
    });
    let (status, response): (StatusCode, PushResponse) = club
        .send(json_request(
            Method::POST,
            paths::PUSH,
            Some(&club.token),
            &body,
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
    (response.results, club.count_rows("ops").await)
}

fn reason_heads(results: &[OpResult]) -> Vec<Option<&str>> {
    results
        .iter()
        .map(|result| {
            result
                .reason
                .as_deref()
                .map(|reason| reason.split_once(':').map_or(reason, |(head, _)| head))
        })
        .collect()
}

async fn issues_after_refused_ops() -> (StatusCode, Vec<SyncIssue>) {
    let club = Club::open().await;
    club.push(DEVICE_A, &transfer_payment_by_cashier(&club))
        .await;
    club.send(get_request(
        &format!("{}?limit=2", paths::SYNC_ISSUES),
        Some(&club.token),
    ))
    .await
}

fn issue_rows(issues: &[SyncIssue]) -> Vec<(i64, OpStatus, Option<&str>, Option<&str>)> {
    issues
        .iter()
        .map(|issue| {
            (
                issue.seq,
                issue.status,
                issue.reason.as_deref(),
                issue.actor_name.as_deref(),
            )
        })
        .collect()
}

async fn issues_status_for_a_cashier() -> StatusCode {
    let (_dir, state, token) = open_state_with_token(ids::CASHIER).await;
    router(state)
        .oneshot(get_request(paths::SYNC_ISSUES, Some(&token)))
        .await
        .unwrap()
        .status()
}

fn reasons(results: &[OpResult]) -> Vec<Option<String>> {
    results.iter().map(|result| result.reason.clone()).collect()
}

async fn event_error_after_resending_refused_ops() -> Option<TryRecvError> {
    let club = Club::open().await;
    let envs = transfer_payment_by_cashier(&club);
    club.push(DEVICE_A, &envs).await;
    let mut events = club.state.events.subscribe();
    club.push(DEVICE_A, &envs).await;
    events.try_recv().err()
}

type StatesAndOpRows = (SalesState, SalesState, i64);

async fn ram_and_reloaded_state_after_a_push_dropped_mid_batch() -> StatesAndOpRows {
    let club = Club::open().await;
    let sale = one_sale(&club);
    let write_lock = rusqlite::Connection::open(club.dir.path().join("bia.db")).unwrap();
    write_lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut push = Box::pin(
        club.app
            .clone()
            .oneshot(club.push_request(DEVICE_A, &sale.envs)),
    );
    let mut polls = 0;
    while club.state.sales.try_lock().is_ok() {
        polls += 1;
        assert!(polls < 500, "the push never took the sales lock");
        assert!(timeout(Duration::from_millis(10), &mut push).await.is_err());
    }
    assert!(
        timeout(Duration::from_millis(300), &mut push)
            .await
            .is_err()
    );
    drop(push);
    write_lock.execute_batch("ROLLBACK").unwrap();
    let ram = club.state.sales.lock().await.clone();
    let since = clock::now().minus_hours(HOT_WINDOW_HOURS);
    let loaded = club
        .state
        .db
        .call(move |conn| store::sales::load_hot(conn, since))
        .await
        .unwrap();
    (ram, loaded, club.count_rows("ops").await)
}

fn return_of_both_waters(club: &Club, return_id: &str, minutes: u32) -> Op {
    Op::ReturnItem(ReturnItem {
        session_id: Id::from("sess-a"),
        line_id: testkit::line_id("sess-a", ids::WATER, club.at(5)),
        return_id: Id::from(return_id),
        qty: 2,
        at: club.at(minutes),
    })
}

async fn push_one_line_returned_on_two_devices() -> (Vec<OpResult>, Vec<OpResult>, Snapshot, i64) {
    let club = Club::open().await;
    let mut device_a = Device::new(DEVICE_A);
    let open = testkit::open_table(&device_a.catalog, "sess-a", ids::TABLE_1, club.at(0));
    let water = testkit::add_items(&device_a.catalog, "sess-a", &[(ids::WATER, 2)], club.at(5));
    device_a
        .record(ids::CASHIER, open)
        .record(ids::CASHIER, water)
        .record(ids::CASHIER, return_of_both_waters(&club, "return-a", 10));
    let from_b = testkit::env(
        DEVICE_B,
        1,
        ids::CASHIER,
        return_of_both_waters(&club, "return-b", 12),
    );
    let from_a = club.push(DEVICE_A, &device_a.envs).await;
    let from_b = club.push(DEVICE_B, &[from_b]).await;
    (
        from_a,
        from_b,
        club.snapshot().await,
        club.count_rows("ops").await,
    )
}

fn director_envelope(device: &str, seq: u64, op: Op) -> OpEnvelope {
    testkit::env(device, seq, ids::DIRECTOR, op)
}

fn offline_transfers_of_one_session(club: &Club) -> [(&'static str, Vec<OpEnvelope>); 2] {
    let catalog = sample_catalog();
    let open_a = testkit::open_table(&catalog, "sess-a", ids::TABLE_1, club.at(0));
    let to_tea_table =
        testkit::transfer_table(&catalog, "sess-a", ids::TEA_TABLE, Some(2), club.at(20));
    let open_b = testkit::open_table(&catalog, "sess-b", ids::TABLE_2, club.at(1));
    let to_busy_table =
        testkit::transfer_table(&catalog, "sess-a", ids::TABLE_2, Some(3), club.at(30));
    [
        (
            DEVICE_A,
            vec![
                director_envelope(DEVICE_A, 1, open_a),
                director_envelope(DEVICE_A, 2, to_tea_table),
            ],
        ),
        (
            DEVICE_B,
            vec![
                director_envelope(DEVICE_B, 1, open_b),
                director_envelope(DEVICE_B, 2, to_busy_table),
            ],
        ),
    ]
}

async fn push_offline_transfers_of_one_session(club: &Club) -> Vec<Vec<OpResult>> {
    let mut results = Vec::new();
    for (device, envs) in offline_transfers_of_one_session(club) {
        results.push(club.push(device, &envs).await);
    }
    results
}

async fn results_of_offline_transfers_pushed_twice() -> (Vec<Vec<OpResult>>, Vec<Vec<OpResult>>) {
    let club = Club::open().await;
    let first = push_offline_transfers_of_one_session(&club).await;
    (first, push_offline_transfers_of_one_session(&club).await)
}

type SegmentRow = (Id, Option<UtcMs>);

async fn session_a_after_offline_transfers() -> (Club, Id, Vec<SegmentRow>) {
    let club = Club::open().await;
    push_offline_transfers_of_one_session(&club).await;
    let snapshot = club.snapshot().await;
    let session = &snapshot.state.sessions[&Id::from("sess-a")];
    let (table_id, segments) = (
        session.table_id.clone(),
        session
            .segments
            .iter()
            .map(|segment| (segment.table_id.clone(), segment.end_at))
            .collect(),
    );
    (club, table_id, segments)
}

async fn ram_resent_and_reloaded_state_after_offline_transfers() -> [SalesState; 3] {
    let club = Club::open().await;
    push_offline_transfers_of_one_session(&club).await;
    let ram = club.state.sales.lock().await.clone();
    push_offline_transfers_of_one_session(&club).await;
    let resent = club.state.sales.lock().await.clone();
    let since = clock::now().minus_hours(HOT_WINDOW_HOURS);
    let loaded = club
        .state
        .db
        .call(move |conn| store::sales::load_hot(conn, since))
        .await
        .unwrap();
    [ram, resent, loaded]
}

async fn push_a_pause_by_a_cashier() -> Vec<OpResult> {
    let club = Club::open().await;
    let open = testkit::open_table(&sample_catalog(), "sess-a", ids::TABLE_1, club.at(0));
    let pause = testkit::pause_table("sess-a", 1, club.at(10));
    club.push(
        DEVICE_A,
        &[
            testkit::env(DEVICE_A, 1, ids::CASHIER, open),
            testkit::env(DEVICE_A, 2, ids::CASHIER, pause),
        ],
    )
    .await
}

fn discounts_op(
    customer_id: Option<&str>,
    promotion_id: Option<&str>,
    has_manual: bool,
    at: UtcMs,
) -> Op {
    Op::SetDiscounts(SetDiscounts {
        session_id: Id::from("sess-a"),
        customer_id: customer_id.map(Id::from),
        promotion_id: promotion_id.map(Id::from),
        manual: has_manual.then(|| ManualDiscount {
            game: Some(DiscountValue::Percent(10)),
            product: None,
            reason: String::from("Khách quen"),
        }),
        at,
    })
}

async fn push_discount_changes_by_a_cashier_without_the_manual_discount_permission() -> Vec<OpResult>
{
    let club = Club::open().await;
    club.set_cashier_codes(&[
        perm::BANHANG_MOBAN,
        perm::BANHANG_GANKHACH,
        perm::BANHANG_SUKIEN,
    ])
    .await;
    let open = testkit::open_table(&sample_catalog(), "sess-a", ids::TABLE_1, club.at(0));
    let steps = [
        (ids::CASHIER, open),
        (ids::DIRECTOR, discounts_op(None, None, true, club.at(1))),
        (
            ids::CASHIER,
            discounts_op(Some("k-1"), None, true, club.at(2)),
        ),
        (
            ids::CASHIER,
            discounts_op(Some("k-1"), Some("promo-1"), true, club.at(3)),
        ),
        (
            ids::CASHIER,
            discounts_op(Some("k-1"), Some("promo-1"), false, club.at(4)),
        ),
        (ids::CASHIER, discounts_op(None, None, true, club.at(5))),
        (ids::CASHIER, discounts_op(None, None, true, club.at(6))),
    ];
    let envs: Vec<OpEnvelope> = steps
        .into_iter()
        .enumerate()
        .map(|(index, (actor, op))| testkit::env(DEVICE_A, index as u64 + 1, actor, op))
        .collect();
    club.push(DEVICE_A, &envs).await
}

fn returned_quantities(snapshot: &Snapshot) -> (i32, Vec<i32>) {
    let line = &snapshot.state.sessions[&Id::from("sess-a")].lines[0];
    (
        line.returned_qty,
        line.returns.iter().map(|done| done.qty).collect(),
    )
}

async fn ram_and_reloaded_state() -> (SalesState, SalesState) {
    let club = Club::open().await;
    for device in three_devices(&club) {
        club.push(device.name, &device.envs).await;
    }
    let ram = club.state.sales.lock().await.clone();
    let path = club.dir.path().join("bia.db");
    let Club {
        dir, state, app, ..
    } = club;
    drop((state, app));
    let reopened = Db::open(&path).unwrap();
    let since = clock::now().minus_hours(HOT_WINDOW_HOURS);
    let loaded = reopened
        .call(move |conn| store::sales::load_hot(conn, since))
        .await
        .unwrap();
    drop(dir);
    (ram, loaded)
}

async fn bill_numbers_of_three_sales() -> Vec<Option<i64>> {
    let club = Club::open().await;
    let mut bill_numbers = Vec::new();
    for device in three_devices(&club) {
        let results = club.push(device.name, &device.envs).await;
        bill_numbers.push(results[2].bill_no);
    }
    bill_numbers
}

async fn statuses_without_token_and_with_a_huge_batch() -> (StatusCode, String, StatusCode, String)
{
    let club = Club::open().await;
    let sale = one_sale(&club);
    let body = PushRequest {
        device_id: Id::from(DEVICE_A),
        client_now: clock::now(),
        ops: sale.envs.clone(),
    };
    let (no_token_status, no_token_body): (StatusCode, serde_json::Value) = club
        .send(json_request(Method::POST, "/api/sync/push", None, &body))
        .await;
    let huge: Vec<OpEnvelope> = (0..=MAX_PUSH_BATCH).map(|_| sale.envs[0].clone()).collect();
    let (huge_status, huge_body): (StatusCode, serde_json::Value) =
        club.send(club.push_request(DEVICE_A, &huge)).await;
    (
        no_token_status,
        no_token_body["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        huge_status,
        huge_body["code"].as_str().unwrap_or_default().to_owned(),
    )
}

async fn snapshot_and_catalog_after_one_sale() -> (Snapshot, Catalog) {
    let club = Club::open().await;
    club.push(DEVICE_A, &one_sale(&club).envs).await;
    let snapshot = club.snapshot().await;
    let (_, catalog) = club
        .send(get_request("/api/catalog", Some(&club.token)))
        .await;
    (snapshot, catalog)
}

async fn first_event_after_a_push() -> (StatusCode, String, String) {
    let club = Club::open().await;
    let uri = format!("/api/events?token={}", club.token);
    let response = club
        .app
        .clone()
        .oneshot(get_request(&uri, None))
        .await
        .unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let mut frames = response.into_body().into_data_stream();
    club.push(DEVICE_A, &one_sale(&club).envs).await;
    let frame = tokio::time::timeout(Duration::from_secs(5), frames.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    (
        status,
        content_type,
        String::from_utf8_lossy(&frame).into_owned(),
    )
}

#[tokio::test]
async fn a_new_batch_is_applied_and_numbered_in_order() {
    let (_club, first, _, _) = push_same_batch_twice().await;
    assert_eq!(
        statuses(&first),
        vec![OpStatus::Applied, OpStatus::Applied, OpStatus::Applied]
    );
    assert_eq!(seqs(&first), vec![Some(1), Some(2), Some(3)]);
    assert_eq!(first[2].bill_no, Some(1));
}

#[tokio::test]
async fn pushing_the_same_batch_twice_answers_duplicate_and_writes_nothing_new() {
    let (_club, first, second, counts) = push_same_batch_twice().await;
    assert_eq!(
        statuses(&second),
        vec![
            OpStatus::Duplicate,
            OpStatus::Duplicate,
            OpStatus::Duplicate
        ]
    );
    assert_eq!(seqs(&second), seqs(&first));
    assert_eq!(second[2].bill_no, Some(1));
    assert_eq!(counts, (3, 1));
}

#[tokio::test]
async fn interleaved_resent_and_reordered_batches_give_the_bills_of_one_pass() {
    let (once, mixed) = one_pass_and_mixed_pass_from_one_start().await;
    assert_eq!(mixed, once);
    assert_eq!(
        once.0.keys().cloned().collect::<Vec<_>>(),
        vec![Id::from("sess-a"), Id::from("sess-b"), Id::from("sess-c")]
    );
    assert_eq!((once.1, once.2), (9, 3));
}

#[tokio::test]
async fn pull_returns_only_the_ops_after_the_given_sequence() {
    let [after_one, first_only, after_last, _] = pulls_after_one_sale().await;
    assert_eq!(logged_seqs(&after_one), vec![2, 3]);
    assert_eq!(logged_seqs(&first_only), vec![1]);
    assert_eq!(logged_seqs(&after_last), Vec::<i64>::new());
    assert_eq!(
        (after_one.last_seq, after_one.reset, after_last.reset),
        (3, false, false)
    );
    assert_eq!(after_one.ops[1].bill_no, Some(1));
}

#[tokio::test]
async fn pull_after_a_sequence_the_server_never_gave_asks_for_a_reset() {
    let [_, _, _, after_unknown] = pulls_after_one_sale().await;
    assert!(after_unknown.reset);
    assert_eq!(logged_seqs(&after_unknown), Vec::<i64>::new());
}

async fn push_a_payment_with_an_empty_draft_on_a_running_table() -> (OpResult, i64, BillSet, i64) {
    let club = Club::open().await;
    let mut device = Device::new(DEVICE_A);
    device.sell(
        "sess-a",
        ids::TABLE_1,
        [club.at(0), club.at(5), club.at(61)],
    );
    let Op::PayBill(honest) = device.envs[2].op.clone() else {
        unreachable!("the third op of a sale is its payment");
    };
    let honest_total = honest.draft.total;
    let empty = Op::PayBill(PayBill {
        draft: BillDraft::default(),
        ..honest
    });
    let envs = [
        device.envs[0].clone(),
        device.envs[1].clone(),
        testkit::env(DEVICE_A, 3, ids::CASHIER, empty),
    ];
    let results = club.push(DEVICE_A, &envs).await;
    let billed = bill_set(&club.snapshot().await);
    let stored_bills = club.count_rows("bills").await;
    (results[2].clone(), honest_total, billed, stored_bills)
}

#[tokio::test]
async fn a_payment_with_an_empty_draft_on_a_running_table_bills_the_time_and_stays_flagged() {
    let (payment, honest_total, billed, stored_bills) =
        push_a_payment_with_an_empty_draft_on_a_running_table().await;
    assert_eq!(
        (payment.status, payment.reason.as_deref()),
        (OpStatus::Flagged, Some("double_payment"))
    );
    assert_eq!(billed, BTreeMap::from([(Id::from("sess-a"), honest_total)]));
    assert_eq!(stored_bills, 1);
}

#[tokio::test]
async fn an_op_without_permission_or_target_is_rejected_and_still_logged() {
    let (first, _, counts) = push_refused_ops().await;
    assert_eq!(
        statuses(&first),
        vec![
            OpStatus::Applied,
            OpStatus::Rejected,
            OpStatus::Rejected,
            OpStatus::Rejected
        ]
    );
    assert_eq!(
        reasons(&first),
        vec![
            None,
            Some(String::from("missing permission BANHANG.THANHTOAN_CK")),
            Some(String::from("unknown or inactive staff staff-404")),
            Some(String::from("unknown session")),
        ]
    );
    assert_eq!(counts, (4, 0));
}

#[tokio::test]
async fn sync_issues_list_the_rejected_ops_newest_first_with_reason_and_staff() {
    let (status, issues) = issues_after_refused_ops().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        issue_rows(&issues),
        vec![
            (
                4,
                OpStatus::Rejected,
                Some("unknown session"),
                Some("Thu ngân 1")
            ),
            (
                3,
                OpStatus::Rejected,
                Some("unknown or inactive staff staff-404"),
                None
            ),
        ]
    );
}

#[tokio::test]
async fn an_op_the_server_cannot_read_is_rejected_without_blocking_the_rest_of_the_batch() {
    let (results, op_rows) = push_with_an_unreadable_op_between_two_good_ones().await;
    assert_eq!(
        statuses(&results),
        vec![OpStatus::Applied, OpStatus::Rejected, OpStatus::Applied]
    );
    assert_eq!(seqs(&results), vec![Some(1), None, Some(2)]);
    assert_eq!(results[1].op_id, Id::from(UNREADABLE_OP_ID));
    assert_eq!(
        reason_heads(&results),
        vec![None, Some(bia_core::sync::reasons::UNREADABLE_OP), None]
    );
    assert_eq!(op_rows, 2);
}

#[tokio::test]
async fn sync_issues_need_the_log_permission() {
    assert_eq!(issues_status_for_a_cashier().await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_resent_rejected_op_answers_rejected_with_its_first_sequence_and_reason() {
    let (first, again, counts) = push_refused_ops().await;
    assert_eq!(
        statuses(&again),
        vec![
            OpStatus::Duplicate,
            OpStatus::Rejected,
            OpStatus::Rejected,
            OpStatus::Rejected
        ]
    );
    assert_eq!(seqs(&again), seqs(&first));
    assert_eq!(reasons(&again)[1..], reasons(&first)[1..]);
    assert_eq!(counts, (4, 0));
}

#[tokio::test]
async fn resending_ops_the_server_already_logged_publishes_no_event() {
    assert_eq!(
        event_error_after_resending_refused_ops().await,
        Some(TryRecvError::Empty)
    );
}

type FailedBatch = (
    StatusCode,
    serde_json::Value,
    Result<(i64, String), TryRecvError>,
    StatesAndOpRows,
);

async fn push_whose_second_op_cannot_be_stored() -> FailedBatch {
    let club = Club::open().await;
    let mut events = club.state.events.subscribe();
    let catalog = sample_catalog();
    let open = testkit::open_table(&catalog, "sess-a", ids::TABLE_1, club.at(0));
    let items = testkit::add_items(&catalog, "sess-a", &[(ids::WATER, 1)], club.at(5));
    let envs = [
        testkit::env(DEVICE_A, 1, ids::CASHIER, open),
        testkit::env(DEVICE_A, u64::MAX, ids::CASHIER, items),
    ];
    let (status, body) = club
        .send::<serde_json::Value>(club.push_request(DEVICE_A, &envs))
        .await;
    let event = events.try_recv().map(|event| (event.seq, event.kind));
    let ram = club.state.sales.lock().await.clone();
    let since = clock::now().minus_hours(HOT_WINDOW_HOURS);
    let loaded = club
        .state
        .db
        .call(move |conn| store::sales::load_hot(conn, since))
        .await
        .unwrap();
    (
        status,
        body,
        event,
        (ram, loaded, club.count_rows("ops").await),
    )
}

#[tokio::test]
async fn a_batch_that_stops_on_an_error_still_tells_listeners_about_the_ops_it_stored() {
    let (status, body, event, (ram, loaded, op_rows)) =
        push_whose_second_op_cannot_be_stored().await;
    assert_eq!(
        (status, body["code"].as_str(), event),
        (
            StatusCode::BAD_REQUEST,
            Some(error::codes::INVALID_OP),
            Ok((1, String::from("ops")))
        )
    );
    assert_eq!((loaded == ram, op_rows, ram.sessions.len()), (true, 1, 1));
}

#[tokio::test]
async fn a_push_dropped_mid_batch_still_writes_the_batch_and_keeps_ram_equal_to_the_database() {
    let (ram, loaded, op_rows) = ram_and_reloaded_state_after_a_push_dropped_mid_batch().await;
    assert_eq!(loaded, ram);
    assert_eq!(op_rows, 3);
    assert_eq!(ram.bills.len(), 1);
}

#[tokio::test]
async fn a_line_returned_on_two_devices_is_flagged_and_returns_only_what_was_left() {
    let (from_a, from_b, snapshot, op_rows) = push_one_line_returned_on_two_devices().await;
    assert_eq!(statuses(&from_a), vec![OpStatus::Applied; 3]);
    assert_eq!(statuses(&from_b), vec![OpStatus::Flagged]);
    assert_eq!(from_b[0].reason, Some(String::from("duplicate_return")));
    assert_eq!(returned_quantities(&snapshot), (2, vec![2, 0]));
    assert_eq!(op_rows, 4);
}

#[tokio::test]
async fn two_devices_transferring_one_session_offline_are_both_applied_and_a_busy_table_is_flagged()
{
    let (first, _) = results_of_offline_transfers_pushed_twice().await;
    assert_eq!(statuses(&first[0]), vec![OpStatus::Applied; 2]);
    assert_eq!(
        statuses(&first[1]),
        vec![OpStatus::Applied, OpStatus::Flagged]
    );
    assert_eq!(
        reasons(&first[1]),
        vec![None, Some(String::from("table_has_other_session"))]
    );
}

#[tokio::test]
async fn offline_transfers_of_one_session_leave_it_on_the_last_table_with_one_line_per_move() {
    let (club, table_id, segments) = session_a_after_offline_transfers().await;
    assert_eq!(table_id, Id::from(ids::TABLE_2));
    assert_eq!(
        segments,
        vec![
            (Id::from(ids::TABLE_1), Some(club.at(20))),
            (Id::from(ids::TEA_TABLE), Some(club.at(30))),
            (Id::from(ids::TABLE_2), None),
        ]
    );
}

#[tokio::test]
async fn resending_offline_transfers_changes_nothing_and_the_state_reloads_from_the_database() {
    let (_, resent_results) = results_of_offline_transfers_pushed_twice().await;
    assert_eq!(
        resent_results
            .iter()
            .flat_map(|results| statuses(results))
            .collect::<Vec<_>>(),
        vec![OpStatus::Duplicate; 4]
    );
    let [ram, resent, loaded] = ram_resent_and_reloaded_state_after_offline_transfers().await;
    assert_eq!(resent, ram);
    assert_eq!(loaded, ram);
}

#[tokio::test]
async fn a_pause_without_the_pause_permission_is_rejected() {
    let results = push_a_pause_by_a_cashier().await;
    assert_eq!(
        statuses(&results),
        vec![OpStatus::Applied, OpStatus::Rejected]
    );
    assert_eq!(
        results[1].reason.as_deref(),
        Some("missing permission BANHANG.TAMDUNG")
    );
}

#[tokio::test]
async fn a_role_missing_one_discount_permission_still_changes_the_others_but_not_that_one() {
    let results = push_discount_changes_by_a_cashier_without_the_manual_discount_permission().await;
    assert_eq!(
        statuses(&results),
        vec![
            OpStatus::Applied,
            OpStatus::Applied,
            OpStatus::Applied,
            OpStatus::Applied,
            OpStatus::Rejected,
            OpStatus::Applied,
            OpStatus::Rejected,
        ]
    );
    assert_eq!(
        reasons(&results)[4..]
            .iter()
            .map(|reason| reason.as_deref())
            .collect::<Vec<_>>(),
        vec![
            Some("missing permission BANHANG.GIAMGIA"),
            None,
            Some("missing permission BANHANG.GIAMGIA"),
        ]
    );
}

#[tokio::test]
async fn reopening_the_database_loads_the_state_the_server_held() {
    let (ram, loaded) = ram_and_reloaded_state().await;
    assert_eq!(loaded, ram);
    assert_eq!(loaded.bills.len(), 3);
}

#[tokio::test]
async fn bill_numbers_count_up_in_arrival_order() {
    assert_eq!(
        bill_numbers_of_three_sales().await,
        vec![Some(1), Some(2), Some(3)]
    );
}

#[tokio::test]
async fn a_push_needs_a_token_and_a_bounded_batch() {
    assert_eq!(
        statuses_without_token_and_with_a_huge_batch().await,
        (
            StatusCode::UNAUTHORIZED,
            String::from(error::codes::UNAUTHORIZED),
            StatusCode::BAD_REQUEST,
            String::from(error::codes::BATCH_TOO_LARGE)
        )
    );
}

#[tokio::test]
async fn the_snapshot_carries_the_last_sequence_the_catalog_and_the_hot_state() {
    let (snapshot, catalog) = snapshot_and_catalog_after_one_sale().await;
    assert_eq!(snapshot.seq, 3);
    assert_eq!(snapshot.state.sessions.len(), 1);
    assert_eq!(snapshot.state.bills.len(), 1);
    assert_eq!(snapshot.catalog, catalog);
}

#[tokio::test]
async fn the_event_stream_tells_listeners_about_new_ops() {
    let (status, content_type, frame) = first_event_after_a_push().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type, "text/event-stream");
    assert_eq!(
        frame,
        "data: {\"seq\":3,\"catalog_version\":0,\"kind\":\"ops\"}\n\n"
    );
}

fn held_booking_op(booking: &str, table: &str, start_at: UtcMs) -> Op {
    Op::BookingCreate(BookingCreate {
        booking_id: Id::from(booking),
        customer_name: String::from("Anh Nam"),
        phone: String::from("0912345678"),
        party_size: 4,
        table_type_id: Some(Id::from(ids::POOL_TYPE)),
        table_id: Some(Id::from(table)),
        start_at,
        end_at: start_at.plus_minutes(60),
        hold_until: start_at.plus_minutes(15),
        note: String::new(),
        held: true,
        at: start_at.minus_hours(1),
    })
}

type PushedTwice = (Vec<OpResult>, Vec<OpResult>, (i64, i64, i64), Snapshot);

async fn push_a_sale_and_a_booking_made_offline_twice() -> PushedTwice {
    let club = Club::open().await;
    let mut phone = Device::new(DEVICE_A);
    phone.sell(
        "sess-a",
        ids::TABLE_1,
        [club.at(0), club.at(5), club.at(61)],
    );
    phone.record(
        ids::DIRECTOR,
        held_booking_op("bk-1", ids::TABLE_2, club.at(240)),
    );
    let first = club.push(DEVICE_A, &phone.envs).await;
    let second = club.push(DEVICE_A, &phone.envs).await;
    let counts = (
        club.count_rows("ops").await,
        club.count_rows("bills").await,
        club.count_rows("bookings").await,
    );
    (first, second, counts, club.snapshot().await)
}

#[tokio::test]
async fn a_booking_made_offline_reaches_the_server_once_beside_the_sale_of_the_same_phone() {
    let (first, second, counts, snapshot) = push_a_sale_and_a_booking_made_offline_twice().await;
    assert_eq!(
        statuses(&first),
        vec![OpStatus::Applied; 4],
        "the sale and the booking both apply"
    );
    assert_eq!(statuses(&second), vec![OpStatus::Duplicate; 4]);
    assert_eq!(counts, (4, 1, 1));
    assert_eq!(snapshot.state.bills.len(), 1);
    assert_eq!(
        snapshot
            .state
            .bookings
            .values()
            .map(|booking| (booking.id.to_string(), booking.status))
            .collect::<Vec<_>>(),
        vec![(String::from("bk-1"), BookingStatus::Held)]
    );
}
