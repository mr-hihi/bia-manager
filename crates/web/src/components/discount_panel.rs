use bia_core::bill::{
    DiscountSource, DiscountValue, GAME_DISCOUNT_LABEL, ManualDiscount, PRODUCT_DISCOUNT_LABEL,
    is_promotion_running, list_discount_sources,
};
use bia_core::catalog::{Catalog, Customer, PromoKind, Promotion, describe_percent_problem};
use bia_core::ids::{Id, UtcMs};
use bia_core::money::{MONEY_UNIT, Vnd, format_vnd};
use bia_core::ops::{Op, SetDiscounts};
use bia_core::perm;
use bia_core::state::Session;
use bia_core::text;
use leptos::prelude::*;

use crate::api::use_auth;
use crate::sync::{use_submit_op, use_sync};
use crate::ui::{Field, ToastKind, use_toast};

const MAX_CUSTOMER_RESULTS: usize = 6;
const NO_PROMOTION_KEY: &str = "";
const REASON_MISSING: &str = "Vui lòng nhập lý do giảm giá";
const THOUSANDS_MARKS: [char; 3] = ['.', ',', ' '];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscountChange {
    Customer(Option<Id>),
    Promotion(Option<Id>),
    Manual(Option<ManualDiscount>),
}

pub fn build_set_discounts_op(session: &Session, change: DiscountChange, at: UtcMs) -> Op {
    let mut discounts = SetDiscounts {
        session_id: session.id.clone(),
        customer_id: session.customer_id.clone(),
        promotion_id: session.promotion_id.clone(),
        manual: session.manual.clone(),
        at,
    };
    match change {
        DiscountChange::Customer(customer_id) => discounts.customer_id = customer_id,
        DiscountChange::Promotion(promotion_id) => discounts.promotion_id = promotion_id,
        DiscountChange::Manual(manual) => discounts.manual = manual,
    }
    Op::SetDiscounts(discounts)
}

fn is_discount_unchanged(session: &Session, change: &DiscountChange) -> bool {
    match change {
        DiscountChange::Customer(customer_id) => *customer_id == session.customer_id,
        DiscountChange::Promotion(promotion_id) => *promotion_id == session.promotion_id,
        DiscountChange::Manual(manual) => *manual == session.manual,
    }
}

pub fn search_customers(catalog: &Catalog, query: &str) -> Vec<Customer> {
    let folded_query = text::fold(query);
    if folded_query.is_empty() {
        return Vec::new();
    }
    catalog
        .customers
        .iter()
        .filter(|customer| customer.active && customer.matches_search(&folded_query))
        .take(MAX_CUSTOMER_RESULTS)
        .cloned()
        .collect()
}

pub fn list_promotion_choices(catalog: &Catalog, at: UtcMs, chosen: Option<&Id>) -> Vec<Promotion> {
    catalog
        .promotions
        .iter()
        .filter(|promotion| is_promotion_running(promotion, at) || Some(&promotion.id) == chosen)
        .cloned()
        .collect()
}

fn describe_promotion(promotion: &Promotion) -> String {
    let describe_value = |value: i64| match promotion.kind {
        PromoKind::Percent => format!("{value}%"),
        PromoKind::Amount => format!("{}{MONEY_UNIT}", format_vnd(value)),
    };
    format!(
        "{} · giờ {} · đồ {}",
        promotion.name,
        describe_value(promotion.game_value),
        describe_value(promotion.product_value)
    )
}

fn describe_customer(customer: &Customer) -> String {
    format!(
        "{} · Mã thẻ {} · {}",
        customer.name,
        customer.card_code,
        customer.describe_discounts()
    )
}

