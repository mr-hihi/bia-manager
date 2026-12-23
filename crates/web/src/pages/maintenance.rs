use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::maintenance::{
    MAX_CLOTH_ALERT_HOURS, MIN_CLOTH_ALERT_HOURS, MaintenanceReport, TableWear, ThresholdForm,
};
use bia_core::money::format_vnd;
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::IgnoredAny;

use crate::api::use_api;
use crate::components::admin_form::parse_whole_vnd;
use crate::components::load_state::render_load_state;
use crate::sync::use_sync;
use crate::ui::{ConfirmDialog, DataTable, Field, RequirePerm, ToastKind, use_toast};

const HEADERS: [&str; 5] = [
    "Bàn",
    "Giờ đã chơi / ngưỡng",
    "Lần thay nỉ gần nhất",
    "Tình trạng",
    "Thao tác",
];
const THRESHOLD_LABEL: &str = "Số giờ nhắc thay nỉ";
const NEVER_CHANGED: &str = "Chưa từng thay";
const STATUS_DUE: &str = "Cần thay nỉ";
const STATUS_OK: &str = "Bình thường";

#[derive(Clone, Debug, PartialEq, Eq)]
struct WearRow {
    table_id: Id,
    table_name: String,
    played: String,
    last_changed: String,
    is_due: bool,
}

fn parse_threshold(text: &str) -> Result<u32, String> {
    let hours = parse_whole_vnd(THRESHOLD_LABEL, text)?;
    u32::try_from(hours)
        .ok()
        .filter(|hours| (MIN_CLOTH_ALERT_HOURS..=MAX_CLOTH_ALERT_HOURS).contains(hours))
        .ok_or_else(|| {
            format!(
                "{THRESHOLD_LABEL} phải từ {} đến {}",
                format_vnd(i64::from(MIN_CLOTH_ALERT_HOURS)),
                format_vnd(i64::from(MAX_CLOTH_ALERT_HOURS))
            )
        })
}

fn describe_played(wear: &TableWear, threshold_hours: u32) -> String {
    format!(
        "{} / {} giờ",
        wear.describe_played_hours(),
        format_vnd(i64::from(threshold_hours))
    )
}

fn describe_last_change(last_changed: Option<UtcMs>, clock: &LocalClock) -> String {
    last_changed.map_or_else(
        || NEVER_CHANGED.to_owned(),
        |at| clock.describe_date_time(at),
    )
}

fn describe_change_question(row: &WearRow) -> String {
    format!(
        "Xác nhận đã thay nỉ {}?\nGiờ đã chơi của bàn sẽ tính lại từ bây giờ.",
        row.table_name
    )
}

fn build_wear_rows(report: &MaintenanceReport, clock: &LocalClock) -> Vec<WearRow> {
    let mut tables: Vec<&TableWear> = report.tables.iter().collect();
    tables.sort_by_key(|wear| wear.table.sort);
    tables
        .into_iter()
        .map(|wear| WearRow {
            table_id: wear.table.id.clone(),
            table_name: wear.table.name.clone(),
            played: describe_played(wear, report.threshold_hours),
            last_changed: describe_last_change(wear.last_changed, clock),
            is_due: wear.is_due(report.threshold_hours),
        })
        .collect()
}

#[component]
pub fn MaintenancePage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_BAN>
            <Maintenance />
        </RequirePerm>
    }
}

#[component]
fn Maintenance() -> impl IntoView {
    let api = use_api();
    let report = LocalResource::new(move || async move {
        api.get::<MaintenanceReport>(paths::ADMIN_MAINTENANCE).await
    });
    let reload = Callback::new(move |()| report.refetch());
    view! {
        <section class="maintenance-page">
            <header class="page-header">
                <h1>"Bảo trì nỉ"</h1>
            </header>
            {move || {
                render_load_state(
                    report.get(),
                    "Không tải được dữ liệu bảo trì nỉ",
                    |report| view! { <MaintenanceBoard report reload /> }.into_any(),
                )
            }}
        </section>
    }
}

