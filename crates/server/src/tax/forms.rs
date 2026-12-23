use bia_core::catalog::{ClubSettings, TaxGroup};
use bia_core::clock::Period;
use bia_core::money::{Vnd, format_vnd};
use bia_core::tax::summary::{TaxSummary, describe_tax_period};
use rust_xlsxwriter::Workbook;

use super::TaxReport;
use super::xlsx::{
    Formats, HeadingArea, MONEY_UNIT_LABEL, Page, XlsxResult, describe_location, group_label,
    write_sign_block,
};

pub const TKN_SHEET: &str = "01-TKN-CNKD";
pub const CNKD_SHEET: &str = "01-CNKD";
const TKN_WIDTHS: [f64; 19] = [
    6.0, 48.0, 12.0, 18.0, 16.0, 16.0, 16.0, 16.0, 16.0, 18.0, 16.0, 16.0, 16.0, 16.0, 16.0, 16.0,
    16.0, 16.0, 16.0,
];
const CNKD_WIDTHS: [f64; 10] = [8.0, 60.0, 12.0, 18.0, 18.0, 18.0, 18.0, 18.0, 18.0, 18.0];
const TKN_FIRST_AMOUNT_COLUMN: u16 = 4;
const CNKD_FIRST_AMOUNT_COLUMN: u16 = 3;
const LEAF_HEADING_ROW_HEIGHT: u32 = 75;
const FIRST_TIME_LINE: &str = "[02] Lần đầu: ☒    [03] Bổ sung lần thứ: ……";
const TICK: &str = "☒";
const TKN_SIGN_LINES: [&str; 3] = [
    ", ngày ..... tháng ....... năm ......",
    "NGƯỜI NỘP THUẾ hoặc ĐẠI DIỆN HỢP PHÁP CỦA NGƯỜI NỘP THUẾ",
    "(Chữ ký, ghi rõ họ tên; chức vụ và đóng dấu (nếu có)/Xác nhận điện tử/Ký điện tử)",
];
const CNKD_SIGN_LINES: [&str; 3] = [
    "………., ngày ... tháng ... năm ..…",
    "NGƯỜI NỘP THUẾ hoặc ĐẠI DIỆN HỢP PHÁP CỦA NGƯỜI NỘP THUẾ",
    "(Ký, ghi rõ họ tên/ Ký điện tử)",
];
const TKN_NOTES: [&str; 3] = [
    "Ghi chú: hộ kinh doanh, cá nhân kinh doanh có doanh thu năm từ 01 tỷ đồng trở xuống chỉ thực hiện thông báo doanh thu; không khai số thuế GTGT, thuế TNCN phải nộp.",
    "Chỉ tiêu (4) Nhóm ngành nghề: (1) Phân phối, cung cấp hàng hóa; (2) Dịch vụ, xây dựng không bao thầu nguyên vật liệu; (4) Sản xuất, vận tải, dịch vụ có gắn với hàng hóa, xây dựng có bao thầu nguyên vật liệu; (6) Hoạt động kinh doanh khác. Mỗi ngành nghề một dòng.",
    "Số liệu để đối chiếu và nhập vào eTax / dịch vụ công; các mục B, C, D, E của mẫu không phát sinh nên không xuất.",
];
const CNKD_NOTES: [&str; 3] = [
    "Chỉ tiêu [16] (Doanh thu được trừ để xác định doanh thu tính thuế): phần ghi chú của mẫu gọi cột này là [14], thứ tự cột của mẫu là [16]; file ghi theo thứ tự cột — chưa kiểm, xem trang Cài đặt thuế.",
    "Chỉ tiêu [19] (Số thuế được miễn): ghi phần giảm thuế TNCN theo Cài đặt thuế; cách ghi trên tờ khai chưa kiểm.",
    "Số liệu để đối chiếu và nhập vào eTax / dịch vụ công; các mục B, C, D của mẫu không phát sinh nên không xuất.",
];
const TKN_HEADINGS: HeadingSpec<'static> = HeadingSpec {
    fixed: &[
        "STT",
        "Chỉ tiêu",
        "Mã chỉ tiêu",
        "Nhóm ngành nghề (chỉ áp dụng với mục 1, 2, 5)",
    ],
    parents: &[
        ("Thuế GTGT", 4),
        ("Thuế TNCN", 3),
        ("Số tiền người nộp thuế trực tiếp nộp vào NSNN", 2),
        ("Số tiền do tổ chức khấu trừ, nộp thay", 2),
        ("Số thuế phải nộp thêm", 2),
        ("Số thuế nộp thừa", 2),
    ],
    leaves: &[
        "Tổng doanh thu",
        "Trong đó: doanh thu không chịu thuế GTGT",
        "Trong đó: doanh thu chịu thuế suất 0%",
        "Số thuế phải nộp",
        "Doanh thu chịu thuế",
        "Doanh thu được trừ để xác định doanh thu tính thuế",
        "Số thuế phải nộp",
        "GTGT",
        "TNCN",
        "GTGT",
        "TNCN",
        "GTGT",
        "TNCN",
        "GTGT",
        "TNCN",
    ],
};
const CNKD_HEADINGS: HeadingSpec<'static> = HeadingSpec {
    fixed: &["STT", "Nhóm ngành nghề", "Mã chỉ tiêu"],
    parents: &[("Thuế GTGT", 4), ("Thuế TNCN", 3)],
    leaves: &[
        "Tổng doanh thu",
        "Trong đó: doanh thu không chịu thuế GTGT",
        "Trong đó: doanh thu chịu thuế suất 0%",
        "Số thuế phải nộp",
        "Doanh thu chịu thuế",
        "Doanh thu được trừ để xác định doanh thu tính thuế",
        "Số thuế phải nộp",
    ],
};
const CNKD_COLUMN_CODES: [&str; 10] = [
    "[08]", "[09]", "[10]", "[11]", "[12]", "[13]", "[14]", "[15]", "[16]", "[17]",
];
const TKN_UNUSED_LINES: [(&str, &str, &str); 4] = [
    (
        "2",
        "Hoạt động kinh doanh trên nền tảng thương mại điện tử, nền tảng số khác",
        "[09]",
    ),
    (
        "3",
        "Hoạt động đại lý xổ số, bảo hiểm, bán hàng đa cấp",
        "[10]",
    ),
    ("4", "Hoạt động môi giới", "[11]"),
    (
        "5",
        "Hoạt động cá nhân hợp tác kinh doanh với tổ chức",
        "[12]",
    ),
];
const CNKD_ACTIVITIES: [Activity; 6] = [
    Activity::Declared {
        number: "1.1",
        code: "(a)",
        group: TaxGroup::Goods,
    },
    Activity::Declared {
        number: "1.2",
        code: "(b)",
        group: TaxGroup::Service,
    },
    Activity::Unused {
        number: "1.3",
        code: "(c)",
        label: "Hoạt động cho thuê tài sản trừ bất động sản",
    },
    Activity::Declared {
        number: "1.4",
        code: "(d)",
        group: TaxGroup::GoodsLinkedService,
    },
    Activity::Unused {
        number: "1.5",
        code: "(đ)",
        label: "Hoạt động cung cấp sản phẩm nội dung thông tin số về giải trí, trò chơi điện tử, phim số, ảnh số, nhạc số, quảng cáo số",
    },
    Activity::Declared {
        number: "1.6",
        code: "(e)",
        group: TaxGroup::Other,
    },
];

