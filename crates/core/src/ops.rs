use serde::{Deserialize, Serialize};

use crate::bill::{BillDraft, ManualDiscount};
use crate::catalog::{Product, TaxGroup};
use crate::ids::{Id, UtcMs};
use crate::money::Vnd;
use crate::perm;
use crate::pricing::RateCard;
use crate::state::Session;

pub const MAX_NOTE_CHARS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpEnvelope {
    pub op_id: Id,
    pub device_id: Id,
    pub device_seq: u64,
    pub actor_id: Id,
    pub client_ts: UtcMs,
    pub op: Op,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Op {
    OpenTable(OpenTable),
    StopTable(StopTable),
    ResumeTable(ResumeTable),
    AddItems(AddItems),
    ReturnItem(ReturnItem),
    PayBill(PayBill),
    PauseTable(PauseTable),
    TransferTable(TransferTable),
    ChangeStart(ChangeStart),
    DeleteSegment(DeleteSegment),
    SetDiscounts(SetDiscounts),
    BillCancelled(BillCancelled),
    BillReopened(BillReopened),
    BookingCreate(BookingCreate),
    BookingApprove(BookingApprove),
    BookingReject(BookingReject),
    BookingReschedule(BookingReschedule),
    BookingArrive(BookingArrive),
    BookingCancel(BookingCancel),
}

pub const SERVER_DEVICE_ID: &str = "server";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTable {
    pub session_id: Id,
    pub segment_id: Id,
    pub table_id: Id,
    pub rate: RateCard,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopTable {
    pub session_id: Id,
    pub segment_id: Id,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeTable {
    pub session_id: Id,
    pub segment_id: Id,
    pub rate: RateCard,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddItems {
    pub session_id: Id,
    pub lines: Vec<NewLine>,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnItem {
    pub session_id: Id,
    pub line_id: Id,
    pub return_id: Id,
    pub qty: i32,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayBill {
    pub session_id: Id,
    pub bill_id: Id,
    pub method: PayMethod,
    pub draft: BillDraft,
    pub provisional_code: String,
    pub print: bool,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseTable {
    pub session_id: Id,
    pub segment_id: Id,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferTable {
    pub session_id: Id,
    pub to_table_id: Id,
    pub new_segment_id: Option<Id>,
    pub rate: Option<RateCard>,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeStart {
    pub session_id: Id,
    pub segment_id: Id,
    pub new_start: UtcMs,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteSegment {
    pub session_id: Id,
    pub segment_id: Id,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetDiscounts {
    pub session_id: Id,
    pub customer_id: Option<Id>,
    pub promotion_id: Option<Id>,
    pub manual: Option<ManualDiscount>,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillCancelled {
    pub session_id: Id,
    pub bill_id: Id,
    pub reason: String,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillReopened {
    pub session_id: Id,
    pub bill_id: Id,
    pub reason: String,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingCreate {
    pub booking_id: Id,
    pub customer_name: String,
    pub phone: String,
    pub party_size: u16,
    pub table_type_id: Option<Id>,
    pub table_id: Option<Id>,
    pub start_at: UtcMs,
    pub end_at: UtcMs,
    pub hold_until: UtcMs,
    pub note: String,
    pub held: bool,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingApprove {
    pub booking_id: Id,
    pub table_id: Option<Id>,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingReject {
    pub booking_id: Id,
    pub reason: String,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingReschedule {
    pub booking_id: Id,
    pub table_id: Option<Id>,
    pub start_at: UtcMs,
    pub end_at: UtcMs,
    pub hold_until: UtcMs,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingArrive {
    pub booking_id: Id,
    pub session_id: Option<Id>,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingCancel {
    pub booking_id: Id,
    pub reason: String,
    pub at: UtcMs,
}

impl SetDiscounts {
    fn required_perms(&self, session: Option<&Session>) -> Vec<&'static str> {
        let changed: Vec<&'static str> = [
            (
                self.customer_id.as_ref()
                    != session.and_then(|session| session.customer_id.as_ref()),
                perm::BANHANG_GANKHACH,
            ),
            (
                self.promotion_id.as_ref()
                    != session.and_then(|session| session.promotion_id.as_ref()),
                perm::BANHANG_SUKIEN,
            ),
            (
                self.manual.as_ref() != session.and_then(|session| session.manual.as_ref()),
                perm::BANHANG_GIAMGIA,
            ),
        ]
        .into_iter()
        .filter_map(|(is_changed, code)| is_changed.then_some(code))
        .collect();
        if changed.is_empty() {
            return vec![perm::BANHANG_GIAMGIA];
        }
        changed
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLine {
    pub line_id: Id,
    pub product_id: Id,
    pub category_id: Id,
    pub name: String,
    pub unit: String,
    pub unit_price: Vnd,
    pub qty: i32,
    pub tax_group: TaxGroup,
    pub print_area: String,
    #[serde(default)]
    pub note: String,
}

impl NewLine {
    pub fn from_product(product: &Product, line_id: Id, qty: i32) -> NewLine {
        NewLine {
            line_id,
            product_id: product.id.clone(),
            category_id: product.category_id.clone(),
            name: product.name.clone(),
            unit: product.unit.clone(),
            unit_price: product.price,
            qty,
            tax_group: product.tax_group,
            print_area: product.print_area.clone(),
            note: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PayMethod {
    Cash,
    Transfer,
}

pub fn name_pay_method(method: PayMethod) -> &'static str {
    match method {
        PayMethod::Cash => "tiền mặt",
        PayMethod::Transfer => "chuyển khoản",
    }
}

pub mod kinds {
    pub const OPEN_TABLE: &str = "open_table";
    pub const STOP_TABLE: &str = "stop_table";
    pub const RESUME_TABLE: &str = "resume_table";
    pub const ADD_ITEMS: &str = "add_items";
    pub const RETURN_ITEM: &str = "return_item";
    pub const PAY_BILL: &str = "pay_bill";
    pub const PAUSE_TABLE: &str = "pause_table";
    pub const TRANSFER_TABLE: &str = "transfer_table";
    pub const CHANGE_START: &str = "change_start";
    pub const DELETE_SEGMENT: &str = "delete_segment";
    pub const SET_DISCOUNTS: &str = "set_discounts";
    pub const BILL_CANCELLED: &str = "bill_cancelled";
    pub const BILL_REOPENED: &str = "bill_reopened";
    pub const BOOKING_CREATE: &str = "booking_create";
    pub const BOOKING_APPROVE: &str = "booking_approve";
    pub const BOOKING_REJECT: &str = "booking_reject";
    pub const BOOKING_RESCHEDULE: &str = "booking_reschedule";
    pub const BOOKING_ARRIVE: &str = "booking_arrive";
    pub const BOOKING_CANCEL: &str = "booking_cancel";

    pub const ALL: [&str; 19] = [
        OPEN_TABLE,
        STOP_TABLE,
        RESUME_TABLE,
        ADD_ITEMS,
        RETURN_ITEM,
        PAY_BILL,
        PAUSE_TABLE,
        TRANSFER_TABLE,
        CHANGE_START,
        DELETE_SEGMENT,
        SET_DISCOUNTS,
        BILL_CANCELLED,
        BILL_REOPENED,
        BOOKING_CREATE,
        BOOKING_APPROVE,
        BOOKING_REJECT,
        BOOKING_RESCHEDULE,
        BOOKING_ARRIVE,
        BOOKING_CANCEL,
    ];
}

pub fn provisional_code(device_id: &Id, device_seq: u64) -> String {
    format!("{}-{device_seq}", device_id.short())
}

impl Op {
    pub fn kind(&self) -> &'static str {
        match self {
            Op::OpenTable(_) => kinds::OPEN_TABLE,
            Op::StopTable(_) => kinds::STOP_TABLE,
            Op::ResumeTable(_) => kinds::RESUME_TABLE,
            Op::AddItems(_) => kinds::ADD_ITEMS,
            Op::ReturnItem(_) => kinds::RETURN_ITEM,
            Op::PayBill(_) => kinds::PAY_BILL,
            Op::PauseTable(_) => kinds::PAUSE_TABLE,
            Op::TransferTable(_) => kinds::TRANSFER_TABLE,
            Op::ChangeStart(_) => kinds::CHANGE_START,
            Op::DeleteSegment(_) => kinds::DELETE_SEGMENT,
            Op::SetDiscounts(_) => kinds::SET_DISCOUNTS,
            Op::BillCancelled(_) => kinds::BILL_CANCELLED,
            Op::BillReopened(_) => kinds::BILL_REOPENED,
            Op::BookingCreate(_) => kinds::BOOKING_CREATE,
            Op::BookingApprove(_) => kinds::BOOKING_APPROVE,
            Op::BookingReject(_) => kinds::BOOKING_REJECT,
            Op::BookingReschedule(_) => kinds::BOOKING_RESCHEDULE,
            Op::BookingArrive(_) => kinds::BOOKING_ARRIVE,
            Op::BookingCancel(_) => kinds::BOOKING_CANCEL,
        }
    }

    pub fn booking_id(&self) -> Option<&Id> {
        match self {
            Op::BookingCreate(op) => Some(&op.booking_id),
            Op::BookingApprove(op) => Some(&op.booking_id),
            Op::BookingReject(op) => Some(&op.booking_id),
            Op::BookingReschedule(op) => Some(&op.booking_id),
            Op::BookingArrive(op) => Some(&op.booking_id),
            Op::BookingCancel(op) => Some(&op.booking_id),
            _ => None,
        }
    }

    pub fn session_id(&self) -> Option<&Id> {
        match self {
            Op::OpenTable(op) => Some(&op.session_id),
            Op::StopTable(op) => Some(&op.session_id),
            Op::ResumeTable(op) => Some(&op.session_id),
            Op::AddItems(op) => Some(&op.session_id),
            Op::ReturnItem(op) => Some(&op.session_id),
            Op::PayBill(op) => Some(&op.session_id),
            Op::PauseTable(op) => Some(&op.session_id),
            Op::TransferTable(op) => Some(&op.session_id),
            Op::ChangeStart(op) => Some(&op.session_id),
            Op::DeleteSegment(op) => Some(&op.session_id),
            Op::SetDiscounts(op) => Some(&op.session_id),
            Op::BillCancelled(op) => Some(&op.session_id),
            Op::BillReopened(op) => Some(&op.session_id),
            Op::BookingCreate(_)
            | Op::BookingApprove(_)
            | Op::BookingReject(_)
            | Op::BookingReschedule(_)
            | Op::BookingArrive(_)
            | Op::BookingCancel(_) => None,
        }
    }

    pub fn at(&self) -> UtcMs {
        match self {
            Op::OpenTable(op) => op.at,
            Op::StopTable(op) => op.at,
            Op::ResumeTable(op) => op.at,
            Op::AddItems(op) => op.at,
            Op::ReturnItem(op) => op.at,
            Op::PayBill(op) => op.at,
            Op::PauseTable(op) => op.at,
            Op::TransferTable(op) => op.at,
            Op::ChangeStart(op) => op.at,
            Op::DeleteSegment(op) => op.at,
            Op::SetDiscounts(op) => op.at,
            Op::BillCancelled(op) => op.at,
            Op::BillReopened(op) => op.at,
            Op::BookingCreate(op) => op.at,
            Op::BookingApprove(op) => op.at,
            Op::BookingReject(op) => op.at,
            Op::BookingReschedule(op) => op.at,
            Op::BookingArrive(op) => op.at,
            Op::BookingCancel(op) => op.at,
        }
    }

    pub fn required_perms(&self, session: Option<&Session>) -> Vec<&'static str> {
        match self {
            Op::OpenTable(_) | Op::ResumeTable(_) => vec![perm::BANHANG_MOBAN],
            Op::StopTable(_) => vec![perm::BANHANG_DUNGBAN],
            Op::AddItems(_) => vec![perm::BANHANG_THEMMON],
            Op::ReturnItem(_) => vec![perm::BANHANG_TRADO],
            Op::PayBill(op) if op.method == PayMethod::Transfer => {
                vec![perm::BANHANG_THANHTOAN, perm::BANHANG_THANHTOAN_CK]
            }
            Op::PayBill(_) => vec![perm::BANHANG_THANHTOAN],
            Op::PauseTable(_) => vec![perm::BANHANG_TAMDUNG],
            Op::TransferTable(_) => vec![perm::BANHANG_CHUYENBAN],
            Op::ChangeStart(_) => vec![perm::BANHANG_DOIGIO],
            Op::DeleteSegment(_) => vec![perm::BANHANG_XOAGAME],
            Op::SetDiscounts(op) => op.required_perms(session),
            Op::BillCancelled(_) => vec![perm::DOANHTHU_XOAHD],
            Op::BillReopened(_) => vec![perm::DOANHTHU_XOAHD, perm::BANHANG_THANHTOAN],
            Op::BookingCreate(_)
            | Op::BookingApprove(_)
            | Op::BookingReject(_)
            | Op::BookingReschedule(_)
            | Op::BookingArrive(_)
            | Op::BookingCancel(_) => vec![perm::BANHANG_DATBAN_XULY],
        }
    }

    pub fn stamp_provisional_code(&mut self, device_id: &Id, device_seq: u64) {
        if let Op::PayBill(op) = self {
            op.provisional_code = provisional_code(device_id, device_seq);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::bill::DiscountValue;
    use crate::testkit;

    fn rate() -> RateCard {
        RateCard {
            base_per_minute: 917,
            bands: Vec::new(),
        }
    }

    fn pay_bill(method: PayMethod) -> Op {
        Op::PayBill(PayBill {
            session_id: Id::from("s-1"),
            bill_id: Id::from("b-1"),
            method,
            draft: BillDraft::default(),
            provisional_code: String::new(),
            print: true,
            at: UtcMs(9),
        })
    }

    fn manual_discount() -> ManualDiscount {
        ManualDiscount {
            game: Some(DiscountValue::Percent(10)),
            product: None,
            reason: String::from("Khách quen"),
        }
    }

    fn set_discounts(
        customer_id: Option<Id>,
        promotion_id: Option<Id>,
        manual: Option<ManualDiscount>,
    ) -> Op {
        Op::SetDiscounts(SetDiscounts {
            session_id: Id::from("s-1"),
            customer_id,
            promotion_id,
            manual,
            at: UtcMs(10),
        })
    }

    fn one_op_of_each_kind() -> Vec<Op> {
        vec![
            Op::OpenTable(OpenTable {
                session_id: Id::from("s-1"),
                segment_id: Id::from("g-1"),
                table_id: Id::from("t-1"),
                rate: rate(),
                at: UtcMs(1),
            }),
            Op::StopTable(StopTable {
                session_id: Id::from("s-1"),
                segment_id: Id::from("g-1"),
                at: UtcMs(2),
            }),
            Op::ResumeTable(ResumeTable {
                session_id: Id::from("s-1"),
                segment_id: Id::from("g-2"),
                rate: rate(),
                at: UtcMs(3),
            }),
            Op::AddItems(AddItems {
                session_id: Id::from("s-1"),
                lines: Vec::new(),
                at: UtcMs(4),
            }),
            Op::ReturnItem(ReturnItem {
                session_id: Id::from("s-1"),
                line_id: Id::from("l-1"),
                return_id: Id::from("r-1"),
                qty: 1,
                at: UtcMs(5),
            }),
            pay_bill(PayMethod::Cash),
            Op::PauseTable(PauseTable {
                session_id: Id::from("s-1"),
                segment_id: Id::from("g-1"),
                at: UtcMs(6),
            }),
            Op::TransferTable(TransferTable {
                session_id: Id::from("s-1"),
                to_table_id: Id::from("t-2"),
                new_segment_id: Some(Id::from("g-3")),
                rate: Some(rate()),
                at: UtcMs(7),
            }),
            Op::ChangeStart(ChangeStart {
                session_id: Id::from("s-1"),
                segment_id: Id::from("g-1"),
                new_start: UtcMs(0),
                at: UtcMs(8),
            }),
            Op::DeleteSegment(DeleteSegment {
                session_id: Id::from("s-1"),
                segment_id: Id::from("g-1"),
                at: UtcMs(10),
            }),
            set_discounts(Some(Id::from("k-1")), None, Some(manual_discount())),
            Op::BillCancelled(BillCancelled {
                session_id: Id::from("s-1"),
                bill_id: Id::from("b-1"),
                reason: String::from("Nhập nhầm"),
                at: UtcMs(11),
            }),
            Op::BillReopened(BillReopened {
                session_id: Id::from("s-1"),
                bill_id: Id::from("b-1"),
                reason: String::from("Khách đổi món"),
                at: UtcMs(12),
            }),
            Op::BookingCreate(BookingCreate {
                booking_id: Id::from("k-1"),
                customer_name: String::from("Anh Nam"),
                phone: String::from("0912345678"),
                party_size: 4,
                table_type_id: Some(Id::from("type-pool")),
                table_id: Some(Id::from("t-1")),
                start_at: UtcMs(100),
                end_at: UtcMs(200),
                hold_until: UtcMs(150),
                note: String::new(),
                held: true,
                at: UtcMs(13),
            }),
            Op::BookingApprove(BookingApprove {
                booking_id: Id::from("k-1"),
                table_id: None,
                at: UtcMs(14),
            }),
            Op::BookingReject(BookingReject {
                booking_id: Id::from("k-1"),
                reason: String::from("Hết bàn"),
                at: UtcMs(15),
            }),
            Op::BookingReschedule(BookingReschedule {
                booking_id: Id::from("k-1"),
                table_id: Some(Id::from("t-2")),
                start_at: UtcMs(300),
                end_at: UtcMs(400),
                hold_until: UtcMs(350),
                at: UtcMs(16),
            }),
            Op::BookingArrive(BookingArrive {
                booking_id: Id::from("k-1"),
                session_id: Some(Id::from("s-1")),
                at: UtcMs(17),
            }),
            Op::BookingCancel(BookingCancel {
                booking_id: Id::from("k-1"),
                reason: String::from("Khách báo bận"),
                at: UtcMs(18),
            }),
        ]
    }

    fn serde_kind_tag(op: &Op) -> Value {
        serde_json::to_value(op).unwrap()["kind"].clone()
    }

    fn json_round_trip(op: &Op) -> Op {
        serde_json::from_str(&serde_json::to_string(op).unwrap()).unwrap()
    }

    fn stamped(mut op: Op) -> Op {
        op.stamp_provisional_code(&Id::from("0193b2c4-7a1e-7c3f-9d2a-5e6f7a8b9c0d"), 42);
        op
    }

    #[test]
    fn kind_matches_the_serde_tag_of_every_op() {
        for op in one_op_of_each_kind() {
            assert_eq!(serde_kind_tag(&op), Value::from(op.kind()));
        }
    }

    #[test]
    fn every_op_survives_a_json_round_trip() {
        for op in one_op_of_each_kind() {
            assert_eq!(json_round_trip(&op), op);
        }
    }

    #[test]
    fn an_op_serializes_flat_with_its_kind_tag() {
        assert_eq!(
            serde_json::to_value(&one_op_of_each_kind()[1]).unwrap(),
            json!({ "kind": "stop_table", "session_id": "s-1", "segment_id": "g-1", "at": 2 })
        );
    }

    #[test]
    fn every_op_names_its_session_and_time() {
        let sales_ops = [1, 2, 3, 4, 5, 9, 6, 7, 8, 10, 10, 11, 12]
            .map(|at| (Some(Id::from("s-1")), UtcMs(at)));
        let booking_ops = [13, 14, 15, 16, 17, 18].map(|at| (None, UtcMs(at)));
        assert_eq!(
            one_op_of_each_kind()
                .iter()
                .map(|op| (op.session_id().cloned(), op.at()))
                .collect::<Vec<_>>(),
            [sales_ops.as_slice(), booking_ops.as_slice()].concat()
        );
    }

    #[test]
    fn only_a_booking_op_names_a_booking() {
        assert_eq!(
            one_op_of_each_kind()
                .iter()
                .map(|op| op.booking_id().cloned())
                .collect::<Vec<_>>(),
            [vec![None; 13], vec![Some(Id::from("k-1")); 6]].concat()
        );
    }

    #[test]
    fn each_op_requires_its_sales_permission() {
        assert_eq!(
            one_op_of_each_kind()
                .iter()
                .map(|op| op.required_perms(None))
                .collect::<Vec<_>>(),
            vec![
                vec![perm::BANHANG_MOBAN],
                vec![perm::BANHANG_DUNGBAN],
                vec![perm::BANHANG_MOBAN],
                vec![perm::BANHANG_THEMMON],
                vec![perm::BANHANG_TRADO],
                vec![perm::BANHANG_THANHTOAN],
                vec![perm::BANHANG_TAMDUNG],
                vec![perm::BANHANG_CHUYENBAN],
                vec![perm::BANHANG_DOIGIO],
                vec![perm::BANHANG_XOAGAME],
                vec![perm::BANHANG_GANKHACH, perm::BANHANG_GIAMGIA],
                vec![perm::DOANHTHU_XOAHD],
                vec![perm::DOANHTHU_XOAHD, perm::BANHANG_THANHTOAN],
                vec![perm::BANHANG_DATBAN_XULY],
                vec![perm::BANHANG_DATBAN_XULY],
                vec![perm::BANHANG_DATBAN_XULY],
                vec![perm::BANHANG_DATBAN_XULY],
                vec![perm::BANHANG_DATBAN_XULY],
                vec![perm::BANHANG_DATBAN_XULY],
            ]
        );
    }

    fn customer() -> Option<Id> {
        Some(Id::from("k-1"))
    }

    fn promotion() -> Option<Id> {
        Some(Id::from("promo-1"))
    }

    fn session_holding(
        customer_id: Option<Id>,
        promotion_id: Option<Id>,
        manual: Option<ManualDiscount>,
    ) -> Session {
        let opened = testkit::state_after(vec![testkit::open_table(
            &testkit::sample_catalog(),
            "sess-a",
            testkit::ids::TABLE_1,
            testkit::local_time(14, 0),
        )]);
        Session {
            customer_id,
            promotion_id,
            manual,
            ..opened.sessions[&Id::from("sess-a")].clone()
        }
    }

    #[test]
    fn setting_discounts_on_an_unknown_session_requires_the_permission_of_each_discount_it_sets() {
        assert_eq!(
            [
                set_discounts(customer(), None, None),
                set_discounts(None, promotion(), None),
                set_discounts(None, None, Some(manual_discount())),
                set_discounts(customer(), promotion(), Some(manual_discount())),
                set_discounts(None, None, None),
            ]
            .iter()
            .map(|op| op.required_perms(None))
            .collect::<Vec<_>>(),
            vec![
                vec![perm::BANHANG_GANKHACH],
                vec![perm::BANHANG_SUKIEN],
                vec![perm::BANHANG_GIAMGIA],
                vec![
                    perm::BANHANG_GANKHACH,
                    perm::BANHANG_SUKIEN,
                    perm::BANHANG_GIAMGIA
                ],
                vec![perm::BANHANG_GIAMGIA],
            ]
        );
    }

    #[test]
    fn setting_discounts_requires_the_permission_of_each_discount_that_changes_against_the_session()
    {
        let session = session_holding(customer(), promotion(), Some(manual_discount()));
        let other_manual = ManualDiscount {
            game: Some(DiscountValue::Percent(20)),
            ..manual_discount()
        };
        assert_eq!(
            [
                set_discounts(customer(), promotion(), Some(manual_discount())),
                set_discounts(Some(Id::from("k-2")), promotion(), Some(manual_discount())),
                set_discounts(None, promotion(), Some(manual_discount())),
                set_discounts(customer(), None, Some(manual_discount())),
                set_discounts(customer(), promotion(), None),
                set_discounts(customer(), promotion(), Some(other_manual)),
                set_discounts(None, None, None),
            ]
            .iter()
            .map(|op| op.required_perms(Some(&session)))
            .collect::<Vec<_>>(),
            vec![
                vec![perm::BANHANG_GIAMGIA],
                vec![perm::BANHANG_GANKHACH],
                vec![perm::BANHANG_GANKHACH],
                vec![perm::BANHANG_SUKIEN],
                vec![perm::BANHANG_GIAMGIA],
                vec![perm::BANHANG_GIAMGIA],
                vec![
                    perm::BANHANG_GANKHACH,
                    perm::BANHANG_SUKIEN,
                    perm::BANHANG_GIAMGIA
                ],
            ]
        );
    }

    #[test]
    fn a_session_without_discounts_asks_only_for_the_discount_being_added() {
        let session = session_holding(None, None, None);
        assert_eq!(
            [
                set_discounts(customer(), None, None),
                set_discounts(None, promotion(), None),
                set_discounts(None, None, None),
            ]
            .iter()
            .map(|op| op.required_perms(Some(&session)))
            .collect::<Vec<_>>(),
            vec![
                vec![perm::BANHANG_GANKHACH],
                vec![perm::BANHANG_SUKIEN],
                vec![perm::BANHANG_GIAMGIA],
            ]
        );
    }

    #[test]
    fn a_transfer_without_a_new_line_reads_back_with_no_line_and_no_rate() {
        let received: Op = serde_json::from_value(json!({
            "kind": "transfer_table",
            "session_id": "s-1",
            "to_table_id": "t-2",
            "new_segment_id": null,
            "rate": null,
            "at": 7,
        }))
        .unwrap();
        assert!(matches!(
            received,
            Op::TransferTable(TransferTable {
                new_segment_id: None,
                rate: None,
                ..
            })
        ));
    }

    #[test]
    fn a_transfer_payment_also_requires_the_transfer_permission() {
        assert_eq!(
            pay_bill(PayMethod::Transfer).required_perms(None),
            vec![perm::BANHANG_THANHTOAN, perm::BANHANG_THANHTOAN_CK]
        );
    }

    #[test]
    fn each_pay_method_has_its_vietnamese_name() {
        assert_eq!(
            [PayMethod::Cash, PayMethod::Transfer].map(name_pay_method),
            ["tiền mặt", "chuyển khoản"]
        );
    }

    #[test]
    fn a_new_line_copies_the_product_as_it_is_when_ordered() {
        let product = Product {
            id: Id::from("p-1"),
            name: String::from("Bánh tráng"),
            category_id: Id::from("c-2"),
            unit: String::from("Bịch"),
            price: 15_000,
            cost_price: 7_000,
            special_price: None,
            vat_pct: None,
            print_area: String::from("Bếp"),
            active: true,
            tax_group: TaxGroup::Goods,
            photo: None,
        };
        assert_eq!(
            NewLine::from_product(&product, Id::from("l-1"), 3),
            NewLine {
                line_id: Id::from("l-1"),
                product_id: Id::from("p-1"),
                category_id: Id::from("c-2"),
                name: String::from("Bánh tráng"),
                unit: String::from("Bịch"),
                unit_price: 15_000,
                qty: 3,
                tax_group: TaxGroup::Goods,
                print_area: String::from("Bếp"),
                note: String::new(),
            }
        );
    }

    #[test]
    fn provisional_code_is_the_short_device_id_and_its_sequence() {
        assert_eq!(
            provisional_code(&Id::from("0193b2c4-7a1e-7c3f-9d2a-5e6f7a8b9c0d"), 42),
            "9c0d-42"
        );
    }

    #[test]
    fn stamping_sets_the_provisional_code_of_a_payment_only() {
        assert!(matches!(
            stamped(pay_bill(PayMethod::Cash)),
            Op::PayBill(PayBill { provisional_code, .. }) if provisional_code == "9c0d-42"
        ));
        assert_eq!(
            stamped(one_op_of_each_kind()[0].clone()),
            one_op_of_each_kind()[0]
        );
    }
}
