use axum::Json;
use axum::extract::{Query, State};
use bia_core::catalog::Catalog;
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, OpEnvelope, PayBill, SERVER_DEVICE_ID};
use bia_core::perm;
use bia_core::print::{PrintJob, PrintRequest};
use bia_core::state::{Applied, Bill, HOT_WINDOW_HOURS, SalesState, describe_bill_number};
use bia_core::sync::{
    MAX_PULL_LIMIT, MAX_PUSH_BATCH, OpResult, OpStatus, PullResponse, PushResponse, ServerEvent,
    Snapshot, SyncIssue, event_kinds, reasons,
};
use rusqlite::Transaction;
use serde::Deserialize;
use tokio::sync::MutexGuard;

use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::clock;
use crate::data_transfer;
use crate::db::Db;
use crate::error::{ApiError, ApiResult, codes};
use crate::events::EventHub;
use crate::store::audit::{self, AuditEntry};
use crate::store::ops::{self, InsertOutcome, StoredOp};
use crate::store::{bookings, devices, print, sales, shifts, staff, to_enum_column};

const DEFAULT_ISSUE_LIMIT: usize = 100;
const MAX_ISSUE_LIMIT: usize = 500;
const AUTO_PRINT_WINDOW_MINUTES: u32 = 10;

#[derive(Debug, Deserialize)]
pub struct PullQuery {
    #[serde(default)]
    pub after: i64,
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct IssuesQuery {
    pub limit: Option<usize>,
}

pub async fn list_issues(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<IssuesQuery>,
) -> ApiResult<Json<Vec<SyncIssue>>> {
    staff.require(perm::HETHONG_LOG_XEM)?;
    let limit = query
        .limit
        .unwrap_or(DEFAULT_ISSUE_LIMIT)
        .clamp(1, MAX_ISSUE_LIMIT);
    let issues = state.db.call(move |conn| ops::issues(conn, limit)).await?;
    Ok(Json(issues))
}

#[derive(Debug, Deserialize)]
pub struct ReceivedPushRequest {
    pub device_id: Id,
    pub client_now: UtcMs,
    pub ops: Vec<serde_json::Value>,
}

pub async fn push(
    _staff: CurrentStaff,
    State(state): State<AppState>,
    Json(request): Json<ReceivedPushRequest>,
) -> ApiResult<Json<PushResponse>> {
    if request.ops.len() > MAX_PUSH_BATCH {
        return Err(ApiError::bad_request(
            codes::BATCH_TOO_LARGE,
            format!("Mỗi lần gửi tối đa {MAX_PUSH_BATCH} thao tác"),
        ));
    }
    run_to_completion(write_batch(state, request))
        .await
        .map(Json)
}

async fn write_batch(state: AppState, request: ReceivedPushRequest) -> ApiResult<PushResponse> {
    let catalog = state.catalog.read().await.clone();
    let catalog_version = catalog.version;
    let mut writer = OpWriter {
        db: &state.db,
        clock: catalog.clock(),
        catalog,
        sales: state.sales.lock().await,
        last_new_seq: None,
        is_print_job_queued: false,
    };
    let ReceivedPushRequest {
        device_id,
        client_now,
        ops: received_ops,
    } = request;
    let written = write_received_ops(&mut writer, &device_id, received_ops).await;
    let server_now = clock::now();
    writer.sales.prune(server_now.minus_hours(HOT_WINDOW_HOURS));
    let (last_new_seq, is_print_job_queued) = (writer.last_new_seq, writer.is_print_job_queued);
    drop(writer);
    if let Some(seq) = last_new_seq {
        publish_new_ops(&state.events, catalog_version, seq, is_print_job_queued);
    }
    let results = written?;
    if device_id.as_str() != SERVER_DEVICE_ID {
        let clock_offset_ms = client_now.0.saturating_sub(server_now.0);
        state
            .db
            .call(move |conn| devices::record_seen(conn, &device_id, server_now, clock_offset_ms))
            .await?;
    }
    Ok(PushResponse {
        results,
        server_now,
    })
}

pub(crate) async fn write_server_op(state: AppState, actor_id: Id, op: Op) -> ApiResult<OpResult> {
    let now = clock::now();
    let env = OpEnvelope {
        op_id: Id::new_v7(),
        device_id: Id::from(SERVER_DEVICE_ID),
        device_seq: u64::try_from(now.0).unwrap_or_default(),
        actor_id,
        client_ts: now,
        op,
    };
    let request = ReceivedPushRequest {
        device_id: env.device_id.clone(),
        client_now: now,
        ops: vec![serde_json::to_value(&env).map_err(ApiError::internal)?],
    };
    write_batch(state, request)
        .await?
        .results
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::internal("The server op got no result"))
}

