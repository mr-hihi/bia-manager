use bia_core::bill::list_payment_rows;
use bia_core::bill_list::{
    BillDetail as BillDetailData, BillReason, BillRow, MAX_BILL_REASON_CHARS,
};
use bia_core::clock::LocalClock;
use bia_core::ids::Id;
use bia_core::money::{Vnd, format_vnd};
use bia_core::ops::name_pay_method;
use bia_core::perm;
use bia_core::print::PrintRequest;
use bia_core::state::Bill;
use bia_core::sync::{fill_path_id, paths};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{ApiClient, use_api, use_auth};
use crate::components::load_state::render_load_state;
use crate::print_station::use_submit_print;
use crate::sync::use_sync;
use crate::ui::{Money, ReasonDialog, Sheet, Toast, ToastKind, use_toast};

const NO_VALUE: &str = "—";
const PLAY_LINE_NAME: &str = "Tiền giờ";

#[derive(Clone, Debug, PartialEq, Eq)]
struct ServiceLine {
    name: String,
    meta: String,
    amount: Vnd,
}

fn list_bill_facts(row: &BillRow, clock: &LocalClock) -> Vec<(&'static str, String)> {
    let mut facts = vec![
        ("Ngày thanh toán", clock.describe_date_time(row.paid_at)),
        ("Bàn", row.table_name.clone()),
        ("Thu ngân", row.cashier_name.clone()),
        (
            "Khách hàng",
            row.customer_name
                .clone()
                .unwrap_or_else(|| NO_VALUE.to_owned()),
        ),
        (
            "Khuyến mãi",
            row.promotion_name
                .clone()
                .unwrap_or_else(|| NO_VALUE.to_owned()),
        ),
        ("Phương thức", name_pay_method(row.method).to_owned()),
    ];
    if let Some(cancellation) = &row.cancellation {
        facts.push((
            "Đã hủy",
            format!(
                "{} · {}",
                clock.describe_date_time(cancellation.at),
                cancellation.by_name
            ),
        ));
        facts.push(("Lý do hủy", cancellation.reason.clone()));
    }
    facts
}

fn list_service_lines(bill: &Bill) -> Vec<ServiceLine> {
    let play_lines = bill.draft.play_lines.iter().map(|line| ServiceLine {
        name: PLAY_LINE_NAME.to_owned(),
        meta: format!("{} phút", line.minutes),
        amount: line.amount,
    });
    let item_lines = bill.draft.item_lines.iter().map(|line| ServiceLine {
        name: line.name.clone(),
        meta: format!(
            "{} {} × {}",
            line.qty,
            line.unit,
            format_vnd(line.unit_price)
        ),
        amount: line.amount,
    });
    play_lines.chain(item_lines).collect()
}

#[derive(Clone, Copy)]
struct ChangeContext {
    api: ApiClient,
    toast: Toast,
    open: RwSignal<bool>,
    is_busy: RwSignal<bool>,
    on_changed: Callback<()>,
}

struct BillChangeRequest {
    template: &'static str,
    bill_id: Id,
    reason: String,
    success_message: String,
}

fn send_bill_change(context: ChangeContext, request: BillChangeRequest) {
    context.is_busy.set(true);
    spawn_local(async move {
        let path = fill_path_id(request.template, &request.bill_id);
        let body = BillReason {
            reason: request.reason,
        };
        match context.api.post::<_, BillDetailData>(&path, &body).await {
            Ok(_) => {
                context
                    .toast
                    .show(request.success_message, ToastKind::Success);
                context.open.set(false);
                context.on_changed.run(());
            }
            Err(error) => context.toast.show(error.to_string(), ToastKind::Error),
        }
        context.is_busy.set(false);
    });
}

