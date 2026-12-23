use bia_core::catalog::{ClubSettings, TaxGroup};
use bia_core::money::Vnd;
use chrono::NaiveDate;
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Worksheet, XlsxError};

pub type XlsxResult<T> = Result<T, XlsxError>;

pub const MONEY_UNIT_LABEL: &str = "Đồng Việt Nam";
pub const SIGN_DATE_LINE: &str = "Ngày … tháng … năm …";
const MONEY_FORMAT: &str = "#,##0";
const HEADING_FILL: u32 = 0x00D9_D9D9;
const TITLE_FONT_SIZE: u32 = 14;
const CIRCULAR_ROW_HEIGHT: u32 = 30;
const HEADER_ROWS_BEFORE_CLUB: u32 = 2;
const SIGN_SPAN_COLUMNS: u16 = 3;
const DATE_FORMAT: &str = "%d/%m/%Y";

pub struct Formats {
    pub corner: Format,
    pub note: Format,
    pub plain: Format,
    pub bold: Format,
    pub centered: Format,
    pub title: Format,
    pub heading: Format,
    pub code: Format,
    pub text: Format,
    pub money: Format,
    pub total_text: Format,
    pub total_money: Format,
}

impl Default for Formats {
    fn default() -> Formats {
        let bordered = Format::new().set_border(FormatBorder::Thin);
        Formats {
            corner: Format::new().set_bold().set_align(FormatAlign::Right),
            note: Format::new()
                .set_italic()
                .set_align(FormatAlign::Right)
                .set_text_wrap(),
            plain: Format::new(),
            bold: Format::new().set_bold(),
            centered: Format::new().set_align(FormatAlign::Center),
            title: Format::new()
                .set_bold()
                .set_font_size(TITLE_FONT_SIZE)
                .set_align(FormatAlign::Center),
            heading: bordered
                .clone()
                .set_bold()
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter)
                .set_text_wrap()
                .set_background_color(Color::RGB(HEADING_FILL)),
            code: bordered.clone().set_italic().set_align(FormatAlign::Center),
            text: bordered.clone().set_text_wrap().set_align(FormatAlign::Top),
            money: bordered.clone().set_num_format(MONEY_FORMAT),
            total_text: bordered.clone().set_bold().set_text_wrap(),
            total_money: bordered.set_bold().set_num_format(MONEY_FORMAT),
        }
    }
}

pub struct Page<'a> {
    pub sheet: &'a mut Worksheet,
    pub formats: &'a Formats,
    pub columns: u16,
}

pub struct BookHeader<'a> {
    pub form: &'a str,
    pub circular: &'a str,
    pub title: &'a str,
    pub period_label: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct HeadingArea {
    pub first_row: u32,
    pub first_column: u16,
    pub last_row: u32,
    pub last_column: u16,
}

impl Page<'_> {
    pub fn text(&mut self, row: u32, column: u16, text: &str) -> XlsxResult<()> {
        self.sheet
            .write_string_with_format(row, column, text, &self.formats.text)?;
        Ok(())
    }

    pub fn money(&mut self, row: u32, column: u16, amount: Vnd) -> XlsxResult<()> {
        self.sheet
            .write_number_with_format(row, column, amount as f64, &self.formats.money)?;
        Ok(())
    }

    pub fn total_text(&mut self, row: u32, column: u16, text: &str) -> XlsxResult<()> {
        self.sheet
            .write_string_with_format(row, column, text, &self.formats.total_text)?;
        Ok(())
    }

    pub fn total_money(&mut self, row: u32, column: u16, amount: Vnd) -> XlsxResult<()> {
        self.sheet.write_number_with_format(
            row,
            column,
            amount as f64,
            &self.formats.total_money,
        )?;
        Ok(())
    }

    pub fn heading(&mut self, row: u32, column: u16, text: &str) -> XlsxResult<()> {
        self.sheet
            .write_string_with_format(row, column, text, &self.formats.heading)?;
        Ok(())
    }

    pub fn total_label(&mut self, row: u32, last_column: u16, text: &str) -> XlsxResult<()> {
        self.sheet
            .merge_range(row, 0, row, last_column, text, &self.formats.total_text)?;
        Ok(())
    }

    pub fn merged_heading(&mut self, area: HeadingArea, text: &str) -> XlsxResult<()> {
        self.sheet.merge_range(
            area.first_row,
            area.first_column,
            area.last_row,
            area.last_column,
            text,
            &self.formats.heading,
        )?;
        Ok(())
    }

    pub fn merged_text(&mut self, area: HeadingArea, text: &str) -> XlsxResult<()> {
        self.sheet.merge_range(
            area.first_row,
            area.first_column,
            area.last_row,
            area.last_column,
            text,
            &self.formats.text,
        )?;
        Ok(())
    }

    pub fn blanks(&mut self, row: u32, first_column: u16, last_column: u16) -> XlsxResult<()> {
        for column in first_column..=last_column {
            self.sheet.write_blank(row, column, &self.formats.text)?;
        }
        Ok(())
    }

    pub fn code(&mut self, row: u32, column: u16, text: &str) -> XlsxResult<()> {
        self.sheet
            .write_string_with_format(row, column, text, &self.formats.code)?;
        Ok(())
    }

    pub fn centered_line(&mut self, row: u32, text: &str) -> XlsxResult<()> {
        let last_column = self.columns - 1;
        self.sheet
            .merge_range(row, 0, row, last_column, text, &self.formats.centered)?;
        Ok(())
    }

    pub fn plain_line(&mut self, row: u32, text: &str) -> XlsxResult<()> {
        let last_column = self.columns - 1;
        self.sheet
            .merge_range(row, 0, row, last_column, text, &self.formats.plain)?;
        Ok(())
    }

    pub fn bold_line(&mut self, row: u32, text: &str) -> XlsxResult<()> {
        let last_column = self.columns - 1;
        self.sheet
            .merge_range(row, 0, row, last_column, text, &self.formats.bold)?;
        Ok(())
    }

    pub fn title_line(&mut self, row: u32, text: &str) -> XlsxResult<()> {
        let last_column = self.columns - 1;
        self.sheet
            .merge_range(row, 0, row, last_column, text, &self.formats.title)?;
        Ok(())
    }

    pub fn corner_lines(&mut self, form: &str, circular: &str) -> XlsxResult<u32> {
        let last_column = self.columns - 1;
        self.sheet
            .merge_range(0, 0, 0, last_column, form, &self.formats.corner)?;
        self.sheet
            .merge_range(1, 0, 1, last_column, circular, &self.formats.note)?;
        self.sheet.set_row_height(1, CIRCULAR_ROW_HEIGHT)?;
        Ok(HEADER_ROWS_BEFORE_CLUB)
    }
}