enum Activity {
    Declared {
        number: &'static str,
        code: &'static str,
        group: TaxGroup,
    },
    Unused {
        number: &'static str,
        code: &'static str,
        label: &'static str,
    },
}

struct HeadingSpec<'a> {
    fixed: &'a [&'a str],
    parents: &'a [(&'a str, u16)],
    leaves: &'a [&'a str],
}

struct FormSheet<'a> {
    name: &'a str,
    widths: &'a [f64],
}

struct FormHeader<'a> {
    form: &'a str,
    circular: &'a str,
    nation: &'a str,
    title: &'a str,
    subtitle: &'a str,
    ticked_option: &'a str,
    section: &'a str,
    period_line: &'a str,
}

struct TknLine<'a> {
    number: &'a str,
    label: &'a str,
    code: &'a str,
    industry: &'a str,
    revenue: Option<Vnd>,
}

fn group_number(group: TaxGroup) -> &'static str {
    match group {
        TaxGroup::Goods => "(1)",
        TaxGroup::Service => "(2)",
        TaxGroup::GoodsLinkedService => "(4)",
        TaxGroup::Other => "(6)",
    }
}

pub fn describe_tkn_period(period: Period) -> String {
    match period {
        Period::Year(year) => format!("[01a] Năm {year}"),
        Period::Half(year, 1) => format!("[01b] 6 tháng đầu năm {year}"),
        Period::Half(year, _) => format!("[01c] 6 tháng cuối năm {year}"),
        other => describe_tax_period(other),
    }
}

