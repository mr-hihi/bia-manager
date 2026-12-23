use std::fmt;

use serde::Serialize;
use serde::de::DeserializeOwned;
use web_sys::Storage;

pub mod keys {
    pub const DEVICE: &str = "bm.device";
    pub const AUTH: &str = "bm.auth";
    pub const SNAPSHOT: &str = "bm.snapshot";
    pub const OUTBOX: &str = "bm.outbox";
    pub const PRINT_STATION: &str = "bm.print_station";
}

pub const QUOTA_BYTES: usize = 5 * 1024 * 1024;
const UTF16_UNIT_BYTES: usize = 2;
const SET_ASIDE_INFIX: &str = ".unreadable.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageFull;

impl fmt::Display for StorageFull {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Bộ nhớ trình duyệt đã đầy, chưa lưu được dữ liệu")
    }
}

impl std::error::Error for StorageFull {}

fn open_local_storage() -> Option<Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub fn load<T: DeserializeOwned>(key: &str) -> Option<T> {
    let json = open_local_storage()?.get_item(key).ok().flatten()?;
    match serde_json::from_str(&json) {
        Ok(value) => Some(value),
        Err(error) => {
            leptos::logging::warn!("Ignoring unreadable localStorage key {key}: {error}");
            None
        }
    }
}

pub fn load_or_set_aside<T: DeserializeOwned>(key: &str) -> Option<T> {
    let storage = open_local_storage()?;
    let json = storage.get_item(key).ok().flatten()?;
    let error = match serde_json::from_str(&json) {
        Ok(value) => return Some(value),
        Err(error) => error,
    };
    let aside_key = format!("{key}{SET_ASIDE_INFIX}{}", js_sys::Date::now() as i64);
    leptos::logging::warn!("Moving unreadable localStorage key {key} to {aside_key}: {error}");
    if storage.set_item(&aside_key, &json).is_ok() {
        let _ = storage.remove_item(key);
    }
    None
}

pub fn count_set_aside(key: &str) -> usize {
    let Some(storage) = open_local_storage() else {
        return 0;
    };
    let prefix = format!("{key}{SET_ASIDE_INFIX}");
    (0..storage.length().unwrap_or(0))
        .filter_map(|index| storage.key(index).ok().flatten())
        .filter(|stored_key| stored_key.starts_with(&prefix))
        .count()
}

pub fn save<T: Serialize>(key: &str, value: &T) -> Result<(), StorageFull> {
    let json = serde_json::to_string(value).map_err(|error| {
        leptos::logging::error!("Cannot serialize localStorage key {key}: {error}");
        StorageFull
    })?;
    open_local_storage()
        .ok_or(StorageFull)?
        .set_item(key, &json)
        .map_err(|_| StorageFull)
}

pub fn remove(key: &str) {
    if let Some(storage) = open_local_storage() {
        let _ = storage.remove_item(key);
    }
}

// `navigator.storage` is undefined outside a secure context (a phone on http://<LAN IP>).
pub fn ask_to_persist() {
    let Some(window) = web_sys::window() else {
        return;
    };
    if !window.is_secure_context() {
        return;
    }
    if window.navigator().storage().persist().is_err() {
        leptos::logging::warn!("Cannot ask the browser to keep this site's data");
    }
}

pub fn usage_bytes() -> usize {
    let Some(storage) = open_local_storage() else {
        return 0;
    };
    let key_count = storage.length().unwrap_or(0);
    (0..key_count)
        .filter_map(|index| storage.key(index).ok().flatten())
        .map(|key| {
            let value = storage.get_item(&key).ok().flatten().unwrap_or_default();
            count_utf16_bytes(&key) + count_utf16_bytes(&value)
        })
        .sum()
}

// Browsers measure the localStorage quota in UTF-16 code units, not UTF-8 bytes.
fn count_utf16_bytes(text: &str) -> usize {
    text.encode_utf16().count() * UTF16_UNIT_BYTES
}
