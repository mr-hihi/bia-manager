use bia_core::ids::{Id, UtcMs};
use bia_core::money::Vnd;
use bia_core::ops::PayMethod;
use bia_core::shift::{Shift, ShiftFilter, ShiftKind, ShiftPreview, ShiftStaff, compare_cash};
use bia_core::state::{Bill, SessionStatus};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, named_params};

use super::sales::bill_statuses;
use super::{attendance, get_count, get_id, parse_enum_column, to_enum_column};
use crate::error::ApiResult;

const SHIFT_COLUMNS: &str = "id, kind, closed_at, staff_id, staff_name, receiver_id, \
     receiver_name, from_at, opening_cash, counted_cash, computed_cash, counted_transfer, \
     computed_transfer, late_bill_count, lost, excess, transfer_lost, transfer_excess, left_cash, \
     note";
const COUNTED_AT: &str = "COALESCE(late_synced_at, paid_at)";

/// What the person closing the shift reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftClosing {
    pub kind: ShiftKind,
    pub staff: ShiftStaff,
    pub receiver: Option<ShiftStaff>,
    pub counted_cash: Vnd,
    pub counted_transfer: Vnd,
    pub left_cash: Vnd,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ShiftSales {
    from_at: UtcMs,
    opening_cash: Vnd,
    cash: Vnd,
    transfer: Vnd,
    bill_count: u64,
    late_bill_count: u64,
}

pub fn find_last(conn: &Connection) -> ApiResult<Option<Shift>> {
    let found = conn
        .query_row(
            &format!(
                "SELECT {SHIFT_COLUMNS} FROM shifts ORDER BY closed_at DESC, rowid DESC LIMIT 1"
            ),
            [],
            row_to_shift,
        )
        .optional()?;
    Ok(found)
}

fn find_sales(conn: &Connection, now: UtcMs) -> ApiResult<ShiftSales> {
    let last_shift = find_last(conn)?;
    let after = last_shift.as_ref().map(|shift| shift.closed_at);
    let (cash, transfer, bill_count, late_bill_count, first_paid_at) = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(CASE WHEN method = :cash THEN total ELSE 0 END), 0), \
             COALESCE(SUM(CASE WHEN method = :transfer THEN total ELSE 0 END), 0), \
             COUNT(*), COUNT(late_synced_at), MIN(paid_at) FROM bills \
             WHERE status = :paid AND {COUNTED_AT} <= :now \
             AND (:after IS NULL OR {COUNTED_AT} > :after)"
        ),
        named_params! {
            ":cash": to_enum_column(&PayMethod::Cash)?,
            ":transfer": to_enum_column(&PayMethod::Transfer)?,
            ":paid": bill_statuses::PAID,
            ":now": now.0,
            ":after": after.map(|at| at.0),
        },
        |row| {
            Ok((
                row.get::<_, Vnd>(0)?,
                row.get::<_, Vnd>(1)?,
                get_count(row, 2)?,
                get_count(row, 3)?,
                row.get::<_, Option<i64>>(4)?,
            ))
        },
    )?;
    Ok(ShiftSales {
        from_at: after.or(first_paid_at.map(UtcMs)).unwrap_or(now),
        opening_cash: last_shift.map_or(0, |shift| shift.left_cash),
        cash,
        transfer,
        bill_count,
        late_bill_count,
    })
}

pub fn find_preview(conn: &Connection, now: UtcMs) -> ApiResult<ShiftPreview> {
    let sales = find_sales(conn, now)?;
    let working_staff = attendance::find_working(conn, now)?
        .into_iter()
        .map(|record| ShiftStaff {
            id: record.staff_id,
            name: record.staff_name,
        })
        .collect();
    Ok(ShiftPreview {
        from_at: sales.from_at,
        opening_cash: sales.opening_cash,
        cash: sales.cash,
        expected_cash: sales.opening_cash + sales.cash,
        transfer: sales.transfer,
        bill_count: sales.bill_count,
        late_bill_count: sales.late_bill_count,
        open_table_count: count_open_tables(conn)?,
        working_staff,
    })
}

