use bia_core::bill::TAX_GROUP_COUNT;
use bia_core::catalog::TaxGroup;
use bia_core::clock::{LocalClock, Period};
use bia_core::money::Vnd;
use bia_core::ops::name_pay_method;
use bia_core::tax::summary::describe_tax_period;
use rust_xlsxwriter::Workbook;

use super::xlsx::{Formats, Page, XlsxResult};
use crate::store::tax::TaxBillRow;

pub const BILL_SHEET: &str = "Chi-tiet-bill";
const COLUMN_WIDTHS: [f64; 11] = [
    14.0, 18.0, 16.0, 16.0, 16.0, 16.0, 16.0, 16.0, 14.0, 14.0, 30.0,
];
const PAID_LABEL: &str = "Đã thanh toán";
const CANCELLED_LABEL: &str = "Đã hủy";
const FIRST_GROUP_COLUMN: u16 = 3;
const TOTAL_COLUMN: u16 = FIRST_GROUP_COLUMN + TAX_GROUP_COUNT as u16;
const METHOD_COLUMN: u16 = TOTAL_COLUMN + 1;
const STATUS_COLUMN: u16 = METHOD_COLUMN + 1;
const REASON_COLUMN: u16 = STATUS_COLUMN + 1;
const NOTE_LINE: &str = "Số tiền theo nhóm đã gồm thuế và đã trừ giảm giá. Hóa đơn đã hủy được liệt kê để đối chiếu và không cộng vào doanh thu.";

pub struct BillSheet<'a> {
    pub bills: &'a [TaxBillRow],
    pub clock: &'a LocalClock,
    pub period: Period,
}

pub fn write_bill_sheet(workbook: &mut Workbook, sheet: &BillSheet) -> XlsxResult<()> {
    let formats = Formats::default();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name(BILL_SHEET)?;
    for (column, width) in COLUMN_WIDTHS.iter().enumerate() {
        worksheet.set_column_width(column as u16, *width)?;
    }
    let mut page = Page {
        sheet: worksheet,
        formats: &formats,
        columns: COLUMN_WIDTHS.len() as u16,
    };
    page.bold_line(
        0,
        &format!("CHI TIẾT HÓA ĐƠN — {}", describe_tax_period(sheet.period)),
    )?;
    page.plain_line(1, NOTE_LINE)?;
    write_bill_headings(&mut page, 3)?;
    let mut row = 4;
    let mut paid_by_group = [0; TAX_GROUP_COUNT];
    for bill in sheet.bills {
        write_bill_row(&mut page, row, bill, sheet.clock)?;
        if !bill.row.is_cancelled() {
            for (sum, amount) in paid_by_group.iter_mut().zip(bill.by_group) {
                *sum += amount;
            }
        }
        row += 1;
    }
    write_paid_totals(&mut page, row, &paid_by_group)
}

fn write_bill_headings(page: &mut Page, row: u32) -> XlsxResult<()> {
    let group_labels = TaxGroup::ALL.map(TaxGroup::label);
    let headings = ["Số hóa đơn", "Thời gian thanh toán", "Bàn"]
        .into_iter()
        .chain(group_labels)
        .chain(["Tổng cộng", "Hình thức", "Trạng thái", "Lý do hủy"]);
    for (column, title) in headings.enumerate() {
        page.heading(row, column as u16, title)?;
    }
    Ok(())
}

fn write_bill_row(
    page: &mut Page,
    row: u32,
    bill: &TaxBillRow,
    clock: &LocalClock,
) -> XlsxResult<()> {
    let line = &bill.row;
    page.text(row, 0, &line.describe_number())?;
    page.text(row, 1, &clock.describe_date_time(line.paid_at))?;
    page.text(row, 2, &line.table_name)?;
    for (offset, amount) in bill.by_group.iter().enumerate() {
        page.money(row, FIRST_GROUP_COLUMN + offset as u16, *amount)?;
    }
    page.money(row, TOTAL_COLUMN, line.total)?;
    page.text(row, METHOD_COLUMN, name_pay_method(line.method))?;
    let (status, reason) = match &line.cancellation {
        Some(cancellation) => (CANCELLED_LABEL, cancellation.reason.as_str()),
        None => (PAID_LABEL, ""),
    };
    page.text(row, STATUS_COLUMN, status)?;
    page.text(row, REASON_COLUMN, reason)
}

