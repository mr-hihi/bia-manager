use bia_core::catalog::{Catalog, PriceKind, Product};
use bia_core::ids::Id;
use bia_core::money::Vnd;
use bia_core::ops::{AddItems, NewLine, Op};
use bia_core::text::fold;
use leptos::prelude::*;

use crate::sync::{use_submit_op, use_sync};
use crate::ui::{
    ALL_CHIP_KEY, ChipOption, Chips, Money, Sheet, ToastKind, build_count_chips, is_chip_covering,
    use_toast,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CartItem {
    pub product_id: Id,
    pub qty: i32,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cart {
    items: Vec<CartItem>,
    price_kind: PriceKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CartRow {
    pub product_id: Id,
    pub name: String,
    pub qty: i32,
    pub amount: Vnd,
    pub note: String,
}

impl Cart {
    pub fn add_one(&mut self, product_id: &Id) {
        match self
            .items
            .iter_mut()
            .find(|item| &item.product_id == product_id)
        {
            Some(item) => item.qty += 1,
            None => self.items.push(CartItem {
                product_id: product_id.clone(),
                qty: 1,
                note: String::new(),
            }),
        }
    }

    pub fn remove_one(&mut self, product_id: &Id) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| &item.product_id == product_id)
        {
            item.qty -= 1;
        }
        self.items.retain(|item| item.qty > 0);
    }

    pub fn set_note(&mut self, product_id: &Id, note: String) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| &item.product_id == product_id)
        {
            item.note = note;
        }
    }

    pub fn price_kind(&self) -> PriceKind {
        self.price_kind
    }

    pub fn set_price_kind(&mut self, price_kind: PriceKind) {
        self.price_kind = price_kind;
    }

    pub fn clear_items(&mut self) {
        self.items.clear();
    }

    pub fn count_of(&self, product_id: &Id) -> i32 {
        self.items
            .iter()
            .find(|item| &item.product_id == product_id)
            .map_or(0, |item| item.qty)
    }

    pub fn count_units(&self) -> i32 {
        self.items.iter().map(|item| item.qty).sum()
    }

    pub fn list_rows(&self, catalog: &Catalog) -> Vec<CartRow> {
        self.items
            .iter()
            .filter_map(|item| {
                let product = catalog.product(&item.product_id)?;
                Some(CartRow {
                    product_id: item.product_id.clone(),
                    name: product.name.clone(),
                    qty: item.qty,
                    amount: i64::from(item.qty) * product.price_at(self.price_kind),
                    note: item.note.clone(),
                })
            })
            .collect()
    }

    pub fn build_new_lines(&self, catalog: &Catalog) -> Vec<NewLine> {
        self.items
            .iter()
            .filter_map(|item| {
                let product = catalog.product(&item.product_id)?;
                Some(NewLine {
                    unit_price: product.price_at(self.price_kind),
                    note: item.note.trim().to_owned(),
                    ..NewLine::from_product(product, Id::new_v7(), item.qty)
                })
            })
            .collect()
    }
}

fn is_product_matching(product: &Product, category_key: &str, folded_query: &str) -> bool {
    product.active
        && is_chip_covering(category_key, product.category_id.as_str())
        && fold(&product.name).contains(folded_query)
}

pub fn list_products_for_sale(catalog: &Catalog, category_key: &str, query: &str) -> Vec<Product> {
    let folded_query = fold(query);
    catalog
        .products
        .iter()
        .filter(|product| is_product_matching(product, category_key, &folded_query))
        .cloned()
        .collect()
}

pub fn build_category_chips(catalog: &Catalog) -> Vec<ChipOption> {
    let on_sale: Vec<&Product> = catalog
        .products
        .iter()
        .filter(|product| product.active)
        .collect();
    build_count_chips(
        &on_sale,
        catalog
            .categories
            .iter()
            .map(|category| (&category.id, category.name.as_str())),
        |product| &product.category_id,
    )
}

