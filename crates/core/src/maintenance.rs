use serde::{Deserialize, Serialize};

use crate::catalog::Table;
use crate::ids::UtcMs;

pub const MIN_CLOTH_ALERT_HOURS: u32 = 1;
pub const MAX_CLOTH_ALERT_HOURS: u32 = 100_000;
pub const DEFAULT_CLOTH_ALERT_HOURS: u32 = 1_000;
const MINUTES_PER_HOUR: i64 = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableWear {
    pub table: Table,
    pub played_minutes: i64,
    pub last_changed: Option<UtcMs>,
}

impl TableWear {
    pub fn is_due(&self, threshold_hours: u32) -> bool {
        self.played_minutes >= i64::from(threshold_hours) * MINUTES_PER_HOUR
    }

    pub fn describe_played_hours(&self) -> String {
        let tenths = self.played_minutes * 10 / MINUTES_PER_HOUR;
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaintenanceReport {
    pub threshold_hours: u32,
    pub tables: Vec<TableWear>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThresholdForm {
    pub hours: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Id;

    fn wear_of(played_minutes: i64) -> TableWear {
        TableWear {
            table: Table {
                id: Id::from("t-1"),
                name: String::from("Bàn 1"),
                type_id: Id::from("pool"),
                price_per_minute: 917,
                color: String::from("#2F8F9D"),
                active: true,
                sort: 1,
            },
            played_minutes,
            last_changed: None,
        }
    }

    #[test]
    fn a_table_is_due_once_its_played_hours_reach_the_threshold() {
        assert_eq!(
            [59_999, 60_000, 60_001].map(|minutes| wear_of(minutes).is_due(1_000)),
            [false, true, true]
        );
    }

    #[test]
    fn played_hours_are_shown_with_one_decimal_cut_not_rounded() {
        assert_eq!(
            [0, 5, 6, 90, 125, 6_000].map(|minutes| wear_of(minutes).describe_played_hours()),
            ["0.0", "0.0", "0.1", "1.5", "2.0", "100.0"]
        );
    }
}
