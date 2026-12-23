mod common;

use axum::http::{Method, StatusCode};
use bia_core::audit::{AuditFilter, actions};
use bia_core::ids::{Id, UtcMs};
use bia_core::sync::paths;
use bia_core::testkit::ids;
use bia_server::clock;
use common::{Shop, bill_path};
use serde_json::{Value, json};

const SESSION: &str = "sess-a";
const REASON: &str = "Nhập nhầm";
const PHONE_IP: &str = "192.168.1.20";

fn hours_ago(hours: u32) -> UtcMs {
    clock::now().minus_hours(hours)
}

async fn sale_then_cancel() -> Shop {
    let shop = Shop::open().await;
    let bill = shop.sell(SESSION, hours_ago(2)).await;
    cancel(&shop, &bill).await;
    shop
}

async fn cancel(shop: &Shop, bill: &Id) {
    let (status, _) = shop
        .as_director(
            Method::POST,
            &bill_path(paths::BILL_CANCEL, bill),
            Some(json!({ "reason": REASON })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

async fn read_log(shop: &Shop, filter: AuditFilter) -> Value {
    shop.get(&format!("{}{}", paths::AUDIT, filter.to_query()))
        .await
}

async fn find_actions(shop: &Shop, filter: AuditFilter) -> Vec<String> {
    texts_of(&read_log(shop, filter).await, "action")
}

fn texts_of(log: &Value, field: &str) -> Vec<String> {
    log["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row[field].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn a_sale_and_its_cancellation_read_back_newest_first() {
    let shop = sale_then_cancel().await;
    let log = read_log(&shop, AuditFilter::default()).await;
    assert_eq!(
        (
            log["total"].as_i64(),
            log["page"].as_i64(),
            texts_of(&log, "action")
        ),
        (
            Some(5),
            Some(1),
            [
                actions::BILL_DELETE,
                actions::PRINT_SKIP,
                actions::BILL_PAY,
                actions::ITEM_ADD,
                actions::TABLE_START
            ]
            .map(str::to_owned)
            .to_vec()
        )
    );
}

#[tokio::test]
async fn the_cancellation_row_names_the_director_the_bill_the_reason_and_the_computer() {
    let shop = sale_then_cancel().await;
    let log = read_log(&shop, AuditFilter::default()).await;
    let row = &log["rows"][0];
    assert_eq!(
        (
            row["staff_name"].as_str(),
            row["role_name"].as_str(),
            row["description"].as_str(),
            row["source"].as_str()
        ),
        (
            Some("Chủ quán"),
            Some("Giám đốc"),
            Some("Hóa đơn #1 · Lý do: Nhập nhầm"),
            Some("Máy tính")
        )
    );
}

#[tokio::test]
async fn a_row_a_phone_pushed_shows_the_device_that_pushed_it() {
    let shop = sale_then_cancel().await;
    let log = read_log(&shop, AuditFilter::default()).await;
    assert_eq!(
        texts_of(&log, "source"),
        ["Máy tính", "dev-a", "dev-a", "dev-a", "dev-a"]
    );
}

#[tokio::test]
async fn closing_a_shift_shows_in_the_log_with_the_address_of_the_caller() {
    let shop = Shop::open().await;
    let (status, _) = shop.end_day(0, "").await;
    let log = read_log(&shop, AuditFilter::default()).await;
    assert_eq!(
        (status, texts_of(&log, "action"), texts_of(&log, "source")),
        (
            StatusCode::OK,
            vec![String::from(actions::SHIFT_CLOSE)],
            vec![String::from(PHONE_IP)]
        )
    );
}

#[tokio::test]
async fn the_filters_travel_in_the_query_string() {
    let shop = sale_then_cancel().await;
    assert_eq!(
        (
            find_actions(
                &shop,
                AuditFilter {
                    action: Some(String::from(actions::BILL_PAY)),
                    ..AuditFilter::default()
                }
            )
            .await,
            find_actions(
                &shop,
                AuditFilter {
                    staff: Some(Id::from(ids::CASHIER)),
                    ..AuditFilter::default()
                }
            )
            .await,
            find_actions(
                &shop,
                AuditFilter {
                    q: Some(String::from("NHAP nham")),
                    ..AuditFilter::default()
                }
            )
            .await,
            find_actions(
                &shop,
                AuditFilter {
                    from: Some(hours_ago(1)),
                    ..AuditFilter::default()
                }
            )
            .await,
            find_actions(
                &shop,
                AuditFilter {
                    page: 2,
                    ..AuditFilter::default()
                }
            )
            .await,
        ),
        (
            vec![String::from(actions::BILL_PAY)],
            vec![
                String::from(actions::ITEM_ADD),
                String::from(actions::TABLE_START)
            ],
            vec![String::from(actions::BILL_DELETE)],
            vec![
                String::from(actions::BILL_DELETE),
                String::from(actions::PRINT_SKIP)
            ],
            Vec::new(),
        )
    );
}

#[tokio::test]
async fn the_keyword_finds_a_row_by_the_label_the_page_shows_for_its_action() {
    let shop = sale_then_cancel().await;
    let by_keyword = |keyword: &str| {
        find_actions(
            &shop,
            AuditFilter {
                q: Some(keyword.to_owned()),
                ..AuditFilter::default()
            },
        )
    };
    assert_eq!(
        (
            by_keyword("Hủy hóa đơn").await,
            by_keyword("mo ban").await,
            by_keyword("khong tu in").await
        ),
        (
            vec![String::from(actions::BILL_DELETE)],
            vec![String::from(actions::TABLE_START)],
            vec![String::from(actions::PRINT_SKIP)]
        )
    );
}

#[tokio::test]
async fn only_a_person_who_may_read_the_log_can_open_it() {
    let shop = Shop::open().await;
    let (cashier, _) = shop.as_cashier(Method::GET, paths::AUDIT, None).await;
    let (director, _) = shop.as_director(Method::GET, paths::AUDIT, None).await;
    assert_eq!((cashier, director), (StatusCode::FORBIDDEN, StatusCode::OK));
}
