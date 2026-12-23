use bia_core::perm;
use leptos::prelude::*;

use crate::components::stock_docs::{STOCK_OUT_TEXTS, StockDocsPage};
use crate::ui::RequirePerm;

#[component]
pub fn StockOutsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::HANGHOA_XUATKHO_XEM>
            <StockDocsPage texts=STOCK_OUT_TEXTS />
        </RequirePerm>
    }
}
