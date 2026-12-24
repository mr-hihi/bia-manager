use bia_core::auth::{AuthState, Me};
use bia_core::perm;
use bia_core::sync::paths;
use leptos::prelude::*;
use leptos::tachys::view::iterators::StaticVec;
use leptos::task::spawn_local;
use leptos_router::any_nested_route::{AnyNestedRoute, IntoAnyNestedRoute};
use leptos_router::components::{Redirect, RouteChildren, Router, Routes, RoutesProps};
use leptos_router::hooks::{use_location, use_navigate};
use leptos_router::{NavigateOptions, NestedRoute, path};

use crate::api::{provide_auth, use_api, use_auth};
use crate::app_update::AppUpdate;
use crate::components::booking_settings::provide_booking_settings;
use crate::components::payment_panel::provide_last_payment;
use crate::pages::attendance::AttendancePage;
use crate::pages::audit::AuditPage;
use crate::pages::bills::BillsPage;
use crate::pages::booking_calendar::BookingCalendarPage;
use crate::pages::booking_settings::BookingSettingsPage;
use crate::pages::bookings::BookingsPage;
use crate::pages::categories::CategoriesPage;
use crate::pages::clock::ClockPage;
use crate::pages::club::ClubPage;
use crate::pages::connect::ConnectPage;
use crate::pages::customers::CustomersPage;
use crate::pages::dashboard::DashboardPage;
use crate::pages::kpi::KpiPage;
use crate::pages::login::LoginPage;
use crate::pages::maintenance::MaintenancePage;
use crate::pages::payroll::PayrollPage;
use crate::pages::price_bands::PriceBandsPage;
use crate::pages::products::ProductsPage;
use crate::pages::promotions::PromotionsPage;
use crate::pages::purchases::PurchasesPage;
use crate::pages::returns::ReturnsPage;
use crate::pages::revenue_report::RevenueReportPage;
use crate::pages::roles::RolesPage;
use crate::pages::sales::SalesPage;
use crate::pages::settings_bank::BankSettingsPage;
use crate::pages::settings_system::SystemSettingsPage;
use crate::pages::setup_admin::SetupAdminPage;
use crate::pages::shifts::ShiftsPage;
use crate::pages::staff::StaffPage;
use crate::pages::stock::StockPage;
use crate::pages::stock_outs::StockOutsPage;
use crate::pages::stocktakes::StocktakesPage;
use crate::pages::suppliers::SuppliersPage;
use crate::pages::sync_issues::SyncIssuesPage;
use crate::pages::table_detail::TableDetailPage;
use crate::pages::table_types::TableTypesPage;
use crate::pages::tables::TablesPage;
use crate::pages::tax::TaxPage;
use crate::pages::tax_groups::TaxGroupsPage;
use crate::pages::tax_settings::TaxSettingsPage;
use crate::pages::waiters::WaitersPage;
use crate::shell::{Shell, provide_shell_layout};
use crate::sync::SyncEngine;
use crate::ui::{block_enter_key, provide_toast};

pub mod routes {
    use bia_core::ids::Id;
    use chrono::NaiveDate;

