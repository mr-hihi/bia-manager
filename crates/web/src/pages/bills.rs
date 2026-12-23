use bia_core::bill_list::{BillFilter, BillList, BillRow, BillStatusFilter, BillTotals};
use bia_core::clock::LocalClock;
use bia_core::money::format_vnd;
use bia_core::perm;
use bia_core::sync::paths;
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;

use crate::api::use_api;
use crate::app::routes;
use crate::components::bill_detail::BillDetailSheet;
use crate::components::load_state::render_load_state;
use crate::components::pager::Pager;
use crate::components::period_filter::{PeriodBounds, PeriodChoice, PeriodFilter, PeriodInput};
use crate::sync::use_sync;
use crate::ui::{
    ChangeInput, ChipOption, ChoiceSelect, DataTable, Field, RequirePerm, build_choice_options,
    pick_chosen_id,
};

const HEADERS: [&str; 11] = [
    "STT",
    "Ngày TT",
    "Tên Bàn",
    "Tên Khách",
    "Tiền Giờ",
    "Tiền Đồ",
    "Giảm",
    "Thành Tiền",
    "Nhân Viên",
    "Khuyến Mãi",
    "Trạng thái",
];
const LABEL_PAID: &str = "Đã thanh toán";
const LABEL_CANCELLED: &str = "Đã hủy";
const NO_RESULT: &str = "Không có hóa đơn nào";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BillFilterValues {
    no: String,
    staff: String,
    promotion: String,
    table: String,
    status: String,
}

fn pick_status(key: &str) -> BillStatusFilter {
    [BillStatusFilter::Paid, BillStatusFilter::Cancelled]
        .into_iter()
        .find(|status| status.name() == key)
        .unwrap_or_default()
}

fn list_status_options() -> Vec<ChipOption> {
    [
        (BillStatusFilter::Paid, LABEL_PAID),
        (BillStatusFilter::Cancelled, LABEL_CANCELLED),
    ]
    .into_iter()
    .map(|(status, label)| ChipOption {
        key: status.name().to_owned(),
        label: label.to_owned(),
        count: None,
    })
    .collect()
}

fn build_bill_filter(bounds: PeriodBounds, values: &BillFilterValues) -> BillFilter {
    BillFilter {
        from: bounds.from,
        to: bounds.to,
        staff: pick_chosen_id(&values.staff),
        promotion: pick_chosen_id(&values.promotion),
        table: pick_chosen_id(&values.table),
        no: values.no.trim().trim_start_matches('#').parse().ok(),
        status: pick_status(&values.status),
        page: 1,
    }
}

fn describe_status(row: &BillRow) -> &'static str {
    if row.is_cancelled() {
        LABEL_CANCELLED
    } else {
        LABEL_PAID
    }
}

#[derive(Clone, Copy)]
struct BillInputs {
    period: PeriodInput,
    no: RwSignal<String>,
    staff: RwSignal<String>,
    promotion: RwSignal<String>,
    table: RwSignal<String>,
    status: RwSignal<String>,
}

impl BillInputs {
    fn new() -> BillInputs {
        BillInputs {
            period: PeriodInput::new(PeriodChoice::Today),
            no: RwSignal::new(String::new()),
            staff: RwSignal::new(String::new()),
            promotion: RwSignal::new(String::new()),
            table: RwSignal::new(String::new()),
            status: RwSignal::new(String::new()),
        }
    }

    fn values(&self) -> BillFilterValues {
        BillFilterValues {
            no: self.no.get(),
            staff: self.staff.get(),
            promotion: self.promotion.get(),
            table: self.table.get(),
            status: self.status.get(),
        }
    }
}

#[component]
pub fn BillsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::DOANHTHU_XEM>
            <Bills />
        </RequirePerm>
    }
}

