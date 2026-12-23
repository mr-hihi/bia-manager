mod common;

use axum::http::{Method, StatusCode};
use bia_core::ids::{Id, UtcMs};
use bia_core::state::SessionStatus;
use bia_core::sync::paths;
use bia_core::testkit::ids;
use bia_server::clock;
use bia_server::error::codes;
use common::{Shop, bill_path};
use serde_json::{Value, json};

const SESSION_A: &str = "sess-a";
const SESSION_B: &str = "sess-b";
const REASON: &str = "Nhập nhầm";

fn hours_ago(hours: u32) -> UtcMs {
    clock::now().minus_hours(hours)
}

async fn change(shop: &Shop, template: &str, bill_id: &Id, reason: &str) -> (StatusCode, Value) {
    shop.as_director(
        Method::POST,
        &bill_path(template, bill_id),
        Some(json!({ "reason": reason })),
    )
    .await
}

async fn cancel(shop: &Shop, bill_id: &Id, reason: &str) -> (StatusCode, Value) {
    change(shop, paths::BILL_CANCEL, bill_id, reason).await
}

async fn reopen(shop: &Shop, bill_id: &Id, reason: &str) -> (StatusCode, Value) {
    change(shop, paths::BILL_REOPEN, bill_id, reason).await
}

async fn two_bills_with_the_first_cancelled() -> (Value, i64) {
    let shop = Shop::open().await;
    let first = shop.sell(SESSION_A, hours_ago(3)).await;
    shop.sell(SESSION_B, hours_ago(2)).await;
    let (status, _) = cancel(&shop, &first, REASON).await;
    assert_eq!(status, StatusCode::OK);
    let list = shop.get(paths::BILLS).await;
    let second_total = list["page"]["rows"][0]["total"].as_i64().unwrap();
    (list, second_total)
}

#[tokio::test]
async fn a_cancelled_bill_stays_in_the_list_with_its_reason_but_leaves_the_totals() {
    let (list, second_total) = two_bills_with_the_first_cancelled().await;
    let rows = list["page"]["rows"].as_array().unwrap();
    assert_eq!(
        (
            rows.len(),
            rows[0]["cancellation"].is_null(),
            rows[1]["cancellation"]["reason"].as_str(),
            rows[1]["cancellation"]["by_name"].as_str(),
            list["totals"]["count"].as_i64(),
            list["totals"]["total"].as_i64(),
        ),
        (
            2,
            true,
            Some(REASON),
            Some("Chủ quán"),
            Some(1),
            Some(second_total)
        )
    );
}

#[tokio::test]
async fn cancelling_a_cancelled_bill_answers_conflict() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(2)).await;
    cancel(&shop, &bill, REASON).await;
    let (cancel_again, cancel_body) = cancel(&shop, &bill, REASON).await;
    let (reopen_again, _) = reopen(&shop, &bill, REASON).await;
    assert_eq!(
        (cancel_again, cancel_body["code"].as_str(), reopen_again),
        (
            StatusCode::CONFLICT,
            Some(codes::BILL_CANCELLED),
            StatusCode::CONFLICT
        )
    );
}

#[tokio::test]
async fn a_cancelled_bill_shows_in_the_snapshot_and_the_session_stays_paid() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(2)).await;
    let (status, detail) = cancel(&shop, &bill, "  Nhập nhầm  ").await;
    let state = shop.sales_state().await;
    assert_eq!(
        (
            status,
            detail["row"]["cancellation"]["reason"].as_str(),
            state.sessions[&Id::from(SESSION_A)].status,
            serde_json::to_value(&state.bills[&bill].status).unwrap()["cancelled"]["by"].clone(),
        ),
        (
            StatusCode::OK,
            Some(REASON),
            SessionStatus::Paid,
            json!("staff-director")
        )
    );
}

#[tokio::test]
async fn paying_a_reopened_table_again_gives_a_new_bill_with_a_new_number() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(3)).await;
    let (status, _) = reopen(&shop, &bill, "Khách đổi món").await;
    let reopened = shop.sales_state().await.sessions[&Id::from(SESSION_A)].status;
    shop.pay(SESSION_A, hours_ago(2)).await;
    let list = shop.get(paths::BILLS).await;
    let rows = list["page"]["rows"].as_array().unwrap();
    let state = shop.sales_state().await;
    assert_eq!(
        (
            status,
            reopened,
            rows.iter()
                .map(|row| (row["bill_no"].as_i64(), row["cancellation"].is_null()))
                .collect::<Vec<_>>(),
            state.sessions[&Id::from(SESSION_A)].status,
            list["totals"]["count"].as_i64(),
        ),
        (
            StatusCode::OK,
            SessionStatus::AwaitingPayment,
            vec![(Some(2), true), (Some(1), false)],
            SessionStatus::Paid,
            Some(1)
        )
    );
}

