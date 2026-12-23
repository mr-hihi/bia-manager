use bia_core::catalog::TaxGroup;
use bia_core::tax::summary::{TaxSummary, describe_tax_period};
use chrono::NaiveDate;
use rust_xlsxwriter::Workbook;

use super::TaxReport;
use super::xlsx::{
    BookHeader, Formats, HeadingArea, Page, SIGN_DATE_LINE, XlsxResult, describe_day, group_label,
    write_book_header, write_sign_block,
};

pub const S1A_SHEET: &str = "S1a-HKD";
pub const S2A_SHEET: &str = "S2a-HKD";
const CIRCULAR_LINE: &str =
    "(Kèm theo Thông tư số 152/2025/TT-BTC ngày 31 tháng 12 năm 2025 của Bộ trưởng Bộ Tài chính)";
const BOOK_TITLE: &str = "SỔ DOANH THU BÁN HÀNG HÓA, DỊCH VỤ";
const SIGN_LINES: [&str; 3] = [
    SIGN_DATE_LINE,
    "NGƯỜI ĐẠI DIỆN HỘ KINH DOANH/CÁ NHÂN KINH DOANH",
    "(Ký, ghi rõ họ tên, đóng dấu (nếu có))",
];
const S1A_WIDTHS: [f64; 3] = [14.0, 60.0, 20.0];
const S2A_WIDTHS: [f64; 4] = [16.0, 14.0, 55.0, 20.0];
const SIGN_GAP_ROWS: u32 = 2;

struct BookLayout<'a> {
    report: &'a TaxReport<'a>,
    sheet_name: &'a str,
    form: &'a str,
    widths: &'a [f64],
}

struct GroupBlock<'a> {
    number: usize,
    group: TaxGroup,
    summary: &'a TaxSummary,
}

fn describe_day_revenue(date: NaiveDate) -> String {
    format!(
        "Doanh thu bán hàng hóa, dịch vụ ngày {}",
        describe_day(date)
    )
}

fn describe_voucher(date: NaiveDate) -> String {
    format!("DT-{}", date.format("%Y%m%d"))
}

fn start_book<'a>(
    workbook: &'a mut Workbook,
    formats: &'a Formats,
    layout: &BookLayout,
) -> XlsxResult<(Page<'a>, u32)> {
    let sheet = workbook.add_worksheet();
    sheet.set_name(layout.sheet_name)?;
    for (column, width) in layout.widths.iter().enumerate() {
        sheet.set_column_width(column as u16, *width)?;
    }
    let mut page = Page {
        sheet,
        formats,
        columns: layout.widths.len() as u16,
    };
    let header = BookHeader {
        form: layout.form,
        circular: CIRCULAR_LINE,
        title: BOOK_TITLE,
        period_label: &describe_tax_period(layout.report.summary.period),
    };
    let first_row = write_book_header(&mut page, layout.report.club, &header)?;
    Ok((page, first_row))
}

fn write_headings(page: &mut Page, row: u32, titles: &[&str], codes: &[&str]) -> XlsxResult<u32> {
    for (column, title) in titles.iter().enumerate() {
        page.heading(row, column as u16, title)?;
    }
    for (column, code) in codes.iter().enumerate() {
        page.code(row + 1, column as u16, code)?;
    }
    Ok(row + 2)
}

pub fn write_s1a(workbook: &mut Workbook, report: &TaxReport) -> XlsxResult<()> {
    let formats = Formats::default();
    let layout = BookLayout {
        report,
        sheet_name: S1A_SHEET,
        form: "Mẫu số S1a-HKD",
        widths: &S1A_WIDTHS,
    };
    let (mut page, first_row) = start_book(workbook, &formats, &layout)?;
    let mut row = write_headings(
        &mut page,
        first_row,
        &["Ngày tháng", "Diễn giải", "Số tiền"],
        &["A", "B", "1"],
    )?;
    for day in &report.summary.days {
        page.text(row, 0, &describe_day(day.date))?;
        page.text(row, 1, &describe_day_revenue(day.date))?;
        page.money(row, 2, day.total)?;
        row += 1;
    }
    page.total_label(row, 1, "Tổng cộng")?;
    page.total_money(row, 2, report.summary.total)?;
    write_sign_block(&mut page, row + SIGN_GAP_ROWS, &SIGN_LINES)?;
    Ok(())
}

