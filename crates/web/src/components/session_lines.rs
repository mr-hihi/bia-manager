use bia_core::bill::compute_bill;
use bia_core::catalog::Catalog;
use bia_core::ids::{Id, UtcMs};
use bia_core::money::{Vnd, format_vnd};
use bia_core::ops::{ChangeStart, DeleteSegment, Op, ReturnItem};
use bia_core::perm;
use bia_core::pricing::{PlayCharge, play_charge};
use bia_core::state::Session;
use leptos::prelude::*;

use crate::api::use_auth;
use crate::sync::{use_submit_op, use_sync};
use crate::ui::{ConfirmDialog, Field, Money, Sheet, ToastKind, use_toast};

const RETURN_QTY: i32 = 1;
const HOURS_PER_DAY: u16 = 24;
const MINUTES_PER_HOUR: u16 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeStartError {
    InvalidTime,
    MissingLine,
    NotBeforeEnd,
}

impl ChangeStartError {
    pub fn message(self) -> &'static str {
        match self {
            ChangeStartError::InvalidTime => "Giờ không hợp lệ, nhập theo dạng hh:mm",
            ChangeStartError::MissingLine => "Không tìm thấy dòng giờ này",
            ChangeStartError::NotBeforeEnd => {
                "Giờ bắt đầu phải sớm hơn giờ kết thúc (hoặc giờ hiện tại)"
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TimeRow {
    pub segment_id: Id,
    pub start_hm: String,
    pub end_hm: Option<String>,
    pub quantity_text: String,
    pub amount: Vnd,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ItemRow {
    pub line_id: Id,
    pub name: String,
    pub unit: String,
    pub added_hm: String,
    pub qty: i32,
    pub unit_price: Vnd,
    pub amount: Vnd,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceRows {
    pub time_rows: Vec<TimeRow>,
    pub item_rows: Vec<ItemRow>,
}

impl ServiceRows {
    pub fn count(&self) -> usize {
        self.time_rows.len() + self.item_rows.len()
    }
}

pub fn build_service_rows(session: &Session, catalog: &Catalog, now: UtcMs) -> ServiceRows {
    let draft = compute_bill(&session.bill_input(catalog, now));
    let clock = catalog.clock();
    let time_rows = draft
        .play_lines
        .iter()
        .filter_map(|play| {
            let segment = session
                .segments
                .iter()
                .find(|segment| segment.id == play.segment_id)?;
            let end = segment.end_at.unwrap_or(now);
            let charge = play_charge(segment.start_at, end, &segment.rate, &clock);
            Some(TimeRow {
                segment_id: segment.id.clone(),
                start_hm: clock.local_hm(segment.start_at),
                end_hm: segment.end_at.map(|end_at| clock.local_hm(end_at)),
                quantity_text: describe_play_quantity(&charge),
                amount: play.amount,
            })
        })
        .collect();
    let item_rows = draft
        .item_lines
        .iter()
        .filter_map(|item| {
            let line = session.lines.iter().find(|line| line.id == item.line_id)?;
            Some(ItemRow {
                line_id: item.line_id.clone(),
                name: item.name.clone(),
                unit: item.unit.clone(),
                added_hm: clock.local_hm(line.added_at),
                qty: item.qty,
                unit_price: item.unit_price,
                amount: item.amount,
                note: line.note.clone(),
            })
        })
        .collect();
    ServiceRows {
        time_rows,
        item_rows,
    }
}

fn describe_play_quantity(charge: &PlayCharge) -> String {
    if charge.parts.is_empty() {
        return format!("SL {} phút", charge.minutes);
    }
    let parts: Vec<String> = charge
        .parts
        .iter()
        .map(|part| format!("{} × {}", part.minutes, format_vnd(part.price_per_minute)))
        .collect();
    format!("SL {}", parts.join(" + "))
}

fn describe_return(row: &ItemRow) -> String {
    format!("Trả {RETURN_QTY} {} {}?", row.unit, row.name)
}

pub fn build_return_op(session_id: &Id, line_id: &Id, at: UtcMs) -> Op {
    Op::ReturnItem(ReturnItem {
        session_id: session_id.clone(),
        line_id: line_id.clone(),
        return_id: Id::new_v7(),
        qty: RETURN_QTY,
        at,
    })
}

fn describe_segment_deletion(row: &TimeRow) -> String {
    let mut message = format!("Xóa dòng tiền giờ bắt đầu {}?", row.start_hm);
    if row.end_hm.is_none() {
        message.push_str("\nBàn đang chạy sẽ dừng lại.");
    }
    message
}

pub fn build_delete_segment_op(session_id: &Id, segment_id: &Id, at: UtcMs) -> Op {
    Op::DeleteSegment(DeleteSegment {
        session_id: session_id.clone(),
        segment_id: segment_id.clone(),
        at,
    })
}

pub fn parse_hm(text: &str) -> Option<u16> {
    let (hour, minute) = text.trim().split_once(':')?;
    let hour: u16 = hour.parse().ok()?;
    let minute: u16 = minute.parse().ok()?;
    (hour < HOURS_PER_DAY && minute < MINUTES_PER_HOUR).then_some(hour * MINUTES_PER_HOUR + minute)
}

pub fn build_change_start_op(
    session: &Session,
    catalog: &Catalog,
    segment_id: &Id,
    start_hm: &str,
    at: UtcMs,
) -> Result<Op, ChangeStartError> {
    let minute_of_day = parse_hm(start_hm).ok_or(ChangeStartError::InvalidTime)?;
    let segment = session
        .segments
        .iter()
        .find(|segment| &segment.id == segment_id && !segment.deleted)
        .ok_or(ChangeStartError::MissingLine)?;
    let clock = catalog.clock();
    let new_start = clock.from_local(clock.local_date(segment.start_at), minute_of_day);
    if new_start >= segment.end_at.unwrap_or(at) {
        return Err(ChangeStartError::NotBeforeEnd);
    }
    Ok(Op::ChangeStart(ChangeStart {
        session_id: session.id.clone(),
        segment_id: segment_id.clone(),
        new_start,
        at,
    }))
}

#[component]
pub fn SessionLines(
    #[prop(into)] session: Signal<Option<Session>>,
    #[prop(into)] now: Signal<UtcMs>,
) -> impl IntoView {
    let sync = use_sync();
    let auth = use_auth();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let rows = Memo::new(move |_| {
        let now = now.get();
        session.with(|session| {
            session
                .as_ref()
                .map(|session| {
                    sync.catalog
                        .with(|catalog| build_service_rows(session, catalog, now))
                })
                .unwrap_or_default()
        })
    });
    let can_return = Memo::new(move |_| {
        auth.can(perm::BANHANG_TRADO)
            && sync
                .catalog
                .with(|catalog| catalog.club.return_product_enabled)
    });
    let return_target = RwSignal::new(None::<ItemRow>);
    let is_confirm_open = RwSignal::new(false);
    let confirm_message = Signal::derive(move || {
        return_target.with(|row| row.as_ref().map(describe_return).unwrap_or_default())
    });
    let confirm_return = Callback::new(move |()| {
        let Some(row) = return_target.get_untracked() else {
            return;
        };
        let session_id =
            session.with_untracked(|session| session.as_ref().map(|session| session.id.clone()));
        if let Some(session_id) = session_id {
            submit_op(build_return_op(&session_id, &row.line_id, sync.now()));
        }
    });
    let ask_return = move |row: ItemRow| {
        return_target.set(Some(row));
        is_confirm_open.set(true);
    };
    let can_change_start = Memo::new(move |_| auth.can(perm::BANHANG_DOIGIO));
    let can_delete_segment = Memo::new(move |_| auth.can(perm::BANHANG_XOAGAME));
    let start_target = RwSignal::new(None::<TimeRow>);
    let start_input = RwSignal::new(String::new());
    let is_start_open = RwSignal::new(false);
    let ask_change_start = move |row: TimeRow| {
        start_input.set(row.start_hm.clone());
        start_target.set(Some(row));
        is_start_open.set(true);
    };
    let save_change_start = move |_| {
        let Some(row) = start_target.get_untracked() else {
            return;
        };
        let built = session.with_untracked(|session| {
            session.as_ref().map(|session| {
                sync.catalog.with_untracked(|catalog| {
                    build_change_start_op(
                        session,
                        catalog,
                        &row.segment_id,
                        &start_input.get_untracked(),
                        sync.now(),
                    )
                })
            })
        });
        match built {
            Some(Ok(op)) => {
                if submit_op(op) {
                    is_start_open.set(false);
                }
            }
            Some(Err(error)) => toast.show(error.message().to_owned(), ToastKind::Error),
            None => {}
        }
    };
    let delete_target = RwSignal::new(None::<TimeRow>);
    let is_delete_open = RwSignal::new(false);
    let delete_message = Signal::derive(move || {
        delete_target.with(|row| {
            row.as_ref()
                .map(describe_segment_deletion)
                .unwrap_or_default()
        })
    });
    let ask_delete_segment = move |row: TimeRow| {
        delete_target.set(Some(row));
        is_delete_open.set(true);
    };
    let confirm_delete_segment = Callback::new(move |()| {
        let Some(row) = delete_target.get_untracked() else {
            return;
        };
        let session_id =
            session.with_untracked(|session| session.as_ref().map(|session| session.id.clone()));
        if let Some(session_id) = session_id {
            submit_op(build_delete_segment_op(
                &session_id,
                &row.segment_id,
                sync.now(),
            ));
        }
    });
    view! {
        <section class="card service-lines">
            <h2 class="section-title">
                {move || format!("Dịch vụ đang dùng ({} mục)", rows.with(ServiceRows::count))}
            </h2>
            <ul class="service-list">
                <For
                    each=move || rows.with(|rows| rows.time_rows.clone())
                    key=|row| row.clone()
                    let(row)
                >
                    <TimeLine
                        row
                        can_change_start
                        can_delete=can_delete_segment
                        on_change_start=ask_change_start
                        on_delete=ask_delete_segment
                    />
                </For>
                <For
                    each=move || rows.with(|rows| rows.item_rows.clone())
                    key=|row| row.clone()
                    let(row)
                >
                    <ItemLine row can_return on_return=ask_return />
                </For>
            </ul>
            {move || {
                (rows.with(ServiceRows::count) == 0)
                    .then(|| view! { <p class="empty-note">"Chưa có dịch vụ nào"</p> })
            }}
            <ConfirmDialog open=is_confirm_open message=confirm_message on_confirm=confirm_return />
            <ConfirmDialog
                open=is_delete_open
                message=delete_message
                on_confirm=confirm_delete_segment
            />
            <Sheet open=is_start_open title="Đổi giờ bắt đầu">
                <Field label="Giờ bắt đầu">
                    <input type="time" name="start_time" bind:value=start_input />
                </Field>
                <button type="button" class="button button-primary" on:click=save_change_start>
                    "Lưu"
                </button>
            </Sheet>
        </section>
    }
}

#[component]
fn TimeLine(
    row: TimeRow,
    can_change_start: Memo<bool>,
    can_delete: Memo<bool>,
    on_change_start: impl Fn(TimeRow) + Copy + Send + Sync + 'static,
    on_delete: impl Fn(TimeRow) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let period = match &row.end_hm {
        Some(end_hm) => format!("Bắt đầu {} · Kết thúc {end_hm}", row.start_hm),
        None => format!("Bắt đầu {} · Đang chạy", row.start_hm),
    };
    let line = StoredValue::new(row.clone());
    view! {
        <li class="service-line">
            <div class="service-line-main">
                <span class="service-line-name">"Tiền giờ"</span>
                <span class="service-line-meta">{period}</span>
                <span class="service-line-meta">{row.quantity_text}</span>
            </div>
            <span class="service-line-amount">
                <Money value=row.amount />
            </span>
            {move || {
                can_change_start
                    .get()
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="icon-button"
                                aria-label="Đổi giờ bắt đầu"
                                title="Đổi giờ bắt đầu"
                                on:click=move |_| on_change_start(line.get_value())
                            >
                                "✎"
                            </button>
                        }
                    })
            }}
            {move || {
                can_delete
                    .get()
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="icon-button delete-line-button"
                                aria-label="Xóa dòng giờ"
                                title="Xóa dòng giờ"
                                on:click=move |_| on_delete(line.get_value())
                            >
                                "✕"
                            </button>
                        }
                    })
            }}
        </li>
    }
}

