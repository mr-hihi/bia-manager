use bia_core::audit::{ACTIONS, AuditFilter, AuditRow, describe_action};
use bia_core::clock::LocalClock;
use bia_core::list::Page;
use bia_core::perm;
use bia_core::sync::paths;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::load_state::render_load_state;
use crate::components::pager::Pager;
use crate::components::period_filter::{PeriodBounds, PeriodChoice, PeriodFilter, PeriodInput};
use crate::sync::use_sync;
use crate::ui::{
    ChangeInput, ChipOption, ChoiceSelect, Field, RequirePerm, build_choice_options,
    pick_chosen_id, render_table,
};

const HEADERS: [&str; 5] = ["Hành động", "Giờ", "Người thực hiện", "Mô tả", "Nguồn"];
const NO_VALUE: &str = "—";
const NO_RESULT: &str = "Không có dòng nhật ký nào";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct AuditFilterValues {
    action: String,
    staff: String,
    keyword: String,
}

fn build_audit_filter(bounds: PeriodBounds, values: &AuditFilterValues) -> AuditFilter {
    let keyword = values.keyword.trim();
    AuditFilter {
        from: bounds.from,
        to: bounds.to,
        action: (!values.action.is_empty()).then(|| values.action.clone()),
        staff: pick_chosen_id(&values.staff),
        q: (!keyword.is_empty()).then(|| keyword.to_owned()),
        page: 1,
    }
}

fn list_action_options() -> Vec<ChipOption> {
    ACTIONS
        .iter()
        .map(|info| ChipOption {
            key: info.code.to_owned(),
            label: info.label.to_owned(),
            count: None,
        })
        .collect()
}

fn describe_person(row: &AuditRow) -> String {
    match (&row.staff_name, &row.role_name) {
        (Some(name), Some(role)) => format!("{name} ({role})"),
        (Some(name), None) => name.clone(),
        (None, _) => NO_VALUE.to_owned(),
    }
}

fn row_to_cells(row: &AuditRow, clock: &LocalClock) -> Vec<String> {
    vec![
        describe_action(&row.action).to_owned(),
        clock.describe_date_time(row.at),
        describe_person(row),
        row.description.clone(),
        row.source.clone(),
    ]
}

#[derive(Clone, Copy)]
struct AuditInputs {
    period: PeriodInput,
    action: RwSignal<String>,
    staff: RwSignal<String>,
    keyword: RwSignal<String>,
}

impl AuditInputs {
    fn new() -> AuditInputs {
        AuditInputs {
            period: PeriodInput::new(PeriodChoice::Today),
            action: RwSignal::new(String::new()),
            staff: RwSignal::new(String::new()),
            keyword: RwSignal::new(String::new()),
        }
    }

    fn values(&self) -> AuditFilterValues {
        AuditFilterValues {
            action: self.action.get(),
            staff: self.staff.get(),
            keyword: self.keyword.get(),
        }
    }
}

#[component]
pub fn AuditPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::HETHONG_LOG_XEM>
            <Audit />
        </RequirePerm>
    }
}

