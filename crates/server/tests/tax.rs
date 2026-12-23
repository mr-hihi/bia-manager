mod common;

use std::io::{Cursor, Read};

use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use bia_core::clock::{LocalClock, PeriodKind};
use bia_core::ids::UtcMs;
use bia_core::sync::paths;
use bia_core::tax::profile::{Branch, TaxProfile};
use bia_core::tax::summary::TaxQuery;
use bia_server::clock;
use chrono::Datelike;
use common::{Shop, bill_path};
use serde_json::{Value, json};
use zip::ZipArchive;

const REASON: &str = "Nhập nhầm";
const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

fn paid_today_at(hour: u16) -> UtcMs {
    let clock = LocalClock::default();
    clock.from_local(clock.local_date(clock::now()), hour * 60)
}

fn summary_uri(kind: PeriodKind, year: i32, n: u32) -> String {
    format!(
        "{}{}",
        paths::TAX_SUMMARY,
        TaxQuery { kind, year, n }.to_query()
    )
}

fn export_uri(kind: PeriodKind, year: i32, n: u32) -> String {
    format!(
        "{}{}",
        paths::TAX_EXPORT,
        TaxQuery { kind, year, n }.to_query()
    )
}

fn read_workbook_xml(xlsx: &[u8]) -> String {
    let mut text = String::new();
    ZipArchive::new(Cursor::new(xlsx))
        .unwrap()
        .by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

async fn tax_audit_rows(shop: &Shop) -> i64 {
    shop.state
        .db
        .call(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM audit_log \
                 WHERE table_name = 'tax_profile' AND action = 'DATA_EDIT'",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap()
}

fn edited_profile() -> TaxProfile {
    TaxProfile {
        threshold: 2_000_000_000,
        branch: Branch::Over1B,
        pit_reduction_years: vec![2028, 2026, 2026],
        ..TaxProfile::default()
    }
}

async fn put_profile(shop: &Shop, profile: &TaxProfile) -> (StatusCode, Value) {
    shop.as_director(
        Method::PUT,
        paths::TAX_PROFILE,
        Some(serde_json::to_value(profile).unwrap()),
    )
    .await
}

#[tokio::test]
async fn a_cashier_without_the_tax_permissions_is_refused_the_profile_the_summary_and_the_export() {
    let shop = Shop::open().await;
    let mut statuses = Vec::new();
    for (method, path, body) in [
        (Method::GET, paths::TAX_PROFILE.to_owned(), None),
        (
            Method::PUT,
            paths::TAX_PROFILE.to_owned(),
            Some(serde_json::to_value(TaxProfile::default()).unwrap()),
        ),
        (Method::GET, summary_uri(PeriodKind::Year, 2026, 1), None),
        (Method::GET, export_uri(PeriodKind::Year, 2026, 1), None),
    ] {
        statuses.push(shop.as_cashier(method, &path, body).await.0);
    }
    assert_eq!(statuses, [StatusCode::FORBIDDEN; 4]);
}

#[tokio::test]
async fn the_edit_permission_lets_a_cashier_change_the_profile_and_the_view_permission_only_read_it()
 {
    let shop = Shop::open().await;
    shop.grant_cashier(&["CAIDAT.THUE"]).await;
    let (read_status, _) = shop.as_cashier(Method::GET, paths::TAX_PROFILE, None).await;
    let (write_status, _) = shop
        .as_cashier(
            Method::PUT,
            paths::TAX_PROFILE,
            Some(serde_json::to_value(edited_profile()).unwrap()),
        )
        .await;
    let (summary_status, _) = shop
        .as_cashier(Method::GET, &summary_uri(PeriodKind::Year, 2026, 1), None)
        .await;
    shop.grant_cashier(&["DOANHTHU.XEM"]).await;
    let (viewer_read, _) = shop.as_cashier(Method::GET, paths::TAX_PROFILE, None).await;
    let (viewer_write, _) = shop
        .as_cashier(
            Method::PUT,
            paths::TAX_PROFILE,
            Some(serde_json::to_value(TaxProfile::default()).unwrap()),
        )
        .await;
    assert_eq!(
        [
            read_status,
            write_status,
            summary_status,
            viewer_read,
            viewer_write
        ],
        [
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::FORBIDDEN,
            StatusCode::OK,
            StatusCode::FORBIDDEN,
        ]
    );
}

#[tokio::test]
async fn the_profile_reads_the_default_then_keeps_a_saved_one_sorted_and_logs_one_edit() {
    let shop = Shop::open().await;
    let first_read = shop.get(paths::TAX_PROFILE).await;
    let (status, saved) = put_profile(&shop, &edited_profile()).await;
    let second_read = shop.get(paths::TAX_PROFILE).await;
    assert_eq!(
        (
            first_read,
            status,
            saved["pit_reduction_years"].clone(),
            second_read["threshold"].as_i64(),
            second_read["branch"].as_str(),
            tax_audit_rows(&shop).await
        ),
        (
            serde_json::to_value(TaxProfile::default()).unwrap(),
            StatusCode::OK,
            json!([2026, 2028]),
            Some(2_000_000_000),
            Some("over_1b"),
            1,
        )
    );
}

#[tokio::test]
async fn saving_the_same_profile_again_writes_no_second_audit_row() {
    let shop = Shop::open().await;
    put_profile(&shop, &edited_profile()).await;
    let (status, _) = put_profile(&shop, &edited_profile()).await;
    assert_eq!((status, tax_audit_rows(&shop).await), (StatusCode::OK, 1));
}

#[tokio::test]
async fn a_profile_with_a_rate_over_one_hundred_percent_is_refused_and_not_saved() {
    let shop = Shop::open().await;
    let mut profile = TaxProfile::default();
    profile.rates[1].vat_bp = 10_001;
    let (status, error) = put_profile(&shop, &profile).await;
    assert_eq!(
        (
            status,
            error["message"].as_str(),
            shop.get(paths::TAX_PROFILE).await,
            tax_audit_rows(&shop).await
        ),
        (
            StatusCode::BAD_REQUEST,
            Some("Tỷ lệ GTGT của nhóm Dịch vụ — bi-a phải từ 0 đến 100 %"),
            serde_json::to_value(TaxProfile::default()).unwrap(),
            0,
        )
    );
}

#[tokio::test]
async fn only_a_month_a_quarter_a_half_or_a_year_in_range_is_summarised() {
    let shop = Shop::open().await;
    let mut statuses = Vec::new();
    for uri in [
        summary_uri(PeriodKind::Month, 2026, 12),
        summary_uri(PeriodKind::Quarter, 2026, 4),
        summary_uri(PeriodKind::Half, 2026, 2),
        summary_uri(PeriodKind::Year, 2026, 1),
        summary_uri(PeriodKind::Day, 2026, 1),
        summary_uri(PeriodKind::Week, 2026, 1),
        summary_uri(PeriodKind::Month, 2026, 13),
        summary_uri(PeriodKind::Quarter, 2026, 0),
        summary_uri(PeriodKind::Year, 1999, 1),
        format!("{}?kind=year", paths::TAX_SUMMARY),
    ] {
        statuses.push(shop.as_director(Method::GET, &uri, None).await.0);
    }
    assert_eq!(
        statuses,
        [
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
        ]
    );
}

#[tokio::test]
async fn the_summary_holds_the_paid_bill_on_its_calendar_day_and_counts_the_cancelled_one() {
    let shop = Shop::open().await;
    shop.sell("sess-paid", paid_today_at(12)).await;
    let cancelled = shop.sell("sess-gone", paid_today_at(15)).await;
    let (cancel_status, _) = shop
        .as_director(
            Method::POST,
            &bill_path(paths::BILL_CANCEL, &cancelled),
            Some(json!({ "reason": REASON })),
        )
        .await;
    let today = LocalClock::default().local_date(clock::now());
    let summary = shop
        .get(&summary_uri(PeriodKind::Month, today.year(), today.month()))
        .await;
    let by_group_sum: i64 = summary["by_group"]
        .as_array()
        .unwrap()
        .iter()
        .map(|amount| amount.as_i64().unwrap())
        .sum();
    assert_eq!(
        (
            cancel_status,
            summary["days"].as_array().map(Vec::len),
            summary["days"][0]["date"].as_str().map(str::to_owned),
            summary["total"].as_i64().unwrap() == by_group_sum && by_group_sum > 0,
            summary["cancelled_count"].as_i64(),
            summary["branch"].as_str(),
        ),
        (
            StatusCode::OK,
            Some(1),
            Some(today.to_string()),
            true,
            Some(1),
            Some("up_to_1b"),
        )
    );
}

async fn export_sheet_flags(shop: &Shop) -> (StatusCode, [bool; 5]) {
    let today = LocalClock::default().local_date(clock::now());
    let uri = export_uri(PeriodKind::Month, today.year(), today.month());
    let (status, _, bytes) = shop.download(&uri).await;
    let workbook = read_workbook_xml(&bytes);
    (
        status,
        [
            "S1a-HKD",
            "01-TKN-CNKD",
            "S2a-HKD",
            "01-CNKD",
            "Chi-tiet-bill",
        ]
        .map(|name| workbook.contains(&format!("name=\"{name}\""))),
    )
}

#[tokio::test]
async fn the_export_is_an_xlsx_file_named_after_the_period() {
    let shop = Shop::open().await;
    shop.sell("sess-paid", paid_today_at(12)).await;
    let today = LocalClock::default().local_date(clock::now());
    let uri = export_uri(PeriodKind::Month, today.year(), today.month());
    let (status, headers, bytes) = shop.download(&uri).await;
    assert_eq!(
        (
            status,
            headers[CONTENT_TYPE].to_str().unwrap().to_owned(),
            headers[CONTENT_DISPOSITION].to_str().unwrap().to_owned(),
            bytes[..2].to_vec(),
        ),
        (
            StatusCode::OK,
            XLSX_MIME.to_owned(),
            format!(
                "attachment; filename=\"thue-{}-thang-{:02}.xlsx\"",
                today.year(),
                today.month()
            ),
            b"PK".to_vec(),
        )
    );
}

#[tokio::test]
async fn a_period_up_to_the_threshold_exports_the_book_and_the_notice_form_of_that_branch() {
    let shop = Shop::open().await;
    shop.sell("sess-paid", paid_today_at(12)).await;
    assert_eq!(
        export_sheet_flags(&shop).await,
        (StatusCode::OK, [true, true, false, false, true])
    );
}

#[tokio::test]
async fn a_household_set_to_the_over_threshold_branch_exports_the_s2a_book_and_the_declaration() {
    let shop = Shop::open().await;
    shop.sell("sess-paid", paid_today_at(12)).await;
    put_profile(&shop, &edited_profile()).await;
    assert_eq!(
        export_sheet_flags(&shop).await,
        (StatusCode::OK, [false, false, true, true, true])
    );
}

#[tokio::test]
async fn the_export_refuses_a_period_that_is_not_a_month_a_quarter_a_half_or_a_year() {
    let shop = Shop::open().await;
    let mut statuses = Vec::new();
    for uri in [
        export_uri(PeriodKind::Day, 2026, 1),
        export_uri(PeriodKind::Month, 2026, 13),
    ] {
        statuses.push(shop.download(&uri).await.0);
    }
    assert_eq!(statuses, [StatusCode::BAD_REQUEST; 2]);
}
