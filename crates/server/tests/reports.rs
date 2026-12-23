mod common;

use axum::http::{Method, StatusCode};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, ReturnItem};
use bia_core::report::{KpiFilter, ReturnFilter, RevenueQuery};
use bia_core::sync::paths;
use bia_core::testkit::{self, ids, sample_catalog};
use bia_server::clock;
use chrono::NaiveDate;
use common::Shop;
use serde_json::Value;

const PAID_SESSION: &str = "sess-paid";
const RUNNING_SESSION: &str = "sess-running";
const RETURN_SESSION: &str = "sess-return";
const SALE_DEVICE: &str = "dev-a";

fn revenue_uri(kind: &str, offset: i32) -> String {
    format!("{}?kind={kind}&offset={offset}", paths::REPORT_REVENUE)
}

fn business_day_of(at: UtcMs) -> NaiveDate {
    sample_catalog().clock().business_day(at)
}

fn kpi_filter_on(day: NaiveDate) -> KpiFilter {
    KpiFilter {
        from: day,
        to: day,
        staff: None,
        category: None,
        print_area: None,
        product: None,
    }
}

fn returns_filter_on(day: NaiveDate) -> ReturnFilter {
    ReturnFilter {
        from: day,
        to: day,
        staff: None,
        category: None,
        print_area: None,
    }
}

fn kpi_uri(filter: &KpiFilter) -> String {
    format!("{}{}", paths::REPORT_KPI, filter.to_query())
}

fn returns_uri(filter: &ReturnFilter) -> String {
    format!("{}{}", paths::REPORT_RETURNS, filter.to_query())
}

async fn use_sample_names(shop: &Shop) {
    *shop.state.catalog.write().await = sample_catalog();
}

async fn kpi_after_one_paid_bill() -> Value {
    let shop = Shop::open().await;
    let paid_at = clock::now();
    shop.sell(PAID_SESSION, paid_at).await;
    use_sample_names(&shop).await;
    let filter = kpi_filter_on(business_day_of(paid_at));
    shop.get(&kpi_uri(&filter)).await
}

async fn returns_after_a_return_before_payment() -> Value {
    let shop = Shop::open().await;
    let opened_at = clock::now().minus_hours(1);
    shop.open_and_add_items(RETURN_SESSION, opened_at).await;
    let returned_at = clock::now();
    let give_back = Op::ReturnItem(ReturnItem {
        session_id: Id::from(RETURN_SESSION),
        line_id: testkit::line_id(RETURN_SESSION, ids::WATER, opened_at.plus_minutes(5)),
        return_id: Id::from("return-1"),
        qty: 1,
        at: returned_at,
    });
    shop.push(SALE_DEVICE, vec![(ids::CASHIER, give_back)])
        .await;
    shop.pay(RETURN_SESSION, returned_at).await;
    use_sample_names(&shop).await;
    let filter = returns_filter_on(business_day_of(returned_at));
    shop.get(&returns_uri(&filter)).await
}

async fn statuses_for_ranges_and_filters() -> Vec<StatusCode> {
    let shop = Shop::open().await;
    let day = business_day_of(clock::now());
    let narrowed_kpi = KpiFilter {
        staff: Some(Id::from(ids::CASHIER)),
        category: Some(Id::from(ids::DRINKS)),
        print_area: Some(String::from("Quầy bar")),
        product: Some(Id::from(ids::WATER)),
        ..kpi_filter_on(day)
    };
    let narrowed_returns = ReturnFilter {
        staff: Some(Id::from(ids::CASHIER)),
        category: Some(Id::from(ids::DRINKS)),
        print_area: Some(String::from("Quầy bar")),
        ..returns_filter_on(day)
    };
    let next_day = day.succ_opt().unwrap();
    let backwards_kpi = KpiFilter {
        from: next_day,
        ..kpi_filter_on(day)
    };
    let backwards_returns = ReturnFilter {
        from: next_day,
        ..returns_filter_on(day)
    };
    let mut statuses = Vec::new();
    for uri in [
        kpi_uri(&narrowed_kpi),
        returns_uri(&narrowed_returns),
        kpi_uri(&backwards_kpi),
        returns_uri(&backwards_returns),
        format!("{}?to={day}", paths::REPORT_KPI),
        format!("{}?from={day}", paths::REPORT_RETURNS),
    ] {
        statuses.push(shop.as_director(Method::GET, &uri, None).await.0);
    }
    statuses
}

async fn dashboard_with_one_paid_bill_and_one_running_table() -> Value {
    let shop = Shop::open().await;
    shop.sell(PAID_SESSION, clock::now()).await;
    shop.open_and_add_items(RUNNING_SESSION, clock::now().minus_hours(1))
        .await;
    shop.get(paths::REPORT_DASHBOARD).await
}

