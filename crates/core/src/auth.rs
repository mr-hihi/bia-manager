use serde::{Deserialize, Serialize};

use crate::ids::Id;
use crate::perm::PermSet;

pub const MIN_PASSWORD_CHARS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub id: Id,
    pub name: String,
    pub role: String,
    pub perms: PermSet,
    #[serde(default)]
    pub is_clocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthState {
    pub needs_setup: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SetupRequest {
    pub name: String,
    pub account: String,
    pub password: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub account: String,
    pub password: String,
    pub device_id: Id,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginReply {
    pub token: String,
    pub me: Me,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn login_request_from(json: Value) -> LoginRequest {
        serde_json::from_value(json).unwrap()
    }

    fn login_reply_json() -> Value {
        serde_json::to_value(LoginReply {
            token: String::from("abc"),
            me: Me {
                id: Id::from("staff-1"),
                name: String::from("Chủ quán"),
                role: String::from("Giám đốc"),
                perms: PermSet::default(),
                is_clocked: true,
            },
        })
        .unwrap()
    }

    #[test]
    fn a_login_request_reads_the_account_password_and_device() {
        let request = login_request_from(
            json!({ "account": "chuquan", "password": "123456", "device_id": "dev-a" }),
        );
        assert_eq!(
            (request.account, request.password, request.device_id),
            (
                String::from("chuquan"),
                String::from("123456"),
                Id::from("dev-a")
            )
        );
    }

    #[test]
    fn a_login_reply_carries_the_token_and_who_signed_in() {
        assert_eq!(
            login_reply_json(),
            json!({
                "token": "abc",
                "me": { "id": "staff-1", "name": "Chủ quán", "role": "Giám đốc", "perms": [], "is_clocked": true }
            })
        );
    }
}