fn write_paid_totals(
    page: &mut Page,
    row: u32,
    paid_by_group: &[Vnd; TAX_GROUP_COUNT],
) -> XlsxResult<()> {
    page.total_label(
        row,
        FIRST_GROUP_COLUMN - 1,
        "Cộng các hóa đơn đã thanh toán",
    )?;
    for (offset, amount) in paid_by_group.iter().enumerate() {
        page.total_money(row, FIRST_GROUP_COLUMN + offset as u16, *amount)?;
    }
    page.total_money(row, TOTAL_COLUMN, paid_by_group.iter().sum())
}

#[cfg(test)]
mod tests {
    use bia_core::bill_list::{BillCancellation, BillRow};
    use bia_core::ids::{Id, UtcMs};
    use bia_core::ops::PayMethod;

    use super::*;
    use bia_core::clock::PeriodKind;

    use crate::reports::test_support::{date, on_day};
    use crate::tax::readback::{find_sheet, read_workbook};

    fn bill_row(number: Option<i64>, paid_at: UtcMs, method: PayMethod) -> BillRow {
        BillRow {
            id: Id::from("bill"),
            bill_no: number,
            provisional_code: String::from("9c0d-4"),
            paid_at,
            table_name: String::from("Bàn 1"),
            customer_name: None,
            cashier_name: String::from("Thu ngân 1"),
            promotion_name: None,
            method,
            total_game: 0,
            total_product: 0,
            discount: 0,
            total: 0,
            cancellation: None,
        }
    }

    fn paid_bill(number: Option<i64>, by_group: [Vnd; TAX_GROUP_COUNT]) -> TaxBillRow {
        let mut row = bill_row(number, on_day(0, 20, 5), PayMethod::Cash);
        row.total = by_group.iter().sum();
        TaxBillRow { row, by_group }
    }

    fn cancelled_bill(by_group: [Vnd; TAX_GROUP_COUNT]) -> TaxBillRow {
        let mut row = bill_row(Some(12), on_day(1, 9, 30), PayMethod::Transfer);
        row.total = by_group.iter().sum();
        row.cancellation = Some(BillCancellation {
            reason: String::from("Nhập nhầm"),
            by_name: String::from("Giám đốc"),
            at: on_day(1, 10, 0),
        });
        TaxBillRow { row, by_group }
    }

    fn sheet_rows(bills: &[TaxBillRow]) -> Vec<Vec<String>> {
        let clock = LocalClock::default();
        let mut workbook = Workbook::new();
        write_bill_sheet(
            &mut workbook,
            &BillSheet {
                bills,
                clock: &clock,
                period: Period::containing(PeriodKind::Month, date(0)),
            },
        )
        .unwrap();
        let sheets = read_workbook(&workbook.save_to_buffer().unwrap());
        find_sheet(&sheets, BILL_SHEET)
            .rows()
            .into_iter()
            .map(|values| values.into_iter().map(str::to_owned).collect())
            .collect()
    }

    #[test]
    fn the_bill_sheet_lists_paid_and_cancelled_bills_but_sums_only_the_paid_ones() {
        let rows = sheet_rows(&[
            paid_bill(Some(7), [10_000, 200_000, 30_000, 0]),
            paid_bill(None, [0, 50_000, 0, 5_000]),
            cancelled_bill([0, 900_000, 0, 0]),
        ]);
        assert_eq!(
            rows,
            vec![
                vec!["CHI TIẾT HÓA ĐƠN — Tháng 12/2026"],
                vec![NOTE_LINE],
                vec![
                    "Số hóa đơn",
                    "Thời gian thanh toán",
                    "Bàn",
                    "Hàng hóa",
                    "Dịch vụ — bi-a",
                    "Ăn uống tại bàn",
                    "Khác",
                    "Tổng cộng",
                    "Hình thức",
                    "Trạng thái",
                    "Lý do hủy",
                ],
                vec![
                    "7",
                    "12/12/2026 20:05",
                    "Bàn 1",
                    "10000",
                    "200000",
                    "30000",
                    "0",
                    "240000",
                    "tiền mặt",
                    "Đã thanh toán",
                ],
                vec![
                    "9c0d-4",
                    "12/12/2026 20:05",
                    "Bàn 1",
                    "0",
                    "50000",
                    "0",
                    "5000",
                    "55000",
                    "tiền mặt",
                    "Đã thanh toán",
                ],
                vec![
                    "12",
                    "13/12/2026 09:30",
                    "Bàn 1",
                    "0",
                    "900000",
                    "0",
                    "0",
                    "900000",
                    "chuyển khoản",
                    "Đã hủy",
                    "Nhập nhầm",
                ],
                vec![
                    "Cộng các hóa đơn đã thanh toán",
                    "10000",
                    "250000",
                    "30000",
                    "5000",
                    "295000",
                ],
            ]
        );
    }
}
