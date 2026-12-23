use bia_core::catalog::Catalog;
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, OpenTable, PauseTable, ResumeTable, StopTable};
use bia_core::perm;
use bia_core::state::{SalesState, Session, SessionStatus};
use leptos::prelude::*;

use crate::api::use_auth;
use crate::components::booking_arrival::{
    ArrivalDialog, build_arrival_ops, build_arrival_question,
};
use crate::components::booking_settings::use_booking_settings;
use crate::components::table_card::TableState;
use crate::sync::{use_submit_op, use_sync};
use crate::ui::{ToastKind, use_toast};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Open { table_id: Id },
    Resume { session_id: Id, table_id: Id },
    Continue { session_id: Id, table_id: Id },
    Pause { session_id: Id, segment_id: Id },
    Stop { session_id: Id, segment_id: Id },
}

impl PowerAction {
    pub fn label(&self) -> &'static str {
        match self {
            PowerAction::Stop { .. } => "Tắt",
            PowerAction::Pause { .. } => "Tạm dừng",
            PowerAction::Continue { .. } => "Tiếp tục",
            PowerAction::Open { .. } | PowerAction::Resume { .. } => "Bật",
        }
    }

    pub fn button_class(&self) -> &'static str {
        match self {
            PowerAction::Stop { .. } => "button button-large button-danger",
            PowerAction::Pause { .. } => "button button-large",
            PowerAction::Open { .. }
            | PowerAction::Resume { .. }
            | PowerAction::Continue { .. } => "button button-large button-primary",
        }
    }

    pub fn required_perm(&self) -> &'static str {
        match self {
            PowerAction::Stop { .. } => perm::BANHANG_DUNGBAN,
            PowerAction::Pause { .. } => perm::BANHANG_TAMDUNG,
            PowerAction::Open { .. }
            | PowerAction::Resume { .. }
            | PowerAction::Continue { .. } => perm::BANHANG_MOBAN,
        }
    }

    fn to_op(&self, catalog: &Catalog, at: UtcMs) -> Option<Op> {
        let op = match self {
            PowerAction::Open { table_id } => Op::OpenTable(OpenTable {
                session_id: Id::new_v7(),
                segment_id: Id::new_v7(),
                table_id: table_id.clone(),
                rate: catalog.rate_card(table_id)?,
                at,
            }),
            PowerAction::Resume {
                session_id,
                table_id,
            }
            | PowerAction::Continue {
                session_id,
                table_id,
            } => Op::ResumeTable(ResumeTable {
                session_id: session_id.clone(),
                segment_id: Id::new_v7(),
                rate: catalog.rate_card(table_id)?,
                at,
            }),
            PowerAction::Pause {
                session_id,
                segment_id,
            } => Op::PauseTable(PauseTable {
                session_id: session_id.clone(),
                segment_id: segment_id.clone(),
                at,
            }),
            PowerAction::Stop {
                session_id,
                segment_id,
            } => Op::StopTable(StopTable {
                session_id: session_id.clone(),
                segment_id: segment_id.clone(),
                at,
            }),
        };
        Some(op)
    }
}

pub fn list_power_actions(table_id: &Id, session: Option<&Session>) -> Vec<PowerAction> {
    let Some(session) = session else {
        return vec![PowerAction::Open {
            table_id: table_id.clone(),
        }];
    };
    let stop_of = |segment_id: &Id| PowerAction::Stop {
        session_id: session.id.clone(),
        segment_id: segment_id.clone(),
    };
    if let Some(segment) = session.segments.iter().find(|segment| segment.is_running()) {
        return vec![
            stop_of(&segment.id),
            PowerAction::Pause {
                session_id: session.id.clone(),
                segment_id: segment.id.clone(),
            },
        ];
    }
    if session.status == SessionStatus::Paused {
        let resume = PowerAction::Continue {
            session_id: session.id.clone(),
            table_id: table_id.clone(),
        };
        return std::iter::once(resume)
            .chain(session.segments.last().map(|segment| stop_of(&segment.id)))
            .collect();
    }
    vec![PowerAction::Resume {
        session_id: session.id.clone(),
        table_id: table_id.clone(),
    }]
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ArrivalAsk {
    action: PowerAction,
    booking_id: Id,
    question: String,
}

fn find_arrival_ask(
    action: &PowerAction,
    view: &SalesState,
    at: UtcMs,
    warn_ms: i64,
    clock: &LocalClock,
) -> Option<ArrivalAsk> {
    let PowerAction::Open { table_id } = action else {
        return None;
    };
    let booking = view
        .held_for_table(table_id, at, warn_ms)
        .into_iter()
        .next()?;
    Some(ArrivalAsk {
        action: action.clone(),
        booking_id: booking.id.clone(),
        question: build_arrival_question(booking, clock),
    })
}

/// The three power buttons of a table card; `None` is a button that is not in use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardPower {
    pub on: Option<PowerAction>,
    pub pause: Option<PowerAction>,
    pub off: Option<PowerAction>,
}

