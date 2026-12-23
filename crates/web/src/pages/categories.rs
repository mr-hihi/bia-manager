use bia_core::catalog::{Catalog, CategoryForm, UnitForm};
use bia_core::perm;
use bia_core::sync::paths;
use leptos::prelude::*;

use crate::api::use_auth;
use crate::components::admin_form::EntityPaths;
use crate::components::named_section::{NamedItem, NamedRow, NamedSection, NamedTexts};
use crate::sync::use_sync;
use crate::ui::RequirePerm;

const CATEGORY_PATHS: EntityPaths = EntityPaths {
    collection: paths::ADMIN_CATEGORIES,
    item: paths::ADMIN_CATEGORY,
};
const UNIT_PATHS: EntityPaths = EntityPaths {
    collection: paths::ADMIN_UNITS,
    item: paths::ADMIN_UNIT,
};

const CATEGORY_TEXTS: NamedTexts = NamedTexts {
    heading: "Danh mục",
    create_label: "Thêm danh mục",
    edit_title: "Sửa danh mục",
    name_label: "Tên danh mục",
    empty_text: "Chưa có danh mục nào",
    entity: "danh mục",
    delete_hint: "Chỉ xóa được khi không còn món nào trong danh mục.",
};

const UNIT_TEXTS: NamedTexts = NamedTexts {
    heading: "Đơn vị",
    create_label: "Thêm đơn vị",
    edit_title: "Sửa đơn vị",
    name_label: "Tên đơn vị",
    empty_text: "Chưa có đơn vị nào",
    entity: "đơn vị",
    delete_hint: "Chỉ xóa được khi chưa có món nào dùng đơn vị này.",
};

const UNIT_RENAME_NOTE: &str = "Đổi tên đơn vị sẽ đổi luôn đơn vị của các món đang dùng.";
const UNIT_IN_USE: &str = "Đang sử dụng";
const UNIT_UNUSED: &str = "Chưa dùng";

fn build_category_rows(catalog: &Catalog) -> Vec<NamedRow> {
    let mut categories: Vec<_> = catalog.categories.iter().collect();
    categories.sort_by_key(|category| category.sort);
    categories
        .into_iter()
        .map(|category| {
            let product_count = catalog
                .products
                .iter()
                .filter(|product| product.category_id == category.id)
                .count();
            NamedRow {
                item: NamedItem {
                    id: category.id.clone(),
                    name: category.name.clone(),
                },
                meta: format!("{product_count} món"),
            }
        })
        .collect()
}

fn build_unit_rows(catalog: &Catalog) -> Vec<NamedRow> {
    catalog
        .units
        .iter()
        .map(|unit| {
            let is_in_use = catalog
                .products
                .iter()
                .any(|product| product.unit == unit.name);
            NamedRow {
                item: NamedItem {
                    id: unit.id.clone(),
                    name: unit.name.clone(),
                },
                meta: String::from(if is_in_use { UNIT_IN_USE } else { UNIT_UNUSED }),
            }
        })
        .collect()
}

#[component]
pub fn CategoriesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::THUCDON_DANHMUC>
            <CategoriesAndUnits />
        </RequirePerm>
    }
}

#[component]
fn CategoriesAndUnits() -> impl IntoView {
    let auth = use_auth();
    let sync = use_sync();
    let category_rows = Memo::new(move |_| sync.catalog.with(build_category_rows));
    let unit_rows = Memo::new(move |_| sync.catalog.with(build_unit_rows));
    let can_change_units = Signal::derive(move || auth.can(perm::THUCDON_DONVI));
    view! {
        <section class="categories-page">
            <header class="page-header">
                <h1>"Danh mục & đơn vị"</h1>
            </header>
            <div class="two-columns">
                <NamedSection
                    texts=CATEGORY_TEXTS
                    paths=CATEGORY_PATHS
                    rows=category_rows
                    into_form=|name| CategoryForm { name }
                    can_change=Signal::stored(true)
                />
                <div>
                    <NamedSection
                        texts=UNIT_TEXTS
                        paths=UNIT_PATHS
                        rows=unit_rows
                        into_form=|name| UnitForm { name }
                        can_change=can_change_units
                    />
                    <p class="settings-hint">{UNIT_RENAME_NOTE}</p>
                </div>
            </div>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::{Category, Product, TaxGroup, Unit};
    use bia_core::ids::Id;

    use super::*;

    fn product(id: &str, category_id: &str, unit: &str) -> Product {
        Product {
            id: Id::from(id),
            name: format!("Món {id}"),
            category_id: Id::from(category_id),
            unit: unit.to_owned(),
            price: 10_000,
            cost_price: 5_000,
            special_price: None,
            vat_pct: None,
            print_area: String::new(),
            active: true,
            tax_group: TaxGroup::Goods,
            photo: None,
        }
    }

    fn menu_catalog() -> Catalog {
        Catalog {
            categories: vec![
                Category {
                    id: Id::from("food"),
                    name: String::from("Đồ ăn"),
                    sort: 2,
                },
                Category {
                    id: Id::from("drinks"),
                    name: String::from("Đồ uống"),
                    sort: 1,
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
                product("p-1", "drinks", "Chai"),
                product("p-2", "drinks", "Chai"),
                product("p-3", "food", "Chai"),
            ],
            ..Catalog::default()
        }
    }

    fn shown(rows: Vec<NamedRow>) -> Vec<(String, String)> {
        rows.into_iter()
            .map(|row| (row.item.name, row.meta))
            .collect()
    }

    #[test]
    fn categories_show_their_item_count_in_sort_order() {
        assert_eq!(
            shown(build_category_rows(&menu_catalog())),
            vec![
                (String::from("Đồ uống"), String::from("2 món")),
                (String::from("Đồ ăn"), String::from("1 món")),
            ]
        );
    }

    #[test]
    fn units_say_whether_an_item_uses_them() {
        assert_eq!(
            shown(build_unit_rows(&menu_catalog())),
            vec![
                (String::from("Chai"), String::from("Đang sử dụng")),
                (String::from("Dĩa"), String::from("Chưa dùng")),
            ]
        );
    }
}