async fn write_received_ops(
    writer: &mut OpWriter<'_>,
    device_id: &Id,
    received_ops: Vec<serde_json::Value>,
) -> ApiResult<Vec<OpResult>> {
    let mut results = Vec::with_capacity(received_ops.len());
    for received in received_ops {
        match OpEnvelope::deserialize(&received) {
            Ok(env) => results.push(writer.write(env).await?),
            Err(error) => results.extend(reject_unreadable_op(device_id, &received, &error)),
        }
    }
    Ok(results)
}

fn publish_new_ops(events: &EventHub, catalog_version: i64, seq: i64, is_print_job_queued: bool) {
    events.publish(ServerEvent {
        seq,
        catalog_version,
        kind: String::from(event_kinds::OPS),
    });
    if is_print_job_queued {
        events.publish(ServerEvent {
            seq,
            catalog_version,
            kind: String::from(event_kinds::PRINT_JOB),
        });
    }
}

pub async fn pull(
    _staff: CurrentStaff,
    State(state): State<AppState>,
    Query(query): Query<PullQuery>,
) -> ApiResult<Json<PullResponse>> {
    let limit = query
        .limit
        .unwrap_or(MAX_PULL_LIMIT)
        .clamp(1, MAX_PULL_LIMIT);
    let after = query.after;
    let catalog_version = state.catalog.read().await.version;
    let (logged, last_seq, data_id) = state
        .db
        .call(move |conn| {
            let last_seq = ops::last_seq(conn)?;
            let data_id = data_transfer::find_data_id(conn)?;
            if after > last_seq {
                return Ok((Vec::new(), last_seq, data_id));
            }
            Ok((ops::after(conn, after, limit)?, last_seq, data_id))
        })
        .await?;
    Ok(Json(PullResponse {
        ops: logged,
        last_seq,
        catalog_version,
        reset: after > last_seq,
        data_id,
    }))
}

pub async fn snapshot(
    _staff: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Snapshot>> {
    let sales = state.sales.lock().await;
    let catalog = state.catalog.read().await.clone();
    let (seq, data_id) = state
        .db
        .call(|conn| Ok((ops::last_seq(conn)?, data_transfer::find_data_id(conn)?)))
        .await?;
    let mut hot = sales.clone();
    drop(sales);
    let server_now = clock::now();
    hot.prune(server_now.minus_hours(HOT_WINDOW_HOURS));
    Ok(Json(Snapshot {
        seq,
        catalog,
        state: hot,
        server_now,
        data_id,
    }))
}

pub async fn catalog(_staff: CurrentStaff, State(state): State<AppState>) -> Json<Catalog> {
    Json(state.catalog.read().await.clone())
}

struct OpWriter<'a> {
    db: &'a Db,
    clock: LocalClock,
    catalog: Catalog,
    sales: MutexGuard<'a, SalesState>,
    last_new_seq: Option<i64>,
    is_print_job_queued: bool,
}