pub fn build_card_power(table_id: &Id, sessions: &[Session]) -> CardPower {
    let mut power = CardPower::default();
    for action in list_power_actions(table_id, find_most_active_session(sessions)) {
        match action {
            PowerAction::Open { .. }
            | PowerAction::Resume { .. }
            | PowerAction::Continue { .. } => power.on = Some(action),
            PowerAction::Pause { .. } => power.pause = Some(action),
            PowerAction::Stop { .. } => power.off = Some(action),
        }
    }
    power
}

fn find_most_active_session(sessions: &[Session]) -> Option<&Session> {
    let state = TableState::of_sessions(sessions);
    sessions
        .iter()
        .find(|session| TableState::of_sessions(std::slice::from_ref(*session)) == state)
}

#[derive(Clone, Copy)]
pub struct TablePower {
    pub run: Callback<PowerAction>,
    submit: Callback<(PowerAction, Option<Id>)>,
    arrival_ask: RwSignal<Option<ArrivalAsk>>,
    is_arrival_open: RwSignal<bool>,
}

pub fn use_table_power() -> TablePower {
    let sync = use_sync();
    let auth = use_auth();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let booking_settings = use_booking_settings();
    let arrival_ask = RwSignal::new(None::<ArrivalAsk>);
    let is_arrival_open = RwSignal::new(false);
    let submit = Callback::new(
        move |(action, arrived_booking): (PowerAction, Option<Id>)| {
            let op = sync
                .catalog
                .with_untracked(|catalog| action.to_op(catalog, sync.now()));
            let Some(op) = op else {
                toast.show(
                    String::from("Bàn chưa có bảng giá, chưa bật được"),
                    ToastKind::Error,
                );
                return;
            };
            let ops = match &arrived_booking {
                Some(booking_id) => build_arrival_ops(op, booking_id),
                None => vec![op],
            };
            for op in ops {
                if !submit_op(op) {
                    break;
                }
            }
        },
    );
    let run = Callback::new(move |action: PowerAction| {
        let ask = auth
            .can(perm::BANHANG_DATBAN_XULY)
            .then(|| {
                let warn_ms = booking_settings.get_untracked().warn_ms();
                let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                sync.view.with_untracked(|view| {
                    find_arrival_ask(&action, view, sync.now(), warn_ms, &clock)
                })
            })
            .flatten();
        match ask {
            Some(ask) => {
                arrival_ask.set(Some(ask));
                is_arrival_open.set(true);
            }
            None => submit.run((action, None)),
        }
    });
    TablePower {
        run,
        submit,
        arrival_ask,
        is_arrival_open,
    }
}