fn count_open_tables(conn: &Connection) -> ApiResult<u64> {
    let count = conn.query_row(
        "SELECT COUNT(DISTINCT table_id) FROM sessions WHERE status <> ?1",
        [to_enum_column(&SessionStatus::Paid)?],
        |row| get_count(row, 0),
    )?;
    Ok(count)
}

pub fn mark_late_bill(tx: &Transaction, bill: &Bill, received_at: UtcMs) -> ApiResult<()> {
    tx.execute(
        "UPDATE bills SET late_synced_at = :received_at \
         WHERE id = :id AND late_synced_at IS NULL \
         AND EXISTS (SELECT 1 FROM shifts WHERE closed_at >= :paid_at)",
        named_params! {
            ":received_at": received_at.0,
            ":id": bill.id.as_str(),
            ":paid_at": bill.paid_at.0,
        },
    )?;
    Ok(())
}

pub fn close(tx: &Transaction, closing: ShiftClosing, now: UtcMs) -> ApiResult<Shift> {
    let sales = find_sales(tx, now)?;
    let cash_gap = compare_cash(closing.counted_cash, sales.opening_cash + sales.cash);
    let transfer_gap = compare_cash(closing.counted_transfer, sales.transfer);
    let (receiver_id, receiver_name) = closing
        .receiver
        .map(|receiver| (receiver.id, receiver.name))
        .unzip();
    let shift = Shift {
        id: Id::new_v7(),
        kind: closing.kind,
        closed_at: now,
        staff_id: closing.staff.id,
        staff_name: closing.staff.name,
        receiver_id,
        receiver_name,
        from_at: sales.from_at,
        opening_cash: sales.opening_cash,
        counted_cash: closing.counted_cash,
        computed_cash: sales.cash,
        counted_transfer: Some(closing.counted_transfer),
        computed_transfer: sales.transfer,
        late_bill_count: sales.late_bill_count,
        lost: cash_gap.lost,
        excess: cash_gap.excess,
        transfer_lost: transfer_gap.lost,
        transfer_excess: transfer_gap.excess,
        left_cash: closing.left_cash,
        note: closing.note,
    };
    tx.execute(
        &format!(
            "INSERT INTO shifts ({SHIFT_COLUMNS}) VALUES (:id, :kind, :closed_at, :staff_id, \
             :staff_name, :receiver_id, :receiver_name, :from_at, :opening_cash, :counted_cash, \
             :computed_cash, :counted_transfer, :computed_transfer, :late_bill_count, :lost, \
             :excess, :transfer_lost, :transfer_excess, :left_cash, :note)"
        ),
        named_params! {
            ":id": shift.id.as_str(),
            ":kind": to_enum_column(&shift.kind)?,
            ":closed_at": shift.closed_at.0,
            ":staff_id": shift.staff_id.as_str(),
            ":staff_name": shift.staff_name,
            ":receiver_id": shift.receiver_id.as_ref().map(Id::as_str),
            ":receiver_name": shift.receiver_name,
            ":from_at": shift.from_at.0,
            ":opening_cash": shift.opening_cash,
            ":counted_cash": shift.counted_cash,
            ":computed_cash": shift.computed_cash,
            ":counted_transfer": shift.counted_transfer,
            ":computed_transfer": shift.computed_transfer,
            ":late_bill_count": i64::try_from(shift.late_bill_count).unwrap_or(i64::MAX),
            ":lost": shift.lost,
            ":excess": shift.excess,
            ":transfer_lost": shift.transfer_lost,
            ":transfer_excess": shift.transfer_excess,
            ":left_cash": shift.left_cash,
            ":note": shift.note,
        },
    )?;
    Ok(shift)
}

