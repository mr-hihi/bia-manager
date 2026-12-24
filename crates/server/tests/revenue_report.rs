//! Scripted tests of `docs/test-cases/5-revenue-report.md`: one module per feature, one test per
//! test case, joined by the test case ID.

mod common;

use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use bia_core::bill::{DiscountValue, ManualDiscount};
use bia_core::catalog::Catalog;
use bia_core::clock::{Period, PeriodKind};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, SetDiscounts};
use bia_core::report::{DayRow, RevenueReport};
use bia_core::state::SalesState;
use bia_core::sync::{fill_path_id, paths};
use bia_core::testkit;
use bia_server::clock;
use bia_server::inventory::ensure_opening_on_start;
use chrono::NaiveDate;
use common::club::{
    CASHIER_ROLE, Club, Download, MANAGER_ROLE, Member, XLSX_MIME, day_before_today, local_time_on,
    text,
};
use serde_json::{Value, json};

const REVENUE: &str = "/api/reports/revenue";
const EXPORT: &str = "/api/reports/revenue/export";
const WRONG_PERIOD: &str = "Kỳ báo cáo phải là tuần, tháng hoặc quý";
const FIRST_DAY_ROW: usize = 3;

fn period_uri(path: &str, kind: &str, offset: i32) -> String {
    format!("{path}?kind={kind}&offset={offset}")
}

struct Sale<'a> {
    session: &'a str,
    drinks: i32,
    played_hours: u32,
    discount: Option<ManualDiscount>,
    paid_at: UtcMs,
}

impl<'a> Sale<'a> {
    /// A bill of drinks alone: the table is turned on at the moment it is paid.
    fn of_drinks(session: &'a str, drinks: i32, paid_at: UtcMs) -> Sale<'a> {
        Sale {
            session,
            drinks,
            played_hours: 0,
            discount: None,
            paid_at,
        }
    }
}

struct Report {
    club: Club,
    manager: Member,
    an: Member,
    catalog: Catalog,
    table_1: Id,
    drink: Id,
}

impl Report {
    async fn open() -> Report {
        let club = Club::open().await;
        ensure_opening_on_start(&club.state).await.unwrap();
        let manager = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let catalog = club.state.catalog.read().await.clone();
        let table_1 = catalog
            .tables
            .iter()
            .find(|table| table.name == "Bàn 1")
            .map(|table| table.id.clone())
            .unwrap();
        let drink = catalog
            .products
            .iter()
            .find(|product| product.name == "Nước tăng lực")
            .map(|product| product.id.clone())
            .unwrap();
        Report {
            club,
            manager,
            an,
            catalog,
            table_1,
            drink,
        }
    }

    async fn sell(&self, sale: Sale<'_>) {
        let opened_at = sale.paid_at.minus_hours(sale.played_hours);
        let open = testkit::open_table(
            &self.catalog,
            sale.session,
            self.table_1.as_str(),
            opened_at,
        );
        let items = [(self.drink.as_str(), sale.drinks)];
        let order = testkit::add_items(&self.catalog, sale.session, &items, opened_at);
        let discounts = sale.discount.map(|manual| {
            Op::SetDiscounts(SetDiscounts {
                session_id: Id::from(sale.session),
                customer_id: None,
                promotion_id: None,
                manual: Some(manual),
                at: sale.paid_at,
            })
        });
        self.club
            .push([open, order].into_iter().chain(discounts).collect())
            .await;
        let snapshot = self.club.get(paths::SNAPSHOT).await;
        let state: SalesState = serde_json::from_value(snapshot["state"].clone()).unwrap();
        let payment = testkit::pay_cash(&state, &self.catalog, sale.session, sale.paid_at);
        self.club.push(vec![payment]).await;
    }

