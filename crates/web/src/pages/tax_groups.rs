use bia_core::catalog::{Catalog, Product, ProductForm, TaxGroup};
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::IgnoredAny;

use crate::api::{use_api, use_auth};
use crate::pages::products::{ProductRow, build_category_chips, filter_products};
use crate::sync::use_sync;
use crate::ui::{ALL_CHIP_KEY, Chips, ConfirmDialog, DataTable, RequirePerm, ToastKind, use_toast};

const TAX_GROUP_HEADERS: [&str; 3] = ["Món", "Danh mục", "Nhóm thuế"];
const TIME_FEE_NAME: &str = "Tiền giờ";
const TIME_FEE_CATEGORY: &str = "Bàn bi-a";
const TIME_FEE_GROUP_TEXT: &str = "Dịch vụ — bi-a (cố định)";
const NO_PRODUCTS_TEXT: &str = "Không có món nào";
const NOTHING_TO_CHANGE_TEXT: &str = "Mọi món của danh mục này đã thuộc nhóm thuế đã chọn";
const BULK_HINT: &str = "Chọn một danh mục ở trên rồi áp một nhóm thuế cho cả danh mục.";

fn parse_group_key(key: &str) -> Option<TaxGroup> {
    key.parse::<usize>()
        .ok()
        .and_then(|index| TaxGroup::ALL.get(index).copied())
}

fn build_group_form(product: &Product, group: TaxGroup) -> ProductForm {
    ProductForm {
        tax_group: group,
        ..product.to_form()
    }
}

fn find_products_to_change(catalog: &Catalog, category_key: &str, group: TaxGroup) -> Vec<Product> {
    if category_key == ALL_CHIP_KEY {
        return Vec::new();
    }
    catalog
        .products
        .iter()
        .filter(|product| product.category_id.as_str() == category_key)
        .filter(|product| product.tax_group != group)
        .cloned()
        .collect()
}

fn find_category_name(catalog: &Catalog, category_key: &str) -> String {
    catalog
        .categories
        .iter()
        .find(|category| category.id.as_str() == category_key)
        .map(|category| category.name.clone())
        .unwrap_or_default()
}

fn describe_bulk_question(count: usize, category_name: &str, group: TaxGroup) -> String {
    format!(
        "Chuyển {count} món của danh mục {category_name} sang nhóm thuế {}?",
        group.label()
    )
}

fn describe_group_change(product_name: &str, group: TaxGroup) -> String {
    format!("Đã chuyển {product_name} sang nhóm thuế {}", group.label())
}

fn describe_bulk_done(count: usize, group: TaxGroup) -> String {
    format!("Đã chuyển {count} món sang nhóm thuế {}", group.label())
}

fn describe_bulk_stop(done: usize, total: usize, product_name: &str, problem: &str) -> String {
    format!("Dừng ở món {product_name} sau khi đổi {done}/{total} món: {problem}")
}

#[component]
pub fn TaxGroupsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::THUCDON_SANPHAM_SUA>
            <TaxGroups />
        </RequirePerm>
    }
}

#[component]
fn TaxGroups() -> impl IntoView {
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
    view! {
        <section class="tax-groups-page">
            <header class="page-header">
                <h1>"Nhóm thuế món"</h1>
            </header>
            <Chips options=chips selected=category_key />
            <input
                class="search-input products-search"
                type="search"
                name="product_search"
                placeholder="Tìm theo tên món"
                bind:value=query
            />
            <BulkApply category_key />
            {move || {
                let body = rows
                    .get()
                    .into_iter()
                    .map(|row| view! { <ProductTaxRow row /> })
                    .collect_view();
                view! {
                    <DataTable headers=TAX_GROUP_HEADERS.to_vec()>
                        <tr>
                            <td>{TIME_FEE_NAME}</td>
                            <td>{TIME_FEE_CATEGORY}</td>
                            <td>{TIME_FEE_GROUP_TEXT}</td>
                        </tr>
                        {body}
                    </DataTable>
                }
            }}
            <Show when=move || rows.with(Vec::is_empty)>
                <p class="empty-state">{NO_PRODUCTS_TEXT}</p>
            </Show>
        </section>
    }
}