pub fn find_shifts(conn: &Connection, filter: &ShiftFilter) -> ApiResult<Vec<Shift>> {
    let shifts = conn
        .prepare(&format!(
            "SELECT {SHIFT_COLUMNS} FROM shifts \
             WHERE (:from IS NULL OR closed_at >= :from) AND (:to IS NULL OR closed_at < :to) \
             ORDER BY closed_at DESC, rowid DESC"
        ))?
        .query_map(
            named_params! {
                ":from": filter.from.map(|at| at.0),
                ":to": filter.to.map(|at| at.0),
            },
            row_to_shift,
        )?
        .collect::<rusqlite::Result<Vec<Shift>>>()?;
    Ok(shifts)
}

fn row_to_shift(row: &Row) -> rusqlite::Result<Shift> {
    Ok(Shift {
        id: get_id(row, 0)?,
        kind: parse_enum_column(row, 1)?,
        closed_at: UtcMs(row.get(2)?),
        staff_id: get_id(row, 3)?,
        staff_name: row.get(4)?,
        receiver_id: row.get::<_, Option<String>>(5)?.map(Id::from),
        receiver_name: row.get(6)?,
        from_at: UtcMs(row.get(7)?),
        opening_cash: row.get(8)?,
        counted_cash: row.get(9)?,
        computed_cash: row.get(10)?,
        counted_transfer: row.get(11)?,
        computed_transfer: row.get(12)?,
        late_bill_count: get_count(row, 13)?,
        lost: row.get(14)?,
        excess: row.get(15)?,
        transfer_lost: row.get(16)?,
        transfer_excess: row.get(17)?,
        left_cash: row.get(18)?,
        note: row.get(19)?,
    })
}

#[cfg(test)]
mod tests {
    use bia_core::ops::Op;
    use bia_core::state::{Bill, BillStatus};
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;
    use crate::store::sales::{save_bill, save_session};
    use crate::store::test_db::migrated_connection;

    fn cashier() -> ShiftStaff {
        ShiftStaff {
            id: Id::from(ids::CASHIER),
            name: String::from("Thu ngân 1"),
        }
    }

    fn end_of_day(counted_cash: Vnd, left_cash: Vnd) -> ShiftClosing {
        ShiftClosing {
            kind: ShiftKind::EndDay,
            staff: cashier(),
            receiver: None,
            counted_cash,
            counted_transfer: 0,
            left_cash,
            note: String::from("Giao ca"),
        }
    }

    fn sale_ops(session: &str, paid_at: UtcMs) -> Vec<Op> {
        let catalog = sample_catalog();
        let opened = paid_at.minus_hours(1);
        vec![
            testkit::open_table(&catalog, session, ids::TABLE_1, opened),
            testkit::add_items(
                &catalog,
                session,
                &[(ids::WATER, 2)],
                opened.plus_minutes(5),
            ),
        ]
    }

    fn save_sale(
        conn: &mut Connection,
        session: &str,
        paid_at: UtcMs,
        edit: impl FnOnce(&mut Bill),
    ) -> Bill {
        let mut state = testkit::state_after(sale_ops(session, paid_at));
        let payment = testkit::pay_cash(&state, &sample_catalog(), session, paid_at);
        state
            .apply(
                &testkit::env("dev-a", 9, ids::CASHIER, payment),
                &sample_catalog(),
            )
            .unwrap();
        let mut bill = state.bills.values().next().cloned().unwrap();
        edit(&mut bill);
        let tx = conn.transaction().unwrap();
        save_session(&tx, &state.sessions[&Id::from(session)]).unwrap();
        save_bill(&tx, &mut bill, &sample_catalog().clock()).unwrap();
        tx.commit().unwrap();
        bill
    }

