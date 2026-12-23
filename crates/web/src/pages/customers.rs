use bia_core::catalog::{
    Customer, CustomerForm, CustomerWithSpending, MAX_CUSTOMER_CARD_CODE_CHARS,
    MAX_CUSTOMER_NAME_CHARS, MAX_CUSTOMER_PHONE_CHARS, describe_percent_problem, format_birth_date,
    parse_birth_date,
};
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use bia_core::text;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{use_api, use_auth};
use crate::shell::{Banner, BannerKind};
use crate::ui::{ConfirmDialog, Field, Money, RequirePerm, Sheet, ToastKind, use_toast};

const NAME_MISSING: &str = "Vui lòng nhập họ và tên";
const CARD_CODE_MISSING: &str = "Vui lòng nhập mã thẻ từ";
const PHONE_MISSING: &str = "Vui lòng nhập số điện thoại";
const BIRTH_DATE_INVALID: &str = "Ngày sinh không hợp lệ";
const GAME_PERCENT_LABEL: &str = "Giảm giờ";
const PRODUCT_PERCENT_LABEL: &str = "Giảm đồ";
const ACCUMULATE_PERCENT_LABEL: &str = "Tích lũy";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomerFields {
    pub name: String,
    pub card_code: String,
    pub phone: String,
    pub birth_date: String,
    pub discount_game_pct: String,
    pub discount_product_pct: String,
    pub accumulate_pct: String,
}

pub fn fields_of_customer(customer: &Customer) -> CustomerFields {
    CustomerFields {
        name: customer.name.clone(),
        card_code: customer.card_code.clone(),
        phone: customer.phone.clone(),
        birth_date: customer
            .birth_date
            .map(|date| date.to_string())
            .unwrap_or_default(),
        discount_game_pct: customer.discount_game_pct.to_string(),
        discount_product_pct: customer.discount_product_pct.to_string(),
        accumulate_pct: customer.accumulate_pct.to_string(),
    }
}

fn parse_percent(label: &str, text: &str) -> Result<u32, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(0);
    }
    let percent: u32 = text
        .parse()
        .map_err(|_| format!("{label}: nhập số phần trăm"))?;
    match describe_percent_problem(label, percent) {
        Some(problem) => Err(problem),
        None => Ok(percent),
    }
}

fn require_text(text: &str, missing_message: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(missing_message.to_owned());
    }
    Ok(text.to_owned())
}

pub fn fields_to_form(fields: &CustomerFields) -> Result<CustomerForm, String> {
    let name = require_text(&fields.name, NAME_MISSING)?;
    let card_code = require_text(&fields.card_code, CARD_CODE_MISSING)?;
    let phone = require_text(&fields.phone, PHONE_MISSING)?;
    let birth_date = match fields.birth_date.trim() {
        "" => None,
        text => Some(parse_birth_date(text).ok_or_else(|| BIRTH_DATE_INVALID.to_owned())?),
    };
    Ok(CustomerForm {
        name,
        card_code,
        phone,
        birth_date,
        discount_game_pct: parse_percent(GAME_PERCENT_LABEL, &fields.discount_game_pct)?,
        discount_product_pct: parse_percent(PRODUCT_PERCENT_LABEL, &fields.discount_product_pct)?,
        accumulate_pct: parse_percent(ACCUMULATE_PERCENT_LABEL, &fields.accumulate_pct)?,
    })
}

fn filter_customers(customers: &[CustomerWithSpending], query: &str) -> Vec<CustomerWithSpending> {
    let folded_query = text::fold(query);
    customers
        .iter()
        .filter(|entry| entry.customer.matches_search(&folded_query))
        .cloned()
        .collect()
}

fn describe_hide_question(customer: &Customer) -> String {
    format!(
        "Ẩn khách {}?\nKhách sẽ không còn trong danh sách và không gán được cho phiên mới.",
        customer.name
    )
}

#[derive(Clone, Copy)]
struct CustomerDialogs {
    selected: RwSignal<Option<Customer>>,
    is_edit_open: RwSignal<bool>,
    is_hide_open: RwSignal<bool>,
}

impl CustomerDialogs {
    fn new() -> CustomerDialogs {
        CustomerDialogs {
            selected: RwSignal::new(None),
            is_edit_open: RwSignal::new(false),
            is_hide_open: RwSignal::new(false),
        }
    }

    fn open(&self, customer: &Customer, dialog: RwSignal<bool>) {
        self.selected.set(Some(customer.clone()));
        dialog.set(true);
    }
}

#[component]
pub fn CustomersPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::KHACHHANG_XEM>
            <CustomerDirectory />
        </RequirePerm>
    }
}

