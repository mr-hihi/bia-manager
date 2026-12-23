use std::collections::BTreeMap;

use bia_core::bill::TAX_GROUP_COUNT;
use bia_core::bill_list::BillRow;
use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use bia_core::money::Vnd;
use bia_core::tax::profile::TaxProfile;
use bia_core::tax::summary::TaxDayRow;
use chrono::{NaiveDate, TimeDelta};
use rusqlite::{Connection, OptionalExtension, named_params, params};

use super::sales::{BILL_ROW_COLUMNS, BILL_ROW_SOURCE, bill_statuses, row_to_bill_row};
use super::{parse_json_column, to_json_column};
use crate::error::ApiResult;

const PROFILE_ROW_ID: i64 = 1;
const BILL_GROUP_FIRST_COLUMN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxBillRow {
    pub row: BillRow,
    pub by_group: [Vnd; TAX_GROUP_COUNT],
}

pub fn find_tax_profile(conn: &Connection) -> ApiResult<TaxProfile> {
    let profile = conn
        .query_row(
            "SELECT data FROM tax_profile WHERE id = ?1",
            [PROFILE_ROW_ID],
            |row| parse_json_column(row, 0),
        )
        .optional()?;
    Ok(profile.unwrap_or_default())
}

pub fn save_tax_profile(conn: &Connection, profile: &TaxProfile) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO tax_profile (id, data) VALUES (?1, ?2) \
         ON CONFLICT (id) DO UPDATE SET data = excluded.data",
        params![PROFILE_ROW_ID, to_json_column(profile)?],
    )?;
    Ok(())
}

