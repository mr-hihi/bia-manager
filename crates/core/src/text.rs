const COMBINING_MARKS: std::ops::RangeInclusive<char> = '\u{0300}'..='\u{036F}';

const LETTER_FOLDS: [(&str, char); 7] = [
    ("àáảãạăằắẳẵặâầấẩẫậ", 'a'),
    ("èéẻẽẹêềếểễệ", 'e'),
    ("ìíỉĩị", 'i'),
    ("òóỏõọôồốổỗộơờớởỡợ", 'o'),
    ("ùúủũụưừứửữự", 'u'),
    ("ỳýỷỹỵ", 'y'),
    ("đ", 'd'),
];

pub fn fold(text: &str) -> String {
    let folded: String = text
        .to_lowercase()
        .chars()
        .filter(|letter| !COMBINING_MARKS.contains(letter))
        .map(fold_letter)
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fold_letter(letter: char) -> char {
    LETTER_FOLDS
        .iter()
        .find(|(variants, _)| variants.contains(letter))
        .map_or(letter, |&(_, base)| base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_lowercases_and_strips_vietnamese_accents() {
        assert_eq!(fold("Cà Phê Đá"), "ca phe da");
        assert_eq!(fold("Bánh Mì Ốp La"), "banh mi op la");
        assert_eq!(fold("NƯỚC SUỐI"), "nuoc suoi");
    }

    #[test]
    fn fold_covers_every_tone_of_every_vowel() {
        assert_eq!(
            fold("ÀÁẢÃẠĂẰẮẲẴẶÂẦẤẨẪẬ ÈÉẺẼẸÊỀẾỂỄỆ ÌÍỈĨỊ ÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢ ÙÚỦŨỤƯỪỨỬỮỰ ỲÝỶỸỴ Đ"),
            "aaaaaaaaaaaaaaaaa eeeeeeeeeee iiiii ooooooooooooooooo uuuuuuuuuuu yyyyy d"
        );
    }

    #[test]
    fn fold_strips_decomposed_combining_marks() {
        assert_eq!(fold("Ca\u{0300} Phe\u{0302}"), "ca phe");
    }

    #[test]
    fn fold_collapses_and_trims_whitespace() {
        assert_eq!(fold("  Bia \t  Hà   Nội \n"), "bia ha noi");
        assert_eq!(fold("   "), "");
    }

    #[test]
    fn fold_keeps_digits_and_other_characters() {
        assert_eq!(fold("Bàn 2 - VIP#1"), "ban 2 - vip#1");
    }
}
