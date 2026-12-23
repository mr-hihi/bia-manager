use bia_core::clock::LocalClock;
use bia_core::ids::Id;
use bia_core::inventory::{
    CountForm, CountLine, Stocktake, StocktakeHead, StocktakeLine, StocktakeStatus, StocktakeTally,
    describe_qty, format_qty_field, parse_qty, tally_stocktake,
};
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::IgnoredAny;

use crate::api::{ApiClient, ApiError, use_api, use_auth};
use crate::components::load_state::{
    OFFLINE_INVENTORY_TEXT, OnlineOnly, ServerOnlyNote, derive_is_server_unreachable,
    render_online_state,
};
use crate::components::report_cards::ReloadBar;
use crate::sync::use_sync;
use crate::ui::{ConfirmDialog, DataTable, RequirePerm, Sheet, ToastKind, use_toast};

const HEAD_HEADERS: [&str; 8] = [
    "Mã phiếu",
    "Thời gian tạo",
    "Trạng thái",
    "Mặt hàng",
    "Thiếu",
    "Thừa",
    "Người tạo",
    "",
];
const LINE_HEADERS: [&str; 5] = ["Mặt hàng", "Đơn vị", "Tồn hệ thống", "Số đếm", "Lệch"];
const NO_STOCKTAKES_TEXT: &str = "Chưa có phiếu kiểm kho nào";
const NOT_COUNTED_TEXT: &str = "—";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SheetAction {
    Save,
    Apply,
    SaveAndApply,
    Cancel,
}

impl SheetAction {
    fn is_saving_counts(self) -> bool {
        matches!(self, SheetAction::Save | SheetAction::SaveAndApply)
    }

    fn pick_step_path(self) -> Option<&'static str> {
        match self {
            SheetAction::Save => None,
            SheetAction::Apply | SheetAction::SaveAndApply => {
                Some(paths::INVENTORY_STOCKTAKE_APPLY)
            }
            SheetAction::Cancel => Some(paths::INVENTORY_STOCKTAKE_CANCEL),
        }
    }

    fn is_final(self) -> bool {
        self != SheetAction::Save
    }

    fn describe_done(self, code: &str) -> String {
        match self {
            SheetAction::Save => format!("Đã lưu số đếm phiếu {code}"),
            SheetAction::Apply | SheetAction::SaveAndApply => {
                format!("Đã áp dụng phiếu kiểm kho {code}")
            }
            SheetAction::Cancel => format!("Đã hủy phiếu kiểm kho {code}"),
        }
    }
}

pub fn describe_stocktake_cells(head: &StocktakeHead, clock: &LocalClock) -> Vec<String> {
    vec![
        head.code.clone(),
        clock.describe_date_time(head.created_at),
        head.status.label().to_owned(),
        head.total_items.to_string(),
        describe_qty(head.total_short),
        describe_qty(head.total_over),
        head.created_by.clone(),
    ]
}

pub fn describe_stocktake_head(head: &StocktakeHead, clock: &LocalClock) -> String {
    let mut text = format!(
        "{} · {} · {} · {}",
        head.code,
        head.status.label(),
        clock.describe_date_time(head.created_at),
        head.created_by
    );
    if let (Some(applied_at), Some(applied_by)) = (head.applied_at, head.applied_by.as_ref()) {
        text.push_str(&format!(
            " · Áp dụng {} bởi {applied_by}",
            clock.describe_date_time(applied_at)
        ));
    }
    text
}

pub fn describe_stocktake_tally(tally: &StocktakeTally) -> String {
    format!(
        "Đã đếm {} mặt hàng | Thiếu {} | Thừa {}",
        tally.items,
        describe_qty(tally.short),
        describe_qty(tally.over)
    )
}

pub fn describe_diff(line: &StocktakeLine) -> String {
    match line.counted_qty {
        None => NOT_COUNTED_TEXT.to_owned(),
        Some(_) if line.diff > 0.0 => format!("+{}", describe_qty(line.diff)),
        Some(_) => describe_qty(line.diff),
    }
}

pub fn is_short(line: &StocktakeLine) -> bool {
    line.counted_qty.is_some() && line.diff < 0.0
}

pub fn pick_typed_count(text: &str, previous: Option<f64>) -> Option<f64> {
    if text.trim().is_empty() {
        return None;
    }
    parse_qty(text).or(previous)
}

pub fn build_count_form(lines: &[StocktakeLine]) -> CountForm {
    CountForm {
        lines: lines
            .iter()
            .filter_map(|line| {
                line.counted_qty.map(|counted_qty| CountLine {
                    product_id: line.product_id.clone(),
                    counted_qty,
                })
            })
            .collect(),
    }
}

