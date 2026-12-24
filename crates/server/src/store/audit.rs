use bia_core::audit::{ACTIONS, AuditFilter, AuditRow, OP_ACTIONS};
use bia_core::ids::{Id, UtcMs};
use bia_core::list::{PAGE_SIZE, Page, page_number, page_offset};
use bia_core::ops::SERVER_DEVICE_ID;
use bia_core::sync::OpStatus;
use bia_core::text;
use rusqlite::types::Value;
use rusqlite::{Connection, Row, ToSql, Transaction, params};

use super::{get_count, to_enum_column};
use crate::clock;
use crate::error::ApiResult;

pub use bia_core::audit::actions;

pub const SERVER_SOURCE: &str = "Máy tính";

pub mod tables {
    pub const STAFF: &str = "staff";
    pub const ROLES: &str = "roles";
    pub const CLUB: &str = "club";
    pub const CUSTOMERS: &str = "customers";
    pub const BILLS: &str = "bills";
    pub const SHIFTS: &str = "shifts";
    pub const ATTENDANCE: &str = "attendance";
    pub const HOURLY_RATES: &str = "hourly_rates";
    pub const PAYROLL_CLOSINGS: &str = "payroll_closings";
    pub const PAYROLL_ADJUSTMENTS: &str = "payroll_adjustments";
    pub const TABLE_TYPES: &str = "table_types";
    pub const TABLES: &str = "tables";
    pub const PRICE_BANDS: &str = "price_bands";
    pub const CATEGORIES: &str = "categories";
    pub const UNITS: &str = "units";
    pub const PRODUCTS: &str = "products";
    pub const PROMOTIONS: &str = "promotions";
    pub const CLOTH_CHANGES: &str = "cloth_changes";
    pub const MAINTENANCE: &str = "maintenance";
    pub const TAX_PROFILE: &str = "tax_profile";
    pub const BOOKING_SETTINGS: &str = "booking_settings";
    pub const SUPPLIERS: &str = "suppliers";
    pub const STOCK_DOCS: &str = "stock_docs";
    pub const STOCKTAKES: &str = "stocktakes";
    pub const TRANSFER_ACCOUNTS: &str = "transfer_accounts";
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    pub actor_id: Option<Id>,
    pub action: &'static str,
    pub table_name: &'static str,
    pub record_id: String,
    pub description: String,
    pub source: String,
}

pub fn record(tx: &Transaction, entry: &AuditEntry) -> ApiResult<()> {
    tx.execute(
        "INSERT INTO audit_log (at, actor_id, action, table_name, record_id, description, source) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            clock::now().0,
            entry.actor_id.as_ref().map(Id::as_str),
            entry.action,
            entry.table_name,
            entry.record_id,
            entry.description,
            entry.source,
        ],
    )?;
    Ok(())
}

pub fn find_audit_page(conn: &Connection, filter: &AuditFilter) -> ApiResult<Page<AuditRow>> {
    let page = page_number(filter.page);
    let bound = BoundAuditFilter::new(filter)?;
    let events = events_sql();
    let limit = i64::from(PAGE_SIZE);
    let offset = i64::try_from(page_offset(page)).unwrap_or(i64::MAX);
    let mut page_params = bound.named();
    page_params.push((":limit", &limit));
    page_params.push((":offset", &offset));
    let rows = conn
        .prepare(&format!(
            "{events} SELECT at, action, staff_name, role_name, description, source FROM shown \
             ORDER BY at DESC, origin DESC, row_id DESC LIMIT :limit OFFSET :offset"
        ))?
        .query_map(page_params.as_slice(), row_to_audit_row)?
        .collect::<rusqlite::Result<Vec<AuditRow>>>()?;
    let total = conn.query_row(
        &format!("{events} SELECT COUNT(*) FROM shown"),
        bound.named().as_slice(),
        |row| get_count(row, 0),
    )?;
    Ok(Page { rows, total, page })
}

fn describe_action_sql() -> String {
    let label_arms: String = ACTIONS
        .iter()
        .map(|info| {
            format!(
                " WHEN '{}' THEN '{}'",
                info.code,
                info.label.replace('\'', "''")
            )
        })
        .collect();
    format!("CASE e.action{label_arms} ELSE e.action END")
}

