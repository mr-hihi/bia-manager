use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;
use crate::ids::{Id, UtcMs};
use crate::ops::OpEnvelope;
use crate::state::SalesState;

pub const MAX_PUSH_BATCH: usize = 100;
pub const MAX_PULL_LIMIT: usize = 500;
pub const LOOPBACK_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

pub mod paths {
    pub const HEALTH: &str = "/api/health";
    pub const CATALOG: &str = "/api/catalog";
    pub const EVENTS: &str = "/api/events";
    pub const PUSH: &str = "/api/sync/push";
    pub const PULL: &str = "/api/sync/pull";
    pub const SNAPSHOT: &str = "/api/sync/snapshot";
    pub const AUTH_STATE: &str = "/api/auth/state";
    pub const AUTH_SETUP: &str = "/api/auth/setup";
    pub const AUTH_LOGIN: &str = "/api/auth/login";
    pub const AUTH_LOGOUT: &str = "/api/auth/logout";
    pub const ME: &str = "/api/me";
    pub const SETUP_PAGE: &str = "/setup";
    pub const CA_CERT: &str = "/ca.crt";
    pub const CONNECT_INFO: &str = "/api/connect-info";
    pub const SYNC_ISSUES: &str = "/api/sync/issues";
    pub const PRINT_JOBS: &str = "/api/print-jobs";
    pub const PRINT_JOB_CLAIM: &str = "/api/print-jobs/{id}/claim";
    pub const PRINT_JOB_DONE: &str = "/api/print-jobs/{id}/done";
    pub const PRINT_JOB_FAILED: &str = "/api/print-jobs/{id}/failed";
    pub const PRINT_BILL: &str = "/print/bill/{id}";
    pub const PRINT_SESSION: &str = "/print/session/{id}";
    pub const BANK_SETTINGS: &str = "/api/settings/bank";
    pub const BANK_ACCOUNTS: &str = "/api/settings/bank/accounts";
    pub const BANK_ACCOUNT: &str = "/api/settings/bank/accounts/{id}";
    pub const SYSTEM_INFO: &str = "/api/system/info";
    pub const SYSTEM_AUTOSTART: &str = "/api/system/autostart";
    pub const SYSTEM_FIREWALL: &str = "/api/system/firewall";
    pub const SYSTEM_UPDATE: &str = "/api/system/update";
    pub const SYSTEM_LATEST_VERSION: &str = "/api/system/latest-version";
    pub const SYSTEM_DATA_DIR: &str = "/api/system/data-dir";
    pub const DATA_EXPORT: &str = "/api/data/export";
    pub const DATA_IMPORT: &str = "/api/data/import";
    pub const ADMIN_STAFF: &str = "/api/admin/staff";
    pub const ADMIN_STAFF_ONE: &str = "/api/admin/staff/{id}";
    pub const ADMIN_STAFF_PASSWORD: &str = "/api/admin/staff/{id}/password";
    pub const ADMIN_ROLES: &str = "/api/admin/roles";
    pub const ADMIN_ROLE: &str = "/api/admin/roles/{id}";
    pub const ADMIN_PERMISSIONS: &str = "/api/admin/permissions";
    pub const ADMIN_CLUB: &str = "/api/admin/club";
    pub const ADMIN_CUSTOMERS: &str = "/api/admin/customers";
    pub const ADMIN_CUSTOMER: &str = "/api/admin/customers/{id}";
    pub const ADMIN_TABLE_TYPES: &str = "/api/admin/table-types";
    pub const ADMIN_TABLE_TYPE: &str = "/api/admin/table-types/{id}";
    pub const ADMIN_TABLES: &str = "/api/admin/tables";
    pub const ADMIN_TABLE: &str = "/api/admin/tables/{id}";
    pub const ADMIN_PRICE_BANDS: &str = "/api/admin/price-bands";
    pub const ADMIN_PRICE_BAND: &str = "/api/admin/price-bands/{id}";
    pub const ADMIN_CATEGORIES: &str = "/api/admin/categories";
    pub const ADMIN_CATEGORY: &str = "/api/admin/categories/{id}";
    pub const ADMIN_UNITS: &str = "/api/admin/units";
    pub const ADMIN_UNIT: &str = "/api/admin/units/{id}";
    pub const ADMIN_PRODUCTS: &str = "/api/admin/products";
    pub const ADMIN_PRODUCT: &str = "/api/admin/products/{id}";
    pub const ADMIN_PRODUCT_PHOTO: &str = "/api/admin/products/{id}/photo";
    pub const PRODUCT_PHOTO: &str = "/api/products/{id}/photo";
    pub const ADMIN_PROMOTIONS: &str = "/api/admin/promotions";
    pub const ADMIN_PROMOTION: &str = "/api/admin/promotions/{id}";
    pub const ADMIN_MAINTENANCE: &str = "/api/admin/maintenance";
    pub const ADMIN_MAINTENANCE_THRESHOLD: &str = "/api/admin/maintenance/threshold";
    pub const ADMIN_MAINTENANCE_CHANGED: &str = "/api/admin/maintenance/{id}/changed";
    pub const BILLS: &str = "/api/bills";
    pub const BILL: &str = "/api/bills/{id}";
    pub const BILL_CANCEL: &str = "/api/bills/{id}/cancel";
    pub const BILL_REOPEN: &str = "/api/bills/{id}/reopen";
    pub const SHIFTS: &str = "/api/shifts";
    pub const SHIFT_PREVIEW: &str = "/api/shifts/preview";
    pub const SHIFT_RECEIVERS: &str = "/api/shifts/receivers";
    pub const SHIFT_HANDOVER: &str = "/api/shifts/handover";
    pub const SHIFT_END_DAY: &str = "/api/shifts/end-day";
    pub const ATTENDANCE: &str = "/api/attendance";
    pub const ATTENDANCE_ONE: &str = "/api/attendance/{id}";
    pub const ATTENDANCE_MINE: &str = "/api/attendance/mine";
    pub const ATTENDANCE_NOW: &str = "/api/attendance/now";
    pub const ATTENDANCE_CLOCK_IN: &str = "/api/attendance/clock-in";
    pub const ATTENDANCE_CLOCK_OUT: &str = "/api/attendance/clock-out";
    pub const ATTENDANCE_EXPORT: &str = "/api/attendance/export";
    pub const WAITERS: &str = "/api/waiters";
    pub const WAITER_CLOCK_IN: &str = "/api/waiters/{id}/clock-in";
    pub const WAITER_CLOCK_OUT: &str = "/api/waiters/{id}/clock-out";
    pub const PAYROLL: &str = "/api/payroll";
    pub const PAYROLL_RATES: &str = "/api/payroll/rates";
    pub const PAYROLL_ADJUSTMENTS: &str = "/api/payroll/adjustments";
    pub const PAYROLL_CLOSE: &str = "/api/payroll/close";
    pub const PAYROLL_REOPEN: &str = "/api/payroll/reopen";
    pub const PAYROLL_EXPORT: &str = "/api/payroll/export";
    pub const AUDIT: &str = "/api/audit";
    pub const REPORT_DASHBOARD: &str = "/api/reports/dashboard";
    pub const REPORT_REVENUE: &str = "/api/reports/revenue";
    pub const REPORT_REVENUE_EXPORT: &str = "/api/reports/revenue/export";
    pub const REPORT_KPI: &str = "/api/reports/kpi";
    pub const REPORT_RETURNS: &str = "/api/reports/returns";
    pub const TAX_PROFILE: &str = "/api/tax/profile";
    pub const TAX_SUMMARY: &str = "/api/tax/summary";
    pub const TAX_EXPORT: &str = "/api/tax/export.xlsx";
    pub const BOOKINGS: &str = "/api/bookings";
    pub const BOOKING_SETTINGS: &str = "/api/bookings/settings";
    pub const INVENTORY_WAREHOUSES: &str = "/api/inventory/warehouses";
    pub const INVENTORY_SUPPLIERS: &str = "/api/inventory/suppliers";
    pub const INVENTORY_SUPPLIER: &str = "/api/inventory/suppliers/{id}";
    pub const INVENTORY_PURCHASES: &str = "/api/inventory/purchases";
    pub const INVENTORY_PURCHASE: &str = "/api/inventory/purchases/{id}";
    pub const INVENTORY_STOCK_OUTS: &str = "/api/inventory/stock-outs";
    pub const INVENTORY_STOCK_OUT: &str = "/api/inventory/stock-outs/{id}";
    pub const INVENTORY_STOCK: &str = "/api/inventory/stock";
    pub const INVENTORY_STOCKTAKES: &str = "/api/inventory/stocktakes";
    pub const INVENTORY_STOCKTAKE: &str = "/api/inventory/stocktakes/{id}";
    pub const INVENTORY_STOCKTAKE_APPLY: &str = "/api/inventory/stocktakes/{id}/apply";
    pub const INVENTORY_STOCKTAKE_CANCEL: &str = "/api/inventory/stocktakes/{id}/cancel";
}