pub fn write_s2a(workbook: &mut Workbook, report: &TaxReport) -> XlsxResult<()> {
    let formats = Formats::default();
    let layout = BookLayout {
        report,
        sheet_name: S2A_SHEET,
        form: "Mẫu số S2a-HKD",
        widths: &S2A_WIDTHS,
    };
    let (mut page, first_row) = start_book(workbook, &formats, &layout)?;
    let mut row = write_s2a_headings(&mut page, first_row)?;
    let groups_with_revenue = TaxGroup::ALL
        .into_iter()
        .filter(|group| report.summary.by_group[group.index()] != 0);
    for (position, group) in groups_with_revenue.enumerate() {
        let block = GroupBlock {
            number: position + 1,
            group,
            summary: report.summary,
        };
        row = write_group_block(&mut page, row, &block)?;
    }
    row = write_tax_totals(&mut page, row, report.summary)?;
    write_sign_block(&mut page, row + SIGN_GAP_ROWS, &SIGN_LINES)?;
    Ok(())
}

fn write_s2a_headings(page: &mut Page, row: u32) -> XlsxResult<u32> {
    page.merged_heading(
        HeadingArea {
            first_row: row,
            first_column: 0,
            last_row: row,
            last_column: 1,
        },
        "Chứng từ",
    )?;
    for (column, title) in [(2, "Diễn giải"), (3, "Số tiền")] {
        page.merged_heading(
            HeadingArea {
                first_row: row,
                first_column: column,
                last_row: row + 1,
                last_column: column,
            },
            title,
        )?;
    }
    write_headings(
        page,
        row + 1,
        &["Số hiệu", "Ngày, tháng"],
        &["A", "B", "C", "1"],
    )
}

fn write_group_block(page: &mut Page, first_row: u32, block: &GroupBlock) -> XlsxResult<u32> {
    let index = block.group.index();
    page.bold_line(
        first_row,
        &format!("{}. Ngành nghề {}", block.number, group_label(block.group)),
    )?;
    let mut row = first_row + 1;
    for day in block
        .summary
        .days
        .iter()
        .filter(|day| day.by_group[index] != 0)
    {
        page.text(row, 0, &describe_voucher(day.date))?;
        page.text(row, 1, &describe_day(day.date))?;
        page.text(row, 2, &describe_day_revenue(day.date))?;
        page.money(row, 3, day.by_group[index])?;
        row += 1;
    }
    let totals = [
        ("Tổng cộng (1)", block.summary.by_group[index]),
        ("Thuế GTGT", block.summary.vat[index]),
        ("Thuế TNCN", block.summary.pit[index]),
    ];
    for (label, amount) in totals {
        page.total_label(row, 2, label)?;
        page.total_money(row, 3, amount)?;
        row += 1;
    }
    Ok(row)
}