pub fn describe_cnkd_period(period: Period) -> String {
    match period {
        Period::Month(year, month) => format!("[01a] Tháng {month} năm {year}"),
        Period::Quarter(year, quarter) => format!("[01b] Quý {quarter} năm {year}"),
        other => describe_tax_period(other),
    }
}

fn describe_headquarters(club: &ClubSettings) -> String {
    format!("Trụ sở kinh doanh: {}", describe_location(club))
        .trim_end()
        .to_owned()
}

fn open_form<'a>(
    workbook: &'a mut Workbook,
    formats: &'a Formats,
    form: &FormSheet,
) -> XlsxResult<Page<'a>> {
    let sheet = workbook.add_worksheet();
    sheet.set_name(form.name)?;
    for (column, width) in form.widths.iter().enumerate() {
        sheet.set_column_width(column as u16, *width)?;
    }
    Ok(Page {
        sheet,
        formats,
        columns: form.widths.len() as u16,
    })
}

fn write_form_header(page: &mut Page, club: &ClubSettings, header: &FormHeader) -> XlsxResult<u32> {
    let nation_row = page.corner_lines(header.form, header.circular)?;
    page.title_line(nation_row, header.nation)?;
    page.centered_line(nation_row + 1, "Độc lập - Tự do - Hạnh phúc")?;
    page.title_line(nation_row + 3, header.title)?;
    page.centered_line(nation_row + 4, header.subtitle)?;
    page.plain_line(nation_row + 6, &format!("{TICK} {}", header.ticked_option))?;
    page.plain_line(
        nation_row + 7,
        &format!("[01] Kỳ tính thuế: {}", header.period_line),
    )?;
    page.plain_line(nation_row + 8, FIRST_TIME_LINE)?;
    page.plain_line(
        nation_row + 9,
        &format!("[04] Người nộp thuế: {}", club.name),
    )?;
    page.plain_line(
        nation_row + 10,
        &format!("[05] Mã số thuế: {}", club.tax_code),
    )?;
    page.bold_line(nation_row + 12, header.section)?;
    page.plain_line(nation_row + 13, &format!("Đơn vị tiền: {MONEY_UNIT_LABEL}"))?;
    Ok(nation_row + 14)
}

