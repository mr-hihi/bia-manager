use bia_core::attendance::describe_minutes;
use bia_core::payroll::{PayMonth, PayrollSheet};
use rust_xlsxwriter::Workbook;

use crate::tax::xlsx::{Formats, Page, XlsxResult};

const SHEET_NAME: &str = "Bang-luong";
const COLUMNS: [(&str, f64); 7] = [
    ("Nhân viên", 24.0),
    ("Giờ công", 18.0),
    ("Tiền lương", 16.0),
    ("Thưởng / trừ", 16.0),
    ("Ghi chú thưởng / trừ", 32.0),
    ("Thực nhận", 16.0),
    ("Lưu ý", 36.0),
];
const TITLE_ROW: u32 = 0;
const HEADING_ROW: u32 = 3;

pub fn build_workbook(month: PayMonth, sheet: &PayrollSheet) -> XlsxResult<Vec<u8>> {
    let mut workbook = Workbook::new();
    let formats = Formats::default();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name(SHEET_NAME)?;
    let mut page = Page {
        sheet: worksheet,
        formats: &formats,
        columns: COLUMNS.len() as u16,
    };
    page.title_line(
        TITLE_ROW,
        &format!("BẢNG LƯƠNG {}", month.label().to_uppercase()),
    )?;
    page.centered_line(
        TITLE_ROW + 1,
        if sheet.closed {
            "Đã chốt"
        } else {
            "Chưa chốt"
        },
    )?;
    for (column, (title, width)) in (0_u16..).zip(COLUMNS) {
        page.sheet.set_column_width(column, width)?;
        page.heading(HEADING_ROW, column, title)?;
    }
    let mut row = HEADING_ROW + 1;
    for line in &sheet.rows {
        page.text(row, 0, &line.staff_name)?;
        page.text(row, 1, &describe_minutes(line.minutes))?;
        page.money(row, 2, line.pay)?;
        page.money(row, 3, line.adjustment)?;
        page.text(row, 4, &line.adjustment_note)?;
        page.money(row, 5, line.total)?;
        page.text(row, 6, &line.warnings().join("; "))?;
        row += 1;
    }
    page.total_text(row, 0, "Tổng cộng")?;
    page.total_text(
        row,
        1,
        &describe_minutes(sheet.rows.iter().map(|line| line.minutes).sum()),
    )?;
    page.total_money(row, 2, sheet.rows.iter().map(|line| line.pay).sum())?;
    page.total_money(row, 3, sheet.total_adjustment())?;
    page.total_text(row, 4, "")?;
    page.total_money(row, 5, sheet.total())?;
    page.total_text(row, 6, "")?;
    workbook.save_to_buffer()
}