pub fn group_label(group: TaxGroup) -> &'static str {
    match group {
        TaxGroup::Goods => "Phân phối, cung cấp hàng hóa",
        TaxGroup::Service => "Dịch vụ, xây dựng không bao thầu nguyên vật liệu",
        TaxGroup::GoodsLinkedService => {
            "Sản xuất, vận tải, dịch vụ có gắn với hàng hóa, xây dựng có bao thầu nguyên vật liệu"
        }
        TaxGroup::Other => "Hoạt động kinh doanh khác",
    }
}

pub fn describe_location(club: &ClubSettings) -> String {
    match (club.location_code.as_str(), club.location_name.as_str()) {
        ("", name) => name.to_owned(),
        (code, "") => code.to_owned(),
        (code, name) => format!("{code} - {name}"),
    }
}

pub fn describe_day(date: NaiveDate) -> String {
    date.format(DATE_FORMAT).to_string()
}

pub fn write_book_header(
    page: &mut Page,
    club: &ClubSettings,
    header: &BookHeader,
) -> XlsxResult<u32> {
    let first_club_row = page.corner_lines(header.form, header.circular)?;
    page.plain_line(
        first_club_row,
        &format!("HỘ, CÁ NHÂN KINH DOANH: {}", club.name),
    )?;
    page.plain_line(first_club_row + 1, &format!("Địa chỉ: {}", club.address))?;
    page.plain_line(
        first_club_row + 2,
        &format!("Mã số thuế: {}", club.tax_code),
    )?;
    let title_row = first_club_row + 4;
    page.title_line(title_row, header.title)?;
    page.plain_line(
        title_row + 1,
        &format!("Địa điểm kinh doanh: {}", describe_location(club)),
    )?;
    page.plain_line(
        title_row + 2,
        &format!("Kỳ kê khai: {}", header.period_label),
    )?;
    page.plain_line(title_row + 3, &format!("Đơn vị tính: {MONEY_UNIT_LABEL}"))?;
    Ok(title_row + 5)
}

pub fn write_sign_block(page: &mut Page, first_row: u32, lines: &[&str]) -> XlsxResult<u32> {
    let last_column = page.columns - 1;
    let first_column = last_column.saturating_sub(SIGN_SPAN_COLUMNS - 1);
    let mut row = first_row;
    for line in lines {
        page.sheet.merge_range(
            row,
            first_column,
            row,
            last_column,
            line,
            &page.formats.centered,
        )?;
        row += 1;
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tax_group_has_its_industry_name() {
        assert_eq!(
            TaxGroup::ALL.map(group_label),
            [
                "Phân phối, cung cấp hàng hóa",
                "Dịch vụ, xây dựng không bao thầu nguyên vật liệu",
                "Sản xuất, vận tải, dịch vụ có gắn với hàng hóa, xây dựng có bao thầu nguyên vật liệu",
                "Hoạt động kinh doanh khác",
            ]
        );
    }

    #[test]
    fn the_location_joins_the_code_and_the_name_that_are_filled() {
        let club = |code: &str, name: &str| ClubSettings {
            location_code: code.to_owned(),
            location_name: name.to_owned(),
            ..ClubSettings::default()
        };
        assert_eq!(
            [
                describe_location(&club("001", "Quán chính")),
                describe_location(&club("", "Quán chính")),
                describe_location(&club("001", "")),
                describe_location(&club("", "")),
            ],
            ["001 - Quán chính", "Quán chính", "001", ""]
        );
    }

    #[test]
    fn a_day_is_written_day_month_year() {
        assert_eq!(
            describe_day(NaiveDate::from_ymd_opt(2026, 3, 9).unwrap()),
            "09/03/2026"
        );
    }
}