impl OpWriter<'_> {
    async fn write(&mut self, env: OpEnvelope) -> ApiResult<OpResult> {
        self.load_missing_session(&env).await?;
        self.load_missing_booking(&env).await?;
        if let Some(reason) = self.find_actor_problem(&env).await? {
            return self.store_rejected(env, reason).await;
        }
        let mut next = self.sales.clone();
        match next.apply(&env, &self.catalog) {
            Ok(applied) => self.store_applied(env, next, applied).await,
            Err(error) => self.store_rejected(env, error.to_string()).await,
        }
    }

    async fn find_actor_problem(&self, env: &OpEnvelope) -> ApiResult<Option<String>> {
        let actor_id = env.actor_id.clone();
        let perms = self
            .db
            .call(move |conn| staff::perm_set(conn, &actor_id))
            .await?;
        let Some(perms) = perms else {
            return Ok(Some(format!("{} {}", reasons::UNKNOWN_STAFF, env.actor_id)));
        };
        let session = env
            .op
            .session_id()
            .and_then(|session_id| self.sales.sessions.get(session_id));
        Ok(env
            .op
            .required_perms(session)
            .into_iter()
            .find(|code| !perms.has(code))
            .map(|code| format!("{} {code}", reasons::MISSING_PERMISSION)))
    }

    async fn load_missing_session(&mut self, env: &OpEnvelope) -> ApiResult<()> {
        let Some(session_id) = env.op.session_id().cloned() else {
            return Ok(());
        };
        if self.sales.sessions.contains_key(&session_id) {
            return Ok(());
        }
        let stored = self
            .db
            .call(move |conn| sales::load_session(conn, &session_id))
            .await?;
        if let Some((session, bills)) = stored {
            self.sales.insert_session(session, bills);
        }
        Ok(())
    }

    async fn load_missing_booking(&mut self, env: &OpEnvelope) -> ApiResult<()> {
        let Some(booking_id) = env.op.booking_id().cloned() else {
            return Ok(());
        };
        if self.sales.bookings.contains_key(&booking_id) {
            return Ok(());
        }
        let stored = self
            .db
            .call(move |conn| bookings::find_booking(conn, &booking_id))
            .await?;
        if let Some(booking) = stored {
            self.sales.bookings.insert(booking.id.clone(), booking);
        }
        Ok(())
    }

    async fn store_rejected(&mut self, env: OpEnvelope, reason: String) -> ApiResult<OpResult> {
        let op_id = env.op_id.clone();
        let stored_reason = reason.clone();
        let outcome = self
            .db
            .call(move |conn| {
                let tx = conn.transaction()?;
                let outcome = ops::insert(&tx, &env, OpStatus::Rejected, Some(&stored_reason))?;
                tx.commit()?;
                Ok(outcome)
            })
            .await?;
        Ok(match outcome {
            InsertOutcome::New(seq) => {
                self.last_new_seq = Some(seq);
                OpResult {
                    op_id,
                    status: OpStatus::Rejected,
                    seq: Some(seq),
                    reason: Some(reason),
                    bill_no: None,
                }
            }
            InsertOutcome::Duplicate(stored) => stored_op_to_result(op_id, stored),
        })
    }

    async fn store_applied(
        &mut self,
        env: OpEnvelope,
        next: SalesState,
        applied: Applied,
    ) -> ApiResult<OpResult> {
        let op_id = env.op_id.clone();
        let (status, reason) = if applied.flags.is_empty() {
            (OpStatus::Applied, None)
        } else {
            (OpStatus::Flagged, Some(flags_to_reason(&applied)?))
        };
        let stored_reason = reason.clone();
        let clock = self.clock;
        let bill_ids = applied.bills.clone();
        let (outcome, next, is_print_job_queued) = self
            .db
            .call(move |conn| {
                let mut next = next;
                let tx = conn.transaction()?;
                let outcome = ops::insert(&tx, &env, status, stored_reason.as_deref())?;
                let mut is_print_job_queued = false;
                if let InsertOutcome::New(_) = outcome {
                    save_touched(&tx, &mut next, &applied, &clock)?;
                    is_print_job_queued = queue_payment_print(&tx, &env, &next)?;
                    tx.commit()?;
                }
                Ok((outcome, next, is_print_job_queued))
            })
            .await?;
        match outcome {
            InsertOutcome::Duplicate(stored) => Ok(stored_op_to_result(op_id, stored)),
            InsertOutcome::New(seq) => {
                *self.sales = next;
                self.last_new_seq = Some(seq);
                self.is_print_job_queued |= is_print_job_queued;
                let bill_no = bill_ids
                    .first()
                    .and_then(|bill_id| self.sales.bills.get(bill_id))
                    .and_then(|bill| bill.bill_no);
                Ok(OpResult {
                    op_id,
                    status,
                    seq: Some(seq),
                    reason,
                    bill_no,
                })
            }
        }
    }
}