#[component]
fn MaintenanceBoard(report: MaintenanceReport, reload: Callback<()>) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
    let rows = build_wear_rows(&report, &clock);
    let hours_text = RwSignal::new(report.threshold_hours.to_string());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let selected = RwSignal::new(None::<WearRow>);
    let is_confirm_open = RwSignal::new(false);
    let confirm_message = Signal::derive(move || {
        selected.with(|row| {
            row.as_ref()
                .map(describe_change_question)
                .unwrap_or_default()
        })
    });
    let confirm_change = Callback::new(move |()| {
        let Some(row) = selected.get_untracked() else {
            return;
        };
        spawn_local(async move {
            let path = fill_path_id(paths::ADMIN_MAINTENANCE_CHANGED, &row.table_id);
            match api.post::<_, IgnoredAny>(&path, &()).await {
                Ok(_) => {
                    toast.show(
                        format!("Đã ghi nhận thay nỉ {}", row.table_name),
                        ToastKind::Success,
                    );
                    reload.run(());
                }
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
        });
    });
    let submit_threshold = move |event: SubmitEvent| {
        event.prevent_default();
        let hours = match parse_threshold(&hours_text.get_untracked()) {
            Ok(hours) => hours,
            Err(problem) => return error_message.set(Some(problem)),
        };
        error_message.set(None);
        is_saving.set(true);
        spawn_local(async move {
            match api
                .put::<_, ThresholdForm>(
                    paths::ADMIN_MAINTENANCE_THRESHOLD,
                    &ThresholdForm { hours },
                )
                .await
            {
                Ok(_) => {
                    toast.show(
                        String::from("Đã lưu số giờ nhắc thay nỉ"),
                        ToastKind::Success,
                    );
                    reload.run(());
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    let body = if rows.is_empty() {
        view! { <p class="empty-state">"Chưa có bàn nào đang bật"</p> }.into_any()
    } else {
        let lines = rows
            .into_iter()
            .map(|row| view! { <WearLine row selected is_confirm_open /> })
            .collect_view();
        view! { <DataTable headers=HEADERS.to_vec()>{lines}</DataTable> }.into_any()
    };
    view! {
        <form class="threshold-form" novalidate on:submit=submit_threshold>
            <Field label=THRESHOLD_LABEL>
                <input
                    type="text"
                    inputmode="numeric"
                    name="threshold_hours"
                    bind:value=hours_text
                />
            </Field>
            <button
                type="submit"
                class="button button-primary"
                disabled=move || is_saving.get()
            >
                "Lưu"
            </button>
        </form>
        {move || {
            error_message
                .get()
                .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
        }}
        {body}
        <ConfirmDialog open=is_confirm_open message=confirm_message on_confirm=confirm_change />
    }
}

#[component]
fn WearLine(
    row: WearRow,
    selected: RwSignal<Option<WearRow>>,
    is_confirm_open: RwSignal<bool>,
) -> impl IntoView {
    let WearRow {
        table_name,
        played,
        last_changed,
        is_due,
        ..
    } = row.clone();
    let status = if is_due {
        view! { <span class="badge badge-danger">{STATUS_DUE}</span> }.into_any()
    } else {
        view! { <span>{STATUS_OK}</span> }.into_any()
    };
    view! {
        <tr class:is-due=is_due>
            <td>{table_name}</td>
            <td>{played}</td>
            <td>{last_changed}</td>
            <td>{status}</td>
            <td>
                <button
                    type="button"
                    class="button"
                    on:click=move |_| {
                        selected.set(Some(row.clone()));
                        is_confirm_open.set(true);
                    }
                >
                    "Đã thay nỉ"
                </button>
            </td>
        </tr>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::Table;

    use super::*;

    fn wear(id: &str, sort: i32, played_minutes: i64, last_changed: Option<UtcMs>) -> TableWear {
        TableWear {
            table: Table {
                id: Id::from(id),
                name: format!("Bàn {id}"),
                type_id: Id::from("pool"),
                price_per_minute: 917,
                color: String::from("#2F8F9D"),
                active: true,
                sort,
            },
            played_minutes,
            last_changed,
        }
    }

    #[test]
    fn rows_follow_table_order_and_flag_the_tables_past_the_threshold() {
        let clock = LocalClock::default();
        let report = MaintenanceReport {
            threshold_hours: 1_000,
            tables: vec![
                wear("t-2", 2, 90, Some(UtcMs(1_800_000_000_000))),
                wear("t-1", 1, 60_000, None),
            ],
        };
        let rows = build_wear_rows(&report, &clock);
        assert_eq!(
            rows,
            vec![
                WearRow {
                    table_id: Id::from("t-1"),
                    table_name: String::from("Bàn t-1"),
                    played: String::from("1000.0 / 1.000 giờ"),
                    last_changed: String::from("Chưa từng thay"),
                    is_due: true,
                },
                WearRow {
                    table_id: Id::from("t-2"),
                    table_name: String::from("Bàn t-2"),
                    played: String::from("1.5 / 1.000 giờ"),
                    last_changed: clock.describe_date_time(UtcMs(1_800_000_000_000)),
                    is_due: false,
                },
            ]
        );
    }

    #[test]
    fn the_threshold_is_a_whole_number_of_hours_within_the_server_limits() {
        assert_eq!(
            ["1", " 1.000 ", "100000", "0", "100001", "", "abc"].map(parse_threshold),
            [
                Ok(1),
                Ok(1_000),
                Ok(100_000),
                Err(String::from("Số giờ nhắc thay nỉ phải từ 1 đến 100.000")),
                Err(String::from("Số giờ nhắc thay nỉ phải từ 1 đến 100.000")),
                Err(String::from("Vui lòng nhập số giờ nhắc thay nỉ")),
                Err(String::from("Số giờ nhắc thay nỉ không hợp lệ")),
            ]
        );
    }

    #[test]
    fn the_confirm_question_names_the_table() {
        let row = WearRow {
            table_id: Id::from("t-1"),
            table_name: String::from("Bàn 1"),
            played: String::new(),
            last_changed: String::new(),
            is_due: false,
        };
        assert_eq!(
            describe_change_question(&row),
            "Xác nhận đã thay nỉ Bàn 1?\nGiờ đã chơi của bàn sẽ tính lại từ bây giờ."
        );
    }
}