    fn save_sale_received_at(
        conn: &mut Connection,
        session: &str,
        paid_at: UtcMs,
        received_at: UtcMs,
    ) -> Bill {
        let bill = save_sale(conn, session, paid_at, |_| {});
        let tx = conn.transaction().unwrap();
        mark_late_bill(&tx, &bill, received_at).unwrap();
        tx.commit().unwrap();
        bill
    }

    fn pay_by_transfer(bill: &mut Bill) {
        bill.method = PayMethod::Transfer;
    }

    fn cancel(bill: &mut Bill) {
        bill.status = BillStatus::Cancelled {
            reason: String::from("Nhập nhầm"),
            by: Id::from(ids::DIRECTOR),
            at: local_time(20, 0),
        };
    }

    fn close_at(conn: &mut Connection, counted_cash: Vnd, now: UtcMs) -> Shift {
        close_with(conn, end_of_day(counted_cash, 0), now)
    }

    fn close_with(conn: &mut Connection, closing: ShiftClosing, now: UtcMs) -> Shift {
        let tx = conn.transaction().unwrap();
        let shift = close(&tx, closing, now).unwrap();
        tx.commit().unwrap();
        shift
    }

    fn day_with_cash_transfer_and_cancelled_bills() -> (Connection, [Bill; 3]) {
        let mut conn = migrated_connection();
        let cash = save_sale(&mut conn, "sess-a", local_time(15, 0), |_| {});
        let transfer = save_sale(&mut conn, "sess-b", local_time(16, 0), pay_by_transfer);
        let cancelled = save_sale(&mut conn, "sess-c", local_time(17, 0), cancel);
        (conn, [cash, transfer, cancelled])
    }

    #[test]
    fn the_first_preview_adds_every_paid_bill_by_method_and_skips_cancelled_ones() {
        let (conn, [cash, transfer, _]) = day_with_cash_transfer_and_cancelled_bills();
        assert_eq!(
            find_sales(&conn, local_time(18, 0)).unwrap(),
            ShiftSales {
                from_at: local_time(15, 0),
                opening_cash: 0,
                cash: cash.draft.total,
                transfer: transfer.draft.total,
                bill_count: 2,
                late_bill_count: 0,
            }
        );
    }

    #[test]
    fn a_preview_leaves_out_bills_paid_after_now() {
        let (conn, [cash, ..]) = day_with_cash_transfer_and_cancelled_bills();
        assert_eq!(
            find_sales(&conn, local_time(15, 30)).unwrap(),
            ShiftSales {
                from_at: local_time(15, 0),
                opening_cash: 0,
                cash: cash.draft.total,
                transfer: 0,
                bill_count: 1,
                late_bill_count: 0,
            }
        );
    }

    #[test]
    fn a_preview_without_bills_starts_now() {
        assert_eq!(
            find_sales(&migrated_connection(), local_time(18, 0)).unwrap(),
            ShiftSales {
                from_at: local_time(18, 0),
                opening_cash: 0,
                cash: 0,
                transfer: 0,
                bill_count: 0,
                late_bill_count: 0,
            }
        );
    }

    #[test]
    fn closing_a_shift_records_the_machine_totals_and_what_was_counted() {
        let (mut conn, [cash, transfer, _]) = day_with_cash_transfer_and_cancelled_bills();
        let shift = close_at(&mut conn, cash.draft.total - 5_000, local_time(18, 0));
        assert_eq!(
            (
                shift.staff_name.as_str(),
                shift.from_at,
                shift.computed_cash,
                shift.computed_transfer,
                shift.counted_cash,
                (shift.lost, shift.excess),
                shift.note.as_str()
            ),
            (
                "Thu ngân 1",
                local_time(15, 0),
                cash.draft.total,
                transfer.draft.total,
                cash.draft.total - 5_000,
                (5_000, 0),
                "Giao ca"
            )
        );
        assert_eq!(
            find_shifts(&conn, &ShiftFilter::default()).unwrap(),
            vec![shift]
        );
    }