fn write_tax_totals(page: &mut Page, first_row: u32, summary: &TaxSummary) -> XlsxResult<u32> {
    let mut totals = vec![
        ("Tổng số thuế GTGT phải nộp", summary.vat_total()),
        ("Tổng số thuế TNCN phải nộp", summary.pit_total()),
    ];
    if summary.pit_reduction > 0 {
        totals.push(("Số thuế TNCN được giảm", summary.pit_reduction));
        totals.push(("Số thuế TNCN còn phải nộp", summary.pit_due));
    }
    let mut row = first_row;
    for (label, amount) in totals {
        page.total_label(row, 2, label)?;
        page.total_money(row, 3, amount)?;
        row += 1;
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use bia_core::clock::{Period, PeriodKind};
    use bia_core::tax::summary::TaxDayRow;

    use super::*;
    use crate::reports::test_support::date;
    use crate::tax::readback::{find_sheet, read_workbook};
    use crate::tax::test_support::{
        save_book, summarize, with_pit_reduction_only, without_reductions, year_of_two_groups,
    };

    fn december() -> Period {
        Period::containing(PeriodKind::Month, date(0))
    }

    #[test]
    fn the_s1a_book_lists_each_day_and_its_total_under_the_house_header() {
        let summary = summarize(
            &without_reductions(),
            december(),
            vec![
                TaxDayRow::new(date(0), [1_000_000, 500_000, 0, 0]),
                TaxDayRow::new(date(1), [0, 250_000, 0, 50_000]),
            ],
        );
        let sheets = read_workbook(&save_book(write_s1a, &summary));
        assert_eq!(sheets.len(), 1);
        assert_eq!(
            (sheets[0].name.as_str(), sheets[0].rows()),
            (
                S1A_SHEET,
                vec![
                    vec!["Mẫu số S1a-HKD"],
                    vec![CIRCULAR_LINE],
                    vec!["HỘ, CÁ NHÂN KINH DOANH: Bi-a Hồng Phúc"],
                    vec!["Địa chỉ: 12 Lê Lợi"],
                    vec!["Mã số thuế: 0312345678"],
                    vec!["SỔ DOANH THU BÁN HÀNG HÓA, DỊCH VỤ"],
                    vec!["Địa điểm kinh doanh: 001 - Quán chính"],
                    vec!["Kỳ kê khai: Tháng 12/2026"],
                    vec!["Đơn vị tính: Đồng Việt Nam"],
                    vec!["Ngày tháng", "Diễn giải", "Số tiền"],
                    vec!["A", "B", "1"],
                    vec![
                        "12/12/2026",
                        "Doanh thu bán hàng hóa, dịch vụ ngày 12/12/2026",
                        "1500000"
                    ],
                    vec![
                        "13/12/2026",
                        "Doanh thu bán hàng hóa, dịch vụ ngày 13/12/2026",
                        "300000"
                    ],
                    vec!["Tổng cộng", "1800000"],
                    vec!["Ngày … tháng … năm …"],
                    vec!["NGƯỜI ĐẠI DIỆN HỘ KINH DOANH/CÁ NHÂN KINH DOANH"],
                    vec!["(Ký, ghi rõ họ tên, đóng dấu (nếu có))"],
                ]
            )
        );
    }

    #[test]
    fn an_empty_period_gives_an_s1a_book_with_a_zero_total_and_no_day_rows() {
        let summary = summarize(&without_reductions(), december(), Vec::new());
        let sheets = read_workbook(&save_book(write_s1a, &summary));
        let rows = find_sheet(&sheets, S1A_SHEET).rows();
        assert_eq!(
            rows[10..13],
            [
                vec!["A", "B", "1"],
                vec!["Tổng cộng", "0"],
                vec!["Ngày … tháng … năm …"],
            ]
        );
    }

    #[test]
    fn the_s2a_book_opens_a_block_per_group_with_its_revenue_and_taxes() {
        let summary = summarize(
            &without_reductions(),
            Period::Year(2026),
            year_of_two_groups(),
        );
        let sheets = read_workbook(&save_book(write_s2a, &summary));
        let sheet = find_sheet(&sheets, S2A_SHEET);
        assert_eq!(
            (sheet.cell("A1"), sheet.cell("A2"), sheet.cell("A9")),
            ("Mẫu số S2a-HKD", CIRCULAR_LINE, "Kỳ kê khai: Năm 2026")
        );
        assert_eq!(
            sheet.rows()[9..],
            [
                vec!["Chứng từ", "Diễn giải", "Số tiền"],
                vec!["Số hiệu", "Ngày, tháng"],
                vec!["A", "B", "C", "1"],
                vec!["1. Ngành nghề Dịch vụ, xây dựng không bao thầu nguyên vật liệu"],
                vec![
                    "DT-20261112",
                    "12/11/2026",
                    "Doanh thu bán hàng hóa, dịch vụ ngày 12/11/2026",
                    "1000000000"
                ],
                vec!["Tổng cộng (1)", "1000000000"],
                vec!["Thuế GTGT", "50000000"],
                vec!["Thuế TNCN", "0"],
                vec![
                    "2. Ngành nghề Sản xuất, vận tải, dịch vụ có gắn với hàng hóa, xây dựng có bao thầu nguyên vật liệu"
                ],
                vec![
                    "DT-20261212",
                    "12/12/2026",
                    "Doanh thu bán hàng hóa, dịch vụ ngày 12/12/2026",
                    "500000000"
                ],
                vec!["Tổng cộng (1)", "500000000"],
                vec!["Thuế GTGT", "15000000"],
                vec!["Thuế TNCN", "7500000"],
                vec!["Tổng số thuế GTGT phải nộp", "65000000"],
                vec!["Tổng số thuế TNCN phải nộp", "7500000"],
                vec!["Ngày … tháng … năm …"],
                vec!["NGƯỜI ĐẠI DIỆN HỘ KINH DOANH/CÁ NHÂN KINH DOANH"],
                vec!["(Ký, ghi rõ họ tên, đóng dấu (nếu có))"],
            ]
        );
    }

    #[test]
    fn the_s2a_book_adds_the_reduction_rows_when_the_tax_is_cut() {
        let summary = summarize(
            &with_pit_reduction_only(),
            Period::Year(2026),
            year_of_two_groups(),
        );
        let sheets = read_workbook(&save_book(write_s2a, &summary));
        let rows = find_sheet(&sheets, S2A_SHEET).rows();
        assert_eq!(
            rows[rows.len() - 7..rows.len() - 3],
            [
                vec!["Tổng số thuế GTGT phải nộp", "65000000"],
                vec!["Tổng số thuế TNCN phải nộp", "7500000"],
                vec!["Số thuế TNCN được giảm", "2250000"],
                vec!["Số thuế TNCN còn phải nộp", "5250000"],
            ]
        );
    }
}
