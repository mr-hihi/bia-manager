mod common;

use axum::http::{Method, StatusCode};
use bia_core::ids::{Id, UtcMs};
use bia_core::money::format_vnd;
use bia_core::ops::PayMethod;
use bia_core::shift::MAX_COUNTED_CASH;
use bia_core::sync::paths;
use bia_server::clock;
use common::club::{CASHIER_ROLE, COUNTER_PC, Club, PASSWORD, text};
use common::{Shop, bill_path};
use serde_json::{Value, json};

const CASH_SESSION: &str = "sess-cash";
const TRANSFER_SESSION: &str = "sess-transfer";
const PHONE_IP: &str = "192.168.1.20";

struct Day {
    shop: Shop,
    transfer_bill: Id,
    cash: i64,
    transfer: i64,
}

fn hours_ago(hours: u32) -> UtcMs {
    clock::now().minus_hours(hours)
}

async fn close(shop: &Shop, counted_cash: i64, note: &str) -> (StatusCode, Value) {
    shop.end_day(counted_cash, note).await
}

async fn day_with_a_cash_and_a_transfer_sale() -> Day {
    let shop = Shop::open().await;
    shop.sell(CASH_SESSION, hours_ago(3)).await;
    let transfer_bill = shop
        .sell_by(TRANSFER_SESSION, hours_ago(2), PayMethod::Transfer)
        .await;
    let rows = shop.get(paths::BILLS).await["page"]["rows"].clone();
    let total_of = |method: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|row| row["method"] == method)
            .and_then(|row| row["total"].as_i64())
            .unwrap()
    };
    Day {
        cash: total_of("cash"),
        transfer: total_of("transfer"),
        transfer_bill,
        shop,
    }
}

