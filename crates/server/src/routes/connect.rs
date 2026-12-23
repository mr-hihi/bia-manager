use std::net::Ipv4Addr;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use bia_core::sync::{ConnectInfo, paths};

use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::error::ApiResult;
use crate::qr::render_qr_svg;

const NO_LAN_HOSTNAME: &str = "localhost";

pub fn routes() -> Router<AppState> {
    Router::new().route(paths::CONNECT_INFO, get(get_connect_info))
}

async fn get_connect_info(
    _staff: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<ConnectInfo>> {
    let view = state.lan.current();
    let hostname = view
        .ips
        .first()
        .map_or_else(|| String::from(NO_LAN_HOSTNAME), Ipv4Addr::to_string);
    let app_url = state.cfg.app_url(&hostname);
    let setup_url = state.cfg.setup_url(&hostname);
    Ok(Json(ConnectInfo {
        app_qr_svg: render_qr_svg(&app_url)?,
        setup_qr_svg: setup_url.as_deref().map(render_qr_svg).transpose()?,
        app_url,
        setup_url,
        ips: view.ips.iter().map(Ipv4Addr::to_string).collect(),
        ip_changed: view.tls.as_ref().is_some_and(|tls| tls.leaf.ip_changed),
        ca_fingerprint: view.tls.as_ref().map(|tls| tls.ca.fingerprint()),
    }))
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::header::{AUTHORIZATION, HOST};
    use axum::http::{Request, StatusCode};
    use bia_core::testkit::ids;
    use tower::ServiceExt;

    use super::*;
    use crate::app::test_support::{open_state_with_token, open_state_with_token_in};
    use crate::app::{AppState, router};
    use crate::config::LanMode;

    async fn connect_info_of(state: AppState, token: &str) -> (StatusCode, Option<ConnectInfo>) {
        let request = Request::builder()
            .uri(paths::CONNECT_INFO)
            .header(HOST, "localhost")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let response = router(state).oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).ok())
    }

    async fn connect_info_in(lan_mode: LanMode) -> (StatusCode, Option<ConnectInfo>) {
        let (_dir, state, token) = open_state_with_token_in(lan_mode, ids::CASHIER).await;
        connect_info_of(state, &token).await
    }

    async fn ca_fingerprints_in_https_mode() -> (Option<String>, Option<String>) {
        let (_dir, state, token) = open_state_with_token_in(LanMode::Https, ids::CASHIER).await;
        let ca_fingerprint = state
            .lan
            .current()
            .tls
            .as_ref()
            .map(|tls| tls.ca.fingerprint());
        let (_, info) = connect_info_of(state, &token).await;
        (info.unwrap().ca_fingerprint, ca_fingerprint)
    }

    async fn status_without_token() -> StatusCode {
        let (_dir, state, _token) = open_state_with_token(ids::CASHIER).await;
        let request = Request::builder()
            .uri(paths::CONNECT_INFO)
            .header(HOST, "localhost")
            .body(Body::empty())
            .unwrap();
        router(state).oneshot(request).await.unwrap().status()
    }

    fn svg_starts(info: &ConnectInfo) -> Vec<bool> {
        std::iter::once(&info.app_qr_svg)
            .chain(&info.setup_qr_svg)
            .map(|svg| svg.starts_with("<svg") && svg.ends_with("</svg>"))
            .collect()
    }

    #[tokio::test]
    async fn https_mode_gives_the_app_and_setup_urls_with_two_qr_codes() {
        let (status, info) = connect_info_in(LanMode::Https).await;
        let info = info.unwrap();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            (
                info.app_url.as_str(),
                info.setup_url.as_deref(),
                info.ips.clone(),
                info.ip_changed
            ),
            (
                "https://192.168.1.15:8687/",
                Some("http://192.168.1.15:8686/setup"),
                vec![String::from("192.168.1.15")],
                false
            )
        );
        assert_eq!(svg_starts(&info), vec![true, true]);
    }

    #[tokio::test]
    async fn https_mode_gives_the_fingerprint_of_its_ca() {
        let (served, held) = ca_fingerprints_in_https_mode().await;
        assert!(served.is_some());
        assert_eq!(served, held);
    }

    #[tokio::test]
    async fn http_mode_gives_no_fingerprint() {
        let (_, info) = connect_info_in(LanMode::Http).await;
        assert_eq!(info.unwrap().ca_fingerprint, None);
    }

    #[tokio::test]
    async fn http_mode_gives_only_the_app_url_and_its_qr_code() {
        let (status, info) = connect_info_in(LanMode::Http).await;
        let info = info.unwrap();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            (info.app_url.as_str(), info.setup_url.as_deref()),
            ("http://192.168.1.15:8686/", None)
        );
        assert_eq!(svg_starts(&info), vec![true]);
    }

    #[tokio::test]
    async fn connect_info_needs_a_signed_in_staff() {
        assert_eq!(status_without_token().await, StatusCode::UNAUTHORIZED);
    }
}
