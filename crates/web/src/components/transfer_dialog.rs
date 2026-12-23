use bia_core::catalog::{Catalog, Table};
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, TransferTable};
use bia_core::state::{SalesState, Session};
use leptos::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::use_navigate;

use crate::app::routes;
use crate::sync::{use_submit_op, use_sync};
use crate::ui::{Sheet, ToastKind, use_toast};

const OTHER_TYPE_NAME: &str = "Khác";
const BUSY_NOTE: &str = "Đang có phiên";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferTarget {
    pub table_id: Id,
    pub name: String,
    pub is_busy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferGroup {
    pub type_name: String,
    pub targets: Vec<TransferTarget>,
}

pub fn list_transfer_groups(
    catalog: &Catalog,
    view: &SalesState,
    from_table: &Id,
) -> Vec<TransferGroup> {
    let candidates: Vec<&Table> = catalog
        .tables
        .iter()
        .filter(|table| table.active && &table.id != from_table)
        .collect();
    let to_target = |table: &&Table| TransferTarget {
        table_id: table.id.clone(),
        name: table.name.clone(),
        is_busy: !view.open_sessions_of(&table.id).is_empty(),
    };
    let mut groups: Vec<TransferGroup> = catalog
        .table_types
        .iter()
        .map(|table_type| TransferGroup {
            type_name: table_type.name.clone(),
            targets: candidates
                .iter()
                .filter(|table| table.type_id == table_type.id)
                .map(to_target)
                .collect(),
        })
        .collect();
    let untyped: Vec<TransferTarget> = candidates
        .iter()
        .filter(|table| {
            !catalog
                .table_types
                .iter()
                .any(|table_type| table_type.id == table.type_id)
        })
        .map(to_target)
        .collect();
    groups.push(TransferGroup {
        type_name: String::from(OTHER_TYPE_NAME),
        targets: untyped,
    });
    groups.retain(|group| !group.targets.is_empty());
    groups
}

pub fn build_transfer_op(
    session: &Session,
    catalog: &Catalog,
    to_table_id: &Id,
    at: UtcMs,
) -> Option<Op> {
    let (new_segment_id, rate) = if session.has_running_segment() {
        (Some(Id::new_v7()), Some(catalog.rate_card(to_table_id)?))
    } else {
        (None, None)
    };
    Some(Op::TransferTable(TransferTable {
        session_id: session.id.clone(),
        to_table_id: to_table_id.clone(),
        new_segment_id,
        rate,
        at,
    }))
}

#[component]
pub fn TransferDialog(open: RwSignal<bool>, session_id: Id) -> impl IntoView {
    let sync = use_sync();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let navigate = use_navigate();
    let session_id = StoredValue::new(session_id);
    let session = Memo::new(move |_| {
        session_id.with_value(|session_id| {
            sync.view
                .with(|view| view.sessions.get(session_id).cloned())
        })
    });
    let groups = Memo::new(move |_| {
        session.with(|session| match session {
            Some(session) => sync.catalog.with(|catalog| {
                sync.view
                    .with(|view| list_transfer_groups(catalog, view, &session.table_id))
            }),
            None => Vec::new(),
        })
    });
    let transfer = Callback::new(move |target: TransferTarget| {
        let Some(session) = session.get_untracked() else {
            return;
        };
        let op = sync.catalog.with_untracked(|catalog| {
            build_transfer_op(&session, catalog, &target.table_id, sync.now())
        });
        let Some(op) = op else {
            toast.show(
                String::from("Bàn mới chưa có bảng giá, chưa chuyển được"),
                ToastKind::Error,
            );
            return;
        };
        if !submit_op(op) {
            return;
        }
        open.set(false);
        toast.show(
            format!("Đã chuyển sang {}", target.name),
            ToastKind::Success,
        );
        navigate(
            &routes::build_table_detail_path(&target.table_id),
            NavigateOptions::default(),
        );
    });
    view! {
        <Sheet open title="Chuyển bàn">
            {move || {
                if groups.with(Vec::is_empty) {
                    return view! { <p class="empty-note">"Không còn bàn nào để chuyển"</p> }
                        .into_any();
                }
                groups
                    .get()
                    .into_iter()
                    .map(|group| view! { <TransferGroupList group transfer /> })
                    .collect_view()
                    .into_any()
            }}
        </Sheet>
    }
}

#[component]
fn TransferGroupList(group: TransferGroup, transfer: Callback<TransferTarget>) -> impl IntoView {
    let targets = group
        .targets
        .into_iter()
        .map(|target| {
            let class = if target.is_busy {
                "transfer-target is-busy"
            } else {
                "transfer-target"
            };
            let name = target.name.clone();
            let busy_note = target
                .is_busy
                .then(|| view! { <span class="transfer-target-note">{BUSY_NOTE}</span> });
            view! {
                <li>
                    <button type="button" class=class on:click=move |_| transfer.run(target.clone())>
                        <span class="transfer-target-name">{name}</span>
                        {busy_note}
                    </button>
                </li>
            }
        })
        .collect_view();
    view! {
        <section class="transfer-group">
            <h3 class="transfer-group-title">{group.type_name}</h3>
            <ul class="transfer-list">{targets}</ul>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::pricing::RateCard;
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;

    const SESSION: &str = "sess-a";

    fn group_summaries(
        catalog: &Catalog,
        view: &SalesState,
        from_table: &str,
    ) -> Vec<(String, Vec<(String, bool)>)> {
        list_transfer_groups(catalog, view, &Id::from(from_table))
            .into_iter()
            .map(|group| {
                (
                    group.type_name,
                    group
                        .targets
                        .into_iter()
                        .map(|target| (target.name, target.is_busy))
                        .collect(),
                )
            })
            .collect()
    }

    fn table_one_playing() -> SalesState {
        state_after(vec![testkit::open_table(
            &sample_catalog(),
            SESSION,
            ids::TABLE_1,
            local_time(14, 0),
        )])
    }

    fn session_of(state: &SalesState) -> Session {
        state.sessions[&Id::from(SESSION)].clone()
    }

    fn transfer_parts(op: Option<Op>) -> (Id, Option<Id>, Option<RateCard>, UtcMs) {
        match op {
            Some(Op::TransferTable(transfer)) => (
                transfer.to_table_id,
                transfer.new_segment_id,
                transfer.rate,
                transfer.at,
            ),
            other => panic!("expected a transfer, got {other:?}"),
        }
    }

    #[test]
    fn tables_are_grouped_by_type_without_the_table_the_session_is_on() {
        assert_eq!(
            group_summaries(&sample_catalog(), &SalesState::default(), ids::TABLE_1),
            vec![
                (String::from("Bàn lỗ"), vec![(String::from("Bàn 2"), false)]),
                (
                    String::from("Bàn trà"),
                    vec![(String::from("Bàn trà 1"), false)]
                ),
            ]
        );
    }

    #[test]
    fn a_table_with_an_open_session_is_marked_busy() {
        assert_eq!(
            group_summaries(&sample_catalog(), &table_one_playing(), ids::TABLE_2),
            vec![
                (String::from("Bàn lỗ"), vec![(String::from("Bàn 1"), true)]),
                (
                    String::from("Bàn trà"),
                    vec![(String::from("Bàn trà 1"), false)]
                ),
            ]
        );
    }

    #[test]
    fn hidden_tables_are_left_out_and_tables_of_an_unknown_type_go_last() {
        let mut catalog = sample_catalog();
        catalog.tables[1].active = false;
        catalog.tables.push(Table {
            id: Id::from("table-odd"),
            name: String::from("Bàn lạ"),
            type_id: Id::from("type-gone"),
            ..catalog.tables[2].clone()
        });
        assert_eq!(
            group_summaries(&catalog, &SalesState::default(), ids::TABLE_1),
            vec![
                (
                    String::from("Bàn trà"),
                    vec![(String::from("Bàn trà 1"), false)]
                ),
                (String::from("Khác"), vec![(String::from("Bàn lạ"), false)]),
            ]
        );
    }

    #[test]
    fn a_running_session_moves_with_a_new_time_line_at_the_rate_of_the_new_table() {
        let (to_table, new_segment, rate, at) = transfer_parts(build_transfer_op(
            &session_of(&table_one_playing()),
            &sample_catalog(),
            &Id::from(ids::TEA_TABLE),
            local_time(15, 0),
        ));
        assert_eq!(
            (to_table, new_segment.is_some(), rate, at),
            (
                Id::from(ids::TEA_TABLE),
                true,
                Some(testkit::rate_of(&sample_catalog(), ids::TEA_TABLE)),
                local_time(15, 0)
            )
        );
    }

    #[test]
    fn a_session_with_no_running_time_line_only_changes_table() {
        let state = state_after(vec![
            testkit::open_table(&sample_catalog(), SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::stop_table(SESSION, 1, local_time(15, 0)),
        ]);
        assert_eq!(
            transfer_parts(build_transfer_op(
                &session_of(&state),
                &sample_catalog(),
                &Id::from(ids::TABLE_2),
                local_time(15, 30),
            )),
            (Id::from(ids::TABLE_2), None, None, local_time(15, 30))
        );
    }

    #[test]
    fn a_running_session_cannot_move_to_a_table_without_a_rate_card() {
        assert_eq!(
            build_transfer_op(
                &session_of(&table_one_playing()),
                &sample_catalog(),
                &Id::from("table-gone"),
                local_time(15, 0),
            ),
            None
        );
    }

    #[test]
    fn each_transfer_gets_its_own_new_time_line_id() {
        let session = session_of(&table_one_playing());
        let segment_of = |op| transfer_parts(op).1;
        let first = segment_of(build_transfer_op(
            &session,
            &sample_catalog(),
            &Id::from(ids::TABLE_2),
            local_time(15, 0),
        ));
        let second = segment_of(build_transfer_op(
            &session,
            &sample_catalog(),
            &Id::from(ids::TABLE_2),
            local_time(15, 0),
        ));
        assert_ne!(first, second);
    }
}