fn write_two_level_headings(page: &mut Page, row: u32, spec: &HeadingSpec) -> XlsxResult<u32> {
    for (column, title) in spec.fixed.iter().enumerate() {
        let column = column as u16;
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
    let fixed_count = spec.fixed.len() as u16;
    let mut column = fixed_count;
    for (title, span) in spec.parents {
        page.merged_heading(
            HeadingArea {
                first_row: row,
                first_column: column,
                last_row: row,
                last_column: column + span - 1,
            },
            title,
        )?;
        column += span;
    }
    for (offset, title) in spec.leaves.iter().enumerate() {
        page.heading(row + 1, fixed_count + offset as u16, title)?;
    }
    page.sheet
        .set_row_height(row + 1, LEAF_HEADING_ROW_HEIGHT)?;
    Ok(row + 2)
}

fn write_section_row(page: &mut Page, row: u32, number: &str, text: &str) -> XlsxResult<()> {
    page.text(row, 0, number)?;
    page.merged_text(
        HeadingArea {
            first_row: row,
            first_column: 1,
            last_row: row,
            last_column: page.columns - 1,
        },
        text,
    )
}

fn write_amount_cells(
    page: &mut Page,
    row: u32,
    first_column: u16,
    amounts: &[Option<Vnd>],
) -> XlsxResult<()> {
    for (offset, amount) in amounts.iter().enumerate() {
        let column = first_column + offset as u16;
        match amount {
            Some(amount) => page.money(row, column, *amount)?,
            None => page.blanks(row, column, column)?,
        }
    }
    Ok(())
}

fn write_notes(page: &mut Page, first_row: u32, notes: &[&str]) -> XlsxResult<()> {
    for (offset, note) in notes.iter().enumerate() {
        page.plain_line(first_row + offset as u32, note)?;
    }
    Ok(())
}

pub fn write_01_tkn(workbook: &mut Workbook, report: &TaxReport) -> XlsxResult<()> {
    let formats = Formats::default();
    let form = FormSheet {
        name: TKN_SHEET,
        widths: &TKN_WIDTHS,
    };
    let mut page = open_form(workbook, &formats, &form)?;
    let header = FormHeader {
        form: "Mẫu số: 01/TKN-CNKD",
        circular: "(Kèm theo Thông tư số 89/2026/TT-BTC ngày 30 tháng 6 năm 2026 của Bộ trưởng Bộ Tài chính)",
        nation: "CỘNG HOÀ XÃ HỘI CHỦ NGHĨA VIỆT NAM",
        title: "THÔNG BÁO DOANH THU/TỜ KHAI THUẾ NĂM",
        subtitle: "(Áp dụng đối với hộ kinh doanh, cá nhân kinh doanh có doanh thu năm từ 01 tỷ đồng trở xuống)",
        ticked_option: "Hộ kinh doanh, cá nhân kinh doanh có doanh thu năm từ 01 tỷ đồng trở xuống",
        section: "A. XÁC ĐỊNH NGHĨA VỤ THUẾ GTGT, TNCN",
        period_line: &describe_tkn_period(report.summary.period),
    };
    let first_row = write_form_header(&mut page, report.club, &header)?;
    let table_row = write_two_level_headings(&mut page, first_row, &TKN_HEADINGS)?;
    let end_row = write_tkn_lines(&mut page, table_row, report.summary)?;
    let after_sign = write_sign_block(&mut page, end_row + 1, &TKN_SIGN_LINES)?;
    write_notes(&mut page, after_sign + 1, &TKN_NOTES)
}

fn write_tkn_lines(page: &mut Page, first_row: u32, summary: &TaxSummary) -> XlsxResult<u32> {
    write_section_row(
        page,
        first_row,
        "I",
        "Hoạt động sản xuất, kinh doanh hàng hóa, cung cấp dịch vụ (trừ hoạt động cho thuê bất động sản)",
    )?;
    let mut lines = vec![TknLine {
        number: "1",
        label: "Hoạt động sản xuất, kinh doanh hàng hóa, cung cấp dịch vụ có địa điểm kinh doanh cố định",
        code: "[08]",
        industry: "",
        revenue: None,
    }];
    for group in TaxGroup::ALL {
        let revenue = summary.by_group[group.index()];
        if revenue != 0 {
            lines.push(TknLine {
                number: "",
                label: group_label(group),
                code: "",
                industry: group_number(group),
                revenue: Some(revenue),
            });
        }
    }
    for (number, label, code) in TKN_UNUSED_LINES {
        lines.push(TknLine {
            number,
            label,
            code,
            industry: "",
            revenue: None,
        });
    }
    lines.push(TknLine {
        number: "6",
        label: "Tổng cộng",
        code: "[13]",
        industry: "",
        revenue: Some(summary.total),
    });
    let mut row = first_row + 1;
    for line in &lines {
        write_tkn_line(page, row, line)?;
        row += 1;
    }
    Ok(row)
}

fn write_tkn_line(page: &mut Page, row: u32, line: &TknLine) -> XlsxResult<()> {
    page.text(row, 0, line.number)?;
    page.text(row, 1, line.label)?;
    page.text(row, 2, line.code)?;
    page.text(row, 3, line.industry)?;
    write_amount_cells(page, row, TKN_FIRST_AMOUNT_COLUMN, &[line.revenue])?;
    page.blanks(row, TKN_FIRST_AMOUNT_COLUMN + 1, page.columns - 1)
}

pub fn write_01_cnkd(workbook: &mut Workbook, report: &TaxReport) -> XlsxResult<()> {
    let formats = Formats::default();
    let form = FormSheet {
        name: CNKD_SHEET,
        widths: &CNKD_WIDTHS,
    };
    let mut page = open_form(workbook, &formats, &form)?;
    let header = FormHeader {
        form: "Mẫu số: 01/CNKD",
        circular: "(Kèm theo Thông tư số 50/2026/TT-BTC ngày 13 tháng 5 năm 2026 của Bộ trưởng Bộ Tài chính)",
        nation: "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM",
        title: "TỜ KHAI THUẾ ĐỐI VỚI HỘ KINH DOANH, CÁ NHÂN KINH DOANH",
        subtitle: "(Áp dụng cho hộ kinh doanh, cá nhân kinh doanh có doanh thu năm trên 01 tỷ đồng)",
        ticked_option: "Hộ kinh doanh, cá nhân kinh doanh thuộc đối tượng nộp thuế TNCN trên doanh thu tính thuế",
        section: "A. KÊ KHAI THUẾ GTGT, TNCN",
        period_line: &describe_cnkd_period(report.summary.period),
    };
    let first_row = write_form_header(&mut page, report.club, &header)?;
    let code_row = write_two_level_headings(&mut page, first_row, &CNKD_HEADINGS)?;
    for (column, code) in CNKD_COLUMN_CODES.iter().enumerate() {
        page.code(code_row, column as u16, code)?;
    }
    let end_row = write_cnkd_lines(&mut page, code_row + 1, report)?;
    let summary = report.summary;
    page.bold_line(
        end_row + 1,
        &format!(
            "Bạn còn được tiếp tục trừ {} đồng vào doanh thu tính thuế TNCN của kỳ tiếp theo",
            format_vnd(summary.deduction_left)
        ),
    )?;
    let after_sign = write_sign_block(&mut page, end_row + 3, &CNKD_SIGN_LINES)?;
    page.plain_line(
        after_sign + 1,
        &format!(
            "Tổng số thuế GTGT và TNCN còn phải nộp: {} đồng",
            format_vnd(summary.vat_total() + summary.pit_due)
        ),
    )?;
    write_notes(&mut page, after_sign + 2, &CNKD_NOTES)
}

fn write_cnkd_lines(page: &mut Page, first_row: u32, report: &TaxReport) -> XlsxResult<u32> {
    write_section_row(
        page,
        first_row,
        "I",
        "Hoạt động sản xuất, kinh doanh hàng hóa, cung cấp dịch vụ có địa điểm kinh doanh cố định",
    )?;
    write_section_row(
        page,
        first_row + 1,
        "1",
        &describe_headquarters(report.club),
    )?;
    let mut row = first_row + 2;
    for activity in &CNKD_ACTIVITIES {
        write_activity(page, row, activity, report.summary)?;
        row += 1;
    }
    write_cnkd_totals(page, row, report.summary)
}

fn write_activity(
    page: &mut Page,
    row: u32,
    activity: &Activity,
    summary: &TaxSummary,
) -> XlsxResult<()> {
    match activity {
        Activity::Declared {
            number,
            code,
            group,
        } => {
            let index = group.index();
            let revenue = summary.by_group[index];
            page.text(row, 0, number)?;
            page.text(row, 1, group_label(*group))?;
            page.text(row, 2, code)?;
            write_amount_cells(
                page,
                row,
                CNKD_FIRST_AMOUNT_COLUMN,
                &[
                    Some(revenue),
                    Some(0),
                    Some(0),
                    Some(summary.vat[index]),
                    Some(revenue),
                    Some(summary.pit_deducted[index]),
                    Some(summary.pit[index]),
                ],
            )
        }
        Activity::Unused {
            number,
            code,
            label,
        } => {
            page.text(row, 0, number)?;
            page.text(row, 1, label)?;
            page.text(row, 2, code)?;
            page.blanks(row, CNKD_FIRST_AMOUNT_COLUMN, page.columns - 1)
        }
    }
}

fn write_cnkd_totals(page: &mut Page, first_row: u32, summary: &TaxSummary) -> XlsxResult<u32> {
    let totals = [
        (
            ("IV", "Tổng cộng", "[18]"),
            [
                Some(summary.total),
                Some(0),
                Some(0),
                Some(summary.vat_total()),
                Some(summary.total),
                Some(summary.pit_deducted.iter().sum::<Vnd>()),
                Some(summary.pit_total()),
            ],
        ),
        (
            ("V", "Số thuế được miễn", "[19]"),
            [
                None,
                None,
                None,
                None,
                None,
                None,
                Some(summary.pit_reduction),
            ],
        ),
        (
            ("VI", "Số thuế còn phải nộp", "[20]"),
            [
                None,
                None,
                None,
                Some(summary.vat_total()),
                None,
                None,
                Some(summary.pit_due),
            ],
        ),
    ];
    let mut row = first_row;
    for ((number, label, code), amounts) in totals {
        page.text(row, 0, number)?;
        page.text(row, 1, label)?;
        page.text(row, 2, code)?;
        write_amount_cells(page, row, CNKD_FIRST_AMOUNT_COLUMN, &amounts)?;
        row += 1;
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use bia_core::clock::PeriodKind;
    use bia_core::tax::profile::{Branch, TaxProfile};
    use bia_core::tax::summary::TaxDayRow;

    use super::*;
    use crate::reports::test_support::date;
    use crate::tax::readback::{Sheet, find_sheet, read_workbook};
    use crate::tax::test_support::{
        BILLION, save_book, summarize, with_pit_reduction_only, without_reductions,
        year_of_two_groups,
    };

    fn rows_from<'a>(sheet: &'a Sheet, first_prefix: &str) -> Vec<Vec<&'a str>> {
        let rows = sheet.rows();
        let start = rows
            .iter()
            .position(|row| row[0].starts_with(first_prefix))
            .unwrap();
        rows[start..].to_vec()
    }

    #[test]
    fn the_notice_form_fills_the_revenue_of_each_group_and_the_total_only() {
        let summary = summarize(
            &without_reductions(),
            Period::Year(2026),
            vec![
                TaxDayRow::new(date(-30), [0, 400_000_000, 0, 0]),
                TaxDayRow::new(date(0), [100_000_000, 0, 50_000_000, 0]),
            ],
        );
        let sheets = read_workbook(&save_book(write_01_tkn, &summary));
        assert_eq!(sheets.len(), 1);
        let sheet = &sheets[0];
        let rows = rows_from(sheet, "[01]");
        assert_eq!(
            (
                sheet.name.as_str(),
                sheet.cell("A1"),
                sheet.cell("A2"),
                rows[..8].to_vec()
            ),
            (
                TKN_SHEET,
                "Mẫu số: 01/TKN-CNKD",
                "(Kèm theo Thông tư số 89/2026/TT-BTC ngày 30 tháng 6 năm 2026 của Bộ trưởng Bộ Tài chính)",
                vec![
                    vec!["[01] Kỳ tính thuế: [01a] Năm 2026"],
                    vec![FIRST_TIME_LINE],
                    vec!["[04] Người nộp thuế: Bi-a Hồng Phúc"],
                    vec!["[05] Mã số thuế: 0312345678"],
                    vec!["A. XÁC ĐỊNH NGHĨA VỤ THUẾ GTGT, TNCN"],
                    vec!["Đơn vị tiền: Đồng Việt Nam"],
                    vec![
                        "STT",
                        "Chỉ tiêu",
                        "Mã chỉ tiêu",
                        "Nhóm ngành nghề (chỉ áp dụng với mục 1, 2, 5)",
                        "Thuế GTGT",
                        "Thuế TNCN",
                        "Số tiền người nộp thuế trực tiếp nộp vào NSNN",
                        "Số tiền do tổ chức khấu trừ, nộp thay",
                        "Số thuế phải nộp thêm",
                        "Số thuế nộp thừa",
                    ],
                    TKN_HEADINGS.leaves.to_vec(),
                ]
            )
        );
        assert_eq!(
            rows[8..18],
            [
                vec![
                    "I",
                    "Hoạt động sản xuất, kinh doanh hàng hóa, cung cấp dịch vụ (trừ hoạt động cho thuê bất động sản)"
                ],
                vec![
                    "1",
                    "Hoạt động sản xuất, kinh doanh hàng hóa, cung cấp dịch vụ có địa điểm kinh doanh cố định",
                    "[08]"
                ],
                vec!["Phân phối, cung cấp hàng hóa", "(1)", "100000000"],
                vec![
                    "Dịch vụ, xây dựng không bao thầu nguyên vật liệu",
                    "(2)",
                    "400000000"
                ],
                vec![
                    "Sản xuất, vận tải, dịch vụ có gắn với hàng hóa, xây dựng có bao thầu nguyên vật liệu",
                    "(4)",
                    "50000000"
                ],
                vec![
                    "2",
                    "Hoạt động kinh doanh trên nền tảng thương mại điện tử, nền tảng số khác",
                    "[09]"
                ],
                vec![
                    "3",
                    "Hoạt động đại lý xổ số, bảo hiểm, bán hàng đa cấp",
                    "[10]"
                ],
                vec!["4", "Hoạt động môi giới", "[11]"],
                vec![
                    "5",
                    "Hoạt động cá nhân hợp tác kinh doanh với tổ chức",
                    "[12]"
                ],
                vec!["6", "Tổng cộng", "[13]", "550000000"],
            ]
        );
        assert_eq!(
            rows[18..],
            TKN_SIGN_LINES
                .map(|line| vec![line])
                .into_iter()
                .chain(TKN_NOTES.map(|note| vec![note]))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_tax_period_boxes_follow_the_form_that_the_period_fits() {
        assert_eq!(
            [
                describe_tkn_period(Period::Year(2026)),
                describe_tkn_period(Period::Half(2026, 1)),
                describe_tkn_period(Period::Half(2026, 2)),
                describe_tkn_period(Period::Quarter(2026, 3)),
                describe_cnkd_period(Period::Month(2026, 3)),
                describe_cnkd_period(Period::Quarter(2026, 4)),
                describe_cnkd_period(Period::Year(2026)),
            ],
            [
                "[01a] Năm 2026",
                "[01b] 6 tháng đầu năm 2026",
                "[01c] 6 tháng cuối năm 2026",
                "Quý 3/2026",
                "[01a] Tháng 3 năm 2026",
                "[01b] Quý 4 năm 2026",
                "Năm 2026",
            ]
        );
    }

    #[test]
    fn the_declaration_form_fills_the_columns_by_group_and_the_tax_rows() {
        let summary = summarize(
            &with_pit_reduction_only(),
            Period::containing(PeriodKind::Quarter, date(0)),
            year_of_two_groups(),
        );
        let sheets = read_workbook(&save_book(write_01_cnkd, &summary));
        assert_eq!(sheets.len(), 1);
        let sheet = &sheets[0];
        let rows = rows_from(sheet, "[01]");
        assert_eq!(
            (
                sheet.name.as_str(),
                sheet.cell("A1"),
                sheet.cell("A2"),
                rows[..9].to_vec()
            ),
            (
                CNKD_SHEET,
                "Mẫu số: 01/CNKD",
                "(Kèm theo Thông tư số 50/2026/TT-BTC ngày 13 tháng 5 năm 2026 của Bộ trưởng Bộ Tài chính)",
                vec![
                    vec!["[01] Kỳ tính thuế: [01b] Quý 4 năm 2026"],
                    vec![FIRST_TIME_LINE],
                    vec!["[04] Người nộp thuế: Bi-a Hồng Phúc"],
                    vec!["[05] Mã số thuế: 0312345678"],
                    vec!["A. KÊ KHAI THUẾ GTGT, TNCN"],
                    vec!["Đơn vị tiền: Đồng Việt Nam"],
                    vec![
                        "STT",
                        "Nhóm ngành nghề",
                        "Mã chỉ tiêu",
                        "Thuế GTGT",
                        "Thuế TNCN"
                    ],
                    CNKD_HEADINGS.leaves.to_vec(),
                    CNKD_COLUMN_CODES.to_vec(),
                ]
            )
        );
        assert_eq!(
            rows[9..21],
            [
                vec![
                    "I",
                    "Hoạt động sản xuất, kinh doanh hàng hóa, cung cấp dịch vụ có địa điểm kinh doanh cố định"
                ],
                vec!["1", "Trụ sở kinh doanh: 001 - Quán chính"],
                vec![
                    "1.1",
                    "Phân phối, cung cấp hàng hóa",
                    "(a)",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0"
                ],
                vec![
                    "1.2",
                    "Dịch vụ, xây dựng không bao thầu nguyên vật liệu",
                    "(b)",
                    "1000000000",
                    "0",
                    "0",
                    "50000000",
                    "1000000000",
                    "1000000000",
                    "0"
                ],
                vec!["1.3", "Hoạt động cho thuê tài sản trừ bất động sản", "(c)"],
                vec![
                    "1.4",
                    "Sản xuất, vận tải, dịch vụ có gắn với hàng hóa, xây dựng có bao thầu nguyên vật liệu",
                    "(d)",
                    "500000000",
                    "0",
                    "0",
                    "15000000",
                    "500000000",
                    "0",
                    "7500000"
                ],
                vec![
                    "1.5",
                    "Hoạt động cung cấp sản phẩm nội dung thông tin số về giải trí, trò chơi điện tử, phim số, ảnh số, nhạc số, quảng cáo số",
                    "(đ)"
                ],
                vec![
                    "1.6",
                    "Hoạt động kinh doanh khác",
                    "(e)",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0"
                ],
                vec![
                    "IV",
                    "Tổng cộng",
                    "[18]",
                    "1500000000",
                    "0",
                    "0",
                    "65000000",
                    "1500000000",
                    "1000000000",
                    "7500000"
                ],
                vec!["V", "Số thuế được miễn", "[19]", "2250000"],
                vec!["VI", "Số thuế còn phải nộp", "[20]", "65000000", "5250000"],
                vec![
                    "Bạn còn được tiếp tục trừ 0 đồng vào doanh thu tính thuế TNCN của kỳ tiếp theo"
                ],
            ]
        );
    }

    #[test]
    fn the_declaration_form_tells_how_much_of_the_deduction_is_left() {
        let profile = TaxProfile {
            branch: Branch::Over1B,
            ..without_reductions()
        };
        let summary = summarize(
            &profile,
            Period::Year(2026),
            vec![TaxDayRow::new(date(0), [0, BILLION * 2 / 5, 0, 0])],
        );
        let sheets = read_workbook(&save_book(write_01_cnkd, &summary));
        let rows = rows_from(find_sheet(&sheets, CNKD_SHEET), "VI");
        assert_eq!(
            rows[..4],
            [
                vec!["VI", "Số thuế còn phải nộp", "[20]", "20000000", "0"],
                vec![
                    "Bạn còn được tiếp tục trừ 600.000.000 đồng vào doanh thu tính thuế TNCN của kỳ tiếp theo"
                ],
                vec!["………., ngày ... tháng ... năm ..…"],
                vec!["NGƯỜI NỘP THUẾ hoặc ĐẠI DIỆN HỢP PHÁP CỦA NGƯỜI NỘP THUẾ"],
            ]
        );
    }
}