fn save_touched(
    tx: &rusqlite::Transaction,
    next: &mut SalesState,
    applied: &Applied,
    clock: &LocalClock,
) -> ApiResult<()> {
    for session_id in &applied.sessions {
        if let Some(session) = next.sessions.get(session_id) {
            sales::save_session(tx, session)?;
        }
    }
    for bill_id in &applied.bills {
        if let Some(bill) = next.bills.get_mut(bill_id) {
            let is_first_save = bill.bill_no.is_none();
            sales::save_bill(tx, bill, clock)?;
            if is_first_save {
                shifts::mark_late_bill(tx, bill, clock::now())?;
            }
        }
    }
    for booking_id in &applied.bookings {
        if let Some(booking) = next.bookings.get(booking_id) {
            bookings::save_booking(tx, booking)?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrintSkip {
    NoPrint,
    CustomerGone,
}

impl PrintSkip {
    fn code(self) -> &'static str {
        match self {
            PrintSkip::NoPrint => "no-print",
            PrintSkip::CustomerGone => "customer-gone",
        }
    }

    fn reason(self) -> &'static str {
        match self {
            PrintSkip::NoPrint => "nhân viên chọn thanh toán không in",
            PrintSkip::CustomerGone => "thanh toán tới máy tính quá 10 phút sau, khách đã về",
        }
    }
}

// `print` comes from the paying device: only staff allowed to pay without printing may turn it off.
fn choose_print_skip(pay: &PayBill, may_skip_print: bool, now: UtcMs) -> Option<PrintSkip> {
    if !pay.print && may_skip_print {
        return Some(PrintSkip::NoPrint);
    }
    let is_customer_gone = pay.at.plus_minutes(AUTO_PRINT_WINDOW_MINUTES) < now;
    is_customer_gone.then_some(PrintSkip::CustomerGone)
}

fn queue_payment_print(tx: &Transaction, env: &OpEnvelope, sales: &SalesState) -> ApiResult<bool> {
    let Op::PayBill(pay) = &env.op else {
        return Ok(false);
    };
    let may_skip_print = staff::perm_set(tx, &env.actor_id)?
        .is_some_and(|perms| perms.has(perm::BANHANG_THANHTOAN_KHONGIN));
    let now = clock::now();
    if let Some(skip) = choose_print_skip(pay, may_skip_print, now) {
        record_skipped_print(tx, env, sales.bills.get(&pay.bill_id), skip)?;
        return Ok(false);
    }
    let request = PrintRequest::Bill {
        bill_id: pay.bill_id.clone(),
    };
    print::enqueue(tx, &PrintJob::new_queued(request, now))
}

fn record_skipped_print(
    tx: &Transaction,
    env: &OpEnvelope,
    bill: Option<&Bill>,
    skip: PrintSkip,
) -> ApiResult<()> {
    let Some(bill) = bill else {
        return Ok(());
    };
    audit::record(
        tx,
        &AuditEntry {
            actor_id: Some(env.actor_id.clone()),
            action: audit::actions::PRINT_SKIP,
            table_name: audit::tables::BILLS,
            record_id: bill.id.to_string(),
            description: format!(
                "Không tự in hóa đơn #{} ({}): {}",
                describe_bill_number(bill),
                skip.code(),
                skip.reason()
            ),
            source: env.device_id.to_string(),
        },
    )
}

fn flags_to_reason(applied: &Applied) -> ApiResult<String> {
    let names = applied
        .flags
        .iter()
        .map(to_enum_column)
        .collect::<ApiResult<Vec<String>>>()?;
    Ok(names.join(", "))
}

fn reject_unreadable_op(
    device_id: &Id,
    received: &serde_json::Value,
    error: &serde_json::Error,
) -> Option<OpResult> {
    tracing::warn!(%device_id, %error, op = %received, "Refused a pushed op this server cannot read");
    let op_id = received
        .get("op_id")
        .and_then(|op_id| Id::deserialize(op_id).ok())?;
    Some(OpResult {
        op_id,
        status: OpStatus::Rejected,
        seq: None,
        reason: Some(format!("{}: {error}", reasons::UNREADABLE_OP)),
        bill_no: None,
    })
}

fn stored_op_to_result(op_id: Id, stored: StoredOp) -> OpResult {
    if stored.status == OpStatus::Rejected {
        return OpResult {
            op_id,
            status: OpStatus::Rejected,
            seq: Some(stored.seq),
            reason: stored.reason,
            bill_no: None,
        };
    }
    OpResult {
        op_id,
        status: OpStatus::Duplicate,
        seq: Some(stored.seq),
        reason: None,
        bill_no: stored.bill_no,
    }
}

#[cfg(test)]
mod tests {
    use bia_core::bill::BillDraft;
    use bia_core::ops::PayMethod;

    use super::*;

    const NOW: UtcMs = UtcMs(10_000_000);

    fn payment(is_print_asked: bool, minutes_ago: u32) -> PayBill {
        PayBill {
            session_id: Id::from("sess-a"),
            bill_id: Id::from("bill-a"),
            method: PayMethod::Cash,
            draft: BillDraft::default(),
            provisional_code: String::new(),
            print: is_print_asked,
            at: UtcMs(NOW.0 - i64::from(minutes_ago) * 60_000),
        }
    }

    fn skip_of(is_print_asked: bool, may_skip_print: bool, minutes_ago: u32) -> Option<PrintSkip> {
        choose_print_skip(&payment(is_print_asked, minutes_ago), may_skip_print, NOW)
    }

    #[test]
    fn a_fresh_payment_that_asks_to_print_is_printed() {
        assert_eq!(skip_of(true, false, 1), None);
    }

    #[test]
    fn staff_allowed_to_pay_without_printing_skip_the_receipt() {
        assert_eq!(skip_of(false, true, 1), Some(PrintSkip::NoPrint));
        assert_eq!(skip_of(false, true, 30), Some(PrintSkip::NoPrint));
    }

    #[test]
    fn staff_without_that_permission_cannot_turn_printing_off() {
        assert_eq!(skip_of(false, false, 1), None);
    }

    #[test]
    fn a_payment_reaching_the_pc_after_ten_minutes_is_not_printed() {
        assert_eq!(
            [
                skip_of(true, false, 10),
                skip_of(true, false, 11),
                skip_of(false, false, 11)
            ],
            [
                None,
                Some(PrintSkip::CustomerGone),
                Some(PrintSkip::CustomerGone)
            ]
        );
    }
}