async fn revenue_after_one_paid_bill(kind: &str, offset: i32) -> Value {
    let shop = Shop::open().await;
    shop.sell(PAID_SESSION, clock::now()).await;
    shop.get(&revenue_uri(kind, offset)).await
}

async fn revenue_statuses_for_kinds_and_offsets() -> Vec<StatusCode> {
    let shop = Shop::open().await;
    let mut statuses = Vec::new();
    for (kind, offset) in [
        ("week", 0),
        ("month", -1),
        ("quarter", 1),
        ("day", 0),
        ("half", 0),
        ("year", 0),
        ("week", 1_001),
    ] {
        statuses.push(
            shop.as_director(Method::GET, &revenue_uri(kind, offset), None)
                .await
                .0,
        );
    }
    statuses
}

async fn report_statuses_as_a_cashier() -> Vec<StatusCode> {
    let shop = Shop::open().await;
    let mut statuses = Vec::new();
    let day = business_day_of(clock::now());
    for uri in [
        paths::REPORT_DASHBOARD.to_owned(),
        revenue_uri("week", 0),
        kpi_uri(&kpi_filter_on(day)),
        returns_uri(&returns_filter_on(day)),
    ] {
        statuses.push(shop.as_cashier(Method::GET, &uri, None).await.0);
    }
    statuses
}

#[tokio::test]
async fn a_cashier_without_the_revenue_permission_is_refused_every_report() {
    assert_eq!(
        report_statuses_as_a_cashier().await,
        vec![StatusCode::FORBIDDEN; 4]
    );
}

#[tokio::test]
async fn the_kpi_report_lists_the_items_of_the_paid_bill_with_their_totals() {
    let report = kpi_after_one_paid_bill().await;
    assert_eq!(
        (
            report["rows"].as_array().map(Vec::len),
            report["rows"][0]["product"].as_str(),
            report["rows"][0]["ordered_by"].as_str(),
            report["rows"][0]["cashier"].as_str(),
            report["total_qty"].as_i64(),
            report["total_amount"].as_i64(),
        ),
        (
            Some(1),
            Some("Nước suối"),
            Some("Thu ngân 1"),
            Some("Chủ quán"),
            Some(2),
            Some(20_000)
        )
    );
}

#[tokio::test]
async fn the_returns_report_counts_the_return_applied_before_payment() {
    let report = returns_after_a_return_before_payment().await;
    assert_eq!(
        (
            report["count"].as_i64(),
            report["total_qty"].as_i64(),
            report["rows"][0]["product"].as_str(),
            report["rows"][0]["staff"].as_str(),
        ),
        (Some(1), Some(1), Some("Nước suối"), Some("Thu ngân 1"))
    );
}

#[tokio::test]
async fn the_kpi_and_returns_reports_need_an_ordered_range_and_accept_every_filter() {
    assert_eq!(
        statuses_for_ranges_and_filters().await,
        [
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
        ]
    );
}

#[tokio::test]
async fn the_dashboard_counts_the_paid_bill_and_expects_what_the_running_table_owes() {
    let dashboard = dashboard_with_one_paid_bill_and_one_running_table().await;
    let received = dashboard["today"]["received"].as_i64().unwrap();
    assert_eq!(
        (
            dashboard["today"]["bill_count"].as_i64(),
            dashboard["playing"].as_i64(),
            dashboard["expected"].as_i64().unwrap() > received,
            dashboard["recent"].as_array().map(Vec::len),
            dashboard["last7"].as_array().map(Vec::len),
        ),
        (Some(1), Some(1), true, Some(1), Some(7))
    );
}

#[tokio::test]
async fn the_week_report_has_seven_days_and_the_bill_paid_today() {
    let report = revenue_after_one_paid_bill("week", 0).await;
    assert_eq!(
        (
            report["by_day"].as_array().map(Vec::len),
            report["totals"]["bill_count"].as_i64(),
            report["previous"]["bill_count"].as_i64(),
        ),
        (Some(7), Some(1), Some(0))
    );
}

#[tokio::test]
async fn the_previous_quarter_does_not_hold_the_bill_paid_today() {
    let report = revenue_after_one_paid_bill("quarter", -1).await;
    assert_eq!(report["totals"]["bill_count"].as_i64(), Some(0));
}

#[tokio::test]
async fn only_a_week_a_month_or_a_quarter_within_reach_is_reported() {
    assert_eq!(
        revenue_statuses_for_kinds_and_offsets().await,
        [
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
        ]
    );
}

#[test]
fn the_web_query_writes_the_address_the_server_reads() {
    let query = RevenueQuery {
        kind: bia_core::clock::PeriodKind::Month,
        offset: -3,
    };
    assert_eq!(
        format!("{}{}", paths::REPORT_REVENUE, query.to_query()),
        revenue_uri("month", -3)
    );
}