    #[test]
    fn cash_over_the_machine_is_recorded_as_excess() {
        let (mut conn, [cash, ..]) = day_with_cash_transfer_and_cancelled_bills();
        let shift = close_at(&mut conn, cash.draft.total + 20_000, local_time(18, 0));
        assert_eq!((shift.lost, shift.excess), (0, 20_000));
    }

    #[test]
    fn two_shifts_in_a_row_never_count_the_same_bill() {
        let (mut conn, [cash, transfer, _]) = day_with_cash_transfer_and_cancelled_bills();
        let first = close_at(&mut conn, cash.draft.total, local_time(16, 30));
        let late = save_sale(&mut conn, "sess-d", local_time(17, 30), |_| {});
        let second = close_at(&mut conn, late.draft.total, local_time(19, 0));
        assert_eq!(
            [
                (first.computed_cash, first.computed_transfer),
                (second.computed_cash, second.computed_transfer),
            ],
            [
                (cash.draft.total, transfer.draft.total),
                (late.draft.total, 0)
            ]
        );
        assert_eq!(second.from_at, first.closed_at);
    }

    #[test]
    fn a_bill_paid_at_the_closing_moment_belongs_to_that_shift_only() {
        let (mut conn, [cash, ..]) = day_with_cash_transfer_and_cancelled_bills();
        let first = close_at(&mut conn, cash.draft.total, local_time(15, 0));
        let second = close_at(&mut conn, 0, local_time(18, 0));
        assert_eq!(
            (first.computed_cash, second.computed_cash),
            (cash.draft.total, 0)
        );
    }

    #[test]
    fn a_bill_paid_before_the_last_close_but_received_after_it_joins_the_open_shift_as_late() {
        let mut conn = migrated_connection();
        let early = save_sale(&mut conn, "sess-a", local_time(15, 0), |_| {});
        let first = close_at(&mut conn, early.draft.total, local_time(16, 30));
        let late = save_sale_received_at(&mut conn, "sess-b", local_time(16, 0), local_time(17, 0));
        assert_eq!(
            find_sales(&conn, local_time(18, 0)).unwrap(),
            ShiftSales {
                from_at: first.closed_at,
                opening_cash: 0,
                cash: late.draft.total,
                transfer: 0,
                bill_count: 1,
                late_bill_count: 1,
            }
        );
        let second = close_at(&mut conn, late.draft.total, local_time(19, 0));
        assert_eq!(
            (
                first.late_bill_count,
                second.computed_cash,
                second.late_bill_count
            ),
            (0, late.draft.total, 1)
        );
        assert_eq!(
            find_shifts(&conn, &ShiftFilter::default())
                .unwrap()
                .iter()
                .map(|shift| shift.late_bill_count)
                .collect::<Vec<_>>(),
            vec![1, 0]
        );
    }

    #[test]
    fn a_late_bill_waits_for_the_preview_that_reaches_the_moment_it_was_received() {
        let mut conn = migrated_connection();
        close_at(&mut conn, 0, local_time(16, 30));
        save_sale_received_at(&mut conn, "sess-a", local_time(16, 0), local_time(17, 0));
        let counted_by = |now: UtcMs| find_sales(&conn, now).unwrap().bill_count;
        assert_eq!(
            [
                counted_by(local_time(16, 45)),
                counted_by(local_time(17, 0))
            ],
            [0, 1]
        );
    }

    #[test]
    fn a_bill_paid_after_the_last_close_is_not_late() {
        let mut conn = migrated_connection();
        close_at(&mut conn, 0, local_time(16, 30));
        let after =
            save_sale_received_at(&mut conn, "sess-a", local_time(17, 0), local_time(17, 5));
        assert_eq!(
            find_sales(&conn, local_time(18, 0)).unwrap(),
            ShiftSales {
                from_at: local_time(16, 30),
                opening_cash: 0,
                cash: after.draft.total,
                transfer: 0,
                bill_count: 1,
                late_bill_count: 0,
            }
        );
    }

