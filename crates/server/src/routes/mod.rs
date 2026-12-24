mod admin_edit;
pub mod attendance;
pub mod audit;
pub mod auth;
mod authority;
pub mod bank;
pub mod bills;
pub mod bookings;
pub mod catalog_admin;
pub mod club;
pub mod connect;
pub mod customers;
pub mod data_dir;
pub mod data_transfer;
mod input;
pub mod inventory;
pub mod maintenance;
pub mod menu_admin;
pub mod onboarding;
pub mod payroll;
pub mod print;
mod product_photos;
pub mod reports;
pub mod roles;
pub mod shifts;
pub mod staff;
pub mod system;
pub mod tax;
pub mod waiters;
mod xlsx_reply;

use axum::Router;

use crate::app::AppState;

pub fn api_routes() -> Router<AppState> {
    Router::new()
        .merge(attendance::routes())
        .merge(audit::routes())
        .merge(auth::routes())
        .merge(bank::routes())
        .merge(bills::routes())
        .merge(bookings::routes())
        .merge(catalog_admin::routes())
        .merge(club::routes())
        .merge(connect::routes())
        .merge(customers::routes())
        .merge(data_dir::routes())
        .merge(data_transfer::routes())
        .merge(inventory::routes())
        .merge(maintenance::routes())
        .merge(menu_admin::routes())
        .merge(onboarding::routes())
        .merge(payroll::routes())
        .merge(print::routes())
        .merge(product_photos::routes())
        .merge(reports::routes())
        .merge(roles::routes())
        .merge(shifts::routes())
        .merge(staff::routes())
        .merge(system::routes())
        .merge(tax::routes())
        .merge(waiters::routes())
}