#[component]
fn Bills() -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let inputs = BillInputs::new();
    let query = use_query_map();
    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
    let linked_days = query.with_untracked(|query| {
        clock.build_day_range_inputs(
            &query.get(routes::BILLS_FROM_PARAM)?,
            &query.get(routes::BILLS_TO_PARAM)?,
        )
    });
    if let Some(range) = linked_days {
        inputs.period.show_range(range);
    }
    let page = RwSignal::new(1_u32);
    let selected = RwSignal::new(None::<BillRow>);
    let filter = Memo::new(move |_| {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        let bounds = inputs.period.bounds(&clock, sync.now());
        build_bill_filter(bounds, &inputs.values())
    });
    Effect::watch(move || filter.get(), move |_, _, _| page.set(1), false);
    let list = LocalResource::new(move || {
        let path = format!(
            "{}{}",
            paths::BILLS,
            BillFilter {
                page: page.get(),
                ..filter.get()
            }
            .to_query()
        );
        async move { api.get::<BillList>(&path).await }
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
    let promotion_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .promotions
                    .iter()
                    .map(|promotion| (&promotion.id, promotion.name.as_str())),
            )
        })
    });
    let table_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .tables
                    .iter()
                    .map(|table| (&table.id, table.name.as_str())),
            )
        })
    });
    let close_detail = Callback::new(move |()| selected.set(None));
    let reload = Callback::new(move |()| list.refetch());
    view! {
        <section class="bills-page">
            <header class="page-header">
                <h1>"Doanh thu"</h1>
            </header>
            <PeriodFilter input=inputs.period />
            <div class="form-grid">
                <Field label="Số hóa đơn">
                    <ChangeInput value=inputs.no name="bill_no" kind="number" />
                </Field>
                <Field label="Nhân viên">
                    <ChoiceSelect
                        selected=inputs.staff
                        name="staff"
                        all_label="Tất cả nhân viên"
                        options=staff_options
                    />
                </Field>
                <Field label="Khuyến mãi">
                    <ChoiceSelect
                        selected=inputs.promotion
                        name="promotion"
                        all_label="Tất cả khuyến mãi"
                        options=promotion_options
                    />
                </Field>
                <Field label="Bàn">
                    <ChoiceSelect
                        selected=inputs.table
                        name="table"
                        all_label="Tất cả bàn"
                        options=table_options
                    />
                </Field>
                <Field label="Trạng thái">
                    <ChoiceSelect
                        selected=inputs.status
                        name="status"
                        all_label="Tất cả trạng thái"
                        options=Signal::stored(list_status_options())
                    />
                </Field>
            </div>
            {move || {
                render_load_state(
                    list.get(),
                    "Không tải được danh sách hóa đơn",
                    |loaded| {
                        let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
                        view! { <BillTable list=loaded clock selected page /> }.into_any()
                    },
                )
            }}
            {move || {
                selected
                    .get()
                    .map(|row| {
                        view! { <BillDetailSheet row on_closed=close_detail on_changed=reload /> }
                    })
            }}
        </section>
    }
}

#[component]
fn BillTable(
    list: BillList,
    clock: LocalClock,
    selected: RwSignal<Option<BillRow>>,
    page: RwSignal<u32>,
) -> impl IntoView {
    if list.page.rows.is_empty() {
        return view! { <p class="empty-state">{NO_RESULT}</p> }.into_any();
    }
    let page_count = list.page.page_count();
    let rows = list
        .page
        .rows
        .into_iter()
        .map(|row| view! { <BillTableRow row clock selected /> })
        .collect_view();
    view! {
        <DataTable headers=HEADERS.to_vec()>
            {rows} <TotalsRow totals=list.totals />
        </DataTable>
        <Pager page page_count />
    }
    .into_any()
}

#[component]
fn BillTableRow(
    row: BillRow,
    clock: LocalClock,
    selected: RwSignal<Option<BillRow>>,
) -> impl IntoView {
    let is_cancelled = row.is_cancelled();
    let number = row.describe_number();
    let paid_at = clock.describe_date_time(row.paid_at);
    let status = describe_status(&row);
    let open_detail = {
        let row = row.clone();
        move |_| selected.set(Some(row.clone()))
    };
    view! {
        <tr class="clickable-row" class:is-cancelled=is_cancelled on:click=open_detail>
            <td>
                <button type="button" class="link-button">
                    {number}
                </button>
            </td>
            <td>{paid_at}</td>
            <td>{row.table_name}</td>
            <td>{row.customer_name}</td>
            <td class="num">{format_vnd(row.total_game)}</td>
            <td class="num">{format_vnd(row.total_product)}</td>
            <td class="num">{format_vnd(row.discount)}</td>
            <td class="num">{format_vnd(row.total)}</td>
            <td>{row.cashier_name}</td>
            <td>{row.promotion_name}</td>
            <td>{status}</td>
        </tr>
    }
}