pub fn describe_apply_question(code: &str, tally: &StocktakeTally) -> String {
    format!(
        "Áp dụng phiếu kiểm kho {code}?\nTồn kho của {} mặt hàng đã đếm sẽ được điều chỉnh theo số đếm (thiếu {}, thừa {}). Món chưa đếm giữ nguyên.",
        tally.items,
        describe_qty(tally.short),
        describe_qty(tally.over)
    )
}

pub fn describe_cancel_question(code: &str) -> String {
    format!("Hủy phiếu kiểm kho {code}?\nSố đếm đã nhập sẽ không được áp dụng vào tồn kho.")
}

fn pick_open_label(status: StocktakeStatus) -> &'static str {
    match status {
        StocktakeStatus::Draft => "Mở",
        StocktakeStatus::Applied | StocktakeStatus::Cancelled => "Xem",
    }
}

async fn run_sheet_action(
    api: ApiClient,
    id: &Id,
    action: SheetAction,
    counts: Option<CountForm>,
) -> Result<(), ApiError> {
    if let Some(form) = counts {
        api.put::<_, IgnoredAny>(&fill_path_id(paths::INVENTORY_STOCKTAKE, id), &form)
            .await?;
    }
    if let Some(template) = action.pick_step_path() {
        api.post::<_, IgnoredAny>(&fill_path_id(template, id), &())
            .await?;
    }
    Ok(())
}

#[component]
pub fn StocktakesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::HANGHOA_KIEMKHO_XEM>
            <section class="stocktakes-page">
                <header class="page-header">
                    <h1>"Kiểm kho"</h1>
                </header>
                <OnlineOnly text=OFFLINE_INVENTORY_TEXT>
                    <StocktakesView />
                </OnlineOnly>
            </section>
        </RequirePerm>
    }
}

#[component]
fn StocktakesView() -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let heads = LocalResource::new(move || async move {
        api.get::<Vec<StocktakeHead>>(paths::INVENTORY_STOCKTAKES)
            .await
    });
    let reload = Callback::new(move |()| heads.refetch());
    let is_unreachable = derive_is_server_unreachable(heads);
    let selected = RwSignal::new(None::<Id>);
    let is_sheet_open = RwSignal::new(false);
    let is_creating = RwSignal::new(false);
    Effect::new(move |_| {
        if !is_sheet_open.get() {
            selected.set(None);
        }
    });
    let open_sheet = Callback::new(move |id: Id| {
        selected.set(Some(id));
        is_sheet_open.set(true);
    });
    let create_sheet = move |_| {
        is_creating.set(true);
        spawn_local(async move {
            let created = api
                .post::<_, Stocktake>(paths::INVENTORY_STOCKTAKES, &())
                .await;
            is_creating.set(false);
            match created {
                Ok(sheet) => {
                    toast.show(
                        format!("Đã tạo phiếu kiểm kho {}", sheet.head.code),
                        ToastKind::Success,
                    );
                    reload.run(());
                    open_sheet.run(sheet.head.id);
                }
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
        });
    };
    view! {
        <div class="section-toolbar">
            <Show when=move || auth.can(perm::HANGHOA_KIEMKHO_TAO)>
                <button
                    type="button"
                    class="button button-primary"
                    disabled=move || is_creating.get() || is_unreachable.get()
                    on:click=create_sheet
                >
                    "Tạo phiếu kiểm kho"
                </button>
            </Show>
            <ServerOnlyNote is_unreachable />
        </div>
        <ReloadBar on_reload=reload />
        {move || {
            render_online_state(
                OFFLINE_INVENTORY_TEXT,
                heads.get(),
                "Không tải được danh sách phiếu kiểm kho",
                |loaded| view! { <StocktakeTable heads=loaded open_sheet /> }.into_any(),
            )
        }}
        <Sheet open=is_sheet_open title="Phiếu kiểm kho">
            <StocktakeEditor selected open=is_sheet_open on_changed=reload />
        </Sheet>
    }
}

