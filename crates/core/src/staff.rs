use serde::{Deserialize, Serialize};

use crate::ids::Id;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffMember {
    pub id: Id,
    pub account: String,
    pub name: String,
    pub role_id: Id,
    pub extra: Vec<String>,
    pub denied: Vec<String>,
    pub active: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct NewStaffRequest {
    pub account: String,
    pub name: String,
    pub password: String,
    pub role_id: Id,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StaffChanges {
    pub name: Option<String>,
    pub role_id: Option<Id>,
    pub extra: Option<Vec<String>>,
    pub denied: Option<Vec<String>>,
    pub active: Option<bool>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PasswordChange {
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleCodes {
    pub codes: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn staff_changes_name_only_the_fields_that_are_sent() {
        let changes: StaffChanges =
            serde_json::from_value(json!({ "role_id": "role-1", "active": false })).unwrap();
        assert_eq!(
            changes,
            StaffChanges {
                role_id: Some(Id::from("role-1")),
                active: Some(false),
                ..StaffChanges::default()
            }
        );
    }

    #[test]
    fn an_empty_staff_changes_body_changes_nothing() {
        assert_eq!(
            serde_json::from_value::<StaffChanges>(json!({})).unwrap(),
            StaffChanges::default()
        );
    }

    #[test]
    fn a_staff_member_never_carries_a_password() {
        let member = StaffMember {
            id: Id::from("s-1"),
            account: String::from("thungan"),
            name: String::from("Thu ngân"),
            role_id: Id::from("role-1"),
            extra: vec![String::from("BANHANG.GIAMGIA")],
            denied: Vec::new(),
            active: true,
        };
        assert_eq!(
            serde_json::to_value(member).unwrap(),
            json!({
                "id": "s-1",
                "account": "thungan",
                "name": "Thu ngân",
                "role_id": "role-1",
                "extra": ["BANHANG.GIAMGIA"],
                "denied": [],
                "active": true,
            })
        );
    }
}
