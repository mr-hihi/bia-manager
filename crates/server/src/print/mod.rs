pub mod receipt;
pub mod vietqr;

use bia_core::ops::PayMethod;
use bia_core::print::BankAccount;

use crate::error::ApiResult;
use crate::qr::render_qr_svg;
use receipt::ReceiptData;
use vietqr::vietqr_payload;

pub fn render_transfer_qr(bank: &BankAccount, receipt: &ReceiptData) -> ApiResult<Option<String>> {
    let is_transfer = receipt.method == Some(PayMethod::Transfer);
    let is_wanted = is_transfer || bank.qr_on_receipt;
    if !is_wanted || receipt.draft.total <= 0 {
        return Ok(None);
    }
    let payload = vietqr_payload(
        &bank.bank_bin,
        &bank.account_no,
        receipt.draft.total,
        &describe_transfer_note(receipt),
    );
    render_qr_svg(&payload).map(Some)
}

fn describe_transfer_note(receipt: &ReceiptData) -> String {
    match &receipt.number {
        Some(number) => format!("HD {number}"),
        None => receipt.table_name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use bia_core::bill::BillDraft;
    use bia_core::ids::UtcMs;

    use super::*;
    use receipt::ReceiptKind;

    fn bank(qr_on_receipt: bool) -> BankAccount {
        BankAccount {
            bank_bin: String::from("970436"),
            bank_name: String::from("Vietcombank"),
            account_no: String::from("0011001234567"),
            account_name: String::from("NGUYEN VAN A"),
            qr_on_receipt,
        }
    }

    fn receipt(method: Option<PayMethod>, total: i64) -> ReceiptData {
        ReceiptData {
            kind: ReceiptKind::Final,
            number: Some(String::from("12")),
            at: UtcMs(0),
            table_name: String::from("Bàn 1"),
            staff_name: String::from("Thu ngân 1"),
            draft: BillDraft {
                total,
                ..BillDraft::default()
            },
            method,
        }
    }

    fn has_qr(qr_on_receipt: bool, method: Option<PayMethod>, total: i64) -> bool {
        render_transfer_qr(&bank(qr_on_receipt), &receipt(method, total))
            .unwrap()
            .is_some()
    }

    #[test]
    fn a_transfer_bill_always_carries_the_qr() {
        assert!(has_qr(false, Some(PayMethod::Transfer), 76_000));
    }

    #[test]
    fn a_cash_bill_carries_the_qr_only_when_the_club_asks_for_it_on_every_receipt() {
        assert_eq!(
            [false, true].map(|qr_on_receipt| has_qr(qr_on_receipt, Some(PayMethod::Cash), 76_000)),
            [false, true]
        );
    }

    #[test]
    fn a_free_bill_has_nothing_to_transfer() {
        assert!(!has_qr(true, Some(PayMethod::Transfer), 0));
    }

    #[test]
    fn the_transfer_note_names_the_bill_or_else_the_table() {
        assert_eq!(
            [
                describe_transfer_note(&receipt(None, 1)),
                describe_transfer_note(&ReceiptData {
                    number: None,
                    ..receipt(None, 1)
                })
            ],
            [String::from("HD 12"), String::from("Bàn 1")]
        );
    }
}