#[component]
fn ProductTaxRow(row: ProductRow) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let ProductRow {
        product,
        category_name,
    } = row;
    let saved_key = product.tax_group.index().to_string();
    let chosen = RwSignal::new(saved_key.clone());
    let is_saving = RwSignal::new(false);
    let product_name = product.name.clone();
    let change = Callback::new(move |group: TaxGroup| {
        chosen.set(group.index().to_string());
        is_saving.set(true);
        let form = build_group_form(&product, group);
        let path = fill_path_id(paths::ADMIN_PRODUCT, &product.id);
        let saved_key = saved_key.clone();
        let product_name = product.name.clone();
        spawn_local(async move {
            match api.put::<_, IgnoredAny>(&path, &form).await {
                Ok(_) => toast.show(
                    describe_group_change(&product_name, group),
                    ToastKind::Success,
                ),
                Err(error) => {
                    chosen.set(saved_key);
                    toast.show(error.to_string(), ToastKind::Error);
                }
            }
            is_saving.set(false);
        });
    });
    view! {
        <tr>
            <td>{product_name}</td>
            <td>{category_name}</td>
            <td>
                <TaxGroupSelect
                    name="tax_group"
                    chosen
                    disabled=Signal::derive(move || is_saving.get())
                    on_pick=change
                />
            </td>
        </tr>
    }
}

#[component]
fn TaxGroupSelect(
    name: &'static str,
    chosen: RwSignal<String>,
    #[prop(into)] disabled: Signal<bool>,
    on_pick: Callback<TaxGroup>,
) -> impl IntoView {
    let options = TaxGroup::ALL
        .into_iter()
        .map(|group| {
            let key = group.index().to_string();
            let is_selected = {
                let key = key.clone();
                move || chosen.with(|current| *current == key)
            };
            view! {
                <option value=key selected=is_selected>
                    {group.label()}
                </option>
            }
        })
        .collect_view();
    view! {
        <select
            name=name
            disabled=move || disabled.get()
            on:change=move |event| {
                if let Some(group) = parse_group_key(&event_target_value(&event)) {
                    on_pick.run(group);
                }
            }
        >
            {options}
        </select>
    }
}

