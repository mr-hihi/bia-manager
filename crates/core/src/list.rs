use std::fmt::Display;

use serde::{Deserialize, Serialize};

use crate::sync::encode_url_component;

pub const PAGE_SIZE: u32 = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    pub rows: Vec<T>,
    pub total: u64,
    pub page: u32,
}

impl<T> Page<T> {
    pub fn page_count(&self) -> u32 {
        let pages = self.total.div_ceil(u64::from(PAGE_SIZE));
        u32::try_from(pages).unwrap_or(u32::MAX).max(1)
    }
}

pub fn page_number(requested: u32) -> u32 {
    requested.max(1)
}

pub fn page_offset(requested: u32) -> u64 {
    u64::from(page_number(requested) - 1) * u64::from(PAGE_SIZE)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryString {
    pairs: Vec<String>,
}

impl QueryString {
    pub fn add(mut self, key: &str, value: impl Display) -> QueryString {
        self.pairs.push(format!(
            "{key}={}",
            encode_url_component(&value.to_string())
        ));
        self
    }

    pub fn add_some<T: Display>(self, key: &str, value: Option<T>) -> QueryString {
        match value {
            Some(value) => self.add(key, value),
            None => self,
        }
    }

    pub fn render(&self) -> String {
        if self.pairs.is_empty() {
            return String::new();
        }
        format!("?{}", self.pairs.join("&"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_of(total: u64) -> Page<u8> {
        Page {
            rows: Vec::new(),
            total,
            page: 1,
        }
    }

    #[test]
    fn a_list_has_at_least_one_page_and_one_more_per_started_fifty_rows() {
        assert_eq!(
            [0, 1, 50, 51, 100, 101].map(|total| page_of(total).page_count()),
            [1, 1, 1, 2, 2, 3]
        );
    }

    #[test]
    fn page_zero_reads_as_the_first_page() {
        assert_eq!(
            [0, 1, 2, 3].map(|requested| (page_number(requested), page_offset(requested))),
            [(1, 0), (1, 0), (2, 50), (3, 100)]
        );
    }

    #[test]
    fn a_query_string_keeps_the_pairs_it_was_given_and_encodes_their_values() {
        assert_eq!(
            QueryString::default()
                .add("q", "bàn 1&2")
                .add_some("no", Some(12))
                .add_some::<i64>("table", None)
                .render(),
            "?q=b%C3%A0n%201%262&no=12"
        );
    }

    #[test]
    fn a_query_string_without_pairs_is_empty() {
        assert_eq!(QueryString::default().render(), "");
    }
}