    #[test]
    fn a_bill_paid_at_the_closing_moment_but_received_later_is_late() {
        let mut conn = migrated_connection();
        close_at(&mut conn, 0, local_time(16, 30));
        save_sale_received_at(&mut conn, "sess-a", local_time(16, 30), local_time(17, 0));
        assert_eq!(
            find_sales(&conn, local_time(18, 0))
                .unwrap()
                .late_bill_count,
            1
        );
    }

    #[test]
    fn marking_a_bill_again_keeps_the_first_moment_it_was_received() {
        let mut conn = migrated_connection();
        close_at(&mut conn, 0, local_time(16, 30));
        let bill = save_sale_received_at(&mut conn, "sess-a", local_time(16, 0), local_time(17, 0));
        let tx = conn.transaction().unwrap();
        mark_late_bill(&tx, &bill, local_time(19, 0)).unwrap();
        tx.commit().unwrap();
        assert_eq!(find_sales(&conn, local_time(17, 30)).unwrap().bill_count, 1);
    }

    #[test]
    fn find_shifts_lists_the_newest_first_within_the_bounds() {
        let mut conn = migrated_connection();
        for hour in [9, 12, 15] {
            close_at(&mut conn, 0, local_time(hour, 0));
        }
        let closed_ats = |filter: ShiftFilter| -> Vec<UtcMs> {
            find_shifts(&conn, &filter)
                .unwrap()
                .iter()
                .map(|shift| shift.closed_at)
                .collect()
        };
        assert_eq!(
            [
                closed_ats(ShiftFilter::default()),
                closed_ats(ShiftFilter {
                    from: Some(local_time(12, 0)),
                    to: Some(local_time(15, 0)),
                }),
            ],
            [
                vec![local_time(15, 0), local_time(12, 0), local_time(9, 0)],
                vec![local_time(12, 0)]
            ]
        );
    }

    #[test]
    fn the_cash_left_in_the_drawer_opens_the_next_shift_and_is_expected_in_it() {
        let (mut conn, [cash, ..]) = day_with_cash_transfer_and_cancelled_bills();
        close_with(
            &mut conn,
            end_of_day(cash.draft.total, 500_000),
            local_time(18, 0),
        );
        let next = close_at(&mut conn, 490_000, local_time(19, 0));
        assert_eq!(
            (
                next.opening_cash,
                next.computed_cash,
                next.lost,
                next.excess
            ),
            (500_000, 0, 10_000, 0)
        );
    }

    #[test]
    fn transfers_seen_are_compared_with_the_machine_apart_from_the_cash() {
        let (mut conn, [cash, transfer, _]) = day_with_cash_transfer_and_cancelled_bills();
        let shift = close_with(
            &mut conn,
            ShiftClosing {
                counted_transfer: transfer.draft.total + 7_000,
                ..end_of_day(cash.draft.total, 0)
            },
            local_time(18, 0),
        );
        assert_eq!(
            (
                (shift.lost, shift.excess),
                (shift.transfer_lost, shift.transfer_excess)
            ),
            ((0, 0), (0, 7_000))
        );
    }

    #[test]
    fn a_shift_closed_by_an_older_version_leaves_no_cash_and_no_transfer_count() {
        let conn = migrated_connection();
        conn.execute(
            "INSERT INTO shifts (id, closed_at, staff_id, staff_name, from_at, counted_cash, \
             computed_cash, computed_transfer, lost, excess) \
             VALUES ('old', ?1, 'staff-1', 'An', 0, 900, 900, 50, 0, 0)",
            [local_time(16, 0).0],
        )
        .unwrap();
        let shift = find_last(&conn).unwrap().unwrap();
        assert_eq!(
            (shift.kind, shift.counted_transfer, shift.left_cash),
            (ShiftKind::Close, None, 0)
        );
    }
}
