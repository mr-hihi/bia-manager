use bia_core::catalog::ClubSettings;
use bia_core::clock::LocalClock;
use bia_core::tax::summary::TaxSummary;
use rust_xlsxwriter::Workbook;

use self::bill_sheet::{BillSheet, write_bill_sheet};
use self::books::{write_s1a, write_s2a};
use self::forms::{write_01_cnkd, write_01_tkn};
use self::xlsx::XlsxResult;
use crate::store::tax::TaxBillRow;

pub mod bill_sheet;
pub mod books;
pub mod forms;
pub mod summary;
pub mod xlsx;

#[cfg(test)]
pub(crate) mod readback;
#[cfg(test)]
mod test_support;

pub struct TaxReport<'a> {
    pub club: &'a ClubSettings,
    pub summary: &'a TaxSummary,
}

pub struct TaxExport<'a> {
    pub report: TaxReport<'a>,
    pub bills: &'a [TaxBillRow],
    pub clock: &'a LocalClock,
}

pub fn build_workbook(export: &TaxExport) -> XlsxResult<Vec<u8>> {
    let mut workbook = Workbook::new();
    if export.report.summary.is_taxed() {
        write_s2a(&mut workbook, &export.report)?;
        write_01_cnkd(&mut workbook, &export.report)?;
    } else {
        write_s1a(&mut workbook, &export.report)?;
        write_01_tkn(&mut workbook, &export.report)?;
    }
    write_bill_sheet(
        &mut workbook,
        &BillSheet {
            bills: export.bills,
            clock: export.clock,
            period: export.report.summary.period,
        },
    )?;
    workbook.save_to_buffer()
}

#[cfg(test)]
mod tests {
    use bia_core::clock::{Period, PeriodKind};
    use bia_core::tax::profile::{Branch, TaxProfile};

    use super::bill_sheet::BILL_SHEET;
    use super::books::{S1A_SHEET, S2A_SHEET};
    use super::forms::{CNKD_SHEET, TKN_SHEET};
    use super::readback::{Sheet, find_sheet, read_workbook};
    use super::test_support::club;
    use super::*;
    use crate::reports::test_support::{Ledger, Sale, date, on_day};
    use crate::store::tax::find_tax_bills;

    fn export_of(ledger: &Ledger, profile: &TaxProfile) -> Vec<Sheet> {
        let clock = LocalClock::default();
        let period = Period::containing(PeriodKind::Month, date(0));
        let (from, to) = period.bounds();
        let summary = summary::summarize(&ledger.conn, &clock, profile, period).unwrap();
        let bills = find_tax_bills(&ledger.conn, &clock, from, to).unwrap();
        let club = club();
        let export = TaxExport {
            report: TaxReport {
                club: &club,
                summary: &summary,
            },
            bills: &bills,
            clock: &clock,
        };
        read_workbook(&build_workbook(&export).unwrap())
    }

    fn ledger_with_one_cancelled_bill() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-paid", on_day(0, 20, 0)))
            .sell(Sale::new("sess-gone", on_day(0, 21, 0)))
            .cancel("sess-gone")
            .save();
        ledger
    }

    fn sheet_names(sheets: &[Sheet]) -> Vec<&str> {
        sheets.iter().map(|sheet| sheet.name.as_str()).collect()
    }

    #[test]
    fn a_period_up_to_the_threshold_exports_the_s1a_book_and_the_notice_form() {
        let sheets = export_of(&ledger_with_one_cancelled_bill(), &TaxProfile::default());
        assert_eq!(sheet_names(&sheets), [S1A_SHEET, TKN_SHEET, BILL_SHEET]);
    }

    #[test]
    fn a_period_over_the_threshold_exports_the_s2a_book_and_the_declaration_form() {
        let profile = TaxProfile {
            branch: Branch::Over1B,
            ..TaxProfile::default()
        };
        let sheets = export_of(&ledger_with_one_cancelled_bill(), &profile);
        assert_eq!(sheet_names(&sheets), [S2A_SHEET, CNKD_SHEET, BILL_SHEET]);
    }

    #[test]
    fn the_cancelled_bill_is_listed_in_the_bill_sheet_but_left_out_of_every_total() {
        let ledger = ledger_with_one_cancelled_bill();
        let paid_total = ledger.paid_total("sess-paid").to_string();
        let sheets = export_of(&ledger, &TaxProfile::default());
        let book_total = find_sheet(&sheets, S1A_SHEET)
            .rows()
            .into_iter()
            .find(|row| row[0] == "Tổng cộng")
            .map(|row| row[1].to_owned());
        let bill_rows = find_sheet(&sheets, BILL_SHEET).rows();
        let statuses: Vec<&str> = bill_rows
            .iter()
            .filter_map(|row| {
                row.iter()
                    .copied()
                    .find(|value| ["Đã thanh toán", "Đã hủy"].contains(value))
            })
            .collect();
        let bill_total = bill_rows.last().and_then(|row| row.last()).copied();
        assert_eq!(
            (book_total, statuses, bill_total),
            (
                Some(paid_total.clone()),
                vec!["Đã thanh toán", "Đã hủy"],
                Some(paid_total.as_str())
            )
        );
    }
}
