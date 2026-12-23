mod common;

use axum::http::{Method, StatusCode};
use bia_core::booking::{Booking, BookingQuery, BookingSettings, BookingStatus};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{BookingArrive, BookingCancel, BookingCreate, Op};
use bia_core::state::{HOT_WINDOW_HOURS, SalesState};
use bia_core::sync::paths;
use bia_core::testkit::ids;
use bia_server::clock;
use bia_server::store::sales;
use common::Shop;
use serde_json::{Value, json};

const PHONE_A: &str = "dev-a";
const PHONE_B: &str = "dev-b";
const XULY: &str = "BANHANG.DATBAN.XULY";
const XEM: &str = "BANHANG.DATBAN.XEM";
const CAIDAT: &str = "BANHANG.DATBAN.CAIDAT";

fn create_op(booking: &str, table: &str, start_at: UtcMs) -> Op {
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

fn cancel_op(booking: &str, at: UtcMs) -> Op {
    Op::BookingCancel(BookingCancel {
        booking_id: Id::from(booking),
        reason: String::from("Khách báo bận"),
        at,
    })
}

fn arrive_op(booking: &str, at: UtcMs) -> Op {
    Op::BookingArrive(BookingArrive {
        booking_id: Id::from(booking),
        session_id: None,
        at,
    })
}

fn result_fields(pushed: &Value) -> Vec<(String, Option<String>)> {
    pushed["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|result| {
            (
                result["status"].as_str().unwrap().to_owned(),
                result["reason"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

fn evening() -> UtcMs {
    clock::now().plus_minutes(24 * 60)
}

async fn bookings_row_status(shop: &Shop, booking: &'static str) -> String {
    shop.state
        .db
        .call(move |conn| {
            Ok(conn.query_row(
                "SELECT status FROM bookings WHERE id = ?1",
                [booking],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap()
}

async fn list(shop: &Shop, query: &BookingQuery) -> Vec<String> {
    let body = shop
        .get(&format!("{}{}", paths::BOOKINGS, query.to_query()))
        .await;
    serde_json::from_value::<Vec<Booking>>(body)
        .unwrap()
        .iter()
        .map(|booking| booking.id.to_string())
        .collect()
}

async fn settings_audit_rows(shop: &Shop) -> i64 {
    shop.state
        .db
        .call(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM audit_log \
                 WHERE table_name = 'booking_settings' AND action = 'DATA_EDIT'",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn a_booking_op_of_staff_without_the_booking_permission_is_refused() {
    let shop = Shop::open().await;
    let refused = shop
        .push(
            PHONE_A,
            vec![(ids::CASHIER, create_op("bk-1", ids::TABLE_1, evening()))],
        )
        .await;
    shop.grant_cashier(&[XULY]).await;
    let allowed = shop
        .push(
            PHONE_A,
            vec![(ids::CASHIER, create_op("bk-2", ids::TABLE_1, evening()))],
        )
        .await;
    assert_eq!(
        (result_fields(&refused), result_fields(&allowed)),
        (
            vec![(
                String::from("rejected"),
                Some(String::from("missing permission BANHANG.DATBAN.XULY"))
            )],
            vec![(String::from("applied"), None)]
        )
    );
}

#[tokio::test]
async fn two_phones_holding_one_table_at_overlapping_times_both_land_and_the_later_is_flagged() {
    let shop = Shop::open().await;
    let start_at = evening();
    let first = shop
        .push(
            PHONE_A,
            vec![(ids::DIRECTOR, create_op("bk-a", ids::TABLE_1, start_at))],
        )
        .await;
    let second = shop
        .push(
            PHONE_B,
            vec![(
                ids::DIRECTOR,
                create_op("bk-b", ids::TABLE_1, start_at.plus_minutes(30)),
            )],
        )
        .await;
    let state = shop.sales_state().await;
    assert_eq!(
        (
            result_fields(&first),
            result_fields(&second),
            state.bookings[&Id::from("bk-b")]
                .flags
                .iter()
                .map(|note| note.flag)
                .collect::<Vec<_>>(),
            bookings_row_status(&shop, "bk-a").await,
            bookings_row_status(&shop, "bk-b").await,
        ),
        (
            vec![(String::from("applied"), None)],
            vec![(
                String::from("flagged"),
                Some(String::from("booking_conflict"))
            )],
            vec![bia_core::state::Flag::BookingConflict],
            String::from("held"),
            String::from("held"),
        )
    );
}

#[tokio::test]
async fn a_guest_arriving_on_one_phone_after_another_cancelled_ends_arrived_and_flagged() {
    let shop = Shop::open().await;
    let start_at = evening();
    shop.push(
        PHONE_A,
        vec![
            (ids::DIRECTOR, create_op("bk-a", ids::TABLE_1, start_at)),
            (
                ids::DIRECTOR,
                cancel_op("bk-a", start_at.minus_hours(1).plus_minutes(5)),
            ),
        ],
    )
    .await;
    let arrived = shop
        .push(PHONE_B, vec![(ids::DIRECTOR, arrive_op("bk-a", start_at))])
        .await;
    assert_eq!(
        (
            result_fields(&arrived),
            bookings_row_status(&shop, "bk-a").await
        ),
        (
            vec![(
                String::from("flagged"),
                Some(String::from("booking_conflict"))
            )],
            String::from("arrived")
        )
    );
}

#[tokio::test]
async fn an_op_on_a_final_booking_the_server_already_dropped_from_memory_still_reaches_it() {
    let shop = Shop::open().await;
    let long_ago = clock::now().minus_hours(HOT_WINDOW_HOURS + 24);
    shop.push(
        PHONE_A,
        vec![
            (ids::DIRECTOR, create_op("bk-old", ids::TABLE_1, long_ago)),
            (ids::DIRECTOR, cancel_op("bk-old", long_ago)),
        ],
    )
    .await;
    let dropped_from_memory = !shop
        .sales_state()
        .await
        .bookings
        .contains_key(&Id::from("bk-old"));
    let arrived = shop
        .push(
            PHONE_B,
            vec![(ids::DIRECTOR, arrive_op("bk-old", clock::now()))],
        )
        .await;
    assert_eq!(
        (
            dropped_from_memory,
            result_fields(&arrived),
            bookings_row_status(&shop, "bk-old").await
        ),
        (
            true,
            vec![(
                String::from("flagged"),
                Some(String::from("booking_conflict"))
            )],
            String::from("arrived")
        )
    );
}

#[tokio::test]
async fn the_state_loaded_after_a_restart_holds_the_bookings_the_server_held() {
    let shop = Shop::open().await;
    let start_at = evening();
    shop.push(
        PHONE_A,
        vec![
            (ids::DIRECTOR, create_op("bk-a", ids::TABLE_1, start_at)),
            (ids::DIRECTOR, create_op("bk-b", ids::TABLE_2, start_at)),
            (ids::DIRECTOR, cancel_op("bk-b", start_at)),
        ],
    )
    .await;
    let ram: SalesState = shop.state.sales.lock().await.clone();
    let since = clock::now().minus_hours(HOT_WINDOW_HOURS);
    let loaded = shop
        .state
        .db
        .call(move |conn| sales::load_hot(conn, since))
        .await
        .unwrap();
    assert_eq!(loaded.bookings, ram.bookings);
    assert_eq!(loaded.bookings.len(), 2);
}

#[tokio::test]
async fn a_booking_across_the_day_start_is_listed_on_the_day_before_and_the_day_it_ends_in() {
    let shop = Shop::open().await;
    let day_start = clock::now().plus_minutes(24 * 60);
    let next_day_start = day_start.plus_minutes(24 * 60);
    let across = day_start.minus_hours(1).plus_minutes(30);
    shop.push(
        PHONE_A,
        vec![
            (ids::DIRECTOR, create_op("bk-across", ids::TABLE_1, across)),
            (
                ids::DIRECTOR,
                create_op("bk-inside", ids::TABLE_2, day_start.plus_minutes(120)),
            ),
        ],
    )
    .await;
    let on_day = |from: UtcMs, to: UtcMs| BookingQuery {
        from: Some(from),
        to: Some(to),
        ..BookingQuery::default()
    };
    assert_eq!(
        (
            list(&shop, &on_day(day_start.minus_hours(24), day_start)).await,
            list(&shop, &on_day(day_start, next_day_start)).await,
            list(
                &shop,
                &on_day(next_day_start, next_day_start.plus_minutes(24 * 60))
            )
            .await,
        ),
        (
            vec![String::from("bk-across")],
            vec![String::from("bk-inside"), String::from("bk-across")],
            Vec::new(),
        )
    );
}

#[tokio::test]
async fn the_booking_list_needs_the_view_permission_and_filters_by_start_and_status() {
    let shop = Shop::open().await;
    let start_at = evening();
    shop.push(
        PHONE_A,
        vec![
            (ids::DIRECTOR, create_op("bk-early", ids::TABLE_1, start_at)),
            (
                ids::DIRECTOR,
                create_op("bk-late", ids::TABLE_2, start_at.plus_minutes(120)),
            ),
            (ids::DIRECTOR, cancel_op("bk-late", start_at)),
        ],
    )
    .await;
    let (denied, _) = shop.as_cashier(Method::GET, paths::BOOKINGS, None).await;
    shop.grant_cashier(&[XEM]).await;
    let (allowed, _) = shop.as_cashier(Method::GET, paths::BOOKINGS, None).await;
    assert_eq!(
        (
            denied,
            allowed,
            list(&shop, &BookingQuery::default()).await,
            list(
                &shop,
                &BookingQuery {
                    from: Some(start_at.plus_minutes(60)),
                    ..BookingQuery::default()
                }
            )
            .await,
            list(
                &shop,
                &BookingQuery {
                    status: Some(BookingStatus::Held),
                    ..BookingQuery::default()
                }
            )
            .await,
        ),
        (
            StatusCode::FORBIDDEN,
            StatusCode::OK,
            vec![String::from("bk-late"), String::from("bk-early")],
            vec![String::from("bk-late")],
            vec![String::from("bk-early")],
        )
    );
}

#[tokio::test]
async fn the_settings_read_as_seeded_and_only_the_settings_permission_saves_them() {
    let shop = Shop::open().await;
    let seeded: BookingSettings =
        serde_json::from_value(shop.get(paths::BOOKING_SETTINGS).await).unwrap();
    shop.grant_cashier(&[XEM]).await;
    let (viewer_read, _) = shop
        .as_cashier(Method::GET, paths::BOOKING_SETTINGS, None)
        .await;
    let (viewer_write, _) = shop
        .as_cashier(
            Method::PUT,
            paths::BOOKING_SETTINGS,
            Some(serde_json::to_value(&seeded).unwrap()),
        )
        .await;
    shop.grant_cashier(&[CAIDAT]).await;
    let (editor_write, _) = shop
        .as_cashier(
            Method::PUT,
            paths::BOOKING_SETTINGS,
            Some(serde_json::to_value(&seeded).unwrap()),
        )
        .await;
    assert_eq!(
        (seeded.hold_minutes, viewer_read, viewer_write, editor_write),
        (15, StatusCode::OK, StatusCode::FORBIDDEN, StatusCode::OK)
    );
}

#[tokio::test]
async fn saved_settings_are_kept_and_logged_once_and_an_unchanged_save_logs_nothing() {
    let shop = Shop::open().await;
    let edited = BookingSettings {
        enabled: true,
        hold_minutes: 25,
        warn_minutes: 45,
        ..BookingSettings::default()
    };
    let body = serde_json::to_value(&edited).unwrap();
    let (first, _) = shop
        .as_director(Method::PUT, paths::BOOKING_SETTINGS, Some(body.clone()))
        .await;
    let (second, _) = shop
        .as_director(Method::PUT, paths::BOOKING_SETTINGS, Some(body.clone()))
        .await;
    assert_eq!(
        (
            first,
            second,
            shop.get(paths::BOOKING_SETTINGS).await,
            settings_audit_rows(&shop).await
        ),
        (StatusCode::OK, StatusCode::OK, body, 1)
    );
}

#[tokio::test]
async fn settings_out_of_range_are_refused_and_not_saved() {
    let shop = Shop::open().await;
    let before = shop.get(paths::BOOKING_SETTINGS).await;
    let mut invalid = before.clone();
    invalid["auto_max_percent"] = json!(101);
    let (status, error) = shop
        .as_director(Method::PUT, paths::BOOKING_SETTINGS, Some(invalid))
        .await;
    assert_eq!(
        (
            status,
            error["message"].as_str(),
            shop.get(paths::BOOKING_SETTINGS).await,
            settings_audit_rows(&shop).await
        ),
        (
            StatusCode::BAD_REQUEST,
            Some("Tỷ lệ bàn được tự duyệt phải từ 0 đến 100 %"),
            before,
            0
        )
    );
}
