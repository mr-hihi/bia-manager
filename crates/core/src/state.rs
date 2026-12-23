use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::bill::{BillDraft, BillInput, LineInput, ManualDiscount, PlayInput, compute_bill};
use crate::catalog::{Catalog, TaxGroup};
use crate::ids::{Id, UtcMs};
use crate::money::Vnd;
use crate::ops::{
    AddItems, BillCancelled, BillReopened, ChangeStart, DeleteSegment, MAX_NOTE_CHARS, NewLine, Op,
    OpEnvelope, OpenTable, PauseTable, PayBill, PayMethod, ResumeTable, ReturnItem, SetDiscounts,
    StopTable, TransferTable,
};
use crate::pricing::RateCard;

pub use crate::booking::{Booking, BookingStatus};

pub const HOT_WINDOW_HOURS: u32 = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    Paused,
    AwaitingPayment,
    Paid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flag {
    TableHasOtherSession,
    LineAfterPayment,
    DoublePayment,
    DuplicateStop,
    DuplicateResume,
    DuplicateReturn,
    BookingConflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagNote {
    pub flag: Flag,
    pub op_id: Id,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub id: Id,
    pub table_id: Id,
    pub rate: RateCard,
    pub start_at: UtcMs,
    pub end_at: Option<UtcMs>,
    pub started_by: Id,
    pub stopped_by: Option<Id>,
    pub billed_in: Option<Id>,
    pub deleted: bool,
}

impl Segment {
    fn started(env: &OpEnvelope, segment_id: &Id, table_id: &Id, rate: &RateCard) -> Segment {
        Segment {
            id: segment_id.clone(),
            table_id: table_id.clone(),
            rate: rate.clone(),
            start_at: env.op.at(),
            end_at: None,
            started_by: env.actor_id.clone(),
            stopped_by: None,
            billed_in: None,
            deleted: false,
        }
    }

    pub fn is_running(&self) -> bool {
        self.end_at.is_none() && !self.deleted
    }

    pub fn is_billable(&self) -> bool {
        self.billed_in.is_none() && !self.deleted
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderLine {
    pub id: Id,
    pub product_id: Id,
    pub category_id: Id,
    pub name: String,
    pub unit: String,
    pub unit_price: Vnd,
    pub qty: i32,
    pub returned_qty: i32,
    pub returns: Vec<LineReturn>,
    pub tax_group: TaxGroup,
    pub print_area: String,
    #[serde(default)]
    pub note: String,
    pub added_at: UtcMs,
    pub added_by: Id,
    pub billed_in: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineReturn {
    pub id: Id,
    pub qty: i32,
}

impl OrderLine {
    pub fn net_qty(&self) -> i32 {
        self.qty - self.returned_qty
    }

    pub fn is_billable(&self) -> bool {
        self.billed_in.is_none() && self.net_qty() > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: Id,
    pub table_id: Id,
    pub status: SessionStatus,
    pub opened_at: UtcMs,
    pub opened_by: Id,
    pub segments: Vec<Segment>,
    pub lines: Vec<OrderLine>,
    pub customer_id: Option<Id>,
    pub promotion_id: Option<Id>,
    pub manual: Option<ManualDiscount>,
    pub bill_ids: Vec<Id>,
    pub flags: Vec<FlagNote>,
    pub updated_at: UtcMs,
}

impl Session {
    pub fn bill_input<'a>(&self, catalog: &'a Catalog, at: UtcMs) -> BillInput<'a> {
        BillInput {
            play: self
                .segments
                .iter()
                .filter(|segment| segment.is_billable())
                .map(|segment| PlayInput {
                    segment_id: segment.id.clone(),
                    start: segment.start_at,
                    end: segment.end_at.unwrap_or(at),
                    rate: segment.rate.clone(),
                })
                .collect(),
            lines: self
                .lines
                .iter()
                .filter(|line| line.is_billable())
                .map(order_line_to_line_input)
                .collect(),
            club: &catalog.club,
            clock: catalog.clock(),
            customer: self
                .customer_id
                .as_ref()
                .and_then(|id| catalog.customer(id)),
            promotion: self
                .promotion_id
                .as_ref()
                .and_then(|id| catalog.promotion(id)),
            manual: self.manual.clone(),
            at,
        }
    }

    pub fn has_running_segment(&self) -> bool {
        self.segments.iter().any(Segment::is_running)
    }

    fn has_billable_part(&self) -> bool {
        self.segments.iter().any(Segment::is_billable)
            || self.lines.iter().any(OrderLine::is_billable)
    }

    fn note_flags(&mut self, flags: &[Flag], op_id: &Id) {
        FlagNote::note_all(&mut self.flags, flags, op_id);
    }
}

fn order_line_to_line_input(line: &OrderLine) -> LineInput {
    LineInput {
        line_id: line.id.clone(),
        product_id: line.product_id.clone(),
        category_id: line.category_id.clone(),
        name: line.name.clone(),
        unit: line.unit.clone(),
        unit_price: line.unit_price,
        qty: line.net_qty(),
        tax_group: line.tax_group,
        ordered_by: line.added_by.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillStatus {
    Paid,
    Cancelled { reason: String, by: Id, at: UtcMs },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bill {
    pub id: Id,
    pub session_id: Id,
    pub table_id: Id,
    pub bill_no: Option<i64>,
    pub provisional_code: String,
    pub device_id: Id,
    pub cashier_id: Id,
    pub method: PayMethod,
    pub paid_at: UtcMs,
    pub draft: BillDraft,
    pub customer_id: Option<Id>,
    pub promotion_id: Option<Id>,
    pub status: BillStatus,
    pub print: bool,
}

pub fn describe_bill_number(bill: &Bill) -> String {
    bill.bill_no.map_or_else(
        || bill.provisional_code.clone(),
        |bill_no| bill_no.to_string(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Applied {
    pub sessions: Vec<Id>,
    pub bills: Vec<Id>,
    pub bookings: Vec<Id>,
    pub flags: Vec<Flag>,
}

impl Applied {
    fn for_session(session_id: &Id) -> Applied {
        Applied {
            sessions: vec![session_id.clone()],
            ..Applied::default()
        }
    }

    pub(crate) fn for_booking(booking_id: &Id) -> Applied {
        Applied {
            bookings: vec![booking_id.clone()],
            ..Applied::default()
        }
    }
}

impl FlagNote {
    pub(crate) fn note_all(notes: &mut Vec<FlagNote>, flags: &[Flag], op_id: &Id) {
        for &flag in flags {
            let note = FlagNote {
                flag,
                op_id: op_id.clone(),
            };
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum OpError {
    #[error("unknown session")]
    UnknownSession,
    #[error("unknown time segment")]
    UnknownSegment,
    #[error("unknown order line")]
    UnknownLine,
    #[error("bad quantity")]
    BadQuantity,
    #[error("bad time")]
    BadTime,
    #[error("time segment already billed")]
    AlreadyBilled,
    #[error("missing reason")]
    MissingReason,
    #[error("missing rate card")]
    MissingRate,
    #[error("unknown bill")]
    UnknownBill,
    #[error("bill already cancelled")]
    AlreadyCancelled,
    #[error("unknown booking")]
    UnknownBooking,
    #[error("missing customer name")]
    MissingName,
    #[error("note too long")]
    NoteTooLong,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SalesState {
    pub sessions: BTreeMap<Id, Session>,
    pub bills: BTreeMap<Id, Bill>,
    pub bookings: BTreeMap<Id, Booking>,
}

impl SalesState {
    pub fn apply(&mut self, env: &OpEnvelope, catalog: &Catalog) -> Result<Applied, OpError> {
        let applied = match &env.op {
            Op::OpenTable(op) => self.open_table(env, op),
            Op::StopTable(op) => self.stop_table(env, op),
            Op::ResumeTable(op) => self.resume_table(env, op),
            Op::AddItems(op) => self.add_items(env, op),
            Op::ReturnItem(op) => self.return_item(op),
            Op::PayBill(op) => self.pay_bill(env, op, catalog),
            Op::PauseTable(op) => self.pause_table(env, op),
            Op::TransferTable(op) => self.transfer_table(env, op),
            Op::ChangeStart(op) => self.change_start(op),
            Op::DeleteSegment(op) => self.delete_segment(op),
            Op::SetDiscounts(op) => self.set_discounts(op),
            Op::BillCancelled(op) => self.cancel_bill(env, op),
            Op::BillReopened(op) => self.reopen_bill(env, op),
            Op::BookingCreate(op) => self.create_booking(env, op),
            Op::BookingApprove(op) => self.approve_booking(op),
            Op::BookingReject(op) => self.reject_booking(op),
            Op::BookingReschedule(op) => self.reschedule_booking(op),
            Op::BookingArrive(op) => self.mark_booking_arrived(op),
            Op::BookingCancel(op) => self.cancel_booking(op),
        }?;
        if let Some(session) = env
            .op
            .session_id()
            .and_then(|session_id| self.sessions.get_mut(session_id))
        {
            session.note_flags(&applied.flags, &env.op_id);
            session.updated_at = session.updated_at.max(env.op.at());
        }
        if let Some(booking) = env
            .op
            .booking_id()
            .and_then(|booking_id| self.bookings.get_mut(booking_id))
        {
            booking.note_flags(&applied.flags, &env.op_id);
            booking.updated_at = booking.updated_at.max(env.op.at());
        }
        Ok(applied)
    }

    pub fn open_sessions_of(&self, table_id: &Id) -> Vec<&Session> {
        self.sessions
            .values()
            .filter(|session| {
                &session.table_id == table_id && session.status != SessionStatus::Paid
            })
            .collect()
    }

    pub fn prune(&mut self, before: UtcMs) {
        self.sessions.retain(|_, session| {
            session.status != SessionStatus::Paid || session.updated_at >= before
        });
        let sessions = &self.sessions;
        self.bills
            .retain(|_, bill| bill.paid_at >= before || sessions.contains_key(&bill.session_id));
        self.bookings
            .retain(|_, booking| !booking.status.is_final() || booking.end_at >= before);
    }

    pub fn insert_session(&mut self, session: Session, bills: Vec<Bill>) {
        for bill in bills {
            self.bills.insert(bill.id.clone(), bill);
        }
        self.sessions.insert(session.id.clone(), session);
    }

    fn find_session_mut(&mut self, session_id: &Id) -> Result<&mut Session, OpError> {
        self.sessions
            .get_mut(session_id)
            .ok_or(OpError::UnknownSession)
    }

    fn open_table(&mut self, env: &OpEnvelope, op: &OpenTable) -> Result<Applied, OpError> {
        let mut applied = Applied::for_session(&op.session_id);
        if self.sessions.contains_key(&op.session_id) {
            return Ok(applied);
        }
        if !self.open_sessions_of(&op.table_id).is_empty() {
            applied.flags.push(Flag::TableHasOtherSession);
        }
        let session = Session {
            id: op.session_id.clone(),
            table_id: op.table_id.clone(),
            status: SessionStatus::Running,
            opened_at: op.at,
            opened_by: env.actor_id.clone(),
            segments: vec![Segment::started(
                env,
                &op.segment_id,
                &op.table_id,
                &op.rate,
            )],
            lines: Vec::new(),
            customer_id: None,
            promotion_id: None,
            manual: None,
            bill_ids: Vec::new(),
            flags: Vec::new(),
            updated_at: op.at,
        };
        self.sessions.insert(op.session_id.clone(), session);
        Ok(applied)
    }

    fn stop_table(&mut self, env: &OpEnvelope, op: &StopTable) -> Result<Applied, OpError> {
        let session = self.find_session_mut(&op.session_id)?;
        if session.status == SessionStatus::Paused {
            find_segment_mut(session, &op.segment_id)?;
            session.status = SessionStatus::AwaitingPayment;
            return Ok(Applied::for_session(&op.session_id));
        }
        let applied = end_segment(session, env, &op.segment_id, op.at)?;
        if session.status == SessionStatus::Running && !session.has_running_segment() {
            session.status = SessionStatus::AwaitingPayment;
        }
        Ok(applied)
    }

    fn pause_table(&mut self, env: &OpEnvelope, op: &PauseTable) -> Result<Applied, OpError> {
        let session = self.find_session_mut(&op.session_id)?;
        let applied = end_segment(session, env, &op.segment_id, op.at)?;
        if session.status == SessionStatus::Running && !session.has_running_segment() {
            session.status = SessionStatus::Paused;
        }
        Ok(applied)
    }

    fn transfer_table(&mut self, env: &OpEnvelope, op: &TransferTable) -> Result<Applied, OpError> {
        let has_other_session = !self.open_sessions_of(&op.to_table_id).is_empty();
        let session = self.find_session_mut(&op.session_id)?;
        let mut applied = Applied::for_session(&op.session_id);
        if session.table_id == op.to_table_id {
            return Ok(applied);
        }
        if session.has_running_segment() {
            let (Some(segment_id), Some(rate)) = (&op.new_segment_id, &op.rate) else {
                return Err(OpError::MissingRate);
            };
            for segment in session
                .segments
                .iter_mut()
                .filter(|segment| segment.is_running())
            {
                segment.end_at = Some(op.at);
                segment.stopped_by = Some(env.actor_id.clone());
            }
            session
                .segments
                .push(Segment::started(env, segment_id, &op.to_table_id, rate));
        }
        session.table_id = op.to_table_id.clone();
        if has_other_session {
            applied.flags.push(Flag::TableHasOtherSession);
        }
        Ok(applied)
    }

    fn change_start(&mut self, op: &ChangeStart) -> Result<Applied, OpError> {
        let session = self.find_session_mut(&op.session_id)?;
        let segment = find_segment_mut(session, &op.segment_id)?;
        if segment.billed_in.is_some() {
            return Err(OpError::AlreadyBilled);
        }
        if op.new_start >= segment.end_at.unwrap_or(op.at) {
            return Err(OpError::BadTime);
        }
        segment.start_at = op.new_start;
        Ok(Applied::for_session(&op.session_id))
    }

    fn delete_segment(&mut self, op: &DeleteSegment) -> Result<Applied, OpError> {
        let session = self.find_session_mut(&op.session_id)?;
        let segment = find_segment_mut(session, &op.segment_id)?;
        if segment.billed_in.is_some() {
            return Err(OpError::AlreadyBilled);
        }
        segment.deleted = true;
        if session.status == SessionStatus::Running && !session.has_running_segment() {
            session.status = SessionStatus::AwaitingPayment;
        }
        Ok(Applied::for_session(&op.session_id))
    }

    fn set_discounts(&mut self, op: &SetDiscounts) -> Result<Applied, OpError> {
        if op
            .manual
            .as_ref()
            .is_some_and(|manual| manual.reason.trim().is_empty())
        {
            return Err(OpError::MissingReason);
        }
        let session = self.find_session_mut(&op.session_id)?;
        session.customer_id = op.customer_id.clone();
        session.promotion_id = op.promotion_id.clone();
        session.manual = op.manual.clone().map(|manual| ManualDiscount {
            reason: manual.reason.trim().to_owned(),
            ..manual
        });
        Ok(Applied::for_session(&op.session_id))
    }

    fn resume_table(&mut self, env: &OpEnvelope, op: &ResumeTable) -> Result<Applied, OpError> {
        let session = self.find_session_mut(&op.session_id)?;
        let mut applied = Applied::for_session(&op.session_id);
        if session
            .segments
            .iter()
            .any(|segment| segment.id == op.segment_id)
        {
            return Ok(applied);
        }
        if session.has_running_segment() {
            applied.flags.push(Flag::DuplicateResume);
            return Ok(applied);
        }
        if session.status == SessionStatus::Paid {
            applied.flags.push(Flag::LineAfterPayment);
        }
        let table_id = session.table_id.clone();
        session
            .segments
            .push(Segment::started(env, &op.segment_id, &table_id, &op.rate));
        session.status = SessionStatus::Running;
        Ok(applied)
    }

    fn add_items(&mut self, env: &OpEnvelope, op: &AddItems) -> Result<Applied, OpError> {
        if op.lines.iter().any(|line| line.qty <= 0) {
            return Err(OpError::BadQuantity);
        }
        if op.lines.iter().any(is_note_too_long) {
            return Err(OpError::NoteTooLong);
        }
        let session = self.find_session_mut(&op.session_id)?;
        let mut applied = Applied::for_session(&op.session_id);
        let mut was_line_added = false;
        for line in &op.lines {
            if session
                .lines
                .iter()
                .any(|existing| existing.id == line.line_id)
            {
                continue;
            }
            session
                .lines
                .push(new_line_to_order_line(line, op.at, &env.actor_id));
            was_line_added = true;
        }
        if was_line_added && session.status == SessionStatus::Paid {
            session.status = SessionStatus::AwaitingPayment;
            applied.flags.push(Flag::LineAfterPayment);
        }
        Ok(applied)
    }

    fn return_item(&mut self, op: &ReturnItem) -> Result<Applied, OpError> {
        if op.qty <= 0 {
            return Err(OpError::BadQuantity);
        }
        let session = self.find_session_mut(&op.session_id)?;
        let line = session
            .lines
            .iter_mut()
            .find(|line| line.id == op.line_id)
            .ok_or(OpError::UnknownLine)?;
        let mut applied = Applied::for_session(&op.session_id);
        if line.returns.iter().any(|done| done.id == op.return_id) {
            return Ok(applied);
        }
        if line.billed_in.is_some() {
            applied.flags.push(Flag::LineAfterPayment);
            return Ok(applied);
        }
        let qty = op.qty.min(line.net_qty());
        if qty < op.qty {
            applied.flags.push(Flag::DuplicateReturn);
        }
        line.returned_qty += qty;
        line.returns.push(LineReturn {
            id: op.return_id.clone(),
            qty,
        });
        Ok(applied)
    }

    fn pay_bill(
        &mut self,
        env: &OpEnvelope,
        op: &PayBill,
        catalog: &Catalog,
    ) -> Result<Applied, OpError> {
        let mut applied = Applied::for_session(&op.session_id);
        applied.bills.push(op.bill_id.clone());
        if self.bills.contains_key(&op.bill_id) {
            return Ok(applied);
        }
        let session = self.find_session_mut(&op.session_id)?;
        let was_anything_billed = mark_billed(session, env, op);
        let mut draft = op.draft.clone();
        if !was_anything_billed {
            applied.flags.push(Flag::DoublePayment);
            if session.has_billable_part() {
                draft = bill_everything_owed(session, env, op, catalog);
            }
        }
        session.bill_ids.push(op.bill_id.clone());
        session.status = if session.has_running_segment() {
            SessionStatus::Running
        } else if session.has_billable_part() {
            SessionStatus::AwaitingPayment
        } else {
            SessionStatus::Paid
        };
        if session.has_billable_part() {
            applied.flags.push(Flag::LineAfterPayment);
        }
        let bill = Bill {
            id: op.bill_id.clone(),
            session_id: session.id.clone(),
            table_id: session.table_id.clone(),
            bill_no: None,
            provisional_code: op.provisional_code.clone(),
            device_id: env.device_id.clone(),
            cashier_id: env.actor_id.clone(),
            method: op.method,
            paid_at: op.at,
            draft,
            customer_id: session.customer_id.clone(),
            promotion_id: session.promotion_id.clone(),
            status: BillStatus::Paid,
            print: op.print,
        };
        self.bills.insert(op.bill_id.clone(), bill);
        Ok(applied)
    }

    fn cancel_bill(&mut self, env: &OpEnvelope, op: &BillCancelled) -> Result<Applied, OpError> {
        self.mark_bill_cancelled(env, &op.session_id, &op.bill_id, &op.reason, op.at)
    }

    fn reopen_bill(&mut self, env: &OpEnvelope, op: &BillReopened) -> Result<Applied, OpError> {
        if !self.sessions.contains_key(&op.session_id) {
            return Err(OpError::UnknownSession);
        }
        let applied =
            self.mark_bill_cancelled(env, &op.session_id, &op.bill_id, &op.reason, op.at)?;
        let session = self.find_session_mut(&op.session_id)?;
        release_bill(session, &op.bill_id);
        Ok(applied)
    }

    fn mark_bill_cancelled(
        &mut self,
        env: &OpEnvelope,
        session_id: &Id,
        bill_id: &Id,
        reason: &str,
        at: UtcMs,
    ) -> Result<Applied, OpError> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(OpError::MissingReason);
        }
        let bill = self
            .bills
            .get_mut(bill_id)
            .filter(|bill| &bill.session_id == session_id)
            .ok_or(OpError::UnknownBill)?;
        if matches!(bill.status, BillStatus::Cancelled { .. }) {
            return Err(OpError::AlreadyCancelled);
        }
        bill.status = BillStatus::Cancelled {
            reason: reason.to_owned(),
            by: env.actor_id.clone(),
            at,
        };
        let mut applied = Applied::for_session(session_id);
        applied.bills.push(bill_id.clone());
        Ok(applied)
    }
}

fn release_bill(session: &mut Session, bill_id: &Id) {
    for segment in &mut session.segments {
        if segment.billed_in.as_ref() == Some(bill_id) {
            segment.billed_in = None;
        }
    }
    for line in &mut session.lines {
        if line.billed_in.as_ref() == Some(bill_id) {
            line.billed_in = None;
        }
    }
    session.status = if session.has_running_segment() {
        SessionStatus::Running
    } else {
        SessionStatus::AwaitingPayment
    };
}

fn find_segment_mut<'a>(
    session: &'a mut Session,
    segment_id: &Id,
) -> Result<&'a mut Segment, OpError> {
    session
        .segments
        .iter_mut()
        .find(|segment| &segment.id == segment_id)
        .ok_or(OpError::UnknownSegment)
}

fn end_segment(
    session: &mut Session,
    env: &OpEnvelope,
    segment_id: &Id,
    at: UtcMs,
) -> Result<Applied, OpError> {
    let mut applied = Applied::for_session(&session.id);
    let segment = find_segment_mut(session, segment_id)?;
    match segment.end_at {
        Some(end_at) => {
            applied.flags.push(Flag::DuplicateStop);
            if segment.billed_in.is_none() && at < end_at {
                segment.end_at = Some(at);
                segment.stopped_by = Some(env.actor_id.clone());
            }
        }
        None => {
            segment.end_at = Some(at);
            segment.stopped_by = Some(env.actor_id.clone());
        }
    }
    Ok(applied)
}

// A payment bills only what its draft charged: a line another device added before this payment
// reached the server stays unbilled, so the table asks for payment again instead of losing it.
fn mark_billed(session: &mut Session, env: &OpEnvelope, op: &PayBill) -> bool {
    let mut was_anything_billed = false;
    for segment in session.segments.iter_mut().filter(|segment| {
        segment.is_billable()
            && op
                .draft
                .play_lines
                .iter()
                .any(|play| play.segment_id == segment.id)
    }) {
        if segment.end_at.is_none() {
            segment.end_at = Some(op.at);
            segment.stopped_by = Some(env.actor_id.clone());
        }
        segment.billed_in = Some(op.bill_id.clone());
        was_anything_billed = true;
    }
    for line in session.lines.iter_mut().filter(|line| {
        line.billed_in.is_none()
            && op
                .draft
                .item_lines
                .iter()
                .any(|item| item.line_id == line.id)
    }) {
        line.billed_in = Some(op.bill_id.clone());
        was_anything_billed = true;
    }
    was_anything_billed
}

fn bill_everything_owed(
    session: &mut Session,
    env: &OpEnvelope,
    op: &PayBill,
    catalog: &Catalog,
) -> BillDraft {
    let draft = compute_bill(&session.bill_input(catalog, op.at));
    for segment in session
        .segments
        .iter_mut()
        .filter(|segment| segment.is_billable())
    {
        if segment.end_at.is_none() {
            segment.end_at = Some(op.at);
            segment.stopped_by = Some(env.actor_id.clone());
        }
        segment.billed_in = Some(op.bill_id.clone());
    }
    for line in session.lines.iter_mut().filter(|line| line.is_billable()) {
        line.billed_in = Some(op.bill_id.clone());
    }
    draft
}

fn is_note_too_long(line: &NewLine) -> bool {
    line.note.trim().chars().count() > MAX_NOTE_CHARS
}

fn new_line_to_order_line(line: &NewLine, added_at: UtcMs, added_by: &Id) -> OrderLine {
    OrderLine {
        id: line.line_id.clone(),
        product_id: line.product_id.clone(),
        category_id: line.category_id.clone(),
        name: line.name.clone(),
        unit: line.unit.clone(),
        unit_price: line.unit_price,
        qty: line.qty,
        returned_qty: 0,
        returns: Vec::new(),
        tax_group: line.tax_group,
        print_area: line.print_area.clone(),
        note: line.note.trim().to_owned(),
        added_at,
        added_by: added_by.clone(),
        billed_in: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bill::{DiscountValue, compute_bill};
    use crate::catalog::Customer;
    use crate::ops::ReturnItem;
    use crate::testkit::{self, ids, local_time, sample_catalog};

    const SESSION: &str = "sess-a";
    const OTHER_SESSION: &str = "sess-b";
    const DEVICE_A: &str = "dev-a";
    const DEVICE_B: &str = "dev-b";

    struct OpRun {
        catalog: Catalog,
        state: SalesState,
        seq: u64,
        results: Vec<Result<Applied, OpError>>,
    }

    impl OpRun {
        fn new() -> OpRun {
            OpRun {
                catalog: sample_catalog(),
                state: SalesState::default(),
                seq: 0,
                results: Vec::new(),
            }
        }

        fn apply_from(&mut self, device: &str, op: Op) -> &mut OpRun {
            self.seq += 1;
            let env = testkit::env(device, self.seq, ids::CASHIER, op);
            let result = self.state.apply(&env, &self.catalog);
            self.results.push(result);
            self
        }

        fn apply(&mut self, op: Op) -> &mut OpRun {
            self.apply_from(DEVICE_A, op)
        }

        fn open(&mut self, session: &str, at: UtcMs) -> &mut OpRun {
            let op = testkit::open_table(&self.catalog, session, ids::TABLE_1, at);
            self.apply(op)
        }

        fn add(&mut self, product: &str, qty: i32, at: UtcMs) -> &mut OpRun {
            let op = testkit::add_items(&self.catalog, SESSION, &[(product, qty)], at);
            self.apply(op)
        }

        fn pay(&mut self, at: UtcMs) -> &mut OpRun {
            let op = testkit::pay_cash(&self.state, &self.catalog, SESSION, at);
            self.apply(op)
        }

        fn session(&self, session: &str) -> &Session {
            &self.state.sessions[&Id::from(session)]
        }

        fn last_result(&self) -> Result<Applied, OpError> {
            self.results.last().cloned().unwrap()
        }

        fn bill_at(&self, at: UtcMs) -> &Bill {
            &self.state.bills[&testkit::bill_id(SESSION, at)]
        }
    }

    fn resume(session: &str, segment_number: u32, at: UtcMs) -> Op {
        Op::ResumeTable(ResumeTable {
            session_id: Id::from(session),
            segment_id: testkit::segment_id(session, segment_number),
            rate: testkit::rate_of(&sample_catalog(), ids::TABLE_1),
            at,
        })
    }

    fn water_return_id(at: UtcMs) -> Id {
        Id::from(format!("{SESSION}-return-{}", at.0))
    }

    fn return_water(qty: i32, added_at: UtcMs, at: UtcMs) -> Op {
        Op::ReturnItem(ReturnItem {
            session_id: Id::from(SESSION),
            line_id: testkit::line_id(SESSION, ids::WATER, added_at),
            return_id: water_return_id(at),
            qty,
            at,
        })
    }

    fn line_returns(session: &Session) -> Vec<(Id, i32)> {
        session.lines[0]
            .returns
            .iter()
            .map(|done| (done.id.clone(), done.qty))
            .collect()
    }

    fn applied(flags: Vec<Flag>) -> Result<Applied, OpError> {
        Ok(Applied {
            sessions: vec![Id::from(SESSION)],
            bills: Vec::new(),
            bookings: Vec::new(),
            flags,
        })
    }

    fn flag_notes(session: &Session) -> Vec<(Flag, String)> {
        session
            .flags
            .iter()
            .map(|note| (note.flag, note.op_id.to_string()))
            .collect()
    }

    fn segment_ends(session: &Session) -> Vec<Option<UtcMs>> {
        session
            .segments
            .iter()
            .map(|segment| segment.end_at)
            .collect()
    }

    fn opened_table() -> OpRun {
        let mut run = OpRun::new();
        run.open(SESSION, local_time(14, 0));
        run
    }

    fn stopped_table() -> OpRun {
        let mut run = opened_table();
        run.apply(testkit::stop_table(SESSION, 1, local_time(15, 0)));
        run
    }

    fn resumed_table() -> OpRun {
        let mut run = stopped_table();
        run.apply(resume(SESSION, 2, local_time(15, 10)));
        run
    }

    fn table_with_two_waters() -> OpRun {
        let mut run = opened_table();
        run.add(ids::WATER, 2, local_time(14, 5));
        run
    }

    fn table_after_returning_water(qty: i32) -> OpRun {
        let mut run = table_with_two_waters();
        run.apply(return_water(qty, local_time(14, 5), local_time(14, 20)));
        run
    }

    fn water_returned_on_two_devices() -> OpRun {
        let mut run = table_after_returning_water(2);
        run.apply_from(
            DEVICE_B,
            return_water(2, local_time(14, 5), local_time(14, 22)),
        );
        run
    }

    fn state_after_seeing_a_return_twice() -> (SalesState, OpRun) {
        let mut run = table_after_returning_water(1);
        let once = run.state.clone();
        run.apply(return_water(1, local_time(14, 5), local_time(14, 20)));
        (once, run)
    }

    fn paid_table() -> OpRun {
        let mut run = table_with_two_waters();
        run.pay(local_time(15, 1));
        run
    }

    fn table_opened_by_two_devices() -> OpRun {
        let mut run = opened_table();
        let op = testkit::open_table(&run.catalog, OTHER_SESSION, ids::TABLE_1, local_time(14, 3));
        run.apply_from(DEVICE_B, op);
        run
    }

    fn table_stopped_twice(second_stop: UtcMs) -> OpRun {
        let mut run = stopped_table();
        run.apply_from(DEVICE_B, testkit::stop_table(SESSION, 1, second_stop));
        run
    }

    fn running_table_resumed() -> OpRun {
        let mut run = opened_table();
        run.apply(resume(SESSION, 2, local_time(14, 30)));
        run
    }

    fn items_added_after_payment() -> OpRun {
        let mut run = paid_table();
        run.add(ids::COFFEE, 1, local_time(15, 5));
        run
    }

    fn paid_again_after_new_items() -> OpRun {
        let mut run = items_added_after_payment();
        run.pay(local_time(15, 10));
        run
    }

    fn paid_by_two_devices() -> OpRun {
        let mut run = table_with_two_waters();
        let first = testkit::pay_cash(&run.state, &run.catalog, SESSION, local_time(15, 1));
        let second = testkit::pay_cash(&run.state, &run.catalog, SESSION, local_time(15, 2));
        run.apply(first).apply_from(DEVICE_B, second);
        run
    }

    fn paid_while_another_device_added_coffee() -> OpRun {
        let mut run = table_with_two_waters();
        let payment = testkit::pay_cash(&run.state, &run.catalog, SESSION, local_time(15, 1));
        let coffee = testkit::add_items(
            &run.catalog,
            SESSION,
            &[(ids::COFFEE, 1)],
            local_time(15, 0),
        );
        run.apply_from(DEVICE_B, coffee).apply(payment);
        run
    }

    fn payment_with_an_empty_draft(run: &OpRun, at: UtcMs) -> (Op, BillDraft) {
        let Op::PayBill(honest) = testkit::pay_cash(&run.state, &run.catalog, SESSION, at) else {
            panic!("pay_cash builds a pay_bill op");
        };
        let honest_draft = honest.draft.clone();
        let empty = PayBill {
            draft: BillDraft::default(),
            ..honest
        };
        (Op::PayBill(empty), honest_draft)
    }

    fn paid_with_an_empty_draft_while_running() -> (OpRun, BillDraft) {
        let mut run = table_with_two_waters();
        let (payment, honest_draft) = payment_with_an_empty_draft(&run, local_time(15, 1));
        run.apply(payment);
        (run, honest_draft)
    }

    fn paid_with_an_empty_draft_after_the_stop() -> (OpRun, BillDraft) {
        let mut run = stopped_table();
        let (payment, honest_draft) = payment_with_an_empty_draft(&run, local_time(15, 10));
        run.apply(payment);
        (run, honest_draft)
    }

    fn error_of(prepare: fn() -> OpRun, op: Op) -> (Result<Applied, OpError>, bool) {
        let mut run = prepare();
        let before = run.state.clone();
        run.apply(op);
        (run.last_result(), run.state == before)
    }

    fn cashier_env(device: &str, seq: u64, op: Op) -> OpEnvelope {
        testkit::env(device, seq, ids::CASHIER, op)
    }

    fn mixed_day_envelopes() -> Vec<OpEnvelope> {
        let catalog = sample_catalog();
        let mut envs = vec![
            cashier_env(
                DEVICE_A,
                1,
                testkit::open_table(&catalog, SESSION, ids::TABLE_1, local_time(14, 0)),
            ),
            cashier_env(
                DEVICE_B,
                1,
                testkit::open_table(&catalog, OTHER_SESSION, ids::TABLE_2, local_time(14, 1)),
            ),
            cashier_env(
                DEVICE_A,
                2,
                testkit::add_items(&catalog, SESSION, &[(ids::WATER, 3)], local_time(14, 2)),
            ),
            cashier_env(
                DEVICE_B,
                2,
                testkit::stop_table(OTHER_SESSION, 1, local_time(15, 0)),
            ),
        ];
        let payment = testkit::pay_cash(&state_from(&envs), &catalog, SESSION, local_time(15, 30));
        envs.push(cashier_env(DEVICE_A, 3, payment));
        envs
    }

    fn state_from(envs: &[OpEnvelope]) -> SalesState {
        let mut state = SalesState::default();
        for env in envs {
            state.apply(env, &sample_catalog()).unwrap();
        }
        state
    }

    fn state_after_seeing_each_op_twice() -> (SalesState, SalesState) {
        let mut run = paid_table();
        let envs: Vec<OpEnvelope> = [
            testkit::open_table(&run.catalog, SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::add_items(&run.catalog, SESSION, &[(ids::WATER, 2)], local_time(14, 5)),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, op)| cashier_env(DEVICE_A, index as u64 + 1, op))
        .collect();
        let once = run.state.clone();
        for env in &envs {
            run.state.apply(env, &run.catalog).unwrap();
        }
        let payment = testkit::pay_cash(
            &table_with_two_waters().state,
            &run.catalog,
            SESSION,
            local_time(15, 1),
        );
        run.state
            .apply(&cashier_env(DEVICE_A, 3, payment), &run.catalog)
            .unwrap();
        (once, run.state)
    }

    fn paid_table_stopped_again() -> OpRun {
        let mut run = paid_table();
        run.apply(testkit::stop_table(SESSION, 1, local_time(14, 30)));
        run
    }

    fn paid_table_with_returned_water() -> OpRun {
        let mut run = paid_table();
        run.apply(return_water(1, local_time(14, 5), local_time(15, 3)));
        run
    }

    fn paid_table_resumed() -> OpRun {
        let mut run = paid_table();
        run.apply(resume(SESSION, 2, local_time(15, 5)));
        run
    }

    fn open_session_ids_after_paying_and_reopening() -> Vec<Id> {
        let mut run = paid_table();
        run.open(OTHER_SESSION, local_time(16, 0));
        run.state
            .open_sessions_of(&Id::from(ids::TABLE_1))
            .iter()
            .map(|session| session.id.clone())
            .collect()
    }

    fn json_text<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap()
    }

    fn json_round_trip(state: &SalesState) -> SalesState {
        serde_json::from_str(&serde_json::to_string(state).unwrap()).unwrap()
    }

    fn pruned_mixed_state() -> SalesState {
        let mut run = paid_table();
        run.open(OTHER_SESSION, local_time(16, 0));
        let mut state = run.state.clone();
        state.prune(local_time(15, 2));
        state
    }

    fn prune_keeping_recent_payment() -> SalesState {
        let mut state = paid_table().state;
        state.prune(local_time(15, 1));
        state
    }

    fn state_with_inserted_session() -> SalesState {
        let paid = paid_table().state;
        let session = paid.sessions[&Id::from(SESSION)].clone();
        let bills = paid.bills.values().cloned().collect();
        let mut state = SalesState::default();
        state.insert_session(session, bills);
        state
    }

    type PlayRange = (Id, UtcMs, UtcMs);
    type LineQty = (Id, i32);

    fn bill_input_parts(run: &OpRun, at: UtcMs) -> (Vec<PlayRange>, Vec<LineQty>) {
        let input = run.session(SESSION).bill_input(&run.catalog, at);
        (
            input
                .play
                .iter()
                .map(|play| (play.segment_id.clone(), play.start, play.end))
                .collect(),
            input
                .lines
                .iter()
                .map(|line| (line.line_id.clone(), line.qty))
                .collect(),
        )
    }

    fn mixed_lines_table() -> OpRun {
        let mut run = table_after_returning_water(1);
        run.add(ids::COFFEE, 1, local_time(14, 30));
        run.apply(Op::ReturnItem(ReturnItem {
            session_id: Id::from(SESSION),
            line_id: testkit::line_id(SESSION, ids::COFFEE, local_time(14, 30)),
            return_id: Id::from("coffee-return"),
            qty: 1,
            at: local_time(14, 31),
        }));
        run
    }

    fn regular_customer() -> Customer {
        Customer {
            id: Id::from("cust-1"),
            name: String::from("Khách quen"),
            phone: String::from("09******97"),
            card_code: String::from("KH1"),
            birth_date: None,
            discount_game_pct: 10,
            discount_product_pct: 0,
            accumulate_pct: 0,
            active: true,
        }
    }

    fn discounted_session_input() -> (Option<String>, Option<String>, Option<ManualDiscount>) {
        let mut run = opened_table();
        run.catalog.customers.push(regular_customer());
        let session = run.state.sessions.get_mut(&Id::from(SESSION)).unwrap();
        session.customer_id = Some(Id::from("cust-1"));
        session.promotion_id = Some(Id::from(ids::STUDENT_PROMOTION));
        session.manual = Some(ManualDiscount {
            game: Some(DiscountValue::Amount(5_000)),
            product: None,
            reason: String::from("Khách quen"),
        });
        let input = run
            .session(SESSION)
            .bill_input(&run.catalog, local_time(15, 0));
        (
            input.customer.map(|customer| customer.name.clone()),
            input.promotion.map(|promotion| promotion.name.clone()),
            input.manual,
        )
    }

    #[test]
    fn open_table_starts_a_running_session_with_one_segment() {
        let run = opened_table();
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.status, SessionStatus::Running);
        assert_eq!(session.table_id, Id::from(ids::TABLE_1));
        assert_eq!(session.opened_by, Id::from(ids::CASHIER));
        assert_eq!(segment_ends(session), vec![None]);
        assert_eq!(session.segments[0].start_at, local_time(14, 0));
        assert_eq!(
            session.segments[0].rate.base_per_minute,
            testkit::TABLE_PRICE
        );
    }

    #[test]
    fn stop_table_ends_the_segment_and_awaits_payment() {
        let run = stopped_table();
        let session = run.session(SESSION);
        assert_eq!(session.status, SessionStatus::AwaitingPayment);
        assert_eq!(segment_ends(session), vec![Some(local_time(15, 0))]);
        assert_eq!(session.segments[0].stopped_by, Some(Id::from(ids::CASHIER)));
        assert_eq!(session.updated_at, local_time(15, 0));
    }

    #[test]
    fn resume_table_adds_a_new_running_segment() {
        let session = resumed_table().state.sessions[&Id::from(SESSION)].clone();
        assert_eq!(session.status, SessionStatus::Running);
        assert_eq!(segment_ends(&session), vec![Some(local_time(15, 0)), None]);
        assert_eq!(session.segments[1].start_at, local_time(15, 10));
    }

    #[test]
    fn add_items_appends_order_lines_with_who_and_when() {
        let run = table_with_two_waters();
        let line = &run.session(SESSION).lines[0];
        assert_eq!(run.session(SESSION).lines.len(), 1);
        assert_eq!(line.product_id, Id::from(ids::WATER));
        assert_eq!(
            (line.qty, line.returned_qty, line.unit_price),
            (2, 0, 10_000)
        );
        assert_eq!(
            (line.added_at, line.added_by.clone()),
            (local_time(14, 5), Id::from(ids::CASHIER))
        );
    }

    fn result_and_notes_of_water_with(note: &str) -> (Result<Applied, OpError>, Vec<String>) {
        let mut run = opened_table();
        let mut op = testkit::add_items(
            &sample_catalog(),
            SESSION,
            &[(ids::WATER, 1)],
            local_time(14, 5),
        );
        if let Op::AddItems(items) = &mut op {
            items.lines[0].note = note.to_owned();
        }
        run.apply(op);
        let notes = run
            .session(SESSION)
            .lines
            .iter()
            .map(|line| line.note.clone())
            .collect();
        (run.last_result(), notes)
    }

    #[test]
    fn a_line_keeps_its_note_without_the_blanks_around_it() {
        assert_eq!(
            result_and_notes_of_water_with("  Ít đá  "),
            (applied(Vec::new()), vec![String::from("Ít đá")])
        );
    }

    #[test]
    fn a_note_holds_at_most_a_hundred_characters() {
        let longest = "ớ".repeat(MAX_NOTE_CHARS);
        assert_eq!(
            result_and_notes_of_water_with(&longest),
            (applied(Vec::new()), vec![longest.clone()])
        );
        assert_eq!(
            result_and_notes_of_water_with(&format!("{longest}ớ")),
            (Err(OpError::NoteTooLong), Vec::new())
        );
    }

    #[test]
    fn return_item_counts_the_returned_quantity() {
        let run = table_after_returning_water(1);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(run.session(SESSION).lines[0].net_qty(), 1);
        assert_eq!(
            line_returns(run.session(SESSION)),
            vec![(water_return_id(local_time(14, 20)), 1)]
        );
    }

    #[test]
    fn returning_more_than_is_left_returns_what_is_left_and_flags_it() {
        let run = table_after_returning_water(3);
        assert_eq!(run.last_result(), applied(vec![Flag::DuplicateReturn]));
        assert_eq!(run.session(SESSION).lines[0].net_qty(), 0);
        assert_eq!(
            line_returns(run.session(SESSION)),
            vec![(water_return_id(local_time(14, 20)), 2)]
        );
    }

    #[test]
    fn a_return_another_device_already_made_returns_nothing_more_and_is_flagged() {
        let run = water_returned_on_two_devices();
        assert_eq!(run.last_result(), applied(vec![Flag::DuplicateReturn]));
        assert_eq!(run.session(SESSION).lines[0].returned_qty, 2);
        assert_eq!(
            line_returns(run.session(SESSION)),
            vec![
                (water_return_id(local_time(14, 20)), 2),
                (water_return_id(local_time(14, 22)), 0)
            ]
        );
        assert_eq!(
            flag_notes(run.session(SESSION)),
            vec![(Flag::DuplicateReturn, String::from("dev-b-4"))]
        );
    }

    #[test]
    fn a_return_seen_twice_returns_nothing_more() {
        let (once, twice) = state_after_seeing_a_return_twice();
        assert_eq!(twice.state, once);
        assert_eq!(twice.last_result(), applied(Vec::new()));
    }

    #[test]
    fn pay_bill_ends_running_time_bills_every_line_and_records_the_bill() {
        let run = paid_table();
        let session = run.session(SESSION);
        let bill = run.bill_at(local_time(15, 1));
        let bill_id = testkit::bill_id(SESSION, local_time(15, 1));
        assert_eq!(
            run.last_result(),
            Ok(Applied {
                sessions: vec![Id::from(SESSION)],
                bills: vec![bill_id.clone()],
                bookings: Vec::new(),
                flags: Vec::new(),
            })
        );
        assert_eq!(session.status, SessionStatus::Paid);
        assert_eq!(segment_ends(session), vec![Some(local_time(15, 1))]);
        assert_eq!(session.segments[0].billed_in, Some(bill_id.clone()));
        assert_eq!(session.lines[0].billed_in, Some(bill_id.clone()));
        assert_eq!(session.bill_ids, vec![bill_id]);
        assert_eq!(bill.draft.total, 56_000 + 20_000);
        assert_eq!(bill.provisional_code, "ev-a-3");
        assert_eq!(
            (bill.bill_no, bill.status.clone()),
            (None, BillStatus::Paid)
        );
        assert_eq!(
            (bill.device_id.clone(), bill.cashier_id.clone()),
            (Id::from(DEVICE_A), Id::from(ids::CASHIER))
        );
    }

    #[test]
    fn opening_a_table_that_has_an_open_session_opens_a_second_one_and_flags_it() {
        let run = table_opened_by_two_devices();
        assert_eq!(run.state.open_sessions_of(&Id::from(ids::TABLE_1)).len(), 2);
        assert_eq!(
            run.last_result().map(|applied| applied.flags),
            Ok(vec![Flag::TableHasOtherSession])
        );
        assert_eq!(
            flag_notes(run.session(OTHER_SESSION)),
            vec![(Flag::TableHasOtherSession, String::from("dev-b-2"))]
        );
        assert_eq!(flag_notes(run.session(SESSION)), Vec::new());
    }

    #[test]
    fn a_second_stop_keeps_the_earlier_time_and_flags_it() {
        let earlier = table_stopped_twice(local_time(14, 50));
        let later = table_stopped_twice(local_time(15, 30));
        assert_eq!(
            segment_ends(earlier.session(SESSION)),
            vec![Some(local_time(14, 50))]
        );
        assert_eq!(
            segment_ends(later.session(SESSION)),
            vec![Some(local_time(15, 0))]
        );
        assert_eq!(
            flag_notes(later.session(SESSION)),
            vec![(Flag::DuplicateStop, String::from("dev-b-3"))]
        );
    }

    #[test]
    fn resuming_a_running_table_adds_no_segment_and_flags_it() {
        let run = running_table_resumed();
        assert_eq!(run.session(SESSION).segments.len(), 1);
        assert_eq!(run.last_result(), applied(vec![Flag::DuplicateResume]));
    }

    #[test]
    fn items_added_after_payment_reopen_the_bill_and_are_flagged() {
        let run = items_added_after_payment();
        assert_eq!(run.session(SESSION).status, SessionStatus::AwaitingPayment);
        assert_eq!(run.last_result(), applied(vec![Flag::LineAfterPayment]));
    }

    #[test]
    fn the_second_bill_charges_only_the_lines_added_after_the_first() {
        let run = paid_again_after_new_items();
        let second = run.bill_at(local_time(15, 10));
        assert_eq!(run.session(SESSION).status, SessionStatus::Paid);
        assert_eq!(second.draft.play_lines, Vec::new());
        assert_eq!(
            second
                .draft
                .item_lines
                .iter()
                .map(|line| line.product_id.clone())
                .collect::<Vec<_>>(),
            vec![Id::from(ids::COFFEE)]
        );
        assert_eq!(second.draft.total, 20_000);
        assert_eq!(run.session(SESSION).bill_ids.len(), 2);
    }

    #[test]
    fn a_second_payment_of_the_same_lines_is_kept_and_flagged() {
        let run = paid_by_two_devices();
        assert_eq!(run.state.bills.len(), 2);
        assert_eq!(
            run.last_result().map(|applied| applied.flags),
            Ok(vec![Flag::DoublePayment])
        );
        assert_eq!(run.session(SESSION).status, SessionStatus::Paid);
    }

    #[test]
    fn a_payment_with_an_empty_draft_on_a_running_table_bills_the_time_up_to_the_payment() {
        let (run, honest_draft) = paid_with_an_empty_draft_while_running();
        let session = run.session(SESSION);
        let bill_id = testkit::bill_id(SESSION, local_time(15, 1));
        assert_eq!(run.bill_at(local_time(15, 1)).draft, honest_draft);
        assert_eq!(honest_draft.total, 56_000 + 20_000);
        assert_eq!(session.status, SessionStatus::Paid);
        assert_eq!(segment_ends(session), vec![Some(local_time(15, 1))]);
        assert_eq!(session.segments[0].stopped_by, Some(Id::from(ids::CASHIER)));
        assert_eq!(session.segments[0].billed_in, Some(bill_id.clone()));
        assert_eq!(session.lines[0].billed_in, Some(bill_id));
    }

    #[test]
    fn a_payment_with_an_empty_draft_keeps_its_flag_for_review() {
        let (run, _) = paid_with_an_empty_draft_while_running();
        assert_eq!(
            run.last_result().map(|applied| applied.flags),
            Ok(vec![Flag::DoublePayment])
        );
        assert_eq!(
            flag_notes(run.session(SESSION)),
            vec![(Flag::DoublePayment, String::from("dev-a-3"))]
        );
    }

    #[test]
    fn a_payment_with_an_empty_draft_on_a_stopped_table_bills_up_to_the_stop() {
        let (run, honest_draft) = paid_with_an_empty_draft_after_the_stop();
        assert_eq!(run.bill_at(local_time(15, 10)).draft, honest_draft);
        assert_eq!(honest_draft.total, 56_000);
        assert_eq!(
            segment_ends(run.session(SESSION)),
            vec![Some(local_time(15, 0))]
        );
        assert_eq!(run.session(SESSION).status, SessionStatus::Paid);
    }

    #[test]
    fn a_line_the_payment_did_not_charge_stays_unbilled_and_flagged() {
        let run = paid_while_another_device_added_coffee();
        let coffee = &run.session(SESSION).lines[1];
        assert_eq!(coffee.product_id, Id::from(ids::COFFEE));
        assert_eq!(coffee.billed_in, None);
        assert_eq!(run.session(SESSION).status, SessionStatus::AwaitingPayment);
        assert_eq!(
            run.last_result().map(|applied| applied.flags),
            Ok(vec![Flag::LineAfterPayment])
        );
    }

    #[test]
    fn a_stop_after_payment_keeps_the_billed_time_and_is_flagged() {
        let run = paid_table_stopped_again();
        assert_eq!(run.last_result(), applied(vec![Flag::DuplicateStop]));
        assert_eq!(
            segment_ends(run.session(SESSION)),
            vec![Some(local_time(15, 1))]
        );
    }

    #[test]
    fn a_return_after_payment_keeps_the_billed_line_and_is_flagged() {
        let run = paid_table_with_returned_water();
        assert_eq!(run.last_result(), applied(vec![Flag::LineAfterPayment]));
        assert_eq!(run.session(SESSION).lines[0].returned_qty, 0);
    }

    #[test]
    fn resuming_a_paid_table_runs_again_and_is_flagged() {
        let run = paid_table_resumed();
        assert_eq!(run.session(SESSION).status, SessionStatus::Running);
        assert_eq!(run.last_result(), applied(vec![Flag::LineAfterPayment]));
    }

    #[test]
    fn an_op_on_a_missing_target_fails_and_changes_nothing() {
        assert_eq!(
            error_of(
                OpRun::new,
                testkit::stop_table(SESSION, 1, local_time(15, 0))
            ),
            (Err(OpError::UnknownSession), true)
        );
        assert_eq!(
            error_of(
                opened_table,
                testkit::stop_table(SESSION, 7, local_time(15, 0))
            ),
            (Err(OpError::UnknownSegment), true)
        );
        assert_eq!(
            error_of(
                opened_table,
                return_water(1, local_time(14, 5), local_time(14, 6))
            ),
            (Err(OpError::UnknownLine), true)
        );
    }

    #[test]
    fn a_bad_quantity_fails_and_changes_nothing() {
        let catalog = sample_catalog();
        assert_eq!(
            error_of(
                opened_table,
                testkit::add_items(&catalog, SESSION, &[(ids::WATER, 0)], local_time(14, 9))
            ),
            (Err(OpError::BadQuantity), true)
        );
        assert_eq!(
            error_of(
                table_with_two_waters,
                return_water(0, local_time(14, 5), local_time(14, 9))
            ),
            (Err(OpError::BadQuantity), true)
        );
        assert_eq!(
            error_of(
                table_with_two_waters,
                return_water(-1, local_time(14, 5), local_time(14, 9))
            ),
            (Err(OpError::BadQuantity), true)
        );
    }

    #[test]
    fn the_same_ops_give_the_same_state_on_every_copy() {
        let envs = mixed_day_envelopes();
        assert_eq!(state_from(&envs), state_from(&envs));
        assert_eq!(json_round_trip(&state_from(&envs)), state_from(&envs));
    }

    #[test]
    fn an_open_items_or_payment_op_seen_twice_changes_nothing() {
        let (once, twice) = state_after_seeing_each_op_twice();
        assert_eq!(twice, once);
    }

    #[test]
    fn open_sessions_of_skips_paid_sessions() {
        assert_eq!(
            open_session_ids_after_paying_and_reopening(),
            vec![Id::from(OTHER_SESSION)]
        );
    }

    #[test]
    fn prune_drops_paid_sessions_and_their_bills_before_the_cutoff() {
        let state = pruned_mixed_state();
        assert_eq!(
            state.sessions.keys().cloned().collect::<Vec<_>>(),
            vec![Id::from(OTHER_SESSION)]
        );
        assert_eq!(state.bills.len(), 0);
        assert_eq!(prune_keeping_recent_payment(), paid_table().state);
    }

    #[test]
    fn insert_session_restores_a_session_with_its_bills() {
        assert_eq!(state_with_inserted_session(), paid_table().state);
    }

    #[test]
    fn bill_input_charges_running_time_until_now_and_net_quantities() {
        let run = mixed_lines_table();
        assert_eq!(
            bill_input_parts(&run, local_time(15, 0)),
            (
                vec![(
                    testkit::segment_id(SESSION, 1),
                    local_time(14, 0),
                    local_time(15, 0)
                )],
                vec![(testkit::line_id(SESSION, ids::WATER, local_time(14, 5)), 1)]
            )
        );
    }

    #[test]
    fn bill_input_skips_what_an_earlier_bill_charged() {
        let run = items_added_after_payment();
        assert_eq!(
            bill_input_parts(&run, local_time(15, 9)),
            (
                Vec::new(),
                vec![(testkit::line_id(SESSION, ids::COFFEE, local_time(15, 5)), 1)]
            )
        );
    }

    #[test]
    fn bill_input_takes_the_customer_promotion_and_manual_discount_of_the_session() {
        assert_eq!(
            discounted_session_input(),
            (
                Some(String::from("Khách quen")),
                Some(String::from("Học Sinh")),
                Some(ManualDiscount {
                    game: Some(DiscountValue::Amount(5_000)),
                    product: None,
                    reason: String::from("Khách quen"),
                })
            )
        );
    }

    fn paused_table() -> OpRun {
        let mut run = opened_table();
        run.apply(testkit::pause_table(SESSION, 1, local_time(15, 0)));
        run
    }

    fn transfer_of_session(to_table: &str, new_segment_number: Option<u32>, at: UtcMs) -> Op {
        testkit::transfer_table(&sample_catalog(), SESSION, to_table, new_segment_number, at)
    }

    fn table_moved_to_the_tea_table() -> OpRun {
        let mut run = opened_table();
        run.apply(transfer_of_session(
            ids::TEA_TABLE,
            Some(2),
            local_time(15, 0),
        ));
        run
    }

    fn paused_table_moved_to_the_tea_table() -> OpRun {
        let mut run = paused_table();
        run.apply(transfer_of_session(
            ids::TEA_TABLE,
            None,
            local_time(15, 10),
        ));
        run
    }

    fn table_moved_onto_a_busy_table() -> OpRun {
        let mut run = opened_table();
        let busy =
            testkit::open_table(&run.catalog, OTHER_SESSION, ids::TABLE_2, local_time(14, 3));
        run.apply(busy);
        run.apply(transfer_of_session(
            ids::TABLE_2,
            Some(2),
            local_time(15, 0),
        ));
        run
    }

    fn paid_table_after_moving_to_the_tea_table() -> OpRun {
        let mut run = table_moved_to_the_tea_table();
        run.pay(local_time(16, 0));
        run
    }

    fn change_start_of(segment_number: u32, new_start: UtcMs, at: UtcMs) -> Op {
        Op::ChangeStart(ChangeStart {
            session_id: Id::from(SESSION),
            segment_id: testkit::segment_id(SESSION, segment_number),
            new_start,
            at,
        })
    }

    fn delete_segment_of(segment_number: u32, at: UtcMs) -> Op {
        Op::DeleteSegment(DeleteSegment {
            session_id: Id::from(SESSION),
            segment_id: testkit::segment_id(SESSION, segment_number),
            at,
        })
    }

    fn set_discounts_of(
        customer_id: Option<&str>,
        promotion_id: Option<&str>,
        manual: Option<ManualDiscount>,
    ) -> Op {
        Op::SetDiscounts(SetDiscounts {
            session_id: Id::from(SESSION),
            customer_id: customer_id.map(Id::from),
            promotion_id: promotion_id.map(Id::from),
            manual,
            at: local_time(14, 30),
        })
    }

    fn manual_game_discount(reason: &str) -> ManualDiscount {
        ManualDiscount {
            game: Some(DiscountValue::Amount(5_000)),
            product: None,
            reason: reason.to_owned(),
        }
    }

    fn stopped_table_with_earlier_start() -> OpRun {
        let mut run = stopped_table();
        run.apply(change_start_of(1, local_time(13, 30), local_time(15, 5)));
        run
    }

    fn table_with_a_deleted_running_line() -> OpRun {
        let mut run = opened_table();
        run.apply(delete_segment_of(1, local_time(14, 10)));
        run
    }

    fn table_with_a_deleted_line_after_a_resume() -> OpRun {
        let mut run = resumed_table();
        run.apply(delete_segment_of(1, local_time(15, 20)));
        run
    }

    fn table_with_a_customer_and_a_manual_discount() -> OpRun {
        let mut run = opened_table();
        run.catalog.customers.push(regular_customer());
        run.apply(set_discounts_of(
            Some("cust-1"),
            None,
            Some(manual_game_discount("  Khách quen  ")),
        ));
        run
    }

    fn table_after_clearing_the_discounts() -> OpRun {
        let mut run = table_with_a_customer_and_a_manual_discount();
        run.apply(set_discounts_of(None, None, None));
        run
    }

    fn segment_lines(session: &Session) -> Vec<(Id, Option<UtcMs>, bool)> {
        session
            .segments
            .iter()
            .map(|segment| (segment.table_id.clone(), segment.end_at, segment.deleted))
            .collect()
    }

    fn play_line_charges(run: &OpRun, at: UtcMs) -> Vec<(Id, u32, i64)> {
        compute_bill(&run.session(SESSION).bill_input(&run.catalog, at))
            .play_lines
            .iter()
            .map(|line| (line.segment_id.clone(), line.minutes, line.raw))
            .collect()
    }

    #[test]
    fn pause_table_ends_the_segment_but_keeps_the_table_playing() {
        let run = paused_table();
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.status, SessionStatus::Paused);
        assert_eq!(segment_ends(session), vec![Some(local_time(15, 0))]);
        assert_eq!(session.segments[0].stopped_by, Some(Id::from(ids::CASHIER)));
        assert_eq!(run.state.open_sessions_of(&Id::from(ids::TABLE_1)).len(), 1);
    }

    #[test]
    fn resuming_a_paused_table_opens_a_new_segment_and_runs_again() {
        let mut run = paused_table();
        run.apply(resume(SESSION, 2, local_time(15, 10)));
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.status, SessionStatus::Running);
        assert_eq!(segment_ends(session), vec![Some(local_time(15, 0)), None]);
        assert_eq!(session.segments[1].start_at, local_time(15, 10));
    }

    #[test]
    fn stopping_a_paused_table_awaits_payment_and_keeps_the_pause_time() {
        let mut run = paused_table();
        run.apply(testkit::stop_table(SESSION, 1, local_time(15, 30)));
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.status, SessionStatus::AwaitingPayment);
        assert_eq!(segment_ends(session), vec![Some(local_time(15, 0))]);
    }

    #[test]
    fn pausing_a_stopped_table_keeps_it_awaiting_payment_and_flags_it() {
        let mut run = stopped_table();
        run.apply(testkit::pause_table(SESSION, 1, local_time(15, 5)));
        assert_eq!(run.last_result(), applied(vec![Flag::DuplicateStop]));
        assert_eq!(run.session(SESSION).status, SessionStatus::AwaitingPayment);
        assert_eq!(
            segment_ends(run.session(SESSION)),
            vec![Some(local_time(15, 0))]
        );
    }

    #[test]
    fn a_paused_table_pays_for_the_time_before_the_pause_only() {
        let mut run = paused_table();
        run.pay(local_time(16, 0));
        assert_eq!(
            run.bill_at(local_time(16, 0)).draft.play_lines[0].minutes,
            60
        );
        assert_eq!(run.session(SESSION).status, SessionStatus::Paid);
    }

    #[test]
    fn transferring_a_running_table_closes_the_line_and_opens_one_at_the_new_rate() {
        let run = table_moved_to_the_tea_table();
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.table_id, Id::from(ids::TEA_TABLE));
        assert_eq!(session.status, SessionStatus::Running);
        assert_eq!(
            segment_lines(session),
            vec![
                (Id::from(ids::TABLE_1), Some(local_time(15, 0)), false),
                (Id::from(ids::TEA_TABLE), None, false)
            ]
        );
        assert_eq!(session.segments[1].start_at, local_time(15, 0));
        assert_eq!(session.segments[1].rate.base_per_minute, 1);
        assert_eq!(session.segments[1].started_by, Id::from(ids::CASHIER));
    }

    #[test]
    fn transferring_a_paused_table_only_changes_its_table() {
        let run = paused_table_moved_to_the_tea_table();
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.table_id, Id::from(ids::TEA_TABLE));
        assert_eq!(session.status, SessionStatus::Paused);
        assert_eq!(
            segment_lines(session),
            vec![(Id::from(ids::TABLE_1), Some(local_time(15, 0)), false)]
        );
    }

    #[test]
    fn resuming_after_a_transfer_plays_on_the_new_table_at_its_rate() {
        let mut run = paused_table_moved_to_the_tea_table();
        let op = Op::ResumeTable(ResumeTable {
            session_id: Id::from(SESSION),
            segment_id: testkit::segment_id(SESSION, 2),
            rate: testkit::rate_of(&run.catalog, ids::TEA_TABLE),
            at: local_time(15, 20),
        });
        run.apply(op);
        let segment = &run.session(SESSION).segments[1];
        assert_eq!(segment.table_id, Id::from(ids::TEA_TABLE));
        assert_eq!(segment.rate.base_per_minute, 1);
    }

    #[test]
    fn transferring_onto_a_table_with_another_open_session_still_moves_and_flags_it() {
        let run = table_moved_onto_a_busy_table();
        assert_eq!(run.last_result(), applied(vec![Flag::TableHasOtherSession]));
        assert_eq!(run.session(SESSION).table_id, Id::from(ids::TABLE_2));
        assert_eq!(run.state.open_sessions_of(&Id::from(ids::TABLE_2)).len(), 2);
        assert_eq!(
            flag_notes(run.session(SESSION)),
            vec![(Flag::TableHasOtherSession, String::from("dev-a-3"))]
        );
    }

    #[test]
    fn transferring_to_the_table_the_session_is_already_on_adds_no_line() {
        let mut run = opened_table();
        run.apply(transfer_of_session(
            ids::TABLE_1,
            Some(2),
            local_time(15, 0),
        ));
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.table_id, Id::from(ids::TABLE_1));
        assert_eq!(segment_ends(session), vec![None]);
    }

    #[test]
    fn transferring_a_running_table_without_a_rate_fails_and_changes_nothing() {
        assert_eq!(
            error_of(
                opened_table,
                transfer_of_session(ids::TEA_TABLE, None, local_time(15, 0))
            ),
            (Err(OpError::MissingRate), true)
        );
    }

    #[test]
    fn a_transfer_of_a_missing_session_fails_and_changes_nothing() {
        assert_eq!(
            error_of(
                OpRun::new,
                transfer_of_session(ids::TEA_TABLE, Some(2), local_time(15, 0))
            ),
            (Err(OpError::UnknownSession), true)
        );
    }

    #[test]
    fn paying_after_a_transfer_charges_each_line_at_its_own_table_rate() {
        let run = paid_table_after_moving_to_the_tea_table();
        let bill = run.bill_at(local_time(16, 0));
        assert_eq!(
            bill.draft
                .play_lines
                .iter()
                .map(|line| (line.segment_id.clone(), line.minutes, line.raw))
                .collect::<Vec<_>>(),
            vec![
                (
                    testkit::segment_id(SESSION, 1),
                    60,
                    60 * testkit::TABLE_PRICE
                ),
                (testkit::segment_id(SESSION, 2), 60, 60)
            ]
        );
        assert_eq!(bill.table_id, Id::from(ids::TEA_TABLE));
        assert_eq!(run.session(SESSION).status, SessionStatus::Paid);
    }

    #[test]
    fn change_start_moves_the_start_of_a_stopped_line() {
        let run = stopped_table_with_earlier_start();
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(
            run.session(SESSION).segments[0].start_at,
            local_time(13, 30)
        );
        assert_eq!(
            play_line_charges(&run, local_time(16, 0)),
            vec![(
                testkit::segment_id(SESSION, 1),
                90,
                90 * testkit::TABLE_PRICE
            )]
        );
    }

    #[test]
    fn change_start_moves_the_start_of_a_running_line_but_not_into_the_future() {
        let mut run = opened_table();
        run.apply(change_start_of(1, local_time(14, 20), local_time(14, 30)));
        assert_eq!(
            run.session(SESSION).segments[0].start_at,
            local_time(14, 20)
        );
        assert_eq!(
            error_of(
                opened_table,
                change_start_of(1, local_time(14, 40), local_time(14, 30))
            ),
            (Err(OpError::BadTime), true)
        );
    }

    #[test]
    fn change_start_to_the_end_of_a_stopped_line_or_later_is_a_bad_time() {
        assert_eq!(
            error_of(
                stopped_table,
                change_start_of(1, local_time(15, 0), local_time(15, 5))
            ),
            (Err(OpError::BadTime), true)
        );
        assert_eq!(
            error_of(
                stopped_table,
                change_start_of(1, local_time(15, 30), local_time(15, 35))
            ),
            (Err(OpError::BadTime), true)
        );
    }

    #[test]
    fn a_billed_line_cannot_change_start_or_be_deleted() {
        assert_eq!(
            error_of(
                paid_table,
                change_start_of(1, local_time(13, 0), local_time(15, 5))
            ),
            (Err(OpError::AlreadyBilled), true)
        );
        assert_eq!(
            error_of(paid_table, delete_segment_of(1, local_time(15, 5))),
            (Err(OpError::AlreadyBilled), true)
        );
    }

    #[test]
    fn change_start_and_delete_of_a_missing_line_fail_and_change_nothing() {
        assert_eq!(
            error_of(
                opened_table,
                change_start_of(7, local_time(13, 0), local_time(14, 5))
            ),
            (Err(OpError::UnknownSegment), true)
        );
        assert_eq!(
            error_of(opened_table, delete_segment_of(7, local_time(14, 5))),
            (Err(OpError::UnknownSegment), true)
        );
        assert_eq!(
            error_of(OpRun::new, delete_segment_of(1, local_time(14, 5))),
            (Err(OpError::UnknownSession), true)
        );
    }

    #[test]
    fn delete_segment_hides_the_line_from_the_bill_and_stops_the_running_table() {
        let run = table_with_a_deleted_running_line();
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(
            segment_lines(run.session(SESSION)),
            vec![(Id::from(ids::TABLE_1), None, true)]
        );
        assert_eq!(run.session(SESSION).status, SessionStatus::AwaitingPayment);
        assert_eq!(play_line_charges(&run, local_time(15, 0)), Vec::new());
    }

    #[test]
    fn deleting_an_old_line_keeps_the_running_one_playing() {
        let run = table_with_a_deleted_line_after_a_resume();
        assert_eq!(run.session(SESSION).status, SessionStatus::Running);
        assert_eq!(
            play_line_charges(&run, local_time(16, 0)),
            vec![(
                testkit::segment_id(SESSION, 2),
                50,
                50 * testkit::TABLE_PRICE
            )]
        );
    }

    #[test]
    fn set_discounts_keeps_the_customer_promotion_and_a_trimmed_manual_discount() {
        let mut run = table_with_a_customer_and_a_manual_discount();
        run.apply(set_discounts_of(
            Some("cust-1"),
            Some(ids::STUDENT_PROMOTION),
            Some(manual_game_discount("Khách quen")),
        ));
        let session = run.session(SESSION);
        assert_eq!(run.last_result(), applied(Vec::new()));
        assert_eq!(session.customer_id, Some(Id::from("cust-1")));
        assert_eq!(session.promotion_id, Some(Id::from(ids::STUDENT_PROMOTION)));
        assert_eq!(session.manual, Some(manual_game_discount("Khách quen")));
    }

    #[test]
    fn set_discounts_with_none_clears_every_discount() {
        let run = table_after_clearing_the_discounts();
        let session = run.session(SESSION);
        assert_eq!(
            (&session.customer_id, &session.promotion_id, &session.manual),
            (&None, &None, &None)
        );
    }

    #[test]
    fn set_discounts_without_a_reason_or_a_session_fails_and_changes_nothing() {
        assert_eq!(
            error_of(
                opened_table,
                set_discounts_of(None, None, Some(manual_game_discount("  ")))
            ),
            (Err(OpError::MissingReason), true)
        );
        assert_eq!(
            error_of(OpRun::new, set_discounts_of(None, None, None)),
            (Err(OpError::UnknownSession), true)
        );
    }

    #[test]
    fn the_discounts_a_session_was_given_lower_its_bill() {
        let run = table_with_a_customer_and_a_manual_discount();
        let draft = compute_bill(
            &run.session(SESSION)
                .bill_input(&run.catalog, local_time(15, 0)),
        );
        assert_eq!(draft.total_game, 56_000);
        assert_eq!(draft.discount_game, 5_600 + 5_000);
        assert_eq!(draft.total, 45_000);
    }

    #[test]
    fn a_payment_keeps_the_customer_and_promotion_the_session_was_given() {
        let mut run = table_with_a_customer_and_a_manual_discount();
        run.pay(local_time(15, 0));
        assert_eq!(
            run.bill_at(local_time(15, 0)).customer_id,
            Some(Id::from("cust-1"))
        );
    }

    #[test]
    fn flags_and_statuses_serialize_in_snake_case() {
        assert_eq!(
            json_text(&Flag::TableHasOtherSession),
            "\"table_has_other_session\""
        );
        assert_eq!(json_text(&Flag::DuplicateReturn), "\"duplicate_return\"");
        assert_eq!(
            json_text(&SessionStatus::AwaitingPayment),
            "\"awaiting_payment\""
        );
    }

    fn bill_numbered(bill_no: Option<i64>) -> Bill {
        let mut run = OpRun::new();
        run.open(SESSION, local_time(14, 0)).pay(local_time(15, 0));
        let mut bill = run.bill_at(local_time(15, 0)).clone();
        bill.bill_no = bill_no;
        bill
    }

    #[test]
    fn a_bill_shows_its_number_once_the_server_gave_one_else_its_provisional_code() {
        assert_eq!(
            [bill_numbered(Some(12)), bill_numbered(None)].map(|bill| describe_bill_number(&bill)),
            [String::from("12"), String::from("ev-a-2")]
        );
    }

    fn paid_at() -> UtcMs {
        local_time(15, 1)
    }

    fn cancel_bill_of(session: &str, bill_paid_at: UtcMs, reason: &str, at: UtcMs) -> Op {
        Op::BillCancelled(BillCancelled {
            session_id: Id::from(session),
            bill_id: testkit::bill_id(SESSION, bill_paid_at),
            reason: reason.to_owned(),
            at,
        })
    }

    fn reopen_bill_of(session: &str, bill_paid_at: UtcMs, reason: &str, at: UtcMs) -> Op {
        Op::BillReopened(BillReopened {
            session_id: Id::from(session),
            bill_id: testkit::bill_id(SESSION, bill_paid_at),
            reason: reason.to_owned(),
            at,
        })
    }

    fn cancel_paid_bill(reason: &str) -> Op {
        cancel_bill_of(SESSION, paid_at(), reason, local_time(15, 30))
    }

    fn reopen_paid_bill(reason: &str) -> Op {
        reopen_bill_of(SESSION, paid_at(), reason, local_time(15, 30))
    }

    fn cancelled_table() -> OpRun {
        let mut run = paid_table();
        run.apply(cancel_paid_bill("  Nhập nhầm  "));
        run
    }

    fn reopened_table() -> OpRun {
        let mut run = paid_table();
        run.apply(reopen_paid_bill("Khách đổi món"));
        run
    }

    fn billed_in_of_parts(session: &Session) -> (Vec<Option<Id>>, Vec<Option<Id>>) {
        (
            session
                .segments
                .iter()
                .map(|segment| segment.billed_in.clone())
                .collect(),
            session
                .lines
                .iter()
                .map(|line| line.billed_in.clone())
                .collect(),
        )
    }

    #[test]
    fn cancelling_a_bill_records_who_why_and_when_and_leaves_the_session_paid() {
        let run = cancelled_table();
        assert_eq!(
            run.last_result(),
            Ok(Applied {
                sessions: vec![Id::from(SESSION)],
                bills: vec![testkit::bill_id(SESSION, paid_at())],
                bookings: Vec::new(),
                flags: Vec::new(),
            })
        );
        assert_eq!(
            run.bill_at(paid_at()).status,
            BillStatus::Cancelled {
                reason: String::from("Nhập nhầm"),
                by: Id::from(ids::CASHIER),
                at: local_time(15, 30),
            }
        );
        assert_eq!(run.session(SESSION).status, SessionStatus::Paid);
        assert_eq!(run.session(SESSION).updated_at, local_time(15, 30));
    }

    #[test]
    fn a_cancelled_bill_cannot_be_cancelled_or_reopened_again() {
        assert_eq!(
            [
                error_of(cancelled_table, cancel_paid_bill("Lần hai")),
                error_of(cancelled_table, reopen_paid_bill("Lần hai")),
            ],
            [
                (Err(OpError::AlreadyCancelled), true),
                (Err(OpError::AlreadyCancelled), true)
            ]
        );
    }

    #[test]
    fn cancelling_without_a_reason_or_for_a_bill_the_session_never_had_fails_and_changes_nothing() {
        assert_eq!(
            [
                error_of(paid_table, cancel_paid_bill("   ")),
                error_of(
                    paid_table,
                    cancel_bill_of(SESSION, local_time(15, 2), "Nhập nhầm", local_time(15, 30))
                ),
                error_of(
                    paid_table,
                    cancel_bill_of(OTHER_SESSION, paid_at(), "Nhập nhầm", local_time(15, 30))
                ),
                error_of(OpRun::new, cancel_paid_bill("Nhập nhầm")),
            ],
            [
                (Err(OpError::MissingReason), true),
                (Err(OpError::UnknownBill), true),
                (Err(OpError::UnknownBill), true),
                (Err(OpError::UnknownBill), true)
            ]
        );
    }

    #[test]
    fn reopening_a_bill_cancels_it_frees_what_it_charged_and_awaits_payment_again() {
        let run = reopened_table();
        let session = run.session(SESSION);
        assert_eq!(
            run.last_result(),
            Ok(Applied {
                sessions: vec![Id::from(SESSION)],
                bills: vec![testkit::bill_id(SESSION, paid_at())],
                bookings: Vec::new(),
                flags: Vec::new(),
            })
        );
        assert_eq!(session.status, SessionStatus::AwaitingPayment);
        assert_eq!(billed_in_of_parts(session), (vec![None], vec![None]));
        assert_eq!(
            run.bill_at(paid_at()).status,
            BillStatus::Cancelled {
                reason: String::from("Khách đổi món"),
                by: Id::from(ids::CASHIER),
                at: local_time(15, 30),
            }
        );
    }

    #[test]
    fn a_reopened_table_pays_again_into_a_new_bill_with_the_same_charges() {
        let mut run = reopened_table();
        run.pay(local_time(15, 40));
        let (first, second) = (run.bill_at(paid_at()), run.bill_at(local_time(15, 40)));
        assert_eq!(second.status, BillStatus::Paid);
        assert_eq!(
            (&second.draft.item_lines, second.draft.total),
            (&first.draft.item_lines, first.draft.total)
        );
        assert_eq!(run.session(SESSION).status, SessionStatus::Paid);
        assert_eq!(run.session(SESSION).bill_ids.len(), 2);
    }

    #[test]
    fn reopening_the_bill_of_a_table_that_plays_again_keeps_it_running() {
        let mut run = paid_table();
        run.apply(resume(SESSION, 2, local_time(15, 5)))
            .apply(reopen_paid_bill("Khách đổi món"));
        assert_eq!(run.session(SESSION).status, SessionStatus::Running);
    }

    #[test]
    fn reopening_a_bill_of_a_session_the_state_does_not_hold_fails_and_changes_nothing() {
        let mut run = paid_table();
        run.state.sessions.clear();
        let before = run.state.clone();
        run.apply(reopen_paid_bill("Khách đổi món"));
        assert_eq!(
            (run.last_result(), run.state == before),
            (Err(OpError::UnknownSession), true)
        );
    }

    #[test]
    fn op_errors_read_in_english() {
        assert_eq!(
            [
                OpError::UnknownSession,
                OpError::UnknownSegment,
                OpError::UnknownLine,
                OpError::BadQuantity,
                OpError::BadTime,
                OpError::AlreadyBilled,
                OpError::MissingReason,
                OpError::MissingRate,
                OpError::UnknownBill,
                OpError::AlreadyCancelled
            ]
            .map(|error| error.to_string()),
            [
                "unknown session",
                "unknown time segment",
                "unknown order line",
                "bad quantity",
                "bad time",
                "time segment already billed",
                "missing reason",
                "missing rate card",
                "unknown bill",
                "bill already cancelled"
            ]
        );
    }
}
