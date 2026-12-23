use serde::{Deserialize, Serialize};

use crate::catalog::describe_percent_problem;
use crate::ids::{Id, UtcMs};
use crate::list::QueryString;
use crate::ops::{
    BookingApprove, BookingArrive, BookingCancel, BookingCreate, BookingReject, BookingReschedule,
    OpEnvelope,
};
use crate::state::{Applied, Flag, FlagNote, OpError, SalesState};

pub const MAX_BOOKING_MINUTES: u32 = 10_080;
pub const MAX_BOOKING_DAYS_AHEAD: u32 = 365;
pub const MAX_PENDING_BOOKINGS: u32 = 100;
const MS_PER_MINUTE: i64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookingStatus {
    Pending,
    Held,
    Rejected,
    Arrived,
    Cancelled,
}

impl BookingStatus {
    pub fn is_final(self) -> bool {
        matches!(
            self,
            BookingStatus::Rejected | BookingStatus::Arrived | BookingStatus::Cancelled
        )
    }

    pub fn key(self) -> &'static str {
        match self {
            BookingStatus::Pending => "pending",
            BookingStatus::Held => "held",
            BookingStatus::Rejected => "rejected",
            BookingStatus::Arrived => "arrived",
            BookingStatus::Cancelled => "cancelled",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BookingStatus::Pending => "Chờ duyệt",
            BookingStatus::Held => "Đang giữ",
            BookingStatus::Rejected => "Từ chối",
            BookingStatus::Arrived => "Đã tới",
            BookingStatus::Cancelled => "Đã hủy",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Booking {
    pub id: Id,
    pub customer_name: String,
    pub phone: String,
    pub party_size: u16,
    pub table_type_id: Option<Id>,
    pub table_id: Option<Id>,
    pub start_at: UtcMs,
    pub end_at: UtcMs,
    pub hold_until: UtcMs,
    pub note: String,
    pub status: BookingStatus,
    pub created_by: Id,
    pub session_id: Option<Id>,
    pub updated_at: UtcMs,
    pub flags: Vec<FlagNote>,
}

impl Booking {
    pub fn is_overdue(&self, at: UtcMs) -> bool {
        self.status == BookingStatus::Held && at > self.hold_until
    }

    pub fn overlaps(&self, other: &Booking) -> bool {
        self.start_at < other.end_at && other.start_at < self.end_at
    }

    pub(crate) fn note_flags(&mut self, flags: &[Flag], op_id: &Id) {
        FlagNote::note_all(&mut self.flags, flags, op_id);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookingSettings {
    #[serde(alias = "Enabled")]
    pub enabled: bool,
    #[serde(alias = "Hold_Minutes")]
    pub hold_minutes: u32,
    #[serde(alias = "Max_Days_Ahead")]
    pub max_days_ahead: u32,
    #[serde(alias = "Min_Lead_Minutes")]
    pub min_lead_minutes: u32,
    #[serde(alias = "Cancel_Before_Minutes")]
    pub cancel_before_minutes: u32,
    #[serde(alias = "Max_Pending")]
    pub max_pending: u32,
    #[serde(alias = "Default_Minutes")]
    pub default_minutes: u32,
    #[serde(alias = "Auto_Approve")]
    pub auto_approve: bool,
    #[serde(alias = "Auto_Minutes")]
    pub auto_minutes: u32,
    #[serde(alias = "Auto_Max_Percent")]
    pub auto_max_percent: u32,
    #[serde(alias = "Warn_Minutes")]
    pub warn_minutes: u32,
}

impl Default for BookingSettings {
    fn default() -> BookingSettings {
        BookingSettings {
            enabled: false,
            hold_minutes: 15,
            max_days_ahead: 7,
            min_lead_minutes: 30,
            cancel_before_minutes: 60,
            max_pending: 3,
            default_minutes: 60,
            auto_approve: false,
            auto_minutes: 5,
            auto_max_percent: 80,
            warn_minutes: 30,
        }
    }
}

impl BookingSettings {
    pub fn warn_ms(&self) -> i64 {
        i64::from(self.warn_minutes) * MS_PER_MINUTE
    }

    pub fn describe_problem(&self) -> Option<String> {
        let minute_fields = [
            (self.hold_minutes, "Thời gian giữ bàn"),
            (self.min_lead_minutes, "Thời gian đặt trước tối thiểu"),
            (
                self.cancel_before_minutes,
                "Thời gian được hủy trước giờ chơi",
            ),
            (self.auto_minutes, "Thời gian tự duyệt"),
            (self.warn_minutes, "Thời gian cảnh báo trước giờ đặt"),
        ];
        let minutes_problem = minute_fields
            .into_iter()
            .find(|(minutes, _)| *minutes > MAX_BOOKING_MINUTES)
            .map(|(_, label)| format!("{label} tối đa {MAX_BOOKING_MINUTES} phút"));
        minutes_problem
            .or_else(|| self.describe_length_problem())
            .or_else(|| {
                (self.max_days_ahead > MAX_BOOKING_DAYS_AHEAD)
                    .then(|| format!("Số ngày đặt trước tối đa {MAX_BOOKING_DAYS_AHEAD} ngày"))
            })
            .or_else(|| {
                (self.max_pending > MAX_PENDING_BOOKINGS)
                    .then(|| format!("Số lượt chờ duyệt tối đa {MAX_PENDING_BOOKINGS} lượt"))
            })
            .or_else(|| describe_percent_problem("Tỷ lệ bàn được tự duyệt", self.auto_max_percent))
    }

    fn describe_length_problem(&self) -> Option<String> {
        (!(1..=MAX_BOOKING_MINUTES).contains(&self.default_minutes))
            .then(|| format!("Thời lượng mặc định phải từ 1 đến {MAX_BOOKING_MINUTES} phút"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BookingQuery {
    pub from: Option<UtcMs>,
    pub to: Option<UtcMs>,
    pub status: Option<BookingStatus>,
}

impl BookingQuery {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add_some("from", self.from.map(|at| at.0))
            .add_some("to", self.to.map(|at| at.0))
            .add_some("status", self.status.map(BookingStatus::key))
            .render()
    }
}

impl SalesState {
    pub fn held_for_table(&self, table_id: &Id, at: UtcMs, warn_ms: i64) -> Vec<&Booking> {
        let mut held: Vec<&Booking> = self
            .bookings
            .values()
            .filter(|booking| {
                booking.status == BookingStatus::Held
                    && booking.table_id.as_ref() == Some(table_id)
                    && booking.start_at.0 - warn_ms <= at.0
                    && at <= booking.hold_until
            })
            .collect();
        held.sort_by_key(|booking| booking.start_at);
        held
    }

    pub(crate) fn create_booking(
        &mut self,
        env: &OpEnvelope,
        op: &BookingCreate,
    ) -> Result<Applied, OpError> {
        let mut applied = Applied::for_booking(&op.booking_id);
        if self.bookings.contains_key(&op.booking_id) {
            return Ok(applied);
        }
        let customer_name = op.customer_name.trim();
        if customer_name.is_empty() {
            return Err(OpError::MissingName);
        }
        if op.party_size == 0 {
            return Err(OpError::BadQuantity);
        }
        if op.end_at <= op.start_at {
            return Err(OpError::BadTime);
        }
        let booking = Booking {
            id: op.booking_id.clone(),
            customer_name: customer_name.to_owned(),
            phone: op.phone.trim().to_owned(),
            party_size: op.party_size,
            table_type_id: op.table_type_id.clone(),
            table_id: op.table_id.clone(),
            start_at: op.start_at,
            end_at: op.end_at,
            hold_until: op.hold_until,
            note: op.note.trim().to_owned(),
            status: if op.held {
                BookingStatus::Held
            } else {
                BookingStatus::Pending
            },
            created_by: env.actor_id.clone(),
            session_id: None,
            updated_at: op.at,
            flags: Vec::new(),
        };
        if self.is_double_held(&booking) {
            applied.flags.push(Flag::BookingConflict);
        }
        self.bookings.insert(op.booking_id.clone(), booking);
        Ok(applied)
    }

    pub(crate) fn approve_booking(&mut self, op: &BookingApprove) -> Result<Applied, OpError> {
        let mut applied = Applied::for_booking(&op.booking_id);
        let booking = self.find_booking_mut(&op.booking_id)?;
        match booking.status {
            BookingStatus::Pending => {
                booking.status = BookingStatus::Held;
                if let Some(table_id) = &op.table_id {
                    booking.table_id = Some(table_id.clone());
                }
            }
            BookingStatus::Held => return Ok(applied),
            BookingStatus::Rejected | BookingStatus::Cancelled | BookingStatus::Arrived => {
                applied.flags.push(Flag::BookingConflict);
                return Ok(applied);
            }
        }
        self.note_double_hold(&op.booking_id, &mut applied);
        Ok(applied)
    }

    pub(crate) fn reject_booking(&mut self, op: &BookingReject) -> Result<Applied, OpError> {
        if op.reason.trim().is_empty() {
            return Err(OpError::MissingReason);
        }
        let mut applied = Applied::for_booking(&op.booking_id);
        let booking = self.find_booking_mut(&op.booking_id)?;
        match booking.status {
            BookingStatus::Pending => booking.status = BookingStatus::Rejected,
            BookingStatus::Rejected => {}
            BookingStatus::Held | BookingStatus::Cancelled | BookingStatus::Arrived => {
                applied.flags.push(Flag::BookingConflict);
            }
        }
        Ok(applied)
    }

    pub(crate) fn reschedule_booking(
        &mut self,
        op: &BookingReschedule,
    ) -> Result<Applied, OpError> {
        if op.end_at <= op.start_at {
            return Err(OpError::BadTime);
        }
        let mut applied = Applied::for_booking(&op.booking_id);
        let booking = self.find_booking_mut(&op.booking_id)?;
        if booking.status.is_final() {
            applied.flags.push(Flag::BookingConflict);
            return Ok(applied);
        }
        booking.start_at = op.start_at;
        booking.end_at = op.end_at;
        booking.hold_until = op.hold_until;
        if let Some(table_id) = &op.table_id {
            booking.table_id = Some(table_id.clone());
        }
        self.note_double_hold(&op.booking_id, &mut applied);
        Ok(applied)
    }

    pub(crate) fn mark_booking_arrived(&mut self, op: &BookingArrive) -> Result<Applied, OpError> {
        let mut applied = Applied::for_booking(&op.booking_id);
        let booking = self.find_booking_mut(&op.booking_id)?;
        match booking.status {
            BookingStatus::Pending | BookingStatus::Held => booking.status = BookingStatus::Arrived,
            BookingStatus::Rejected | BookingStatus::Cancelled => {
                booking.status = BookingStatus::Arrived;
                applied.flags.push(Flag::BookingConflict);
            }
            BookingStatus::Arrived => {}
        }
        if booking.session_id.is_none() {
            booking.session_id = op.session_id.clone();
        }
        Ok(applied)
    }

    pub(crate) fn cancel_booking(&mut self, op: &BookingCancel) -> Result<Applied, OpError> {
        if op.reason.trim().is_empty() {
            return Err(OpError::MissingReason);
        }
        let mut applied = Applied::for_booking(&op.booking_id);
        let booking = self.find_booking_mut(&op.booking_id)?;
        match booking.status {
            BookingStatus::Pending | BookingStatus::Held => {
                booking.status = BookingStatus::Cancelled;
            }
            BookingStatus::Cancelled => {}
            BookingStatus::Rejected | BookingStatus::Arrived => {
                applied.flags.push(Flag::BookingConflict);
            }
        }
        Ok(applied)
    }

    fn find_booking_mut(&mut self, booking_id: &Id) -> Result<&mut Booking, OpError> {
        self.bookings
            .get_mut(booking_id)
            .ok_or(OpError::UnknownBooking)
    }

    fn is_double_held(&self, booking: &Booking) -> bool {
        booking.status == BookingStatus::Held
            && booking.table_id.is_some()
            && self.bookings.values().any(|other| {
                other.id != booking.id
                    && other.status == BookingStatus::Held
                    && other.table_id == booking.table_id
                    && other.overlaps(booking)
            })
    }

    fn note_double_hold(&self, booking_id: &Id, applied: &mut Applied) {
        if self
            .bookings
            .get(booking_id)
            .is_some_and(|booking| self.is_double_held(booking))
        {
            applied.flags.push(Flag::BookingConflict);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ops::Op;
    use crate::testkit::{self, ids, local_time};

    const BOOKING: &str = "bk-1";
    const OTHER_BOOKING: &str = "bk-2";
    const DEVICE_B: &str = "dev-b";

    struct Run {
        state: SalesState,
        next_seq: u64,
    }

    impl Run {
        fn new() -> Run {
            Run {
                state: SalesState::default(),
                next_seq: 1,
            }
        }

        fn apply_from(&mut self, device: &str, op: Op) -> Result<Applied, OpError> {
            let env = testkit::env(device, self.next_seq, ids::CASHIER, op);
            self.next_seq += 1;
            self.state.apply(&env, &testkit::sample_catalog())
        }

        fn apply(&mut self, op: Op) -> Applied {
            self.apply_from(testkit::DEVICE, op).unwrap()
        }

        fn booking(&self, id: &str) -> &Booking {
            &self.state.bookings[&Id::from(id)]
        }

        fn status(&self, id: &str) -> BookingStatus {
            self.booking(id).status
        }
    }

    fn create_op(id: &str, table: Option<&str>, from: (u16, u16), to: (u16, u16)) -> BookingCreate {
        BookingCreate {
            booking_id: Id::from(id),
            customer_name: String::from(" Anh Nam "),
            phone: String::from(" 0912345678 "),
            party_size: 4,
            table_type_id: Some(Id::from(ids::POOL_TYPE)),
            table_id: table.map(Id::from),
            start_at: local_time(from.0, from.1),
            end_at: local_time(to.0, to.1),
            hold_until: local_time(from.0, from.1).plus_minutes(15),
            note: String::from(" gần cửa sổ "),
            held: true,
            at: local_time(9, 0),
        }
    }

    fn held_on(id: &str, table: &str, from: (u16, u16), to: (u16, u16)) -> Op {
        Op::BookingCreate(create_op(id, Some(table), from, to))
    }

    fn pending(id: &str) -> Op {
        Op::BookingCreate(BookingCreate {
            held: false,
            ..create_op(id, None, (19, 0), (20, 0))
        })
    }

    fn approve(id: &str, table: Option<&str>) -> Op {
        Op::BookingApprove(BookingApprove {
            booking_id: Id::from(id),
            table_id: table.map(Id::from),
            at: local_time(9, 5),
        })
    }

    fn reject(id: &str, reason: &str) -> Op {
        Op::BookingReject(BookingReject {
            booking_id: Id::from(id),
            reason: String::from(reason),
            at: local_time(9, 6),
        })
    }

    fn cancel(id: &str, reason: &str) -> Op {
        Op::BookingCancel(BookingCancel {
            booking_id: Id::from(id),
            reason: String::from(reason),
            at: local_time(9, 7),
        })
    }

    fn reschedule(id: &str, table: Option<&str>, from: (u16, u16), to: (u16, u16)) -> Op {
        Op::BookingReschedule(BookingReschedule {
            booking_id: Id::from(id),
            table_id: table.map(Id::from),
            start_at: local_time(from.0, from.1),
            end_at: local_time(to.0, to.1),
            hold_until: local_time(from.0, from.1).plus_minutes(15),
            at: local_time(9, 8),
        })
    }

    fn arrive(id: &str, session: Option<&str>) -> Op {
        Op::BookingArrive(BookingArrive {
            booking_id: Id::from(id),
            session_id: session.map(Id::from),
            at: local_time(9, 9),
        })
    }

    fn flags_of(applied: &Applied) -> Vec<Flag> {
        applied.flags.clone()
    }

    #[test]
    fn creating_a_held_booking_keeps_the_trimmed_details_and_who_made_it() {
        let mut run = Run::new();
        let applied = run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        assert_eq!(applied.bookings, vec![Id::from(BOOKING)]);
        assert_eq!(applied.flags, Vec::<Flag>::new());
        assert_eq!(
            run.booking(BOOKING),
            &Booking {
                id: Id::from(BOOKING),
                customer_name: String::from("Anh Nam"),
                phone: String::from("0912345678"),
                party_size: 4,
                table_type_id: Some(Id::from(ids::POOL_TYPE)),
                table_id: Some(Id::from(ids::TABLE_1)),
                start_at: local_time(19, 0),
                end_at: local_time(20, 0),
                hold_until: local_time(19, 15),
                note: String::from("gần cửa sổ"),
                status: BookingStatus::Held,
                created_by: Id::from(ids::CASHIER),
                session_id: None,
                updated_at: local_time(9, 0),
                flags: Vec::new(),
            }
        );
    }

    #[test]
    fn a_booking_not_asked_to_be_held_waits_for_approval() {
        let mut run = Run::new();
        run.apply(pending(BOOKING));
        assert_eq!(run.status(BOOKING), BookingStatus::Pending);
    }

    #[test]
    fn creating_the_same_booking_twice_keeps_one_booking_and_raises_nothing() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        let again = run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        assert_eq!(
            (run.state.bookings.len(), flags_of(&again)),
            (1, Vec::new())
        );
        assert_eq!(run.booking(BOOKING).flags, Vec::new());
    }

    #[test]
    fn a_booking_needs_a_name_people_and_an_end_after_its_start() {
        let named = |name: &str| BookingCreate {
            customer_name: String::from(name),
            ..create_op(BOOKING, None, (19, 0), (20, 0))
        };
        let mut run = Run::new();
        let results = [
            run.apply_from(testkit::DEVICE, Op::BookingCreate(named("  "))),
            run.apply_from(
                testkit::DEVICE,
                Op::BookingCreate(BookingCreate {
                    party_size: 0,
                    ..named("Nam")
                }),
            ),
            run.apply_from(
                testkit::DEVICE,
                Op::BookingCreate(BookingCreate {
                    end_at: local_time(19, 0),
                    ..named("Nam")
                }),
            ),
        ]
        .map(|result| result.err());
        assert_eq!(
            results,
            [
                Some(OpError::MissingName),
                Some(OpError::BadQuantity),
                Some(OpError::BadTime)
            ]
        );
        assert!(run.state.bookings.is_empty());
    }

    #[test]
    fn two_held_bookings_overlapping_on_one_table_raise_the_conflict_on_the_later_one() {
        let mut run = Run::new();
        let first = run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        let second = run.apply(held_on(OTHER_BOOKING, ids::TABLE_1, (19, 30), (20, 30)));
        assert_eq!(
            (flags_of(&first), flags_of(&second)),
            (Vec::new(), vec![Flag::BookingConflict])
        );
        assert_eq!(run.booking(BOOKING).flags, Vec::new());
        assert_eq!(run.booking(OTHER_BOOKING).flags.len(), 1);
        assert_eq!(
            run.booking(OTHER_BOOKING).flags[0].flag,
            Flag::BookingConflict
        );
        assert_eq!(
            [run.status(BOOKING), run.status(OTHER_BOOKING)],
            [BookingStatus::Held; 2]
        );
    }

    #[test]
    fn bookings_that_only_touch_or_sit_on_other_tables_or_wait_for_approval_do_not_conflict() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        let touching = run.apply(held_on("bk-3", ids::TABLE_1, (20, 0), (21, 0)));
        let other_table = run.apply(held_on("bk-4", ids::TABLE_2, (19, 0), (20, 0)));
        let waiting = run.apply(Op::BookingCreate(BookingCreate {
            held: false,
            ..create_op("bk-5", Some(ids::TABLE_1), (19, 0), (20, 0))
        }));
        assert_eq!(
            [touching, other_table, waiting].map(|applied| applied.flags),
            [Vec::new(), Vec::new(), Vec::new()]
        );
    }

    #[test]
    fn approving_a_waiting_booking_holds_it_on_the_chosen_table_and_checks_for_a_clash() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        run.apply(pending(OTHER_BOOKING));
        let approved = run.apply(approve(OTHER_BOOKING, Some(ids::TABLE_1)));
        assert_eq!(flags_of(&approved), vec![Flag::BookingConflict]);
        assert_eq!(run.status(OTHER_BOOKING), BookingStatus::Held);
        assert_eq!(
            run.booking(OTHER_BOOKING).table_id,
            Some(Id::from(ids::TABLE_1))
        );
        let approved_again = run.apply(approve(OTHER_BOOKING, None));
        assert_eq!(flags_of(&approved_again), Vec::new());
    }

    #[test]
    fn rejecting_or_cancelling_asks_for_a_reason_and_changes_a_booking_once() {
        let mut run = Run::new();
        run.apply(pending(BOOKING));
        run.apply(held_on(OTHER_BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        assert_eq!(
            [
                run.apply_from(testkit::DEVICE, reject(BOOKING, " ")).err(),
                run.apply_from(testkit::DEVICE, cancel(OTHER_BOOKING, ""))
                    .err(),
            ],
            [Some(OpError::MissingReason); 2]
        );
        run.apply(reject(BOOKING, "Hết bàn"));
        run.apply(cancel(OTHER_BOOKING, "Khách báo bận"));
        let rejected_again = run.apply(reject(BOOKING, "Hết bàn"));
        let cancelled_again = run.apply(cancel(OTHER_BOOKING, "Khách báo bận"));
        assert_eq!(
            (
                run.status(BOOKING),
                run.status(OTHER_BOOKING),
                flags_of(&rejected_again),
                flags_of(&cancelled_again)
            ),
            (
                BookingStatus::Rejected,
                BookingStatus::Cancelled,
                Vec::new(),
                Vec::new()
            )
        );
    }

    #[test]
    fn rescheduling_moves_the_time_and_table_and_checks_for_a_clash() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        run.apply(held_on(OTHER_BOOKING, ids::TABLE_2, (19, 0), (20, 0)));
        let moved = run.apply(reschedule(
            OTHER_BOOKING,
            Some(ids::TABLE_1),
            (19, 30),
            (20, 30),
        ));
        assert_eq!(flags_of(&moved), vec![Flag::BookingConflict]);
        let kept_table = run.apply(reschedule(OTHER_BOOKING, None, (21, 0), (22, 0)));
        assert_eq!(flags_of(&kept_table), Vec::new());
        assert_eq!(
            (
                run.booking(OTHER_BOOKING).start_at,
                run.booking(OTHER_BOOKING).end_at,
                run.booking(OTHER_BOOKING).hold_until,
                run.booking(OTHER_BOOKING).table_id.clone()
            ),
            (
                local_time(21, 0),
                local_time(22, 0),
                local_time(21, 15),
                Some(Id::from(ids::TABLE_1))
            )
        );
        assert_eq!(
            run.apply_from(
                testkit::DEVICE,
                reschedule(OTHER_BOOKING, None, (22, 0), (21, 0))
            )
            .err(),
            Some(OpError::BadTime)
        );
    }

    #[test]
    fn a_guest_arriving_from_a_held_booking_links_the_session_without_a_flag() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        let arrived = run.apply(arrive(BOOKING, Some("sess-a")));
        assert_eq!(flags_of(&arrived), Vec::new());
        assert_eq!(run.status(BOOKING), BookingStatus::Arrived);
        assert_eq!(run.booking(BOOKING).session_id, Some(Id::from("sess-a")));
        let again = run.apply(arrive(BOOKING, Some("sess-b")));
        assert_eq!(flags_of(&again), Vec::new());
        assert_eq!(run.booking(BOOKING).session_id, Some(Id::from("sess-a")));
    }

    #[test]
    fn a_cancelled_booking_whose_guest_arrives_from_another_device_ends_arrived_with_a_flag() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        run.apply(cancel(BOOKING, "Khách báo bận"));
        let arrived = run.apply_from(DEVICE_B, arrive(BOOKING, None)).unwrap();
        assert_eq!(flags_of(&arrived), vec![Flag::BookingConflict]);
        assert_eq!(run.status(BOOKING), BookingStatus::Arrived);
        assert_eq!(run.booking(BOOKING).flags.len(), 1);
    }

    #[test]
    fn a_change_to_a_booking_already_in_a_final_state_is_flagged_and_changes_nothing() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        run.apply(held_on(OTHER_BOOKING, ids::TABLE_2, (19, 0), (20, 0)));
        run.apply(cancel(BOOKING, "Khách báo bận"));
        run.apply(arrive(OTHER_BOOKING, None));
        let flagged = [
            run.apply(approve(BOOKING, None)),
            run.apply(reschedule(BOOKING, None, (21, 0), (22, 0))),
            run.apply(cancel(OTHER_BOOKING, "Nhầm")),
        ]
        .map(|applied| applied.flags);
        assert_eq!(flagged.to_vec(), vec![vec![Flag::BookingConflict]; 3]);
        assert_eq!(
            (
                run.status(BOOKING),
                run.status(OTHER_BOOKING),
                run.booking(BOOKING).start_at
            ),
            (
                BookingStatus::Cancelled,
                BookingStatus::Arrived,
                local_time(19, 0)
            )
        );
    }

    #[test]
    fn an_op_on_a_booking_the_state_does_not_have_is_an_error() {
        let mut run = Run::new();
        let errors = [
            approve(BOOKING, None),
            reject(BOOKING, "Hết bàn"),
            reschedule(BOOKING, None, (19, 0), (20, 0)),
            arrive(BOOKING, None),
            cancel(BOOKING, "Nhầm"),
        ]
        .map(|op| run.apply_from(testkit::DEVICE, op).err());
        assert_eq!(errors, [Some(OpError::UnknownBooking); 5]);
    }

    #[test]
    fn a_held_table_is_reported_from_the_warning_time_before_the_start_to_the_hold_limit() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        run.apply(pending(OTHER_BOOKING));
        let table = Id::from(ids::TABLE_1);
        let warn_ms = 30 * 60_000;
        let names_at = |at: UtcMs, table: &Id| {
            run.state
                .held_for_table(table, at, warn_ms)
                .iter()
                .map(|booking| booking.id.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            [
                names_at(local_time(18, 29), &table),
                names_at(local_time(18, 30), &table),
                names_at(local_time(19, 15), &table),
                names_at(local_time(19, 16), &table),
                names_at(local_time(19, 0), &Id::from(ids::TABLE_2)),
            ],
            [
                Vec::<String>::new(),
                vec![String::from(BOOKING)],
                vec![String::from(BOOKING)],
                Vec::new(),
                Vec::new()
            ]
        );
    }

    #[test]
    fn a_booking_that_is_not_held_is_never_reported_for_its_table() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        run.apply(cancel(BOOKING, "Khách báo bận"));
        assert_eq!(
            run.state
                .held_for_table(&Id::from(ids::TABLE_1), local_time(19, 0), 0),
            Vec::<&Booking>::new()
        );
    }

    #[test]
    fn a_held_booking_is_overdue_only_after_its_hold_limit() {
        let mut run = Run::new();
        run.apply(held_on(BOOKING, ids::TABLE_1, (19, 0), (20, 0)));
        run.apply(pending(OTHER_BOOKING));
        let held = run.booking(BOOKING);
        let waiting = run.booking(OTHER_BOOKING);
        assert_eq!(
            [
                held.is_overdue(local_time(19, 15)),
                held.is_overdue(local_time(19, 16)),
                waiting.is_overdue(local_time(23, 0)),
            ],
            [false, true, false]
        );
    }

    #[test]
    fn pruning_drops_only_final_bookings_that_ended_before_the_cutoff() {
        let mut run = Run::new();
        run.apply(held_on("old-held", ids::TABLE_1, (10, 0), (11, 0)));
        run.apply(held_on("old-cancelled", ids::TABLE_1, (10, 0), (11, 0)));
        run.apply(cancel("old-cancelled", "Nhầm"));
        run.apply(held_on("new-cancelled", ids::TABLE_2, (19, 0), (20, 0)));
        run.apply(cancel("new-cancelled", "Nhầm"));
        run.state.prune(local_time(12, 0));
        assert_eq!(
            run.state
                .bookings
                .keys()
                .map(Id::to_string)
                .collect::<Vec<_>>(),
            vec![String::from("new-cancelled"), String::from("old-held")]
        );
    }

    #[test]
    fn a_state_saved_before_bookings_existed_reads_back_without_bookings() {
        let state: SalesState = serde_json::from_value(json!({
            "sessions": {},
            "bills": {},
        }))
        .unwrap();
        assert!(state.bookings.is_empty());
    }

    #[test]
    fn a_status_names_itself_the_way_it_is_stored_and_queried() {
        for status in [
            BookingStatus::Pending,
            BookingStatus::Held,
            BookingStatus::Rejected,
            BookingStatus::Arrived,
            BookingStatus::Cancelled,
        ] {
            assert_eq!(serde_json::to_value(status).unwrap(), json!(status.key()));
        }
        assert_eq!(
            [BookingStatus::Pending, BookingStatus::Held].map(BookingStatus::is_final),
            [false, false]
        );
        assert_eq!(
            [
                BookingStatus::Rejected,
                BookingStatus::Arrived,
                BookingStatus::Cancelled
            ]
            .map(BookingStatus::is_final),
            [true, true, true]
        );
    }

    #[test]
    fn settings_read_the_keys_the_shop_config_was_seeded_with() {
        let seeded: BookingSettings = serde_json::from_value(json!({
            "Enabled": true,
            "Hold_Minutes": 20,
            "Max_Days_Ahead": 14,
            "Min_Lead_Minutes": 10,
            "Cancel_Before_Minutes": 45,
            "Max_Pending": 5,
            "Default_Minutes": 90,
            "Auto_Approve": true,
            "Auto_Minutes": 7,
            "Auto_Max_Percent": 60,
            "Warn_Minutes": 25,
        }))
        .unwrap();
        assert_eq!(
            seeded,
            BookingSettings {
                enabled: true,
                hold_minutes: 20,
                max_days_ahead: 14,
                min_lead_minutes: 10,
                cancel_before_minutes: 45,
                max_pending: 5,
                default_minutes: 90,
                auto_approve: true,
                auto_minutes: 7,
                auto_max_percent: 60,
                warn_minutes: 25,
            }
        );
        let saved = serde_json::to_value(&seeded).unwrap();
        assert_eq!(saved["hold_minutes"], json!(20));
        assert_eq!(
            serde_json::from_value::<BookingSettings>(saved).unwrap(),
            seeded
        );
    }

    #[test]
    fn settings_missing_a_key_fall_back_to_the_defaults_of_a_new_shop() {
        let partial: BookingSettings =
            serde_json::from_value(json!({ "hold_minutes": 40 })).unwrap();
        assert_eq!(
            partial,
            BookingSettings {
                hold_minutes: 40,
                ..BookingSettings::default()
            }
        );
        assert_eq!(
            (
                BookingSettings::default().default_minutes,
                BookingSettings::default().hold_minutes,
                BookingSettings::default().max_days_ahead,
                BookingSettings::default().warn_minutes
            ),
            (60, 15, 7, 30)
        );
    }

    #[test]
    fn settings_name_the_first_value_out_of_range() {
        let with = |settings: BookingSettings| settings.describe_problem();
        let base = BookingSettings::default();
        assert_eq!(with(base.clone()), None);
        assert_eq!(
            [
                with(BookingSettings {
                    hold_minutes: MAX_BOOKING_MINUTES + 1,
                    ..base.clone()
                }),
                with(BookingSettings {
                    default_minutes: 0,
                    ..base.clone()
                }),
                with(BookingSettings {
                    max_days_ahead: MAX_BOOKING_DAYS_AHEAD + 1,
                    ..base.clone()
                }),
                with(BookingSettings {
                    max_pending: MAX_PENDING_BOOKINGS + 1,
                    ..base.clone()
                }),
                with(BookingSettings {
                    auto_max_percent: 101,
                    ..base
                }),
            ],
            [
                Some(String::from("Thời gian giữ bàn tối đa 10080 phút")),
                Some(String::from("Thời lượng mặc định phải từ 1 đến 10080 phút")),
                Some(String::from("Số ngày đặt trước tối đa 365 ngày")),
                Some(String::from("Số lượt chờ duyệt tối đa 100 lượt")),
                Some(String::from("Tỷ lệ bàn được tự duyệt phải từ 0 đến 100 %")),
            ]
        );
    }

    #[test]
    fn a_booking_query_lists_only_the_parts_it_has() {
        assert_eq!(BookingQuery::default().to_query(), "");
        assert_eq!(
            BookingQuery {
                from: Some(UtcMs(10)),
                to: Some(UtcMs(20)),
                status: Some(BookingStatus::Held),
            }
            .to_query(),
            "?from=10&to=20&status=held"
        );
    }

    #[test]
    fn the_warning_window_of_the_settings_is_in_milliseconds() {
        assert_eq!(BookingSettings::default().warn_ms(), 1_800_000);
    }
}