#[component]
fn CustomerDirectory() -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let customers = LocalResource::new(move || async move {
        api.get::<Vec<CustomerWithSpending>>(paths::ADMIN_CUSTOMERS)
            .await
    });
    let query = RwSignal::new(String::new());
    let dialogs = CustomerDialogs::new();
    let is_create_open = RwSignal::new(false);
    let reload = Callback::new(move |()| customers.refetch());
    let hide_message = Signal::derive(move || {
        dialogs.selected.with(|selected| {
            selected
                .as_ref()
                .map(describe_hide_question)
                .unwrap_or_default()
        })
    });
    let confirm_hide = Callback::new(move |()| {
        let Some(customer) = dialogs.selected.get_untracked() else {
            return;
        };
        spawn_local(async move {
            let path = fill_path_id(paths::ADMIN_CUSTOMER, &customer.id);
            match api.delete::<()>(&path).await {
                Ok(()) => {
                    toast.show(format!("Đã ẩn khách {}", customer.name), ToastKind::Success);
                    reload.run(());
                }
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
        });
    });
    view! {
        <section class="customers-page">
            <header class="page-header">
                <h1>"Khách hàng"</h1>
                <Show when=move || auth.can(perm::KHACHHANG_SUA)>
                    <button
                        type="button"
                        class="button button-primary"
                        on:click=move |_| is_create_open.set(true)
                    >
                        "Thêm khách hàng"
                    </button>
                </Show>
            </header>
            <input
                class="search-input customers-search"
                type="search"
                name="customer_search"
                placeholder="Tìm theo tên, mã thẻ, số điện thoại"
                bind:value=query
            />
            {move || match customers.get() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được danh sách khách hàng: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(list)) => view! { <CustomerCards list query dialogs /> }.into_any(),
            }}
            <Sheet open=is_create_open title="Thêm khách hàng">
                <CustomerEditor
                    open=is_create_open
                    editing=Signal::stored(None)
                    on_saved=reload
                />
            </Sheet>
            <Sheet open=dialogs.is_edit_open title="Sửa khách hàng">
                <CustomerEditor
                    open=dialogs.is_edit_open
                    editing=dialogs.selected
                    on_saved=reload
                />
            </Sheet>
            <ConfirmDialog open=dialogs.is_hide_open message=hide_message on_confirm=confirm_hide />
        </section>
    }
}

#[component]
fn CustomerCards(
    list: Vec<CustomerWithSpending>,
    query: RwSignal<String>,
    dialogs: CustomerDialogs,
) -> impl IntoView {
    move || {
        let found = query.with(|query| filter_customers(&list, query));
        if found.is_empty() {
            return view! { <p class="empty-state">"Không có khách hàng nào"</p> }.into_any();
        }
        let cards = found
            .into_iter()
            .map(|entry| view! { <CustomerCard entry dialogs /> })
            .collect_view();
        view! { <ul class="customer-list">{cards}</ul> }.into_any()
    }
}

#[component]
fn CustomerCard(entry: CustomerWithSpending, dialogs: CustomerDialogs) -> impl IntoView {
    let auth = use_auth();
    let customer = entry.customer;
    let birth_date = customer
        .birth_date
        .map(|date| format!("Ngày sinh {}", format_birth_date(date)));
    let identity = format!("Mã thẻ {} · SĐT {}", customer.card_code, customer.phone);
    let discounts = customer.describe_discounts();
    let edit_button = {
        let customer = customer.clone();
        move || {
            auth.can(perm::KHACHHANG_SUA).then(|| {
                let customer = customer.clone();
                view! {
                    <button
                        type="button"
                        class="button"
                        on:click=move |_| dialogs.open(&customer, dialogs.is_edit_open)
                    >
                        "Sửa"
                    </button>
                }
            })
        }
    };
    let hide_button = {
        let customer = customer.clone();
        move || {
            auth.can(perm::KHACHHANG_XOA).then(|| {
                let customer = customer.clone();
                view! {
                    <button
                        type="button"
                        class="button"
                        on:click=move |_| dialogs.open(&customer, dialogs.is_hide_open)
                    >
                        "Ẩn"
                    </button>
                }
            })
        }
    };
    view! {
        <li class="card customer-card">
            <div class="customer-main">
                <span class="customer-name">{customer.name}</span>
                <span class="customer-meta">{identity}</span>
                {birth_date.map(|text| view! { <span class="customer-meta">{text}</span> })}
                <span class="customer-meta">{discounts}</span>
            </div>
            <div class="customer-spent">
                <span class="customer-meta">"Đã chi"</span>
                <Money value=entry.total_spent />
            </div>
            <div class="row-actions">{edit_button} {hide_button}</div>
        </li>
    }
}

