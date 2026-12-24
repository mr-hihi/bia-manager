use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::{get, post};
use axum::{Json, Router};
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::print::{PrintFailure, PrintJob, PrintJobStatus, PrintRequest};
use bia_core::state::{Bill, Session, SessionStatus};
use bia_core::sync::{ServerEvent, event_kinds, paths};
use serde::Deserialize;

use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::clock;
use crate::error::{ApiError, ApiResult, codes};
use crate::print::receipt::{ReceiptData, render_receipt};
use crate::print::render_transfer_qr;
use crate::store::{ops, print, sales};

const MAX_LISTED_JOBS: usize = 50;
const MAX_ERROR_CHARS: usize = 500;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::PRINT_BILL, get(print_bill))
        .route(paths::PRINT_SESSION, get(print_session))
        .route(
            paths::PRINT_JOBS,
            get(list_print_jobs).post(create_print_job),
        )
        .route(paths::PRINT_JOB_CLAIM, post(claim_print_job))
        .route(paths::PRINT_JOB_DONE, post(finish_print_job))
        .route(paths::PRINT_JOB_FAILED, post(fail_print_job))
}

async fn print_bill(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Path(bill_id): Path<Id>,
) -> ApiResult<Html<String>> {
    staff.require(perm::BANHANG_XEM)?;
    let bill = find_saved_bill(&state, bill_id).await?;
    let receipt = ReceiptData::from_bill(&bill, &*state.catalog.read().await);
    render_receipt_page(&state, &receipt).await
}

async fn print_session(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Path(session_id): Path<Id>,
) -> ApiResult<Html<String>> {
    staff.require(perm::BANHANG_XEM)?;
    let session = get_open_session(&state, &session_id).await?;
    let receipt = ReceiptData::from_session(&session, &*state.catalog.read().await, clock::now());
    render_receipt_page(&state, &receipt).await
}

async fn render_receipt_page(state: &AppState, receipt: &ReceiptData) -> ApiResult<Html<String>> {
    let bank = state
        .db
        .call(|conn| print::find_bank_settings(conn))
        .await?;
    let qr_svg = render_transfer_qr(&bank, receipt)?;
    let club = state.catalog.read().await.club.clone();
    Ok(Html(render_receipt(&club, receipt, qr_svg.as_deref())))
}

#[derive(Debug, Deserialize)]
struct JobsQuery {
    status: PrintJobStatus,
}

async fn list_print_jobs(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<JobsQuery>,
) -> ApiResult<Json<Vec<PrintJob>>> {
    staff.require(perm::BANHANG_XEM)?;
    let jobs = state
        .db
        .call(move |conn| print::find_jobs(conn, query.status, MAX_LISTED_JOBS))
        .await?;
    Ok(Json(jobs))
}

async fn create_print_job(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Json(request): Json<PrintRequest>,
) -> ApiResult<(StatusCode, Json<PrintJob>)> {
    match &request {
        PrintRequest::Bill { .. } => {
            return Err(ApiError::bad_request(
                codes::INVALID_INPUT,
                "Hóa đơn chỉ tự in lúc thanh toán, hãy dùng In lại",
            ));
        }
        PrintRequest::Reprint { bill_id } => {
            staff.require(perm::BANHANG_INLAI)?;
            find_saved_bill(&state, bill_id.clone()).await?;
        }
        PrintRequest::Temp { session_id } => {
            staff.require(perm::BANHANG_XEM)?;
            require_temp_printing(&state).await?;
            get_open_session(&state, session_id).await?;
        }
    }
    let job = run_to_completion(queue_print_job(state, request)).await?;
    Ok((StatusCode::CREATED, Json(job)))
}

async fn queue_print_job(state: AppState, request: PrintRequest) -> ApiResult<PrintJob> {
    let job = PrintJob::new_queued(request, clock::now());
    let queued = job.clone();
    let seq = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            print::enqueue(&tx, &queued)?;
            let seq = ops::last_seq(&tx)?;
            tx.commit()?;
            Ok(seq)
        })
        .await?;
    let catalog_version = state.catalog.read().await.version;
    state.events.publish(ServerEvent {
        seq,
        catalog_version,
        kind: String::from(event_kinds::PRINT_JOB),
    });
    Ok(job)
}

async fn claim_print_job(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Path(job_id): Path<Id>,
) -> ApiResult<Json<bool>> {
    staff.require(perm::BANHANG_XEM)?;
    let claimed = state
        .db
        .call(move |conn| {
            if print::claim(conn, &job_id)? {
                return Ok(Some(true));
            }
            Ok(print::find_job(conn, &job_id)?.map(|_| false))
        })
        .await?;
    claimed.map(Json).ok_or_else(job_not_found)
}