    pub const ROOT: &str = "/";
    pub const LOGIN: &str = "/login";
    pub const SETUP_ADMIN: &str = "/setup-admin";
    pub const SALES: &str = "/sales";
    pub const BILLS: &str = "/bills";
    pub const BOOKINGS: &str = "/bookings";
    pub const BOOKINGS_CALENDAR: &str = "/bookings/calendar";
    pub const BOOKINGS_SETTINGS: &str = "/bookings/settings";
    pub const REPORTS_REVENUE: &str = "/reports/revenue";
    pub const REPORTS_KPI: &str = "/reports/kpi";
    pub const REPORTS_RETURNS: &str = "/reports/returns";
    pub const TAX: &str = "/tax";
    pub const INVENTORY_SUPPLIERS: &str = "/inventory/suppliers";
    pub const INVENTORY_PURCHASES: &str = "/inventory/purchases";
    pub const INVENTORY_STOCK_OUTS: &str = "/inventory/stock-outs";
    pub const INVENTORY_STOCK: &str = "/inventory/stock";
    pub const INVENTORY_STOCKTAKES: &str = "/inventory/stocktakes";
    pub const BILLS_FROM_PARAM: &str = "from";
    pub const BILLS_TO_PARAM: &str = "to";
    pub const SHIFTS: &str = "/shifts";
    pub const CLOCK: &str = "/clock";
    pub const WAITERS: &str = "/waiters";
    pub const ATTENDANCE: &str = "/attendance";
    pub const PAYROLL: &str = "/payroll";
    pub const AUDIT: &str = "/audit";
    pub const SYNC: &str = "/sync";
    pub const CONNECT: &str = "/connect";
    pub const CUSTOMERS: &str = "/customers";
    pub const SETTINGS_BANK: &str = "/settings/bank";
    pub const SETTINGS_SYSTEM: &str = "/settings/system";
    pub const SETTINGS_STAFF: &str = "/settings/staff";
    pub const SETTINGS_ROLES: &str = "/settings/roles";
    pub const SETTINGS_CLUB: &str = "/settings/club";
    pub const SETTINGS_TABLE_TYPES: &str = "/settings/table-types";
    pub const SETTINGS_TABLES: &str = "/settings/tables";
    pub const SETTINGS_PRICE_BANDS: &str = "/settings/price-bands";
    pub const SETTINGS_MENU_GROUPS: &str = "/settings/menu-groups";
    pub const SETTINGS_PRODUCTS: &str = "/settings/products";
    pub const SETTINGS_PROMOTIONS: &str = "/settings/promotions";
    pub const SETTINGS_MAINTENANCE: &str = "/settings/maintenance";
    pub const SETTINGS_TAX: &str = "/settings/tax";
    pub const SETTINGS_TAX_GROUPS: &str = "/settings/tax-groups";
    pub const TABLE_ID_PARAM: &str = "table_id";

    pub fn build_table_detail_path(table_id: &Id) -> String {
        format!("{SALES}/{table_id}")
    }

    pub fn build_bills_path(from: NaiveDate, to: NaiveDate) -> String {
        format!("{BILLS}?{BILLS_FROM_PARAM}={from}&{BILLS_TO_PARAM}={to}")
    }
}

#[component]
pub fn App() -> impl IntoView {
    block_enter_key();
    provide_auth();
    provide_toast();
    AppUpdate::provide();
    provide_last_payment();
    let sync = SyncEngine::provide();
    provide_booking_settings();
    provide_shell_layout();
    let auth = use_auth();
    Effect::new(move |_| {
        if auth.token.with(Option::is_some) {
            sync.start();
        }
    });
    view! {
        <Router>
            <AuthRedirect />
            <Shell>
                <AppRoutes />
            </Shell>
        </Router>
    }
}

#[component]
fn AppRoutes() -> impl IntoView {
    Routes(
        RoutesProps::builder()
            .fallback(NotFound)
            .children(RouteChildren::to_children(build_routes))
            .build(),
    )
}

fn build_routes() -> StaticVec<AnyNestedRoute> {
    StaticVec::from(vec![
        NestedRoute::new(path!("/"), HomePage).into_any_nested_route(),
        NestedRoute::new(path!("/login"), LoginPage).into_any_nested_route(),
        NestedRoute::new(path!("/setup-admin"), SetupAdminPage).into_any_nested_route(),
        NestedRoute::new(path!("/sales"), SalesPage).into_any_nested_route(),
        NestedRoute::new(path!("/sales/:table_id"), TableDetailPage).into_any_nested_route(),
        NestedRoute::new(path!("/bookings"), BookingsPage).into_any_nested_route(),
        NestedRoute::new(path!("/bookings/calendar"), BookingCalendarPage).into_any_nested_route(),
        NestedRoute::new(path!("/bookings/settings"), BookingSettingsPage).into_any_nested_route(),
        NestedRoute::new(path!("/bills"), BillsPage).into_any_nested_route(),
        NestedRoute::new(path!("/reports/revenue"), RevenueReportPage).into_any_nested_route(),
        NestedRoute::new(path!("/reports/kpi"), KpiPage).into_any_nested_route(),
        NestedRoute::new(path!("/reports/returns"), ReturnsPage).into_any_nested_route(),
        NestedRoute::new(path!("/tax"), TaxPage).into_any_nested_route(),
        NestedRoute::new(path!("/inventory/suppliers"), SuppliersPage).into_any_nested_route(),
        NestedRoute::new(path!("/inventory/purchases"), PurchasesPage).into_any_nested_route(),
        NestedRoute::new(path!("/inventory/stock-outs"), StockOutsPage).into_any_nested_route(),
        NestedRoute::new(path!("/inventory/stock"), StockPage).into_any_nested_route(),
        NestedRoute::new(path!("/inventory/stocktakes"), StocktakesPage).into_any_nested_route(),
        NestedRoute::new(path!("/shifts"), ShiftsPage).into_any_nested_route(),
        NestedRoute::new(path!("/clock"), ClockPage).into_any_nested_route(),
        NestedRoute::new(path!("/waiters"), WaitersPage).into_any_nested_route(),
        NestedRoute::new(path!("/attendance"), AttendancePage).into_any_nested_route(),
        NestedRoute::new(path!("/payroll"), PayrollPage).into_any_nested_route(),
        NestedRoute::new(path!("/audit"), AuditPage).into_any_nested_route(),
        NestedRoute::new(path!("/sync"), SyncIssuesPage).into_any_nested_route(),
        NestedRoute::new(path!("/connect"), ConnectPage).into_any_nested_route(),
        NestedRoute::new(path!("/customers"), CustomersPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/bank"), BankSettingsPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/system"), SystemSettingsPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/staff"), StaffPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/roles"), RolesPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/club"), ClubPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/table-types"), TableTypesPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/tables"), TablesPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/price-bands"), PriceBandsPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/menu-groups"), CategoriesPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/products"), ProductsPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/promotions"), PromotionsPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/maintenance"), MaintenancePage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/tax"), TaxSettingsPage).into_any_nested_route(),
        NestedRoute::new(path!("/settings/tax-groups"), TaxGroupsPage).into_any_nested_route(),
    ])
}