#[component]
pub fn AddItemsSheet(
    open: RwSignal<bool>,
    #[prop(into)] session_id: Signal<Option<Id>>,
) -> impl IntoView {
    let sync = use_sync();
    let toast = use_toast();
    let submit_op = use_submit_op();
    let category_key = RwSignal::new(ALL_CHIP_KEY.to_owned());
    let query = RwSignal::new(String::new());
    let cart = RwSignal::new(Cart::default());
    let category_chips = Memo::new(move |_| sync.catalog.with(build_category_chips));
    let products = Memo::new(move |_| {
        let category_key = category_key.get();
        query.with(|query| {
            sync.catalog
                .with(|catalog| list_products_for_sale(catalog, &category_key, query))
        })
    });
    let cart_rows =
        Memo::new(move |_| cart.with(|cart| sync.catalog.with(|catalog| cart.list_rows(catalog))));
    let unit_count = Memo::new(move |_| cart.with(Cart::count_units));
    let add_to_table = move |_| {
        let Some(session_id) = session_id.get_untracked() else {
            return;
        };
        let lines = cart.with_untracked(|cart| {
            sync.catalog
                .with_untracked(|catalog| cart.build_new_lines(catalog))
        });
        if lines.is_empty() {
            return;
        }
        let added_count = unit_count.get_untracked();
        let op = Op::AddItems(AddItems {
            session_id,
            lines,
            at: sync.now(),
        });
        if submit_op(op) {
            cart.set(Cart::default());
            query.set(String::new());
            open.set(false);
            toast.show(format!("Đã thêm {added_count} món"), ToastKind::Success);
        }
    };
    let product_tiles = move || {
        products
            .get()
            .into_iter()
            .map(|product| {
                let product_id = product.id.clone();
                view! {
                    <button
                        type="button"
                        class="product-tile"
                        on:click=move |_| cart.update(|cart| cart.add_one(&product_id))
                    >
                        <span class="product-tile-name">{product.name}</span>
                        <Money value=product.price />
                    </button>
                }
            })
            .collect_view()
    };
    let cart_lines = move || {
        cart_rows
            .get()
            .into_iter()
            .map(|row| {
                let remove_id = row.product_id.clone();
                let add_id = row.product_id.clone();
                view! {
                    <li class="cart-row">
                        <span class="cart-row-name">{row.name}</span>
                        <span class="qty-stepper">
                            <button
                                type="button"
                                class="icon-button"
                                aria-label="Bớt một"
                                on:click=move |_| cart.update(|cart| cart.remove_one(&remove_id))
                            >
                                "−"
                            </button>
                            <span class="qty-value">{row.qty}</span>
                            <button
                                type="button"
                                class="icon-button"
                                aria-label="Thêm một"
                                on:click=move |_| cart.update(|cart| cart.add_one(&add_id))
                            >
                                "+"
                            </button>
                        </span>
                        <Money value=row.amount />
                    </li>
                }
            })
            .collect_view()
    };
    view! {
        <Sheet open title="Thêm sản phẩm">
            <input
                type="search"
                class="search-input"
                placeholder="Ví dụ: Cocacola"
                aria-label="Tìm món"
                bind:value=query
            />
            <Chips options=category_chips selected=category_key />
            <div class="product-grid">{product_tiles}</div>
            <section class="cart" aria-label="Giỏ hàng">
                <div class="cart-header">
                    <h3 class="cart-title">"Giỏ hàng"</h3>
                    <button
                        type="button"
                        class="button button-ghost"
                        disabled=move || unit_count.get() == 0
                        on:click=move |_| cart.set(Cart::default())
                    >
                        "Xóa tất cả"
                    </button>
                </div>
                <ul class="cart-rows">{cart_lines}</ul>
            </section>
            <button
                type="button"
                class="button button-primary button-block"
                disabled=move || unit_count.get() == 0
                on:click=add_to_table
            >
                {move || format!("Thêm sản phẩm ({})", unit_count.get())}
            </button>
        </Sheet>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::TaxGroup;
    use bia_core::testkit::{ids, sample_catalog};

    use super::*;

    fn water() -> Id {
        Id::from(ids::WATER)
    }

    fn coffee() -> Id {
        Id::from(ids::COFFEE)
    }

    fn cart_of(product_ids: &[&str]) -> Cart {
        let mut cart = Cart::default();
        for product_id in product_ids {
            cart.add_one(&Id::from(*product_id));
        }
        cart
    }

    fn cart_after_removing_water(cart: Cart) -> Cart {
        let mut cart = cart;
        cart.remove_one(&water());
        cart
    }

    fn product_ids(products: Vec<Product>) -> Vec<Id> {
        products.into_iter().map(|product| product.id).collect()
    }

    fn catalog_without_rice_paper_on_sale() -> Catalog {
        let mut catalog = sample_catalog();
        catalog
            .products
            .iter_mut()
            .filter(|product| product.id == Id::from(ids::RICE_PAPER))
            .for_each(|product| product.active = false);
        catalog
    }

    fn line_snapshot(line: &NewLine) -> (Id, Id, String, String, Vnd, i32, TaxGroup, String) {
        (
            line.product_id.clone(),
            line.category_id.clone(),
            line.name.clone(),
            line.unit.clone(),
            line.unit_price,
            line.qty,
            line.tax_group,
            line.print_area.clone(),
        )
    }

    fn chip_parts(chips: Vec<ChipOption>) -> Vec<(String, Option<usize>)> {
        chips
            .into_iter()
            .map(|chip| (chip.label, chip.count))
            .collect()
    }

    #[test]
    fn adding_a_product_again_raises_its_quantity() {
        let cart = cart_of(&[ids::WATER, ids::COFFEE, ids::WATER]);
        assert_eq!(
            cart.items,
            vec![
                CartItem {
                    product_id: water(),
                    qty: 2,
                    note: String::new(),
                },
                CartItem {
                    product_id: coffee(),
                    qty: 1,
                    note: String::new(),
                },
            ]
        );
        assert_eq!(cart.count_units(), 3);
    }

    #[test]
    fn removing_the_last_unit_drops_the_product_from_the_cart() {
        assert_eq!(
            cart_after_removing_water(cart_of(&[ids::WATER, ids::COFFEE])),
            cart_of(&[ids::COFFEE])
        );
        assert_eq!(
            cart_after_removing_water(cart_of(&[ids::WATER, ids::WATER])),
            cart_of(&[ids::WATER])
        );
    }

    #[test]
    fn cart_rows_show_the_product_name_and_quantity_times_price() {
        assert_eq!(
            cart_of(&[ids::WATER, ids::WATER]).list_rows(&sample_catalog()),
            vec![CartRow {
                product_id: water(),
                name: String::from("Nước suối"),
                qty: 2,
                amount: 20_000,
                note: String::new(),
            }]
        );
    }

    fn catalog_with_water_at_a_special_price() -> Catalog {
        let mut catalog = sample_catalog();
        catalog.products[0].special_price = Some(8_000);
        catalog
    }

    #[test]
    fn the_special_price_covers_every_picked_product_that_has_one() {
        let catalog = catalog_with_water_at_a_special_price();
        let mut cart = cart_of(&[ids::WATER, ids::COFFEE]);
        let amounts = |cart: &Cart| -> Vec<Vnd> {
            cart.list_rows(&catalog)
                .iter()
                .map(|row| row.amount)
                .collect()
        };
        let common = amounts(&cart);
        cart.set_price_kind(PriceKind::Special);
        let ordered: Vec<Vnd> = cart
            .build_new_lines(&catalog)
            .iter()
            .map(|line| line.unit_price)
            .collect();
        assert_eq!(
            [common, amounts(&cart), ordered],
            [
                vec![10_000, 20_000],
                vec![8_000, 20_000],
                vec![8_000, 20_000]
            ]
        );
    }

    #[test]
    fn a_new_line_carries_the_note_of_its_product() {
        let mut cart = cart_of(&[ids::WATER, ids::COFFEE]);
        cart.set_note(&water(), String::from(" Ít đá "));
        let notes: Vec<String> = cart
            .build_new_lines(&sample_catalog())
            .into_iter()
            .map(|line| line.note)
            .collect();
        assert_eq!(notes, ["Ít đá", ""]);
    }

    #[test]
    fn clearing_the_items_keeps_the_chosen_price() {
        let mut cart = cart_of(&[ids::WATER]);
        cart.set_price_kind(PriceKind::Special);
        cart.clear_items();
        assert_eq!(
            (
                cart.count_units(),
                cart.count_of(&water()),
                cart.price_kind()
            ),
            (0, 0, PriceKind::Special)
        );
    }

    #[test]
    fn new_lines_copy_the_product_at_the_time_of_ordering() {
        let lines = cart_of(&[ids::RICE_PAPER, ids::RICE_PAPER]).build_new_lines(&sample_catalog());
        assert_eq!(
            lines.iter().map(line_snapshot).collect::<Vec<_>>(),
            vec![(
                Id::from(ids::RICE_PAPER),
                Id::from(ids::SNACKS),
                String::from("Bánh tráng"),
                String::from("Chai"),
                15_000,
                2,
                TaxGroup::Goods,
                String::from("Bar"),
            )]
        );
    }

    #[test]
    fn each_new_line_gets_its_own_line_id_and_unknown_products_are_skipped() {
        let lines =
            cart_of(&[ids::WATER, ids::COFFEE, "prod-gone"]).build_new_lines(&sample_catalog());
        assert_eq!(lines.len(), 2);
        assert_ne!(lines[0].line_id, lines[1].line_id);
    }

    #[test]
    fn the_product_list_filters_by_category_and_by_a_search_without_accents() {
        let catalog = sample_catalog();
        assert_eq!(
            product_ids(list_products_for_sale(&catalog, ids::DRINKS, "")),
            vec![water(), coffee()]
        );
        assert_eq!(
            product_ids(list_products_for_sale(&catalog, ALL_CHIP_KEY, "  CA PHE ")),
            vec![coffee()]
        );
    }

    #[test]
    fn products_not_on_sale_are_not_listed() {
        assert_eq!(
            product_ids(list_products_for_sale(
                &catalog_without_rice_paper_on_sale(),
                ALL_CHIP_KEY,
                ""
            )),
            vec![water(), coffee()]
        );
    }

    #[test]
    fn category_chips_count_products_on_sale_and_skip_empty_categories() {
        assert_eq!(
            chip_parts(build_category_chips(&sample_catalog())),
            vec![
                (String::from("Tất cả"), Some(3)),
                (String::from("Đồ uống"), Some(2)),
                (String::from("Đồ ăn vặt"), Some(1)),
            ]
        );
        assert_eq!(
            chip_parts(build_category_chips(&catalog_without_rice_paper_on_sale())),
            vec![
                (String::from("Tất cả"), Some(2)),
                (String::from("Đồ uống"), Some(2)),
            ]
        );
    }
}
