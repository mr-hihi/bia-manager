use bia_core::clock::LocalClock;
use bia_core::ids::Id;
use bia_core::state::{SalesState, Session};

use crate::ui::ChipOption;

pub fn list_table_sessions(view: &SalesState, table_id: &Id) -> Vec<Session> {
    let mut sessions: Vec<Session> = view
        .open_sessions_of(table_id)
        .into_iter()
        .cloned()
        .collect();
    sessions.sort_by(|left, right| (left.opened_at, &left.id).cmp(&(right.opened_at, &right.id)));
    sessions
}

pub fn pick_selected_session(sessions: &[Session], selected_key: &str) -> Option<Session> {
    sessions
        .iter()
        .find(|session| session.id.as_str() == selected_key)
        .or_else(|| sessions.first())
        .cloned()
}

pub fn build_session_chips(sessions: &[Session], clock: &LocalClock) -> Vec<ChipOption> {
    sessions
        .iter()
        .enumerate()
        .map(|(index, session)| ChipOption {
            key: session.id.to_string(),
            label: format!(
                "Phiên {} · {}",
                index + 1,
                clock.local_hm(session.opened_at)
            ),
            count: None,
        })
        .collect()
}

/// The session new items go to: with several open sessions the staff must have chosen one.
pub fn pick_order_session(sessions: &[Session], chosen_key: &str) -> Option<Session> {
    match sessions {
        [only] => Some(only.clone()),
        _ => sessions
            .iter()
            .find(|session| session.id.as_str() == chosen_key)
            .cloned(),
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;
    use crate::ui::ALL_CHIP_KEY;

    fn table_opened_twice() -> SalesState {
        let catalog = sample_catalog();
        state_after(vec![
            testkit::open_table(&catalog, "sess-late", ids::TABLE_1, local_time(14, 10)),
            testkit::open_table(&catalog, "sess-early", ids::TABLE_1, local_time(14, 0)),
        ])
    }

    fn session_picked_with(selected_key: &str) -> Option<Id> {
        let sessions = list_table_sessions(&table_opened_twice(), &table_1());
        pick_selected_session(&sessions, selected_key).map(|session| session.id)
    }

    fn chips_of_a_table_opened_twice() -> Vec<(String, String)> {
        let sessions = list_table_sessions(&table_opened_twice(), &table_1());
        build_session_chips(&sessions, &sample_catalog().clock())
            .into_iter()
            .map(|chip| (chip.key, chip.label))
            .collect()
    }

    fn table_1() -> Id {
        Id::from(ids::TABLE_1)
    }

    #[test]
    fn the_detail_shows_the_earliest_open_session_of_the_table() {
        assert_eq!(
            session_picked_with(ALL_CHIP_KEY),
            Some(Id::from("sess-early"))
        );
    }

    #[test]
    fn the_detail_shows_the_chosen_session_and_falls_back_to_the_earliest_once_it_is_gone() {
        assert_eq!(
            ["sess-late", "sess-paid"].map(session_picked_with),
            [Some(Id::from("sess-late")), Some(Id::from("sess-early"))]
        );
    }

    #[test]
    fn a_table_with_several_sessions_gets_one_tab_each_in_opening_order() {
        assert_eq!(
            chips_of_a_table_opened_twice(),
            vec![
                (String::from("sess-early"), String::from("Phiên 1 · 14:00")),
                (String::from("sess-late"), String::from("Phiên 2 · 14:10")),
            ]
        );
    }

    #[test]
    fn items_need_a_chosen_session_only_when_the_table_has_several() {
        let sessions = list_table_sessions(&table_opened_twice(), &table_1());
        let picked = |sessions: &[Session], key| {
            pick_order_session(sessions, key).map(|session| session.id.to_string())
        };
        assert_eq!(
            [
                picked(&sessions, ALL_CHIP_KEY),
                picked(&sessions, "sess-late"),
                picked(&sessions[..1], ALL_CHIP_KEY),
                picked(&[], ALL_CHIP_KEY),
            ],
            [
                None,
                Some(String::from("sess-late")),
                Some(String::from("sess-early")),
                None
            ]
        );
    }
}
