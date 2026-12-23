use bia_core::catalog::Product;
use bia_core::inventory::{
    DocLineInput, calculate_lines_total, format_qty_field, line_amount, parse_qty,
};
use bia_core::money::format_vnd;
use bia_core::text;
use leptos::prelude::*;

use crate::components::admin_form::parse_whole_vnd;
use crate::sync::use_sync;
use crate::ui::{DataTable, Field, Money};

const ENTER_KEY: &str = "Enter";
const MAX_SEARCH_RESULTS: usize = 8;
const MAX_UNIT_CHARS: usize = 20;
const PRICE_LABEL: &str = "Giá";
const PRICED_HEADERS: [&str; 6] = ["Món", "Đơn vị", "Số lượng", "Giá", "Thành tiền", ""];
const UNPRICED_HEADERS: [&str; 4] = ["Món", "Đơn vị", "Số lượng", ""];

pub fn find_matching_products(products: &[Product], query: &str) -> Vec<Product> {
    let folded_query = text::fold(query.trim());
    if folded_query.is_empty() {
        return Vec::new();
    }
    products
        .iter()
        .filter(|product| product.active && text::fold(&product.name).contains(&folded_query))
        .take(MAX_SEARCH_RESULTS)
        .cloned()
        .collect()
}

pub fn add_product_line(lines: &mut Vec<DocLineInput>, product: &Product, with_price: bool) {
    if let Some(line) = lines.iter_mut().find(|line| line.product_id == product.id) {
        line.qty += 1.0;
        return;
    }
    lines.push(DocLineInput {
        product_id: product.id.clone(),
        unit: product.unit.clone(),
        qty: 1.0,
        price: if with_price { product.cost_price } else { 0 },
    });
}

fn update_line(
    lines: RwSignal<Vec<DocLineInput>>,
    index: usize,
    apply: impl FnOnce(&mut DocLineInput),
) {
    lines.update(|lines| {
        if let Some(line) = lines.get_mut(index) {
            apply(line);
        }
    });
}

fn remove_line(lines: RwSignal<Vec<DocLineInput>>, index: usize) {
    lines.update(|lines| {
        if index < lines.len() {
            lines.remove(index);
        }
    });
}

#[component]
pub fn DocLinesEditor(lines: RwSignal<Vec<DocLineInput>>, with_price: bool) -> impl IntoView {
    let sync = use_sync();
    let query = RwSignal::new(String::new());
    let matches = Memo::new(move |_| {
        query.with(|query| {
            sync.catalog
                .with(|catalog| find_matching_products(&catalog.products, query))
        })
    });
    let add = Callback::new(move |product: Product| {
        lines.update(|lines| add_product_line(lines, &product, with_price));
        query.set(String::new());
    });
    let add_first_on_enter = move |event: leptos::ev::KeyboardEvent| {
        if event.key() != ENTER_KEY {
            return;
        }
        event.prevent_default();
        if let Some(product) = matches.with(|found| found.first().cloned()) {
            add.run(product);
        }
    };
    let line_count = Memo::new(move |_| lines.with(Vec::len));
    let has_lines = Memo::new(move |_| line_count.get() > 0);
    let total = Signal::derive(move || lines.with(|lines| calculate_lines_total(lines)));
    let headers = if with_price {
        PRICED_HEADERS.to_vec()
    } else {
        UNPRICED_HEADERS.to_vec()
    };
    view! {
        <div class="doc-lines">
            <Field label="Thêm món">
                <input
                    type="search"
                    name="product_search"
                    autocomplete="off"
                    placeholder="Gõ tên món để tìm"
                    bind:value=query
                    on:keydown=add_first_on_enter
                />
            </Field>
            <ul class="doc-search-results">
                {move || {
                    matches
                        .get()
                        .into_iter()
                        .map(|product| {
                            let label = format!("{} · {}", product.name, product.unit);
                            view! {
                                <li>
                                    <button
                                        type="button"
                                        class="button"
                                        on:click=move |_| add.run(product.clone())
                                    >
                                        {label}
                                    </button>
                                </li>
                            }
                        })
                        .collect_view()
                }}
            </ul>
            <Show
                when=move || has_lines.get()
                fallback=|| view! { <p class="empty-state">"Chưa có dòng hàng nào"</p> }
            >
                <DataTable headers=headers.clone()>
                    {move || {
                        (0..line_count.get())
                            .map(|index| view! { <DocLineRow lines index with_price /> })
                            .collect_view()
                    }}
                </DataTable>
            </Show>
            {with_price.then(|| view! { <p class="doc-total">"Tổng tiền: " <Money value=total /></p> })}
        </div>
    }
}