#[component]
fn HomePage() -> impl IntoView {
    let auth = use_auth();
    move || {
        let target = auth
            .me
            .with(|me| me.as_ref().map_or(Some(routes::SALES), pick_home_redirect));
        match target {
            None => view! { <DashboardPage /> }.into_any(),
            Some(path) => view! { <Redirect path /> }.into_any(),
        }
    }
}

/// Where a staff member who may not see the revenue starts: at the tables, or at the clock when
/// selling is not their work.
fn pick_home_redirect(me: &Me) -> Option<&'static str> {
    if me.perms.has(perm::DOANHTHU_XEM) {
        None
    } else if me.is_clocked && !me.perms.has(perm::BANHANG_XEM) {
        Some(routes::CLOCK)
    } else {
        Some(routes::SALES)
    }
}

#[component]
fn AuthRedirect() -> impl IntoView {
    let auth = use_auth();
    let api = use_api();
    let location = use_location();
    let navigate = use_navigate();
    Effect::new(move |_| {
        let path = location.pathname.get();
        let replace = NavigateOptions {
            replace: true,
            ..NavigateOptions::default()
        };
        if auth.token.with(Option::is_some) {
            if let Some(target) = pick_signed_in_redirect(&path) {
                navigate(target, replace);
            }
            return;
        }
        let navigate = navigate.clone();
        spawn_local(async move {
            let needs_setup = api
                .get::<AuthState>(paths::AUTH_STATE)
                .await
                .ok()
                .map(|state| state.needs_setup);
            if let Some(target) = pick_signed_out_redirect(&path, needs_setup) {
                navigate(target, replace);
            }
        });
    });
}

fn is_public_path(path: &str) -> bool {
    path == routes::LOGIN || path == routes::SETUP_ADMIN
}

fn pick_signed_in_redirect(path: &str) -> Option<&'static str> {
    is_public_path(path).then_some(routes::ROOT)
}

fn pick_signed_out_redirect(path: &str, needs_setup: Option<bool>) -> Option<&'static str> {
    let target = match needs_setup {
        Some(true) => routes::SETUP_ADMIN,
        Some(false) => routes::LOGIN,
        None if is_public_path(path) => return None,
        None => routes::LOGIN,
    };
    (path != target).then_some(target)
}

