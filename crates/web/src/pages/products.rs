use bia_core::catalog::{Catalog, Product, ProductForm, TaxGroup, Unit, describe_percent_problem};
use bia_core::money::{MONEY_UNIT, Vnd, format_vnd};
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use bia_core::text;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::api::{use_api, use_auth};
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RowActions, SaveRequest, Switch,
    delete_entity, parse_optional_vnd, parse_whole_vnd, require_name, save_entity,
};
use crate::components::product_photo::{ProductPhoto, ProductPhotoEditor};
use crate::sync::use_sync;
use crate::ui::{
    ChipOption, Chips, ChoiceSelect, ConfirmDialog, Field, Money, RequirePerm, Sheet,
    build_choice_options, build_count_chips, is_chip_covering, pick_chosen_id, use_toast,
};

const PRODUCT_PATHS: EntityPaths = EntityPaths {
    collection: paths::ADMIN_PRODUCTS,
    item: paths::ADMIN_PRODUCT,
};
const TAX_GROUP_LABELS: [&str; TaxGroup::ALL.len()] = [
    "Hàng hóa 1 %",
    "Dịch vụ 5 %",
    "Ăn uống tại bàn 3 %",
    "Khác 2 %",
];
const DEFAULT_TAX_GROUP: TaxGroup = TaxGroup::GoodsLinkedService;
const NAME_LABEL: &str = "Tên món";
const PRICE_LABEL: &str = "Giá bán";
const COST_LABEL: &str = "Giá vốn";
const SPECIAL_PRICE_LABEL: &str = "Giá đặc biệt";
const VAT_LABEL: &str = "VAT riêng";
const CATEGORY_MISSING: &str = "Vui lòng chọn danh mục";
const UNIT_MISSING: &str = "Vui lòng chọn đơn vị";
const TAX_GROUP_MISSING: &str = "Vui lòng chọn nhóm thuế";
const PRICE_LOCKED_HINT: &str = "Bạn không có quyền đổi giá món.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProductRow {
    pub(crate) product: Product,
    pub(crate) category_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProductFields {
    name: String,
    category_key: String,
    unit: String,
    price: String,
    cost_price: String,
    special_price: String,
    vat_pct: String,
    print_area: String,
    tax_key: String,
    active: bool,
}

impl ProductFields {
    fn blank(category_key: String) -> ProductFields {
        ProductFields {
            name: String::new(),
            category_key,
            unit: String::new(),
            price: String::new(),
            cost_price: String::new(),
            special_price: String::new(),
            vat_pct: String::new(),
            print_area: String::new(),
            tax_key: DEFAULT_TAX_GROUP.index().to_string(),
            active: true,
        }
    }

    fn of_product(product: &Product) -> ProductFields {
        ProductFields {
            name: product.name.clone(),
            category_key: product.category_id.to_string(),
            unit: product.unit.clone(),
            price: product.price.to_string(),
            cost_price: product.cost_price.to_string(),
            special_price: product
                .special_price
                .map(|price| price.to_string())
                .unwrap_or_default(),
            vat_pct: product
                .vat_pct
                .map(|percent| percent.to_string())
                .unwrap_or_default(),
            print_area: product.print_area.clone(),
            tax_key: product.tax_group.index().to_string(),
            active: product.active,
        }
    }
}

fn parse_optional_percent(label: &str, text: &str) -> Result<Option<u32>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let percent: u32 = text
        .parse()
        .map_err(|_| format!("{label}: nhập số phần trăm"))?;
    match describe_percent_problem(label, percent) {
        Some(problem) => Err(problem),
        None => Ok(Some(percent)),
    }
}

fn parse_tax_group(key: &str) -> Result<TaxGroup, String> {
    key.parse::<usize>()
        .ok()
        .and_then(|index| TaxGroup::ALL.get(index).copied())
        .ok_or_else(|| TAX_GROUP_MISSING.to_owned())
}

