pub type Vnd = i64;

pub const MONEY_UNIT: &str = "đ";
const THOUSAND: Vnd = 1_000;
const HALF_THOUSAND: Vnd = 500;
const PERCENT_BASE: i128 = 100;
const DIGIT_GROUP: usize = 3;
const GROUP_SEPARATOR: char = '.';
const TYPED_GROUP_SEPARATORS: [char; 3] = ['.', ',', ' '];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoneyTextProblem {
    Empty,
    Negative,
    Unreadable,
}

pub fn parse_vnd(text: &str) -> Result<Vnd, MoneyTextProblem> {
    let text = text.trim();
    if text.is_empty() {
        return Err(MoneyTextProblem::Empty);
    }
    let (is_negative, magnitude) = match text.strip_prefix('-') {
        Some(unsigned) => (true, unsigned),
        None => (false, text),
    };
    let amount = parse_grouped_digits(magnitude).ok_or(MoneyTextProblem::Unreadable)?;
    if is_negative {
        return Err(MoneyTextProblem::Negative);
    }
    Ok(amount)
}

fn parse_grouped_digits(text: &str) -> Option<Vnd> {
    let separator = text
        .chars()
        .find(|letter| TYPED_GROUP_SEPARATORS.contains(letter));
    let digits = match separator {
        Some(separator) => join_digit_groups(text, separator)?,
        None => text.to_owned(),
    };
    if digits.is_empty() || !digits.chars().all(|letter| letter.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn join_digit_groups(text: &str, separator: char) -> Option<String> {
    let (first, rest) = text.split_once(separator)?;
    let is_first_group_short = (1..=DIGIT_GROUP).contains(&first.len());
    let are_other_groups_full = rest
        .split(separator)
        .all(|group| group.len() == DIGIT_GROUP);
    (is_first_group_short && are_other_groups_full).then(|| text.replace(separator, ""))
}

pub fn round_up_1000(amount: Vnd) -> Vnd {
    let remainder = amount.rem_euclid(THOUSAND);
    if remainder == 0 {
        return amount;
    }
    amount - remainder + THOUSAND
}

pub fn round_half_up_1000(amount: Vnd) -> Vnd {
    let remainder = amount.rem_euclid(THOUSAND);
    if remainder >= HALF_THOUSAND {
        return amount - remainder + THOUSAND;
    }
    amount - remainder
}

pub fn pct_of(amount: Vnd, pct: u32) -> Vnd {
    let share = (i128::from(amount) * i128::from(pct)).div_euclid(PERCENT_BASE);
    Vnd::try_from(share).unwrap_or(if share < 0 { Vnd::MIN } else { Vnd::MAX })
}

pub fn format_vnd(amount: Vnd) -> String {
    let digits = amount.unsigned_abs().to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / DIGIT_GROUP + 1);
    if amount < 0 {
        formatted.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        let digits_left = digits.len() - index;
        if index > 0 && digits_left.is_multiple_of(DIGIT_GROUP) {
            formatted.push(GROUP_SEPARATOR);
        }
        formatted.push(digit);
    }
    formatted
}

pub fn format_money(amount: Vnd) -> String {
    format!("{} {MONEY_UNIT}", format_vnd(amount))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_up_1000_raises_any_remainder_to_the_next_thousand() {
        assert_eq!(round_up_1000(55_937), 56_000);
        assert_eq!(round_up_1000(249_424), 250_000);
        assert_eq!(round_up_1000(1), 1_000);
    }

    #[test]
    fn round_up_1000_keeps_whole_thousands_and_zero() {
        assert_eq!(round_up_1000(56_000), 56_000);
        assert_eq!(round_up_1000(0), 0);
    }

    #[test]
    fn round_up_1000_rounds_negative_amounts_towards_zero() {
        assert_eq!(round_up_1000(-1_500), -1_000);
    }

    #[test]
    fn round_half_up_1000_rounds_to_the_nearest_thousand() {
        assert_eq!(round_half_up_1000(47_600), 48_000);
        assert_eq!(round_half_up_1000(47_499), 47_000);
        assert_eq!(round_half_up_1000(78_000), 78_000);
    }

    #[test]
    fn round_half_up_1000_rounds_an_exact_half_up() {
        assert_eq!(round_half_up_1000(42_500), 43_000);
        assert_eq!(round_half_up_1000(-1_500), -1_000);
    }

    #[test]
    fn pct_of_rounds_down_to_the_dong() {
        assert_eq!(pct_of(56_000, 15), 8_400);
        assert_eq!(pct_of(55_937, 10), 5_593);
        assert_eq!(pct_of(56_000, 100), 56_000);
        assert_eq!(pct_of(56_000, 0), 0);
    }

    #[test]
    fn pct_of_saturates_instead_of_overflowing() {
        assert_eq!(pct_of(Vnd::MAX, 200), Vnd::MAX);
    }

    #[test]
    fn format_vnd_groups_thousands_with_dots() {
        assert_eq!(format_vnd(106_092), "106.092");
        assert_eq!(format_vnd(1_234_567), "1.234.567");
        assert_eq!(format_vnd(999), "999");
        assert_eq!(format_vnd(0), "0");
    }

    #[test]
    fn format_money_puts_the_unit_after_the_grouped_amount() {
        assert_eq!(format_money(106_092), "106.092 đ");
        assert_eq!(format_money(0), "0 đ");
    }

    #[test]
    fn format_vnd_prefixes_negative_amounts_with_a_minus() {
        assert_eq!(format_vnd(-5_000), "-5.000");
        assert_eq!(format_vnd(Vnd::MIN), "-9.223.372.036.854.775.808");
    }

    #[test]
    fn parse_vnd_reads_plain_digits_and_thousands_grouped_by_dot_comma_or_space() {
        assert_eq!(
            [
                "917",
                "0",
                " 1.000 ",
                "1,000",
                "1 000",
                "12 500",
                "1.250.000",
                "1,250,000",
                "1 250 000",
                "950000",
            ]
            .map(parse_vnd),
            [
                Ok(917),
                Ok(0),
                Ok(1_000),
                Ok(1_000),
                Ok(1_000),
                Ok(12_500),
                Ok(1_250_000),
                Ok(1_250_000),
                Ok(1_250_000),
                Ok(950_000),
            ]
        );
    }

    #[test]
    fn parse_vnd_refuses_text_that_is_not_a_whole_amount() {
        let unreadable = Err(MoneyTextProblem::Unreadable);
        assert_eq!(
            [
                "abc",
                "9,5",
                "10.5",
                "1.00",
                "1,0000",
                "12.34.567",
                "1.000,000",
                "1..000",
                ".000",
                "1.",
                "1 2 3",
                "+5",
                "1e3",
                "-",
                "--5",
                "99999999999999999999",
            ]
            .map(parse_vnd),
            [unreadable; 16]
        );
    }

    #[test]
    fn parse_vnd_tells_an_empty_text_from_a_negative_amount() {
        assert_eq!(
            ["", "   ", "-5", "-5.000"].map(parse_vnd),
            [
                Err(MoneyTextProblem::Empty),
                Err(MoneyTextProblem::Empty),
                Err(MoneyTextProblem::Negative),
                Err(MoneyTextProblem::Negative),
            ]
        );
    }
}