#[component]
pub fn BillDetailSheet(
    row: BillRow,
    on_closed: Callback<()>,
    on_changed: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let open = RwSignal::new(true);
    Effect::new(move |_| {
        if !open.get() {
            on_closed.run(());
        }
    });
    let path = fill_path_id(paths::BILL, &row.id);
    let detail = LocalResource::new(move || {
        let path = path.clone();
        async move { api.get::<BillDetailData>(&path).await }
    });
    let context = ChangeContext {
        api,
        toast: use_toast(),
        open,
        is_busy: RwSignal::new(false),
        on_changed,
    };
    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
    let title = format!("Chi tiết hóa đơn #{}", row.describe_number());
    view! {
        <Sheet open title>
            {move || {
                render_load_state(
                    detail.get(),
                    "Không tải được hóa đơn",
                    |loaded| view! { <BillDetailBody detail=loaded clock context /> }.into_any(),
                )
            }}
        </Sheet>
    }
}

#[component]
fn BillDetailBody(
    detail: BillDetailData,
    clock: LocalClock,
    context: ChangeContext,
) -> impl IntoView {
    let auth = use_auth();
    let submit_print = use_submit_print();
    let is_cancel_open = RwSignal::new(false);
    let is_reopen_open = RwSignal::new(false);
    let BillDetailData { row, bill } = detail;
    let number = row.describe_number();
    let is_cancelled = row.is_cancelled();
    let facts = list_bill_facts(&row, &clock)
        .into_iter()
        .map(|(label, value)| view! { <dt>{label}</dt><dd>{value}</dd> })
        .collect_view();
    let lines = list_service_lines(&bill)
        .into_iter()
        .map(|line| {
            view! {
                <li class="service-line">
                    <div class="service-line-main">
                        <span class="service-line-name">{line.name}</span>
                        <span class="service-line-meta">{line.meta}</span>
                    </div>
                    <Money value=line.amount />
                </li>
            }
        })
        .collect_view();
    let payment_rows = list_payment_rows(&bill.draft)
        .into_iter()
        .map(|(label, amount)| {
            view! {
                <div class="payment-row">
                    <span>{label}</span>
                    <Money value=amount />
                </div>
            }
        })
        .collect_view();
    let total = bill.draft.total;
    let print_button = {
        let bill_id = row.id.clone();
        move || {
            auth.can(perm::BANHANG_INLAI).then(|| {
                let bill_id = bill_id.clone();
                view! {
                    <button
                        type="button"
                        class="button"
                        on:click=move |_| submit_print(PrintRequest::Reprint {
                            bill_id: bill_id.clone(),
                        })
                    >
                        "In lại"
                    </button>
                }
            })
        }
    };
    let can_change = move || !is_cancelled && auth.can(perm::DOANHTHU_XOAHD);
    let reopen_button = move || {
        (can_change() && auth.can(perm::BANHANG_THANHTOAN)).then(|| {
            view! {
                <button
                    type="button"
                    class="button"
                    disabled=move || context.is_busy.get()
                    on:click=move |_| is_reopen_open.set(true)
                >
                    "Mở lại"
                </button>
            }
        })
    };
    let cancel_button = move || {
        can_change().then(|| {
            view! {
                <button
                    type="button"
                    class="button button-danger"
                    disabled=move || context.is_busy.get()
                    on:click=move |_| is_cancel_open.set(true)
                >
                    "Hủy hóa đơn"
                </button>
            }
        })
    };
    let confirm_cancel = {
        let bill_id = row.id.clone();
        let number = number.clone();
        Callback::new(move |reason: String| {
            send_bill_change(
                context,
                BillChangeRequest {
                    template: paths::BILL_CANCEL,
                    bill_id: bill_id.clone(),
                    reason,
                    success_message: format!("Đã hủy hóa đơn #{number}"),
                },
            );
        })
    };
    let confirm_reopen = {
        let bill_id = row.id.clone();
        let number = number.clone();
        Callback::new(move |reason: String| {
            send_bill_change(
                context,
                BillChangeRequest {
                    template: paths::BILL_REOPEN,
                    bill_id: bill_id.clone(),
                    reason,
                    success_message: format!("Đã mở lại bàn của hóa đơn #{number}"),
                },
            );
        })
    };
    let cancel_message = Signal::stored(format!(
        "Hủy hóa đơn #{number}?\nHóa đơn bị hủy không tính vào doanh thu nhưng vẫn được lưu lại."
    ));
    let reopen_message = Signal::stored(format!(
        "Mở lại hóa đơn #{number}?\nHóa đơn này bị hủy và bàn quay lại để thanh toán lại."
    ));
    view! {
        <dl class="system-facts">{facts}</dl>
        <ul class="service-list">{lines}</ul>
        {payment_rows}
        <div class="payment-row payment-total">
            <span>"Thành tiền"</span>
            <Money value=total />
        </div>
        <div class="payment-actions">{print_button} {reopen_button} {cancel_button}</div>
        <ReasonDialog
            open=is_cancel_open
            message=cancel_message
            max_chars=MAX_BILL_REASON_CHARS
            on_confirm=confirm_cancel
        />
        <ReasonDialog
            open=is_reopen_open
            message=reopen_message
            max_chars=MAX_BILL_REASON_CHARS
            on_confirm=confirm_reopen
        />
    }
}

