use bia_core::catalog::describe_percent_problem;
use bia_core::money::Vnd;
use chrono::NaiveDate;

use crate::error::{ApiError, ApiResult};

const HEX_COLOR_DIGITS: usize = 6;

pub fn require_ordered_range(from: NaiveDate, to: NaiveDate) -> ApiResult<()> {
    if from > to {
        return Err(ApiError::invalid_input(
            "Ngày bắt đầu phải trước hoặc bằng ngày kết thúc",
        ));
    }
    Ok(())
}

pub fn trim_within(text: &str, max_chars: usize, label: &str) -> ApiResult<String> {
    let text = text.trim();
    if text.chars().count() > max_chars {
        return Err(ApiError::invalid_input(format!(
            "{label} tối đa {max_chars} ký tự"
        )));
    }
    Ok(text.to_owned())
}

pub fn check_percent(percent: u32, label: &str) -> ApiResult<()> {
    match describe_percent_problem(label, percent) {
        Some(problem) => Err(ApiError::invalid_input(problem)),
        None => Ok(()),
    }
}

pub fn require_text(text: &str, max_chars: usize, label: &str) -> ApiResult<String> {
    let text = trim_within(text, max_chars, label)?;
    if text.is_empty() {
        return Err(ApiError::invalid_input(format!(
            "Vui lòng nhập {}",
            label.to_lowercase()
        )));
    }
    Ok(text)
}

pub fn check_amount(amount: Vnd, label: &str) -> ApiResult<()> {
    if amount < 0 {
        return Err(ApiError::invalid_input(format!("{label} không được âm")));
    }
    Ok(())
}

pub fn check_hex_color(color: &str, label: &str) -> ApiResult<()> {
    let digits = color.strip_prefix('#').unwrap_or_default();
    if digits.len() == HEX_COLOR_DIGITS && digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(());
    }
    Err(ApiError::invalid_input(format!(
        "{label} phải có dạng #RRGGBB"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message_of<T>(result: ApiResult<T>) -> Option<String> {
        result.err().map(|error| error.message)
    }

    #[test]
    fn trim_within_trims_and_keeps_text_within_the_limit() {
        assert_eq!(trim_within("  Bàn 1 ", 5, "Tên"), Ok(String::from("Bàn 1")));
    }

    #[test]
    fn trim_within_counts_characters_not_bytes_and_names_the_field() {
        assert_eq!(
            message_of(trim_within("Nguyễn Văn", 9, "Họ tên")),
            Some(String::from("Họ tên tối đa 9 ký tự"))
        );
        assert!(trim_within("Nguyễn Văn", 10, "Họ tên").is_ok());
    }

    #[test]
    fn require_text_trims_and_refuses_empty_or_long_text_naming_the_field() {
        assert_eq!(
            require_text(" Bàn 1 ", 10, "Tên bàn"),
            Ok(String::from("Bàn 1"))
        );
        assert_eq!(
            message_of(require_text("  ", 10, "Tên bàn")),
            Some(String::from("Vui lòng nhập tên bàn"))
        );
        assert_eq!(
            message_of(require_text("Bàn số một", 5, "Tên bàn")),
            Some(String::from("Tên bàn tối đa 5 ký tự"))
        );
    }

    #[test]
    fn check_amount_accepts_zero_and_refuses_a_negative_amount() {
        assert!(check_amount(0, "Giá").is_ok());
        assert_eq!(
            message_of(check_amount(-1, "Giá mỗi phút")),
            Some(String::from("Giá mỗi phút không được âm"))
        );
    }

    #[test]
    fn check_hex_color_wants_a_hash_and_six_hex_digits() {
        assert!(check_hex_color("#2F8f9D", "Màu").is_ok());
        for color in [
            "",
            "2F8F9D",
            "#2F8F9",
            "#2F8F9DD",
            "#GGGGGG",
            "red",
            "#2F8F9D; x",
        ] {
            assert_eq!(
                message_of(check_hex_color(color, "Màu")),
                Some(String::from("Màu phải có dạng #RRGGBB")),
                "{color}"
            );
        }
    }

    #[test]
    fn require_ordered_range_accepts_one_day_and_refuses_a_range_that_runs_backwards() {
        let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert!(require_ordered_range(day(5), day(5)).is_ok());
        assert!(require_ordered_range(day(5), day(9)).is_ok());
        assert_eq!(
            message_of(require_ordered_range(day(9), day(5))),
            Some(String::from(
                "Ngày bắt đầu phải trước hoặc bằng ngày kết thúc"
            ))
        );
    }

    #[test]
    fn check_percent_accepts_zero_to_one_hundred_and_names_the_field() {
        assert!(check_percent(0, "Giảm giờ").is_ok());
        assert!(check_percent(100, "Giảm giờ").is_ok());
        assert_eq!(
            message_of(check_percent(101, "Giảm giờ")),
            Some(String::from("Giảm giờ phải từ 0 đến 100 %"))
        );
    }
}
