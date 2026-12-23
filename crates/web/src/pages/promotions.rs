use bia_core::bill::is_promotion_running;
use bia_core::catalog::{Catalog, PromoKind, Promotion, PromotionForm, describe_percent_problem};
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::money::{MONEY_UNIT, format_vnd};
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RowActions, SaveRequest, Switch,
    delete_entity, parse_optional_vnd, require_name, save_entity,
};
use crate::sync::{use_sync, use_ticking_now};
use crate::ui::{
    ALL_CHIP_KEY, ChipOption, Chips, ChoiceSelect, ConfirmDialog, Field, RequirePerm, Sheet,
    use_toast,
};

const PROMOTION_PATHS: EntityPaths = EntityPaths {
    collection: paths::ADMIN_PROMOTIONS,
    item: paths::ADMIN_PROMOTION,
};
const NAME_LABEL: &str = "Tên khuyến mãi";
const GAME_VALUE_LABEL: &str = "Giá trị giờ";
const PRODUCT_VALUE_LABEL: &str = "Giá trị đồ";
const KIND_PERCENT_KEY: &str = "percent";
const KIND_AMOUNT_KEY: &str = "amount";
const KIND_MISSING: &str = "Vui lòng chọn loại giảm";
const START_INVALID: &str = "Thời gian bắt đầu không hợp lệ";
const END_INVALID: &str = "Thời gian kết thúc không hợp lệ";
const PERIOD_REVERSED: &str = "Thời gian bắt đầu phải trước thời gian kết thúc";
const ALL_CATEGORIES: &str = "Tất cả danh mục";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromoStatus {
    Running,
    Upcoming,
    Ended,
    Off,
}

impl PromoStatus {
    const ALL: [PromoStatus; 4] = [
        PromoStatus::Running,
        PromoStatus::Upcoming,
        PromoStatus::Ended,
        PromoStatus::Off,
    ];