fn fields_to_form(fields: &ProductFields) -> Result<ProductForm, String> {
    let unit = fields.unit.trim();
    if unit.is_empty() {
        return Err(UNIT_MISSING.to_owned());
    }
    Ok(ProductForm {
        name: require_name(NAME_LABEL, &fields.name)?,
        category_id: pick_chosen_id(&fields.category_key)
            .ok_or_else(|| CATEGORY_MISSING.to_owned())?,
        unit: unit.to_owned(),
        price: parse_whole_vnd(PRICE_LABEL, &fields.price)?,
        cost_price: parse_optional_vnd(COST_LABEL, &fields.cost_price)?.unwrap_or_default(),
        special_price: parse_optional_vnd(SPECIAL_PRICE_LABEL, &fields.special_price)?,
        vat_pct: parse_optional_percent(VAT_LABEL, &fields.vat_pct)?,
        print_area: fields.print_area.trim().to_owned(),
        tax_group: parse_tax_group(&fields.tax_key)?,
        active: fields.active,
    })
}

fn describe_price(price: Vnd) -> String {
    format!("{} {MONEY_UNIT}", format_vnd(price))
}

fn describe_delete_question(product: &Product) -> String {
    format!(
        "Xóa món {}?\nMón đã có trong hóa đơn được ẩn thay vì xóa.",
        product.name
    )
}

fn build_tax_options() -> Vec<ChipOption> {
    TaxGroup::ALL
        .iter()
        .map(|group| ChipOption {
            key: group.index().to_string(),
            label: TAX_GROUP_LABELS[group.index()].to_owned(),
            count: None,
        })
        .collect()
}

fn may_add_product(has_permission: impl Fn(&str) -> bool) -> bool {
    has_permission(perm::THUCDON_SANPHAM_SUA) && has_permission(perm::THUCDON_SANPHAM_GIA)
}

fn build_unit_options(units: &[Unit], current_unit: &str) -> Vec<ChipOption> {
    let mut names: Vec<&str> = units.iter().map(|unit| unit.name.as_str()).collect();
    if !current_unit.is_empty() && !names.contains(&current_unit) {
        names.push(current_unit);
    }
    names
        .into_iter()
        .map(|name| ChipOption {
            key: name.to_owned(),
            label: name.to_owned(),
            count: None,
        })
        .collect()
}

pub(crate) fn build_category_chips(catalog: &Catalog) -> Vec<ChipOption> {
    build_count_chips(
        &catalog.products,
        catalog
            .categories
            .iter()
            .map(|category| (&category.id, category.name.as_str())),
        |product| &product.category_id,
    )
}

pub(crate) fn filter_products(
    catalog: &Catalog,
    category_key: &str,
    query: &str,
) -> Vec<ProductRow> {
    let folded_query = text::fold(query);
    catalog
        .products
        .iter()
        .filter(|product| is_chip_covering(category_key, product.category_id.as_str()))
        .filter(|product| text::fold(&product.name).contains(&folded_query))
        .map(|product| ProductRow {
            product: product.clone(),
            category_name: catalog
                .categories
                .iter()
                .find(|category| category.id == product.category_id)
                .map(|category| category.name.clone())
                .unwrap_or_default(),
        })
        .collect()
}

#[component]
pub fn ProductsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::THUCDON_SANPHAM_XEM>
            <Products />
        </RequirePerm>
    }
}

