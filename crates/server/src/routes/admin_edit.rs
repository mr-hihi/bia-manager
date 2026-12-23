use std::net::SocketAddr;

use bia_core::ids::Id;
use bia_core::money::{Vnd, format_vnd};
use rusqlite::{Connection, Transaction};

use super::authority::Attempt;
use crate::auth::CurrentStaff;
use crate::catalog_change::CatalogOutcome;
use crate::error::{ApiError, ApiResult};
use crate::store::audit::{self, AuditEntry, actions};

#[derive(Debug, Clone)]
pub struct AdminCaller {
    actor_id: Id,
    source: String,
}

pub struct Change {
    pub action: &'static str,
    pub table_name: &'static str,
    pub record_id: String,
    pub description: String,
}

pub struct Edit<'a, T> {
    pub table_name: &'static str,
    pub record_id: &'a Id,
    pub current: &'a T,
    pub updated: T,
    pub write: fn(&Connection, &T) -> ApiResult<()>,
    pub describe: fn(&T, &T) -> String,
}

impl AdminCaller {
    pub fn new(actor: &CurrentStaff, client: SocketAddr) -> AdminCaller {
        AdminCaller {
            actor_id: actor.id.clone(),
            source: client.ip().to_string(),
        }
    }

    pub fn actor_id(&self) -> &Id {
        &self.actor_id
    }

    pub fn attempt(
        &self,
        table_name: &'static str,
        record_id: &Id,
        description: String,
    ) -> Attempt {
        Attempt {
            actor_id: self.actor_id.clone(),
            table_name,
            record_id: record_id.to_string(),
            description,
            source: self.source.clone(),
        }
    }

    pub fn record(&self, tx: &Transaction, change: Change) -> ApiResult<()> {
        audit::record(
            tx,
            &AuditEntry {
                actor_id: Some(self.actor_id.clone()),
                action: change.action,
                table_name: change.table_name,
                record_id: change.record_id,
                description: change.description,
                source: self.source.clone(),
            },
        )
    }

    pub fn commit_edit<T: PartialEq>(
        &self,
        tx: &Transaction,
        edit: Edit<T>,
    ) -> ApiResult<CatalogOutcome<T>> {
        if edit.current == &edit.updated {
            return Ok(CatalogOutcome::Unchanged(edit.updated));
        }
        (edit.write)(tx, &edit.updated)?;
        self.record(
            tx,
            Change {
                action: actions::DATA_EDIT,
                table_name: edit.table_name,
                record_id: edit.record_id.to_string(),
                description: (edit.describe)(edit.current, &edit.updated),
            },
        )?;
        Ok(CatalogOutcome::Changed(edit.updated))
    }
}

pub fn find_or_not_found<T>(record: Option<T>, label: &str) -> ApiResult<T> {
    record.ok_or_else(|| ApiError::not_found(format!("Không tìm thấy {label}")))
}

pub fn describe_amount(amount: Vnd) -> String {
    format!("{} đ", format_vnd(amount))
}

pub fn describe_edit(label: &str, name: &str, changes: Vec<(bool, String)>) -> String {
    let parts: Vec<String> = changes
        .into_iter()
        .filter_map(|(is_changed, part)| is_changed.then_some(part))
        .collect();
    format!("Sửa {label} {name}: {}", parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_edit_lists_only_the_changed_parts_after_the_label_and_name() {
        assert_eq!(
            describe_edit(
                "bàn",
                "Bàn 1",
                vec![
                    (true, String::from("đổi màu")),
                    (false, String::from("đổi tên")),
                    (true, String::from("tắt")),
                ]
            ),
            "Sửa bàn Bàn 1: đổi màu; tắt"
        );
    }

    #[test]
    fn describe_amount_groups_thousands_and_adds_the_currency() {
        assert_eq!(
            [917, 1_000, 1_250_000].map(describe_amount),
            ["917 đ", "1.000 đ", "1.250.000 đ"]
        );
    }

    #[test]
    fn find_or_not_found_names_what_is_missing() {
        assert_eq!(find_or_not_found(Some(3), "bàn"), Ok(3));
        assert_eq!(
            find_or_not_found::<i32>(None, "bàn").map_err(|error| (error.status, error.message)),
            Err((
                axum::http::StatusCode::NOT_FOUND,
                String::from("Không tìm thấy bàn")
            ))
        );
    }
}
