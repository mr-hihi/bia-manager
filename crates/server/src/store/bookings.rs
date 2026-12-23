use bia_core::booking::{Booking, BookingQuery, BookingSettings, BookingStatus};
use bia_core::ids::{Id, UtcMs};
use rusqlite::{Connection, OptionalExtension, Transaction, named_params, params};

use super::catalog::{self, meta_keys};
use super::sales::find_json_rows;
use super::{parse_json_column, to_enum_column, to_json_column};
use crate::error::{ApiError, ApiResult};

const BOOKING_LIST_LIMIT: i64 = 500;

pub fn save_booking(tx: &Transaction, booking: &Booking) -> ApiResult<()> {
    tx.execute(
        "INSERT INTO bookings (id, table_id, table_type_id, start_at, end_at, status, \
         customer_name, phone, data, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
         ON CONFLICT (id) DO UPDATE SET table_id = excluded.table_id, \
         table_type_id = excluded.table_type_id, start_at = excluded.start_at, \
         end_at = excluded.end_at, status = excluded.status, \
         customer_name = excluded.customer_name, phone = excluded.phone, \
         data = excluded.data, updated_at = excluded.updated_at",
        params![
            booking.id.as_str(),
            booking.table_id.as_ref().map(Id::as_str),
            booking.table_type_id.as_ref().map(Id::as_str),
            booking.start_at.0,
            booking.end_at.0,
            to_enum_column(&booking.status)?,
            booking.customer_name,
            booking.phone,
            to_json_column(booking)?,
            booking.updated_at.0,
        ],
    )?;
    Ok(())
}

pub fn find_booking(conn: &Connection, id: &Id) -> ApiResult<Option<Booking>> {
    Ok(conn
        .query_row(
            "SELECT data FROM bookings WHERE id = ?1",
            [id.as_str()],
            |row| parse_json_column(row, 0),
        )
        .optional()?)
}

pub fn find_hot_bookings(conn: &Connection, since: UtcMs) -> ApiResult<Vec<Booking>> {
    find_json_rows(
        conn,
        "SELECT data FROM bookings WHERE status IN (?1, ?2) OR end_at >= ?3",
        params![
            to_enum_column(&BookingStatus::Pending)?,
            to_enum_column(&BookingStatus::Held)?,
            since.0
        ],
    )
}

pub fn find_bookings(conn: &Connection, query: &BookingQuery) -> ApiResult<Vec<Booking>> {
    let status = query.status.as_ref().map(to_enum_column).transpose()?;
    let mut statement = conn.prepare(
        "SELECT data FROM bookings \
         WHERE (:from IS NULL OR end_at > :from) AND (:to IS NULL OR start_at < :to) \
         AND (:status IS NULL OR status = :status) \
         ORDER BY start_at DESC, rowid DESC LIMIT :limit",
    )?;
    let bookings = statement
        .query_map(
            named_params! {
                ":from": query.from.map(|at| at.0),
                ":to": query.to.map(|at| at.0),
                ":status": status,
                ":limit": BOOKING_LIST_LIMIT,
            },
            |row| parse_json_column(row, 0),
        )?
        .collect::<rusqlite::Result<Vec<Booking>>>()?;
    Ok(bookings)
}

pub fn find_booking_settings(conn: &Connection) -> ApiResult<BookingSettings> {
    let Some(json) = catalog::find_meta(conn, meta_keys::BOOKING_SETTINGS)? else {
        return Ok(BookingSettings::default());
    };
    serde_json::from_str(&json).map_err(ApiError::internal)
}

pub fn save_booking_settings(conn: &Connection, settings: &BookingSettings) -> ApiResult<()> {
    catalog::save_meta(
        conn,
        meta_keys::BOOKING_SETTINGS,
        &to_json_column(settings)?,
    )
}

#[cfg(test)]
mod tests {
    use bia_core::state::FlagNote;
    use bia_core::testkit::{ids, local_time};

    use super::*;
    use crate::store::test_db::migrated_connection;

    fn booking(id: &str, status: BookingStatus, start_at: UtcMs, end_at: UtcMs) -> Booking {
        Booking {
            id: Id::from(id),
            customer_name: String::from("Anh Nam"),
            phone: String::from("0912345678"),
            party_size: 4,
            table_type_id: Some(Id::from(ids::POOL_TYPE)),
            table_id: Some(Id::from(ids::TABLE_1)),
            start_at,
            end_at,
            hold_until: start_at.plus_minutes(15),
            note: String::from("gần cửa sổ"),
            status,
            created_by: Id::from(ids::CASHIER),
            session_id: None,
            updated_at: start_at,
            flags: Vec::<FlagNote>::new(),
        }
    }

    fn evening(id: &str, status: BookingStatus) -> Booking {
        booking(id, status, local_time(19, 0), local_time(20, 0))
    }

    fn saved(conn: &mut Connection, bookings: &[Booking]) {
        let tx = conn.transaction().unwrap();
        for booking in bookings {
            save_booking(&tx, booking).unwrap();
        }
        tx.commit().unwrap();
    }

    fn ids_of(bookings: &[Booking]) -> Vec<String> {
        bookings
            .iter()
            .map(|booking| booking.id.to_string())
            .collect()
    }

