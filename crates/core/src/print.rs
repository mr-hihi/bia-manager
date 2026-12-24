use serde::{Deserialize, Serialize};

use crate::ids::{Id, UtcMs};
use crate::money::{MONEY_UNIT, Vnd, format_vnd};
use crate::sync::{fill_path_id, paths};

pub const RECEIPT_ROOT_ID: &str = "receipt";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintJobKind {
    Bill,
    Reprint,
    Temp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintJobStatus {
    Queued,
    Printing,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrintRequest {
    Bill { bill_id: Id },
    Reprint { bill_id: Id },
    Temp { session_id: Id },
}

impl PrintRequest {
    pub fn kind(&self) -> PrintJobKind {
        match self {
            PrintRequest::Bill { .. } => PrintJobKind::Bill,
            PrintRequest::Reprint { .. } => PrintJobKind::Reprint,
            PrintRequest::Temp { .. } => PrintJobKind::Temp,
        }
    }

    pub fn bill_id(&self) -> Option<&Id> {
        match self {
            PrintRequest::Bill { bill_id } | PrintRequest::Reprint { bill_id } => Some(bill_id),
            PrintRequest::Temp { .. } => None,
        }
    }

    pub fn session_id(&self) -> Option<&Id> {
        match self {
            PrintRequest::Temp { session_id } => Some(session_id),
            PrintRequest::Bill { .. } | PrintRequest::Reprint { .. } => None,
        }
    }

    pub fn build_receipt_path(&self) -> String {
        match self {
            PrintRequest::Bill { bill_id } | PrintRequest::Reprint { bill_id } => {
                fill_path_id(paths::PRINT_BILL, bill_id)
            }
            PrintRequest::Temp { session_id } => fill_path_id(paths::PRINT_SESSION, session_id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintJob {
    pub id: Id,
    pub request: PrintRequest,
    pub status: PrintJobStatus,
    pub created_at: UtcMs,
    pub attempts: u32,
    pub error: Option<String>,
}

impl PrintJob {
    pub fn new_queued(request: PrintRequest, created_at: UtcMs) -> PrintJob {
        PrintJob {
            id: Id::new_v7(),
            request,
            status: PrintJobStatus::Queued,
            created_at,
            attempts: 0,
            error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintFailure {
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankAccount {
    pub id: Id,
    pub bank_bin: String,
    pub bank_name: String,
    pub account_no: String,
    pub account_name: String,
    pub max_amount: Option<Vnd>,
}

impl BankAccount {
    pub fn bank_and_number(&self) -> String {
        format!("{} {}", self.bank_name, self.account_no)
    }

    fn upper_limit(&self) -> Vnd {
        self.max_amount.unwrap_or(Vnd::MAX)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankAccountForm {
    pub bank_bin: String,
    pub bank_name: String,
    pub account_no: String,
    pub account_name: String,
    pub max_amount: Option<Vnd>,
}

impl BankAccountForm {
    pub fn into_account(self, id: Id) -> BankAccount {
        BankAccount {
            id,
            bank_bin: self.bank_bin,
            bank_name: self.bank_name,
            account_no: self.account_no,
            account_name: self.account_name,
            max_amount: self.max_amount,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankSettings {
    pub accounts: Vec<BankAccount>,
    pub qr_on_receipt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptQr {
    pub qr_on_receipt: bool,
}

/// A bill above every limit still goes to the account with the highest one, so a transfer bill
/// always has an account to pay into.
pub fn pick_bank_account(accounts: &[BankAccount], total: Vnd) -> Option<&BankAccount> {
    accounts
        .iter()
        .filter(|account| total <= account.upper_limit())
        .min_by_key(|account| account.upper_limit())
        .or_else(|| accounts.iter().max_by_key(|account| account.upper_limit()))
}

/// Words the bills each account takes under [`pick_bank_account`]. The accounts come in the order
/// of their limits, the one without a limit last.
pub fn describe_bank_ranges(accounts: &[BankAccount]) -> Vec<String> {
    let lower_limits = [None]
        .into_iter()
        .chain(accounts.iter().map(|account| account.max_amount));
    let last_index = accounts.len().saturating_sub(1);
    accounts
        .iter()
        .zip(lower_limits)
        .enumerate()
        .map(|(index, (account, above))| {
            let up_to = account.max_amount.filter(|_| index < last_index);
            describe_bank_range(above, up_to)
        })
        .collect()
}

fn describe_bank_range(above: Option<Vnd>, up_to: Option<Vnd>) -> String {
    let word = |amount: Vnd| format!("{}{MONEY_UNIT}", format_vnd(amount));
    match (above, up_to) {
        (None, None) => String::from("Mọi hóa đơn"),
        (None, Some(up_to)) => format!("Hóa đơn đến {}", word(up_to)),
        (Some(above), Some(up_to)) => format!("Trên {} đến {}", word(above), word(up_to)),
        (Some(above), None) => format!("Trên {}", word(above)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bank {
    pub short_name: &'static str,
    pub name: &'static str,
    pub bin: &'static str,
}

pub const BANKS: [Bank; 10] = [
    Bank {
        short_name: "Vietcombank",
        name: "Ngân hàng TMCP Ngoại thương Việt Nam",
        bin: "970436",
    },
    Bank {
        short_name: "VietinBank",
        name: "Ngân hàng TMCP Công thương Việt Nam",
        bin: "970415",
    },
    Bank {
        short_name: "BIDV",
        name: "Ngân hàng TMCP Đầu tư và Phát triển Việt Nam",
        bin: "970418",
    },
    Bank {
        short_name: "Agribank",
        name: "Ngân hàng Nông nghiệp và Phát triển Nông thôn Việt Nam",
        bin: "970405",
    },
    Bank {
        short_name: "Techcombank",
        name: "Ngân hàng TMCP Kỹ thương Việt Nam",
        bin: "970407",
    },
    Bank {
        short_name: "MB",
        name: "Ngân hàng TMCP Quân đội",
        bin: "970422",
    },
    Bank {
        short_name: "ACB",
        name: "Ngân hàng TMCP Á Châu",
        bin: "970416",
    },
    Bank {
        short_name: "VPBank",
        name: "Ngân hàng TMCP Việt Nam Thịnh Vượng",
        bin: "970432",
    },
    Bank {
        short_name: "TPBank",
        name: "Ngân hàng TMCP Tiên Phong",
        bin: "970423",
    },
    Bank {
        short_name: "Sacombank",
        name: "Ngân hàng TMCP Sài Gòn Thương Tín",
        bin: "970403",
    },
];

pub fn find_bank_by_bin(bin: &str) -> Option<&'static Bank> {
    BANKS.iter().find(|bank| bank.bin == bin)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn every_request() -> [PrintRequest; 3] {
        [
            PrintRequest::Bill {
                bill_id: Id::from("b-1"),
            },
            PrintRequest::Reprint {
                bill_id: Id::from("b-1"),
            },
            PrintRequest::Temp {
                session_id: Id::from("s-1"),
            },
        ]
    }

    #[test]
    fn a_print_request_serializes_flat_with_its_kind_tag() {
        assert_eq!(
            every_request().map(|request| serde_json::to_value(request).unwrap()),
            [
                json!({ "kind": "bill", "bill_id": "b-1" }),
                json!({ "kind": "reprint", "bill_id": "b-1" }),
                json!({ "kind": "temp", "session_id": "s-1" }),
            ]
        );
    }

    #[test]
    fn each_request_names_its_kind_and_target() {
        assert_eq!(
            every_request().map(|request| (
                request.kind(),
                request.bill_id().cloned(),
                request.session_id().cloned()
            )),
            [
                (PrintJobKind::Bill, Some(Id::from("b-1")), None),
                (PrintJobKind::Reprint, Some(Id::from("b-1")), None),
                (PrintJobKind::Temp, None, Some(Id::from("s-1"))),
            ]
        );
    }

    #[test]
    fn a_bill_prints_from_its_bill_page_and_a_temp_from_its_session_page() {
        assert_eq!(
            every_request().map(|request| request.build_receipt_path()),
            ["/print/bill/b-1", "/print/bill/b-1", "/print/session/s-1"]
        );
    }

    #[test]
    fn a_new_job_waits_in_the_queue_with_no_attempt() {
        let job = PrintJob::new_queued(every_request()[1].clone(), UtcMs(5));
        assert_eq!(
            (job.status, job.created_at, job.attempts, job.error),
            (PrintJobStatus::Queued, UtcMs(5), 0, None)
        );
    }

    #[test]
    fn a_bank_is_found_by_its_bin() {
        assert_eq!(
            find_bank_by_bin("970422").map(|bank| bank.short_name),
            Some("MB")
        );
        assert_eq!(find_bank_by_bin("123456"), None);
    }

    fn accounts_up_to(limits: &[Option<Vnd>]) -> Vec<BankAccount> {
        limits
            .iter()
            .map(|&max_amount| {
                BankAccountForm {
                    bank_bin: String::from("970436"),
                    bank_name: String::from("Vietcombank"),
                    account_no: String::from("0011001234567"),
                    account_name: String::from("NGUYEN VAN A"),
                    max_amount,
                }
                .into_account(Id::new_v7())
            })
            .collect()
    }

    fn picked_limits(limits: &[Option<Vnd>]) -> [Option<Option<Vnd>>; 4] {
        let accounts = accounts_up_to(limits);
        [200_000, 200_001, 1_000_000, 1_000_001]
            .map(|total| pick_bank_account(&accounts, total).map(|account| account.max_amount))
    }

    #[test]
    fn a_bill_goes_to_the_account_with_the_smallest_limit_that_covers_it() {
        assert_eq!(
            picked_limits(&[Some(200_000), Some(1_000_000), None]),
            [
                Some(Some(200_000)),
                Some(Some(1_000_000)),
                Some(Some(1_000_000)),
                Some(None),
            ]
        );
    }

    #[test]
    fn a_bill_above_every_limit_goes_to_the_account_with_the_highest_one() {
        assert_eq!(
            picked_limits(&[Some(200_000), Some(1_000_000)]),
            [
                Some(Some(200_000)),
                Some(Some(1_000_000)),
                Some(Some(1_000_000)),
                Some(Some(1_000_000)),
            ]
        );
    }

    #[test]
    fn the_order_the_accounts_were_added_in_does_not_matter() {
        assert_eq!(
            picked_limits(&[None, Some(1_000_000), Some(200_000)]),
            picked_limits(&[Some(200_000), Some(1_000_000), None])
        );
        assert_eq!(
            picked_limits(&[Some(1_000_000), Some(200_000)]),
            picked_limits(&[Some(200_000), Some(1_000_000)])
        );
    }

    #[test]
    fn a_club_without_an_account_has_none_to_pick() {
        assert_eq!(picked_limits(&[]), [None; 4]);
    }

    #[test]
    fn an_account_is_named_by_its_bank_and_number() {
        assert_eq!(
            accounts_up_to(&[None])[0].bank_and_number(),
            "Vietcombank 0011001234567"
        );
    }

    #[test]
    fn each_account_says_which_bills_it_takes() {
        let ranges = |limits: &[Option<Vnd>]| describe_bank_ranges(&accounts_up_to(limits));
        assert_eq!(ranges(&[]), Vec::<String>::new());
        assert_eq!(ranges(&[None]), ["Mọi hóa đơn"]);
        assert_eq!(ranges(&[Some(200_000)]), ["Mọi hóa đơn"]);
        assert_eq!(
            ranges(&[Some(200_000), Some(1_000_000), None]),
            [
                "Hóa đơn đến 200.000đ",
                "Trên 200.000đ đến 1.000.000đ",
                "Trên 1.000.000đ",
            ]
        );
        assert_eq!(
            ranges(&[Some(200_000), Some(1_000_000)]),
            ["Hóa đơn đến 200.000đ", "Trên 200.000đ"]
        );
    }

    #[test]
    fn statuses_serialize_in_snake_case() {
        assert_eq!(
            [
                PrintJobStatus::Queued,
                PrintJobStatus::Printing,
                PrintJobStatus::Done,
                PrintJobStatus::Failed
            ]
            .map(|status| serde_json::to_value(status).unwrap()),
            [
                json!("queued"),
                json!("printing"),
                json!("done"),
                json!("failed")
            ]
        );
    }
}