#[component]
pub fn TablePowerDialog(power: TablePower) -> impl IntoView {
    let TablePower {
        submit,
        arrival_ask,
        is_arrival_open,
        ..
    } = power;
    let question = Signal::derive(move || {
        arrival_ask.with(|ask| {
            ask.as_ref()
                .map(|ask| ask.question.clone())
                .unwrap_or_default()
        })
    });
    let confirm_arrival = Callback::new(move |()| {
        if let Some(ask) = arrival_ask.get_untracked() {
            submit.run((ask.action, Some(ask.booking_id)));
        }
    });
    let open_for_other_guest = Callback::new(move |()| {
        if let Some(ask) = arrival_ask.get_untracked() {
            submit.run((ask.action, None));
        }
    });
    view! {
        <ArrivalDialog
            open=is_arrival_open
            message=question
            on_arrived=confirm_arrival
            on_other_guest=open_for_other_guest
        />
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ops::BookingCreate;
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;
    use crate::components::table_sessions::list_table_sessions;

    const SESSION: &str = "sess-a";

    fn opened_table() -> SalesState {
        state_after(vec![testkit::open_table(
            &sample_catalog(),
            SESSION,
            ids::TABLE_1,
            local_time(14, 0),
        )])
    }

    fn stopped_table() -> SalesState {
        state_after(vec![
            testkit::open_table(&sample_catalog(), SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::stop_table(SESSION, 1, local_time(15, 0)),
        ])
    }

    fn paused_table() -> SalesState {
        state_after(vec![
            testkit::open_table(&sample_catalog(), SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::pause_table(SESSION, 1, local_time(14, 30)),
        ])
    }

    fn actions_for(state: &SalesState) -> Vec<PowerAction> {
        let sessions = list_table_sessions(state, &table_1());
        list_power_actions(&table_1(), sessions.first())
    }

    fn labels_on_the_card(state: &SalesState) -> [Option<&'static str>; 3] {
        let power = build_card_power(&table_1(), &list_table_sessions(state, &table_1()));
        [power.on, power.pause, power.off].map(|action| action.map(|action| action.label()))
    }

    fn table_1() -> Id {
        Id::from(ids::TABLE_1)
    }

    fn op_at_two(action: PowerAction) -> Option<Op> {
        action.to_op(&sample_catalog(), local_time(14, 0))
    }

    #[test]
    fn a_free_table_offers_to_open() {
        assert_eq!(
            actions_for(&SalesState::default()),
            vec![PowerAction::Open {
                table_id: table_1()
            }]
        );
    }

    #[test]
    fn a_running_table_offers_to_stop_or_pause_its_running_time_line() {
        let session_id = Id::from(SESSION);
        let segment_id = testkit::segment_id(SESSION, 1);
        assert_eq!(
            actions_for(&opened_table()),
            vec![
                PowerAction::Stop {
                    session_id: session_id.clone(),
                    segment_id: segment_id.clone()
                },
                PowerAction::Pause {
                    session_id,
                    segment_id
                }
            ]
        );
    }

    #[test]
    fn a_stopped_table_offers_to_resume_its_session() {
        assert_eq!(
            actions_for(&stopped_table()),
            vec![PowerAction::Resume {
                session_id: Id::from(SESSION),
                table_id: table_1(),
            }]
        );
    }

    #[test]
    fn a_paused_table_offers_to_continue_or_to_stop_for_good() {
        assert_eq!(
            actions_for(&paused_table()),
            vec![
                PowerAction::Continue {
                    session_id: Id::from(SESSION),
                    table_id: table_1(),
                },
                PowerAction::Stop {
                    session_id: Id::from(SESSION),
                    segment_id: testkit::segment_id(SESSION, 1),
                }
            ]
        );
    }

    #[test]
    fn each_button_reads_its_action_and_needs_the_matching_permission() {
        let labels_and_perms = |state: &SalesState| {
            actions_for(state)
                .iter()
                .map(|action| (action.label(), action.required_perm()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            [
                labels_and_perms(&SalesState::default()),
                labels_and_perms(&stopped_table()),
                labels_and_perms(&opened_table()),
                labels_and_perms(&paused_table()),
            ],
            [
                vec![("Bật", perm::BANHANG_MOBAN)],
                vec![("Bật", perm::BANHANG_MOBAN)],
                vec![
                    ("Tắt", perm::BANHANG_DUNGBAN),
                    ("Tạm dừng", perm::BANHANG_TAMDUNG)
                ],
                vec![
                    ("Tiếp tục", perm::BANHANG_MOBAN),
                    ("Tắt", perm::BANHANG_DUNGBAN)
                ],
            ]
        );
    }

    #[test]
    fn pausing_names_the_running_time_line() {
        assert_eq!(
            op_at_two(PowerAction::Pause {
                session_id: Id::from(SESSION),
                segment_id: testkit::segment_id(SESSION, 1),
            }),
            Some(testkit::pause_table(SESSION, 1, local_time(14, 0)))
        );
    }

    #[test]
    fn continuing_starts_a_new_time_line_like_resuming() {
        let Some(Op::ResumeTable(resume)) = op_at_two(PowerAction::Continue {
            session_id: Id::from(SESSION),
            table_id: table_1(),
        }) else {
            panic!("expected a resume op");
        };
        assert_eq!(
            (resume.session_id, resume.rate),
            (
                Id::from(SESSION),
                testkit::rate_of(&sample_catalog(), ids::TABLE_1)
            )
        );
    }

    #[test]
    fn opening_takes_the_rate_card_of_the_table_and_new_ids() {
        let Some(Op::OpenTable(open)) = op_at_two(PowerAction::Open {
            table_id: table_1(),
        }) else {
            panic!("expected an open op");
        };
        assert_eq!(
            (open.table_id, open.rate, open.at),
            (
                table_1(),
                testkit::rate_of(&sample_catalog(), ids::TABLE_1),
                local_time(14, 0)
            )
        );
        assert_ne!(open.session_id, open.segment_id);
    }

    #[test]
    fn resuming_starts_a_new_time_line_at_the_table_rate() {
        let Some(Op::ResumeTable(resume)) = op_at_two(PowerAction::Resume {
            session_id: Id::from(SESSION),
            table_id: table_1(),
        }) else {
            panic!("expected a resume op");
        };
        assert_eq!(
            (resume.session_id, resume.rate),
            (
                Id::from(SESSION),
                testkit::rate_of(&sample_catalog(), ids::TABLE_1)
            )
        );
        assert_ne!(resume.segment_id, testkit::segment_id(SESSION, 1));
    }

    #[test]
    fn stopping_names_the_running_time_line() {
        assert_eq!(
            op_at_two(PowerAction::Stop {
                session_id: Id::from(SESSION),
                segment_id: testkit::segment_id(SESSION, 1),
            }),
            Some(testkit::stop_table(SESSION, 1, local_time(14, 0)))
        );
    }

    #[test]
    fn a_table_missing_from_the_catalog_cannot_open() {
        assert_eq!(
            op_at_two(PowerAction::Open {
                table_id: Id::from("table-gone")
            }),
            None
        );
    }

    #[test]
    fn the_card_buttons_in_use_follow_the_state_of_the_table() {
        assert_eq!(
            [
                labels_on_the_card(&SalesState::default()),
                labels_on_the_card(&opened_table()),
                labels_on_the_card(&paused_table()),
                labels_on_the_card(&stopped_table()),
            ],
            [
                [Some("Bật"), None, None],
                [None, Some("Tạm dừng"), Some("Tắt")],
                [Some("Tiếp tục"), None, Some("Tắt")],
                [Some("Bật"), None, None],
            ]
        );
    }

    #[test]
    fn the_card_buttons_act_on_the_running_session_of_a_table_with_several() {
        let catalog = sample_catalog();
        let state = state_after(vec![
            testkit::open_table(&catalog, "sess-early", ids::TABLE_1, local_time(14, 0)),
            testkit::open_table(&catalog, "sess-late", ids::TABLE_1, local_time(14, 10)),
            testkit::stop_table("sess-early", 1, local_time(15, 0)),
        ]);
        let power = build_card_power(&table_1(), &list_table_sessions(&state, &table_1()));
        assert_eq!(
            power.off,
            Some(PowerAction::Stop {
                session_id: Id::from("sess-late"),
                segment_id: testkit::segment_id("sess-late", 1),
            })
        );
    }

    fn table_held_for_the_evening() -> SalesState {
        state_after(vec![Op::BookingCreate(BookingCreate {
            booking_id: Id::from("book-1"),
            customer_name: String::from("Anh Nam"),
            phone: String::new(),
            party_size: 4,
            table_type_id: None,
            table_id: Some(table_1()),
            start_at: local_time(19, 0),
            end_at: local_time(20, 0),
            hold_until: local_time(19, 15),
            note: String::new(),
            held: true,
            at: local_time(10, 0),
        })])
    }

    fn arrival_asked_at(action: PowerAction, hour: u16, minute: u16) -> Option<(Id, String)> {
        find_arrival_ask(
            &action,
            &table_held_for_the_evening(),
            local_time(hour, minute),
            30 * 60_000,
            &sample_catalog().clock(),
        )
        .map(|ask| (ask.booking_id, ask.question))
    }

    fn open_table_1() -> PowerAction {
        PowerAction::Open {
            table_id: table_1(),
        }
    }

    #[test]
    fn opening_a_table_held_for_a_guest_asks_whether_the_guest_arrived() {
        assert_eq!(
            arrival_asked_at(open_table_1(), 18, 45),
            Some((
                Id::from("book-1"),
                String::from("Bàn đang giữ cho Anh Nam lúc 19:00. Khách đã tới?")
            ))
        );
    }

    #[test]
    fn opening_asks_nothing_before_the_warning_window_or_after_the_hold_ends() {
        assert_eq!(
            [(18, 29), (19, 16)].map(|(hour, minute)| arrival_asked_at(
                open_table_1(),
                hour,
                minute
            )),
            [None, None]
        );
    }

    #[test]
    fn only_opening_the_held_table_asks() {
        let resume_table_1 = PowerAction::Resume {
            session_id: Id::from(SESSION),
            table_id: table_1(),
        };
        let open_table_2 = PowerAction::Open {
            table_id: Id::from(ids::TABLE_2),
        };
        assert_eq!(
            [resume_table_1, open_table_2].map(|action| arrival_asked_at(action, 19, 0)),
            [None, None]
        );
    }
}