#[component]
fn Products() -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let sync = use_sync();
    let category_key = RwSignal::new(String::new());
    let query = RwSignal::new(String::new());
    let chips = Memo::new(move |_| sync.catalog.with(build_category_chips));
    let rows = Memo::new(move |_| {
        category_key.with(|key| {
            query.with(|query| {
                sync.catalog
                    .with(|catalog| filter_products(catalog, key, query))
            })
        })
    });
    let selected = RwSignal::new(None::<Product>);
    let is_create_open = RwSignal::new(false);
    let is_edit_open = RwSignal::new(false);
    let is_delete_open = RwSignal::new(false);
    let delete_message = Signal::derive(move || {
        selected.with(|product| {
            product
                .as_ref()
                .map(describe_delete_question)
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(product) = selected.get_untracked() else {
            return;
        };
        delete_entity(DeleteRequest {
            api,
            toast,
            path: fill_path_id(PRODUCT_PATHS.item, &product.id),
            done_message: format!("Đã xóa hoặc ẩn món {}", product.name),
        });
    });
    let open_edit = Callback::new(move |product: Product| {
        selected.set(Some(product));
        is_edit_open.set(true);
    });
    let open_delete = Callback::new(move |product: Product| {
        selected.set(Some(product));
        is_delete_open.set(true);
    });
    let can_edit = Signal::derive(move || auth.can(perm::THUCDON_SANPHAM_SUA));
    let can_delete = Signal::derive(move || auth.can(perm::THUCDON_SANPHAM_XOA));
    let can_create = Signal::derive(move || may_add_product(|code| auth.can(code)));
    view! {
        <section class="products-page">
            <header class="page-header">
                <h1>"Thực đơn"</h1>
                <Show when=move || can_create.get()>
                    <button
                        type="button"
                        class="button button-primary"
                        on:click=move |_| is_create_open.set(true)
                    >
                        "Thêm món"
                    </button>
                </Show>
            </header>
            <Chips options=chips selected=category_key />
            <input
                class="search-input products-search"
                type="search"
                name="product_search"
                placeholder="Tìm theo tên món"
                bind:value=query
            />
            {move || {
                let rows = rows.get();
                if rows.is_empty() {
                    return view! { <p class="empty-state">"Không có món nào"</p> }.into_any();
                }
                let cards = rows
                    .into_iter()
                    .map(|row| {
                        view! { <ProductCard row can_edit can_delete open_edit open_delete /> }
                    })
                    .collect_view();
                view! { <ul class="entity-list">{cards}</ul> }.into_any()
            }}
            <Sheet open=is_create_open title="Thêm món">
                <ProductEditor
                    open=is_create_open
                    editing=Signal::stored(None::<Product>)
                    preset_category_key=category_key
                />
            </Sheet>
            <Sheet open=is_edit_open title="Sửa món">
                <ProductEditor
                    open=is_edit_open
                    editing=selected
                    preset_category_key=RwSignal::new(String::new())
                />
            </Sheet>
            <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
        </section>
    }
}

#[component]
fn ProductCard(
    row: ProductRow,
    can_edit: Signal<bool>,
    can_delete: Signal<bool>,
    open_edit: Callback<Product>,
    open_delete: Callback<Product>,
) -> impl IntoView {
    let ProductRow {
        product,
        category_name,
    } = row;
    let meta = format!("{category_name} • {}", product.unit);
    let print_area =
        (!product.print_area.is_empty()).then(|| format!("Khu vực in: {}", product.print_area));
    let special_price = product
        .special_price
        .map(|price| format!("Giá đặc biệt {}", describe_price(price)));
    let edit_target = product.clone();
    let delete_target = product.clone();
    view! {
        <li class="card entity-card">
            <div class="product-card-head">
                <ProductPhoto product_id=product.id.clone() photo=product.photo.clone() />
                <div class="entity-main">
                    <span class="entity-name">{product.name.clone()}</span>
                    <span class="entity-meta">{meta}</span>
                    {print_area.map(|text| view! { <span class="entity-meta">{text}</span> })}
                    {special_price.map(|text| view! { <span class="entity-meta">{text}</span> })}
                    {(!product.active)
                        .then(|| view! { <span class="badge badge-muted">"Đã ẩn"</span> })}
                </div>
            </div>
            <div class="entity-price">
                <Money value=product.price />
            </div>
            <RowActions
                on_edit=Callback::new(move |()| open_edit.run(edit_target.clone()))
                on_delete=Callback::new(move |()| open_delete.run(delete_target.clone()))
                can_edit
                can_delete
            />
        </li>
    }
}

#[derive(Clone, Copy)]
struct ProductInputs {
    name: RwSignal<String>,
    category_key: RwSignal<String>,
    unit: RwSignal<String>,
    price: RwSignal<String>,
    cost_price: RwSignal<String>,
    special_price: RwSignal<String>,
    vat_pct: RwSignal<String>,
    print_area: RwSignal<String>,
    tax_key: RwSignal<String>,
    active: RwSignal<bool>,
}

impl ProductInputs {
    fn new() -> ProductInputs {
        ProductInputs {
            name: RwSignal::new(String::new()),
            category_key: RwSignal::new(String::new()),
            unit: RwSignal::new(String::new()),
            price: RwSignal::new(String::new()),
            cost_price: RwSignal::new(String::new()),
            special_price: RwSignal::new(String::new()),
            vat_pct: RwSignal::new(String::new()),
            print_area: RwSignal::new(String::new()),
            tax_key: RwSignal::new(String::new()),
            active: RwSignal::new(true),
        }
    }

    fn show(&self, fields: ProductFields) {
        self.name.set(fields.name);
        self.category_key.set(fields.category_key);
        self.unit.set(fields.unit);
        self.price.set(fields.price);
        self.cost_price.set(fields.cost_price);
        self.special_price.set(fields.special_price);
        self.vat_pct.set(fields.vat_pct);
        self.print_area.set(fields.print_area);
        self.tax_key.set(fields.tax_key);
        self.active.set(fields.active);
    }

    fn read(&self) -> ProductFields {
        ProductFields {
            name: self.name.get_untracked(),
            category_key: self.category_key.get_untracked(),
            unit: self.unit.get_untracked(),
            price: self.price.get_untracked(),
            cost_price: self.cost_price.get_untracked(),
            special_price: self.special_price.get_untracked(),
            vat_pct: self.vat_pct.get_untracked(),
            print_area: self.print_area.get_untracked(),
            tax_key: self.tax_key.get_untracked(),
            active: self.active.get_untracked(),
        }
    }
}

#[component]
fn ProductEditor(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<Product>>,
    preset_category_key: RwSignal<String>,
) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let sync = use_sync();
    let editor = EditorState::new(open);
    let inputs = ProductInputs::new();
    let category_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .categories
                    .iter()
                    .map(|category| (&category.id, category.name.as_str())),
            )
        })
    });
    let unit_options = Signal::derive(move || {
        let current_unit = editing.with(|product| {
            product
                .as_ref()
                .map(|product| product.unit.clone())
                .unwrap_or_default()
        });
        sync.catalog
            .with(|catalog| build_unit_options(&catalog.units, &current_unit))
    });
    let tax_options = Signal::stored(build_tax_options());
    let is_price_locked = Signal::derive(move || {
        editing.with(Option::is_some) && !auth.can(perm::THUCDON_SANPHAM_GIA)
    });
    Effect::new(move |_| {
        if open.get() {
            let fields = editing.get_untracked().map_or_else(
                || ProductFields::blank(preset_category_key.get_untracked()),
                |product| ProductFields::of_product(&product),
            );
            inputs.show(fields);
            editor.error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let form = match fields_to_form(&inputs.read()) {
            Ok(form) => form,
            Err(problem) => return editor.reject(problem),
        };
        save_entity(
            editor,
            SaveRequest {
                api,
                toast,
                paths: PRODUCT_PATHS,
                editing_id: editing.get_untracked().map(|product| product.id),
                saved_message: format!("Đã lưu món {}", form.name),
                form,
            },
        );
    };
    view! {
        <form novalidate on:submit=submit>
            {move || {
                editing
                    .get()
                    .filter(|_| open.get())
                    .map(|product| view! { <ProductPhotoEditor product /> })
            }}
            <Field label=NAME_LABEL>
                <input type="text" name="name" bind:value=inputs.name />
            </Field>
            <div class="form-grid">
                <Field label="Danh mục">
                    <ChoiceSelect
                        selected=inputs.category_key
                        name="category"
                        all_label="Chọn danh mục"
                        options=category_options
                    />
                </Field>
                <Field label="Đơn vị">
                    <ChoiceSelect
                        selected=inputs.unit
                        name="unit"
                        all_label="Chọn đơn vị"
                        options=unit_options
                    />
                </Field>
            </div>
            <Show when=move || is_price_locked.get()>
                <p class="settings-hint">{PRICE_LOCKED_HINT}</p>
            </Show>
            <div class="form-grid">
                <Field label=PRICE_LABEL>
                    <input
                        type="text"
                        inputmode="numeric"
                        name="price"
                        disabled=move || is_price_locked.get()
                        bind:value=inputs.price
                    />
                </Field>
                <Field label=SPECIAL_PRICE_LABEL>
                    <input
                        type="text"
                        inputmode="numeric"
                        name="special_price"
                        disabled=move || is_price_locked.get()
                        bind:value=inputs.special_price
                    />
                </Field>
                <Field label=COST_LABEL>
                    <input
                        type="text"
                        inputmode="numeric"
                        name="cost_price"
                        bind:value=inputs.cost_price
                    />
                </Field>
                <Field label="VAT riêng (%)">
                    <input
                        type="text"
                        inputmode="numeric"
                        name="vat_pct"
                        placeholder="Để trống dùng VAT chung"
                        bind:value=inputs.vat_pct
                    />
                </Field>
            </div>
            <Field label="Khu vực in">
                <input type="text" name="print_area" bind:value=inputs.print_area />
            </Field>
            <Field label="Nhóm thuế">
                <ChoiceSelect
                    selected=inputs.tax_key
                    name="tax_group"
                    all_label="Chọn nhóm thuế"
                    options=tax_options
                />
            </Field>
            <Switch label="Đang bán" name="active" checked=inputs.active />
            <EditorFooter editor submit_label="Lưu món" />
        </form>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::Category;
    use bia_core::ids::Id;

    use super::*;

    fn product(id: &str, name: &str, category_id: &str) -> Product {
        Product {
            id: Id::from(id),
            name: name.to_owned(),
            category_id: Id::from(category_id),
            unit: String::from("Chai"),
            price: 10_000,
            cost_price: 5_000,
            special_price: Some(8_000),
            vat_pct: Some(8),
            print_area: String::from("Bar"),
            active: true,
            tax_group: TaxGroup::Service,
            photo: None,
        }
    }

    fn menu_catalog() -> Catalog {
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
                Category {
                    id: Id::from("empty"),
                    name: String::from("Trống"),
                    sort: 3,
                },
            ],
            units: vec![
                Unit {
                    id: Id::from("u-1"),
                    name: String::from("Chai"),
                },
                Unit {
                    id: Id::from("u-2"),
                    name: String::from("Dĩa"),
                },
            ],
            products: vec![
                product("p-1", "Nước suối", "drinks"),
                product("p-2", "Cà phê đá", "drinks"),
                product("p-3", "Bánh mì ốp la", "food"),
            ],
            ..Catalog::default()
        }
    }

    fn names_found(category_key: &str, query: &str) -> Vec<String> {
        filter_products(&menu_catalog(), category_key, query)
            .into_iter()
            .map(|row| row.product.name)
            .collect()
    }

    fn filled_fields() -> ProductFields {
        ProductFields {
            name: String::from(" Nước suối "),
            category_key: String::from("drinks"),
            unit: String::from("Chai"),
            price: String::from("10.000"),
            cost_price: String::from("5000"),
            special_price: String::from("8000"),
            vat_pct: String::from("8"),
            print_area: String::from(" Bar "),
            tax_key: String::from("1"),
            active: true,
        }
    }

    fn problem_with(change: fn(&mut ProductFields)) -> String {
        let mut fields = filled_fields();
        change(&mut fields);
        fields_to_form(&fields).unwrap_err()
    }

    #[test]
    fn the_list_narrows_by_category_and_by_name_without_accents() {
        assert_eq!(
            [
                names_found("", ""),
                names_found("drinks", ""),
                names_found("", "ca phe"),
                names_found("food", "nuoc"),
                names_found("", "banh mi"),
            ],
            [
                vec!["Nước suối", "Cà phê đá", "Bánh mì ốp la"],
                vec!["Nước suối", "Cà phê đá"],
                vec!["Cà phê đá"],
                Vec::<&str>::new(),
                vec!["Bánh mì ốp la"],
            ]
        );
    }

    #[test]
    fn adding_a_product_needs_both_the_edit_and_the_price_permission() {
        let may_add = |granted: &[&str]| may_add_product(|code| granted.contains(&code));
        assert_eq!(
            [
                may_add(&[]),
                may_add(&[perm::THUCDON_SANPHAM_SUA]),
                may_add(&[perm::THUCDON_SANPHAM_GIA]),
                may_add(&[perm::THUCDON_SANPHAM_SUA, perm::THUCDON_SANPHAM_GIA]),
            ],
            [false, false, false, true]
        );
    }

    #[test]
    fn a_row_carries_its_category_name() {
        let rows = filter_products(&menu_catalog(), "food", "");
        assert_eq!(rows[0].category_name, "Đồ ăn");
    }

    #[test]
    fn category_chips_count_items_and_skip_empty_categories() {
        let chips: Vec<(String, Option<usize>)> = build_category_chips(&menu_catalog())
            .into_iter()
            .map(|chip| (chip.label, chip.count))
            .collect();
        assert_eq!(
            chips,
            vec![
                (String::from("Tất cả"), Some(3)),
                (String::from("Đồ uống"), Some(2)),
                (String::from("Đồ ăn"), Some(1)),
            ]
        );
    }

    #[test]
    fn a_complete_form_turns_into_a_trimmed_request() {
        assert_eq!(
            fields_to_form(&filled_fields()),
            Ok(ProductForm {
                name: String::from("Nước suối"),
                category_id: Id::from("drinks"),
                unit: String::from("Chai"),
                price: 10_000,
                cost_price: 5_000,
                special_price: Some(8_000),
                vat_pct: Some(8),
                print_area: String::from("Bar"),
                tax_group: TaxGroup::Service,
                active: true,
            })
        );
    }

    #[test]
    fn the_cost_the_special_price_the_vat_and_the_print_area_may_stay_empty() {
        let form = fields_to_form(&ProductFields {
            cost_price: String::new(),
            special_price: String::from(" "),
            vat_pct: String::new(),
            print_area: String::new(),
            ..filled_fields()
        })
        .unwrap();
        assert_eq!(
            (
                form.cost_price,
                form.special_price,
                form.vat_pct,
                form.print_area
            ),
            (0, None, None, String::new())
        );
    }

    #[test]
    fn a_form_with_a_bad_field_says_which() {
        assert_eq!(
            [
                problem_with(|fields| fields.name = String::from(" ")),
                problem_with(|fields| fields.category_key = String::new()),
                problem_with(|fields| fields.unit = String::new()),
                problem_with(|fields| fields.price = String::new()),
                problem_with(|fields| fields.special_price = String::from("x")),
                problem_with(|fields| fields.vat_pct = String::from("101")),
                problem_with(|fields| fields.vat_pct = String::from("abc")),
                problem_with(|fields| fields.tax_key = String::new()),
                problem_with(|fields| fields.tax_key = String::from("9")),
            ],
            [
                "Vui lòng nhập tên món",
                "Vui lòng chọn danh mục",
                "Vui lòng chọn đơn vị",
                "Vui lòng nhập giá bán",
                "Giá đặc biệt không hợp lệ",
                "VAT riêng phải từ 0 đến 100 %",
                "VAT riêng: nhập số phần trăm",
                "Vui lòng chọn nhóm thuế",
                "Vui lòng chọn nhóm thuế",
            ]
        );
    }

    #[test]
    fn an_existing_product_fills_the_form_back_in() {
        assert_eq!(
            ProductFields::of_product(&product("p-1", "Nước suối", "drinks")),
            ProductFields {
                name: String::from("Nước suối"),
                category_key: String::from("drinks"),
                unit: String::from("Chai"),
                price: String::from("10000"),
                cost_price: String::from("5000"),
                special_price: String::from("8000"),
                vat_pct: String::from("8"),
                print_area: String::from("Bar"),
                tax_key: String::from("1"),
                active: true,
            }
        );
    }

    #[test]
    fn a_new_product_starts_in_the_chosen_category_with_the_dine_in_tax_group() {
        let fields = ProductFields::blank(String::from("food"));
        assert_eq!(
            (fields.category_key, fields.tax_key, fields.active),
            (String::from("food"), String::from("2"), true)
        );
    }

    #[test]
    fn the_tax_group_options_carry_the_rates_in_group_order() {
        let options: Vec<(String, String)> = build_tax_options()
            .into_iter()
            .map(|option| (option.key, option.label))
            .collect();
        assert_eq!(
            options,
            vec![
                (String::from("0"), String::from("Hàng hóa 1 %")),
                (String::from("1"), String::from("Dịch vụ 5 %")),
                (String::from("2"), String::from("Ăn uống tại bàn 3 %")),
                (String::from("3"), String::from("Khác 2 %")),
            ]
        );
    }

    #[test]
    fn a_unit_the_list_lacks_stays_selectable_while_editing_its_product() {
        let units = menu_catalog().units;
        let keys = |current_unit: &str| -> Vec<String> {
            build_unit_options(&units, current_unit)
                .into_iter()
                .map(|option| option.key)
                .collect()
        };
        assert_eq!(
            [keys(""), keys("Dĩa"), keys("Hộp")],
            [
                vec!["Chai", "Dĩa"],
                vec!["Chai", "Dĩa"],
                vec!["Chai", "Dĩa", "Hộp"],
            ]
        );
    }
}