#[component]
fn StocktakeTable(heads: Vec<StocktakeHead>, open_sheet: Callback<Id>) -> impl IntoView {
    let sync = use_sync();
    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
    let is_empty = heads.is_empty();
    let rows = heads
        .into_iter()
        .map(|head| {
            let cells = describe_stocktake_cells(&head, &clock)
                .into_iter()
                .map(|cell| view! { <td>{cell}</td> })
                .collect_view();
            let label = pick_open_label(head.status);
            let id = head.id;
            view! {
                <tr>
                    {cells} <td>
                        <button
                            type="button"
                            class="button"
                            on:click=move |_| open_sheet.run(id.clone())
                        >
                            {label}
                        </button>
                    </td>
                </tr>
            }
        })
        .collect_view();
    if is_empty {
        view! { <p class="empty-state">{NO_STOCKTAKES_TEXT}</p> }.into_any()
    } else {
        view! { <DataTable headers=HEAD_HEADERS.to_vec()>{rows}</DataTable> }.into_any()
    }
}

#[component]
fn StocktakeEditor(
    selected: RwSignal<Option<Id>>,
    open: RwSignal<bool>,
    on_changed: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let sheet = LocalResource::new(move || {
        let id = selected.get();
        async move {
            match id {
                Some(id) => api
                    .get::<Stocktake>(&fill_path_id(paths::INVENTORY_STOCKTAKE, &id))
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    move || {
        render_online_state(
            OFFLINE_INVENTORY_TEXT,
            sheet.get(),
            "Không tải được phiếu kiểm kho",
            |loaded| match loaded {
                Some(sheet) => view! { <CountSheet sheet open on_changed /> }.into_any(),
                None => ().into_any(),
            },
        )
    }
}

#[component]
fn CountSheet(sheet: Stocktake, open: RwSignal<bool>, on_changed: Callback<()>) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let sync = use_sync();
    let toast = use_toast();
    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
    let Stocktake { head, lines } = sheet;
    let summary = describe_stocktake_head(&head, &clock);
    let line_count = lines.len();
    let lines = RwSignal::new(lines);
    let tally = Memo::new(move |_| lines.with(|lines| tally_stocktake(lines)));
    let error_message = RwSignal::new(None::<String>);
    let is_busy = RwSignal::new(false);
    let is_apply_open = RwSignal::new(false);
    let is_cancel_open = RwSignal::new(false);
    let is_draft = head.status == StocktakeStatus::Draft;
    let can_count = Signal::derive(move || is_draft && auth.can(perm::HANGHOA_KIEMKHO_TAO));
    let can_apply = Signal::derive(move || is_draft && auth.can(perm::HANGHOA_KIEMKHO_DIEUCHINH));
    let can_cancel = Signal::derive(move || {
        is_draft
            && (auth.can(perm::HANGHOA_KIEMKHO_TAO) || auth.can(perm::HANGHOA_KIEMKHO_DIEUCHINH))
    });
    let sheet_id = head.id;
    let sheet_code = head.code;
    let run_action = Callback::new({
        let sheet_code = sheet_code.clone();
        move |action: SheetAction| {
            let counts = action
                .is_saving_counts()
                .then(|| lines.with_untracked(|lines| build_count_form(lines)));
            if let Some(problem) = counts.as_ref().and_then(CountForm::describe_problem) {
                error_message.set(Some(problem));
                return;
            }
            error_message.set(None);
            is_busy.set(true);
            let id = sheet_id.clone();
            let code = sheet_code.clone();
            spawn_local(async move {
                let outcome = run_sheet_action(api, &id, action, counts).await;
                is_busy.set(false);
                match outcome {
                    Ok(()) => {
                        toast.show(action.describe_done(&code), ToastKind::Success);
                        if action.is_final() {
                            open.set(false);
                        }
                        on_changed.run(());
                    }
                    Err(error) => error_message.set(Some(error.to_string())),
                }
            });
        }
    });
    let apply_action = move || {
        if can_count.get_untracked() {
            SheetAction::SaveAndApply
        } else {
            SheetAction::Apply
        }
    };
    let apply_question = {
        let sheet_code = sheet_code.clone();
        Signal::derive(move || describe_apply_question(&sheet_code, &tally.get()))
    };
    let cancel_question = Signal::stored(describe_cancel_question(&sheet_code));
    let rows = (0..line_count)
        .map(|index| view! { <CountRow lines index can_count /> })
        .collect_view();
    view! {
        <div class="count-sheet">
            <p class="report-summary">{summary}</p>
            <p class="report-summary">{move || describe_stocktake_tally(&tally.get())}</p>
            <DataTable headers=LINE_HEADERS.to_vec()>{rows}</DataTable>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <div class="row-actions">
                <Show when=move || can_count.get()>
                    <button
                        type="button"
                        class="button"
                        disabled=move || is_busy.get()
                        on:click=move |_| run_action.run(SheetAction::Save)
                    >
                        "Lưu số đếm"
                    </button>
                </Show>
                <Show when=move || can_apply.get()>
                    <button
                        type="button"
                        class="button button-primary"
                        disabled=move || is_busy.get()
                        on:click=move |_| is_apply_open.set(true)
                    >
                        "Áp dụng"
                    </button>
                </Show>
                <Show when=move || can_cancel.get()>
                    <button
                        type="button"
                        class="button"
                        disabled=move || is_busy.get()
                        on:click=move |_| is_cancel_open.set(true)
                    >
                        "Hủy phiếu"
                    </button>
                </Show>
            </div>
            <ConfirmDialog
                open=is_apply_open
                message=apply_question
                on_confirm=Callback::new(move |()| run_action.run(apply_action()))
            />
            <ConfirmDialog
                open=is_cancel_open
                message=cancel_question
                on_confirm=Callback::new(move |()| run_action.run(SheetAction::Cancel))
            />
        </div>
    }
}

#[component]
fn CountRow(
    lines: RwSignal<Vec<StocktakeLine>>,
    index: usize,
    can_count: Signal<bool>,
) -> impl IntoView {
    let fixed = lines.with_untracked(|lines| lines.get(index).cloned());
    let (name, unit, system_qty) = fixed
        .map(|line| (line.name, line.unit, describe_qty(line.system_qty)))
        .unwrap_or_default();
    let read_counted = move || {
        lines.with(|lines| {
            lines
                .get(index)
                .and_then(|line| line.counted_qty)
                .map(format_qty_field)
                .unwrap_or_default()
        })
    };
    let read_diff = move || {
        lines.with(|lines| {
            lines
                .get(index)
                .map(describe_diff)
                .unwrap_or_else(|| NOT_COUNTED_TEXT.to_owned())
        })
    };
    let is_row_short = move || lines.with(|lines| lines.get(index).is_some_and(is_short));
    let change_count = move |event| {
        let typed = event_target_value(&event);
        lines.update(|lines| {
            if let Some(line) = lines.get_mut(index) {
                line.set_count(pick_typed_count(&typed, line.counted_qty));
            }
        });
    };
    view! {
        <tr class:is-due=is_row_short>
            <td>{name}</td>
            <td>{unit}</td>
            <td class="num">{system_qty}</td>
            <td>
                <input
                    type="text"
                    inputmode="decimal"
                    name="counted_qty"
                    aria-label="Số đếm"
                    disabled=move || !can_count.get()
                    prop:value=read_counted
                    on:change=change_count
                />
            </td>
            <td class="num">{read_diff}</td>
        </tr>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::local_time;

    use super::*;

    fn line(system_qty: f64, counted_qty: Option<f64>) -> StocktakeLine {
        let mut line = StocktakeLine {
            product_id: Id::from("prd-1"),
            name: String::from("Nước suối"),
            unit: String::from("Chai"),
            system_qty,
            counted_qty: None,
            diff: 0.0,
        };
        line.set_count(counted_qty);
        line
    }

    fn head(status: StocktakeStatus) -> StocktakeHead {
        StocktakeHead {
            id: Id::from("kk-1"),
            code: String::from("KK-20261212-001"),
            status,
            period_start: None,
            period_end: local_time(14, 20),
            created_by: String::from("Chủ quán"),
            created_at: local_time(14, 20),
            applied_at: None,
            applied_by: None,
            total_items: 12,
            total_short: 4.5,
            total_over: 1.0,
        }
    }

    #[test]
    fn a_stocktake_row_reads_the_code_time_status_items_short_over_and_creator() {
        let cells = describe_stocktake_cells(&head(StocktakeStatus::Draft), &LocalClock::default());
        assert_eq!(
            cells,
            [
                "KK-20261212-001",
                "12/12/2026 14:20",
                "Nháp",
                "12",
                "4,5",
                "1",
                "Chủ quán"
            ]
            .map(str::to_owned)
        );
        assert_eq!(cells.len() + 1, HEAD_HEADERS.len());
    }

    #[test]
    fn the_sheet_heading_adds_who_applied_it_only_once_it_is_applied() {
        let clock = LocalClock::default();
        let applied = StocktakeHead {
            applied_at: Some(local_time(16, 5)),
            applied_by: Some(String::from("Giám đốc")),
            ..head(StocktakeStatus::Applied)
        };
        assert_eq!(
            [
                describe_stocktake_head(&head(StocktakeStatus::Draft), &clock),
                describe_stocktake_head(&applied, &clock),
            ],
            [
                "KK-20261212-001 · Nháp · 12/12/2026 14:20 · Chủ quán",
                "KK-20261212-001 · Đã áp dụng · 12/12/2026 14:20 · Chủ quán · Áp dụng 12/12/2026 16:05 bởi Giám đốc",
            ]
        );
    }

    #[test]
    fn the_tally_line_reads_the_counted_items_and_the_short_and_over_quantities() {
        assert_eq!(
            describe_stocktake_tally(&tally_stocktake(&[
                line(10.0, Some(7.5)),
                line(4.0, Some(6.0)),
                line(9.0, None),
            ])),
            "Đã đếm 2 mặt hàng | Thiếu 2,5 | Thừa 2"
        );
    }

    #[test]
    fn the_difference_is_a_dash_until_counted_and_signed_after() {
        assert_eq!(
            [
                line(10.0, None),
                line(10.0, Some(12.0)),
                line(10.0, Some(7.5)),
                line(10.0, Some(10.0)),
            ]
            .iter()
            .map(describe_diff)
            .collect::<Vec<_>>(),
            ["—", "+2", "-2,5", "0"]
        );
    }

    #[test]
    fn only_a_counted_line_below_its_system_quantity_is_short() {
        assert_eq!(
            [
                line(10.0, None),
                line(10.0, Some(9.0)),
                line(10.0, Some(10.0)),
                line(10.0, Some(11.0)),
            ]
            .iter()
            .map(is_short)
            .collect::<Vec<_>>(),
            [false, true, false, false]
        );
    }

    #[test]
    fn a_typed_count_takes_the_comma_or_dot_clears_when_empty_and_keeps_the_old_value_on_nonsense()
    {
        assert_eq!(
            [
                pick_typed_count("2,5", Some(1.0)),
                pick_typed_count(" 3.25 ", None),
                pick_typed_count("   ", Some(1.0)),
                pick_typed_count("abc", Some(1.0)),
                pick_typed_count("abc", None),
            ],
            [Some(2.5), Some(3.25), None, Some(1.0), None]
        );
    }

    #[test]
    fn the_count_form_sends_only_the_counted_lines() {
        let mut lines = vec![line(10.0, Some(7.5)), line(4.0, None)];
        lines[1].product_id = Id::from("prd-2");
        assert_eq!(
            build_count_form(&lines),
            CountForm {
                lines: vec![CountLine {
                    product_id: Id::from("prd-1"),
                    counted_qty: 7.5
                }]
            }
        );
    }

    #[test]
    fn the_apply_question_names_the_sheet_and_the_adjustment() {
        let tally = StocktakeTally {
            items: 3,
            short: 2.5,
            over: 0.0,
        };
        assert_eq!(
            describe_apply_question("KK-20261212-001", &tally),
            "Áp dụng phiếu kiểm kho KK-20261212-001?\nTồn kho của 3 mặt hàng đã đếm sẽ được điều chỉnh theo số đếm (thiếu 2,5, thừa 0). Món chưa đếm giữ nguyên."
        );
        assert_eq!(
            describe_cancel_question("KK-20261212-001"),
            "Hủy phiếu kiểm kho KK-20261212-001?\nSố đếm đã nhập sẽ không được áp dụng vào tồn kho."
        );
    }

    #[test]
    fn each_action_knows_whether_it_saves_the_counts_which_step_it_posts_and_what_it_reports() {
        let actions = [
            SheetAction::Save,
            SheetAction::Apply,
            SheetAction::SaveAndApply,
            SheetAction::Cancel,
        ];
        assert_eq!(
            actions.map(|action| (
                action.is_saving_counts(),
                action.pick_step_path(),
                action.is_final()
            )),
            [
                (true, None, false),
                (false, Some("/api/inventory/stocktakes/{id}/apply"), true),
                (true, Some("/api/inventory/stocktakes/{id}/apply"), true),
                (false, Some("/api/inventory/stocktakes/{id}/cancel"), true),
            ]
        );
        assert_eq!(
            actions.map(|action| action.describe_done("KK-1")),
            [
                "Đã lưu số đếm phiếu KK-1",
                "Đã áp dụng phiếu kiểm kho KK-1",
                "Đã áp dụng phiếu kiểm kho KK-1",
                "Đã hủy phiếu kiểm kho KK-1",
            ]
        );
    }

    #[test]
    fn a_draft_opens_for_counting_and_a_closed_sheet_only_for_viewing() {
        assert_eq!(
            [
                StocktakeStatus::Draft,
                StocktakeStatus::Applied,
                StocktakeStatus::Cancelled
            ]
            .map(pick_open_label),
            ["Mở", "Xem", "Xem"]
        );
    }
}
