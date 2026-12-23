use bia_core::attendance::{AttendanceList, AttendanceRow, describe_minutes};
use bia_core::clock::LocalClock;
use rust_xlsxwriter::Workbook;

use crate::tax::xlsx::{Formats, Page, XlsxResult, describe_day};

const SHEET_NAME: &str = "Gio-cong";
const COLUMNS: [(&str, f64); 10] = [
    ("Ngày", 12.0),
    ("Nhân viên", 24.0),
    ("Giờ vào", 18.0),
    ("Giờ về", 18.0),
    ("Số phút", 10.0),
    ("Thời gian", 18.0),
    ("Vào bằng", 14.0),
    ("Về bằng", 14.0),
    ("Trạng thái", 16.0),
    ("Lý do sửa", 40.0),
];
const TITLE_ROW: u32 = 0;
const HEADING_ROW: u32 = 2;
const MINUTES_COLUMN: u16 = 4;

pub fn build_workbook(list: &AttendanceList, clock: &LocalClock) -> XlsxResult<Vec<u8>> {
    let mut workbook = Workbook::new();
    let formats = Formats::default();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name(SHEET_NAME)?;
    let mut page = Page {
        sheet: worksheet,
        formats: &formats,
        columns: COLUMNS.len() as u16,
    };
    page.title_line(TITLE_ROW, "GIỜ CÔNG NHÂN VIÊN")?;
    for (column, (title, width)) in (0_u16..).zip(COLUMNS) {
        page.sheet.set_column_width(column, width)?;
        page.heading(HEADING_ROW, column, title)?;
    }
    let mut row = HEADING_ROW + 1;
    for line in &list.rows {
        write_line(&mut page, row, line, clock)?;
        row += 1;
    }
    page.total_label(row, MINUTES_COLUMN - 1, "Tổng cộng")?;
    page.total_money(row, MINUTES_COLUMN, list.total_minutes)?;
    page.total_text(
        row,
        MINUTES_COLUMN + 1,
        &describe_minutes(list.total_minutes),
    )?;
    workbook.save_to_buffer()
}

fn write_line(
    page: &mut Page,
    row: u32,
    line: &AttendanceRow,
    clock: &LocalClock,
) -> XlsxResult<()> {
    let clock_out = line
        .clock_out_at
        .map(|at| clock.describe_date_time(at))
        .unwrap_or_default();
    page.text(row, 0, &describe_day(line.day))?;
    page.text(row, 1, &line.staff_name)?;
    page.text(row, 2, &clock.describe_date_time(line.clock_in_at))?;
    page.text(row, 3, &clock_out)?;
    match line.minutes {
        Some(minutes) => page.money(row, MINUTES_COLUMN, minutes)?,
        None => page.text(row, MINUTES_COLUMN, "")?,
    }
    page.text(
        row,
        5,
        &line.minutes.map(describe_minutes).unwrap_or_default(),
    )?;
    page.text(row, 6, line.way_in.label())?;
    page.text(row, 7, line.way_out.map_or("", |way| way.label()))?;
    page.text(row, 8, line.status.label())?;
    page.text(row, 9, line.reason.as_deref().unwrap_or_default())
}