#[component]
fn Audit() -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let inputs = AuditInputs::new();
    let page = RwSignal::new(1_u32);
    let filter = Memo::new(move |_| {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        let bounds = inputs.period.bounds(&clock, sync.now());
        build_audit_filter(bounds, &inputs.values())
    });
    Effect::watch(move || filter.get(), move |_, _, _| page.set(1), false);
    let log = LocalResource::new(move || {
        let path = format!(
            "{}{}",
            paths::AUDIT,
            AuditFilter {
                page: page.get(),
                ..filter.get()
            }
            .to_query()
        );
        async move { api.get::<Page<AuditRow>>(&path).await }
    });
    let staff_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .staff
                    .iter()
                    .map(|staff| (&staff.id, staff.name.as_str())),
            )
        })
    });
    view! {
        <section class="audit-page">
            <header class="page-header">
                <h1>"Nhật ký"</h1>
                <button type="button" class="button" on:click=move |_| log.refetch()>
                    "Tải lại"
                </button>
            </header>
            <PeriodFilter input=inputs.period />
            <div class="form-grid">
                <Field label="Hành động">
                    <ChoiceSelect
                        selected=inputs.action
                        name="action"
                        all_label="Tất cả hành động"
                        options=Signal::stored(list_action_options())
                    />
                </Field>
                <Field label="Nhân viên">
                    <ChoiceSelect
                        selected=inputs.staff
                        name="staff"
                        all_label="Tất cả nhân viên"
                        options=staff_options
                    />
                </Field>
                <Field label="Từ khóa">
                    <ChangeInput value=inputs.keyword name="keyword" kind="search" />
                </Field>
            </div>
            {move || {
                render_load_state(
                    log.get(),
                    "Không tải được nhật ký",
                    |loaded| {
                        let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                        let page_count = loaded.page_count();
                        let rows = loaded.rows.iter().map(|row| row_to_cells(row, &clock)).collect();
                        view! {
                            {render_table(&HEADERS, rows, NO_RESULT)}
                            <Pager page page_count />
                        }
                        .into_any()
                    },
                )
            }}
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::{Id, UtcMs};
    use bia_core::testkit::local_time;

    use super::*;

    fn row(staff_name: Option<&str>, role_name: Option<&str>) -> AuditRow {
        AuditRow {
            at: local_time(9, 30),
            action: String::from("BILL_DELETE"),
            staff_name: staff_name.map(str::to_owned),
            role_name: role_name.map(str::to_owned),
            description: String::from("Hóa đơn #1 · Lý do: Nhập nhầm"),
            source: String::from("Máy tính"),
        }
    }

    #[test]
    fn nothing_chosen_gives_the_period_alone_on_the_first_page() {
        let bounds = PeriodBounds {
            from: Some(UtcMs(1_000)),
            to: Some(UtcMs(2_000)),
        };
        assert_eq!(
            build_audit_filter(bounds, &AuditFilterValues::default()),
            AuditFilter {
                from: Some(UtcMs(1_000)),
                to: Some(UtcMs(2_000)),
                page: 1,
                ..AuditFilter::default()
            }
        );
    }

    #[test]
    fn the_action_the_person_and_the_trimmed_keyword_narrow_the_filter() {
        assert_eq!(
            build_audit_filter(
                PeriodBounds::default(),
                &AuditFilterValues {
                    action: String::from("BILL_PAY"),
                    staff: String::from("s-1"),
                    keyword: String::from("  bàn 1 "),
                }
            ),
            AuditFilter {
                action: Some(String::from("BILL_PAY")),
                staff: Some(Id::from("s-1")),
                q: Some(String::from("bàn 1")),
                page: 1,
                ..AuditFilter::default()
            }
        );
    }

    #[test]
    fn the_action_options_list_every_audit_action_with_its_label() {
        let options = list_action_options();
        assert_eq!(
            (
                options.len(),
                options
                    .iter()
                    .find(|option| option.key == "SHIFT_CLOSE")
                    .map(|option| option.label.as_str())
            ),
            (ACTIONS.len(), Some("Chốt ca / giao ca"))
        );
    }

    #[test]
    fn a_row_reads_the_action_the_time_the_person_the_description_and_the_source() {
        assert_eq!(
            row_to_cells(
                &row(Some("Chủ quán"), Some("Giám đốc")),
                &LocalClock::default()
            ),
            [
                "Hủy hóa đơn",
                "12/12/2026 09:30",
                "Chủ quán (Giám đốc)",
                "Hóa đơn #1 · Lý do: Nhập nhầm",
                "Máy tính"
            ]
            .map(str::to_owned)
        );
    }

    #[test]
    fn the_person_falls_back_to_the_name_alone_or_a_dash() {
        assert_eq!(
            [
                describe_person(&row(Some("Chủ quán"), None)),
                describe_person(&row(None, None)),
            ],
            [String::from("Chủ quán"), String::from("—")]
        );
    }

    #[test]
    fn an_action_code_the_list_does_not_know_shows_as_itself() {
        let mut unknown = row(None, None);
        unknown.action = String::from("SOMETHING_NEW");
        assert_eq!(
            row_to_cells(&unknown, &LocalClock::default())[0],
            "SOMETHING_NEW"
        );
    }
}