    fn key(self) -> &'static str {
        match self {
            PromoStatus::Running => "running",
            PromoStatus::Upcoming => "upcoming",
            PromoStatus::Ended => "ended",
            PromoStatus::Off => "off",
        }
    }

    fn label(self) -> &'static str {
        match self {
            PromoStatus::Running => "Đang chạy",
            PromoStatus::Upcoming => "Sắp tới",
            PromoStatus::Ended => "Hết hạn",
            PromoStatus::Off => "Đã tắt",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PromoRow {
    promotion: Promotion,
    status: PromoStatus,
    scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PromoFields {
    name: String,
    kind_key: String,
    starts_at: String,
    ends_at: String,
    game_value: String,
    product_value: String,
    category_keys: Vec<String>,
    active: bool,
}

impl PromoFields {
    fn blank(clock: &LocalClock, now: UtcMs) -> PromoFields {
        PromoFields {
            name: String::new(),
            kind_key: KIND_PERCENT_KEY.to_owned(),
            starts_at: clock.format_date_time_input(now),
            ends_at: String::new(),
            game_value: String::new(),
            product_value: String::new(),
            category_keys: Vec::new(),
            active: true,
        }
    }

    fn of_promotion(promotion: &Promotion, clock: &LocalClock) -> PromoFields {
        PromoFields {
            name: promotion.name.clone(),
            kind_key: describe_kind_key(promotion.kind).to_owned(),
            starts_at: clock.format_date_time_input(promotion.starts_at),
            ends_at: clock.format_date_time_input(promotion.ends_at),
            game_value: promotion.game_value.to_string(),
            product_value: promotion.product_value.to_string(),
            category_keys: promotion
                .category_ids
                .iter()
                .map(|id| id.to_string())
                .collect(),
            active: promotion.active,
        }
    }
}

fn describe_kind_key(kind: PromoKind) -> &'static str {
    match kind {
        PromoKind::Percent => KIND_PERCENT_KEY,
        PromoKind::Amount => KIND_AMOUNT_KEY,
    }
}

fn parse_kind(key: &str) -> Result<PromoKind, String> {
    match key {
        KIND_PERCENT_KEY => Ok(PromoKind::Percent),
        KIND_AMOUNT_KEY => Ok(PromoKind::Amount),
        _ => Err(KIND_MISSING.to_owned()),
    }
}

fn build_kind_options() -> Vec<ChipOption> {
    [
        (KIND_PERCENT_KEY, "Giảm theo %"),
        (KIND_AMOUNT_KEY, "Giảm theo số tiền"),
    ]
    .into_iter()
    .map(|(key, label)| ChipOption {
        key: key.to_owned(),
        label: label.to_owned(),
        count: None,
    })
    .collect()
}

fn parse_value(kind: PromoKind, label: &str, text: &str) -> Result<i64, String> {
    let value = parse_optional_vnd(label, text)?.unwrap_or_default();
    if kind == PromoKind::Percent {
        let percent = u32::try_from(value).unwrap_or(u32::MAX);
        if let Some(problem) = describe_percent_problem(label, percent) {
            return Err(problem);
        }
    }
    Ok(value)
}

fn fields_to_form(fields: &PromoFields, clock: &LocalClock) -> Result<PromotionForm, String> {
    let name = require_name(NAME_LABEL, &fields.name)?;
    let kind = parse_kind(&fields.kind_key)?;
    let starts_at = clock
        .parse_date_time(&fields.starts_at)
        .ok_or_else(|| START_INVALID.to_owned())?;
    let ends_at = clock
        .parse_date_time(&fields.ends_at)
        .ok_or_else(|| END_INVALID.to_owned())?;
    if starts_at >= ends_at {
        return Err(PERIOD_REVERSED.to_owned());
    }
    Ok(PromotionForm {
        name,
        kind,
        starts_at,
        ends_at,
        game_value: parse_value(kind, GAME_VALUE_LABEL, &fields.game_value)?,
        product_value: parse_value(kind, PRODUCT_VALUE_LABEL, &fields.product_value)?,
        category_ids: fields
            .category_keys
            .iter()
            .map(|key| Id::from(key.as_str()))
            .collect(),
        active: fields.active,
    })
}

fn toggle_key(keys: &mut Vec<String>, key: &str, is_on: bool) {
    keys.retain(|existing| existing != key);
    if is_on {
        keys.push(key.to_owned());
    }
}

fn promo_status(promotion: &Promotion, now: UtcMs) -> PromoStatus {
    if !promotion.active {
        return PromoStatus::Off;
    }
    if is_promotion_running(promotion, now) {
        return PromoStatus::Running;
    }
    if now < promotion.starts_at {
        return PromoStatus::Upcoming;
    }
    PromoStatus::Ended
}

fn describe_values(promotion: &Promotion) -> String {
    let describe = |value: i64| match promotion.kind {
        PromoKind::Percent => format!("{value} %"),
        PromoKind::Amount => format!("{} {MONEY_UNIT}", format_vnd(value)),
    };
    format!(
        "Giờ {} • Đồ {}",
        describe(promotion.game_value),
        describe(promotion.product_value)
    )
}

fn describe_scope(promotion: &Promotion, catalog: &Catalog) -> String {
    if promotion.category_ids.is_empty() {
        return ALL_CATEGORIES.to_owned();
    }
    promotion
        .category_ids
        .iter()
        .filter_map(|id| {
            catalog
                .categories
                .iter()
                .find(|category| &category.id == id)
                .map(|category| category.name.as_str())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn describe_delete_question(promotion: &Promotion) -> String {
    format!(
        "Xóa khuyến mãi {}?\nKhuyến mãi đã dùng cho hóa đơn được tắt thay vì xóa.",
        promotion.name
    )
}

fn build_promo_chips(promotions: &[Promotion], now: UtcMs) -> Vec<ChipOption> {
    let all = ChipOption {
        key: ALL_CHIP_KEY.to_owned(),
        label: String::from("Tất cả"),
        count: Some(promotions.len()),
    };
    let by_status = PromoStatus::ALL.into_iter().map(|status| ChipOption {
        key: status.key().to_owned(),
        label: status.label().to_owned(),
        count: Some(
            promotions
                .iter()
                .filter(|promotion| promo_status(promotion, now) == status)
                .count(),
        ),
    });
    std::iter::once(all).chain(by_status).collect()
}

fn build_promo_rows(catalog: &Catalog, status_key: &str, now: UtcMs) -> Vec<PromoRow> {
    let mut promotions: Vec<&Promotion> = catalog
        .promotions
        .iter()
        .filter(|promotion| {
            status_key == ALL_CHIP_KEY || promo_status(promotion, now).key() == status_key
        })
        .collect();
    promotions.sort_by_key(|promotion| std::cmp::Reverse(promotion.starts_at));
    promotions
        .into_iter()
        .map(|promotion| PromoRow {
            promotion: promotion.clone(),
            status: promo_status(promotion, now),
            scope: describe_scope(promotion, catalog),
        })
        .collect()
}

#[component]
pub fn PromotionsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_GIAMGIA>
            <Promotions />
        </RequirePerm>
    }
}

#[component]
fn Promotions() -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let now = use_ticking_now();
    let status_key = RwSignal::new(String::new());
    let chips = Memo::new(move |_| {
        sync.catalog
            .with(|catalog| build_promo_chips(&catalog.promotions, now.get()))
    });
    let rows = Memo::new(move |_| {
        status_key.with(|key| {
            sync.catalog
                .with(|catalog| build_promo_rows(catalog, key, now.get()))
        })
    });
    let selected = RwSignal::new(None::<Promotion>);
    let is_create_open = RwSignal::new(false);
    let is_edit_open = RwSignal::new(false);
    let is_delete_open = RwSignal::new(false);
    let delete_message = Signal::derive(move || {
        selected.with(|promotion| {
            promotion
                .as_ref()
                .map(describe_delete_question)
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(promotion) = selected.get_untracked() else {
            return;
        };
        delete_entity(DeleteRequest {
            api,
            toast,
            path: fill_path_id(PROMOTION_PATHS.item, &promotion.id),
            done_message: format!("Đã xóa hoặc tắt khuyến mãi {}", promotion.name),
        });
    });
    let open_edit = Callback::new(move |promotion: Promotion| {
        selected.set(Some(promotion));
        is_edit_open.set(true);
    });
    let open_delete = Callback::new(move |promotion: Promotion| {
        selected.set(Some(promotion));
        is_delete_open.set(true);
    });
    view! {
        <section class="promotions-page">
            <header class="page-header">
                <h1>"Khuyến mãi"</h1>
                <button
                    type="button"
                    class="button button-primary"
                    on:click=move |_| is_create_open.set(true)
                >
                    "Thêm khuyến mãi"
                </button>
            </header>
            <Chips options=chips selected=status_key />
            {move || {
                let rows = rows.get();
                if rows.is_empty() {
                    return view! { <p class="empty-state">"Không có khuyến mãi nào"</p> }
                        .into_any();
                }
                let cards = rows
                    .into_iter()
                    .map(|row| view! { <PromoCard row open_edit open_delete /> })
                    .collect_view();
                view! { <ul class="entity-list">{cards}</ul> }.into_any()
            }}
            <Sheet open=is_create_open title="Thêm khuyến mãi">
                <PromoEditor open=is_create_open editing=Signal::stored(None::<Promotion>) />
            </Sheet>
            <Sheet open=is_edit_open title="Sửa khuyến mãi">
                <PromoEditor open=is_edit_open editing=selected />
            </Sheet>
            <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
        </section>
    }
}

#[component]
fn PromoCard(
    row: PromoRow,
    open_edit: Callback<Promotion>,
    open_delete: Callback<Promotion>,
) -> impl IntoView {
    let sync = use_sync();
    let PromoRow {
        promotion,
        status,
        scope,
    } = row;
    let period = sync.catalog.with(|catalog| {
        let clock = catalog.clock();
        format!(
            "{} → {}",
            clock.describe_date_time(promotion.starts_at),
            clock.describe_date_time(promotion.ends_at)
        )
    });
    let values = describe_values(&promotion);
    let status_class = if status == PromoStatus::Running {
        "badge badge-info"
    } else {
        "badge badge-muted"
    };
    let edit_target = promotion.clone();
    let delete_target = promotion.clone();
    view! {
        <li class="card entity-card">
            <div class="entity-main">
                <span class="entity-name">{promotion.name.clone()}</span>
                <span class="entity-badges">
                    <span class=status_class>{status.label()}</span>
                </span>
                <span class="entity-meta">{period}</span>
                <span class="entity-meta">{values}</span>
                <span class="entity-meta">{scope}</span>
            </div>
            <RowActions
                on_edit=Callback::new(move |()| open_edit.run(edit_target.clone()))
                on_delete=Callback::new(move |()| open_delete.run(delete_target.clone()))
            />
        </li>
    }
}

#[derive(Clone, Copy)]
struct PromoInputs {
    name: RwSignal<String>,
    kind_key: RwSignal<String>,
    starts_at: RwSignal<String>,
    ends_at: RwSignal<String>,
    game_value: RwSignal<String>,
    product_value: RwSignal<String>,
    category_keys: RwSignal<Vec<String>>,
    active: RwSignal<bool>,
}

impl PromoInputs {
    fn new() -> PromoInputs {
        PromoInputs {
            name: RwSignal::new(String::new()),
            kind_key: RwSignal::new(String::new()),
            starts_at: RwSignal::new(String::new()),
            ends_at: RwSignal::new(String::new()),
            game_value: RwSignal::new(String::new()),
            product_value: RwSignal::new(String::new()),
            category_keys: RwSignal::new(Vec::new()),
            active: RwSignal::new(true),
        }
    }

    fn show(&self, fields: PromoFields) {
        self.name.set(fields.name);
        self.kind_key.set(fields.kind_key);
        self.starts_at.set(fields.starts_at);
        self.ends_at.set(fields.ends_at);
        self.game_value.set(fields.game_value);
        self.product_value.set(fields.product_value);
        self.category_keys.set(fields.category_keys);
        self.active.set(fields.active);
    }

    fn read(&self) -> PromoFields {
        PromoFields {
            name: self.name.get_untracked(),
            kind_key: self.kind_key.get_untracked(),
            starts_at: self.starts_at.get_untracked(),
            ends_at: self.ends_at.get_untracked(),
            game_value: self.game_value.get_untracked(),
            product_value: self.product_value.get_untracked(),
            category_keys: self.category_keys.get_untracked(),
            active: self.active.get_untracked(),
        }
    }
}

#[component]
fn PromoEditor(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<Promotion>>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let editor = EditorState::new(open);
    let inputs = PromoInputs::new();
    let kind_options = Signal::stored(build_kind_options());
    Effect::new(move |_| {
        if open.get() {
            let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
            let fields = editing.get_untracked().map_or_else(
                || PromoFields::blank(&clock, sync.now()),
                |promotion| PromoFields::of_promotion(&promotion, &clock),
            );
            inputs.show(fields);
            editor.error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
        let form = match fields_to_form(&inputs.read(), &clock) {
            Ok(form) => form,
            Err(problem) => return editor.reject(problem),
        };
        save_entity(
            editor,
            SaveRequest {
                api,
                toast,
                paths: PROMOTION_PATHS,
                editing_id: editing.get_untracked().map(|promotion| promotion.id),
                saved_message: format!("Đã lưu khuyến mãi {}", form.name),
                form,
            },
        );
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label=NAME_LABEL>
                <input type="text" name="name" bind:value=inputs.name />
            </Field>
            <Field label="Loại giảm">
                <ChoiceSelect
                    selected=inputs.kind_key
                    name="kind"
                    all_label="Chọn loại giảm"
                    options=kind_options
                />
            </Field>
            <div class="form-grid">
                <Field label="Từ lúc">
                    <input type="datetime-local" name="starts_at" bind:value=inputs.starts_at />
                </Field>
                <Field label="Đến lúc">
                    <input type="datetime-local" name="ends_at" bind:value=inputs.ends_at />
                </Field>
            </div>
            <div class="form-grid">
                <Field label=GAME_VALUE_LABEL>
                    <input
                        type="text"
                        inputmode="numeric"
                        name="game_value"
                        bind:value=inputs.game_value
                    />
                </Field>
                <Field label=PRODUCT_VALUE_LABEL>
                    <input
                        type="text"
                        inputmode="numeric"
                        name="product_value"
                        bind:value=inputs.product_value
                    />
                </Field>
            </div>
            <CategoryChecklist selected=inputs.category_keys />
            <Switch label="Đang bật" name="active" checked=inputs.active />
            <EditorFooter editor submit_label="Lưu khuyến mãi" />
        </form>
    }
}

#[component]
fn CategoryChecklist(selected: RwSignal<Vec<String>>) -> impl IntoView {
    let sync = use_sync();
    let boxes = move || {
        sync.catalog.with(|catalog| {
            catalog
                .categories
                .iter()
                .map(|category| {
                    let key = category.id.to_string();
                    let is_checked = {
                        let key = key.clone();
                        move || selected.with(|keys| keys.contains(&key))
                    };
                    let change = {
                        let key = key.clone();
                        move |event: web_sys::Event| {
                            selected
                                .update(|keys| toggle_key(keys, &key, event_target_checked(&event)))
                        }
                    };
                    view! {
                        <label class="checkbox-field">
                            <input type="checkbox" prop:checked=is_checked on:change=change />
                            <span>{category.name.clone()}</span>
                        </label>
                    }
                })
                .collect_view()
        })
    };
    view! {
        <fieldset class="promo-categories">
            <legend>"Danh mục áp dụng cho đồ"</legend>
            <p class="settings-hint">"Không chọn danh mục nào là áp dụng cho tất cả món."</p>
            {boxes}
        </fieldset>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::Category;

    use super::*;

    const NOW: UtcMs = UtcMs(1_800_000_000_000);
    const HOUR_MS: i64 = 3_600_000;

    fn promotion(id: &str, offset_start_h: i64, offset_end_h: i64, active: bool) -> Promotion {
        Promotion {
            id: Id::from(id),
            name: format!("CTKM {id}"),
            kind: PromoKind::Percent,
            starts_at: UtcMs(NOW.0 + offset_start_h * HOUR_MS),
            ends_at: UtcMs(NOW.0 + offset_end_h * HOUR_MS),
            game_value: 15,
            product_value: 5,
            category_ids: Vec::new(),
            active,
        }
    }

    fn promo_catalog() -> Catalog {
        Catalog {
            categories: vec![
                Category {
                    id: Id::from("drinks"),
                    name: String::from("Đồ uống"),
                    sort: 1,
                },
                Category {
                    id: Id::from("food"),
                    name: String::from("Đồ ăn"),
                    sort: 2,
                },
            ],
            promotions: vec![
                promotion("running", -1, 1, true),
                promotion("upcoming", 2, 4, true),
                promotion("ended", -5, -3, true),
                promotion("off", -1, 1, false),
            ],
            ..Catalog::default()
        }
    }

    fn filled_fields() -> PromoFields {
        PromoFields {
            name: String::from(" Học Sinh "),
            kind_key: String::from(KIND_PERCENT_KEY),
            starts_at: String::from("2026-12-01T08:00"),
            ends_at: String::from("2026-12-31T23:59"),
            game_value: String::from("15"),
            product_value: String::new(),
            category_keys: vec![String::from("drinks")],
            active: true,
        }
    }

    fn problem_with(change: fn(&mut PromoFields)) -> String {
        let mut fields = filled_fields();
        change(&mut fields);
        fields_to_form(&fields, &LocalClock::default()).unwrap_err()
    }

    #[test]
    fn a_promotion_is_running_upcoming_ended_or_switched_off() {
        let statuses: Vec<PromoStatus> = promo_catalog()
            .promotions
            .iter()
            .map(|promotion| promo_status(promotion, NOW))
            .collect();
        assert_eq!(
            statuses,
            vec![
                PromoStatus::Running,
                PromoStatus::Upcoming,
                PromoStatus::Ended,
                PromoStatus::Off
            ]
        );
    }

    #[test]
    fn the_chips_count_each_status() {
        let counts: Vec<(String, Option<usize>)> =
            build_promo_chips(&promo_catalog().promotions, NOW)
                .into_iter()
                .map(|chip| (chip.label, chip.count))
                .collect();
        assert_eq!(
            counts,
            vec![
                (String::from("Tất cả"), Some(4)),
                (String::from("Đang chạy"), Some(1)),
                (String::from("Sắp tới"), Some(1)),
                (String::from("Hết hạn"), Some(1)),
                (String::from("Đã tắt"), Some(1)),
            ]
        );
    }

    #[test]
    fn a_status_filter_keeps_the_newest_start_first() {
        let names = |key: &str| -> Vec<String> {
            build_promo_rows(&promo_catalog(), key, NOW)
                .into_iter()
                .map(|row| row.promotion.name)
                .collect()
        };
        assert_eq!(
            [names(ALL_CHIP_KEY), names("upcoming"), names("off")],
            [
                vec!["CTKM upcoming", "CTKM running", "CTKM off", "CTKM ended"],
                vec!["CTKM upcoming"],
                vec!["CTKM off"],
            ]
        );
    }

    #[test]
    fn the_scope_names_the_categories_or_says_all() {
        let catalog = promo_catalog();
        let narrowed = Promotion {
            category_ids: vec![Id::from("food"), Id::from("drinks")],
            ..promotion("scoped", 0, 1, true)
        };
        assert_eq!(
            [
                describe_scope(&catalog.promotions[0], &catalog),
                describe_scope(&narrowed, &catalog),
            ],
            [
                String::from("Tất cả danh mục"),
                String::from("Đồ ăn, Đồ uống")
            ]
        );
    }

    #[test]
    fn the_values_read_as_percent_or_dong() {
        let by_amount = Promotion {
            kind: PromoKind::Amount,
            game_value: 10_000,
            product_value: 0,
            ..promotion("amount", 0, 1, true)
        };
        assert_eq!(
            [
                describe_values(&promotion("percent", 0, 1, true)),
                describe_values(&by_amount),
            ],
            ["Giờ 15 % • Đồ 5 %", "Giờ 10.000 đ • Đồ 0 đ"]
        );
    }

    #[test]
    fn a_complete_form_turns_into_a_request_in_club_time() {
        let clock = LocalClock::default();
        assert_eq!(
            fields_to_form(&filled_fields(), &clock),
            Ok(PromotionForm {
                name: String::from("Học Sinh"),
                kind: PromoKind::Percent,
                starts_at: clock.parse_date_time("2026-12-01T08:00").unwrap(),
                ends_at: clock.parse_date_time("2026-12-31T23:59").unwrap(),
                game_value: 15,
                product_value: 0,
                category_ids: vec![Id::from("drinks")],
                active: true,
            })
        );
    }

    #[test]
    fn a_form_with_a_bad_field_says_which() {
        assert_eq!(
            [
                problem_with(|fields| fields.name = String::new()),
                problem_with(|fields| fields.kind_key = String::new()),
                problem_with(|fields| fields.starts_at = String::new()),
                problem_with(|fields| fields.ends_at = String::from("abc")),
                problem_with(|fields| fields.ends_at = String::from("2026-12-01T08:00")),
                problem_with(|fields| fields.game_value = String::from("101")),
                problem_with(|fields| fields.product_value = String::from("x")),
            ],
            [
                "Vui lòng nhập tên khuyến mãi",
                "Vui lòng chọn loại giảm",
                "Thời gian bắt đầu không hợp lệ",
                "Thời gian kết thúc không hợp lệ",
                "Thời gian bắt đầu phải trước thời gian kết thúc",
                "Giá trị giờ phải từ 0 đến 100 %",
                "Giá trị đồ không hợp lệ",
            ]
        );
    }

    #[test]
    fn an_amount_promotion_may_exceed_one_hundred() {
        let form = fields_to_form(
            &PromoFields {
                kind_key: String::from(KIND_AMOUNT_KEY),
                game_value: String::from("10.000"),
                ..filled_fields()
            },
            &LocalClock::default(),
        )
        .unwrap();
        assert_eq!((form.kind, form.game_value), (PromoKind::Amount, 10_000));
    }

    #[test]
    fn an_existing_promotion_fills_the_form_back_in() {
        let clock = LocalClock::default();
        let existing = Promotion {
            starts_at: clock.parse_date_time("2026-12-01T08:00").unwrap(),
            ends_at: clock.parse_date_time("2026-12-31T23:59").unwrap(),
            category_ids: vec![Id::from("drinks")],
            ..promotion("p", 0, 1, true)
        };
        assert_eq!(
            PromoFields::of_promotion(&existing, &clock),
            PromoFields {
                name: String::from("CTKM p"),
                game_value: String::from("15"),
                product_value: String::from("5"),
                ..filled_fields()
            }
        );
    }

    #[test]
    fn toggling_a_category_adds_it_once_and_removes_it() {
        let mut keys = vec![String::from("drinks")];
        toggle_key(&mut keys, "food", true);
        toggle_key(&mut keys, "food", true);
        let after_adding = keys.clone();
        toggle_key(&mut keys, "drinks", false);
        assert_eq!(
            (after_adding, keys),
            (
                vec![String::from("drinks"), String::from("food")],
                vec![String::from("food")]
            )
        );
    }
}
