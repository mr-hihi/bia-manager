use std::collections::BTreeSet;

use bia_core::catalog::Catalog;
use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use chrono::NaiveDate;
use leptos::prelude::*;

use crate::components::period_filter::{PeriodChoice, PeriodFilter, PeriodInput};
use crate::sync::use_sync;
use crate::ui::{ChipOption, ChoiceSelect, Field, build_choice_options};

pub const NO_DAYS_TEXT: &str = "Chọn đủ giờ bắt đầu và giờ kết thúc của khoảng thời gian";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReportFilterValues {
    pub staff: String,
    pub category: String,
    pub print_area: String,
    pub product: String,
}

#[derive(Clone, Copy)]
pub struct ReportInputs {
    pub period: PeriodInput,
    pub staff: RwSignal<String>,
    pub category: RwSignal<String>,
    pub print_area: RwSignal<String>,
    pub product: RwSignal<String>,
}

impl Default for ReportInputs {
    fn default() -> ReportInputs {
        ReportInputs {
            period: PeriodInput::new(PeriodChoice::Today),
            staff: RwSignal::new(String::new()),
            category: RwSignal::new(String::new()),
            print_area: RwSignal::new(String::new()),
            product: RwSignal::new(String::new()),
        }
    }
}

impl ReportInputs {
    pub fn values(&self) -> ReportFilterValues {
        ReportFilterValues {
            staff: self.staff.get(),
            category: self.category.get(),
            print_area: self.print_area.get(),
            product: self.product.get(),
        }
    }

    pub fn read_business_days(
        &self,
        clock: &LocalClock,
        now: UtcMs,
    ) -> Option<(NaiveDate, NaiveDate)> {
        self.period.read_business_days(clock, now)
    }
}

pub fn pick_text(key: &str) -> Option<String> {
    (!key.is_empty()).then(|| key.to_owned())
}

fn list_print_areas(catalog: &Catalog) -> Vec<ChipOption> {
    catalog
        .products
        .iter()
        .map(|product| product.print_area.as_str())
        .filter(|area| !area.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|area| ChipOption {
            key: area.to_owned(),
            label: area.to_owned(),
            count: None,
        })
        .collect()
}

#[component]
pub fn ReportFilters(
    inputs: ReportInputs,
    staff_label: &'static str,
    #[prop(optional)] with_product: bool,
) -> impl IntoView {
    let sync = use_sync();
    let staff_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .staff
                    .iter()
                    .map(|staff| (&staff.id, staff.name.as_str())),
            )
        })
    });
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
    let print_area_options = Signal::derive(move || sync.catalog.with(list_print_areas));
    let product_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .products
                    .iter()
                    .map(|product| (&product.id, product.name.as_str())),
            )
        })
    });
    view! {
        <PeriodFilter input=inputs.period />
        <div class="form-grid">
            <Field label=staff_label>
                <ChoiceSelect
                    selected=inputs.staff
                    name="staff"
                    all_label="Tất cả nhân viên"
                    options=staff_options
                />
            </Field>
            <Field label="Danh mục">
                <ChoiceSelect
                    selected=inputs.category
                    name="category"
                    all_label="Tất cả danh mục"
                    options=category_options
                />
            </Field>
            <Field label="Khu vực">
                <ChoiceSelect
                    selected=inputs.print_area
                    name="print_area"
                    all_label="Tất cả khu vực"
                    options=print_area_options
                />
            </Field>
            <Show when=move || with_product>
                <Field label="Món">
                    <ChoiceSelect
                        selected=inputs.product
                        name="product"
                        all_label="Tất cả món"
                        options=product_options
                    />
                </Field>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::sample_catalog;

    use super::*;

    #[test]
    fn an_empty_choice_means_no_filter_and_anything_else_is_the_text_itself() {
        assert_eq!(
            [pick_text(""), pick_text("Bar")],
            [None, Some(String::from("Bar"))]
        );
    }

    #[test]
    fn the_print_areas_are_the_distinct_areas_of_the_menu_in_order() {
        let mut catalog = sample_catalog();
        catalog.products[0].print_area = String::from("Kitchen");
        catalog.products[1].print_area = String::new();
        assert_eq!(
            list_print_areas(&catalog)
                .into_iter()
                .map(|option| (option.key, option.label))
                .collect::<Vec<_>>(),
            vec![
                (String::from("Bar"), String::from("Bar")),
                (String::from("Kitchen"), String::from("Kitchen")),
            ]
        );
    }
}