const PATH_ID_SLOT: &str = "{id}";
const UNRESERVED_PATH_MARKS: &[u8] = b"-._~";

pub fn fill_path_id(path: &str, id: &Id) -> String {
    path.replace(PATH_ID_SLOT, &encode_url_component(id.as_str()))
}

pub fn encode_url_component(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || UNRESERVED_PATH_MARKS.contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub mod event_kinds {
    pub const OPS: &str = "ops";
    pub const PRINT_JOB: &str = "print_job";
    pub const CATALOG: &str = "catalog";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEvent {
    pub seq: i64,
    pub catalog_version: i64,
    pub kind: String,
}

pub mod reasons {
    pub const UNKNOWN_STAFF: &str = "unknown or inactive staff";
    pub const MISSING_PERMISSION: &str = "missing permission";
    pub const UNREADABLE_OP: &str = "unreadable op";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthReply {
    pub ok: bool,
    pub server_now: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectInfo {
    pub app_url: String,
    pub setup_url: Option<String>,
    pub app_qr_svg: String,
    pub setup_qr_svg: Option<String>,
    pub ips: Vec<String>,
    pub ip_changed: bool,
    pub ca_fingerprint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRequest {
    pub device_id: Id,
    pub client_now: UtcMs,
    pub ops: Vec<OpEnvelope>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpStatus {
    Applied,
    Flagged,
    Duplicate,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpResult {
    pub op_id: Id,
    pub status: OpStatus,
    pub seq: Option<i64>,
    pub reason: Option<String>,
    pub bill_no: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushResponse {
    pub results: Vec<OpResult>,
    pub server_now: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedOp {
    pub seq: i64,
    pub env: OpEnvelope,
    pub status: OpStatus,
    pub bill_no: Option<i64>,
}

impl From<&LoggedOp> for OpResult {
    fn from(logged: &LoggedOp) -> OpResult {
        OpResult {
            op_id: logged.env.op_id.clone(),
            status: logged.status,
            seq: Some(logged.seq),
            reason: None,
            bill_no: logged.bill_no,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullResponse {
    pub ops: Vec<LoggedOp>,
    pub last_seq: i64,
    pub catalog_version: i64,
    pub reset: bool,
    #[serde(default)]
    pub data_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub seq: i64,
    pub catalog: Catalog,
    pub state: SalesState,
    pub server_now: UtcMs,
    /// Changes when a data file is imported: the sequence numbers then belong to another log.
    #[serde(default)]
    pub data_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotBehindPull;

impl Snapshot {
    pub fn filter_unseen_ops(
        &self,
        pull_after: i64,
        pulled: &[LoggedOp],
    ) -> Result<Vec<LoggedOp>, SnapshotBehindPull> {
        if self.seq < pull_after {
            return Err(SnapshotBehindPull);
        }
        Ok(pulled
            .iter()
            .filter(|logged| logged.seq > self.seq)
            .cloned()
            .collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncIssue {
    pub seq: i64,
    pub env: OpEnvelope,
    pub status: OpStatus,
    pub reason: Option<String>,
    pub actor_name: Option<String>,
    pub device_label: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{self, ids, local_time, sample_catalog};

    fn logged_table_opening() -> LoggedOp {
        let op = testkit::open_table(&sample_catalog(), "s-1", ids::TABLE_1, local_time(14, 0));
        LoggedOp {
            seq: 12,
            env: testkit::env("dev-a", 3, ids::CASHIER, op),
            status: OpStatus::Flagged,
            bill_no: Some(7),
        }
    }

    fn json_text<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap()
    }

    fn snapshot_at(seq: i64) -> Snapshot {
        Snapshot {
            seq,
            catalog: Catalog::default(),
            state: SalesState::default(),
            server_now: UtcMs(0),
            data_id: String::new(),
        }
    }

    fn ops_pulled_after_4() -> Vec<LoggedOp> {
        [5, 6, 7]
            .map(|seq| LoggedOp {
                seq,
                ..logged_table_opening()
            })
            .to_vec()
    }

    fn unseen_seqs(snapshot_seq: i64) -> Result<Vec<i64>, SnapshotBehindPull> {
        snapshot_at(snapshot_seq)
            .filter_unseen_ops(4, &ops_pulled_after_4())
            .map(|ops| ops.iter().map(|logged| logged.seq).collect())
    }

    #[test]
    fn a_logged_op_answers_as_the_result_of_its_op() {
        assert_eq!(
            OpResult::from(&logged_table_opening()),
            OpResult {
                op_id: Id::from("dev-a-3"),
                status: OpStatus::Flagged,
                seq: Some(12),
                reason: None,
                bill_no: Some(7),
            }
        );
    }

    #[test]
    fn a_snapshot_takes_the_pulled_ops_after_its_own_seq() {
        assert_eq!(unseen_seqs(4), Ok(vec![5, 6, 7]));
        assert_eq!(unseen_seqs(6), Ok(vec![7]));
    }

    #[test]
    fn a_snapshot_older_than_the_pull_start_takes_nothing() {
        assert_eq!(unseen_seqs(2), Err(SnapshotBehindPull));
    }

    #[test]
    fn op_status_serializes_in_snake_case() {
        assert_eq!(
            [
                OpStatus::Applied,
                OpStatus::Flagged,
                OpStatus::Duplicate,
                OpStatus::Rejected
            ]
            .map(|status| json_text(&status)),
            [
                "\"applied\"",
                "\"flagged\"",
                "\"duplicate\"",
                "\"rejected\""
            ]
        );
    }

    #[test]
    fn fill_path_id_puts_the_id_in_its_slot() {
        assert_eq!(
            fill_path_id(paths::PRINT_JOB_DONE, &Id::from("0193b2c4-7a1e")),
            "/api/print-jobs/0193b2c4-7a1e/done"
        );
    }

    #[test]
    fn fill_path_id_encodes_characters_outside_a_path_segment() {
        assert_eq!(
            fill_path_id(paths::PRINT_BILL, &Id::from("a/b c?đ")),
            "/print/bill/a%2Fb%20c%3F%C4%91"
        );
    }

    #[test]
    fn a_server_event_serializes_with_its_kind() {
        assert_eq!(
            json_text(&ServerEvent {
                seq: 7,
                catalog_version: 1,
                kind: String::from(event_kinds::PRINT_JOB),
            }),
            "{\"seq\":7,\"catalog_version\":1,\"kind\":\"print_job\"}"
        );
    }
}
