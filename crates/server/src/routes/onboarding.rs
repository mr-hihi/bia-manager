use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, Uri};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use bia_core::sync::paths;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use crate::hostguard::{get_request_host, hostname_of};
use crate::tls::ServerTls;

const SETUP_TEMPLATE: &str = include_str!("../../templates/setup.html");
const APP_URL_SLOT: &str = "{{app_url}}";
const CA_CERT_MIME: &str = "application/x-x509-ca-cert";
const FALLBACK_HOSTNAME: &str = "localhost";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::SETUP_PAGE, get(setup_page))
        .route(paths::CA_CERT, get(ca_cert))
}

async fn setup_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> ApiResult<Html<String>> {
    require_tls(&state)?;
    let hostname = get_request_host(&headers, &uri).map_or(FALLBACK_HOSTNAME, hostname_of);
    let app_url = state.cfg.app_url(hostname);
    Ok(Html(SETUP_TEMPLATE.replace(APP_URL_SLOT, &app_url)))
}

async fn ca_cert(State(state): State<AppState>) -> ApiResult<Response> {
    let cert_der = require_tls(&state)?.ca.cert_der.clone();
    Ok((
        [(CONTENT_TYPE, CA_CERT_MIME), (CACHE_CONTROL, "no-cache")],
        cert_der,
    )
        .into_response())
}

fn require_tls(state: &AppState) -> ApiResult<Arc<ServerTls>> {
    state.lan.current().tls.clone().ok_or_else(|| {
        ApiError::not_found("Máy chủ đang chạy chế độ HTTP, điện thoại không cần cài chứng chỉ")
    })
}
