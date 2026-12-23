use serde::{Deserialize, Serialize};

use crate::ids::{Id, UtcMs};
use crate::list::QueryString;
use crate::ops::kinds;

pub mod actions {
    pub const LOGIN: &str = "LOGIN";
    pub const LOGIN_FAIL: &str = "LOGIN_FAIL";
    pub const LOGOUT: &str = "LOGOUT";
    pub const DATA_ADD: &str = "DATA_ADD";
    pub const DATA_EDIT: &str = "DATA_EDIT";
    pub const DATA_DELETE: &str = "DATA_DELETE";
    pub const ROLE_PERMISSION_CHANGE: &str = "ROLE_PERMISSION_CHANGE";
    pub const PERMISSION_DENIED: &str = "PERMISSION_DENIED";
    pub const PRINT_SKIP: &str = "PRINT_SKIP";
    pub const SHIFT_CLOSE: &str = "SHIFT_CLOSE";
    pub const CLOCK_IN: &str = "CLOCK_IN";
    pub const CLOCK_OUT: &str = "CLOCK_OUT";
    pub const ATTENDANCE_EDIT: &str = "ATTENDANCE_EDIT";
    pub const PAY_RATE_CHANGE: &str = "PAY_RATE_CHANGE";
    pub const PAYROLL_CLOSE: &str = "PAYROLL_CLOSE";
    pub const PAYROLL_REOPEN: &str = "PAYROLL_REOPEN";
    pub const TABLE_START: &str = "TABLE_START";
    pub const TABLE_STOP: &str = "TABLE_STOP";
    pub const TABLE_RESUME: &str = "TABLE_RESUME";
    pub const TABLE_PAUSE: &str = "TABLE_PAUSE";
    pub const TABLE_TRANSFER: &str = "TABLE_TRANSFER";
    pub const TABLE_CHANGE_START: &str = "TABLE_CHANGE_START";
    pub const SEGMENT_DELETE: &str = "SEGMENT_DELETE";
    pub const ITEM_ADD: &str = "ITEM_ADD";
    pub const ITEM_RETURN: &str = "ITEM_RETURN";
    pub const DISCOUNT_SET: &str = "DISCOUNT_SET";
    pub const BILL_PAY: &str = "BILL_PAY";
    pub const BILL_DELETE: &str = "BILL_DELETE";
    pub const BILL_REOPEN: &str = "BILL_REOPEN";
    pub const BOOKING_CREATE: &str = "BOOKING_CREATE";
    pub const BOOKING_APPROVE: &str = "BOOKING_APPROVE";
    pub const BOOKING_REJECT: &str = "BOOKING_REJECT";
    pub const BOOKING_RESCHEDULE: &str = "BOOKING_RESCHEDULE";
    pub const BOOKING_ARRIVE: &str = "BOOKING_ARRIVE";
    pub const BOOKING_CANCEL: &str = "BOOKING_CANCEL";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionInfo {
    pub code: &'static str,
    pub label: &'static str,
}

const fn action(code: &'static str, label: &'static str) -> ActionInfo {
    ActionInfo { code, label }
}

pub const ACTIONS: [ActionInfo; 35] = [
    action(actions::TABLE_START, "Mở bàn"),
    action(actions::TABLE_STOP, "Tắt bàn"),
    action(actions::TABLE_RESUME, "Bật lại bàn"),
    action(actions::TABLE_PAUSE, "Tạm dừng bàn"),
    action(actions::TABLE_TRANSFER, "Chuyển bàn"),
    action(actions::TABLE_CHANGE_START, "Đổi giờ bắt đầu"),
    action(actions::SEGMENT_DELETE, "Xóa dòng giờ"),
    action(actions::ITEM_ADD, "Thêm đồ"),
    action(actions::ITEM_RETURN, "Trả đồ"),
    action(actions::DISCOUNT_SET, "Đặt giảm giá"),
    action(actions::BILL_PAY, "Thanh toán"),
    action(actions::BILL_DELETE, "Hủy hóa đơn"),
    action(actions::BILL_REOPEN, "Mở lại hóa đơn"),
    action(actions::BOOKING_CREATE, "Tạo lượt đặt bàn"),
    action(actions::BOOKING_APPROVE, "Duyệt đặt bàn"),
    action(actions::BOOKING_REJECT, "Từ chối đặt bàn"),
    action(actions::BOOKING_RESCHEDULE, "Dời lượt đặt bàn"),
    action(actions::BOOKING_ARRIVE, "Khách đặt bàn đã tới"),
    action(actions::BOOKING_CANCEL, "Hủy đặt bàn"),
    action(actions::SHIFT_CLOSE, "Chốt ca / giao ca"),
    action(actions::CLOCK_IN, "Chấm giờ vào"),
    action(actions::CLOCK_OUT, "Chấm giờ về"),
    action(actions::ATTENDANCE_EDIT, "Sửa giờ công"),
    action(actions::PAY_RATE_CHANGE, "Đổi đơn giá giờ"),
    action(actions::PAYROLL_CLOSE, "Chốt lương"),
    action(actions::PAYROLL_REOPEN, "Mở lại lương"),
    action(actions::PRINT_SKIP, "Không tự in hóa đơn"),
    action(actions::LOGIN, "Đăng nhập"),
    action(actions::LOGIN_FAIL, "Đăng nhập sai"),
    action(actions::LOGOUT, "Đăng xuất"),
    action(actions::PERMISSION_DENIED, "Bị từ chối quyền"),
    action(actions::ROLE_PERMISSION_CHANGE, "Đổi quyền vai trò"),
    action(actions::DATA_ADD, "Thêm dữ liệu"),
    action(actions::DATA_EDIT, "Sửa dữ liệu"),
    action(actions::DATA_DELETE, "Xóa dữ liệu"),
];

pub const OP_ACTIONS: [(&str, &str); 19] = [
    (kinds::OPEN_TABLE, actions::TABLE_START),
    (kinds::STOP_TABLE, actions::TABLE_STOP),
    (kinds::RESUME_TABLE, actions::TABLE_RESUME),
    (kinds::ADD_ITEMS, actions::ITEM_ADD),
    (kinds::RETURN_ITEM, actions::ITEM_RETURN),
    (kinds::PAY_BILL, actions::BILL_PAY),
    (kinds::PAUSE_TABLE, actions::TABLE_PAUSE),
    (kinds::TRANSFER_TABLE, actions::TABLE_TRANSFER),
    (kinds::CHANGE_START, actions::TABLE_CHANGE_START),
    (kinds::DELETE_SEGMENT, actions::SEGMENT_DELETE),
    (kinds::SET_DISCOUNTS, actions::DISCOUNT_SET),
    (kinds::BILL_CANCELLED, actions::BILL_DELETE),
    (kinds::BILL_REOPENED, actions::BILL_REOPEN),
    (kinds::BOOKING_CREATE, actions::BOOKING_CREATE),
    (kinds::BOOKING_APPROVE, actions::BOOKING_APPROVE),
    (kinds::BOOKING_REJECT, actions::BOOKING_REJECT),
    (kinds::BOOKING_RESCHEDULE, actions::BOOKING_RESCHEDULE),
    (kinds::BOOKING_ARRIVE, actions::BOOKING_ARRIVE),
    (kinds::BOOKING_CANCEL, actions::BOOKING_CANCEL),
];

pub fn describe_action(code: &str) -> &str {
    ACTIONS
        .iter()
        .find(|info| info.code == code)
        .map_or(code, |info| info.label)
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AuditFilter {
    pub from: Option<UtcMs>,
    pub to: Option<UtcMs>,
    pub action: Option<String>,
    pub staff: Option<Id>,
    pub q: Option<String>,
    pub page: u32,
}

impl AuditFilter {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add_some("from", self.from.map(|at| at.0))
            .add_some("to", self.to.map(|at| at.0))
            .add_some("action", self.action.as_ref())
            .add_some("staff", self.staff.as_ref())
            .add_some("q", self.q.as_ref())
            .add("page", crate::list::page_number(self.page))
            .render()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRow {
    pub at: UtcMs,
    pub action: String,
    pub staff_name: Option<String>,
    pub role_name: Option<String>,
    pub description: String,
    pub source: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_op_kind_maps_to_an_action_the_filter_can_pick() {
        let mapped: Vec<&str> = OP_ACTIONS.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(mapped, kinds::ALL);
        assert!(
            OP_ACTIONS
                .iter()
                .all(|(_, code)| ACTIONS.iter().any(|info| info.code == *code))
        );
    }

    #[test]
    fn every_action_is_listed_once() {
        let mut codes: Vec<&str> = ACTIONS.iter().map(|info| info.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ACTIONS.len());
    }

    #[test]
    fn an_action_reads_in_vietnamese_and_an_unknown_code_reads_as_itself() {
        assert_eq!(
            [
                describe_action(actions::BILL_DELETE),
                describe_action(actions::SHIFT_CLOSE),
                describe_action("SOMETHING_NEW"),
            ],
            ["Hủy hóa đơn", "Chốt ca / giao ca", "SOMETHING_NEW"]
        );
    }

    #[test]
    fn a_filter_writes_what_it_sets_and_the_page() {
        assert_eq!(AuditFilter::default().to_query(), "?page=1");
        assert_eq!(
            AuditFilter {
                from: Some(UtcMs(1_000)),
                to: Some(UtcMs(2_000)),
                action: Some(String::from(actions::BILL_PAY)),
                staff: Some(Id::from("staff-1")),
                q: Some(String::from("bàn 1")),
                page: 2,
            }
            .to_query(),
            "?from=1000&to=2000&action=BILL_PAY&staff=staff-1&q=b%C3%A0n%201&page=2"
        );
    }
}
