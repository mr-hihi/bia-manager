use bia_core::money::Vnd;
use bia_core::text::fold;

const CRC_POLYNOMIAL: u16 = 0x1021;
const CRC_INITIAL: u16 = 0xFFFF;
const CRC_TOP_BIT: u16 = 0x8000;
const BITS_PER_BYTE: u32 = 8;
const MAX_NOTE_CHARS: usize = 25;
const NOTE_MARKS: [char; 2] = [' ', '-'];

mod tags {
    pub const PAYLOAD_FORMAT: &str = "00";
    pub const INITIATION_METHOD: &str = "01";
    pub const MERCHANT_ACCOUNT: &str = "38";
    pub const CURRENCY: &str = "53";
    pub const AMOUNT: &str = "54";
    pub const COUNTRY: &str = "58";
    pub const ADDITIONAL_DATA: &str = "62";
    pub const CRC: &str = "63";
    pub const PROVIDER_GUID: &str = "00";
    pub const BENEFICIARY: &str = "01";
    pub const SERVICE: &str = "02";
    pub const BANK_BIN: &str = "00";
    pub const ACCOUNT_NO: &str = "01";
    pub const PURPOSE: &str = "08";
}

mod values {
    pub const PAYLOAD_FORMAT: &str = "01";
    pub const DYNAMIC_QR: &str = "12";
    pub const NAPAS_GUID: &str = "A000000727";
    pub const TRANSFER_TO_ACCOUNT: &str = "QRIBFTTA";
    pub const VND: &str = "704";
    pub const VIETNAM: &str = "VN";
    pub const CRC_LENGTH: &str = "04";
}

pub fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut crc = CRC_INITIAL;
    for &byte in data {
        crc ^= u16::from(byte) << BITS_PER_BYTE;
        for _ in 0..BITS_PER_BYTE {
            crc = if crc & CRC_TOP_BIT == 0 {
                crc << 1
            } else {
                (crc << 1) ^ CRC_POLYNOMIAL
            };
        }
    }
    crc
}

pub fn vietqr_payload(bin: &str, account_no: &str, amount: Vnd, note: &str) -> String {
    let beneficiary = [tlv(tags::BANK_BIN, bin), tlv(tags::ACCOUNT_NO, account_no)].concat();
    let merchant_account = [
        tlv(tags::PROVIDER_GUID, values::NAPAS_GUID),
        tlv(tags::BENEFICIARY, &beneficiary),
        tlv(tags::SERVICE, values::TRANSFER_TO_ACCOUNT),
    ]
    .concat();
    let additional_data = tlv(tags::PURPOSE, &to_transfer_note(note));
    let mut payload = [
        tlv(tags::PAYLOAD_FORMAT, values::PAYLOAD_FORMAT),
        tlv(tags::INITIATION_METHOD, values::DYNAMIC_QR),
        tlv(tags::MERCHANT_ACCOUNT, &merchant_account),
        tlv(tags::CURRENCY, values::VND),
        tlv(tags::AMOUNT, &amount.max(0).to_string()),
        tlv(tags::COUNTRY, values::VIETNAM),
        tlv(tags::ADDITIONAL_DATA, &additional_data),
        format!("{}{}", tags::CRC, values::CRC_LENGTH),
    ]
    .concat();
    let crc = crc16_ccitt(payload.as_bytes());
    payload.push_str(&format!("{crc:04X}"));
    payload
}

fn tlv(tag: &str, value: &str) -> String {
    format!("{tag}{:02}{value}", value.len())
}

// Banking apps reject a transfer note with Vietnamese marks or symbols, and cut it at 25 characters.
fn to_transfer_note(note: &str) -> String {
    fold(note)
        .to_uppercase()
        .chars()
        .filter(|letter| letter.is_ascii_alphanumeric() || NOTE_MARKS.contains(letter))
        .take(MAX_NOTE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAYLOAD_CRC_CHARS: usize = 4;

    fn read_tlvs(text: &str) -> Vec<(String, String)> {
        let mut fields = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let (tag, after_tag) = rest.split_at(2);
            let (length, after_length) = after_tag.split_at(2);
            let (value, after_value) = after_length.split_at(length.parse().unwrap());
            fields.push((tag.to_owned(), value.to_owned()));
            rest = after_value;
        }
        fields
    }

    fn sample_payload() -> String {
        vietqr_payload("970436", "0011001234567", 76_000, "HĐ #12")
    }

    fn field_of(fields: &[(String, String)], tag: &str) -> String {
        fields
            .iter()
            .find(|(field_tag, _)| field_tag == tag)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }

    fn payload_body_and_crc() -> (String, String) {
        let payload = sample_payload();
        let (body, crc) = payload.split_at(payload.len() - PAYLOAD_CRC_CHARS);
        (body.to_owned(), crc.to_owned())
    }

    #[test]
    fn crc16_ccitt_matches_the_standard_check_value() {
        assert_eq!(crc16_ccitt(b"123456789"), 0x29B1);
    }

    #[test]
    fn the_payload_ends_with_the_crc_of_everything_before_it() {
        let (body, crc) = payload_body_and_crc();
        assert!(body.ends_with("6304"));
        assert_eq!(crc, format!("{:04X}", crc16_ccitt(body.as_bytes())));
    }

    #[test]
    fn every_field_length_matches_its_value() {
        let fields = read_tlvs(&sample_payload());
        assert_eq!(
            fields
                .iter()
                .map(|(tag, _)| tag.as_str())
                .collect::<Vec<_>>(),
            ["00", "01", "38", "53", "54", "58", "62", "63"]
        );
        assert_eq!(
            [
                field_of(&fields, "00"),
                field_of(&fields, "01"),
                field_of(&fields, "53"),
                field_of(&fields, "54"),
                field_of(&fields, "58"),
            ],
            ["01", "12", "704", "76000", "VN"].map(String::from)
        );
    }

    #[test]
    fn the_merchant_account_names_napas_the_bank_and_the_account() {
        let merchant = read_tlvs(&field_of(&read_tlvs(&sample_payload()), "38"));
        assert_eq!(
            merchant,
            vec![
                (String::from("00"), String::from("A000000727")),
                (
                    String::from("01"),
                    String::from("000697043601130011001234567")
                ),
                (String::from("02"), String::from("QRIBFTTA")),
            ]
        );
    }

    #[test]
    fn the_note_drops_vietnamese_marks_and_symbols() {
        let additional = read_tlvs(&field_of(&read_tlvs(&sample_payload()), "62"));
        assert_eq!(
            additional,
            vec![(String::from("08"), String::from("HD 12"))]
        );
    }

    #[test]
    fn a_long_note_is_cut_to_what_banking_apps_accept() {
        assert_eq!(
            to_transfer_note("Thanh toán hóa đơn bàn số 10 tối thứ bảy"),
            "THANH TOAN HOA DON BAN SO"
        );
    }
}