    async fn buy_ten_drinks(&self, price: i64) -> Id {
        let (status, doc) = self
            .club
            .send(
                Method::POST,
                paths::INVENTORY_PURCHASES,
                &self.manager.token,
                Some(json!({
                    "warehouse": 0,
                    "lines": [{ "product_id": self.drink, "qty": 10, "price": price }],
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "the purchase answered {doc}");
        Id::from(text(&doc["id"]))
    }

    async fn week(&self, offset: i32) -> RevenueReport {
        let uri = period_uri(REVENUE, "week", offset);
        let (status, body) = self
            .club
            .send(Method::GET, &uri, &self.manager.token, None)
            .await;
        assert_eq!(status, StatusCode::OK, "the report answered {body}");
        serde_json::from_value(body).unwrap()
    }

    /// The row of a day of this week or of the week before.
    async fn row_of(&self, day: NaiveDate) -> DayRow {
        let mut rows = self.week(-1).await.by_day;
        rows.extend(self.week(0).await.by_day);
        rows.into_iter().find(|row| row.day == day).unwrap()
    }

    async fn download(&self, kind: &str) -> Download {
        let uri = period_uri(EXPORT, kind, 0);
        self.club.download(&uri, &self.manager.token).await
    }

    fn today(&self) -> NaiveDate {
        self.catalog.clock().business_day(clock::now())
    }
}

fn header_of<'a>(file: &'a Download, name: &str) -> &'a str {
    file.headers[name].to_str().unwrap()
}

/// The number in a cell of a sheet, such as `I10`.
fn number_in<'a>(sheet: &'a str, cell: &str) -> &'a str {
    sheet
        .split_once(&format!("<c r=\"{cell}\""))
        .and_then(|(_, rest)| rest.split_once("<v>"))
        .and_then(|(_, rest)| rest.split_once("</v>"))
        .map(|(number, _)| number)
        .unwrap()
}

mod figure_cards {
    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_rev_06_the_cards_of_the_period() {}
}

mod daily_table {
    use super::*;

