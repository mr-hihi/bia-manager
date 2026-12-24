use bia_core::clock::LocalClock;
use bia_core::report::{
    DAY_AMOUNT_COUNT, DAY_TABLE_HEADERS, DAY_TABLE_TOTAL_LABEL, DayRow, describe_day_table_title,
};
use chrono::NaiveDate;
use rust_xlsxwriter::Workbook;

use crate::tax::xlsx::{Formats, Page, XlsxResult};

const SHEET_NAME: &str = "Doanh-thu";
const COLUMN_WIDTHS: [f64; DAY_TABLE_HEADERS.len()] =
    [6.0, 24.0, 24.0, 15.0, 15.0, 15.0, 15.0, 15.0, 15.0];
const TITLE_ROW: u32 = 0;
const HEADING_ROW: u32 = 1;
const NET_COLUMN: u16 = DAY_TABLE_HEADERS.len() as u16 - 1;
const TOTAL_LABEL_COLUMN: u16 = NET_COLUMN - 1;
const FIRST_AMOUNT_COLUMN: u16 = (DAY_TABLE_HEADERS.len() - DAY_AMOUNT_COUNT) as u16;

pub fn build_workbook(
    from: NaiveDate,
    to: NaiveDate,
    rows: &[DayRow],
    clock: &LocalClock,
) -> XlsxResult<Vec<u8>> {
    let mut workbook = Workbook::new();
    let formats = Formats::default();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name(SHEET_NAME)?;
    let mut page = Page {
        sheet: worksheet,
        formats: &formats,
        columns: DAY_TABLE_HEADERS.len() as u16,
    };
    page.title_line(TITLE_ROW, &describe_day_table_title(from, to, clock))?;
    for ((column, title), width) in (0_u16..).zip(DAY_TABLE_HEADERS).zip(COLUMN_WIDTHS) {
        page.sheet.set_column_width(column, width)?;
        page.heading(HEADING_ROW, column, title)?;
    }
    for (number, day) in (1_u32..).zip(rows) {
        write_day(&mut page, number, day, clock)?;
    }
    let total_row = HEADING_ROW + rows.len() as u32 + 1;
    page.total_text(total_row, TOTAL_LABEL_COLUMN, DAY_TABLE_TOTAL_LABEL)?;
    page.total_money(
        total_row,
        NET_COLUMN,
        rows.iter().map(DayRow::net_received).sum(),
    )?;
    workbook.save_to_buffer()
}

fn write_day(page: &mut Page, number: u32, day: &DayRow, clock: &LocalClock) -> XlsxResult<()> {
    let row = HEADING_ROW + number;
    let (start, end) = clock.describe_business_day(day.day);
    page.sheet
        .write_number_with_format(row, 0, number, &page.formats.text)?;
    page.text(row, 1, &start)?;
    page.text(row, 2, &end)?;
    for (column, amount) in (FIRST_AMOUNT_COLUMN..).zip(day.amounts()) {
        page.money(row, column, amount)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reports::test_support::date;
    use crate::tax::readback::{find_sheet, read_workbook};

    fn workbook_of_two_days() -> Vec<u8> {
        let rows = [
            DayRow {
                day: date(0),
                game: 200_000,
                product: 40_000,
                discount_game: 20_000,
                discount_product: 5_000,
                received: 215_000,
                purchases: 65_000,
            },
            DayRow {
                day: date(1),
                purchases: 7_000,
                ..DayRow::default()
            },
        ];
        build_workbook(date(0), date(1), &rows, &LocalClock::default()).unwrap()
    }

    #[test]
    fn the_file_holds_the_title_the_nine_columns_one_row_per_day_and_the_net_total() {
        let sheets = read_workbook(&workbook_of_two_days());
        assert_eq!(
            find_sheet(&sheets, SHEET_NAME).rows(),
            vec![
                vec!["Báo Cáo Doanh Thu Từ 08:00:00 12/12/2026 đến 07:59:00 14/12/2026"],
                DAY_TABLE_HEADERS.to_vec(),
                vec![
                    "1",
                    "12/12/2026 8:00:00 SA",
                    "13/12/2026 7:59:00 SA",
                    "200000",
                    "40000",
                    "20000",
                    "5000",
                    "65000",
                    "150000",
                ],
                vec![
                    "2",
                    "13/12/2026 8:00:00 SA",
                    "14/12/2026 7:59:00 SA",
                    "0",
                    "0",
                    "0",
                    "0",
                    "7000",
                    "-7000",
                ],
                vec!["Tổng cộng", "143000"],
            ]
        );
    }

    #[test]
    fn the_total_stands_under_the_net_column_with_its_label_under_the_purchases() {
        let sheets = read_workbook(&workbook_of_two_days());
        let sheet = find_sheet(&sheets, SHEET_NAME);
        assert_eq!(
            ["H2", "H5", "I2", "I5"].map(|reference| sheet.cell(reference)),
            ["Mua Đồ", "Tổng cộng", "Thực Thu", "143000"]
        );
    }
}