fn events_sql() -> String {
    let action_arms: String = OP_ACTIONS
        .iter()
        .map(|(kind, code)| format!(" WHEN '{kind}' THEN '{code}'"))
        .collect();
    let action_label = describe_action_sql();
    format!(
        "WITH events AS ( \
             SELECT a.at AS at, a.actor_id AS actor_id, a.action AS action, \
                 a.description AS description, a.source AS source, 0 AS origin, a.id AS row_id \
             FROM audit_log a \
             UNION ALL \
             SELECT o.client_ts, o.actor_id, CASE o.kind{action_arms} ELSE o.kind END, \
                 concat_ws(' · ', t.name, json_extract(o.payload, '$.customer_name'), \
                     (SELECT group_concat(json_extract(l.value, '$.name') || ' ×' \
                         || json_extract(l.value, '$.qty'), ', ') \
                      FROM json_each(o.payload, '$.lines') l), \
                     CASE WHEN b.bill_no IS NOT NULL THEN 'Hóa đơn #' || b.bill_no END, \
                     CASE WHEN json_extract(o.payload, '$.reason') <> '' \
                         THEN 'Lý do: ' || json_extract(o.payload, '$.reason') END), \
                 CASE WHEN o.device_id = :server THEN :server_source \
                     WHEN d.label <> '' THEN d.label ELSE o.device_id END, \
                 1, o.seq \
             FROM ops o \
             LEFT JOIN sessions s ON s.id = json_extract(o.payload, '$.session_id') \
             LEFT JOIN tables t ON t.id = COALESCE(json_extract(o.payload, '$.table_id'), s.table_id) \
             LEFT JOIN bills b ON b.id = json_extract(o.payload, '$.bill_id') \
             LEFT JOIN devices d ON d.id = o.device_id \
             WHERE o.status IN (:applied, :flagged) \
         ), shown AS ( \
             SELECT e.at AS at, e.action AS action, e.description AS description, \
                 e.source AS source, e.origin AS origin, e.row_id AS row_id, \
                 st.name AS staff_name, r.name AS role_name \
             FROM events e \
             LEFT JOIN staff st ON st.id = e.actor_id \
             LEFT JOIN roles r ON r.id = st.role_id \
             WHERE (:from IS NULL OR e.at >= :from) AND (:to IS NULL OR e.at < :to) \
                 AND (:action IS NULL OR e.action = :action) \
                 AND (:staff IS NULL OR e.actor_id = :staff) \
                 AND (:q IS NULL OR instr(fold({action_label} || ' ' \
                     || e.description || ' ' || COALESCE(st.name, '') || ' ' || e.source), :q) > 0) \
         )"
    )
}