#[component]
fn BulkApply(category_key: RwSignal<String>) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let toast = use_toast();
    let sync = use_sync();
    let group_key = RwSignal::new(TaxGroup::ALL[0].index().to_string());
    let is_applying = RwSignal::new(false);
    let is_confirm_open = RwSignal::new(false);
    let chosen_group = move || parse_group_key(&group_key.get()).unwrap_or(TaxGroup::ALL[0]);
    let products_to_change = move || {
        let group = chosen_group();
        category_key.with(|key| {
            sync.catalog
                .with(|catalog| find_products_to_change(catalog, key, group))
        })
    };
    let question = Signal::derive(move || {
        let group = chosen_group();
        let count = products_to_change().len();
        let category_name = category_key.with(|key| {
            sync.catalog
                .with(|catalog| find_category_name(catalog, key))
        });
        describe_bulk_question(count, &category_name, group)
    });
    let can_apply = Signal::derive(move || {
        auth.can(perm::THUCDON_SANPHAM_SUA)
            && !is_applying.get()
            && category_key.with(|key| key != ALL_CHIP_KEY)
    });
    let ask = move |_| {
        if products_to_change().is_empty() {
            toast.show(String::from(NOTHING_TO_CHANGE_TEXT), ToastKind::Info);
            return;
        }
        is_confirm_open.set(true);
    };
    let apply = Callback::new(move |()| {
        let group = chosen_group();
        let products = products_to_change();
        is_applying.set(true);
        spawn_local(async move {
            let total = products.len();
            let mut done = 0;
            for product in &products {
                let form = build_group_form(product, group);
                let path = fill_path_id(paths::ADMIN_PRODUCT, &product.id);
                if let Err(error) = api.put::<_, IgnoredAny>(&path, &form).await {
                    let stop = describe_bulk_stop(done, total, &product.name, &error.to_string());
                    toast.show(stop, ToastKind::Error);
                    is_applying.set(false);
                    return;
                }
                done += 1;
            }
            toast.show(describe_bulk_done(done, group), ToastKind::Success);
            is_applying.set(false);
        });
    });
    view! {
        <div class="card bulk-apply">
            <p class="settings-hint">{BULK_HINT}</p>
            <div class="form-grid">
                <TaxGroupSelect
                    name="bulk_tax_group"
                    chosen=group_key
                    disabled=Signal::derive(move || is_applying.get())
                    on_pick=Callback::new(move |group: TaxGroup| group_key.set(group.index().to_string()))
                />
                <button
                    type="button"
                    class="button button-primary"
                    disabled=move || !can_apply.get()
                    on:click=ask
                >
                    "Áp cho cả danh mục"
                </button>
            </div>
            <ConfirmDialog open=is_confirm_open message=question on_confirm=apply />
        </div>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::Category;
    use bia_core::ids::Id;

    use super::*;

    fn product(id: &str, name: &str, category_id: &str, tax_group: TaxGroup) -> Product {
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
            active: false,
            tax_group,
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
            ],
            products: vec![
                product("p-1", "Nước suối", "drinks", TaxGroup::Goods),
                product("p-2", "Cà phê đá", "drinks", TaxGroup::GoodsLinkedService),
                product("p-3", "Bia lon", "drinks", TaxGroup::GoodsLinkedService),
                product("p-4", "Bánh mì ốp la", "food", TaxGroup::GoodsLinkedService),
            ],
            ..Catalog::default()
        }
    }

    fn names_to_change(category_key: &str, group: TaxGroup) -> Vec<String> {
        find_products_to_change(&menu_catalog(), category_key, group)
            .into_iter()
            .map(|product| product.name)
            .collect()
    }

    #[test]
    fn a_key_reads_back_the_group_it_was_made_from_and_nothing_else() {
        assert_eq!(
            [
                parse_group_key("0"),
                parse_group_key("3"),
                parse_group_key("4"),
                parse_group_key(""),
                parse_group_key("x"),
            ],
            [
                Some(TaxGroup::Goods),
                Some(TaxGroup::Other),
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn a_group_change_keeps_every_other_field_of_the_product() {
        let source = product("p-1", "Nước suối", "drinks", TaxGroup::Goods);
        assert_eq!(
            build_group_form(&source, TaxGroup::Service),
            ProductForm {
                name: String::from("Nước suối"),
                category_id: Id::from("drinks"),
                unit: String::from("Chai"),
                price: 10_000,
                cost_price: 5_000,
                special_price: Some(8_000),
                vat_pct: Some(8),
                print_area: String::from("Bar"),
                tax_group: TaxGroup::Service,
                active: false,
            }
        );
    }

    #[test]
    fn a_bulk_change_takes_only_the_category_products_that_are_not_in_the_group_yet() {
        assert_eq!(
            (
                names_to_change("drinks", TaxGroup::GoodsLinkedService),
                names_to_change("drinks", TaxGroup::Goods),
                names_to_change("food", TaxGroup::GoodsLinkedService),
                names_to_change(ALL_CHIP_KEY, TaxGroup::Service),
                names_to_change("missing", TaxGroup::Service),
            ),
            (
                vec![String::from("Nước suối")],
                vec![String::from("Cà phê đá"), String::from("Bia lon")],
                Vec::<String>::new(),
                Vec::<String>::new(),
                Vec::<String>::new(),
            )
        );
    }

    #[test]
    fn the_category_name_is_found_by_its_key() {
        assert_eq!(
            [
                find_category_name(&menu_catalog(), "food"),
                find_category_name(&menu_catalog(), "missing"),
            ],
            [String::from("Đồ ăn"), String::new()]
        );
    }

    #[test]
    fn the_messages_name_the_count_the_category_and_the_group() {
        assert_eq!(
            (
                describe_bulk_question(3, "Đồ uống", TaxGroup::Goods),
                describe_group_change("Bia lon", TaxGroup::Other),
                describe_bulk_done(2, TaxGroup::Service),
                describe_bulk_stop(1, 3, "Bia lon", "Không có quyền"),
            ),
            (
                String::from("Chuyển 3 món của danh mục Đồ uống sang nhóm thuế Hàng hóa?"),
                String::from("Đã chuyển Bia lon sang nhóm thuế Khác"),
                String::from("Đã chuyển 2 món sang nhóm thuế Dịch vụ — bi-a"),
                String::from("Dừng ở món Bia lon sau khi đổi 1/3 món: Không có quyền"),
            )
        );
    }
}