#[component]
fn ItemLine(
    row: ItemRow,
    can_return: Memo<bool>,
    on_return: impl Fn(ItemRow) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let quantity = format!("SL {} × {}", row.qty, format_vnd(row.unit_price));
    let added = format!("Gọi lúc {}", row.added_hm);
    let note = (!row.note.is_empty()).then(|| format!("Ghi chú: {}", row.note));
    let return_row = StoredValue::new(row.clone());
    view! {
        <li class="service-line">
            <div class="service-line-main">
                <span class="service-line-name">{row.name}</span>
                {note.map(|text| view! { <span class="service-line-note">{text}</span> })}
                <span class="service-line-meta">{added}</span>
                <span class="service-line-meta">{quantity}</span>
            </div>
            <span class="service-line-amount">
                <Money value=row.amount />
            </span>
            {move || {
                can_return
                    .get()
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="icon-button return-button"
                                aria-label="Trả đồ"
                                title="Trả đồ"
                                on:click=move |_| on_return(return_row.get_value())
                            >
                                "↺"
                            </button>
                        }
                    })
            }}
        </li>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ops::Op;
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;

    const SESSION: &str = "sess-a";

    fn rows_at(ops: Vec<Op>, now: UtcMs) -> ServiceRows {
        let state = state_after(ops);
        build_service_rows(&state.sessions[&Id::from(SESSION)], &sample_catalog(), now)
    }

    fn opened_at(hour: u16, minute: u16) -> Op {
        testkit::open_table(
            &sample_catalog(),
            SESSION,
            ids::TABLE_1,
            local_time(hour, minute),
        )
    }

    fn table_with_water_and_a_returned_coffee() -> Vec<Op> {
        let catalog = sample_catalog();
        vec![
            opened_at(14, 0),
            testkit::add_items(&catalog, SESSION, &[(ids::WATER, 2)], local_time(14, 5)),
            testkit::add_items(&catalog, SESSION, &[(ids::COFFEE, 1)], local_time(14, 30)),
            build_return_op(
                &Id::from(SESSION),
                &testkit::line_id(SESSION, ids::COFFEE, local_time(14, 30)),
                local_time(14, 31),
            ),
        ]
    }

    fn water_row() -> ItemRow {
        ItemRow {
            note: String::new(),
            line_id: testkit::line_id(SESSION, ids::WATER, local_time(14, 5)),
            name: String::from("Nước suối"),
            unit: String::from("Chai"),
            added_hm: String::from("14:05"),
            qty: 2,
            unit_price: 10_000,
            amount: 20_000,
        }
    }

    fn return_parts(op: Op) -> (Id, Id, i32, UtcMs) {
        match op {
            Op::ReturnItem(op) => (op.session_id, op.line_id, op.qty, op.at),
            other => panic!("expected a return, got {}", other.kind()),
        }
    }

    fn return_id(op: Op) -> Id {
        match op {
            Op::ReturnItem(op) => op.return_id,
            other => panic!("expected a return, got {}", other.kind()),
        }
    }

    #[test]
    fn a_running_table_lists_its_time_line_until_now_and_its_unreturned_items() {
        assert_eq!(
            rows_at(
                table_with_water_and_a_returned_coffee(),
                UtcMs(local_time(15, 4).0 + 30_000)
            ),
            ServiceRows {
                time_rows: vec![TimeRow {
                    segment_id: testkit::segment_id(SESSION, 1),
                    start_hm: String::from("14:00"),
                    end_hm: None,
                    quantity_text: String::from("SL 65 × 917"),
                    amount: 60_000,
                }],
                item_rows: vec![water_row()],
            }
        );
    }

    #[test]
    fn a_time_line_across_a_price_band_lists_each_price() {
        assert_eq!(
            rows_at(
                vec![
                    opened_at(11, 30),
                    testkit::stop_table(SESSION, 1, local_time(12, 20))
                ],
                local_time(13, 0)
            )
            .time_rows,
            vec![TimeRow {
                segment_id: testkit::segment_id(SESSION, 1),
                start_hm: String::from("11:30"),
                end_hm: Some(String::from("12:20")),
                quantity_text: String::from("SL 30 × 484 + 20 × 917"),
                amount: 33_000,
            }]
        );
    }

    #[test]
    fn a_table_opened_this_instant_has_a_zero_minute_line() {
        assert_eq!(
            rows_at(vec![opened_at(14, 0)], local_time(14, 0)).time_rows[0].quantity_text,
            "SL 0 phút"
        );
    }

    #[test]
    fn the_service_count_adds_time_lines_and_item_lines() {
        assert_eq!(
            rows_at(table_with_water_and_a_returned_coffee(), local_time(15, 0)).count(),
            2
        );
    }

    #[test]
    fn the_return_question_names_one_unit_of_the_item() {
        assert_eq!(describe_return(&water_row()), "Trả 1 Chai Nước suối?");
    }

    #[test]
    fn a_return_takes_back_one_unit_of_the_line() {
        assert_eq!(
            return_parts(build_return_op(
                &Id::from(SESSION),
                &Id::from("line-1"),
                local_time(15, 0)
            )),
            (Id::from(SESSION), Id::from("line-1"), 1, local_time(15, 0))
        );
    }

    #[test]
    fn each_return_gets_its_own_return_id() {
        let first = build_return_op(&Id::from(SESSION), &Id::from("line-1"), local_time(15, 0));
        let second = build_return_op(&Id::from(SESSION), &Id::from("line-1"), local_time(15, 0));
        assert_ne!(return_id(first), return_id(second));
    }

    fn session_after(ops: Vec<Op>) -> Session {
        state_after(ops).sessions[&Id::from(SESSION)].clone()
    }

    fn stopped_between_two_and_three() -> Session {
        session_after(vec![
            opened_at(14, 0),
            testkit::stop_table(SESSION, 1, local_time(15, 0)),
        ])
    }

    fn change_start_to(
        session: &Session,
        start_hm: &str,
        at: UtcMs,
    ) -> Result<Op, ChangeStartError> {
        build_change_start_op(
            session,
            &sample_catalog(),
            &testkit::segment_id(SESSION, 1),
            start_hm,
            at,
        )
    }

    fn new_start_after(
        session: &Session,
        start_hm: &str,
        at: UtcMs,
    ) -> Result<UtcMs, ChangeStartError> {
        change_start_to(session, start_hm, at).map(|op| match op {
            Op::ChangeStart(op) => op.new_start,
            other => panic!("expected a change of start, got {}", other.kind()),
        })
    }

    fn time_row(end_hm: Option<&str>) -> TimeRow {
        TimeRow {
            segment_id: testkit::segment_id(SESSION, 1),
            start_hm: String::from("14:00"),
            end_hm: end_hm.map(str::to_owned),
            quantity_text: String::new(),
            amount: 0,
        }
    }

    #[test]
    fn a_start_time_reads_hours_and_minutes() {
        assert_eq!(
            ["14:05", " 9:05 ", "00:00", "23:59"].map(parse_hm),
            [Some(845), Some(545), Some(0), Some(1_439)]
        );
    }

    #[test]
    fn text_that_is_not_a_time_of_day_is_refused() {
        assert_eq!(
            ["", "1400", "24:00", "12:60", "ab:cd", "12:", ":30", "-1:30"].map(parse_hm),
            [None; 8]
        );
    }

    #[test]
    fn the_new_start_keeps_the_local_date_of_the_line() {
        let session = session_after(vec![opened_at(14, 0)]);
        assert_eq!(
            new_start_after(&session, "13:30", local_time(15, 0)),
            Ok(local_time(13, 30))
        );
    }

    #[test]
    fn the_change_carries_the_session_the_line_and_the_moment_it_was_made() {
        let session = session_after(vec![opened_at(14, 0)]);
        assert_eq!(
            change_start_to(&session, "13:30", local_time(15, 0)),
            Ok(Op::ChangeStart(ChangeStart {
                session_id: Id::from(SESSION),
                segment_id: testkit::segment_id(SESSION, 1),
                new_start: local_time(13, 30),
                at: local_time(15, 0),
            }))
        );
    }

    #[test]
    fn a_stopped_line_can_start_any_time_before_its_end() {
        let session = stopped_between_two_and_three();
        assert_eq!(
            ["14:30", "15:00", "15:30"].map(|start_hm| new_start_after(
                &session,
                start_hm,
                local_time(16, 0)
            )),
            [
                Ok(local_time(14, 30)),
                Err(ChangeStartError::NotBeforeEnd),
                Err(ChangeStartError::NotBeforeEnd)
            ]
        );
    }

    #[test]
    fn a_running_line_cannot_start_at_or_after_the_present() {
        let session = session_after(vec![opened_at(14, 0)]);
        assert_eq!(
            [
                change_start_to(&session, "15:00", local_time(15, 0)),
                change_start_to(&session, "16:00", local_time(15, 0)),
            ],
            [
                Err(ChangeStartError::NotBeforeEnd),
                Err(ChangeStartError::NotBeforeEnd)
            ]
        );
    }

    #[test]
    fn an_unreadable_time_or_a_missing_or_deleted_line_changes_nothing() {
        let session = session_after(vec![opened_at(14, 0)]);
        let deleted = session_after(vec![
            opened_at(14, 0),
            build_delete_segment_op(
                &Id::from(SESSION),
                &testkit::segment_id(SESSION, 1),
                local_time(14, 30),
            ),
        ]);
        assert_eq!(
            [
                change_start_to(&session, "later", local_time(15, 0)),
                build_change_start_op(
                    &session,
                    &sample_catalog(),
                    &Id::from("seg-gone"),
                    "13:30",
                    local_time(15, 0),
                ),
                change_start_to(&deleted, "13:30", local_time(15, 0)),
            ],
            [
                Err(ChangeStartError::InvalidTime),
                Err(ChangeStartError::MissingLine),
                Err(ChangeStartError::MissingLine)
            ]
        );
    }

    #[test]
    fn each_error_explains_itself_in_vietnamese() {
        assert_eq!(
            [
                ChangeStartError::InvalidTime,
                ChangeStartError::MissingLine,
                ChangeStartError::NotBeforeEnd
            ]
            .map(ChangeStartError::message),
            [
                "Giờ không hợp lệ, nhập theo dạng hh:mm",
                "Không tìm thấy dòng giờ này",
                "Giờ bắt đầu phải sớm hơn giờ kết thúc (hoặc giờ hiện tại)"
            ]
        );
    }

    #[test]
    fn a_deleted_time_line_leaves_the_list() {
        assert_eq!(
            rows_at(
                vec![
                    opened_at(14, 0),
                    build_delete_segment_op(
                        &Id::from(SESSION),
                        &testkit::segment_id(SESSION, 1),
                        local_time(14, 30),
                    ),
                ],
                local_time(15, 0)
            )
            .time_rows,
            Vec::new()
        );
    }

    #[test]
    fn deleting_a_line_names_the_session_the_line_and_the_moment() {
        assert_eq!(
            build_delete_segment_op(
                &Id::from(SESSION),
                &testkit::segment_id(SESSION, 1),
                local_time(15, 0)
            ),
            Op::DeleteSegment(DeleteSegment {
                session_id: Id::from(SESSION),
                segment_id: testkit::segment_id(SESSION, 1),
                at: local_time(15, 0),
            })
        );
    }

    #[test]
    fn the_deletion_question_warns_when_the_table_is_still_running() {
        assert_eq!(
            [time_row(Some("15:00")), time_row(None)].map(|row| describe_segment_deletion(&row)),
            [
                "Xóa dòng tiền giờ bắt đầu 14:00?",
                "Xóa dòng tiền giờ bắt đầu 14:00?\nBàn đang chạy sẽ dừng lại."
            ]
        );
    }
}