async fn finish_print_job(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Path(job_id): Path<Id>,
) -> ApiResult<StatusCode> {
    staff.require(perm::BANHANG_XEM)?;
    let is_found = state
        .db
        .call(move |conn| print::mark_done(conn, &job_id))
        .await?;
    is_found
        .then_some(StatusCode::NO_CONTENT)
        .ok_or_else(job_not_found)
}

async fn fail_print_job(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Path(job_id): Path<Id>,
    Json(failure): Json<PrintFailure>,
) -> ApiResult<StatusCode> {
    staff.require(perm::BANHANG_XEM)?;
    let error: String = failure.error.chars().take(MAX_ERROR_CHARS).collect();
    tracing::warn!(%job_id, %error, "The print station could not print a job");
    let is_found = state
        .db
        .call(move |conn| print::mark_failed(conn, &job_id, &error))
        .await?;
    is_found
        .then_some(StatusCode::NO_CONTENT)
        .ok_or_else(job_not_found)
}

async fn find_saved_bill(state: &AppState, bill_id: Id) -> ApiResult<Bill> {
    state
        .db
        .call(move |conn| sales::find_bill(conn, &bill_id))
        .await?
        .ok_or_else(|| ApiError::not_found("Không tìm thấy hóa đơn trên máy tính"))
}

async fn get_open_session(state: &AppState, session_id: &Id) -> ApiResult<Session> {
    state
        .sales
        .lock()
        .await
        .sessions
        .get(session_id)
        .filter(|session| session.status != SessionStatus::Paid)
        .cloned()
        .ok_or_else(|| ApiError::not_found("Bàn không còn phiên đang mở trên máy tính"))
}

async fn require_temp_printing(state: &AppState) -> ApiResult<()> {
    if state.catalog.read().await.club.allow_print_temp {
        return Ok(());
    }
    Err(ApiError::bad_request(
        codes::PRINT_TEMP_DISABLED,
        "Quán chưa bật in tạm tính",
    ))
}