fn describe_chosen_customer(catalog: &Catalog, customer_id: &Id) -> String {
    catalog.customer(customer_id).map_or_else(
        || String::from("Khách không còn trong danh sách"),
        describe_customer,
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscountNotes {
    pub game: Option<String>,
    pub product: Option<String>,
}

impl DiscountNotes {
    pub fn note_for(&self, row_label: &str) -> Option<&str> {
        if row_label == GAME_DISCOUNT_LABEL {
            self.game.as_deref()
        } else if row_label == PRODUCT_DISCOUNT_LABEL {
            self.product.as_deref()
        } else {
            None
        }
    }
}

pub fn describe_discount_sources(session: &Session, catalog: &Catalog, at: UtcMs) -> DiscountNotes {
    let sources = list_discount_sources(&session.bill_input(catalog, at));
    let customer_name = session
        .customer_id
        .as_ref()
        .and_then(|customer_id| catalog.customer(customer_id))
        .map(|customer| customer.name.as_str());
    let promotion_name = session
        .promotion_id
        .as_ref()
        .and_then(|promotion_id| catalog.promotion(promotion_id))
        .map(|promotion| promotion.name.as_str());
    let describe_source = |source: &DiscountSource| match source {
        DiscountSource::Customer => format!("thẻ khách {}", customer_name.unwrap_or_default()),
        DiscountSource::Promotion => format!("CTKM {}", promotion_name.unwrap_or_default()),
        DiscountSource::Manual => String::from("giảm tay"),
    };
    let describe_part = |part: &[DiscountSource]| {
        (!part.is_empty()).then(|| {
            part.iter()
                .map(describe_source)
                .collect::<Vec<_>>()
                .join(" + ")
        })
    };
    DiscountNotes {
        game: describe_part(&sources.game),
        product: describe_part(&sources.product),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    None,
    Percent,
    Amount,
}

impl ValueKind {
    const ALL: [ValueKind; 3] = [ValueKind::None, ValueKind::Percent, ValueKind::Amount];

    fn key(self) -> &'static str {
        match self {
            ValueKind::None => "none",
            ValueKind::Percent => "percent",
            ValueKind::Amount => "amount",
        }
    }

    fn label(self) -> &'static str {
        match self {
            ValueKind::None => "Không giảm",
            ValueKind::Percent => "Giảm theo %",
            ValueKind::Amount => "Giảm số tiền",
        }
    }

    fn from_key(key: &str) -> ValueKind {
        ValueKind::ALL
            .into_iter()
            .find(|kind| kind.key() == key)
            .unwrap_or(ValueKind::None)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartFields {
    pub kind: ValueKind,
    pub value: String,
}

impl Default for PartFields {
    fn default() -> PartFields {
        PartFields {
            kind: ValueKind::None,
            value: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManualFields {
    pub game: PartFields,
    pub product: PartFields,
    pub reason: String,
}

fn fields_of_value(value: Option<DiscountValue>) -> PartFields {
    match value {
        Some(DiscountValue::Percent(percent)) => PartFields {
            kind: ValueKind::Percent,
            value: percent.to_string(),
        },
        Some(DiscountValue::Amount(amount)) => PartFields {
            kind: ValueKind::Amount,
            value: amount.to_string(),
        },
        None => PartFields::default(),
    }
}

pub fn fields_of_manual(manual: Option<&ManualDiscount>) -> ManualFields {
    match manual {
        Some(manual) => ManualFields {
            game: fields_of_value(manual.game),
            product: fields_of_value(manual.product),
            reason: manual.reason.clone(),
        },
        None => ManualFields::default(),
    }
}

fn parse_discount_value(label: &str, part: &PartFields) -> Result<Option<DiscountValue>, String> {
    let digits: String = part
        .value
        .chars()
        .filter(|mark| !THOUSANDS_MARKS.contains(mark))
        .collect();
    match part.kind {
        ValueKind::None => Ok(None),
        ValueKind::Percent => {
            let percent: u32 = digits
                .parse()
                .map_err(|_| format!("{label}: nhập số phần trăm"))?;
            if let Some(problem) = describe_percent_problem(label, percent) {
                return Err(problem);
            }
            Ok((percent > 0).then_some(DiscountValue::Percent(percent)))
        }
        ValueKind::Amount => {
            let amount = digits
                .parse::<u64>()
                .ok()
                .and_then(|amount| Vnd::try_from(amount).ok())
                .ok_or_else(|| format!("{label}: nhập số tiền"))?;
            Ok((amount > 0).then_some(DiscountValue::Amount(amount)))
        }
    }
}

pub fn parse_manual_discount(fields: &ManualFields) -> Result<Option<ManualDiscount>, String> {
    let game = parse_discount_value(GAME_DISCOUNT_LABEL, &fields.game)?;
    let product = parse_discount_value(PRODUCT_DISCOUNT_LABEL, &fields.product)?;
    if game.is_none() && product.is_none() {
        return Ok(None);
    }
    let reason = fields.reason.trim();
    if reason.is_empty() {
        return Err(String::from(REASON_MISSING));
    }
    Ok(Some(ManualDiscount {
        game,
        product,
        reason: reason.to_owned(),
    }))
}

#[component]
pub fn DiscountPanel(#[prop(into)] session: Signal<Option<Session>>) -> impl IntoView {
    let sync = use_sync();
    let auth = use_auth();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let apply = Callback::new(move |change: DiscountChange| {
        let Some(session) = session.get_untracked() else {
            return;
        };
        if is_discount_unchanged(&session, &change) {
            return;
        }
        let op = build_set_discounts_op(&session, change, sync.now());
        if !op
            .required_perms(Some(&session))
            .iter()
            .all(|code| auth.can(code))
        {
            toast.show(
                String::from("Bạn không có quyền đổi mục giảm giá này"),
                ToastKind::Error,
            );
            return;
        }
        submit_op(op);
    });
    let is_shown = move || {
        session.with(Option::is_some)
            && (auth.can(perm::BANHANG_GANKHACH)
                || auth.can(perm::BANHANG_SUKIEN)
                || auth.can(perm::BANHANG_GIAMGIA))
    };
    view! {
        <Show when=is_shown>
            <details class="discount-panel">
                <summary class="discount-summary">"Khuyến mãi & khách hàng"</summary>
                <Show when=move || auth.can(perm::BANHANG_GANKHACH)>
                    <CustomerPicker session apply />
                </Show>
                <Show when=move || auth.can(perm::BANHANG_SUKIEN)>
                    <PromotionPicker session apply />
                </Show>
                <Show when=move || auth.can(perm::BANHANG_GIAMGIA)>
                    <ManualDiscountForm session apply />
                </Show>
            </details>
        </Show>
    }
}

#[component]
fn CustomerPicker(
    session: Signal<Option<Session>>,
    apply: Callback<DiscountChange>,
) -> impl IntoView {
    let sync = use_sync();
    let query = RwSignal::new(String::new());
    let chosen = Memo::new(move |_| {
        session.with(|session| {
            session
                .as_ref()
                .and_then(|session| session.customer_id.clone())
        })
    });
    let found = Memo::new(move |_| {
        query.with(|query| {
            sync.catalog
                .with(|catalog| search_customers(catalog, query))
        })
    });
    let pick = Callback::new(move |customer_id: Id| {
        query.set(String::new());
        apply.run(DiscountChange::Customer(Some(customer_id)));
    });
    let results = move || {
        found
            .get()
            .into_iter()
            .map(|customer| {
                let label = describe_customer(&customer);
                let customer_id = customer.id;
                view! {
                    <li>
                        <button
                            type="button"
                            class="discount-result"
                            on:click=move |_| pick.run(customer_id.clone())
                        >
                            {label}
                        </button>
                    </li>
                }
            })
            .collect_view()
    };
    let is_search_empty =
        move || query.with(|query| !query.trim().is_empty()) && found.with(Vec::is_empty);
    view! {
        <section class="discount-block">
            <h3 class="discount-title">"Khách hàng"</h3>
            {move || match chosen.get() {
                Some(customer_id) => {
                    let label = sync
                        .catalog
                        .with(|catalog| describe_chosen_customer(catalog, &customer_id));
                    view! {
                        <div class="discount-chosen">
                            <span>{label}</span>
                            <button
                                type="button"
                                class="button button-ghost"
                                on:click=move |_| apply.run(DiscountChange::Customer(None))
                            >
                                "Bỏ khách"
                            </button>
                        </div>
                    }
                        .into_any()
                }
                None => {
                    view! {
                        <input
                            class="search-input"
                            type="search"
                            name="customer_search"
                            placeholder="Tìm khách theo tên, mã thẻ, số điện thoại"
                            bind:value=query
                        />
                        <ul class="discount-results">{results}</ul>
                        <Show when=is_search_empty>
                            <p class="empty-note">"Không tìm thấy khách"</p>
                        </Show>
                    }
                        .into_any()
                }
            }}
        </section>
    }
}

#[component]
fn PromotionPicker(
    session: Signal<Option<Session>>,
    apply: Callback<DiscountChange>,
) -> impl IntoView {
    let sync = use_sync();
    let chosen = Memo::new(move |_| {
        session.with(|session| {
            session
                .as_ref()
                .and_then(|session| session.promotion_id.clone())
        })
    });
    let choices = Memo::new(move |_| {
        let chosen = chosen.get();
        sync.catalog
            .with(|catalog| list_promotion_choices(catalog, sync.now(), chosen.as_ref()))
    });
    let options = move || {
        choices
            .get()
            .into_iter()
            .map(|promotion| {
                let label = describe_promotion(&promotion);
                let key = promotion.id.to_string();
                let promotion_id = promotion.id;
                let is_selected =
                    move || chosen.with(|chosen| chosen.as_ref() == Some(&promotion_id));
                view! {
                    <option value=key selected=is_selected>
                        {label}
                    </option>
                }
            })
            .collect_view()
    };
    view! {
        <section class="discount-block">
            <Field label="Chương trình khuyến mãi">
                <select
                    name="promotion"
                    on:change=move |event| {
                        let key = event_target_value(&event);
                        let promotion_id = (key != NO_PROMOTION_KEY).then(|| Id::from(key));
                        apply.run(DiscountChange::Promotion(promotion_id));
                    }
                >
                    <option value=NO_PROMOTION_KEY selected=move || chosen.with(Option::is_none)>
                        "Không áp dụng"
                    </option>
                    {options}
                </select>
            </Field>
        </section>
    }
}

#[component]
fn ManualPartFields(
    label: &'static str,
    field: &'static str,
    kind: RwSignal<String>,
    value: RwSignal<String>,
) -> impl IntoView {
    let kind_options = ValueKind::ALL
        .into_iter()
        .map(|option| {
            view! {
                <option value=option.key() selected=move || kind.with(|kind| kind == option.key())>
                    {option.label()}
                </option>
            }
        })
        .collect_view();
    let is_value_disabled = move || kind.with(|kind| ValueKind::from_key(kind) == ValueKind::None);
    view! {
        <div class="manual-part">
            <span class="field-label">{label}</span>
            <div class="manual-part-inputs">
                <select
                    name=format!("manual_{field}_kind")
                    on:change=move |event| kind.set(event_target_value(&event))
                >
                    {kind_options}
                </select>
                <input
                    type="text"
                    inputmode="numeric"
                    name=format!("manual_{field}_value")
                    disabled=is_value_disabled
                    bind:value=value
                />
            </div>
        </div>
    }
}

#[component]
fn ManualDiscountForm(
    session: Signal<Option<Session>>,
    apply: Callback<DiscountChange>,
) -> impl IntoView {
    let toast = use_toast();
    let game_kind = RwSignal::new(String::new());
    let game_value = RwSignal::new(String::new());
    let product_kind = RwSignal::new(String::new());
    let product_value = RwSignal::new(String::new());
    let reason = RwSignal::new(String::new());
    let manual = Memo::new(move |_| {
        session.with(|session| session.as_ref().and_then(|session| session.manual.clone()))
    });
    Effect::new(move |_| {
        let fields = fields_of_manual(manual.get().as_ref());
        game_kind.set(fields.game.kind.key().to_owned());
        game_value.set(fields.game.value);
        product_kind.set(fields.product.kind.key().to_owned());
        product_value.set(fields.product.value);
        reason.set(fields.reason);
    });
    let save = move |_| {
        let fields = ManualFields {
            game: PartFields {
                kind: ValueKind::from_key(&game_kind.get_untracked()),
                value: game_value.get_untracked(),
            },
            product: PartFields {
                kind: ValueKind::from_key(&product_kind.get_untracked()),
                value: product_value.get_untracked(),
            },
            reason: reason.get_untracked(),
        };
        match parse_manual_discount(&fields) {
            Ok(manual) => apply.run(DiscountChange::Manual(manual)),
            Err(problem) => toast.show(problem, ToastKind::Error),
        }
    };
    view! {
        <section class="discount-block">
            <h3 class="discount-title">"Giảm giá thủ công"</h3>
            <ManualPartFields
                label=GAME_DISCOUNT_LABEL
                field="game"
                kind=game_kind
                value=game_value
            />
            <ManualPartFields
                label=PRODUCT_DISCOUNT_LABEL
                field="product"
                kind=product_kind
                value=product_value
            />
            <Field label="Lý do giảm giá">
                <input type="text" name="manual_reason" bind:value=reason />
            </Field>
            <div class="row-actions">
                <button type="button" class="button button-primary" on:click=save>
                    "Áp dụng giảm giá"
                </button>
                <Show when=move || manual.with(Option::is_some)>
                    <button
                        type="button"
                        class="button button-ghost"
                        on:click=move |_| apply.run(DiscountChange::Manual(None))
                    >
                        "Bỏ giảm giá"
                    </button>
                </Show>
            </div>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::bill::compute_bill;
    use bia_core::catalog::CustomerForm;
    use bia_core::testkit::{self, ids, local_time, sample_catalog, state_after};

    use super::*;

    const SESSION: &str = "sess-a";

    fn customer(id: &str, name: &str, phone: &str, card_code: &str, is_active: bool) -> Customer {
        Customer {
            active: is_active,
            ..CustomerForm {
                name: name.to_owned(),
                card_code: card_code.to_owned(),
                phone: phone.to_owned(),
                birth_date: None,
                discount_game_pct: 10,
                discount_product_pct: 5,
                accumulate_pct: 2,
            }
            .into_customer(Id::from(id))
        }
    }

    fn catalog_with_customers() -> Catalog {
        Catalog {
            customers: vec![
                customer("k-1", "Nguyễn Văn Lân", "0912345678", "TV-01", true),
                customer("k-2", "Trần Thị Lan", "0987654321", "TV-02", true),
                customer("k-3", "Lê Văn Lân", "0900000000", "TV-03", false),
            ],
            ..sample_catalog()
        }
    }

    fn session_playing_one_hour() -> Session {
        state_after(vec![
            testkit::open_table(&sample_catalog(), SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::stop_table(SESSION, 1, local_time(15, 0)),
        ])
        .sessions[&Id::from(SESSION)]
            .clone()
    }

    fn session_with(
        customer_id: Option<&str>,
        promotion_id: Option<&str>,
        manual: Option<ManualDiscount>,
    ) -> Session {
        Session {
            customer_id: customer_id.map(Id::from),
            promotion_id: promotion_id.map(Id::from),
            manual,
            ..session_playing_one_hour()
        }
    }

    fn names_found_by(query: &str) -> Vec<String> {
        search_customers(&catalog_with_customers(), query)
            .into_iter()
            .map(|customer| customer.name)
            .collect()
    }

    fn manual_discount(
        game: Option<DiscountValue>,
        product: Option<DiscountValue>,
    ) -> ManualDiscount {
        ManualDiscount {
            game,
            product,
            reason: String::from("Khách quen"),
        }
    }

    fn fields(game: (ValueKind, &str), product: (ValueKind, &str), reason: &str) -> ManualFields {
        let part = |(kind, value): (ValueKind, &str)| PartFields {
            kind,
            value: value.to_owned(),
        };
        ManualFields {
            game: part(game),
            product: part(product),
            reason: reason.to_owned(),
        }
    }

    fn discounts_of(op: Op) -> SetDiscounts {
        match op {
            Op::SetDiscounts(discounts) => discounts,
            other => panic!("expected a discount change, got {}", other.kind()),
        }
    }

    #[test]
    fn customers_are_found_by_name_phone_or_card_without_accents_and_hidden_ones_are_skipped() {
        assert_eq!(
            [
                names_found_by("lan"),
                names_found_by("0987"),
                names_found_by("tv-01"),
                names_found_by("  VAN  "),
            ],
            [
                vec![String::from("Nguyễn Văn Lân"), String::from("Trần Thị Lan")],
                vec![String::from("Trần Thị Lan")],
                vec![String::from("Nguyễn Văn Lân")],
                vec![String::from("Nguyễn Văn Lân")],
            ]
        );
    }

    #[test]
    fn an_empty_search_lists_nobody_and_a_long_list_is_cut() {
        let many = Catalog {
            customers: (0..10)
                .map(|number| customer(&format!("k-{number}"), "Khách", "09", "TV", true))
                .collect(),
            ..sample_catalog()
        };
        assert_eq!(
            (names_found_by(" "), search_customers(&many, "khach").len()),
            (Vec::new(), MAX_CUSTOMER_RESULTS)
        );
    }

    #[test]
    fn only_promotions_running_now_are_offered_plus_the_one_already_chosen() {
        let mut catalog = sample_catalog();
        let running = catalog.promotions[0].clone();
        let ended = Promotion {
            id: Id::from("promo-ended"),
            ends_at: local_time(8, 0),
            ..running.clone()
        };
        let paused = Promotion {
            id: Id::from("promo-off"),
            active: false,
            ..running.clone()
        };
        catalog.promotions = vec![running, ended.clone(), paused];
        let ids_offered = |chosen: Option<&Id>| -> Vec<String> {
            list_promotion_choices(&catalog, local_time(15, 0), chosen)
                .into_iter()
                .map(|promotion| promotion.id.to_string())
                .collect()
        };
        assert_eq!(
            [ids_offered(None), ids_offered(Some(&ended.id))],
            [
                vec![String::from(ids::STUDENT_PROMOTION)],
                vec![
                    String::from(ids::STUDENT_PROMOTION),
                    String::from("promo-ended")
                ],
            ]
        );
    }

    #[test]
    fn a_promotion_reads_its_name_and_both_values() {
        let catalog = sample_catalog();
        let percent = catalog.promotions[0].clone();
        let amount = Promotion {
            kind: PromoKind::Amount,
            game_value: 10_000,
            product_value: 0,
            ..percent.clone()
        };
        assert_eq!(
            [describe_promotion(&percent), describe_promotion(&amount)],
            [
                String::from("Học Sinh · giờ 15% · đồ 0%"),
                String::from("Học Sinh · giờ 10.000đ · đồ 0đ"),
            ]
        );
    }

    #[test]
    fn changing_one_discount_keeps_the_other_two() {
        let session = session_with(
            Some("k-1"),
            Some(ids::STUDENT_PROMOTION),
            Some(manual_discount(Some(DiscountValue::Percent(10)), None)),
        );
        let changed =
            |change| discounts_of(build_set_discounts_op(&session, change, local_time(15, 5)));
        let customer_removed = changed(DiscountChange::Customer(None));
        let promotion_removed = changed(DiscountChange::Promotion(None));
        let manual_removed = changed(DiscountChange::Manual(None));
        assert_eq!(
            [
                (
                    customer_removed.customer_id,
                    customer_removed.promotion_id.is_some(),
                    customer_removed.manual.is_some()
                ),
                (
                    promotion_removed.customer_id.clone(),
                    promotion_removed.promotion_id.is_some(),
                    promotion_removed.manual.is_some()
                ),
                (
                    manual_removed.customer_id.clone(),
                    manual_removed.promotion_id.is_some(),
                    manual_removed.manual.is_some()
                ),
            ],
            [
                (None, true, true),
                (Some(Id::from("k-1")), false, true),
                (Some(Id::from("k-1")), true, false),
            ]
        );
    }

    #[test]
    fn a_discount_change_names_the_session_and_the_moment() {
        let discounts = discounts_of(build_set_discounts_op(
            &session_playing_one_hour(),
            DiscountChange::Customer(Some(Id::from("k-2"))),
            local_time(15, 5),
        ));
        assert_eq!(
            (discounts.session_id, discounts.customer_id, discounts.at),
            (Id::from(SESSION), Some(Id::from("k-2")), local_time(15, 5))
        );
    }

    #[test]
    fn each_change_needs_only_the_permission_of_the_discount_it_changes() {
        let session = session_with(
            Some("k-1"),
            None,
            Some(manual_discount(Some(DiscountValue::Percent(10)), None)),
        );
        let perms_after = |change| {
            build_set_discounts_op(&session, change, local_time(15, 5))
                .required_perms(Some(&session))
        };
        assert_eq!(
            [
                perms_after(DiscountChange::Customer(None)),
                perms_after(DiscountChange::Promotion(Some(Id::from(
                    ids::STUDENT_PROMOTION
                )))),
                perms_after(DiscountChange::Manual(None)),
            ],
            [
                vec![perm::BANHANG_GANKHACH],
                vec![perm::BANHANG_SUKIEN],
                vec![perm::BANHANG_GIAMGIA],
            ]
        );
    }

    #[test]
    fn a_change_that_sets_what_the_session_already_holds_is_unchanged() {
        let manual = manual_discount(Some(DiscountValue::Percent(10)), None);
        let session = session_with(Some("k-1"), None, Some(manual.clone()));
        assert_eq!(
            [
                DiscountChange::Customer(Some(Id::from("k-1"))),
                DiscountChange::Promotion(None),
                DiscountChange::Manual(Some(manual)),
                DiscountChange::Customer(None),
                DiscountChange::Promotion(Some(Id::from(ids::STUDENT_PROMOTION))),
                DiscountChange::Manual(None),
            ]
            .map(|change| is_discount_unchanged(&session, &change)),
            [true, true, true, false, false, false]
        );
    }

    #[test]
    fn a_session_with_a_card_and_a_promotion_names_the_larger_source_per_part() {
        let catalog = catalog_with_customers();
        let notes =
            |session: &Session| describe_discount_sources(session, &catalog, local_time(15, 5));
        assert_eq!(
            [
                notes(&session_with(Some("k-1"), None, None)),
                notes(&session_with(
                    Some("k-1"),
                    Some(ids::STUDENT_PROMOTION),
                    None
                )),
                notes(&session_with(
                    None,
                    None,
                    Some(manual_discount(Some(DiscountValue::Amount(5_000)), None))
                )),
                notes(&session_playing_one_hour()),
            ],
            [
                DiscountNotes {
                    game: Some(String::from("thẻ khách Nguyễn Văn Lân")),
                    product: None
                },
                DiscountNotes {
                    game: Some(String::from("CTKM Học Sinh")),
                    product: None
                },
                DiscountNotes {
                    game: Some(String::from("giảm tay")),
                    product: None
                },
                DiscountNotes::default(),
            ]
        );
    }

    #[test]
    fn a_note_belongs_to_the_row_of_its_part_only() {
        let notes = DiscountNotes {
            game: Some(String::from("giảm tay")),
            product: Some(String::from("CTKM Học Sinh")),
        };
        assert_eq!(
            ["Tiền giờ", GAME_DISCOUNT_LABEL, PRODUCT_DISCOUNT_LABEL]
                .map(|label| notes.note_for(label)),
            [None, Some("giảm tay"), Some("CTKM Học Sinh")]
        );
    }

    #[test]
    fn applying_a_customer_lowers_the_bill_by_their_percentage() {
        let catalog = catalog_with_customers();
        let session = session_playing_one_hour();
        let discounts = discounts_of(build_set_discounts_op(
            &session,
            DiscountChange::Customer(Some(Id::from("k-1"))),
            local_time(15, 5),
        ));
        let with_customer = Session {
            customer_id: discounts.customer_id,
            ..session.clone()
        };
        let total = |session: &Session| {
            compute_bill(&session.bill_input(&catalog, local_time(15, 5))).total
        };
        assert_eq!((total(&session), total(&with_customer)), (56_000, 50_000));
    }

    #[test]
    fn a_manual_discount_reads_percent_and_money_with_thousand_marks() {
        assert_eq!(
            parse_manual_discount(&fields(
                (ValueKind::Percent, "10"),
                (ValueKind::Amount, "12.500"),
                "  Khách quen "
            )),
            Ok(Some(ManualDiscount {
                game: Some(DiscountValue::Percent(10)),
                product: Some(DiscountValue::Amount(12_500)),
                reason: String::from("Khách quen"),
            }))
        );
    }

    #[test]
    fn a_manual_discount_of_nothing_is_no_discount_and_needs_no_reason() {
        assert_eq!(
            [
                parse_manual_discount(&ManualFields::default()),
                parse_manual_discount(&fields(
                    (ValueKind::Percent, "0"),
                    (ValueKind::Amount, "0"),
                    ""
                )),
            ],
            [Ok(None), Ok(None)]
        );
    }

    #[test]
    fn a_manual_discount_needs_a_reason() {
        assert_eq!(
            parse_manual_discount(&fields(
                (ValueKind::Percent, "10"),
                (ValueKind::None, ""),
                "  "
            )),
            Err(String::from("Vui lòng nhập lý do giảm giá"))
        );
    }

    #[test]
    fn a_manual_value_that_is_not_a_number_or_is_too_large_is_refused_with_its_part() {
        let problem = |game: (ValueKind, &str), product: (ValueKind, &str)| {
            parse_manual_discount(&fields(game, product, "Khách quen")).unwrap_err()
        };
        assert_eq!(
            [
                problem((ValueKind::Percent, "101"), (ValueKind::None, "")),
                problem((ValueKind::Percent, "abc"), (ValueKind::None, "")),
                problem((ValueKind::None, ""), (ValueKind::Amount, "-5000")),
                problem((ValueKind::None, ""), (ValueKind::Amount, "")),
            ],
            [
                String::from("Giảm giờ phải từ 0 đến 100 %"),
                String::from("Giảm giờ: nhập số phần trăm"),
                String::from("Giảm đồ: nhập số tiền"),
                String::from("Giảm đồ: nhập số tiền"),
            ]
        );
    }

    #[test]
    fn the_form_is_filled_from_the_manual_discount_the_session_holds() {
        assert_eq!(
            [
                fields_of_manual(None),
                fields_of_manual(Some(&manual_discount(
                    Some(DiscountValue::Percent(10)),
                    Some(DiscountValue::Amount(5_000))
                ))),
            ],
            [
                ManualFields::default(),
                fields(
                    (ValueKind::Percent, "10"),
                    (ValueKind::Amount, "5000"),
                    "Khách quen"
                ),
            ]
        );
    }

    #[test]
    fn a_value_kind_is_found_from_its_key_and_unknown_keys_mean_none() {
        assert_eq!(
            ["none", "percent", "amount", "other"].map(ValueKind::from_key),
            [
                ValueKind::None,
                ValueKind::Percent,
                ValueKind::Amount,
                ValueKind::None
            ]
        );
    }
}
