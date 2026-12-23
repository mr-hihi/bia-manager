use bia_core::perm;
use leptos::prelude::*;

use crate::components::stock_docs::{PURCHASE_TEXTS, StockDocsPage};
use crate::ui::RequirePerm;

#[component]
pub fn PurchasesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::HANGHOA_NHAPKHO_XEM>
            <StockDocsPage texts=PURCHASE_TEXTS />
        </RequirePerm>
    }
}