    #[tokio::test]
    async fn tc_rev_01_the_figures_of_one_day() {
        let report = Report::open().await;
        let yesterday = day_before_today(1);
        report
            .sell(Sale {
                session: "sess-a",
                drinks: 2,
                played_hours: 1,
                discount: Some(ManualDiscount {
                    game: Some(DiscountValue::Amount(7_000)),
                    product: Some(DiscountValue::Amount(10_000)),
                    reason: String::from("Khách quen"),
                }),
                paid_at: local_time_on(yesterday, 15, 0),
            })
            .await;
        let row = report.row_of(yesterday).await;
        assert_eq!(
            (row, row.net_received()),
            (
                DayRow {
                    day: yesterday,
                    game: 57_000,
                    product: 80_000,
                    discount_game: 7_000,
                    discount_product: 10_000,
                    received: 120_000,
                    purchases: 0,
                },
                120_000
            )
        );
        let day_before = day_before_today(2);
        assert_eq!(
            report.row_of(day_before).await,
            DayRow {
                day: day_before,
                ..DayRow::default()
            }
        );
        let week = report.week(0).await;
        let days: Vec<NaiveDate> = week.by_day.iter().map(|row| row.day).collect();
        assert_eq!(days, week.from.iter_days().take(7).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn tc_rev_02_purchases_of_the_day() {
        let report = Report::open().await;
        report
            .sell(Sale::of_drinks("sess-a", 2, clock::now()))
            .await;
        report.buy_ten_drinks(5_000).await;
        let deleted = report.buy_ten_drinks(9_000).await;
        let before = report.row_of(report.today()).await;
        let (status, _) = report
            .club
            .as_director(
                Method::DELETE,
                &fill_path_id(paths::INVENTORY_PURCHASE, &deleted),
                None,
            )
            .await;
        let after = report.row_of(report.today()).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            [before, after].map(|row| (row.purchases, row.net_received())),
            [(140_000, -60_000), (50_000, 30_000)]
        );
    }

    #[tokio::test]
    async fn tc_rev_03_a_bill_paid_before_08_00() {
        let report = Report::open().await;
        let yesterday = day_before_today(1);
        let at = |hour, minute| local_time_on(yesterday, hour, minute);
        report
            .sell(Sale::of_drinks("sess-early", 1, at(7, 59)))
            .await;
        report.sell(Sale::of_drinks("sess-late", 2, at(8, 0))).await;
        assert_eq!(
            [
                report.row_of(day_before_today(2)).await.product,
                report.row_of(yesterday).await.product,
            ],
            [40_000, 80_000]
        );
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_rev_07_the_daily_table_and_its_export_button() {}
}

mod revenue_excel_export {
    use super::*;

    #[tokio::test]
    async fn tc_rev_04_download_the_period() {
        let report = Report::open().await;
        report
            .sell(Sale::of_drinks("sess-a", 2, clock::now()))
            .await;
        report.buy_ten_drinks(5_000).await;
        for (name, kind) in [
            ("week", PeriodKind::Week),
            ("month", PeriodKind::Month),
            ("quarter", PeriodKind::Quarter),
        ] {
            let file = report.download(name).await;
            let (from, to) = Period::containing(kind, report.today()).bounds();
            assert_eq!(
                (
                    file.status,
                    header_of(&file, CONTENT_TYPE.as_str()),
                    header_of(&file, CONTENT_DISPOSITION.as_str()),
                ),
                (
                    StatusCode::OK,
                    XLSX_MIME,
                    format!("attachment; filename=\"doanh-thu-{from}_{to}.xlsx\"").as_str()
                )
            );
        }

        let file = report.download("week").await;
        let strings = file.read_part("xl/sharedStrings.xml");
        let (monday, sunday) = Period::containing(PeriodKind::Week, report.today()).bounds();
        let next_monday = sunday.succ_opt().unwrap();
        let shown = |day: NaiveDate| day.format("%d/%m/%Y").to_string();
        let title = format!(
            "Báo Cáo Doanh Thu Từ 08:00:00 {} đến 07:59:00 {}",
            shown(monday),
            shown(next_monday)
        );
        let first_minute = format!("{} 8:00:00 SA", shown(monday));
        let last_minute = format!("{} 7:59:00 SA", shown(next_monday));
        for expected in [
            title.as_str(),
            "STT",
            "Ngày Bắt Đầu",
            "Ngày Kết Thúc",
            "Tiền Giờ",
            "Tiền Đồ",
            "Giảm Giá Game",
            "Giảm Giá Đồ",
            "Mua Đồ",
            "Thực Thu",
            first_minute.as_str(),
            last_minute.as_str(),
            "Tổng cộng",
        ] {
            assert!(strings.contains(expected), "the file misses {expected}");
        }

        let sheet = file.read_part("xl/worksheets/sheet1.xml");
        let day_index = monday
            .iter_days()
            .position(|day| day == report.today())
            .unwrap();
        let today_row = FIRST_DAY_ROW + day_index;
        assert_eq!(
            ["A", "D", "E", "F", "G", "H", "I"].map(|column| number_in(
                &sheet,
                &format!("{column}{today_row}")
            )
            .to_owned()),
            [
                (day_index + 1).to_string().as_str(),
                "0",
                "80000",
                "0",
                "0",
                "50000",
                "30000"
            ]
        );
        assert_eq!(
            ["A9", "I10"].map(|cell| number_in(&sheet, cell)),
            ["7", "30000"]
        );
    }

    #[tokio::test]
    async fn tc_rev_05_requests_that_are_refused() {
        let report = Report::open().await;
        for path in [REVENUE, EXPORT] {
            let refused = report
                .club
                .send(
                    Method::GET,
                    &period_uri(path, "week", 0),
                    &report.an.token,
                    None,
                )
                .await;
            assert_eq!(
                (refused.0, &refused.1["code"]),
                (StatusCode::FORBIDDEN, &Value::from("forbidden"))
            );
            for kind in ["day", "year"] {
                let (status, body) = report
                    .club
                    .send(
                        Method::GET,
                        &period_uri(path, kind, 0),
                        &report.manager.token,
                        None,
                    )
                    .await;
                assert_eq!(
                    (status, body["code"].as_str(), body["message"].as_str()),
                    (
                        StatusCode::BAD_REQUEST,
                        Some("invalid_input"),
                        Some(WRONG_PERIOD)
                    )
                );
            }
        }
    }
}
