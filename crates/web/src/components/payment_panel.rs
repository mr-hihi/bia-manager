use bia_core::bill::{BillDraft, compute_bill, list_payment_rows};
use bia_core::catalog::Catalog;
use bia_core::ids::{Id, UtcMs};
use bia_core::money::{MONEY_UNIT, Vnd, format_vnd};
use bia_core::ops::{Op, PayBill, PayMethod, name_pay_method};
use bia_core::perm;
use bia_core::print::PrintRequest;
use bia_core::state::{Bill, Session, describe_bill_number};
use leptos::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::use_navigate;

use crate::api::use_auth;
use crate::app::routes;
use crate::components::discount_panel::{DiscountPanel, describe_discount_sources};
use crate::print_station::use_submit_print;
use crate::shell::{Banner, BannerKind};
use crate::sync::{use_submit_op, use_sync};
use crate::ui::{ConfirmDialog, Money, ToastKind, use_toast};

const PRINT_SKIPPED_NOTE: &str = "\nKhông in hóa đơn";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaymentChoice {
    pub method: PayMethod,
    pub at: UtcMs,
    pub print: bool,
}

pub fn build_pay_bill(session: &Session, catalog: &Catalog, choice: &PaymentChoice) -> PayBill {
    PayBill {
        session_id: session.id.clone(),
        bill_id: Id::new_v7(),
        method: choice.method,
        draft: compute_bill(&session.bill_input(catalog, choice.at)),
        provisional_code: String::new(),
        print: choice.print,
        at: choice.at,
    }
}

fn has_billable_lines(draft: &BillDraft) -> bool {
    !draft.play_lines.is_empty() || !draft.item_lines.is_empty()
}

fn describe_payment(method: PayMethod, total: Vnd) -> String {
    format!(
        "Xác nhận thanh toán {}?\nTổng tiền: {}{MONEY_UNIT}",
        name_pay_method(method),
        format_vnd(total)
    )
}

fn describe_paid_bill(bill: &Bill, table_name: &str) -> String {
    let bill_number = describe_bill_number(bill);
    if bill.bill_no.is_some() {
        format!("Vừa thanh toán {table_name} · HĐ #{bill_number}")
    } else {
        format!(
            "Vừa thanh toán {table_name} · HĐ tạm #{bill_number} · chờ máy chủ cấp số chính thức"
        )
    }
}

#[derive(Clone, Copy)]
pub struct LastPayment {
    pub bill_id: RwSignal<Option<Id>>,
}

pub fn provide_last_payment() {
    provide_context(LastPayment {
        bill_id: RwSignal::new(None),
    });
}

pub fn use_last_payment() -> LastPayment {
    expect_context::<LastPayment>()
}

#[component]
pub fn LastPaymentNotice() -> impl IntoView {
    let sync = use_sync();
    let auth = use_auth();
    let submit_print = use_submit_print();
    let last_payment = use_last_payment();
    let message = Signal::derive(move || {
        let bill_id = last_payment.bill_id.get()?;
        sync.view.with(|view| {
            let bill = view.bills.get(&bill_id)?;
            let table_name = sync.catalog.with(|catalog| {
                catalog
                    .table(&bill.table_id)
                    .map(|table| table.name.clone())
                    .unwrap_or_default()
            });
            Some((describe_paid_bill(bill, &table_name), BannerKind::Info))
        })
    });
    let is_bill_on_server = move || {
        last_payment.bill_id.with(|bill_id| {
            bill_id.as_ref().is_some_and(|bill_id| {
                sync.view.with(|view| {
                    view.bills
                        .get(bill_id)
                        .is_some_and(|bill| bill.bill_no.is_some())
                })
            })
        })
    };
    let reprint = move |_| {
        if let Some(bill_id) = last_payment.bill_id.get_untracked() {
            submit_print(PrintRequest::Reprint { bill_id });
        }
    };
    view! {
        <Banner message>
            <Show when=move || auth.can(perm::BANHANG_INLAI)>
                <button
                    type="button"
                    class="button button-ghost"
                    disabled=move || !is_bill_on_server() || !sync.online.get()
                    on:click=reprint
                >
                    "In lại"
                </button>
            </Show>
            <button type="button" class="button button-ghost" on:click=move |_| last_payment.bill_id.set(None)>
                "Đóng"
            </button>
        </Banner>
    }
}

