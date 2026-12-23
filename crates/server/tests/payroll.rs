//! Scripted tests of `docs/test-cases/2-payroll.md`: one module per feature, one test per test
//! case, joined by the test case ID.

mod common;

use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use bia_core::clock::LocalClock;
use bia_server::clock;
use chrono::{Datelike, Duration, NaiveDate};
use common::club::{
    CASHIER_ROLE, Club, MANAGER_ROLE, Member, STAFF_PHONE, XLSX_MIME, local_time_on,
};
use serde_json::{Value, json};

const PAYROLL: &str = "/api/payroll";
const RATES: &str = "/api/payroll/rates";
const ADJUSTMENTS: &str = "/api/payroll/adjustments";
const CLOSE: &str = "/api/payroll/close";
const REOPEN: &str = "/api/payroll/reopen";
const EXPORT: &str = "/api/payroll/export";

fn this_month() -> NaiveDate {
    LocalClock::default()
        .local_date(clock::now())
        .with_day(1)
        .unwrap()
}

fn last_month() -> NaiveDate {
    (this_month() - Duration::days(1)).with_day(1).unwrap()
}

fn month_before_last() -> NaiveDate {
    (last_month() - Duration::days(1)).with_day(1).unwrap()
}

fn day_of_last_month(day: u32) -> NaiveDate {
    last_month().with_day(day).unwrap()
}

fn month_key(month: NaiveDate) -> String {
    month.format("%Y-%m").to_string()
}

fn month_uri(path: &str, month: NaiveDate) -> String {
    format!("{path}?month={}", month_key(month))
}

struct Payroll {
    club: Club,
    manager: Member,
    an: Member,
    binh: Member,
}