async fn shift_close_audit_rows(shop: &Shop) -> Vec<(Option<String>, String, String)> {
    shop.state
        .db
        .call(|conn| {
            let mut statement = conn.prepare(
                "SELECT actor_id, source, description FROM audit_log \
                 WHERE action = 'SHIFT_CLOSE' ORDER BY id",
            )?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn the_preview_adds_the_cash_and_the_transfer_of_the_paid_bills() {
    let day = day_with_a_cash_and_a_transfer_sale().await;
    let preview = day.shop.get(paths::SHIFT_PREVIEW).await;
    assert_eq!(
        (
            preview["cash"].as_i64(),
            preview["transfer"].as_i64(),
            preview["bill_count"].as_i64()
        ),
        (Some(day.cash), Some(day.transfer), Some(2))
    );
}

#[tokio::test]
async fn a_cancelled_bill_leaves_the_shift_totals() {
    let day = day_with_a_cash_and_a_transfer_sale().await;
    let (status, _) = day
        .shop
        .as_director(
            Method::POST,
            &bill_path(paths::BILL_CANCEL, &day.transfer_bill),
            Some(json!({ "reason": "Nhập nhầm" })),
        )
        .await;
    let preview = day.shop.get(paths::SHIFT_PREVIEW).await;
    assert_eq!(
        (
            status,
            preview["cash"].as_i64(),
            preview["transfer"].as_i64(),
            preview["bill_count"].as_i64()
        ),
        (StatusCode::OK, Some(day.cash), Some(0), Some(1))
    );
}

#[tokio::test]
async fn closing_a_shift_records_what_is_missing_and_starts_the_next_shift_empty() {
    let day = day_with_a_cash_and_a_transfer_sale().await;
    let (status, shift) = close(&day.shop, day.cash - 10_000, "  Giao ca\nđổi 1tr5  ").await;
    let preview = day.shop.get(paths::SHIFT_PREVIEW).await;
    let listed = day.shop.get(paths::SHIFTS).await;
    assert_eq!(
        (
            status,
            shift["staff_name"].as_str(),
            shift["computed_cash"].as_i64(),
            shift["computed_transfer"].as_i64(),
            shift["lost"].as_i64(),
            shift["excess"].as_i64(),
            shift["note"].as_str(),
            preview["bill_count"].as_i64(),
            listed.as_array().map(Vec::len),
            listed[0]["id"] == shift["id"],
        ),
        (
            StatusCode::OK,
            Some("Chủ quán"),
            Some(day.cash),
            Some(day.transfer),
            Some(10_000),
            Some(0),
            Some("Giao ca\nđổi 1tr5"),
            Some(0),
            Some(1),
            true
        )
    );
}

#[tokio::test]
async fn cash_over_the_machine_is_excess_and_a_sale_after_the_close_joins_the_next_shift() {
    let day = day_with_a_cash_and_a_transfer_sale().await;
    let (_, first) = close(&day.shop, day.cash + 20_000, "").await;
    let just_after_the_close = UtcMs(first["closed_at"].as_i64().unwrap() + 1);
    day.shop.sell("sess-late", just_after_the_close).await;
    let preview = day.shop.get(paths::SHIFT_PREVIEW).await;
    assert_eq!(
        (
            first["excess"].as_i64(),
            first["lost"].as_i64(),
            preview["bill_count"].as_i64(),
            preview["late_bill_count"].as_i64(),
            preview["from_at"] == first["closed_at"],
        ),
        (Some(20_000), Some(0), Some(1), Some(0), true)
    );
}

#[tokio::test]
async fn a_bill_synced_after_a_close_but_paid_before_it_joins_the_open_shift_marked_late() {
    let day = day_with_a_cash_and_a_transfer_sale().await;
    let (_, first) = close(&day.shop, day.cash, "").await;
    day.shop.sell("sess-late", hours_ago(1)).await;
    let preview = day.shop.get(paths::SHIFT_PREVIEW).await;
    let late_total = day.shop.get(paths::BILLS).await["page"]["rows"][0]["total"]
        .as_i64()
        .unwrap();
    let (_, second) = close(&day.shop, late_total, "").await;
    let listed = day.shop.get(paths::SHIFTS).await;
    assert_eq!(
        (
            preview["bill_count"].as_i64(),
            preview["late_bill_count"].as_i64(),
            preview["cash"].as_i64(),
            preview["from_at"] == first["closed_at"],
            second["computed_cash"].as_i64(),
            second["late_bill_count"].as_i64(),
            listed[0]["late_bill_count"].as_i64(),
            listed[1]["late_bill_count"].as_i64(),
        ),
        (
            Some(1),
            Some(1),
            Some(late_total),
            true,
            Some(late_total),
            Some(1),
            Some(1),
            Some(0)
        )
    );
}

#[tokio::test]
async fn a_late_bill_is_counted_by_one_shift_only() {
    let day = day_with_a_cash_and_a_transfer_sale().await;
    close(&day.shop, day.cash, "").await;
    day.shop.sell("sess-late", hours_ago(1)).await;
    close(&day.shop, 0, "").await;
    let after_both = day.shop.get(paths::SHIFT_PREVIEW).await;
    assert_eq!(
        (
            after_both["bill_count"].as_i64(),
            after_both["late_bill_count"].as_i64()
        ),
        (Some(0), Some(0))
    );
}

#[tokio::test]
async fn closing_a_shift_leaves_an_audit_row_with_the_staff_the_address_and_the_money() {
    let day = day_with_a_cash_and_a_transfer_sale().await;
    close(&day.shop, day.cash - 10_000, "").await;
    assert_eq!(
        shift_close_audit_rows(&day.shop).await,
        vec![(
            Some(String::from("staff-director")),
            String::from(PHONE_IP),
            format!(
                "Kết thúc ngày: tiền mặt đếm {}, phải có {} · Thiếu 10.000đ; \
                 chuyển khoản theo máy {}; để lại két 0",
                format_vnd(day.cash - 10_000),
                format_vnd(day.cash),
                format_vnd(day.transfer)
            )
        )]
    );
}

#[tokio::test]
async fn a_close_needs_a_counted_amount_in_range_and_a_short_note() {
    let shop = Shop::open().await;
    let (negative, negative_body) = close(&shop, -1, "").await;
    let (too_much, _) = close(&shop, MAX_COUNTED_CASH + 1, "").await;
    let (long_note, _) = close(&shop, 0, &"x".repeat(301)).await;
    assert_eq!(
        (
            negative,
            negative_body["code"].as_str(),
            too_much,
            long_note
        ),
        (
            StatusCode::BAD_REQUEST,
            Some("invalid_input"),
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST
        )
    );
    assert_eq!(shift_close_audit_rows(&shop).await, Vec::new());
}

#[tokio::test]
async fn a_count_of_the_transfers_sent_by_an_older_phone_is_ignored() {
    let club = Club::open().await;
    let binh = club.hire("binh", "Bình", CASHIER_ROLE).await;
    let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
    let (handed_over, reply) = club
        .send(
            Method::POST,
            paths::SHIFT_HANDOVER,
            &an.token,
            Some(json!({
                "receiver_id": binh.id,
                "receiver_password": PASSWORD,
                "device_id": COUNTER_PC,
                "counted_cash": 0,
                "counted_transfer": 70_000,
                "note": "",
            })),
        )
        .await;
    let (ended, _) = club
        .send(
            Method::POST,
            paths::SHIFT_END_DAY,
            &text(&reply["login"]["token"]),
            Some(json!({
                "counted_cash": 0,
                "counted_transfer": 70_000,
                "left_cash": 0,
                "note": "",
            })),
        )
        .await;
    let listed = club.get(paths::SHIFTS).await;
    assert_eq!([handed_over, ended], [StatusCode::OK; 2]);
    assert_eq!(
        [0, 1].map(|index| (
            &listed[index]["counted_transfer"],
            listed[index]["transfer_excess"].as_i64()
        )),
        [(&Value::Null, Some(0)); 2]
    );
}

#[tokio::test]
async fn a_cashier_cannot_preview_close_or_list_shifts() {
    let shop = Shop::open().await;
    let (preview, _) = shop
        .as_cashier(Method::GET, paths::SHIFT_PREVIEW, None)
        .await;
    let (closed, _) = shop
        .as_cashier(
            Method::POST,
            paths::SHIFT_END_DAY,
            Some(json!({
                "counted_cash": 0,
                "left_cash": 0,
                "note": "",
            })),
        )
        .await;
    let (listed, _) = shop.as_cashier(Method::GET, paths::SHIFTS, None).await;
    assert_eq!([preview, closed, listed], [StatusCode::FORBIDDEN; 3]);
}

#[tokio::test]
async fn the_list_leaves_out_shifts_closed_outside_its_bounds() {
    let shop = Shop::open().await;
    close(&shop, 0, "").await;
    let after_now = clock::now().plus_minutes(60).0;
    let before_now = clock::now().minus_hours(1).0;
    let later = shop
        .get(&format!("{}?from={after_now}", paths::SHIFTS))
        .await;
    let earlier = shop
        .get(&format!("{}?to={before_now}", paths::SHIFTS))
        .await;
    assert_eq!(
        [
            later.as_array().map(Vec::len),
            earlier.as_array().map(Vec::len)
        ],
        [Some(0), Some(0)]
    );
}