#[component]
pub fn NotFound() -> impl IntoView {
    view! {
        <section class="empty-state">
            <h1>"Không tìm thấy trang"</h1>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::testkit::me_with;
    use leptos_router::{MatchParams, RouteDefs};

    use super::*;

    fn is_routed(path: &str) -> bool {
        RouteDefs::new(build_routes()).match_route(path).is_some()
    }

    fn params_of(path: &str) -> Vec<(String, String)> {
        RouteDefs::new(build_routes())
            .match_route(path)
            .map(|matched| {
                matched
                    .to_params()
                    .into_iter()
                    .map(|(key, value)| (key.into_owned(), value))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn staff_start_at_the_revenue_the_tables_or_the_clock() {
        let homes = [
            me_with(&[perm::DOANHTHU_XEM, perm::NHANVIEN_CHAMCONG], true),
            me_with(&[perm::BANHANG_XEM, perm::NHANVIEN_CHAMCONG], true),
            me_with(&[perm::NHANVIEN_CHAMCONG], true),
            me_with(&[], false),
        ]
        .map(|me| pick_home_redirect(&me));
        assert_eq!(
            homes,
            [
                None,
                Some(routes::SALES),
                Some(routes::CLOCK),
                Some(routes::SALES)
            ]
        );
    }

    #[test]
    fn every_named_page_path_matches_a_route() {
        assert_eq!(
            [
                routes::ROOT,
                routes::LOGIN,
                routes::SETUP_ADMIN,
                routes::SALES,
                routes::BILLS,
                routes::BOOKINGS,
                routes::BOOKINGS_CALENDAR,
                routes::BOOKINGS_SETTINGS,
                routes::REPORTS_REVENUE,
                routes::REPORTS_KPI,
                routes::REPORTS_RETURNS,
                routes::SHIFTS,
                routes::CLOCK,
                routes::WAITERS,
                routes::ATTENDANCE,
                routes::PAYROLL,
                routes::AUDIT,
                routes::SYNC,
                routes::CONNECT,
                routes::CUSTOMERS,
                routes::SETTINGS_BANK,
                routes::SETTINGS_SYSTEM,
                routes::SETTINGS_STAFF,
                routes::SETTINGS_ROLES,
                routes::SETTINGS_CLUB,
                routes::SETTINGS_TABLE_TYPES,
                routes::SETTINGS_TABLES,
                routes::SETTINGS_PRICE_BANDS,
                routes::SETTINGS_MENU_GROUPS,
                routes::SETTINGS_PRODUCTS,
                routes::SETTINGS_PROMOTIONS,
                routes::SETTINGS_MAINTENANCE,
                routes::INVENTORY_SUPPLIERS,
                routes::INVENTORY_PURCHASES,
                routes::INVENTORY_STOCK_OUTS,
                routes::INVENTORY_STOCK,
                routes::INVENTORY_STOCKTAKES
            ]
            .map(is_routed),
            [true; 37]
        );
    }

    #[test]
    fn the_bills_path_for_a_span_of_days_carries_both_days_in_the_query() {
        let day = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert_eq!(
            routes::build_bills_path(day(1), day(7)),
            "/bills?from=2026-12-01&to=2026-12-07"
        );
    }

    #[test]
    fn deep_path_matches_no_route_so_the_fallback_renders() {
        assert!(!is_routed("/settings/abc"));
    }

    #[test]
    fn a_table_detail_path_matches_a_route_that_reads_the_table_id() {
        let path = routes::build_table_detail_path(&Id::from("tbl-3"));
        assert_eq!(
            params_of(&path),
            vec![(String::from(routes::TABLE_ID_PARAM), String::from("tbl-3"))]
        );
    }

    #[test]
    fn a_signed_in_staff_leaves_the_login_and_setup_pages_for_the_home_page() {
        assert_eq!(
            [routes::LOGIN, routes::SETUP_ADMIN, routes::SALES].map(pick_signed_in_redirect),
            [Some(routes::ROOT), Some(routes::ROOT), None]
        );
    }

    #[test]
    fn a_signed_out_visitor_goes_to_setup_while_the_club_has_no_director() {
        assert_eq!(
            [routes::SALES, routes::LOGIN, routes::SETUP_ADMIN]
                .map(|path| pick_signed_out_redirect(path, Some(true))),
            [Some(routes::SETUP_ADMIN), Some(routes::SETUP_ADMIN), None]
        );
    }

    #[test]
    fn a_signed_out_visitor_goes_to_login_once_the_club_has_a_director() {
        assert_eq!(
            [routes::SALES, routes::LOGIN, routes::SETUP_ADMIN]
                .map(|path| pick_signed_out_redirect(path, Some(false))),
            [Some(routes::LOGIN), None, Some(routes::LOGIN)]
        );
    }

    #[test]
    fn without_the_server_a_signed_out_visitor_stays_on_a_public_page_or_goes_to_login() {
        assert_eq!(
            [routes::SALES, routes::LOGIN, routes::SETUP_ADMIN]
                .map(|path| pick_signed_out_redirect(path, None)),
            [Some(routes::LOGIN), None, None]
        );
    }
}