impl Payroll {
    async fn open() -> Payroll {
        let club = Club::open().await;
        let manager = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let an = club.hire("an", "An", CASHIER_ROLE).await;
        let binh = club.hire("binh", "Bình", CASHIER_ROLE).await;
        Payroll {
            club,
            manager,
            an,
            binh,
        }
    }

    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.club
            .send(method, path, &self.manager.token, body)
            .await
    }

    async fn try_rate(
        &self,
        staff_id: &str,
        per_hour: i64,
        from: NaiveDate,
    ) -> (StatusCode, Value) {
        self.send(
            Method::POST,
            RATES,
            Some(json!({
                "staff_id": staff_id,
                "per_hour": per_hour,
                "from_day": from.to_string(),
            })),
        )
        .await
    }

    async fn set_rate(&self, member: &Member, per_hour: i64, from: NaiveDate) {
        let (status, body) = self.try_rate(&member.id, per_hour, from).await;
        assert_eq!(status, StatusCode::OK, "the rate answered {body}");
    }

    async fn rates_of(&self, member: &Member) -> Vec<(Option<i64>, String)> {
        let (_, rates) = self.send(Method::GET, RATES, None).await;
        rates
            .as_array()
            .unwrap()
            .iter()
            .filter(|rate| rate["staff_id"] == member.id.as_str())
            .map(|rate| {
                (
                    rate["per_hour"].as_i64(),
                    rate["from_day"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    async fn try_adjust(&self, member: &Member, amount: i64, note: &str) -> (StatusCode, Value) {
        self.send(
            Method::PUT,
            ADJUSTMENTS,
            Some(json!({
                "staff_id": member.id,
                "month": month_key(last_month()),
                "amount": amount,
                "note": note,
            })),
        )
        .await
    }

    async fn close(&self, month: NaiveDate) -> (StatusCode, Value) {
        self.send(
            Method::POST,
            CLOSE,
            Some(json!({ "month": month_key(month) })),
        )
        .await
    }

    async fn month(&self, month: NaiveDate) -> Value {
        let (status, body) = self
            .send(Method::GET, &month_uri(PAYROLL, month), None)
            .await;
        assert_eq!(status, StatusCode::OK, "the payroll answered {body}");
        body
    }

    async fn line(&self, month: NaiveDate, member: &Member) -> Value {
        self.month(month).await["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["staff_id"] == member.id.as_str())
            .cloned()
            .unwrap_or(Value::Null)
    }

    async fn work_last_month(&self, member: &Member, day: u32, minutes: u32) -> String {
        self.club
            .record_work(member, local_time_on(day_of_last_month(day), 8, 0), minutes)
            .await
    }

    async fn forget_to_clock_out_last_month(&self, member: &Member, day: u32) {
        self.club.sign_in(member, STAFF_PHONE).await;
        self.club
            .set_open_clock_in(member, local_time_on(day_of_last_month(day), 8, 0))
            .await;
    }
}

fn minutes_and_pay(line: &Value) -> (Option<i64>, Option<i64>) {
    (line["minutes"].as_i64(), line["pay"].as_i64())
}

mod hourly_rate {
    use super::*;

    #[tokio::test]
    async fn tc_pay_01_set_an_hourly_rate() {
        let payroll = Payroll::open().await;
        payroll.set_rate(&payroll.an, 25_000, last_month()).await;
        payroll.set_rate(&payroll.an, 26_000, last_month()).await;
        assert_eq!(
            payroll.rates_of(&payroll.an).await,
            [(Some(26_000), last_month().to_string())]
        );
        assert_eq!(payroll.club.count_audits("PAY_RATE_CHANGE").await, 2);
    }

    #[tokio::test]
    async fn tc_pay_02_a_raise_in_the_middle_of_the_month() {
        let payroll = Payroll::open().await;
        payroll.work_last_month(&payroll.an, 10, 480).await;
        payroll.work_last_month(&payroll.an, 20, 480).await;
        payroll.set_rate(&payroll.an, 25_000, last_month()).await;
        payroll
            .set_rate(&payroll.an, 30_000, day_of_last_month(20))
            .await;
        assert_eq!(
            minutes_and_pay(&payroll.line(last_month(), &payroll.an).await),
            (Some(960), Some(440_000))
        );
    }

    #[tokio::test]
    async fn tc_pay_03_rates_that_are_refused() {
        let payroll = Payroll::open().await;
        let mut refusals = Vec::new();
        for (staff_id, per_hour) in [
            (payroll.an.id.as_str(), 0),
            (payroll.an.id.as_str(), 10_000_001),
            ("nobody", 25_000),
        ] {
            let (status, body) = payroll.try_rate(staff_id, per_hour, last_month()).await;
            refusals.push((status, body["code"].as_str().map(str::to_owned)));
        }
        assert_eq!(
            refusals,
            [
                (StatusCode::BAD_REQUEST, Some(String::from("invalid_input"))),
                (StatusCode::BAD_REQUEST, Some(String::from("invalid_input"))),
                (StatusCode::NOT_FOUND, Some(String::from("not_found"))),
            ]
        );
        assert_eq!(payroll.rates_of(&payroll.an).await, []);
    }
}

mod monthly_pay {
    use super::*;

    #[tokio::test]
    async fn tc_pay_04_hours_times_rate_rounded_to_1000() {
        let payroll = Payroll::open().await;
        payroll.set_rate(&payroll.an, 25_000, last_month()).await;
        payroll.set_rate(&payroll.binh, 25_000, last_month()).await;
        payroll.work_last_month(&payroll.an, 10, 190).await;
        payroll.work_last_month(&payroll.binh, 10, 455).await;
        assert_eq!(
            [
                minutes_and_pay(&payroll.line(last_month(), &payroll.an).await),
                minutes_and_pay(&payroll.line(last_month(), &payroll.binh).await),
            ],
            [(Some(190), Some(79_000)), (Some(455), Some(190_000))]
        );
    }

    #[tokio::test]
    async fn tc_pay_05_staff_without_a_rate() {
        let payroll = Payroll::open().await;
        payroll.work_last_month(&payroll.an, 10, 480).await;
        let line = payroll.line(last_month(), &payroll.an).await;
        assert_eq!(
            (minutes_and_pay(&line), line["has_rate"].as_bool()),
            ((Some(480), Some(0)), Some(false))
        );
    }

    #[tokio::test]
    async fn tc_pay_06_rows_without_a_leaving_time_are_not_paid() {
        let payroll = Payroll::open().await;
        payroll.set_rate(&payroll.an, 25_000, last_month()).await;
        payroll.work_last_month(&payroll.an, 10, 480).await;
        payroll
            .forget_to_clock_out_last_month(&payroll.an, 12)
            .await;
        let line = payroll.line(last_month(), &payroll.an).await;
        assert_eq!(
            (minutes_and_pay(&line), line["unresolved_count"].as_i64()),
            ((Some(480), Some(200_000)), Some(1))
        );
    }

    #[tokio::test]
    async fn tc_pay_07_a_shift_over_the_end_of_the_month() {
        let payroll = Payroll::open().await;
        payroll
            .set_rate(&payroll.an, 25_000, month_before_last())
            .await;
        let last_day = last_month() - Duration::days(1);
        payroll
            .club
            .record_work(&payroll.an, local_time_on(last_day, 20, 0), 360)
            .await;
        let next_line = payroll.line(last_month(), &payroll.an).await;
        assert_eq!(
            minutes_and_pay(&payroll.line(month_before_last(), &payroll.an).await),
            (Some(360), Some(150_000))
        );
        assert_eq!(next_line["minutes"].as_i64().unwrap_or(0), 0);
    }

    #[tokio::test]
    async fn tc_pay_08_payroll_needs_xem_sua_luong() {
        let payroll = Payroll::open().await;
        let an = payroll.club.sign_in(&payroll.an, STAFF_PHONE).await;
        let month = month_key(last_month());
        let mut statuses = Vec::new();
        for (method, path, body) in [
            (Method::GET, month_uri(PAYROLL, last_month()), None),
            (Method::GET, RATES.to_owned(), None),
            (
                Method::POST,
                RATES.to_owned(),
                Some(json!({
                    "staff_id": an.id,
                    "per_hour": 90_000,
                    "from_day": last_month().to_string(),
                })),
            ),
            (
                Method::PUT,
                ADJUSTMENTS.to_owned(),
                Some(json!({
                    "staff_id": an.id,
                    "month": month,
                    "amount": 100_000,
                    "note": "Thưởng",
                })),
            ),
            (
                Method::POST,
                CLOSE.to_owned(),
                Some(json!({ "month": month })),
            ),
            (
                Method::POST,
                REOPEN.to_owned(),
                Some(json!({ "month": month })),
            ),
            (Method::GET, month_uri(EXPORT, last_month()), None),
        ] {
            statuses.push(payroll.club.send(method, &path, &an.token, body).await.0);
        }
        assert_eq!(statuses, [StatusCode::FORBIDDEN; 7]);
    }
}

mod bonus_or_deduction {
    use super::*;

    #[tokio::test]
    async fn tc_pay_09_add_and_deduct_with_a_note() {
        let payroll = Payroll::open().await;
        for member in [&payroll.an, &payroll.binh] {
            payroll.set_rate(member, 25_000, last_month()).await;
            payroll.work_last_month(member, 10, 480).await;
        }
        let mut statuses = Vec::new();
        for (member, amount, note) in [
            (&payroll.an, 100_000, "Thưởng"),
            (&payroll.binh, -50_000, "Tạm ứng"),
            (&payroll.an, 120_000, "Thưởng lễ"),
        ] {
            statuses.push(payroll.try_adjust(member, amount, note).await.0);
        }
        let an_line = payroll.line(last_month(), &payroll.an).await;
        let binh_line = payroll.line(last_month(), &payroll.binh).await;
        assert_eq!(statuses, [StatusCode::OK; 3]);
        assert_eq!(
            (
                an_line["pay"].as_i64(),
                an_line["adjustment"].as_i64(),
                an_line["adjustment_note"].as_str(),
                an_line["total"].as_i64(),
                binh_line["total"].as_i64(),
            ),
            (
                Some(200_000),
                Some(120_000),
                Some("Thưởng lễ"),
                Some(320_000),
                Some(150_000)
            )
        );
    }

    #[tokio::test]
    async fn tc_pay_10_an_adjustment_needs_a_note() {
        let payroll = Payroll::open().await;
        payroll.work_last_month(&payroll.an, 10, 480).await;
        for note in [String::from("  "), "x".repeat(301)] {
            let (status, refusal) = payroll.try_adjust(&payroll.an, 100_000, &note).await;
            assert_eq!(
                (status, refusal["code"].as_str()),
                (StatusCode::BAD_REQUEST, Some("invalid_input"))
            );
        }
        assert_eq!(
            payroll.line(last_month(), &payroll.an).await["adjustment"],
            0
        );
    }
}

mod payroll_excel_export {
    use super::*;

    #[tokio::test]
    async fn tc_pay_11_export_a_month() {
        let payroll = Payroll::open().await;
        let worker = payroll.club.hire("tran-an", "Trần An", CASHIER_ROLE).await;
        payroll.set_rate(&worker, 25_000, last_month()).await;
        payroll.work_last_month(&worker, 10, 480).await;
        let file = payroll
            .club
            .download(&month_uri(EXPORT, last_month()), &payroll.manager.token)
            .await;
        assert_eq!(
            (file.status, file.headers[CONTENT_TYPE].to_str().unwrap()),
            (StatusCode::OK, XLSX_MIME)
        );
        assert!(file.read_part("xl/sharedStrings.xml").contains("Trần An"));
    }
}

mod close_the_month {
    use super::*;

    #[tokio::test]
    async fn tc_pay_12_close_last_month() {
        let payroll = Payroll::open().await;
        payroll.set_rate(&payroll.an, 25_000, last_month()).await;
        payroll.work_last_month(&payroll.an, 10, 480).await;
        let (status, _) = payroll.close(last_month()).await;
        assert_eq!(
            (
                status,
                payroll.month(last_month()).await["closed"].as_bool(),
                payroll.line(last_month(), &payroll.an).await["pay"].as_i64(),
                payroll.club.count_audits("PAYROLL_CLOSE").await,
            ),
            (StatusCode::OK, Some(true), Some(200_000), 1)
        );
    }

    #[tokio::test]
    async fn tc_pay_13_a_closed_month_refuses_changes() {
        let payroll = Payroll::open().await;
        payroll.set_rate(&payroll.an, 25_000, last_month()).await;
        let row_id = payroll.work_last_month(&payroll.an, 10, 480).await;
        let (closed, _) = payroll.close(last_month()).await;
        let from = local_time_on(day_of_last_month(10), 8, 0);
        let refusals = [
            payroll
                .club
                .correct(
                    &payroll.manager.token,
                    &row_id,
                    from,
                    from.plus_minutes(600),
                    "Sửa",
                )
                .await,
            payroll.try_rate(&payroll.an.id, 90_000, last_month()).await,
            payroll.try_adjust(&payroll.an, 100_000, "Thưởng").await,
            payroll.close(last_month()).await,
        ];
        assert_eq!(closed, StatusCode::OK);
        for (status, body) in &refusals {
            assert_eq!(
                (*status, body["code"].as_str()),
                (StatusCode::CONFLICT, Some("month_closed"))
            );
        }
        assert_eq!(
            minutes_and_pay(&payroll.line(last_month(), &payroll.an).await),
            (Some(480), Some(200_000))
        );
    }

    #[tokio::test]
    async fn tc_pay_14_rows_to_fix_block_the_closing() {
        let payroll = Payroll::open().await;
        payroll
            .forget_to_clock_out_last_month(&payroll.binh, 10)
            .await;
        let (status, refusal) = payroll.close(last_month()).await;
        assert_eq!(
            (status, refusal["code"].as_str()),
            (StatusCode::CONFLICT, Some("unresolved_attendance"))
        );
        assert!(refusal["message"].as_str().unwrap().contains("Bình"));
        assert_eq!(payroll.month(last_month()).await["closed"], false);
    }

    #[tokio::test]
    async fn tc_pay_15_only_a_finished_month_can_be_closed() {
        let payroll = Payroll::open().await;
        let (status, refusal) = payroll.close(this_month()).await;
        assert_eq!(
            (status, refusal["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_input"))
        );
        assert_eq!(payroll.month(this_month()).await["closed"], false);
    }
}

mod reopen_the_month {
    use super::*;

    #[tokio::test]
    async fn tc_pay_16_reopen_fix_close_again() {
        let payroll = Payroll::open().await;
        payroll.set_rate(&payroll.an, 25_000, last_month()).await;
        let row_id = payroll.work_last_month(&payroll.an, 10, 480).await;
        let (closed, _) = payroll.close(last_month()).await;
        let (reopened, _) = payroll
            .send(
                Method::POST,
                REOPEN,
                Some(json!({ "month": month_key(last_month()) })),
            )
            .await;
        let is_closed_after_reopening = payroll.month(last_month()).await["closed"].as_bool();
        let from = local_time_on(day_of_last_month(10), 8, 0);
        let (corrected, _) = payroll
            .club
            .correct(
                &payroll.manager.token,
                &row_id,
                from,
                from.plus_minutes(420),
                "Về sớm",
            )
            .await;
        let (closed_again, _) = payroll.close(last_month()).await;
        assert_eq!(
            [closed, reopened, corrected, closed_again],
            [StatusCode::OK; 4]
        );
        assert_eq!(is_closed_after_reopening, Some(false));
        assert_eq!(payroll.month(last_month()).await["closed"], true);
        assert_eq!(
            minutes_and_pay(&payroll.line(last_month(), &payroll.an).await),
            (Some(420), Some(175_000))
        );
        assert_eq!(payroll.club.count_audits("PAYROLL_REOPEN").await, 1);
    }
}
