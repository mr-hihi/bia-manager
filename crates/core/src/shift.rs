use serde::{Deserialize, Serialize};

use crate::auth::LoginReply;
use crate::ids::{Id, UtcMs};
use crate::list::QueryString;
use crate::money::{MONEY_UNIT, Vnd, format_vnd};

pub const MAX_SHIFT_NOTE_CHARS: usize = 300;
pub const MAX_COUNTED_CASH: Vnd = 10_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShiftKind {
    /// Closed by a version that had no handover and no end of the working day.
    Close,
    Handover,
    EndDay,
}

impl ShiftKind {
    pub fn label(self) -> &'static str {
        match self {
            ShiftKind::Close => "Chốt ca",
            ShiftKind::Handover => "Giao ca",
            ShiftKind::EndDay => "Kết thúc ngày",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShiftStaff {
    pub id: Id,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShiftPreview {
    pub from_at: UtcMs,
    pub opening_cash: Vnd,
    pub cash: Vnd,
    pub expected_cash: Vnd,
    pub transfer: Vnd,
    pub bill_count: u64,
    pub late_bill_count: u64,
    pub open_table_count: u64,
    pub working_staff: Vec<ShiftStaff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shift {
    pub id: Id,
    pub kind: ShiftKind,
    pub closed_at: UtcMs,
    pub staff_id: Id,
    pub staff_name: String,
    pub receiver_id: Option<Id>,
    pub receiver_name: Option<String>,
    pub from_at: UtcMs,
    pub opening_cash: Vnd,
    pub counted_cash: Vnd,
    pub computed_cash: Vnd,
    pub counted_transfer: Option<Vnd>,
    pub computed_transfer: Vnd,
    pub late_bill_count: u64,
    pub lost: Vnd,
    pub excess: Vnd,
    pub transfer_lost: Vnd,
    pub transfer_excess: Vnd,
    pub left_cash: Vnd,
    pub note: String,
}

impl Shift {
    pub fn expected_cash(&self) -> Vnd {
        self.opening_cash + self.computed_cash
    }

    pub fn cash_gap(&self) -> CashGap {
        CashGap {
            lost: self.lost,
            excess: self.excess,
        }
    }

    pub fn transfer_gap(&self) -> CashGap {
        CashGap {
            lost: self.transfer_lost,
            excess: self.transfer_excess,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ShiftHandover {
    pub receiver_id: Id,
    pub receiver_password: String,
    pub device_id: Id,
    pub counted_cash: Vnd,
    pub counted_transfer: Vnd,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoverReply {
    pub shift: Shift,
    pub login: LoginReply,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayEnd {
    pub counted_cash: Vnd,
    pub counted_transfer: Vnd,
    pub left_cash: Vnd,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayEndReply {
    pub shift: Shift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShiftFilter {
    pub from: Option<UtcMs>,
    pub to: Option<UtcMs>,
}

impl ShiftFilter {
    pub fn to_query(&self) -> String {
        QueryString::default()
            .add_some("from", self.from.map(|at| at.0))
            .add_some("to", self.to.map(|at| at.0))
            .render()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CashGap {
    pub lost: Vnd,
    pub excess: Vnd,
}

impl CashGap {
    pub fn describe(&self) -> String {
        if self.lost > 0 {
            return format!("Thiếu {}{MONEY_UNIT}", format_vnd(self.lost));
        }
        if self.excess > 0 {
            return format!("Thừa {}{MONEY_UNIT}", format_vnd(self.excess));
        }
        String::from("Khớp")
    }
}

pub fn compare_cash(counted: Vnd, computed: Vnd) -> CashGap {
    CashGap {
        lost: (computed - counted).max(0),
        excess: (counted - computed).max(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cash_short_of_the_machine_is_lost_and_cash_over_it_is_excess() {
        assert_eq!(
            [
                compare_cash(900_000, 1_000_000),
                compare_cash(1_000_000, 1_000_000),
                compare_cash(1_050_000, 1_000_000),
            ],
            [
                CashGap {
                    lost: 100_000,
                    excess: 0
                },
                CashGap { lost: 0, excess: 0 },
                CashGap {
                    lost: 0,
                    excess: 50_000
                },
            ]
        );
    }

    #[test]
    fn a_gap_reads_short_over_or_matching() {
        assert_eq!(
            [
                compare_cash(900_000, 1_000_000).describe(),
                compare_cash(1_050_000, 1_000_000).describe(),
                compare_cash(1_000_000, 1_000_000).describe(),
            ],
            ["Thiếu 100.000đ", "Thừa 50.000đ", "Khớp"]
        );
    }

    #[test]
    fn a_filter_writes_only_the_bounds_it_has() {
        assert_eq!(ShiftFilter::default().to_query(), "");
        assert_eq!(
            ShiftFilter {
                from: Some(UtcMs(1_000)),
                to: Some(UtcMs(2_000)),
            }
            .to_query(),
            "?from=1000&to=2000"
        );
    }
}