#[component]
fn CustomerEditor(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<Customer>>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let name = RwSignal::new(String::new());
    let card_code = RwSignal::new(String::new());
    let phone = RwSignal::new(String::new());
    let birth_date = RwSignal::new(String::new());
    let discount_game_pct = RwSignal::new(String::new());
    let discount_product_pct = RwSignal::new(String::new());
    let accumulate_pct = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let all_fields = [
        name,
        card_code,
        phone,
        birth_date,
        discount_game_pct,
        discount_product_pct,
        accumulate_pct,
    ];
    Effect::new(move |_| {
        if let Some(customer) = editing.get() {
            let fields = fields_of_customer(&customer);
            name.set(fields.name);
            card_code.set(fields.card_code);
            phone.set(fields.phone);
            birth_date.set(fields.birth_date);
            discount_game_pct.set(fields.discount_game_pct);
            discount_product_pct.set(fields.discount_product_pct);
            accumulate_pct.set(fields.accumulate_pct);
            error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let fields = CustomerFields {
            name: name.get_untracked(),
            card_code: card_code.get_untracked(),
            phone: phone.get_untracked(),
            birth_date: birth_date.get_untracked(),
            discount_game_pct: discount_game_pct.get_untracked(),
            discount_product_pct: discount_product_pct.get_untracked(),
            accumulate_pct: accumulate_pct.get_untracked(),
        };
        let form = match fields_to_form(&fields) {
            Ok(form) => form,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        let editing_id = editing.get_untracked().map(|customer| customer.id);
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            let saved = match &editing_id {
                Some(customer_id) => {
                    let path = fill_path_id(paths::ADMIN_CUSTOMER, customer_id);
                    api.put::<_, Customer>(&path, &form).await
                }
                None => api.post::<_, Customer>(paths::ADMIN_CUSTOMERS, &form).await,
            };
            match saved {
                Ok(saved) => {
                    toast.show(format!("Đã lưu khách {}", saved.name), ToastKind::Success);
                    if editing_id.is_none() {
                        for field in all_fields {
                            field.set(String::new());
                        }
                    }
                    open.set(false);
                    on_saved.run(());
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label="Họ và tên*">
                <input
                    type="text"
                    name="name"
                    maxlength=MAX_CUSTOMER_NAME_CHARS
                    bind:value=name
                />
            </Field>
            <Field label="Mã thẻ từ*">
                <input
                    type="text"
                    name="card_code"
                    autocomplete="off"
                    maxlength=MAX_CUSTOMER_CARD_CODE_CHARS
                    bind:value=card_code
                />
            </Field>
            <Field label="SĐT*">
                <input
                    type="tel"
                    name="phone"
                    autocomplete="off"
                    maxlength=MAX_CUSTOMER_PHONE_CHARS
                    bind:value=phone
                />
            </Field>
            <Field label="Ngày sinh">
                <input type="date" name="birth_date" bind:value=birth_date />
            </Field>
            <div class="form-grid">
                <Field label="Giảm giờ %">
                    <input
                        type="text"
                        inputmode="numeric"
                        name="discount_game_pct"
                        bind:value=discount_game_pct
                    />
                </Field>
                <Field label="Giảm đồ %">
                    <input
                        type="text"
                        inputmode="numeric"
                        name="discount_product_pct"
                        bind:value=discount_product_pct
                    />
                </Field>
                <Field label="Tích lũy %">
                    <input
                        type="text"
                        inputmode="numeric"
                        name="accumulate_pct"
                        bind:value=accumulate_pct
                    />
                </Field>
            </div>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button
                type="submit"
                class="button button-primary button-block"
                disabled=move || is_saving.get()
            >
                "Lưu khách hàng"
            </button>
        </form>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::CustomerForm;
    use bia_core::ids::Id;

    use super::*;

    fn customer(name: &str, phone: &str, card_code: &str) -> CustomerWithSpending {
        CustomerWithSpending {
            customer: CustomerForm {
                name: name.to_owned(),
                card_code: card_code.to_owned(),
                phone: phone.to_owned(),
                birth_date: parse_birth_date("1990-05-17"),
                discount_game_pct: 10,
                discount_product_pct: 5,
                accumulate_pct: 2,
            }
            .into_customer(Id::from(format!("k-{card_code}"))),
            total_spent: 125_000,
        }
    }

    fn two_customers() -> Vec<CustomerWithSpending> {
        vec![
            customer("Nguyễn Văn Lân", "0912345678", "TV-01"),
            customer("Trần Thị Mai", "0987654321", "TV-02"),
        ]
    }

    fn names_found_by(query: &str) -> Vec<String> {
        filter_customers(&two_customers(), query)
            .into_iter()
            .map(|entry| entry.customer.name)
            .collect()
    }

    fn filled_fields() -> CustomerFields {
        CustomerFields {
            name: String::from(" Nguyễn Văn Lân "),
            card_code: String::from("TV-01 "),
            phone: String::from("0912345678"),
            birth_date: String::from("1990-05-17"),
            discount_game_pct: String::from("10"),
            discount_product_pct: String::from("5"),
            accumulate_pct: String::from("2"),
        }
    }

    fn problem_with(change: impl FnOnce(&mut CustomerFields)) -> String {
        let mut fields = filled_fields();
        change(&mut fields);
        fields_to_form(&fields).unwrap_err()
    }

    #[test]
    fn the_list_is_narrowed_by_name_phone_or_card_without_accents_and_empty_shows_all() {
        assert_eq!(
            [
                names_found_by(""),
                names_found_by("van lan"),
                names_found_by("0987"),
                names_found_by("TV-02"),
                names_found_by("khong co"),
            ],
            [
                vec![String::from("Nguyễn Văn Lân"), String::from("Trần Thị Mai")],
                vec![String::from("Nguyễn Văn Lân")],
                vec![String::from("Trần Thị Mai")],
                vec![String::from("Trần Thị Mai")],
                Vec::new(),
            ]
        );
    }

    #[test]
    fn a_complete_form_turns_into_a_trimmed_request() {
        assert_eq!(
            fields_to_form(&filled_fields()),
            Ok(CustomerForm {
                name: String::from("Nguyễn Văn Lân"),
                card_code: String::from("TV-01"),
                phone: String::from("0912345678"),
                birth_date: parse_birth_date("1990-05-17"),
                discount_game_pct: 10,
                discount_product_pct: 5,
                accumulate_pct: 2,
            })
        );
    }

    #[test]
    fn the_birth_date_and_the_percentages_may_stay_empty() {
        let form = fields_to_form(&CustomerFields {
            birth_date: String::new(),
            discount_game_pct: String::new(),
            discount_product_pct: String::from("  "),
            accumulate_pct: String::new(),
            ..filled_fields()
        })
        .unwrap();
        assert_eq!(
            (
                form.birth_date,
                form.discount_game_pct,
                form.discount_product_pct,
                form.accumulate_pct
            ),
            (None, 0, 0, 0)
        );
    }

    #[test]
    fn the_three_required_fields_are_named_when_missing() {
        assert_eq!(
            [
                problem_with(|fields| fields.name = String::from("  ")),
                problem_with(|fields| fields.card_code.clear()),
                problem_with(|fields| fields.phone.clear()),
            ],
            [
                String::from("Vui lòng nhập họ và tên"),
                String::from("Vui lòng nhập mã thẻ từ"),
                String::from("Vui lòng nhập số điện thoại"),
            ]
        );
    }

    #[test]
    fn a_bad_birth_date_or_percentage_names_its_field() {
        assert_eq!(
            [
                problem_with(|fields| fields.birth_date = String::from("17/05/1990")),
                problem_with(|fields| fields.discount_game_pct = String::from("101")),
                problem_with(|fields| fields.discount_product_pct = String::from("abc")),
                problem_with(|fields| fields.accumulate_pct = String::from("-1")),
            ],
            [
                String::from("Ngày sinh không hợp lệ"),
                String::from("Giảm giờ phải từ 0 đến 100 %"),
                String::from("Giảm đồ: nhập số phần trăm"),
                String::from("Tích lũy: nhập số phần trăm"),
            ]
        );
    }

    #[test]
    fn editing_starts_from_what_the_customer_has() {
        assert_eq!(
            fields_of_customer(&customer("Nguyễn Văn Lân", "0912345678", "TV-01").customer),
            CustomerFields {
                name: String::from("Nguyễn Văn Lân"),
                card_code: String::from("TV-01"),
                phone: String::from("0912345678"),
                birth_date: String::from("1990-05-17"),
                discount_game_pct: String::from("10"),
                discount_product_pct: String::from("5"),
                accumulate_pct: String::from("2"),
            }
        );
    }

    #[test]
    fn a_customer_without_a_birth_date_edits_with_an_empty_date() {
        let mut entry = customer("Trần Thị Mai", "0987654321", "TV-02");
        entry.customer.birth_date = None;
        assert_eq!(fields_of_customer(&entry.customer).birth_date, "");
    }

    #[test]
    fn hiding_a_customer_is_confirmed_by_name() {
        assert_eq!(
            describe_hide_question(&customer("Trần Thị Mai", "0987654321", "TV-02").customer),
            "Ẩn khách Trần Thị Mai?\nKhách sẽ không còn trong danh sách và không gán được cho phiên mới."
        );
    }
}