#[cfg(test)]
mod tests {
    use bia_core::bill_list::BillCancellation;
    use bia_core::ids::UtcMs;
    use bia_core::ops::PayMethod;
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;

    const SESSION: &str = "sess-a";

    fn paid_bill() -> Bill {
        let catalog = sample_catalog();
        let mut state = testkit::state_after(vec![
            testkit::open_table(&catalog, SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::add_items(&catalog, SESSION, &[(ids::WATER, 2)], local_time(14, 10)),
        ]);
        let payment = testkit::env(
            "dev-a",
            3,
            ids::CASHIER,
            testkit::pay_cash(&state, &catalog, SESSION, local_time(15, 0)),
        );
        let applied = state.apply(&payment, &catalog).unwrap();
        state.bills.remove(&applied.bills[0]).unwrap()
    }

    fn row(cancellation: Option<BillCancellation>) -> BillRow {
        BillRow {
            id: Id::from("b-1"),
            bill_no: Some(12),
            provisional_code: String::from("9c0d-4"),
            paid_at: local_time(15, 0),
            table_name: String::from("Bàn 1"),
            customer_name: Some(String::from("Nguyễn Văn Lân")),
            cashier_name: String::from("Thu ngân 1"),
            promotion_name: None,
            method: PayMethod::Transfer,
            total_game: 0,
            total_product: 0,
            discount: 0,
            total: 0,
            cancellation,
        }
    }

    #[test]
    fn the_facts_read_the_bill_with_a_dash_for_what_is_missing() {
        assert_eq!(
            list_bill_facts(&row(None), &LocalClock::default()),
            vec![
                ("Ngày thanh toán", String::from("12/12/2026 15:00")),
                ("Bàn", String::from("Bàn 1")),
                ("Thu ngân", String::from("Thu ngân 1")),
                ("Khách hàng", String::from("Nguyễn Văn Lân")),
                ("Khuyến mãi", String::from("—")),
                ("Phương thức", String::from("chuyển khoản")),
            ]
        );
    }

    #[test]
    fn a_cancelled_bill_adds_who_cancelled_it_when_and_why() {
        let cancellation = BillCancellation {
            reason: String::from("Nhập nhầm"),
            by_name: String::from("Chủ quán"),
            at: UtcMs(local_time(16, 30).0),
        };
        let facts = list_bill_facts(&row(Some(cancellation)), &LocalClock::default());
        assert_eq!(
            facts[6..],
            [
                ("Đã hủy", String::from("12/12/2026 16:30 · Chủ quán")),
                ("Lý do hủy", String::from("Nhập nhầm")),
            ]
        );
    }

    #[test]
    fn the_service_lines_list_the_play_time_then_each_item() {
        let bill = paid_bill();
        assert_eq!(
            list_service_lines(&bill)
                .into_iter()
                .map(|line| (line.name, line.meta))
                .collect::<Vec<_>>(),
            vec![
                (String::from("Tiền giờ"), String::from("60 phút")),
                (String::from("Nước suối"), String::from("2 Chai × 10.000")),
            ]
        );
    }
}
