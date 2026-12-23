use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const SHORT_ID_CHARS: usize = 4;
const MS_PER_MINUTE: i64 = 60_000;
const MS_PER_HOUR: i64 = 60 * MS_PER_MINUTE;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(String);

impl Id {
    pub fn new_v7() -> Id {
        Id(Uuid::now_v7().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn short(&self) -> &str {
        let start = self
            .0
            .char_indices()
            .rev()
            .nth(SHORT_ID_CHARS - 1)
            .map_or(0, |(index, _)| index);
        &self.0[start..]
    }
}

impl From<&str> for Id {
    fn from(value: &str) -> Id {
        Id(value.to_owned())
    }
}

impl From<String> for Id {
    fn from(value: String) -> Id {
        Id(value)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UtcMs(pub i64);

impl UtcMs {
    pub fn plus_minutes(self, minutes: u32) -> UtcMs {
        UtcMs(self.0 + i64::from(minutes) * MS_PER_MINUTE)
    }

    pub fn minus_hours(self, hours: u32) -> UtcMs {
        UtcMs(self.0 - i64::from(hours) * MS_PER_HOUR)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_new_ids() -> (Id, Id) {
        (Id::new_v7(), Id::new_v7())
    }

    fn id_json(id: &Id) -> String {
        serde_json::to_string(id).unwrap()
    }

    fn utc_ms_from_json(json: &str) -> UtcMs {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn new_v7_ids_are_distinct_uuid_strings() {
        let (first, second) = two_new_ids();
        assert_ne!(first, second);
        assert_eq!(first.as_str().len(), 36);
        assert!(Uuid::parse_str(first.as_str()).is_ok());
    }

    #[test]
    fn new_v7_ids_sort_by_creation_order() {
        let (first, second) = two_new_ids();
        assert!(first < second);
    }

    #[test]
    fn short_returns_the_last_four_characters() {
        assert_eq!(
            Id::from("0193b2c4-7a1e-7c3f-9d2a-5e6f7a8b9c0d").short(),
            "9c0d"
        );
    }

    #[test]
    fn short_returns_the_whole_id_when_it_is_shorter_than_four_characters() {
        assert_eq!(Id::from("12").short(), "12");
    }

    #[test]
    fn short_counts_characters_not_bytes() {
        assert_eq!(Id::from("bàn-đá").short(), "n-đá");
    }

    #[test]
    fn id_serializes_as_a_plain_string() {
        assert_eq!(id_json(&Id::from(String::from("t-1"))), "\"t-1\"");
    }

    #[test]
    fn id_displays_its_text() {
        assert_eq!(Id::from("t-1").to_string(), "t-1");
    }

    #[test]
    fn utc_ms_deserializes_from_a_plain_number() {
        assert_eq!(utc_ms_from_json("1765500000000"), UtcMs(1_765_500_000_000));
    }

    #[test]
    fn plus_minutes_adds_whole_minutes() {
        assert_eq!(UtcMs(1_000).plus_minutes(61), UtcMs(3_661_000));
    }

    #[test]
    fn minus_hours_subtracts_whole_hours() {
        assert_eq!(UtcMs(7_200_000).minus_hours(3), UtcMs(-3_600_000));
    }
}
