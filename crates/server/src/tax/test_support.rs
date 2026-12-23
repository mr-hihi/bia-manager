use bia_core::catalog::ClubSettings;
use bia_core::clock::Period;
use bia_core::tax::profile::TaxProfile;
use bia_core::tax::summary::{TaxDayRow, TaxLedger, TaxSummary, summarize_period};
use rust_xlsxwriter::Workbook;

use super::TaxReport;
use super::xlsx::XlsxResult;
use crate::reports::test_support::date;

pub const BILLION: i64 = 1_000_000_000;

pub type BookWriter = fn(&mut Workbook, &TaxReport) -> XlsxResult<()>;

pub fn club() -> ClubSettings {
    ClubSettings {
        name: String::from("Bi-a Hồng Phúc"),
        address: String::from("12 Lê Lợi"),
        tax_code: String::from("0312345678"),
        location_code: String::from("001"),
        location_name: String::from("Quán chính"),
        ..ClubSettings::default()
    }
}

pub fn without_reductions() -> TaxProfile {
    TaxProfile {
        vat_reduction_pct: 0,
        pit_reduction_pct: 0,
        ..TaxProfile::default()
    }
}

pub fn with_pit_reduction_only() -> TaxProfile {
    TaxProfile {
        vat_reduction_pct: 0,
        ..TaxProfile::default()
    }
}

pub fn year_of_two_groups() -> Vec<TaxDayRow> {
    vec![
        TaxDayRow::new(date(-30), [0, BILLION, 0, 0]),
        TaxDayRow::new(date(0), [0, 0, BILLION / 2, 0]),
    ]
}

pub fn summarize(profile: &TaxProfile, period: Period, days: Vec<TaxDayRow>) -> TaxSummary {
    summarize_period(
        profile,
        period,
        TaxLedger {
            days,
            cancelled_count: 0,
        },
    )
}

pub fn save_book(write: BookWriter, summary: &TaxSummary) -> Vec<u8> {
    let club = club();
    let mut workbook = Workbook::new();
    write(
        &mut workbook,
        &TaxReport {
            club: &club,
            summary,
        },
    )
    .unwrap();
    workbook.save_to_buffer().unwrap()
}
