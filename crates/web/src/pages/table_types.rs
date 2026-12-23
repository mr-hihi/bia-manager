use bia_core::catalog::{Catalog, TableTypeForm};
use bia_core::perm;
use bia_core::sync::paths;
use leptos::prelude::*;

use crate::components::admin_form::EntityPaths;
use crate::components::named_section::{NamedItem, NamedRow, NamedSection, NamedTexts};
use crate::sync::use_sync;
use crate::ui::RequirePerm;

const TABLE_TYPE_PATHS: EntityPaths = EntityPaths {
    collection: paths::ADMIN_TABLE_TYPES,
    item: paths::ADMIN_TABLE_TYPE,
};

const TABLE_TYPE_TEXTS: NamedTexts = NamedTexts {
    heading: "",
    create_label: "Thêm loại bàn",
    edit_title: "Sửa loại bàn",
    name_label: "Tên loại bàn",
    empty_text: "Chưa có loại bàn nào",
    entity: "loại bàn",
    delete_hint: "Chỉ xóa được khi không còn bàn nào thuộc loại này.",
};

fn build_type_rows(catalog: &Catalog) -> Vec<NamedRow> {
    let mut types: Vec<_> = catalog.table_types.iter().collect();
    types.sort_by_key(|table_type| table_type.sort);
    types
        .into_iter()
        .map(|table_type| {
            let table_count = catalog
                .tables
                .iter()
                .filter(|table| table.type_id == table_type.id)
                .count();
            let band_count = catalog
                .price_bands
                .iter()
                .filter(|band| band.table_type_id == table_type.id)
                .count();
            NamedRow {
                item: NamedItem {
                    id: table_type.id.clone(),
                    name: table_type.name.clone(),
                },
                meta: format!("{table_count} bàn • {band_count} khung giá"),
            }
        })
        .collect()
}

#[component]
pub fn TableTypesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_LOAIBAN>
            <TableTypes />
        </RequirePerm>
    }
}

#[component]
fn TableTypes() -> impl IntoView {
    let sync = use_sync();
    let rows = Memo::new(move |_| sync.catalog.with(build_type_rows));
    view! {
        <section class="table-types-page">
            <header class="page-header">
                <h1>"Loại bàn"</h1>
            </header>
            <NamedSection
                texts=TABLE_TYPE_TEXTS
                paths=TABLE_TYPE_PATHS
                rows
                into_form=|name| TableTypeForm { name }
                can_change=Signal::stored(true)
            />
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::catalog::{PriceBand, Table, TableType};
    use bia_core::ids::Id;

    use super::*;

    fn table_type(id: &str, name: &str, sort: i32) -> TableType {
        TableType {
            id: Id::from(id),
            name: name.to_owned(),
            sort,
        }
    }

    fn table(id: &str, type_id: &str) -> Table {
        Table {
            id: Id::from(id),
            name: format!("Bàn {id}"),
            type_id: Id::from(type_id),
            price_per_minute: 917,
            color: String::from("#2F8F9D"),
            active: true,
            sort: 0,
        }
    }

    fn band(id: &str, table_type_id: &str) -> PriceBand {
        PriceBand {
            id: Id::from(id),
            table_type_id: Id::from(table_type_id),
            start_min: 480,
            end_min: 720,
            price_per_minute: 484,
            days: PriceBand::EVERY_DAY,
        }
    }

    #[test]
    fn each_type_shows_its_table_and_band_counts_in_sort_order() {
        let catalog = Catalog {
            table_types: vec![
                table_type("carom", "Carom", 2),
                table_type("pool", "Pool", 1),
            ],
            tables: vec![
                table("t-1", "pool"),
                table("t-2", "pool"),
                table("t-3", "carom"),
            ],
            price_bands: vec![band("b-1", "pool")],
            ..Catalog::default()
        };
        let shown: Vec<(String, String)> = build_type_rows(&catalog)
            .into_iter()
            .map(|row| (row.item.name, row.meta))
            .collect();
        assert_eq!(
            shown,
            vec![
                (String::from("Pool"), String::from("2 bàn • 1 khung giá")),
                (String::from("Carom"), String::from("1 bàn • 0 khung giá")),
            ]
        );
    }
}
