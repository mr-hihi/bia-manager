use bia_core::sync::{ServerEvent, event_kinds};
use rusqlite::Transaction;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use crate::store::{catalog, ops};

pub enum CatalogOutcome<T> {
    Changed(T),
    Unchanged(T),
    Refused(ApiError),
}

pub async fn commit_catalog_change<T: Send + 'static>(
    state: &AppState,
    change: impl FnOnce(&Transaction) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    commit_catalog_outcome(state, move |tx| change(tx).map(CatalogOutcome::Changed)).await
}

pub async fn commit_catalog_outcome<T: Send + 'static>(
    state: &AppState,
    decide: impl FnOnce(&Transaction) -> ApiResult<CatalogOutcome<T>> + Send + 'static,
) -> ApiResult<T> {
    let (result, reloaded) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let (result, is_changed) = match decide(&tx)? {
                CatalogOutcome::Changed(output) => {
                    catalog::bump_version(&tx)?;
                    (Ok(output), true)
                }
                CatalogOutcome::Unchanged(output) => (Ok(output), false),
                CatalogOutcome::Refused(error) => (Err(error), false),
            };
            tx.commit()?;
            let reloaded = if is_changed {
                Some((catalog::load(conn)?, ops::last_seq(conn)?))
            } else {
                None
            };
            Ok((result, reloaded))
        })
        .await?;
    if let Some((reloaded, seq)) = reloaded {
        let catalog_version = reloaded.version;
        *state.catalog.write().await = reloaded;
        state.events.publish(ServerEvent {
            seq,
            catalog_version,
            kind: String::from(event_kinds::CATALOG),
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::{Catalog, ClubSettings};

    use super::*;
    use crate::app::test_support::open_test_state;
    use crate::store::audit::{self, AuditEntry};

    struct AfterFailedChange {
        shown: Catalog,
        stored_version: i64,
        stored_club: ClubSettings,
        message: String,
    }

    fn club_named(name: &str) -> ClubSettings {
        ClubSettings {
            name: String::from(name),
            ..ClubSettings::default()
        }
    }

    async fn catalog_and_event_after_a_change() -> (Catalog, ServerEvent, i64) {
        let (_dir, state) = open_test_state().await;
        let mut events = state.events.subscribe();
        let saved = club_named("CLB Bi-a Mẫu");
        let output = commit_catalog_change(&state, move |tx| {
            catalog::save_club(tx, &saved)?;
            Ok(7)
        })
        .await
        .unwrap();
        let shown = state.catalog.read().await.clone();
        (shown, events.recv().await.unwrap(), output)
    }

    async fn state_after_a_failed_change() -> AfterFailedChange {
        let (_dir, state) = open_test_state().await;
        let refused = commit_catalog_change::<()>(&state, |tx| {
            catalog::save_club(tx, &club_named("Không lưu"))?;
            Err(ApiError::invalid_input("refused"))
        })
        .await
        .unwrap_err();
        let (stored_version, stored_club) = state
            .db
            .call(|conn| Ok((catalog::version(conn)?, catalog::find_club(conn)?)))
            .await
            .unwrap();
        AfterFailedChange {
            shown: state.catalog.read().await.clone(),
            stored_version,
            stored_club,
            message: refused.message,
        }
    }

    struct AfterOutcome {
        result: ApiResult<i32>,
        stored_version: i64,
        stored_club: ClubSettings,
        audit_rows: i64,
        was_told: bool,
    }

    async fn state_after_an_outcome(
        decide: impl FnOnce(&Transaction) -> ApiResult<CatalogOutcome<i32>> + Send + 'static,
    ) -> AfterOutcome {
        let (_dir, state) = open_test_state().await;
        let mut events = state.events.subscribe();
        let result = commit_catalog_outcome(&state, decide).await;
        let (stored_version, stored_club, audit_rows) = state
            .db
            .call(|conn| {
                Ok((
                    catalog::version(conn)?,
                    catalog::find_club(conn)?,
                    conn.query_row("SELECT COUNT(*) FROM audit_log", [], |row| row.get(0))?,
                ))
            })
            .await
            .unwrap();
        AfterOutcome {
            result,
            stored_version,
            stored_club,
            audit_rows,
            was_told: events.try_recv().is_ok(),
        }
    }

    fn write_club_and_one_audit_row(tx: &Transaction) -> ApiResult<()> {
        catalog::save_club(tx, &club_named("Đã ghi"))?;
        audit::record(
            tx,
            &AuditEntry {
                actor_id: None,
                action: audit::actions::PERMISSION_DENIED,
                table_name: "staff",
                record_id: String::from("staff-1"),
                description: String::from("Từ chối"),
                source: String::from("127.0.0.1"),
            },
        )
    }

    #[tokio::test]
    async fn an_unchanged_outcome_keeps_the_version_and_tells_nobody() {
        let after = state_after_an_outcome(|tx| {
            write_club_and_one_audit_row(tx)?;
            Ok(CatalogOutcome::Unchanged(5))
        })
        .await;
        assert_eq!(after.result, Ok(5));
        assert_eq!(after.stored_version, 0);
        assert!(!after.was_told);
    }

    #[tokio::test]
    async fn a_refused_outcome_keeps_what_the_decision_wrote_but_not_the_version() {
        let after = state_after_an_outcome(|tx| {
            write_club_and_one_audit_row(tx)?;
            Ok(CatalogOutcome::Refused(ApiError::forbidden_because("no")))
        })
        .await;
        assert_eq!(
            after.result.map_err(|error| error.message),
            Err(String::from("no"))
        );
        assert_eq!(after.stored_club, club_named("Đã ghi"));
        assert_eq!(
            (after.stored_version, after.audit_rows, after.was_told),
            (0, 1, false)
        );
    }

    #[tokio::test]
    async fn a_changed_outcome_through_the_outcome_function_bumps_and_tells() {
        let after = state_after_an_outcome(|_| Ok(CatalogOutcome::Changed(9))).await;
        assert_eq!(
            (after.result, after.stored_version, after.was_told),
            (Ok(9), 1, true)
        );
    }

    #[tokio::test]
    async fn a_committed_change_bumps_the_version_reloads_the_catalog_and_tells_every_device() {
        let (shown, event, output) = catalog_and_event_after_a_change().await;
        assert_eq!(output, 7);
        assert_eq!(
            (shown.version, shown.club.name.as_str()),
            (1, "CLB Bi-a Mẫu")
        );
        assert_eq!(
            event,
            ServerEvent {
                seq: 0,
                catalog_version: 1,
                kind: String::from(event_kinds::CATALOG),
            }
        );
    }

    #[tokio::test]
    async fn a_refused_change_writes_nothing_and_leaves_the_catalog_as_it_was() {
        let after = state_after_a_failed_change().await;
        assert_eq!(after.shown, Catalog::default());
        assert_eq!(after.stored_version, 0);
        assert_eq!(after.stored_club, ClubSettings::default());
        assert_eq!(after.message, "refused");
    }
}