#[component]
fn DocLineRow(lines: RwSignal<Vec<DocLineInput>>, index: usize, with_price: bool) -> impl IntoView {
    let sync = use_sync();
    let read_line = move || lines.with(|lines| lines.get(index).cloned());
    let name = move || {
        read_line()
            .map(|line| {
                sync.catalog.with(|catalog| {
                    catalog
                        .products
                        .iter()
                        .find(|product| product.id == line.product_id)
                        .map_or_else(
                            || line.product_id.to_string(),
                            |product| product.name.clone(),
                        )
                })
            })
            .unwrap_or_default()
    };
    let amount = Signal::derive(move || {
        read_line()
            .map(|line| line_amount(line.qty, line.price))
            .unwrap_or_default()
    });
    let price_cells = with_price.then(|| {
        view! {
            <td>
                <input
                    type="text"
                    inputmode="numeric"
                    name="line_price"
                    aria-label="Giá"
                    prop:value=move || {
                        read_line().map(|line| format_vnd(line.price)).unwrap_or_default()
                    }
                    on:change=move |event| {
                        let typed = parse_whole_vnd(PRICE_LABEL, &event_target_value(&event)).ok();
                        update_line(
                            lines,
                            index,
                            |line| {
                                if let Some(price) = typed {
                                    line.price = price;
                                }
                            },
                        );
                    }
                />
            </td>
            <td class="num">
                <Money value=amount />
            </td>
        }
    });
    view! {
        <tr>
            <td>{name}</td>
            <td>
                <input
                    type="text"
                    name="line_unit"
                    aria-label="Đơn vị"
                    maxlength=MAX_UNIT_CHARS
                    prop:value=move || read_line().map(|line| line.unit).unwrap_or_default()
                    on:change=move |event| {
                        let unit = event_target_value(&event).trim().to_owned();
                        update_line(lines, index, |line| line.unit = unit);
                    }
                />
            </td>
            <td>
                <input
                    type="text"
                    inputmode="decimal"
                    name="line_qty"
                    aria-label="Số lượng"
                    prop:value=move || {
                        read_line().map(|line| format_qty_field(line.qty)).unwrap_or_default()
                    }
                    on:change=move |event| {
                        let typed = parse_qty(&event_target_value(&event));
                        update_line(
                            lines,
                            index,
                            |line| {
                                if let Some(qty) = typed {
                                    line.qty = qty;
                                }
                            },
                        );
                    }
                />
            </td>
            {price_cells}
            <td>
                <button
                    type="button"
                    class="button"
                    aria-label="Xóa dòng"
                    on:click=move |_| remove_line(lines, index)
                >
                    "×"
                </button>
            </td>
        </tr>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::testkit::{ids, sample_catalog};

    use super::*;

    fn products() -> Vec<Product> {
        sample_catalog().products
    }

    fn names_found(all: &[Product], query: &str) -> Vec<String> {
        find_matching_products(all, query)
            .into_iter()
            .map(|product| product.name)
            .collect()
    }

    #[test]
    fn the_search_ignores_accents_and_case_and_an_empty_query_offers_nothing() {
        let all = products();
        assert_eq!(names_found(&all, "NUOC"), vec!["Nước suối"]);
        assert_eq!(names_found(&all, "  ca phe "), vec!["Cà phê đá"]);
        assert_eq!(names_found(&all, ""), Vec::<String>::new());
        assert_eq!(names_found(&all, "   "), Vec::<String>::new());
        assert_eq!(names_found(&all, "zzz"), Vec::<String>::new());
    }

    #[test]
    fn a_hidden_product_is_not_offered() {
        let mut all = products();
        all[0].active = false;
        assert_eq!(names_found(&all, "nuoc"), Vec::<String>::new());
    }

    #[test]
    fn at_most_eight_products_are_offered() {
        let template = products().remove(0);
        let many: Vec<Product> = (0..20)
            .map(|number| Product {
                id: Id::from(format!("p-{number}")),
                name: format!("Bia {number}"),
                ..template.clone()
            })
            .collect();
        assert_eq!(
            find_matching_products(&many, "bia").len(),
            MAX_SEARCH_RESULTS
        );
    }

    #[test]
    fn a_new_line_starts_at_one_with_the_unit_and_the_cost_price_when_priced() {
        let water = Product {
            cost_price: 6_000,
            ..products().remove(0)
        };
        let mut priced = Vec::new();
        let mut unpriced = Vec::new();
        add_product_line(&mut priced, &water, true);
        add_product_line(&mut unpriced, &water, false);
        let line = |price| DocLineInput {
            product_id: Id::from(ids::WATER),
            unit: water.unit.clone(),
            qty: 1.0,
            price,
        };
        assert_eq!((priced, unpriced), (vec![line(6_000)], vec![line(0)]));
    }

    #[test]
    fn adding_a_product_already_on_the_document_raises_its_quantity() {
        let water = products().remove(0);
        let mut lines = vec![DocLineInput {
            product_id: water.id.clone(),
            unit: water.unit.clone(),
            qty: 2.5,
            price: 0,
        }];
        add_product_line(&mut lines, &water, true);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].qty, 3.5);
    }
}
