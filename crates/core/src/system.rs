use serde::{Deserialize, Serialize};

use crate::ids::UtcMs;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupEntry {
    pub name: String,
    pub size: u64,
    pub at: UtcMs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirewallState {
    Open,
    Blocked,
    Missing,
}

impl FirewallState {
    pub fn lets_phones_in(self) -> bool {
        self == FirewallState::Open
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemInfo {
    pub version: String,
    pub data_dir: String,
    pub can_move_data: bool,
    pub ips: Vec<String>,
    pub autostart: Option<bool>,
    pub firewall: Option<FirewallState>,
    pub can_update: bool,
    pub is_update_rolled_back: bool,
    pub can_transfer_data: bool,
    pub backups: Vec<BackupEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatestVersion {
    pub version: String,
    pub is_newer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataDir {
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Autostart {
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoftwareUpdate {
    AlreadyLatest,
    Restarting,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_json_with_unsupported_autostart() -> serde_json::Value {
        serde_json::to_value(SystemInfo {
            version: String::from("0.1.0"),
            data_dir: String::from("/data"),
            can_move_data: false,
            ips: vec![String::from("192.168.1.15")],
            autostart: None,
            firewall: None,
            can_update: false,
            is_update_rolled_back: false,
            can_transfer_data: false,
            backups: vec![BackupEntry {
                name: String::from("bia-20261219.db"),
                size: 4096,
                at: UtcMs(1_000),
            }],
        })
        .unwrap()
    }

    #[test]
    fn system_info_carries_a_null_autostart_when_the_os_has_none_and_backup_times_as_numbers() {
        assert_eq!(
            info_json_with_unsupported_autostart(),
            serde_json::json!({
                "version": "0.1.0",
                "data_dir": "/data",
                "can_move_data": false,
                "ips": ["192.168.1.15"],
                "autostart": null,
                "firewall": null,
                "can_update": false,
                "is_update_rolled_back": false,
                "can_transfer_data": false,
                "backups": [{ "name": "bia-20261219.db", "size": 4096, "at": 1000 }],
            })
        );
    }

    #[test]
    fn the_firewall_state_travels_as_a_snake_case_word_and_only_open_lets_phones_in() {
        assert_eq!(
            (
                serde_json::to_string(&[
                    FirewallState::Open,
                    FirewallState::Blocked,
                    FirewallState::Missing
                ])
                .unwrap(),
                [
                    FirewallState::Open,
                    FirewallState::Blocked,
                    FirewallState::Missing
                ]
                .map(FirewallState::lets_phones_in),
            ),
            (
                String::from(r#"["open","blocked","missing"]"#),
                [true, false, false]
            )
        );
    }

    #[test]
    fn the_software_update_answer_travels_as_a_snake_case_word() {
        assert_eq!(
            serde_json::to_string(&[SoftwareUpdate::AlreadyLatest, SoftwareUpdate::Restarting])
                .unwrap(),
            r#"["already_latest","restarting"]"#
        );
    }

    #[test]
    fn the_autostart_request_is_a_single_enabled_flag() {
        assert_eq!(
            serde_json::from_str::<Autostart>(r#"{"enabled":true}"#).unwrap(),
            Autostart { enabled: true }
        );
    }
}
