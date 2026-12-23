use bia_core::catalog::Catalog;
use bia_core::ids::Id;

use super::breakdown::UNKNOWN_NAME;

pub fn get_table_name(catalog: &Catalog, table_id: &Id) -> String {
    catalog
        .table(table_id)
        .map_or_else(unknown_name, |table| table.name.clone())
}

pub fn get_staff_name(catalog: &Catalog, staff_id: &Id) -> String {
    catalog
        .staff_brief(staff_id)
        .map_or_else(unknown_name, |staff| staff.name.clone())
}

pub fn get_customer_name(catalog: &Catalog, customer_id: &Id) -> String {
    catalog
        .customer(customer_id)
        .map_or_else(unknown_name, |customer| customer.name.clone())
}

pub fn get_category_name(catalog: &Catalog, category_id: &Id) -> String {
    catalog
        .categories
        .iter()
        .find(|category| category.id == *category_id)
        .map_or_else(unknown_name, |category| category.name.clone())
}

fn unknown_name() -> String {
    UNKNOWN_NAME.to_owned()
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::{ids, sample_catalog};

    use super::*;

    #[test]
    fn names_come_from_the_catalog() {
        let catalog = sample_catalog();
        assert_eq!(
            (
                get_table_name(&catalog, &Id::from(ids::TABLE_1)),
                get_staff_name(&catalog, &Id::from(ids::CASHIER)),
                get_category_name(&catalog, &Id::from(ids::DRINKS)),
            ),
            (
                String::from("Bàn 1"),
                String::from("Thu ngân 1"),
                String::from("Đồ uống")
            )
        );
    }

    #[test]
    fn an_id_the_catalog_no_longer_holds_reads_as_unknown() {
        let catalog = sample_catalog();
        let gone = Id::from("gone");
        assert_eq!(
            [
                get_table_name(&catalog, &gone),
                get_staff_name(&catalog, &gone),
                get_customer_name(&catalog, &gone),
                get_category_name(&catalog, &gone),
            ],
            [UNKNOWN_NAME; 4].map(str::to_owned)
        );
    }
}