struct BoundAuditFilter {
    values: [(&'static str, Value); 9],
}

impl BoundAuditFilter {
    fn new(filter: &AuditFilter) -> ApiResult<BoundAuditFilter> {
        let action = filter
            .action
            .as_deref()
            .map(str::trim)
            .filter(|code| !code.is_empty())
            .map(str::to_owned);
        let keyword = text::fold(filter.q.as_deref().unwrap_or_default());
        Ok(BoundAuditFilter {
            values: [
                (":from", filter.from.map(|at| at.0).into()),
                (":to", filter.to.map(|at| at.0).into()),
                (":action", action.into()),
                (
                    ":staff",
                    filter
                        .staff
                        .as_ref()
                        .map(|id| id.as_str().to_owned())
                        .into(),
                ),
                (":q", (!keyword.is_empty()).then_some(keyword).into()),
                (":applied", to_enum_column(&OpStatus::Applied)?.into()),
                (":flagged", to_enum_column(&OpStatus::Flagged)?.into()),
                (":server", SERVER_DEVICE_ID.to_owned().into()),
                (":server_source", SERVER_SOURCE.to_owned().into()),
            ],
        })
    }

    fn named(&self) -> Vec<(&str, &dyn ToSql)> {
        self.values
            .iter()
            .map(|(name, value)| (*name, value as &dyn ToSql))
            .collect()
    }
}

fn row_to_audit_row(row: &Row) -> rusqlite::Result<AuditRow> {
    Ok(AuditRow {
        at: UtcMs(row.get(0)?),
        action: row.get(1)?,
        staff_name: row.get(2)?,
        role_name: row.get(3)?,
        description: row.get(4)?,
        source: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use bia_core::ops::{BillCancelled, Op};
    use bia_core::state::SalesState;
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;
    use crate::store::sales::{save_bill, save_session};
    use crate::store::test_db::{migrated_connection, seed_staff};
    use crate::store::{catalog, ops};

    const SESSION: &str = "sess-a";
    const PHONE_NAME: &str = "Điện thoại quầy";
    const DIRECTOR_IP: &str = "192.168.1.9";
    const CASHIER_IP: &str = "192.168.1.20";

    #[derive(Debug, PartialEq, Eq)]
    struct StoredAuditRow {
        actor_id: Option<String>,
        action: String,
        table_name: String,
        record_id: String,
        description: String,
        source: String,
    }

    fn at(minutes: u32) -> UtcMs {
        local_time(9, 0).plus_minutes(minutes)
    }

    fn price_change(actor_id: Option<Id>) -> AuditEntry {
        AuditEntry {
            actor_id,
            action: "DATA_EDIT",
            table_name: "products",
            record_id: String::from("p-1"),
            description: String::from("Đổi giá Nước suối 10.000 → 12.000"),
            source: String::from("Máy tính"),
        }
    }

    fn conn_after_recording(entries: &[AuditEntry]) -> Connection {
        let mut conn = migrated_connection();
        let tx = conn.transaction().unwrap();
        for entry in entries {
            record(&tx, entry).unwrap();
        }
        tx.commit().unwrap();
        conn
    }

    fn find_audit_rows(conn: &Connection) -> Vec<StoredAuditRow> {
        let mut statement = conn
            .prepare(
                "SELECT actor_id, action, table_name, record_id, description, source \
                 FROM audit_log ORDER BY id",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                Ok(StoredAuditRow {
                    actor_id: row.get(0)?,
                    action: row.get(1)?,
                    table_name: row.get(2)?,
                    record_id: row.get(3)?,
                    description: row.get(4)?,
                    source: row.get(5)?,
                })
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }

    fn recorded_at_between_two_clock_reads() -> (UtcMs, i64, UtcMs) {
        let before = clock::now();
        let conn = conn_after_recording(&[price_change(None)]);
        let at = conn
            .query_row("SELECT at FROM audit_log", [], |row| row.get(0))
            .unwrap();
        (before, at, clock::now())
    }

    fn expected_row(actor_id: Option<&str>) -> StoredAuditRow {
        StoredAuditRow {
            actor_id: actor_id.map(str::to_owned),
            action: String::from("DATA_EDIT"),
            table_name: String::from("products"),
            record_id: String::from("p-1"),
            description: String::from("Đổi giá Nước suối 10.000 → 12.000"),
            source: String::from("Máy tính"),
        }
    }

    fn insert_audit_row(
        conn: &Connection,
        at: UtcMs,
        actor_id: Option<&str>,
        action: &str,
        description: &str,
        source: &str,
    ) {
        conn.execute(
            "INSERT INTO audit_log (at, actor_id, action, table_name, record_id, description, \
             source) VALUES (?1, ?2, ?3, 'staff', 'x', ?4, ?5)",
            params![at.0, actor_id, action, description, source],
        )
        .unwrap();
    }

    fn conn_with_activity() -> Connection {
        let mut conn = migrated_connection();
        let shop = sample_catalog();
        seed_staff(&conn, &shop);
        for table_type in &shop.table_types {
            catalog::insert_table_type(&conn, table_type).unwrap();
        }
        for table in &shop.tables {
            catalog::insert_table(&conn, table).unwrap();
        }
        conn.execute(
            "INSERT INTO devices (id, label, last_seen_at) VALUES ('dev-a', ?1, 0)",
            [PHONE_NAME],
        )
        .unwrap();
        let open = testkit::env(
            "dev-a",
            1,
            ids::CASHIER,
            testkit::open_table(&shop, SESSION, ids::TABLE_1, at(0)),
        );
        let items = testkit::env(
            "dev-a",
            2,
            ids::CASHIER,
            testkit::add_items(&shop, SESSION, &[(ids::WATER, 2)], at(5)),
        );
        let mut state = SalesState::default();
        state.apply(&open, &shop).unwrap();
        state.apply(&items, &shop).unwrap();
        let payment = testkit::env(
            "dev-a",
            3,
            ids::DIRECTOR,
            testkit::pay_cash(&state, &shop, SESSION, at(60)),
        );
        let paid = state.apply(&payment, &shop).unwrap();
        let stop = testkit::env(
            "dev-a",
            4,
            ids::CASHIER,
            testkit::stop_table(SESSION, 1, at(30)),
        );
        let cancel = testkit::env(
            SERVER_DEVICE_ID,
            1,
            ids::DIRECTOR,
            Op::BillCancelled(BillCancelled {
                session_id: Id::from(SESSION),
                bill_id: paid.bills[0].clone(),
                reason: String::from("Khách đổi ý"),
                at: at(90),
            }),
        );
        let tx = conn.transaction().unwrap();
        for env in [&open, &items, &payment] {
            ops::insert(&tx, env, OpStatus::Applied, None).unwrap();
        }
        ops::insert(&tx, &stop, OpStatus::Rejected, Some("unknown session")).unwrap();
        ops::insert(&tx, &cancel, OpStatus::Applied, None).unwrap();
        save_session(&tx, state.sessions.values().next().unwrap()).unwrap();
        save_bill(
            &tx,
            state.bills.get_mut(&paid.bills[0]).unwrap(),
            &shop.clock(),
        )
        .unwrap();
        tx.commit().unwrap();
        insert_audit_row(
            &conn,
            local_time(8, 0),
            Some(ids::DIRECTOR),
            actions::LOGIN,
            "Đăng nhập thành công",
            DIRECTOR_IP,
        );
        insert_audit_row(
            &conn,
            at(2),
            None,
            actions::LOGIN_FAIL,
            "Sai mật khẩu tài khoản thu_ngan",
            CASHIER_IP,
        );
        insert_audit_row(
            &conn,
            at(20),
            Some(ids::DIRECTOR),
            actions::DATA_EDIT,
            "Đổi giá Cà phê đá 20.000 → 22.000",
            SERVER_SOURCE,
        );
        insert_audit_row(
            &conn,
            at(120),
            Some(ids::DIRECTOR),
            actions::SHIFT_CLOSE,
            "Chốt ca: tiền đếm 90.000",
            DIRECTOR_IP,
        );
        conn
    }

    fn find_page(conn: &Connection, filter: AuditFilter) -> Page<AuditRow> {
        find_audit_page(conn, &filter).unwrap()
    }

    fn find_actions(conn: &Connection, filter: AuditFilter) -> Vec<String> {
        find_page(conn, filter)
            .rows
            .into_iter()
            .map(|row| row.action)
            .collect()
    }

    fn find_descriptions(conn: &Connection) -> Vec<(String, String)> {
        find_page(conn, AuditFilter::default())
            .rows
            .into_iter()
            .map(|row| (row.action, row.description))
            .collect()
    }

    fn find_sources(conn: &Connection) -> Vec<(String, String)> {
        find_page(conn, AuditFilter::default())
            .rows
            .into_iter()
            .map(|row| (row.action, row.source))
            .collect()
    }

    fn pages_of_a_hundred_and_twenty_rows() -> [(u32, u64, usize); 4] {
        let conn = migrated_connection();
        for minute in 0..120 {
            insert_audit_row(
                &conn,
                at(minute),
                None,
                actions::LOGIN,
                "Đăng nhập",
                CASHIER_IP,
            );
        }
        [0, 2, 3, 4].map(|page| {
            let found = find_page(
                &conn,
                AuditFilter {
                    page,
                    ..AuditFilter::default()
                },
            );
            (found.page, found.total, found.rows.len())
        })
    }

    #[test]
    fn record_writes_one_row_per_entry_with_every_field() {
        assert_eq!(
            find_audit_rows(&conn_after_recording(&[
                price_change(Some(Id::from("s-1"))),
                price_change(None),
            ])),
            vec![expected_row(Some("s-1")), expected_row(None)]
        );
    }

    #[test]
    fn record_stamps_the_current_time() {
        let (before, at, after) = recorded_at_between_two_clock_reads();
        assert!(before.0 <= at && at <= after.0);
    }

    #[test]
    fn the_log_unites_admin_rows_with_applied_ops_newest_first() {
        let conn = conn_with_activity();
        let found = find_page(&conn, AuditFilter::default());
        assert_eq!(
            (
                found.total,
                found
                    .rows
                    .into_iter()
                    .map(|row| row.action)
                    .collect::<Vec<_>>()
            ),
            (
                8,
                [
                    actions::SHIFT_CLOSE,
                    actions::BILL_DELETE,
                    actions::BILL_PAY,
                    actions::DATA_EDIT,
                    actions::ITEM_ADD,
                    actions::LOGIN_FAIL,
                    actions::TABLE_START,
                    actions::LOGIN,
                ]
                .map(str::to_owned)
                .to_vec()
            )
        );
    }

    #[test]
    fn an_op_row_names_the_table_the_items_the_bill_and_the_reason() {
        assert_eq!(
            find_descriptions(&conn_with_activity())
                .into_iter()
                .filter(|(action, _)| {
                    [
                        actions::TABLE_START,
                        actions::ITEM_ADD,
                        actions::BILL_PAY,
                        actions::BILL_DELETE,
                    ]
                    .contains(&action.as_str())
                })
                .collect::<Vec<_>>(),
            [
                (
                    actions::BILL_DELETE,
                    "Bàn 1 · Hóa đơn #1 · Lý do: Khách đổi ý"
                ),
                (actions::BILL_PAY, "Bàn 1 · Hóa đơn #1"),
                (actions::ITEM_ADD, "Bàn 1 · Nước suối ×2"),
                (actions::TABLE_START, "Bàn 1"),
            ]
            .map(|(action, description)| (action.to_owned(), description.to_owned()))
            .to_vec()
        );
    }

    #[test]
    fn an_admin_row_keeps_the_description_it_was_recorded_with() {
        assert!(find_descriptions(&conn_with_activity()).contains(&(
            String::from(actions::SHIFT_CLOSE),
            String::from("Chốt ca: tiền đếm 90.000")
        )));
    }

    #[test]
    fn an_op_row_shows_the_device_label_the_device_id_or_the_computer() {
        let conn = conn_with_activity();
        let labelled = find_sources(&conn);
        conn.execute("UPDATE devices SET label = ''", []).unwrap();
        let unlabelled = find_sources(&conn);
        let source_of = |sources: &[(String, String)], action: &str| {
            sources
                .iter()
                .find(|(code, _)| code == action)
                .map(|(_, source)| source.clone())
        };
        assert_eq!(
            [
                source_of(&labelled, actions::BILL_PAY),
                source_of(&unlabelled, actions::BILL_PAY),
                source_of(&labelled, actions::BILL_DELETE),
                source_of(&labelled, actions::LOGIN),
            ],
            [
                Some(String::from(PHONE_NAME)),
                Some(String::from("dev-a")),
                Some(String::from(SERVER_SOURCE)),
                Some(String::from(DIRECTOR_IP)),
            ]
        );
    }

    #[test]
    fn a_row_carries_the_person_and_the_role_or_nothing_for_an_unknown_actor() {
        let conn = conn_with_activity();
        let people: Vec<(String, Option<String>, Option<String>)> =
            find_page(&conn, AuditFilter::default())
                .rows
                .into_iter()
                .filter(|row| {
                    [actions::TABLE_START, actions::BILL_PAY, actions::LOGIN_FAIL]
                        .contains(&row.action.as_str())
                })
                .map(|row| (row.action, row.staff_name, row.role_name))
                .collect();
        assert_eq!(
            people,
            vec![
                (
                    String::from(actions::BILL_PAY),
                    Some(String::from("Chủ quán")),
                    Some(String::from("Giám đốc"))
                ),
                (String::from(actions::LOGIN_FAIL), None, None),
                (
                    String::from(actions::TABLE_START),
                    Some(String::from("Thu ngân 1")),
                    Some(String::from("Thu ngân"))
                ),
            ]
        );
    }

    #[test]
    fn a_rejected_op_is_not_in_the_log() {
        assert!(
            !find_actions(&conn_with_activity(), AuditFilter::default())
                .contains(&String::from(actions::TABLE_STOP))
        );
    }

    #[test]
    fn the_action_filter_picks_an_op_kind_or_an_admin_code() {
        let conn = conn_with_activity();
        let by_action = |code: &str| {
            find_actions(
                &conn,
                AuditFilter {
                    action: Some(code.to_owned()),
                    ..AuditFilter::default()
                },
            )
        };
        assert_eq!(
            [
                by_action(actions::BILL_DELETE),
                by_action(actions::LOGIN),
                by_action(actions::TABLE_STOP),
                by_action("  "),
            ]
            .map(|found| found.len()),
            [1, 1, 0, 8]
        );
    }

    #[test]
    fn the_staff_filter_keeps_the_rows_of_one_person() {
        let conn = conn_with_activity();
        let by_staff = |staff: &str| {
            find_actions(
                &conn,
                AuditFilter {
                    staff: Some(Id::from(staff)),
                    ..AuditFilter::default()
                },
            )
        };
        assert_eq!(
            [by_staff(ids::CASHIER), by_staff(ids::DIRECTOR)],
            [
                [actions::ITEM_ADD, actions::TABLE_START]
                    .map(str::to_owned)
                    .to_vec(),
                [
                    actions::SHIFT_CLOSE,
                    actions::BILL_DELETE,
                    actions::BILL_PAY,
                    actions::DATA_EDIT,
                    actions::LOGIN,
                ]
                .map(str::to_owned)
                .to_vec(),
            ]
        );
    }

    #[test]
    fn the_keyword_matches_description_person_and_source_ignoring_case_and_accents() {
        let conn = conn_with_activity();
        let by_keyword = |keyword: &str| {
            find_actions(
                &conn,
                AuditFilter {
                    q: Some(keyword.to_owned()),
                    ..AuditFilter::default()
                },
            )
        };
        assert_eq!(
            [
                by_keyword("NƯỚC suối"),
                by_keyword("khach doi y"),
                by_keyword("thu ngan"),
                by_keyword("192.168.1.20"),
                by_keyword("   "),
                by_keyword("không có dòng nào"),
            ]
            .map(|found| found.len()),
            [1, 1, 2, 1, 8, 0]
        );
    }

    #[test]
    fn the_keyword_also_matches_the_vietnamese_label_of_the_action() {
        let conn = conn_with_activity();
        let by_keyword = |keyword: &str| {
            find_actions(
                &conn,
                AuditFilter {
                    q: Some(keyword.to_owned()),
                    ..AuditFilter::default()
                },
            )
        };
        assert_eq!(
            [
                by_keyword("THANH TOÁN"),
                by_keyword("huy hoa don"),
                by_keyword("đăng nhập"),
                by_keyword("mo ban"),
            ],
            [
                vec![String::from(actions::BILL_PAY)],
                vec![String::from(actions::BILL_DELETE)],
                vec![
                    String::from(actions::LOGIN_FAIL),
                    String::from(actions::LOGIN)
                ],
                vec![String::from(actions::TABLE_START)],
            ]
        );
    }

    #[test]
    fn an_action_without_a_label_is_matched_by_its_code() {
        let conn = migrated_connection();
        insert_audit_row(
            &conn,
            at(0),
            None,
            "SOMETHING_NEW",
            "Việc lạ",
            SERVER_SOURCE,
        );
        assert_eq!(
            find_actions(
                &conn,
                AuditFilter {
                    q: Some(String::from("something_new")),
                    ..AuditFilter::default()
                },
            ),
            vec![String::from("SOMETHING_NEW")]
        );
    }

    #[test]
    fn the_period_filter_keeps_from_inclusive_and_to_exclusive() {
        assert_eq!(
            find_actions(
                &conn_with_activity(),
                AuditFilter {
                    from: Some(at(5)),
                    to: Some(at(60)),
                    ..AuditFilter::default()
                }
            ),
            [actions::DATA_EDIT, actions::ITEM_ADD]
                .map(str::to_owned)
                .to_vec()
        );
    }

    #[test]
    fn filters_combine_and_the_total_counts_the_filtered_rows() {
        let found = find_page(
            &conn_with_activity(),
            AuditFilter {
                staff: Some(Id::from(ids::DIRECTOR)),
                q: Some(String::from("ca")),
                from: Some(at(0)),
                ..AuditFilter::default()
            },
        );
        assert_eq!(
            (
                found.total,
                found
                    .rows
                    .into_iter()
                    .map(|row| row.action)
                    .collect::<Vec<_>>()
            ),
            (
                2,
                [actions::SHIFT_CLOSE, actions::DATA_EDIT]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
    }

    #[test]
    fn rows_are_paged_by_fifty_and_a_page_past_the_end_is_empty() {
        assert_eq!(
            pages_of_a_hundred_and_twenty_rows(),
            [(1, 120, 50), (2, 120, 50), (3, 120, 20), (4, 120, 0)]
        );
    }
}