fn job_not_found() -> ApiError {
    ApiError::not_found("Không tìm thấy lệnh in")
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::header::{CONTENT_TYPE, HOST};
    use axum::http::{Method, Request, StatusCode};
    use bia_core::ids::UtcMs;
    use bia_core::ops::{Op, OpEnvelope};
    use bia_core::print::{BankAccount, BankSettings};
    use bia_core::sync::{PushRequest, PushResponse, fill_path_id};
    use bia_core::testkit::{self, ids, sample_catalog};
    use tempfile::TempDir;
    use tower::ServiceExt;

    use super::*;
    use crate::app::router;
    use crate::app::test_support::open_state_with_token;

    const SESSION: &str = "sess-a";
    const DEVICE: &str = "dev-a";

    struct PrintClub {
        _dir: TempDir,
        state: AppState,
        token: String,
    }

    impl PrintClub {
        async fn open(staff_id: &'static str) -> PrintClub {
            let (dir, state, token) = open_state_with_token(staff_id).await;
            *state.catalog.write().await = sample_catalog();
            PrintClub {
                _dir: dir,
                state,
                token,
            }
        }

        async fn send(
            &self,
            method: Method,
            path: &str,
            json: Option<String>,
        ) -> (StatusCode, String) {
            let separator = if path.contains('?') { '&' } else { '?' };
            let request = Request::builder()
                .method(method)
                .uri(format!("{path}{separator}token={}", self.token))
                .header(HOST, "localhost:8686")
                .header(CONTENT_TYPE, "application/json")
                .body(json.map_or_else(Body::empty, Body::from))
                .unwrap();
            let response = router(self.state.clone()).oneshot(request).await.unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (status, String::from_utf8_lossy(&body).into_owned())
        }

        async fn get(&self, path: &str) -> (StatusCode, String) {
            self.send(Method::GET, path, None).await
        }

        async fn post<T: serde::Serialize>(&self, path: &str, body: &T) -> (StatusCode, String) {
            let json = serde_json::to_string(body).unwrap();
            self.send(Method::POST, path, Some(json)).await
        }

        async fn push(&self, envs: &[OpEnvelope]) -> PushResponse {
            let request = PushRequest {
                device_id: Id::from(DEVICE),
                client_now: clock::now(),
                ops: envs.to_vec(),
            };
            let (status, body) = self.post(paths::PUSH, &request).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            serde_json::from_str(&body).unwrap()
        }

        async fn queued_requests(&self) -> Vec<PrintRequest> {
            let path = format!("{}?status=queued", paths::PRINT_JOBS);
            let (status, body) = self.get(&path).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            serde_json::from_str::<Vec<PrintJob>>(&body)
                .unwrap()
                .into_iter()
                .map(|job| job.request)
                .collect()
        }

        async fn queued_job_ids(&self) -> Vec<Id> {
            let path = format!("{}?status=queued", paths::PRINT_JOBS);
            let (_, body) = self.get(&path).await;
            serde_json::from_str::<Vec<PrintJob>>(&body)
                .unwrap()
                .into_iter()
                .map(|job| job.id)
                .collect()
        }
    }

    fn sale_bill_id(paid_at: UtcMs) -> Id {
        testkit::bill_id(SESSION, paid_at)
    }

    fn minutes_ago(minutes: i64) -> UtcMs {
        UtcMs(clock::now().0 - minutes * 60_000)
    }

    #[derive(Debug, PartialEq, Eq)]
    struct PrintSkipRow {
        actor_id: Option<String>,
        record_id: String,
        description: String,
    }

    struct PaymentOutcome {
        queued: Vec<PrintRequest>,
        bill_id: Id,
        skips: Vec<PrintSkipRow>,
    }

    async fn outcome_of_payment(sale: Sale, push_count: usize) -> PaymentOutcome {
        let club = PrintClub::open(ids::CASHIER).await;
        let envs = sale.envs();
        for _ in 0..push_count {
            club.push(&envs).await;
        }
        let skips = club
            .state
            .db
            .call(|conn| {
                let mut statement = conn.prepare(
                    "SELECT actor_id, record_id, description FROM audit_log \
                     WHERE action = ?1 ORDER BY id",
                )?;
                let rows = statement
                    .query_map([crate::store::audit::actions::PRINT_SKIP], |row| {
                        Ok(PrintSkipRow {
                            actor_id: row.get(0)?,
                            record_id: row.get(1)?,
                            description: row.get(2)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await
            .unwrap();
        PaymentOutcome {
            queued: club.queued_requests().await,
            bill_id: sale_bill_id(sale.paid_at),
            skips,
        }
    }

    async fn queued_after_payment(
        paid_at: UtcMs,
        is_print_wanted: bool,
        push_count: usize,
    ) -> (Vec<PrintRequest>, Id) {
        let sale = Sale {
            actor: ids::CASHIER,
            paid_at,
            is_print_wanted,
        };
        let outcome = outcome_of_payment(sale, push_count).await;
        (outcome.queued, outcome.bill_id)
    }

    fn skip_row(actor: &str, bill_id: &Id, description: &str) -> PrintSkipRow {
        PrintSkipRow {
            actor_id: Some(actor.to_owned()),
            record_id: bill_id.to_string(),
            description: description.to_owned(),
        }
    }

    async fn event_kinds_of_a_printed_payment() -> Vec<String> {
        let club = PrintClub::open(ids::CASHIER).await;
        let mut events = club.state.events.subscribe();
        club.push(&sale_envs(clock::now(), true)).await;
        std::iter::from_fn(|| events.try_recv().ok())
            .map(|event| event.kind)
            .collect()
    }

    async fn reprint_answers(
        staff_id: &'static str,
    ) -> (StatusCode, StatusCode, Vec<PrintRequest>) {
        let club = PrintClub::open(staff_id).await;
        let paid_at = clock::now();
        let sale = Sale {
            actor: ids::DIRECTOR,
            paid_at,
            is_print_wanted: false,
        };
        club.push(&sale.envs()).await;
        let known = PrintRequest::Reprint {
            bill_id: sale_bill_id(paid_at),
        };
        let unknown = PrintRequest::Reprint {
            bill_id: Id::from("bill-404"),
        };
        let known_status = club.post(paths::PRINT_JOBS, &known).await.0;
        let unknown_status = club.post(paths::PRINT_JOBS, &unknown).await.0;
        (known_status, unknown_status, club.queued_requests().await)
    }

    async fn temp_print_answers() -> (StatusCode, StatusCode, StatusCode) {
        let club = PrintClub::open(ids::CASHIER).await;
        club.push(&sale_envs(clock::now(), false)[..2]).await;
        let temp = PrintRequest::Temp {
            session_id: Id::from(SESSION),
        };
        let while_disabled = club.post(paths::PRINT_JOBS, &temp).await.0;
        club.state.catalog.write().await.club.allow_print_temp = true;
        let once_enabled = club.post(paths::PRINT_JOBS, &temp).await.0;
        let unknown_session = PrintRequest::Temp {
            session_id: Id::from("sess-404"),
        };
        let unknown = club.post(paths::PRINT_JOBS, &unknown_session).await.0;
        (while_disabled, once_enabled, unknown)
    }

    async fn status_of_asking_for_a_bill_job() -> StatusCode {
        let club = PrintClub::open(ids::DIRECTOR).await;
        let request = PrintRequest::Bill {
            bill_id: Id::from("bill-1"),
        };
        club.post(paths::PRINT_JOBS, &request).await.0
    }

    struct StationRun {
        first_claim: (StatusCode, String),
        second_claim: String,
        done: StatusCode,
        queued_after: usize,
        unknown: [StatusCode; 3],
    }

    async fn station_prints_the_queued_bill() -> StationRun {
        let club = PrintClub::open(ids::CASHIER).await;
        club.push(&sale_envs(clock::now(), true)).await;
        let job_id = club.queued_job_ids().await[0].clone();
        let unknown_id = Id::from("job-404");
        let failure = PrintFailure {
            error: String::from("no printer"),
        };
        StationRun {
            first_claim: club
                .post(&fill_path_id(paths::PRINT_JOB_CLAIM, &job_id), &())
                .await,
            second_claim: club
                .post(&fill_path_id(paths::PRINT_JOB_CLAIM, &job_id), &())
                .await
                .1,
            done: club
                .post(&fill_path_id(paths::PRINT_JOB_DONE, &job_id), &())
                .await
                .0,
            queued_after: club.queued_job_ids().await.len(),
            unknown: [
                club.post(&fill_path_id(paths::PRINT_JOB_CLAIM, &unknown_id), &())
                    .await
                    .0,
                club.post(&fill_path_id(paths::PRINT_JOB_DONE, &unknown_id), &())
                    .await
                    .0,
                club.post(
                    &fill_path_id(paths::PRINT_JOB_FAILED, &unknown_id),
                    &failure,
                )
                .await
                .0,
            ],
        }
    }

    async fn stored_failure_of_a_claimed_job() -> Option<(PrintJobStatus, Option<String>)> {
        let club = PrintClub::open(ids::CASHIER).await;
        club.push(&sale_envs(clock::now(), true)).await;
        let job_id = club.queued_job_ids().await[0].clone();
        club.post(&fill_path_id(paths::PRINT_JOB_CLAIM, &job_id), &())
            .await;
        let failure = PrintFailure {
            error: String::from("no printer"),
        };
        club.post(&fill_path_id(paths::PRINT_JOB_FAILED, &job_id), &failure)
            .await;
        club.state
            .db
            .call(move |conn| print::find_job(conn, &job_id))
            .await
            .unwrap()
            .map(|job| (job.status, job.error))
    }

    fn opened_at(paid_at: UtcMs) -> UtcMs {
        UtcMs(paid_at.0 - 61 * 60_000)
    }

    #[derive(Clone, Copy)]
    struct Sale {
        actor: &'static str,
        paid_at: UtcMs,
        is_print_wanted: bool,
    }

    impl Sale {
        fn envs(&self) -> Vec<OpEnvelope> {
            let catalog = sample_catalog();
            let opened_at = opened_at(self.paid_at);
            let opening = vec![
                testkit::open_table(&catalog, SESSION, ids::TABLE_1, opened_at),
                testkit::add_items(&catalog, SESSION, &[(ids::WATER, 2)], opened_at),
            ];
            let state = testkit::state_after(opening.clone());
            let mut payment = testkit::pay_cash(&state, &catalog, SESSION, self.paid_at);
            if let Op::PayBill(pay) = &mut payment {
                pay.print = self.is_print_wanted;
            }
            opening
                .into_iter()
                .chain([payment])
                .enumerate()
                .map(|(index, op)| testkit::env(DEVICE, index as u64 + 1, self.actor, op))
                .collect()
        }
    }

    fn sale_envs(paid_at: UtcMs, is_print_wanted: bool) -> Vec<OpEnvelope> {
        Sale {
            actor: ids::CASHIER,
            paid_at,
            is_print_wanted,
        }
        .envs()
    }

    fn bill_path(paid_at: UtcMs) -> String {
        fill_path_id(paths::PRINT_BILL, &testkit::bill_id(SESSION, paid_at))
    }

    async fn receipt_of_a_pushed_bill() -> (StatusCode, String) {
        let club = PrintClub::open(ids::CASHIER).await;
        let paid_at = testkit::local_time(15, 30);
        club.push(&sale_envs(paid_at, false)).await;
        club.get(&bill_path(paid_at)).await
    }

    async fn temp_receipt_of_an_open_table() -> (StatusCode, String) {
        let club = PrintClub::open(ids::CASHIER).await;
        let paid_at = clock::now();
        club.push(&sale_envs(paid_at, false)[..2]).await;
        club.get(&fill_path_id(paths::PRINT_SESSION, &Id::from(SESSION)))
            .await
    }

    async fn statuses_of_missing_receipts() -> [StatusCode; 2] {
        let club = PrintClub::open(ids::CASHIER).await;
        let paid_at = clock::now();
        club.push(&sale_envs(paid_at, false)).await;
        [
            club.get(&fill_path_id(paths::PRINT_BILL, &Id::from("bill-404")))
                .await
                .0,
            club.get(&fill_path_id(paths::PRINT_SESSION, &Id::from(SESSION)))
                .await
                .0,
        ]
    }

    async fn qr_on_cash_receipt(bank: Option<BankSettings>) -> bool {
        let club = PrintClub::open(ids::CASHIER).await;
        if let Some(bank) = bank {
            club.state
                .db
                .call(move |conn| {
                    for account in &bank.accounts {
                        print::save_bank_account(conn, account)?;
                    }
                    print::save_receipt_qr(conn, bank.qr_on_receipt)
                })
                .await
                .unwrap();
        }
        let paid_at = clock::now();
        club.push(&sale_envs(paid_at, false)).await;
        club.get(&bill_path(paid_at))
            .await
            .1
            .contains("class=\"qr\"")
    }

    fn club_bank(qr_on_receipt: bool) -> Option<BankSettings> {
        Some(BankSettings {
            accounts: vec![BankAccount {
                id: Id::from("bank-1"),
                bank_bin: String::from("970436"),
                bank_name: String::from("Vietcombank"),
                account_no: String::from("0011001234567"),
                account_name: String::from("NGUYEN VAN A"),
                max_amount: None,
            }],
            qr_on_receipt,
        })
    }

    async fn status_without_token() -> StatusCode {
        let club = PrintClub::open(ids::CASHIER).await;
        let request = Request::builder()
            .uri(fill_path_id(paths::PRINT_BILL, &Id::from("bill-1")))
            .header(HOST, "localhost:8686")
            .body(Body::empty())
            .unwrap();
        router(club.state.clone())
            .oneshot(request)
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn a_cash_receipt_carries_the_transfer_qr_only_when_the_club_set_it_up_for_every_receipt()
    {
        assert_eq!(
            [
                qr_on_cash_receipt(None).await,
                qr_on_cash_receipt(club_bank(false)).await,
                qr_on_cash_receipt(club_bank(true)).await,
            ],
            [false, false, true]
        );
    }

    #[tokio::test]
    async fn the_bill_page_renders_the_receipt_with_the_official_number() {
        let (status, html) = receipt_of_a_pushed_bill().await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("<main id=\"receipt\" class=\"receipt\">"));
        assert!(html.contains("<span>Số HĐ</span><span>1</span>"));
        assert!(html.contains("CLB Bi-a Mẫu"));
        assert!(html.contains("<span>Tổng cộng</span><span>76.000đ</span>"));
    }

    #[tokio::test]
    async fn the_session_page_renders_a_temp_receipt_of_an_open_table() {
        let (status, html) = temp_receipt_of_an_open_table().await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("PHIẾU TẠM TÍNH"));
    }

    #[tokio::test]
    async fn an_unknown_bill_or_a_paid_session_has_no_receipt_page() {
        assert_eq!(
            statuses_of_missing_receipts().await,
            [StatusCode::NOT_FOUND, StatusCode::NOT_FOUND]
        );
    }

    #[tokio::test]
    async fn the_receipt_page_needs_a_signed_in_staff() {
        assert_eq!(status_without_token().await, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_payment_that_asks_to_print_queues_one_job_for_its_bill() {
        let (queued, bill_id) = queued_after_payment(clock::now(), true, 1).await;
        assert_eq!(queued, vec![PrintRequest::Bill { bill_id }]);
    }

    #[tokio::test]
    async fn pushing_the_same_payment_again_queues_no_second_job() {
        let (queued, bill_id) = queued_after_payment(clock::now(), true, 2).await;
        assert_eq!(queued, vec![PrintRequest::Bill { bill_id }]);
    }

    #[tokio::test]
    async fn staff_allowed_to_skip_printing_get_no_receipt_and_the_skip_is_logged() {
        let sale = Sale {
            actor: ids::DIRECTOR,
            paid_at: clock::now(),
            is_print_wanted: false,
        };
        let outcome = outcome_of_payment(sale, 1).await;
        assert_eq!(outcome.queued, Vec::new());
        assert_eq!(
            outcome.skips,
            vec![skip_row(
                ids::DIRECTOR,
                &outcome.bill_id,
                "Không tự in hóa đơn #1 (no-print): nhân viên chọn thanh toán không in"
            )]
        );
    }

    #[tokio::test]
    async fn staff_without_the_permission_cannot_skip_the_receipt() {
        let (queued, bill_id) = queued_after_payment(clock::now(), false, 1).await;
        assert_eq!(queued, vec![PrintRequest::Bill { bill_id }]);
    }

    #[tokio::test]
    async fn a_payment_that_reaches_the_pc_long_after_it_was_made_is_logged_not_printed() {
        let sale = Sale {
            actor: ids::CASHIER,
            paid_at: minutes_ago(30),
            is_print_wanted: true,
        };
        let outcome = outcome_of_payment(sale, 1).await;
        assert_eq!(outcome.queued, Vec::new());
        assert_eq!(
            outcome.skips,
            vec![skip_row(
                ids::CASHIER,
                &outcome.bill_id,
                "Không tự in hóa đơn #1 (customer-gone): thanh toán tới máy tính quá 10 phút sau, khách đã về"
            )]
        );
    }

    #[tokio::test]
    async fn a_skipped_print_is_logged_once_however_often_the_op_is_sent() {
        let sale = Sale {
            actor: ids::CASHIER,
            paid_at: minutes_ago(30),
            is_print_wanted: false,
        };
        assert_eq!(outcome_of_payment(sale, 3).await.skips.len(), 1);
    }

    #[tokio::test]
    async fn a_queued_print_job_is_announced_after_the_ops() {
        assert_eq!(
            event_kinds_of_a_printed_payment().await,
            vec![
                String::from(event_kinds::OPS),
                String::from(event_kinds::PRINT_JOB)
            ]
        );
    }

    #[tokio::test]
    async fn reprinting_needs_the_reprint_permission() {
        let (known, unknown, queued) = reprint_answers(ids::CASHIER).await;
        assert_eq!(
            (known, unknown, queued.len()),
            (StatusCode::FORBIDDEN, StatusCode::FORBIDDEN, 0)
        );
    }

    #[tokio::test]
    async fn the_director_reprints_a_known_bill_only() {
        let (known, unknown, queued) = reprint_answers(ids::DIRECTOR).await;
        assert_eq!(
            (known, unknown),
            (StatusCode::CREATED, StatusCode::NOT_FOUND)
        );
        assert_eq!(
            queued.iter().map(PrintRequest::kind).collect::<Vec<_>>(),
            vec![bia_core::print::PrintJobKind::Reprint]
        );
    }

    #[tokio::test]
    async fn a_temp_bill_prints_only_once_the_club_allows_it_and_for_an_open_session() {
        assert_eq!(
            temp_print_answers().await,
            (
                StatusCode::BAD_REQUEST,
                StatusCode::CREATED,
                StatusCode::NOT_FOUND
            )
        );
    }

    #[tokio::test]
    async fn a_bill_job_is_queued_by_payment_only() {
        assert_eq!(
            status_of_asking_for_a_bill_job().await,
            StatusCode::BAD_REQUEST
        );
    }

    #[tokio::test]
    async fn one_station_claims_a_job_then_marks_it_done() {
        let run = station_prints_the_queued_bill().await;
        assert_eq!(run.first_claim, (StatusCode::OK, String::from("true")));
        assert_eq!(run.second_claim, "false");
        assert_eq!((run.done, run.queued_after), (StatusCode::NO_CONTENT, 0));
    }

    #[tokio::test]
    async fn an_unknown_job_is_not_found() {
        assert_eq!(
            station_prints_the_queued_bill().await.unknown,
            [StatusCode::NOT_FOUND; 3]
        );
    }

    #[tokio::test]
    async fn a_failed_job_keeps_the_station_error() {
        assert_eq!(
            stored_failure_of_a_claimed_job().await,
            Some((PrintJobStatus::Failed, Some(String::from("no printer"))))
        );
    }
}