#[component]
pub fn PaymentPanel(
    #[prop(into)] session: Signal<Option<Session>>,
    #[prop(into)] draft: Signal<BillDraft>,
) -> impl IntoView {
    let sync = use_sync();
    let auth = use_auth();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let navigate = use_navigate();
    let last_payment = use_last_payment();
    let pending_method = RwSignal::new(None::<PayMethod>);
    let is_confirm_open = RwSignal::new(false);
    let is_print_skipped = RwSignal::new(false);
    let is_payable = move || draft.with(has_billable_lines);
    let confirm_message = Signal::derive(move || {
        let Some(method) = pending_method.get() else {
            return String::new();
        };
        let mut message = describe_payment(method, draft.with(|draft| draft.total));
        if is_print_skipped.get() {
            message.push_str(PRINT_SKIPPED_NOTE);
        }
        message
    });
    let confirm_payment = Callback::new(move |()| {
        let Some(method) = pending_method.get_untracked() else {
            return;
        };
        let Some(session) = session.get_untracked() else {
            return;
        };
        let choice = PaymentChoice {
            method,
            at: sync.now(),
            print: sync.online.get_untracked() && !is_print_skipped.get_untracked(),
        };
        let pay = sync
            .catalog
            .with_untracked(|catalog| build_pay_bill(&session, catalog, &choice));
        let bill_id = pay.bill_id.clone();
        if !submit_op(Op::PayBill(pay)) {
            return;
        }
        let bill_number = sync
            .view
            .with_untracked(|view| view.bills.get(&bill_id).map(describe_bill_number))
            .unwrap_or_default();
        toast.show(
            format!("Đã thanh toán · HĐ #{bill_number}"),
            ToastKind::Success,
        );
        last_payment.bill_id.set(Some(bill_id));
        navigate(routes::SALES, NavigateOptions::default());
    });
    let ask_payment = move |method: PayMethod| {
        pending_method.set(Some(method));
        is_confirm_open.set(true);
    };
    let rows = move || {
        let notes = session
            .with(|session| {
                session.as_ref().map(|session| {
                    sync.catalog
                        .with(|catalog| describe_discount_sources(session, catalog, sync.now()))
                })
            })
            .unwrap_or_default();
        draft
            .with(list_payment_rows)
            .into_iter()
            .map(|(label, amount)| {
                let source = notes.note_for(label).map(
                    |note| view! { <small class="payment-row-source">{note.to_owned()}</small> },
                );
                view! {
                    <div class="payment-row">
                        <span class="payment-row-label">{label} {source}</span>
                        <Money value=amount />
                    </div>
                }
            })
            .collect_view()
    };
    view! {
        <section class="card payment-panel">
            <h2 class="section-title">"Thanh toán"</h2>
            <DiscountPanel session />
            {rows}
            <div class="payment-row payment-total">
                <span>"Tổng tiền"</span>
                <Money value=Signal::derive(move || draft.with(|draft| draft.total)) />
            </div>
            <Show when=move || auth.can(perm::BANHANG_THANHTOAN_KHONGIN)>
                <label class="checkbox-field payment-print-skip">
                    <input type="checkbox" name="skip_print" bind:checked=is_print_skipped />
                    <span>"Không in hóa đơn"</span>
                </label>
            </Show>
            <div class="payment-actions">
                {move || {
                    auth.can(perm::BANHANG_THANHTOAN)
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="button button-large button-primary"
                                    disabled=move || !is_payable()
                                    on:click=move |_| ask_payment(PayMethod::Cash)
                                >
                                    "TT Tiền Mặt"
                                </button>
                            }
                        })
                }}
                {move || {
                    (auth.can(perm::BANHANG_THANHTOAN) && auth.can(perm::BANHANG_THANHTOAN_CK))
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="button button-large"
                                    disabled=move || !is_payable()
                                    on:click=move |_| ask_payment(PayMethod::Transfer)
                                >
                                    "TT Chuyển Khoản"
                                </button>
                            }
                        })
                }}
            </div>
            <ConfirmDialog open=is_confirm_open message=confirm_message on_confirm=confirm_payment />
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::state::SalesState;
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;

    const SESSION: &str = "sess-a";

    fn table_with_two_waters() -> SalesState {
        let catalog = sample_catalog();
        state_after(vec![
            testkit::open_table(&catalog, SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::add_items(&catalog, SESSION, &[(ids::WATER, 2)], local_time(14, 5)),
        ])
    }

    fn pay_at_three(method: PayMethod, print: bool) -> PayBill {
        let state = table_with_two_waters();
        build_pay_bill(
            &state.sessions[&Id::from(SESSION)],
            &sample_catalog(),
            &PaymentChoice {
                method,
                at: local_time(15, 0),
                print,
            },
        )
    }

    fn paid_bill(bill_no: Option<i64>) -> Bill {
        let mut state = table_with_two_waters();
        let op = testkit::pay_cash(&state, &sample_catalog(), SESSION, local_time(15, 0));
        let env = testkit::env("0193b2c4-7a1e-7c3f-9d2a-5e6f7a8b9c0d", 3, ids::CASHIER, op);
        state.apply(&env, &sample_catalog()).unwrap();
        let mut bill = state.bills.into_values().next().unwrap();
        bill.bill_no = bill_no;
        bill
    }

    #[test]
    fn a_payment_carries_the_bill_computed_at_the_moment_it_is_made() {
        let pay = pay_at_three(PayMethod::Cash, true);
        let state = table_with_two_waters();
        let expected_draft = compute_bill(
            &state.sessions[&Id::from(SESSION)].bill_input(&sample_catalog(), local_time(15, 0)),
        );
        assert_eq!(
            (
                pay.session_id,
                pay.method,
                pay.print,
                pay.at,
                pay.draft.total
            ),
            (
                Id::from(SESSION),
                PayMethod::Cash,
                true,
                local_time(15, 0),
                76_000
            )
        );
        assert_eq!(pay.draft, expected_draft);
        assert_eq!(pay.provisional_code, "");
    }

    #[test]
    fn each_payment_gets_its_own_bill_id() {
        assert_ne!(
            pay_at_three(PayMethod::Transfer, false).bill_id,
            pay_at_three(PayMethod::Transfer, false).bill_id
        );
    }

    #[test]
    fn a_table_with_nothing_to_charge_cannot_be_paid() {
        assert!(!has_billable_lines(&BillDraft::default()));
        assert!(has_billable_lines(
            &pay_at_three(PayMethod::Cash, false).draft
        ));
    }

    #[test]
    fn the_confirmation_names_the_method_and_the_total() {
        assert_eq!(
            [PayMethod::Cash, PayMethod::Transfer].map(|method| describe_payment(method, 76_000)),
            [
                "Xác nhận thanh toán tiền mặt?\nTổng tiền: 76.000đ",
                "Xác nhận thanh toán chuyển khoản?\nTổng tiền: 76.000đ"
            ]
        );
    }

    #[test]
    fn the_payment_notice_marks_a_provisional_code_until_the_official_number_arrives() {
        assert_eq!(
            [paid_bill(None), paid_bill(Some(12))].map(|bill| describe_paid_bill(&bill, "Bàn 1")),
            [
                String::from(
                    "Vừa thanh toán Bàn 1 · HĐ tạm #9c0d-3 · chờ máy chủ cấp số chính thức"
                ),
                String::from("Vừa thanh toán Bàn 1 · HĐ #12"),
            ]
        );
    }
}