#[tokio::test]
async fn a_phone_pulls_the_cancellation_as_an_op_of_the_server() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(2)).await;
    let before = shop.get("/api/sync/pull?after=0").await["last_seq"]
        .as_i64()
        .unwrap();
    cancel(&shop, &bill, REASON).await;
    let pulled = shop.get(&format!("/api/sync/pull?after={before}")).await;
    let logged = &pulled["ops"][0];
    assert_eq!(
        (
            pulled["ops"].as_array().unwrap().len(),
            logged["env"]["op"]["kind"].as_str(),
            logged["env"]["device_id"].as_str(),
            logged["env"]["actor_id"].as_str(),
            logged["status"].as_str(),
        ),
        (
            1,
            Some("bill_cancelled"),
            Some("server"),
            Some("staff-director"),
            Some("applied")
        )
    );
}

#[tokio::test]
async fn a_session_the_server_no_longer_holds_in_memory_is_loaded_before_the_change() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(2)).await;
    {
        let mut sales = shop.state.sales.lock().await;
        sales.sessions.clear();
        sales.bills.clear();
    }
    let (status, _) = reopen(&shop, &bill, REASON).await;
    let state = shop.sales_state().await;
    assert_eq!(
        (status, state.sessions[&Id::from(SESSION_A)].status),
        (StatusCode::OK, SessionStatus::AwaitingPayment)
    );
}

#[tokio::test]
async fn a_cashier_without_the_revenue_permissions_cannot_list_or_change_bills() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(2)).await;
    let (listed, _) = shop.as_cashier(Method::GET, paths::BILLS, None).await;
    let (cancelled, _) = shop
        .as_cashier(
            Method::POST,
            &bill_path(paths::BILL_CANCEL, &bill),
            Some(json!({ "reason": REASON })),
        )
        .await;
    let (reopened, _) = shop
        .as_cashier(
            Method::POST,
            &bill_path(paths::BILL_REOPEN, &bill),
            Some(json!({ "reason": REASON })),
        )
        .await;
    assert_eq!([listed, cancelled, reopened], [StatusCode::FORBIDDEN; 3]);
    assert_eq!(
        shop.get(paths::BILLS).await["totals"]["count"].as_i64(),
        Some(1)
    );
}

#[tokio::test]
async fn a_change_needs_a_short_reason_and_a_bill_that_exists() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(2)).await;
    let too_long = "x".repeat(201);
    let (blank, blank_body) = cancel(&shop, &bill, "   ").await;
    let (long, _) = cancel(&shop, &bill, &too_long).await;
    let (unknown, _) = cancel(&shop, &Id::from("bill-404"), REASON).await;
    assert_eq!(
        (blank, blank_body["code"].as_str(), long, unknown),
        (
            StatusCode::BAD_REQUEST,
            Some(codes::INVALID_INPUT),
            StatusCode::BAD_REQUEST,
            StatusCode::NOT_FOUND
        )
    );
    assert_eq!(
        shop.get(paths::BILLS).await["totals"]["count"].as_i64(),
        Some(1)
    );
}

#[tokio::test]
async fn a_bill_detail_carries_its_row_and_the_stored_bill() {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION_A, hours_ago(2)).await;
    let detail = shop.get(&bill_path(paths::BILL, &bill)).await;
    let (missing, _) = shop
        .as_director(
            Method::GET,
            &bill_path(paths::BILL, &Id::from("bill-404")),
            None,
        )
        .await;
    assert_eq!(
        (
            detail["row"]["bill_no"].as_i64(),
            detail["row"]["table_name"].as_str(),
            detail["bill"]["id"].as_str(),
            detail["bill"]["draft"]["item_lines"][0]["name"].as_str(),
            missing,
        ),
        (
            Some(1),
            Some(ids::TABLE_1),
            Some(bill.as_str()),
            Some("Nước suối"),
            StatusCode::NOT_FOUND
        )
    );
}

#[tokio::test]
async fn the_list_narrows_by_the_filters_in_its_query() {
    let shop = Shop::open().await;
    shop.sell(SESSION_A, hours_ago(5)).await;
    shop.sell(SESSION_B, hours_ago(2)).await;
    let from = hours_ago(3).0;
    let in_range = shop.get(&format!("{}?from={from}", paths::BILLS)).await;
    let by_number = shop.get(&format!("{}?no=1", paths::BILLS)).await;
    let wrong_table = shop.get(&format!("{}?table=table-2", paths::BILLS)).await;
    let counts = [in_range, by_number, wrong_table].map(|list| list["page"]["total"].as_i64());
    assert_eq!(counts, [Some(1), Some(1), Some(0)]);
}