#[component]
fn TotalsRow(totals: BillTotals) -> impl IntoView {
    view! {
        <tr class="totals-row">
            <td colspan="4">{format!("Tổng ({} hóa đơn đã thanh toán)", totals.count)}</td>
            <td class="num">{format_vnd(totals.total_game)}</td>
            <td class="num">{format_vnd(totals.total_product)}</td>
            <td class="num">{format_vnd(totals.discount)}</td>
            <td class="num">{format_vnd(totals.total)}</td>
            <td colspan="3"></td>
        </tr>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::bill_list::BillCancellation;
    use bia_core::ids::{Id, UtcMs};
    use bia_core::ops::PayMethod;

    use super::*;

    fn values(change: impl FnOnce(&mut BillFilterValues)) -> BillFilterValues {
        let mut values = BillFilterValues::default();
        change(&mut values);
        values
    }

    fn row(cancellation: Option<BillCancellation>) -> BillRow {
        BillRow {
            id: Id::from("b-1"),
            bill_no: Some(1),
            provisional_code: String::new(),
            paid_at: UtcMs(0),
            table_name: String::from("Bàn 1"),
            customer_name: None,
            cashier_name: String::from("Thu ngân 1"),
            promotion_name: None,
            method: PayMethod::Cash,
            total_game: 0,
            total_product: 0,
            discount: 0,
            total: 0,
            cancellation,
        }
    }

    #[test]
    fn nothing_chosen_gives_the_period_alone_on_the_first_page() {
        let bounds = PeriodBounds {
            from: Some(UtcMs(1_000)),
            to: Some(UtcMs(2_000)),
        };
        assert_eq!(
            build_bill_filter(bounds, &BillFilterValues::default()),
            BillFilter {
                from: Some(UtcMs(1_000)),
                to: Some(UtcMs(2_000)),
                page: 1,
                ..BillFilter::default()
            }
        );
    }

    #[test]
    fn each_choice_narrows_the_filter() {
        assert_eq!(
            build_bill_filter(
                PeriodBounds::default(),
                &values(|values| {
                    values.staff = String::from("s-1");
                    values.promotion = String::from("p-1");
                    values.table = String::from("t-1");
                    values.status = String::from("cancelled");
                })
            ),
            BillFilter {
                staff: Some(Id::from("s-1")),
                promotion: Some(Id::from("p-1")),
                table: Some(Id::from("t-1")),
                status: BillStatusFilter::Cancelled,
                page: 1,
                ..BillFilter::default()
            }
        );
    }

    #[test]
    fn the_bill_number_may_carry_a_hash_and_an_unreadable_one_is_ignored() {
        assert_eq!(
            ["12", " #12 ", "", "abc"].map(|text| {
                build_bill_filter(
                    PeriodBounds::default(),
                    &values(|values| values.no = text.to_owned()),
                )
                .no
            }),
            [Some(12), Some(12), None, None]
        );
    }

    #[test]
    fn a_status_key_picks_paid_or_cancelled_and_anything_else_means_all() {
        assert_eq!(
            ["paid", "cancelled", "", "refunded"].map(pick_status),
            [
                BillStatusFilter::Paid,
                BillStatusFilter::Cancelled,
                BillStatusFilter::All,
                BillStatusFilter::All
            ]
        );
    }

    #[test]
    fn the_status_options_offer_paid_and_cancelled() {
        assert_eq!(
            list_status_options()
                .into_iter()
                .map(|option| (option.key, option.label))
                .collect::<Vec<_>>(),
            vec![
                (String::from("paid"), String::from("Đã thanh toán")),
                (String::from("cancelled"), String::from("Đã hủy")),
            ]
        );
    }

    #[test]
    fn a_row_reads_cancelled_once_it_has_a_cancellation() {
        let cancellation = BillCancellation {
            reason: String::from("Nhập nhầm"),
            by_name: String::from("Chủ quán"),
            at: UtcMs(5),
        };
        assert_eq!(
            [row(None), row(Some(cancellation))].map(|row| describe_status(&row)),
            ["Đã thanh toán", "Đã hủy"]
        );
    }
}