    fn row_count(conn: &Connection) -> i64 {
        conn.query_row("SELECT COUNT(*) FROM bookings", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_booking_is_stored_whole_and_saving_it_again_updates_the_same_row() {
        let mut conn = migrated_connection();
        let held = evening("bk-1", BookingStatus::Held);
        saved(&mut conn, std::slice::from_ref(&held));
        assert_eq!(find_booking(&conn, &held.id).unwrap(), Some(held.clone()));
        let arrived = Booking {
            status: BookingStatus::Arrived,
            session_id: Some(Id::from("sess-a")),
            ..held
        };
        saved(&mut conn, std::slice::from_ref(&arrived));
        assert_eq!(row_count(&conn), 1);
        assert_eq!(find_booking(&conn, &arrived.id).unwrap(), Some(arrived));
        assert_eq!(find_booking(&conn, &Id::from("missing")).unwrap(), None);
    }

    #[test]
    fn a_booking_across_the_day_start_is_listed_on_both_days_and_one_touching_it_on_one() {
        let mut conn = migrated_connection();
        let day_start = local_time(6, 0);
        let previous_day_start = day_start.minus_hours(24);
        let next_day_start = day_start.plus_minutes(24 * 60);
        saved(
            &mut conn,
            &[
                booking(
                    "across",
                    BookingStatus::Held,
                    local_time(5, 0),
                    local_time(7, 0),
                ),
                booking(
                    "ends-at-start",
                    BookingStatus::Held,
                    local_time(4, 0),
                    day_start,
                ),
                booking(
                    "starts-at-end",
                    BookingStatus::Held,
                    next_day_start,
                    next_day_start.plus_minutes(60),
                ),
            ],
        );
        let list = |from: UtcMs, to: UtcMs| {
            let mut found = ids_of(
                &find_bookings(
                    &conn,
                    &BookingQuery {
                        from: Some(from),
                        to: Some(to),
                        status: None,
                    },
                )
                .unwrap(),
            );
            found.sort();
            found
        };
        assert_eq!(
            [
                list(previous_day_start, day_start),
                list(day_start, next_day_start),
                list(next_day_start, next_day_start.plus_minutes(24 * 60)),
            ],
            [
                vec!["across", "ends-at-start"],
                vec!["across"],
                vec!["starts-at-end"],
            ]
        );
    }

    #[test]
    fn the_list_filters_by_time_overlap_and_status_and_shows_the_latest_start_first() {
        let mut conn = migrated_connection();
        saved(
            &mut conn,
            &[
                booking(
                    "early",
                    BookingStatus::Held,
                    local_time(10, 0),
                    local_time(11, 0),
                ),
                evening("evening", BookingStatus::Held),
                booking(
                    "late",
                    BookingStatus::Cancelled,
                    local_time(21, 0),
                    local_time(22, 0),
                ),
            ],
        );
        let list = |from, to, status| {
            ids_of(&find_bookings(&conn, &BookingQuery { from, to, status }).unwrap())
        };
        assert_eq!(
            [
                list(None, None, None),
                list(Some(local_time(19, 0)), Some(local_time(21, 0)), None),
                list(None, None, Some(BookingStatus::Cancelled)),
                list(Some(local_time(11, 0)), None, Some(BookingStatus::Held)),
            ],
            [
                vec!["late", "evening", "early"],
                vec!["evening"],
                vec!["late"],
                vec!["evening"],
            ]
        );
    }

    #[test]
    fn the_hot_load_keeps_open_bookings_of_any_age_and_final_ones_that_ended_recently() {
        let mut conn = migrated_connection();
        let old = |id: &str, status| booking(id, status, local_time(8, 0), local_time(9, 0));
        saved(
            &mut conn,
            &[
                old("old-pending", BookingStatus::Pending),
                old("old-held", BookingStatus::Held),
                old("old-cancelled", BookingStatus::Cancelled),
                evening("new-arrived", BookingStatus::Arrived),
            ],
        );
        let mut hot = ids_of(&find_hot_bookings(&conn, local_time(12, 0)).unwrap());
        hot.sort();
        assert_eq!(hot, vec!["new-arrived", "old-held", "old-pending"]);
    }

    #[test]
    fn settings_default_when_never_saved_and_read_the_seeded_keys() {
        let conn = migrated_connection();
        assert_eq!(
            find_booking_settings(&conn).unwrap(),
            BookingSettings::default()
        );
        catalog::save_meta(
            &conn,
            meta_keys::BOOKING_SETTINGS,
            "{\"Enabled\":true,\"Hold_Minutes\":20}",
        )
        .unwrap();
        assert_eq!(
            find_booking_settings(&conn).unwrap(),
            BookingSettings {
                enabled: true,
                hold_minutes: 20,
                ..BookingSettings::default()
            }
        );
    }

    #[test]
    fn saved_settings_replace_the_seeded_ones_under_snake_case_keys() {
        let conn = migrated_connection();
        catalog::save_meta(&conn, meta_keys::BOOKING_SETTINGS, "{\"Hold_Minutes\":20}").unwrap();
        let settings = BookingSettings {
            hold_minutes: 25,
            warn_minutes: 45,
            ..BookingSettings::default()
        };
        save_booking_settings(&conn, &settings).unwrap();
        assert_eq!(find_booking_settings(&conn).unwrap(), settings);
        let stored = catalog::find_meta(&conn, meta_keys::BOOKING_SETTINGS)
            .unwrap()
            .unwrap();
        assert!(stored.contains("\"hold_minutes\":25"));
        assert!(!stored.contains("Hold_Minutes"));
    }
}