pub fn find_tax_days(
    conn: &Connection,
    clock: &LocalClock,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<TaxDayRow>> {
    let (start, end) = find_paid_at_range(clock, from, to);
    let bills = conn
        .prepare(
            "SELECT paid_at, tg_goods, tg_service, tg_linked, tg_other FROM bills \
             WHERE status = :paid AND paid_at >= :start AND paid_at < :end",
        )?
        .query_map(
            named_params! {
                ":paid": bill_statuses::PAID,
                ":start": start,
                ":end": end,
            },
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    [row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?],
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<(i64, [Vnd; TAX_GROUP_COUNT])>>>()?;
    let mut by_date: BTreeMap<NaiveDate, [Vnd; TAX_GROUP_COUNT]> = BTreeMap::new();
    for (paid_at, amounts) in bills {
        let sums = by_date
            .entry(clock.local_date(UtcMs(paid_at)))
            .or_insert([0; TAX_GROUP_COUNT]);
        for (sum, amount) in sums.iter_mut().zip(amounts) {
            *sum += amount;
        }
    }
    Ok(by_date
        .into_iter()
        .map(|(date, by_group)| TaxDayRow::new(date, by_group))
        .collect())
}

pub fn count_cancelled_bills(
    conn: &Connection,
    clock: &LocalClock,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<i64> {
    let (start, end) = find_paid_at_range(clock, from, to);
    let count = conn.query_row(
        "SELECT COUNT(*) FROM bills \
         WHERE status = :cancelled AND paid_at >= :start AND paid_at < :end",
        named_params! {
            ":cancelled": bill_statuses::CANCELLED,
            ":start": start,
            ":end": end,
        },
        |row| row.get(0),
    )?;
    Ok(count)
}

pub fn find_tax_bills(
    conn: &Connection,
    clock: &LocalClock,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Vec<TaxBillRow>> {
    let (start, end) = find_paid_at_range(clock, from, to);
    let bills = conn
        .prepare(&format!(
            "SELECT {BILL_ROW_COLUMNS}, b.tg_goods, b.tg_service, b.tg_linked, b.tg_other \
             FROM {BILL_ROW_SOURCE} WHERE b.paid_at >= :start AND b.paid_at < :end \
             ORDER BY b.paid_at, b.rowid"
        ))?
        .query_map(named_params! {":start": start, ":end": end}, |row| {
            Ok(TaxBillRow {
                row: row_to_bill_row(row)?,
                by_group: [
                    row.get(BILL_GROUP_FIRST_COLUMN)?,
                    row.get(BILL_GROUP_FIRST_COLUMN + 1)?,
                    row.get(BILL_GROUP_FIRST_COLUMN + 2)?,
                    row.get(BILL_GROUP_FIRST_COLUMN + 3)?,
                ],
            })
        })?
        .collect::<rusqlite::Result<Vec<TaxBillRow>>>()?;
    Ok(bills)
}

fn find_paid_at_range(clock: &LocalClock, from: NaiveDate, to: NaiveDate) -> (i64, i64) {
    (
        clock.from_local(from, 0).0,
        clock.from_local(to + TimeDelta::days(1), 0).0,
    )
}

#[cfg(test)]
mod tests {
    use bia_core::clock::LocalClock;
    use bia_core::tax::profile::{Branch, GroupRate};

    use super::*;
    use crate::reports::test_support::{Ledger, Sale, date, on_day};
    use crate::store::test_db::migrated_connection;

    fn by_group_of(ledger: &Ledger, session: &str) -> [Vnd; TAX_GROUP_COUNT] {
        ledger
            .state
            .bills
            .values()
            .find(|bill| bill.session_id.as_str() == session)
            .map(|bill| bill.draft.by_tax_group)
            .unwrap()
    }

    fn ledger_around_midnight() -> Ledger {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-late", on_day(0, 23, 30)))
            .sell(Sale::new("sess-after-midnight", on_day(1, 0, 30)))
            .sell(Sale::new("sess-gone", on_day(0, 12, 0)))
            .cancel("sess-gone")
            .sell(Sale::new("sess-outside", on_day(3, 12, 0)))
            .save();
        ledger
    }

    #[test]
    fn a_database_without_a_saved_profile_reads_the_default_one() {
        let conn = migrated_connection();
        assert_eq!(find_tax_profile(&conn).unwrap(), TaxProfile::default());
    }

    #[test]
    fn a_saved_profile_is_read_back_and_a_second_save_replaces_it() {
        let conn = migrated_connection();
        let mut profile = TaxProfile {
            threshold: 500_000_000,
            branch: Branch::Over1B,
            ..TaxProfile::default()
        };
        profile.rates[0] = GroupRate {
            vat_bp: 150,
            pit_bp: 75,
        };
        save_tax_profile(&conn, &profile).unwrap();
        let first_read = find_tax_profile(&conn).unwrap();
        let replaced = TaxProfile {
            threshold: 2_000_000_000,
            ..profile.clone()
        };
        save_tax_profile(&conn, &replaced).unwrap();
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM tax_profile", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            (first_read, find_tax_profile(&conn).unwrap(), rows),
            (profile, replaced, 1)
        );
    }

    #[test]
    fn the_days_follow_the_calendar_day_of_the_payment_not_the_business_day() {
        let ledger = ledger_around_midnight();
        let days = find_tax_days(&ledger.conn, &LocalClock::default(), date(0), date(1)).unwrap();
        assert_eq!(
            days,
            vec![
                TaxDayRow::new(date(0), by_group_of(&ledger, "sess-late")),
                TaxDayRow::new(date(1), by_group_of(&ledger, "sess-after-midnight")),
            ]
        );
    }

    #[test]
    fn the_days_leave_out_cancelled_bills_and_bills_outside_the_range() {
        let ledger = ledger_around_midnight();
        let days = find_tax_days(&ledger.conn, &LocalClock::default(), date(0), date(0)).unwrap();
        assert_eq!(
            days,
            vec![TaxDayRow::new(date(0), by_group_of(&ledger, "sess-late"))]
        );
    }

    #[test]
    fn two_bills_of_one_calendar_day_add_up_by_group() {
        let mut ledger = Ledger::new();
        ledger
            .sell(Sale::new("sess-a", on_day(0, 10, 0)))
            .sell(Sale::new("sess-b", on_day(0, 22, 0)))
            .save();
        let days = find_tax_days(&ledger.conn, &LocalClock::default(), date(0), date(0)).unwrap();
        let [first, second] = ["sess-a", "sess-b"].map(|session| by_group_of(&ledger, session));
        assert_eq!(
            days,
            vec![TaxDayRow::new(
                date(0),
                [0, 1, 2, 3].map(|index| first[index] + second[index])
            )]
        );
    }

    #[test]
    fn the_bill_rows_list_every_bill_of_the_range_oldest_first_with_the_cancelled_ones() {
        let ledger = ledger_around_midnight();
        let bills = find_tax_bills(&ledger.conn, &LocalClock::default(), date(0), date(1)).unwrap();
        assert_eq!(
            bills
                .iter()
                .map(|bill| (
                    bill.row.is_cancelled(),
                    bill.row.total,
                    bill.by_group,
                    bill.row
                        .cancellation
                        .as_ref()
                        .map(|cancellation| cancellation.reason.clone()),
                ))
                .collect::<Vec<_>>(),
            vec![
                (
                    true,
                    ledger.paid_total("sess-gone"),
                    by_group_of(&ledger, "sess-gone"),
                    Some(String::from("Nhập nhầm"))
                ),
                (
                    false,
                    ledger.paid_total("sess-late"),
                    by_group_of(&ledger, "sess-late"),
                    None
                ),
                (
                    false,
                    ledger.paid_total("sess-after-midnight"),
                    by_group_of(&ledger, "sess-after-midnight"),
                    None
                ),
            ]
        );
    }

    #[test]
    fn cancelled_bills_are_counted_inside_the_range_only() {
        let mut ledger = ledger_around_midnight();
        ledger
            .sell(Sale::new("sess-gone-later", on_day(3, 13, 0)))
            .cancel("sess-gone-later")
            .save();
        let clock = LocalClock::default();
        assert_eq!(
            [
                count_cancelled_bills(&ledger.conn, &clock, date(0), date(1)).unwrap(),
                count_cancelled_bills(&ledger.conn, &clock, date(0), date(3)).unwrap(),
                count_cancelled_bills(&ledger.conn, &clock, date(1), date(2)).unwrap(),
            ],
            [1, 2, 0]
        );
    }
}
